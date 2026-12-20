// SPDX-License-Identifier: GPL-3.0-or-later
//! Serializes durable mutations on a bounded storage queue.
use super::DesktopStorage;
mod recovery;
mod snapshot;
use moth_format::{Handle, Storage, board};
use moth_scene::{BlobId, Command, Item, Rect, Scene};
pub use recovery::Recovery;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

/// Persistence intent; native paths never cross into the core crates.
pub enum Request {
    /// Read or replace this board's device-local reference record.
    References(PathBuf, Option<Box<super::library::references::References>>),
    /// Original bytes are copied before the insert is acknowledged.
    Apply(Box<(Command, Option<Handle>)>),
    /// Applies a whole command list as one undo step (synchronous multi-commands).
    ApplyBatch(Vec<(Command, Option<Handle>)>),
    /// Opens an undo group: following `Apply`s accumulate into one step until `EndBatch`.
    BeginBatch,
    /// Closes the undo group opened by `BeginBatch`.
    EndBatch,
    /// Journal the inverse before acknowledging it.
    Undo,
    /// Journal the previously undone command.
    Redo,
    /// Append an atomic checkpoint, keeping the old checkpoint intact.
    Save(PathBuf),
    /// A timed save: the same checkpoint without a backup copy, so frequent
    /// autosaves neither copy the whole file each time nor push the backups of
    /// deliberate saves out of the three kept.
    Autosave(PathBuf),
    /// Load into an empty board and establish a new recovery journal.
    Open(PathBuf),
    /// Prefer a private filesystem snapshot when the caller waits for full detail.
    OpenSnapshot(PathBuf),
    /// Open a saved board in a tab whose user can cancel before editing.
    OpenInteractive {
        /// Original board, never modified by cancellation.
        path: PathBuf,
        /// Allow copying the entire file if a filesystem clone is unavailable.
        allow_copy: bool,
        /// Set by the owning tab when it closes during opening.
        cancel: Arc<AtomicBool>,
    },
    /// Copy a backup into a new private journal without retaining its save path.
    OpenBackup(PathBuf),
    /// Restore a validated private journal, retaining its original save destination.
    Restore(PathBuf),
    /// Remove only an explicitly rejected journal in the application recovery folder.
    DiscardRecovery(PathBuf),
    /// Convert a BeeRef `.bee` database into reversible inserts on an empty board.
    ImportBee(PathBuf),
    /// Convert a PureRef `.pur` board through the bounded local purcore fork.
    ImportPur(PathBuf),
    /// Persist the selected interface language code (a two-letter tag).
    SaveSettings(String),
    /// Persist a validated preference change together on the storage thread.
    Preferences(std::collections::BTreeMap<String, String>),
    /// Restore original image dimensions, optionally matching the first image's scale.
    OriginalGeometry {
        /// Stable image identities in reference order.
        ids: Vec<moth_scene::Uuid>,
        /// Original-backed reset or normalization to perform.
        mode: super::export::Geometry,
    },
    /// Export from the worker scene without blocking a frame or changing the board.
    Export(super::export::Target),
}
impl Request {
    /// Queue the edit without making every message carry room for a full item.
    pub fn apply(command: Command, source: Option<Handle>) -> Self {
        Self::Apply(Box::new((command, source)))
    }
}
/// Durable results and informational progress share one bounded worker queue.
pub enum Completion {
    /// Local metadata has its own error path, separate from board recovery.
    References(io::Result<Box<super::library::references::References>>),
    /// Informational save progress; does not finish the outstanding save request.
    Saving(SaveProgress),
    /// Durable loading progress; does not finish the outstanding open/import request.
    Loading {
        /// Commands whose originals and journal records have reached stable storage.
        commands: Vec<Command>,
        /// Newly available journal-backed originals.
        sources: Vec<(BlobId, Handle)>,
        /// Complete board bounds when known before loading the originals.
        bounds: Option<Rect>,
    },
    /// Offers existing journals without silently replacing the current board.
    Recovery(Vec<Recovery>),
    /// The selected private recovery journal has been explicitly discarded.
    RecoveryDiscarded(PathBuf),
    /// Read-only recent-file suggestions, bounded to twenty entries.
    Recent(Vec<PathBuf>),
    /// The persisted interface language, or a detected default on first launch.
    Settings(String),
    /// Saved preferences loaded once at startup.
    Preferences(std::collections::BTreeMap<String, String>),
    /// Confirms a settings write reached the catalog file.
    SettingsSaved,
    /// Export succeeded; sampling details are returned when applicable.
    Exported(String),
    /// An image's colors, measured for a gamut card.
    Gamut(moth_scene::Gamut, Option<moth_scene::Uuid>),
    /// What "Open source" did.
    Source(super::export::SourceOutcome),
    /// The coordinate picker's answer, labelled by the UI.
    PixelInfo(super::export::PixelInfo),
    /// Applies an already-journaled mutation on the UI thread.
    Applied(Command, Option<(BlobId, Handle)>),
    /// Applies a whole journaled group as one unit.
    AppliedBatch(Vec<Command>, Vec<(BlobId, Handle)>),
    /// Finishes loading recovered metadata and journal-backed originals.
    Opened(Scene, HashMap<BlobId, Handle>, bool, Option<PathBuf>),
    /// Imported inserts, their journal-backed originals and the count of skipped items.
    Imported(Vec<Command>, HashMap<BlobId, Handle>, usize),
    /// Confirms an explicit save has reached stable storage.
    Saved,
    /// Keeps unacknowledged edits hidden; earlier durable loading progress remains available.
    Failed(String),
}
/// User-facing save stages keep disk work off the event-loop thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveProgress {
    /// Waiting for earlier work and checking the destination.
    Preparing,
    /// Preserving the previous saved version.
    Backup,
    /// Copying distinct originals not already present in the destination.
    Images {
        /// Originals copied in this save.
        done: usize,
        /// Originals this save must copy.
        total: usize,
    },
    /// Writing and syncing the scene checkpoint and preceding originals.
    Layout,
    /// Rebuilding a file with excessive obsolete data through atomic replacement.
    Compacting,
    /// Preparing the library thumbnail.
    Preview,
    /// Recording the saved board in the library and recovery metadata.
    Finishing,
}
/// Storage work is bounded in both directions and never blocks a frame.
pub struct Worker {
    /// Backpressure lets the UI report a busy storage worker.
    pub requests: crossbeam_channel::Sender<Request>,
    /// Poll after a wake event, never wait during rendering.
    pub results: crossbeam_channel::Receiver<Completion>,
    thread: std::thread::JoinHandle<()>,
}
fn destinations() -> &'static Mutex<HashSet<PathBuf>> {
    static PATHS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    PATHS.get_or_init(Mutex::default)
}
struct Destination {
    path: PathBuf,
    lock: File,
}
impl Drop for Destination {
    fn drop(&mut self) {
        if let Ok(mut paths) = destinations().lock() {
            paths.remove(&self.path);
        }
        // A child between fork and exec can still hold a copy of the descriptor.
        if let Err(error) = self.lock.unlock() {
            tracing::warn!(%error, "could not unlock board destination");
        }
    }
}
/// One undo/redo entry: a single command or a group applied as one user action.
///
/// Undo/redo is in-memory only (the journal still stores each command individually),
/// so grouping never changes crash recovery or the `.moth` format.
#[derive(Clone, Debug)]
enum Step {
    Single(Box<Command>),
    Group(Vec<Command>),
}
// read_exact retries Interrupted, so cancellation must use a different error.
struct OpenReader<'a> {
    file: &'a File,
    cancel: Option<&'a AtomicBool>,
}

impl Read for OpenReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err(error("Board opening cancelled"));
        }
        let len = buf.len().min(256 * 1024);
        self.file.read(&mut buf[..len])
    }
}

impl Seek for OpenReader<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

struct Progress {
    results: crossbeam_channel::Sender<Completion>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
#[derive(Default)]
struct LoadBatch {
    commands: Vec<Command>,
    sources: Vec<(BlobId, Handle)>,
    bytes: usize,
    started: bool,
    bounds: Option<Rect>,
}
struct State {
    #[cfg(test)]
    commits: usize,
    #[cfg(test)]
    save_syncs: usize,
    #[cfg(test)]
    save_compactions: usize,
    progress: Option<Progress>,
    destination: Option<Destination>,
    storage: Arc<DesktopStorage>,
    scene: Scene,
    sources: HashMap<BlobId, Handle>,
    journal: Option<File>,
    journal_guard: Option<recovery::Guard>,
    blobs: HashSet<BlobId>,
    undo: VecDeque<Step>,
    redo: VecDeque<Step>,
    /// Inverses accumulated by an open `BeginBatch` group, when one is open.
    batch: Option<Vec<Command>>,
    poisoned: bool,
    clipboard: Option<arboard::Clipboard>,
    undo_limit: usize,
    thumbnails: super::export::PreviewCache,
}
fn error(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
pub(super) fn sync_directory(path: &std::path::Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    let _ = path;
    Ok(())
}
fn private_file(path: &std::path::Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).append(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
fn create(path: &std::path::Path) -> io::Result<File> {
    let mut file = private_file(path)?;
    board::initialize(&mut file).map_err(error)?;
    file.sync_all()?;
    sync_directory(super::parent_directory(path))?;
    Ok(file)
}
fn append_record(file: &mut File, kind: u8, bytes: &[u8]) -> io::Result<()> {
    let offset = file.metadata()?.len();
    if offset.saturating_add(bytes.len() as u64 + 96) > 8 * 1024 * 1024 * 1024 {
        return Err(error(
            "Board journal budget full (8 GiB); save to a new board",
        ));
    }
    board::append(file, offset, kind, bytes).map_err(error)?;
    Ok(())
}
fn record(file: &mut File, kind: u8, bytes: &[u8]) -> io::Result<()> {
    let _span = tracing::info_span!("durable_record", kind, bytes = bytes.len()).entered();
    append_record(file, kind, bytes)?;
    file.flush()?;
    file.sync_all()
}
impl State {
    fn saving(&self, value: SaveProgress) {
        if let Some(progress) = &self.progress
            && progress.results.try_send(Completion::Saving(value)).is_ok()
        {
            (progress.wake)();
        }
    }
    fn publish_loading(&mut self, batch: &mut LoadBatch, force: bool) -> io::Result<()> {
        if batch.commands.is_empty()
            || (!force
                && batch.started
                && batch.commands.len() < 64
                && batch.bytes < 32 * 1024 * 1024)
        {
            return Ok(());
        }
        let result = self.journal().and_then(|file| file.sync_all());
        if result.is_err() {
            self.poisoned = true;
        }
        result?;
        let completion = Completion::Loading {
            commands: std::mem::take(&mut batch.commands),
            sources: std::mem::take(&mut batch.sources),
            bounds: batch.bounds.take(),
        };
        batch.started = true;
        batch.bytes = 0;
        if let Some(progress) = &self.progress {
            progress.results.send(completion).map_err(error)?;
            (progress.wake)();
        }
        Ok(())
    }

    fn claim(&mut self, path: &std::path::Path, opening: bool) -> io::Result<()> {
        let canonical = if path.exists() {
            path.canonicalize()?
        } else {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."));
            parent.canonicalize()?.join(
                path.file_name()
                    .ok_or_else(|| error("Board filename is required"))?,
            )
        };
        if self
            .destination
            .as_ref()
            .is_some_and(|d| d.path == canonical)
        {
            return Ok(());
        }
        if !opening && path.exists() {
            return Err(error(
                "This board already exists. Open it before saving, or choose a new filename.",
            ));
        }
        let directory = self.storage.base_directory()?.join("locks");
        std::fs::create_dir_all(&directory)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(
                directory.join(
                    blake3::hash(canonical.as_os_str().as_encoded_bytes())
                        .to_hex()
                        .as_str(),
                ),
            )?;
        lock.try_lock()
            .map_err(|_| error("This board is already open in another process."))?;
        {
            let mut paths = destinations()
                .lock()
                .map_err(|_| error("Board destination registry unavailable"))?;
            if !paths.insert(canonical.clone()) {
                return Err(error("This board is already open in another tab."));
            }
        }
        self.destination = Some(Destination {
            path: canonical,
            lock,
        });
        Ok(())
    }

    fn journal(&mut self) -> io::Result<&mut File> {
        if self.journal.is_none() {
            let (directory, guard) = recovery::prepare(&self.storage)?;
            self.journal = Some(create(&directory.join("board.moth"))?);
            self.journal_guard = Some(guard);
            sync_directory(&self.storage.base_directory()?)?;
        }
        self.journal
            .as_mut()
            .ok_or_else(|| error("journal unavailable"))
    }
    fn commit(&mut self, kind: u8, bytes: &[u8]) -> io::Result<()> {
        let result = self.journal().and_then(|file| record(file, kind, bytes));
        #[cfg(test)]
        if result.is_ok() {
            self.commits += 1;
        }
        if result.is_err() {
            self.poisoned = true;
        }
        result
    }
    // Only command/checkpoint or loading-batch syncs can acknowledge pending records.
    fn append_pending(&mut self, kind: u8, bytes: &[u8]) -> io::Result<()> {
        let result = self
            .journal()
            .and_then(|file| append_record(file, kind, bytes));
        if result.is_err() {
            self.poisoned = true;
        }
        result
    }
    // Journal ranges stay valid: saves/compaction replace board files, never this journal.
    fn append_original(&mut self, bytes: &[u8]) -> io::Result<Handle> {
        let offset = self.journal()?.metadata()?.len();
        self.append_pending(1, bytes)?;
        self.storage.register_range(
            self.storage.recovery_directory()?.join("board.moth"),
            board::Blob {
                offset,
                length: bytes.len() as u64,
            },
        )
    }
    fn preview(&mut self) -> io::Result<Arc<[u8]>> {
        let _span = tracing::info_span!("board_preview").entered();
        self.thumbnails
            .record(&self.storage, &self.sources, &self.scene)
    }
    /// Moves the checkpoint just written at `checkpoint` back to `at`, over history
    /// nothing reads any more, and cuts the file behind it. A crash at any point leaves
    /// a file that reads as the board just saved.
    fn reclaim(
        &mut self,
        path: &std::path::Path,
        at: u64,
        checkpoint: u64,
        snapshot: &[u8],
    ) -> io::Result<()> {
        let _span = tracing::info_span!("reclaim_history", bytes = checkpoint - at).entered();
        let mut file = OpenOptions::new().read(true).write(true).open(path)?;
        file.seek(SeekFrom::Start(at))?;
        let mut writer = io::BufWriter::new(&mut file);
        let Some(end) =
            board::checkpoint_over(&mut writer, at, checkpoint, snapshot).map_err(error)?
        else {
            return Ok(());
        };
        writer.flush()?;
        drop(writer);
        // The copy must be durable before the original checkpoint goes.
        file.sync_all()?;
        file.set_len(end)?;
        file.sync_all()?;
        #[cfg(test)]
        {
            self.save_syncs += 2;
        }
        Ok(())
    }
    fn original(&self, hash: BlobId, handle: Handle) -> io::Result<Vec<u8>> {
        let _span = tracing::info_span!("read_original").entered();
        let mut source = self.storage.open(handle)?;
        let size = source.seek(SeekFrom::End(0))?;
        if size > board::MAX_RECORD {
            return Err(error("Original exceeds record budget"));
        }
        source.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        source.take(board::MAX_RECORD + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > board::MAX_RECORD || blake3::hash(&bytes) != hash {
            return Err(error("Source changed before it could be saved"));
        }
        Ok(bytes)
    }
    /// Journals and applies one command, returning its inverse and the UI completion.
    /// Does not touch the undo/redo stacks: callers decide how to group the inverse.
    fn apply(
        &mut self,
        command: Command,
        source: Option<Handle>,
    ) -> io::Result<(Command, Completion)> {
        self.apply_command(command, source, true)
    }
    fn apply_command(
        &mut self,
        command: Command,
        source: Option<Handle>,
        sync: bool,
    ) -> io::Result<(Command, Completion)> {
        // Validate before committing; metadata-only inverse rollback cannot lose pixels.
        let inverse = self.scene.apply(command.clone()).map_err(error)?;
        self.scene.apply(inverse.clone()).map_err(error)?;
        if let Command::Insert(item) = &command
            && let Some(blob) = item.blob()
            && !self.blobs.contains(&blob)
        {
            let handle = source
                .or_else(|| self.sources.get(&blob).copied())
                .ok_or_else(|| error("Original unavailable"))?;
            let bytes = self.original(blob, handle)?;
            let staged = self.append_original(&bytes)?;
            self.blobs.insert(blob);
            self.sources.insert(blob, staged);
        }
        let bytes = board::encode(&command);
        if sync {
            self.commit(2, &bytes)?;
        } else {
            self.append_pending(2, &bytes)?;
        }
        self.scene.apply(command.clone()).map_err(error)?;
        let source = match &command {
            Command::Insert(item) => item
                .blob()
                .and_then(|blob| self.sources.get(&blob).map(|h| (blob, *h))),
            _ => None,
        };
        Ok((inverse, Completion::Applied(command, source)))
    }
    /// Records one undo step, trimming to the configured in-memory action budget.
    fn push_undo(&mut self, step: Step) {
        self.undo.push_back(step);
        if self.undo.len() > self.undo_limit {
            self.undo.pop_front();
        }
    }

    fn apply_pdf_batch(
        &mut self,
        batch: Vec<(Command, Option<Handle>)>,
        hash: BlobId,
    ) -> io::Result<Completion> {
        let mut pages = Scene::default();
        let mut commands = Vec::with_capacity(batch.len());
        let handle = batch.iter().find_map(|(_, handle)| *handle);
        for (command, _) in batch {
            let Command::Insert(item) = &command else {
                return Err(error("Expected PDF page insert"));
            };
            if self.scene.get(item.id).is_some() {
                return Err(error("PDF page identity already exists"));
            }
            pages.apply(command.clone()).map_err(error)?;
            commands.push(command);
        }
        let recorded = board::snapshot(&pages).map_err(error)?;
        if self.scene.len() + pages.len() > 1_000_000
            || pages.len() > moth_scene::MAX_PDF_PAGES as usize
            || recorded.len() > 32 * 1024 * 1024
        {
            return Err(error("PDF import exceeds the journal budget"));
        }
        if !self.blobs.contains(&hash) {
            let handle = handle.ok_or_else(|| error("PDF original unavailable"))?;
            let original = self.original(hash, handle)?;
            let staged = self.append_original(&original)?;
            self.blobs.insert(hash);
            self.sources.insert(hash, staged);
        }
        self.commit(board::PDF_IMPORT, &recorded)?;
        let mut inverses = Vec::with_capacity(commands.len());
        for command in &commands {
            inverses.push(self.scene.apply(command.clone()).map_err(error)?);
        }
        if let Some(group) = &mut self.batch {
            group.extend(inverses);
        } else {
            self.push_undo(Step::Group(inverses));
        }
        self.redo.clear();
        let source = self.sources.get(&hash).map(|&handle| (hash, handle));
        Ok(Completion::AppliedBatch(
            commands,
            source.into_iter().collect(),
        ))
    }
    fn save(&mut self, path: PathBuf, backup: bool) -> io::Result<Completion> {
        let _span = tracing::info_span!("save_board", items = self.scene.len(), backup).entered();
        self.saving(SaveProgress::Preparing);
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("moth"))
        {
            return Err(error("Working boards must be saved as .moth"));
        }
        self.claim(&path, false)?;
        let mut file = match OpenOptions::new().read(true).append(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => create(&path)?,
            Err(e) => return Err(e),
        };
        file.seek(SeekFrom::Start(0))?;
        let mut header = [0u8; 16];
        file.read_exact(&mut header)?;
        if header[4] < board::SCHEMA {
            self.saving(SaveProgress::Compacting);
            #[cfg(test)]
            {
                self.save_compactions += 1;
            }
            drop(file);
            let handle = self.storage.register(path.clone())?;
            let result = board::compact(self.storage.as_ref(), handle).map_err(error);
            self.storage.forget(handle)?;
            result?;
            file = OpenOptions::new().read(true).append(true).open(&path)?;
        }
        file.seek(SeekFrom::Start(0))?;
        self.saving(SaveProgress::Preparing);
        let previous = board::read(&mut file).map_err(error)?;
        // Backups are immutable, uniquely named recovery files; keep the latest three.
        if backup && !previous.scene.is_empty() {
            self.saving(SaveProgress::Backup);
            let directory = backup_directory(&self.storage, &path)?;
            std::fs::create_dir_all(&directory)?;
            let backup = directory.join(format!("{}.moth", uuid::Uuid::now_v7()));
            let mut output = private_file(&backup)?;
            file.seek(SeekFrom::Start(0))?;
            io::copy(&mut file, &mut output)?;
            output.sync_all()?;
            sync_directory(&directory)?;
            let mut backups = std::fs::read_dir(&directory)?
                .take(1024)
                .collect::<Result<Vec<_>, _>>()?;
            backups.sort_by_key(|e| e.file_name());
            let excess = backups.len().saturating_sub(3);
            for entry in backups.into_iter().take(excess) {
                std::fs::remove_file(entry.path())?;
            }
        }
        let live: HashSet<_> = self.scene.items().filter_map(Item::blob).collect();
        // Originals the file already holds stay where they are; everything after the
        // last of them, older checkpoints and previews, is only history.
        let mut originals_end = 16;
        let mut live_records = 0;
        for blob in live.iter().filter_map(|hash| previous.blobs.get(hash)) {
            originals_end = originals_end.max(blob.offset + blob.length + board::FOOTER_SIZE);
            live_records += blob.length + board::FOOTER_SIZE;
        }
        let total = live
            .iter()
            .filter(|hash| !previous.blobs.contains_key(hash))
            .count();
        let mut done = 0;
        if total > 0 {
            self.saving(SaveProgress::Images { done, total });
            // New originals would strand the old preview among them; it is derived
            // data, so the board reads the same without it.
            if let Some(start) = board::trailing_preview(&mut file).map_err(error)? {
                drop(file);
                let cut = OpenOptions::new().write(true).open(&path)?;
                cut.set_len(start)?;
                drop(cut);
                file = OpenOptions::new().read(true).append(true).open(&path)?;
            }
        }
        for hash in &live {
            if !previous.blobs.contains_key(hash) {
                let handle = self
                    .sources
                    .get(hash)
                    .copied()
                    .ok_or_else(|| error("Original unavailable"))?;
                let bytes = self.original(*hash, handle)?;
                let offset = file.metadata()?.len();
                // The checkpoint sync covers these originals before acknowledging the save.
                append_record(&mut file, 1, &bytes)?;
                originals_end = offset + bytes.len() as u64 + board::FOOTER_SIZE;
                live_records += bytes.len() as u64 + board::FOOTER_SIZE;
                done += 1;
                if done % 32 == 0 || done == total {
                    self.saving(SaveProgress::Images { done, total });
                }
            }
        }
        self.saving(SaveProgress::Layout);
        let snapshot = board::snapshot(&self.scene).map_err(error)?;
        let checkpoint = file.metadata()?.len();
        record(&mut file, 3, &snapshot)?;
        drop(file);
        #[cfg(test)]
        {
            self.save_syncs += 1;
        }
        // Removed originals and history stranded among them only go with a full rewrite,
        // which copies every original; wait until there is enough to be worth it.
        let stranded = originals_end - 16 - live_records;
        let live_bytes = live_records + snapshot.len() as u64;
        if stranded > (live_bytes / 8).max(1024 * 1024) {
            self.saving(SaveProgress::Compacting);
            #[cfg(test)]
            {
                self.save_compactions += 1;
            }
            let handle = self.storage.register(path.clone())?;
            let result = board::compact(self.storage.as_ref(), handle).map_err(error);
            self.storage.forget(handle)?;
            result?;
        } else if checkpoint > originals_end {
            // History after the originals is reclaimed in place: the new checkpoint is
            // written again right after them and the file is cut behind it.
            self.reclaim(&path, originals_end, checkpoint, &snapshot)?;
        }
        drop(snapshot);
        // The preview goes last, after any compaction, so the library finds it at the end
        // of the file. It is derived data: failing to make it never fails the save.
        self.saving(SaveProgress::Preview);
        let preview = self.preview().and_then(|bytes| {
            let mut file = OpenOptions::new().read(true).append(true).open(&path)?;
            let result = record(&mut file, board::PREVIEW, &bytes);
            #[cfg(test)]
            if result.is_ok() {
                self.save_syncs += 1;
            }
            result
        });
        if let Err(e) = preview {
            tracing::warn!(%e, "board preview not written");
        }
        self.saving(SaveProgress::Finishing);
        if let Err(e) = recent(&self.storage.base_directory()?, Some(path)) {
            tracing::warn!(%e, "recent file catalog unavailable");
        }
        self.journal()?;
        if let Some(destination) = &self.destination {
            recovery::remember(&self.storage, &destination.path)?;
        }
        Ok(Completion::Saved)
    }
    /// Originals must remain independent of changes to the user-opened file.
    fn snapshot(
        &mut self,
        source: &File,
        copy_from: Option<&std::path::Path>,
        cancel: Option<&AtomicBool>,
    ) -> io::Result<Option<board::Board>> {
        if self.journal.is_some() {
            return Ok(None);
        }
        match snapshot::prepare(&self.storage, source, copy_from, cancel) {
            Ok(Some(prepared)) => {
                self.journal = Some(prepared.journal);
                self.journal_guard = Some(prepared.guard);
                Ok(Some(prepared.board))
            }
            Ok(None) => Ok(None),
            Err(e) => {
                self.poisoned = true;
                Err(e)
            }
        }
    }
    fn open(&mut self, path: PathBuf) -> io::Result<Completion> {
        self.open_from(path.clone(), Some(path), false, false, None)
    }
    fn open_from(
        &mut self,
        path: PathBuf,
        destination: Option<PathBuf>,
        restored: bool,
        allow_copy: bool,
        cancel: Option<&AtomicBool>,
    ) -> io::Result<Completion> {
        let _span = tracing::info_span!("open_board").entered();
        let cancelled = || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if !self.scene.is_empty() {
            return Err(error(
                "Open requires an empty board; save and restart first",
            ));
        }
        if let Some(destination) = destination {
            if let Err(error) = self.claim(&destination, true) {
                if !restored {
                    return Err(error);
                }
                tracing::warn!(%error, "original destination unavailable; restoring as an unnamed board");
                self.destination = None;
            }
        } else {
            self.destination = None;
        }
        let file = File::open(&path)?;
        if file.metadata()?.len() > 8 * 1024 * 1024 * 1024 {
            return Err(error("MothRef board exceeds 8 GiB file limit"));
        }
        // Viewport modes can clone on Linux, but must never copy the whole file up front.
        let snapshot = if allow_copy || (cfg!(target_os = "linux") && cancel.is_some()) {
            self.snapshot(&file, allow_copy.then_some(path.as_path()), cancel)?
        } else {
            None
        };
        let mut reader = OpenReader {
            file: &file,
            cancel,
        };
        let (loaded, cloned) = match snapshot {
            Some(loaded) => (loaded, true),
            None => {
                let _span = tracing::info_span!("parse_moth").entered();
                (board::read(&mut reader).map_err(error)?, false)
            }
        };
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.journal()?;
        if let Some(destination) = &self.destination {
            recovery::remember(&self.storage, &destination.path)?;
        }
        let mut batch = LoadBatch {
            bounds: loaded.scene.bounds(),
            ..LoadBatch::default()
        };
        // File order keeps reading the originals sequential; insertion_order then
        // only moves items after what they reference.
        let mut items: Vec<_> = loaded.scene.items().collect();
        items.sort_by_key(|item| {
            item.blob()
                .and_then(|hash| loaded.blobs.get(&hash))
                .map_or(u64::MAX, |blob| blob.offset)
        });
        let items = moth_scene::insertion_order(items, |item| item);
        let mut copied = HashSet::new();
        let loading = (|| -> io::Result<()> {
            for item in items {
                if cancelled() {
                    break;
                }
                if let Some(hash) = item.blob()
                    && !copied.contains(&hash)
                {
                    let blob = loaded
                        .blobs
                        .get(&hash)
                        .ok_or_else(|| error("Missing original"))?;
                    let _span =
                        tracing::info_span!("stage_original", bytes = blob.length).entered();
                    let handle = if cloned {
                        self.storage.register_range(
                            self.storage.recovery_directory()?.join("board.moth"),
                            *blob,
                        )?
                    } else {
                        reader.seek(SeekFrom::Start(blob.offset))?;
                        let mut bytes = vec![0; blob.length as usize];
                        reader.read_exact(&mut bytes)?;
                        if blake3::hash(&bytes) != hash {
                            return Err(error("Source changed before it could be saved"));
                        }
                        if cancelled() {
                            break;
                        }
                        self.append_original(&bytes)?
                    };
                    self.blobs.insert(hash);
                    copied.insert(hash);
                    self.sources.insert(hash, handle);
                    batch.sources.push((hash, handle));
                    batch.bytes += blob.length as usize;
                }
                let command = Command::Insert(item.clone());
                if self.scene.is_empty() {
                    self.undo.clear();
                    self.redo.clear();
                }
                if !cloned {
                    self.append_pending(2, &board::encode(&command))?;
                }
                self.scene.apply(command.clone()).map_err(error)?;
                batch.commands.push(command);
                self.publish_loading(&mut batch, false)?;
            }
            Ok(())
        })();
        // The tab will discard its private journal after this request returns.
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if !self.poisoned {
            self.publish_loading(&mut batch, true)?;
        }
        loading?;
        if cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if !cloned {
            self.commit(3, &board::snapshot(&loaded.scene).map_err(error)?)?;
        }
        self.sources.retain(|hash, _| copied.contains(hash));
        self.blobs = copied;
        if !loaded.recovered
            && let Ok(Some(preview)) = board::peek_preview(&mut reader)
        {
            self.thumbnails.restore(&self.scene, preview);
        }
        self.undo.clear();
        self.redo.clear();
        if let Some(destination) = &self.destination
            && let Err(e) = recent(
                &self.storage.base_directory()?,
                Some(destination.path.clone()),
            )
        {
            tracing::warn!(%e, "recent file catalog unavailable");
        }
        Ok(Completion::Opened(
            loaded.scene,
            self.sources.clone(),
            loaded.recovered || restored,
            self.destination
                .as_ref()
                .map(|destination| destination.path.clone()),
        ))
    }
    /// Converts a foreign board into inserts on the current (empty) board.
    ///
    /// Embedded originals are journaled one at a time, so a crash
    /// mid-import recovers every image already acknowledged.
    fn import_foreign(&mut self, path: PathBuf) -> io::Result<Completion> {
        let _span = tracing::info_span!("import_board").entered();
        if !self.scene.is_empty() {
            return Err(error("Import requires an empty board"));
        }
        struct Pending {
            z: f64,
            id: i64,
            item: Item,
        }
        let mut pending = Vec::new();
        let mut metadata_bytes = 0usize;
        let mut batch = LoadBatch::default();
        let mut emit = |source: moth_import::pur::Item<'_>| -> io::Result<()> {
            metadata_bytes += source.text.map_or(0, str::len) + 256;
            if pending.len() >= 8192 || metadata_bytes > 8 * 1024 * 1024 {
                return Err(error("Import metadata exceeds 8 MiB / 8192-item budget"));
            }
            if !source.z.is_finite() || !source.rect.valid() || !source.transform.valid() {
                return Err(error("Invalid imported transform or stacking order"));
            }
            let mut item = if let Some(bytes) = source.bytes {
                let hash = blake3::hash(bytes);
                if !self.blobs.contains(&hash) {
                    let handle = self.append_original(bytes)?;
                    self.sources.insert(hash, handle);
                    self.blobs.insert(hash);
                    batch.sources.push((hash, handle));
                    batch.bytes += bytes.len();
                }
                Item::image(hash, source.rect, self.scene.top())
            } else {
                Item::text(source.text.unwrap_or(""), source.rect, self.scene.top())
            };
            item.transform = source.transform;
            let command = Command::Insert(item.clone());
            let (inverse, _) = self.apply_command(command.clone(), None, false)?;
            if pending.is_empty() {
                self.undo.clear();
                self.undo.push_back(Step::Group(Vec::new()));
                self.redo.clear();
            }
            if let Some(Step::Group(inverses)) = self.undo.back_mut() {
                inverses.push(inverse);
            }
            pending.push(Pending {
                z: source.z,
                id: source.id,
                item,
            });
            batch.commands.push(command);
            self.publish_loading(&mut batch, false)
        };
        let imported = (|| -> io::Result<usize> {
            let file = File::open(&path)?;
            let skipped = if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pur"))
            {
                moth_import::pur::read(file, &mut |item| {
                    emit(item)?;
                    Ok(())
                })
                .map_err(error)?
                .skipped()
            } else {
                moth_import::bee::read(file, &mut |item| {
                    match item {
                        moth_import::bee::Item::Image(image) => emit(moth_import::pur::Item {
                            id: image.id,
                            z: image.z as f64,
                            rect: Rect {
                                x: image.x,
                                y: image.y,
                                width: image.width,
                                height: image.height,
                            },
                            transform: moth_scene::Transform {
                                rotation: image.rotation,
                                flip: [image.flip, false],
                                ..Default::default()
                            },
                            bytes: Some(image.bytes),
                            text: None,
                        })?,
                        moth_import::bee::Item::Text(note) => {
                            let [width, height] = moth_scene::note_size(&note.text);
                            emit(moth_import::pur::Item {
                                id: note.id,
                                z: note.z as f64,
                                rect: Rect {
                                    x: note.x,
                                    y: note.y,
                                    width: width * note.scale,
                                    height: height * note.scale,
                                },
                                transform: moth_scene::Transform {
                                    rotation: note.rotation,
                                    flip: [note.flip, false],
                                    ..Default::default()
                                },
                                bytes: None,
                                text: Some(&note.text),
                            })?;
                        }
                    }
                    Ok(())
                })
                .map_err(error)?
                .skipped()
            };
            Ok(skipped)
        })();
        if !self.poisoned {
            self.publish_loading(&mut batch, true)?;
        }
        let skipped = imported?;
        // Loading uses stable ids in stream order; finish with the foreign stacking order.
        pending.sort_by(|a, b| {
            a.z.partial_cmp(&b.z)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.id.cmp(&b.id))
        });
        let mut commands = Vec::with_capacity(pending.len());
        let mut above = None;
        for entry in pending {
            let item = entry.item;
            let ordered = Item {
                z: above
                    .as_ref()
                    .map(moth_scene::FractionalIndex::new_after)
                    .unwrap_or_default(),
                ..item.clone()
            };
            above = Some(ordered.z.clone());
            if ordered.z != item.z {
                self.apply_command(Command::Remove(item.id), None, false)?;
                self.apply_command(Command::Insert(ordered.clone()), None, false)?;
            }
            commands.push(Command::Insert(ordered));
        }
        self.commit(3, &board::snapshot(&self.scene).map_err(error)?)?;
        if commands.is_empty() {
            self.undo.clear();
        }
        Ok(Completion::Imported(
            commands,
            self.sources.clone(),
            skipped,
        ))
    }
    fn request(&mut self, request: Request) -> io::Result<Option<Completion>> {
        if self.poisoned {
            return Err(error(
                "Journal write failed; restart and recover before editing",
            ));
        }
        match request {
            Request::Apply(edit) => {
                let (command, source) = *edit;
                let (inverse, done) = self.apply(command, source)?;
                match &mut self.batch {
                    Some(group) => group.push(inverse),
                    None => self.push_undo(Step::Single(Box::new(inverse))),
                }
                self.redo.clear();
                Ok(Some(done))
            }
            Request::ApplyBatch(batch) => {
                if let Some((Command::Insert(first), _)) = batch.first()
                    && let Some(hash) = first.blob()
                    && batch.iter().all(|(command, _)| {
                        matches!(command,
                        Command::Insert(item) if item.parent.is_none()
                            && item.pdf_index().is_some() && item.blob() == Some(hash))
                    })
                {
                    return self.apply_pdf_batch(batch, hash).map(Some);
                }
                let mut inverses = Vec::with_capacity(batch.len());
                let mut commands = Vec::with_capacity(batch.len());
                let mut sources = Vec::new();
                let last = batch.len().saturating_sub(1);
                for (index, (command, source)) in batch.into_iter().enumerate() {
                    // One sync covers every preceding record before the batch is acknowledged.
                    let (inverse, done) = self.apply_command(command, source, index == last)?;
                    inverses.push(inverse);
                    if let Completion::Applied(command, source) = done {
                        commands.push(command);
                        if let Some(s) = source {
                            sources.push(s);
                        }
                    }
                }
                if !inverses.is_empty() {
                    if let Some(group) = &mut self.batch {
                        group.extend(inverses);
                    } else {
                        self.push_undo(Step::Group(inverses));
                    }
                }
                self.redo.clear();
                Ok(Some(Completion::AppliedBatch(commands, sources)))
            }
            Request::BeginBatch => {
                self.batch.get_or_insert_with(Vec::new);
                Ok(None)
            }
            Request::EndBatch => {
                if let Some(group) = self.batch.take()
                    && !group.is_empty()
                {
                    self.push_undo(Step::Group(group));
                }
                Ok(None)
            }
            Request::Undo => {
                let step = self
                    .undo
                    .pop_back()
                    .ok_or_else(|| error("Nothing to undo"))?;
                Ok(Some(self.replay_undo(step)?))
            }
            Request::Redo => {
                let step = self
                    .redo
                    .pop_back()
                    .ok_or_else(|| error("Nothing to redo"))?;
                Ok(Some(self.replay_redo(step)?))
            }
            Request::Export(super::export::Target::Info { id, point }) => {
                let info = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    super::export::pixel_info(&self.storage, &self.scene, &self.sources, id, point)
                }))
                .map_err(|_| error("Export decoder panicked"))??;
                Ok(Some(Completion::PixelInfo(info)))
            }
            Request::Export(super::export::Target::Gamut { image: id, card }) => {
                let gamut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    super::export::gamut(&self.storage, &self.scene, &self.sources, id)
                }))
                .map_err(|_| error("Export decoder panicked"))??;
                Ok(Some(Completion::Gamut(gamut, card)))
            }
            Request::Export(super::export::Target::NoteFile(path)) => {
                use super::export::SourceOutcome;
                let outcome = if path.is_absolute() && path.is_file() {
                    super::viewer::reveal(&path)?;
                    SourceOutcome::Shown
                } else {
                    SourceOutcome::Missing(path.display().to_string())
                };
                Ok(Some(Completion::Source(outcome)))
            }
            Request::Export(super::export::Target::Source(id)) => Ok(Some(Completion::Source(
                super::export::open_source(&self.scene, id)?,
            ))),
            Request::Export(target) => {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    super::export::run(
                        &self.storage,
                        &self.scene,
                        &self.sources,
                        target,
                        &mut self.clipboard,
                    )
                }))
                .map_err(|_| error("Export decoder panicked"))??;
                Ok(Some(Completion::Exported(result)))
            }
            Request::Save(path) => {
                let backup = super::library::backups_enabled(&self.storage, &path).unwrap_or_else(|error| {
                    tracing::warn!(%error, "backup preference unreadable; saving without a new backup");
                    false
                });
                Ok(Some(self.save(path, backup)?))
            }
            Request::Autosave(path) => Ok(Some(self.save(path, false)?)),
            Request::Open(path) => Ok(Some(self.open(path)?)),
            Request::OpenSnapshot(path) => Ok(Some(self.open_from(
                path.clone(),
                Some(path),
                false,
                true,
                None,
            )?)),
            Request::OpenInteractive {
                path,
                allow_copy,
                cancel,
            } => Ok(Some(self.open_from(
                path.clone(),
                Some(path),
                false,
                allow_copy,
                Some(&cancel),
            )?)),
            Request::OpenBackup(path) => Ok(Some(self.open_from(path, None, true, false, None)?)),
            Request::Restore(path) => {
                let directory = recovery::validate(&self.storage, &path)?;
                if directory == self.storage.recovery_directory()? {
                    return Err(error("Cannot restore the active journal"));
                }
                let _guard = recovery::lock(&path)?;
                let destination = recovery::destination(&path).unwrap_or_else(|error| {
                    tracing::warn!(%error, "recovery destination unavailable; restoring as an unnamed board");
                    None
                });
                let completion = self.open_from(path.clone(), destination, true, false, None)?;
                // Keep the source bytes even when a damaged tail was only partially recoverable.
                let archive = directory.join(format!("restored-{}.moth", uuid::Uuid::now_v7()));
                if let Err(error) =
                    std::fs::rename(path, archive).and_then(|()| sync_directory(&directory))
                {
                    tracing::warn!(%error, "restored recovery journal archival failed");
                }
                Ok(Some(completion))
            }
            Request::DiscardRecovery(path) => {
                let directory = recovery::validate(&self.storage, &path)?;
                if directory == self.storage.recovery_directory()? {
                    return Err(error("Cannot discard the active journal"));
                }
                let _guard = recovery::lock(&path)?;
                std::fs::remove_dir_all(directory)?;
                Ok(Some(Completion::RecoveryDiscarded(path)))
            }
            Request::ImportBee(path) | Request::ImportPur(path) => {
                let result = self.import_foreign(path)?;
                self.redo.clear();
                Ok(Some(result))
            }
            Request::OriginalGeometry { ids, mode } => {
                let commands = super::export::image_geometry(
                    &self.storage,
                    &self.scene,
                    &self.sources,
                    &ids,
                    mode,
                )?;
                self.request(Request::ApplyBatch(
                    commands.into_iter().map(|c| (c, None)).collect(),
                ))
            }
            Request::References(path, data) => {
                let result = match data {
                    Some(data) => data.save(&self.storage, &path).map(|()| data),
                    None => super::library::references::References::load(&self.storage, &path)
                        .map(Box::new),
                };
                Ok(Some(Completion::References(result)))
            }
            Request::Preferences(values) => {
                super::settings::save_all(&self.storage.base_directory()?, &values)?;
                if let Some(value) = values.get("undo_limit") {
                    self.undo_limit = value
                        .parse::<usize>()
                        .ok()
                        .filter(|n| *n <= 4096)
                        .unwrap_or(256);
                    self.undo
                        .drain(..self.undo.len().saturating_sub(self.undo_limit));
                    self.redo
                        .drain(..self.redo.len().saturating_sub(self.undo_limit));
                }
                Ok(Some(Completion::SettingsSaved))
            }
            Request::SaveSettings(code) => {
                let directory = self.storage.base_directory()?;
                super::settings::save(&directory, "language", &code)?;
                Ok(Some(Completion::SettingsSaved))
            }
        }
    }
    /// Re-applies a popped undo step, producing the matching redo step.
    fn replay_undo(&mut self, step: Step) -> io::Result<Completion> {
        match step {
            Step::Single(command) => {
                let (inverse, done) = self.apply(*command, None)?;
                self.redo.push_back(Step::Single(Box::new(inverse)));
                Ok(done)
            }
            Step::Group(commands) => {
                let mut inverses = Vec::with_capacity(commands.len());
                let mut applied = Vec::with_capacity(commands.len());
                let mut sources = Vec::new();
                for command in commands.into_iter().rev() {
                    let (inverse, done) = self.apply(command, None)?;
                    inverses.push(inverse);
                    if let Completion::Applied(command, source) = done {
                        applied.push(command);
                        if let Some(s) = source {
                            sources.push(s);
                        }
                    }
                }
                self.redo.push_back(Step::Group(inverses));
                Ok(Completion::AppliedBatch(applied, sources))
            }
        }
    }
    /// Re-applies a popped redo step, producing the matching undo step.
    fn replay_redo(&mut self, step: Step) -> io::Result<Completion> {
        match step {
            Step::Single(command) => {
                let (inverse, done) = self.apply(*command, None)?;
                self.push_undo(Step::Single(Box::new(inverse)));
                Ok(done)
            }
            Step::Group(commands) => {
                let mut inverses = Vec::with_capacity(commands.len());
                let mut applied = Vec::with_capacity(commands.len());
                let mut sources = Vec::new();
                for command in commands.into_iter().rev() {
                    let (inverse, done) = self.apply(command, None)?;
                    inverses.push(inverse);
                    if let Completion::Applied(command, source) = done {
                        applied.push(command);
                        if let Some(s) = source {
                            sources.push(s);
                        }
                    }
                }
                self.push_undo(Step::Group(inverses));
                Ok(Completion::AppliedBatch(applied, sources))
            }
        }
    }
}
fn recent(directory: &std::path::Path, path: Option<PathBuf>) -> io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(directory)?;
    let catalog = directory.join("recent.txt");
    let read_catalog = || -> io::Result<String> {
        let mut text = String::new();
        File::open(&catalog)?
            .take(64 * 1024)
            .read_to_string(&mut text)?;
        Ok(text)
    };
    let mut entries: Vec<_> = match read_catalog() {
        Ok(text) => text.lines().take(20).map(PathBuf::from).collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    if let Some(path) = path
        && let Some(text) = path.to_str().filter(|s| !s.contains(['\n', '\r']))
    {
        entries.retain(|p| p != &path);
        entries.insert(0, PathBuf::from(text));
        entries.truncate(20);
        // This is a disposable catalog, never board data.
        std::fs::write(
            catalog,
            entries
                .iter()
                .filter_map(|p| p.to_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )?;
    }
    Ok(entries)
}
impl Worker {
    /// Starts storage and recovery discovery away from the event-loop thread.
    pub fn new(
        storage: Arc<DesktopStorage>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> io::Result<Self> {
        Self::start(storage, wake, true)
    }
    /// Additional tabs already have the application's recovery and recent-file catalog.
    pub fn new_tab(
        storage: Arc<DesktopStorage>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> io::Result<Self> {
        Self::start(storage, wake, false)
    }
    fn start(
        storage: Arc<DesktopStorage>,
        wake: Arc<dyn Fn() + Send + Sync>,
        discover: bool,
    ) -> io::Result<Self> {
        let (requests, rx) = crossbeam_channel::bounded(32);
        let (tx, results) = crossbeam_channel::bounded(32);
        let thread = std::thread::Builder::new()
            .name("storage".into())
            .spawn(move || {
                if discover {
                    let recovery = recovery::discover(&storage);
                    let initial = match recovery {
                        Ok(paths) => Completion::Recovery(paths),
                        Err(e) => Completion::Failed(e.to_string()),
                    };
                    if tx.send(initial).is_err() {
                        return;
                    }
                    wake();
                    if let Ok(paths) = storage
                        .base_directory()
                        .and_then(|directory| recent(&directory, None))
                    {
                        if tx.send(Completion::Recent(paths)).is_err() {
                            return;
                        }
                        wake();
                    }
                    if let Ok(preferences) = storage
                        .base_directory()
                        .and_then(|d| super::settings::load(&d))
                        && tx.send(Completion::Preferences(preferences)).is_err()
                    {
                        return;
                    }
                    let language = storage
                        .base_directory()
                        .and_then(|directory| super::settings::load(&directory))
                        .map(|settings| settings.get("language").cloned())
                        .ok()
                        .flatten()
                        .unwrap_or_else(|| super::locale::detect().to_owned());
                    if tx.send(Completion::Settings(language)).is_err() {
                        return;
                    }
                    wake();
                }
                let mut state = State {
                    #[cfg(test)]
                    commits: 0,
                    #[cfg(test)]
                    save_syncs: 0,
                    #[cfg(test)]
                    save_compactions: 0,
                    progress: Some(Progress {
                        results: tx.clone(),
                        wake: wake.clone(),
                    }),
                    destination: None,
                    storage,
                    scene: Scene::default(),
                    sources: HashMap::new(),
                    journal: None,
                    journal_guard: None,
                    blobs: HashSet::new(),
                    undo: VecDeque::new(),
                    redo: VecDeque::new(),
                    batch: None,
                    poisoned: false,
                    clipboard: None,
                    undo_limit: 256,
                    thumbnails: Default::default(),
                };
                state.undo_limit = state
                    .storage
                    .base_directory()
                    .and_then(|d| super::settings::load(&d))
                    .ok()
                    .and_then(|m| m.get("undo_limit").and_then(|s| s.parse::<usize>().ok()))
                    .filter(|n| *n <= 4096)
                    .unwrap_or(256);
                while let Ok(request) = rx.recv() {
                    match state.request(request) {
                        Ok(Some(result)) => {
                            if tx.send(result).is_err() {
                                break;
                            }
                        }
                        Ok(None) => {}
                        Err(e) => {
                            if tx.send(Completion::Failed(e.to_string())).is_err() {
                                break;
                            }
                        }
                    }
                    wake();
                }
            })?;
        Ok(Self {
            requests,
            results,
            thread,
        })
    }
    /// Joins only from tools/tests, never from the event-loop thread.
    pub fn finish(self) -> io::Result<()> {
        drop(self.requests);
        drop(self.results);
        self.thread
            .join()
            .map_err(|_| error("storage worker panicked"))
    }
}

fn backup_directory(storage: &DesktopStorage, path: &std::path::Path) -> io::Result<PathBuf> {
    Ok(storage.base_directory()?.join("backups").join(
        blake3::hash(path.as_os_str().as_encoded_bytes())
            .to_hex()
            .as_str(),
    ))
}

pub(crate) fn latest_backup(
    storage: &DesktopStorage,
    path: &std::path::Path,
) -> io::Result<Option<PathBuf>> {
    let entries = match std::fs::read_dir(backup_directory(storage, path)?) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut latest = None;
    for entry in entries.take(1024) {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && path.extension().is_some_and(|e| e == "moth")
            && latest.as_ref().is_none_or(|old: &PathBuf| path > *old)
        {
            latest = Some(path);
        }
    }
    Ok(latest)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_keeps_original_destination_and_preserves_source_until_durable() {
        let mut original = state();
        let root = original.storage.base_directory().unwrap();
        std::fs::create_dir_all(&root).unwrap();
        #[cfg(unix)]
        let directory = {
            let alias = root.join("save-alias");
            std::os::unix::fs::symlink(&root, &alias).unwrap();
            alias
        };
        #[cfg(not(unix))]
        let directory = root.clone();
        let path = directory.join("Artist references.moth");
        original.save(path.clone(), true).unwrap();
        let before = std::fs::read(&path).unwrap();
        let note = Item::text(
            "unsaved note",
            Rect {
                x: 0.,
                y: 0.,
                width: 120.,
                height: 40.,
            },
            None,
        );
        original
            .request(Request::apply(Command::Insert(note.clone()), None))
            .unwrap();
        let journal = original
            .storage
            .recovery_directory()
            .unwrap()
            .join("board.moth");
        let mut restored = state();
        restored.storage = Arc::new(DesktopStorage::in_directory(root.clone()));
        assert!(
            restored.request(Request::Restore(journal.clone())).is_err(),
            "live journals must remain untouched"
        );
        assert!(journal.is_file());
        // A child between fork and exec can still hold the destination descriptor.
        #[cfg(unix)]
        let inherited = original
            .destination
            .as_ref()
            .unwrap()
            .lock
            .try_clone()
            .unwrap();
        drop(original);
        let completion = restored.request(Request::Restore(journal.clone())).unwrap();
        #[cfg(unix)]
        drop(inherited);
        let canonical = path.canonicalize().unwrap();
        assert!(
            matches!(completion, Some(Completion::Opened(_, _, true, Some(ref destination))) if destination == &canonical)
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "restore must not write the original file"
        );
        assert_eq!(restored.scene.get(note.id), Some(&note));
        assert!(
            !journal.exists(),
            "restored journals must not be offered again"
        );
        assert!(
            std::fs::read_dir(journal.parent().unwrap())
                .unwrap()
                .any(|entry| entry
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "moth")),
            "the original journal bytes stay archived"
        );
        restored.save(path.clone(), true).unwrap();
        let loaded = board::read(&mut File::open(&path).unwrap()).unwrap();
        assert_eq!(loaded.scene.get(note.id), Some(&note));
        drop(restored);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn corrupt_recovery_metadata_restores_unnamed_without_touching_the_original() {
        let mut original = state();
        let root = original.storage.base_directory().unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("original.moth");
        original.save(path.clone(), true).unwrap();
        let journal = original
            .storage
            .recovery_directory()
            .unwrap()
            .join("board.moth");
        let bytes = std::fs::read(&journal).unwrap();
        drop(original);
        std::fs::write(
            journal.parent().unwrap().join("destination"),
            b"torn metadata",
        )
        .unwrap();
        let mut restored = state();
        restored.storage = Arc::new(DesktopStorage::in_directory(root.clone()));
        assert!(
            restored
                .request(Request::DiscardRecovery(path.clone()))
                .is_err()
        );
        assert!(path.is_file());
        assert!(matches!(
            restored.request(Request::Restore(journal.clone())).unwrap(),
            Some(Completion::Opened(_, _, true, None))
        ));
        let archived = std::fs::read_dir(journal.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "moth")
            })
            .unwrap();
        assert_eq!(std::fs::read(archived).unwrap(), bytes);
        assert!(path.is_file());
        let live = restored
            .storage
            .recovery_directory()
            .unwrap()
            .join("board.moth");
        assert!(
            restored
                .request(Request::DiscardRecovery(live.clone()))
                .is_err()
        );
        assert!(live.is_file());
        drop(restored);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn tabs_cannot_save_over_an_unopened_or_already_owned_board() {
        let mut first = state();
        let directory = first.storage.base_directory().unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("owned.moth");
        first.save(path.clone(), true).unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut second = state();
        assert!(second.save(path.clone(), true).is_err());
        assert!(second.open(path.clone()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        drop(first);
        second.open(path.clone()).unwrap();
        second.save(path.clone(), true).unwrap();
    }
    #[test]
    fn optional_backups_rotate_and_open_as_independent_unsaved_boards() {
        let mut writer = state();
        let root = writer.storage.base_directory().unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.moth");
        std::fs::write(&source, include_bytes!("../../../corpus/moth/v7.moth")).unwrap();
        writer.request(Request::Open(source)).unwrap();
        let path = root.join("saved.moth");
        writer.request(Request::Save(path.clone())).unwrap();
        writer.request(Request::Save(path.clone())).unwrap();
        assert!(
            latest_backup(&writer.storage, &path).unwrap().is_none(),
            "default is off"
        );
        super::super::settings::save(&root, "backup_copies", "true").unwrap();
        for _ in 0..5 {
            writer.request(Request::Save(path.clone())).unwrap();
        }
        assert_eq!(
            std::fs::read_dir(backup_directory(&writer.storage, &path).unwrap())
                .unwrap()
                .count(),
            3
        );
        let backup = latest_backup(&writer.storage, &path).unwrap().unwrap();
        let bytes = std::fs::read(&backup).unwrap();
        let saved = std::fs::read(&path).unwrap();
        let mut recovered = state();
        let recovered_root = recovered.storage.base_directory().unwrap();
        assert!(matches!(
            recovered
                .request(Request::OpenBackup(backup.clone()))
                .unwrap(),
            Some(Completion::Opened(_, _, true, None))
        ));
        assert!(recovered.destination.is_none());
        assert_eq!(recovered.scene.len(), writer.scene.len());
        for item in writer.scene.items() {
            assert_eq!(recovered.scene.get(item.id), Some(item));
        }
        assert_eq!(recovered.sources.len(), writer.sources.len());
        for handle in recovered.sources.values() {
            let mut file = recovered.storage.open(*handle).unwrap();
            let mut original = Vec::new();
            file.read_to_end(&mut original).unwrap();
            assert!(!original.is_empty());
        }
        recovered
            .request(Request::Save(root.join("restored.moth")))
            .unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(), bytes);
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        drop(writer);
        drop(recovered);
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(recovered_root).unwrap();
    }
    fn state() -> State {
        State {
            commits: 0,
            save_syncs: 0,
            save_compactions: 0,
            progress: None,
            destination: None,
            storage: Arc::new(DesktopStorage::in_directory(
                std::env::temp_dir().join(format!("mothref-board-test-{}", uuid::Uuid::now_v7())),
            )),
            scene: Scene::default(),
            sources: HashMap::new(),
            journal: None,
            journal_guard: None,
            blobs: HashSet::new(),
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            batch: None,
            poisoned: false,
            clipboard: None,
            undo_limit: 256,
            thumbnails: Default::default(),
        }
    }
    /// The corpus board with every item kind, grouped and loose, survives each path
    /// that rebuilds a board from inserts: open, save and reopen, and recovery
    /// after the process dies. Item kinds that link items must be added to it.
    #[test]
    fn every_rebuild_path_keeps_every_item_kind() {
        let bytes = include_bytes!("../../../corpus/moth/v17.moth");
        let expected = board::read(&mut std::io::Cursor::new(&bytes[..])).unwrap();
        assert!(expected.scene.items().any(|i| i.parent.is_some()));
        assert!(
            expected
                .scene
                .items()
                .any(|i| i.transform.composition.enabled)
        );
        assert!(
            expected
                .scene
                .items()
                .any(|i| i.parent.is_none() && i.blob().is_some())
        );
        let same = |scene: &Scene, path: &str| {
            assert_eq!(scene.len(), expected.scene.len(), "{path}");
            for item in expected.scene.items() {
                assert_eq!(scene.get(item.id), Some(item), "{path}");
            }
        };
        let mut first = state();
        let directory = first.storage.base_directory().unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        let (source, copy) = (directory.join("all.moth"), directory.join("copy.moth"));
        std::fs::write(&source, bytes).unwrap();
        let handle = first.storage.register(source.clone()).unwrap();
        board::compact(first.storage.as_ref(), handle).unwrap();
        first.request(Request::OpenSnapshot(source)).unwrap();
        same(&first.scene, "open");
        first.request(Request::Save(copy.clone())).unwrap();
        first.journal = None;
        first.journal_guard = None;
        first.storage.discard().unwrap();
        drop(first);

        let mut second = state();
        second.request(Request::Open(copy)).unwrap();
        same(&second.scene, "save and reopen");
        // The process dies with the board open: its journal is all that is left.
        let root = second.storage.base_directory().unwrap();
        drop(second);
        // A new session on the same data directory, as after a restart.
        let mut restored = state();
        restored.storage = Arc::new(DesktopStorage::in_directory(root));
        let recovery = recovery::discover(&restored.storage).unwrap();
        assert_eq!(recovery.len(), 1);
        restored
            .request(Request::Restore(recovery[0].journal.clone()))
            .unwrap();
        same(&restored.scene, "recovery");
        restored.journal = None;
        restored.journal_guard = None;
        restored.storage.discard().unwrap();
    }
    /// Timed saves checkpoint the board but leave the backups to deliberate saves:
    /// copying the whole file every few seconds would be slow and would push the
    /// backups of real saves out of the three kept.
    #[test]
    fn autosave_checkpoints_without_a_backup() {
        let mut state = state();
        let directory = state.storage.base_directory().unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("timed.moth");
        let note = Item::text(
            "note",
            Rect {
                x: 0.,
                y: 0.,
                width: 120.,
                height: 40.,
            },
            None,
        );
        state
            .request(Request::apply(Command::Insert(note.clone()), None))
            .unwrap();
        state.request(Request::Save(path.clone())).unwrap();
        let backups = || {
            let folder = directory.join("backups").join(
                blake3::hash(path.as_os_str().as_encoded_bytes())
                    .to_hex()
                    .as_str(),
            );
            std::fs::read_dir(folder).map_or(0, |entries| entries.count())
        };
        let moved = Rect {
            x: 50.,
            ..note.rect
        };
        state
            .request(Request::apply(
                Command::SetRect {
                    id: note.id,
                    rect: moved,
                },
                None,
            ))
            .unwrap();
        state.request(Request::Autosave(path.clone())).unwrap();
        assert_eq!(backups(), 0);
        let saved = board::read(&mut File::open(&path).unwrap()).unwrap();
        assert_eq!(saved.scene.get(note.id).unwrap().rect, moved);
        super::super::settings::save(&directory, "backup_copies", "true").unwrap();
        state.request(Request::Save(path.clone())).unwrap();
        assert_eq!(backups(), 1);
        state.journal = None;
        state.journal_guard = None;
        state.storage.discard().unwrap();
    }
    #[test]
    fn saving_schema_three_atomically_upgrades_appearance() {
        let mut state = state();
        let path = state.storage.base_directory().unwrap().join("old.moth");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, include_bytes!("../../../corpus/moth/v3.moth")).unwrap();
        state.request(Request::Open(path.clone())).unwrap();
        let original = state.scene.items().next().unwrap().clone();
        let transform = moth_scene::Transform {
            opacity: 0.25,
            grayscale: true,
            ..original.transform
        };
        state
            .request(Request::apply(
                Command::SetTransform {
                    id: original.id,
                    transform,
                },
                None,
            ))
            .unwrap();
        state.request(Request::Save(path.clone())).unwrap();
        assert_eq!(std::fs::read(&path).unwrap()[4], board::SCHEMA);
        let loaded = board::read(&mut File::open(path).unwrap()).unwrap();
        assert_eq!(loaded.scene.get(original.id).unwrap().transform, transform);
        state.journal = None;
        state.journal_guard = None;
        state.storage.discard().unwrap();
    }
    #[test]
    fn journal_undo_redo_save_open_and_compact() {
        let mut state = state();
        super::super::settings::save(
            &state.storage.base_directory().unwrap(),
            "backup_copies",
            "true",
        )
        .unwrap();
        let handle = state.storage.stage_rgba(1, 1, &[1, 2, 3, 255]).unwrap();
        let mut bytes = Vec::new();
        state
            .storage
            .open(handle)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        let item = moth_scene::Item::image(
            blake3::hash(&bytes),
            moth_scene::Rect {
                x: 1.,
                y: 2.,
                width: 3.,
                height: 4.,
            },
            None,
        );
        state
            .request(Request::apply(Command::Insert(item.clone()), Some(handle)))
            .unwrap();
        let journal = state
            .storage
            .recovery_directory()
            .unwrap()
            .join("board.moth");
        assert_eq!(
            board::read(&mut File::open(&journal).unwrap())
                .unwrap()
                .scene
                .get(item.id),
            Some(&item)
        );
        state.request(Request::Undo).unwrap();
        assert!(state.scene.is_empty());
        state.request(Request::Redo).unwrap();
        assert_eq!(state.scene.get(item.id), Some(&item));
        let path = state
            .storage
            .recovery_directory()
            .unwrap()
            .join("saved.moth");
        state.request(Request::Save(path.clone())).unwrap();
        state.request(Request::Undo).unwrap();
        state.request(Request::Save(path.clone())).unwrap();
        assert!(
            board::read(&mut File::open(&path).unwrap())
                .unwrap()
                .scene
                .is_empty()
        );
        state.request(Request::Redo).unwrap();
        state.request(Request::Save(path.clone())).unwrap();
        // Every save ends with the preview the library reads without opening the board.
        let preview = board::peek_preview(&mut File::open(&path).unwrap())
            .unwrap()
            .expect("a saved board ends with its preview");
        assert_eq!(preview.items, 1);
        assert!(preview.composite().is_some());
        assert_eq!(
            (preview.thumbnails[0].width, preview.thumbnails[0].height),
            (192, 256)
        );
        let old_size = std::fs::metadata(&path).unwrap().len();
        let h = state.storage.register(path.clone()).unwrap();
        board::compact(state.storage.as_ref(), h).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() < old_size);
        // Reopening belongs to a new session after the writer releases the destination.
        drop(state.destination.take());
        let mut loaded = self::state();
        assert!(matches!(
            loaded.request(Request::Open(path.clone())),
            Ok(Some(Completion::Opened(_, _, false, _)))
        ));
        assert_eq!(loaded.scene.get(item.id), Some(&item));
        let backup_directory = state
            .storage
            .base_directory()
            .unwrap()
            .join("backups")
            .join(
                blake3::hash(path.as_os_str().as_encoded_bytes())
                    .to_hex()
                    .as_str(),
            );
        state.journal = None;
        state.journal_guard = None;
        loaded.journal = None;
        loaded.journal_guard = None;
        state.storage.discard().unwrap();
        assert!(
            backup_directory.is_dir(),
            "explicit close must preserve backups"
        );
        assert!(std::fs::read_dir(&backup_directory).unwrap().count() <= 3);
        std::fs::remove_dir_all(backup_directory).unwrap();
        loaded.storage.discard().unwrap();
        std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
        std::fs::remove_dir_all(loaded.storage.base_directory().unwrap()).unwrap();
    }
    #[test]
    fn pur_import_recovers_originals_and_undoes_as_one_step() {
        for name in ["v1.10-redbar.pur", "v2.1-redbar.pur"] {
            let mut state = state();
            let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../corpus/pur")
                .join(name);
            assert!(matches!(
                state.request(Request::ImportPur(fixture)).unwrap(),
                Some(Completion::Imported(_, _, 0))
            ));
            let before = board::snapshot(&state.scene).unwrap();
            let journal = state
                .storage
                .recovery_directory()
                .unwrap()
                .join("board.moth");
            let recovered = board::read(&mut File::open(&journal).unwrap()).unwrap();
            assert_eq!(board::snapshot(&recovered.scene).unwrap(), before);
            assert_eq!(recovered.blobs.len(), 1);
            let image = state.scene.items().next().unwrap();
            let hash = image.blob().unwrap();
            let mut original = Vec::new();
            state
                .storage
                .open(state.sources[&hash])
                .unwrap()
                .read_to_end(&mut original)
                .unwrap();
            assert_eq!(original.len(), 157);
            assert_eq!(blake3::hash(&original), hash);
            assert_eq!(state.undo.len(), 1);
            state.request(Request::Undo).unwrap();
            assert!(state.scene.is_empty());
            state.request(Request::Redo).unwrap();
            assert_eq!(board::snapshot(&state.scene).unwrap(), before);
            state.journal = None;
            state.journal_guard = None;
            state.storage.discard().unwrap();
            std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
        }
    }

    #[test]
    fn conversion_crash_writer() {
        let Some(root) = std::env::var_os("MOTHREF_CONVERSION_CRASH_ROOT") else {
            return;
        };
        let source = PathBuf::from(std::env::var_os("MOTHREF_CONVERSION_SOURCE").unwrap());
        let mut state = state();
        state.storage = Arc::new(DesktopStorage::in_directory(PathBuf::from(&root)));
        let request = if source.extension().unwrap() == "bee" {
            Request::ImportBee(source)
        } else {
            Request::ImportPur(source)
        };
        state.request(request).unwrap();
        let item = state.scene.items().next().unwrap().clone();
        state
            .request(Request::apply(
                Command::SetRect {
                    id: item.id,
                    rect: Rect {
                        x: 123.,
                        ..item.rect
                    },
                },
                None,
            ))
            .unwrap();
        std::fs::write(PathBuf::from(root).join("ready"), b"durable").unwrap();
        loop {
            std::thread::park();
        }
    }

    #[test]
    fn conversion_recovers_after_process_is_killed() {
        for fixture in ["bee/tiny.bee", "pur/v2.1-redbar.pur"] {
            let mut restored = state();
            let root = restored.storage.base_directory().unwrap();
            let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../corpus")
                .join(fixture);
            let before = std::fs::read(&source).unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "boards::tests::conversion_crash_writer",
                    "--nocapture",
                ])
                .env("MOTHREF_CONVERSION_CRASH_ROOT", &root)
                .env("MOTHREF_CONVERSION_SOURCE", &source)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !root.join("ready").exists() && std::time::Instant::now() < deadline {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let ready = root.join("ready").exists();
            let _ = child.kill();
            child.wait().unwrap();
            assert!(
                ready,
                "child must finish durable import before being killed"
            );
            let recovery = recovery::discover(&restored.storage).unwrap();
            assert_eq!(recovery.len(), 1);
            restored
                .request(Request::Restore(recovery[0].journal.clone()))
                .unwrap();
            assert!(restored.destination.is_none());
            assert!(restored.scene.items().any(|item| item.rect.x == 123.));
            for (hash, handle) in &restored.sources {
                assert_eq!(
                    blake3::hash(&restored.original(*hash, *handle).unwrap()),
                    *hash
                );
            }
            restored.save(root.join("recovered.moth"), true).unwrap();
            assert_eq!(std::fs::read(source).unwrap(), before);
            restored.journal = None;
            restored.journal_guard = None;
            restored.storage.discard().unwrap();
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn board_admission_is_independent_of_image_limits() {
        let mut imported = state();
        let directory = imported.storage.base_directory().unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        let source = directory.join("large.bee");
        std::fs::write(&source, include_bytes!("../../../corpus/bee/tiny.bee")).unwrap();
        let file = OpenOptions::new().write(true).open(&source).unwrap();
        file.set_len(moth_io::MAX_INPUT_BYTES + 4096).unwrap();
        drop(file);
        imported
            .request(Request::ImportBee(source.clone()))
            .unwrap();
        assert!(!imported.scene.is_empty());
        let mut oversized = state();
        std::fs::create_dir_all(oversized.storage.base_directory().unwrap()).unwrap();
        let file = OpenOptions::new().write(true).open(&source).unwrap();
        file.set_len(4 * 1024 * 1024 * 1024 + 1).unwrap();
        drop(file);
        assert!(oversized.request(Request::ImportBee(source)).is_err());
        let source = directory.join("large.moth");
        let file = File::create(&source).unwrap();
        file.set_len(8 * 1024 * 1024 * 1024 + 1).unwrap();
        drop(file);
        assert!(oversized.open(source).is_err());
        for mut state in [oversized, imported] {
            state.journal = None;
            state.journal_guard = None;
            state.storage.discard().unwrap();
            std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
        }
    }

    #[test]
    fn conversion_saves_reopens_and_never_changes_the_source() {
        for fixture in ["bee/tiny.bee", "pur/v2.1-redbar.pur"] {
            let mut imported = state();
            let directory = imported.storage.base_directory().unwrap();
            std::fs::create_dir_all(&directory).unwrap();
            let source = directory.join(std::path::Path::new(fixture).file_name().unwrap());
            let bytes = std::fs::read(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../corpus")
                    .join(fixture),
            )
            .unwrap();
            std::fs::write(&source, &bytes).unwrap();
            let request = if fixture.ends_with("bee") {
                Request::ImportBee(source.clone())
            } else {
                Request::ImportPur(source.clone())
            };
            imported.request(request).unwrap();
            assert!(imported.destination.is_none());
            assert!(imported.save(source.clone(), true).is_err());
            assert_eq!(std::fs::read(&source).unwrap(), bytes);
            let mut expected: Vec<_> = imported.scene.items().cloned().collect();
            expected.sort_by_key(|item| item.id);
            let saved = directory.join("converted.moth");
            imported.save(saved.clone(), true).unwrap();
            imported.destination = None;
            let mut reopened = state();
            reopened.open(saved).unwrap();
            let mut actual: Vec<_> = reopened.scene.items().cloned().collect();
            actual.sort_by_key(|item| item.id);
            assert_eq!(actual, expected);
            for (hash, handle) in &reopened.sources {
                assert_eq!(
                    reopened.original(*hash, *handle).unwrap(),
                    imported.original(*hash, imported.sources[hash]).unwrap()
                );
            }
            assert_eq!(std::fs::read(source).unwrap(), bytes);
            for mut state in [reopened, imported] {
                state.journal = None;
                state.journal_guard = None;
                state.storage.discard().unwrap();
                std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
            }
        }
    }

    #[test]
    fn foreign_import_keeps_originals_only_in_journal() {
        for fixture in ["bee/tiny.bee", "pur/v2.1-redbar.pur"] {
            let mut state = state();
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../corpus")
                .join(fixture);
            let request = if fixture.ends_with("bee") {
                Request::ImportBee(path)
            } else {
                Request::ImportPur(path)
            };
            state.request(request).unwrap();
            let directory = state.storage.recovery_directory().unwrap();
            let originals = std::fs::read_dir(&directory)
                .unwrap()
                .map(Result::unwrap)
                .filter(|entry| entry.path().extension().is_some_and(|e| e == "source"))
                .count();
            assert_eq!(
                originals, 0,
                "originals must be read directly from the journal"
            );
            let recovered =
                board::read(&mut File::open(directory.join("board.moth")).unwrap()).unwrap();
            assert_eq!(recovered.scene.len(), state.scene.len());
            assert_eq!(recovered.blobs.len(), state.sources.len());
            state.journal = None;
            state.journal_guard = None;
            // The journal alone must suffice to reopen every original.
            let mut restored = self::state();
            restored
                .request(Request::Open(directory.join("board.moth")))
                .unwrap();
            assert_eq!(restored.scene.len(), state.scene.len());
            for (hash, handle) in &restored.sources {
                let bytes = restored.original(*hash, *handle).unwrap();
                assert_eq!(blake3::hash(&bytes), *hash);
            }
            restored.journal = None;
            restored.journal_guard = None;
            restored.storage.discard().unwrap();
            std::fs::remove_dir_all(restored.storage.base_directory().unwrap()).unwrap();
            state.storage.discard().unwrap();
            std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
        }
    }

    #[test]
    fn current_schema_snapshot_is_independent_and_keeps_edits_recoverable() {
        let mut opened = state();
        let root = opened.storage.base_directory().unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("input.moth");
        let bytes = include_bytes!("../../../corpus/moth/v7.moth");
        std::fs::write(&source, bytes).unwrap();
        let handle = opened.storage.register(source.clone()).unwrap();
        board::compact(opened.storage.as_ref(), handle).unwrap();
        let loaded = board::read(&mut File::open(&source).unwrap()).unwrap();
        let checkpoint = board::snapshot(&loaded.scene).unwrap();
        let mut file = OpenOptions::new().append(true).open(&source).unwrap();
        for _ in 0..10 {
            append_record(&mut file, 3, &checkpoint).unwrap();
        }
        file.sync_all().unwrap();
        drop(file);
        let bytes = std::fs::read(&source).unwrap();
        let probe = root.join("probe.tmp");
        let supported = snapshot::clone(&File::open(&source).unwrap(), Some(&source), &probe)
            .unwrap()
            .is_some();
        if probe.exists() {
            std::fs::remove_file(probe).unwrap();
        }
        opened
            .request(Request::OpenSnapshot(source.clone()))
            .unwrap();
        let journal = opened
            .storage
            .recovery_directory()
            .unwrap()
            .join("board.moth");
        if supported {
            assert_eq!(
                opened.commits, 0,
                "supported snapshots must avoid rebuilding the journal"
            );
            assert!(
                journal.metadata().unwrap().len() < bytes.len() as u64,
                "old layout checkpoints are trimmed from the private snapshot"
            );
            let recovered = board::read(&mut File::open(&journal).unwrap()).unwrap();
            for (hash, blob) in &loaded.blobs {
                assert_eq!(recovered.blobs[hash].offset, blob.offset);
            }
        }
        let note = Item::text(
            "after opening",
            Rect {
                x: 0.,
                y: 0.,
                width: 100.,
                height: 40.,
            },
            None,
        );
        opened
            .request(Request::apply(Command::Insert(note.clone()), None))
            .unwrap();
        assert_eq!(
            std::fs::read(&source).unwrap(),
            bytes,
            "journal appends must not modify the source"
        );
        std::fs::write(&source, b"external replacement").unwrap();
        for (hash, handle) in &opened.sources {
            assert_eq!(
                blake3::hash(&opened.original(*hash, *handle).unwrap()),
                *hash
            );
        }
        let expected: Vec<_> = opened.scene.items().cloned().collect();
        opened.journal = None;
        opened.journal_guard = None;
        opened.destination = None;
        let mut restored = state();
        let restored_root = restored.storage.base_directory().unwrap();
        restored.storage = Arc::new(DesktopStorage::in_directory(root.clone()));
        restored.request(Request::Restore(journal)).unwrap();
        for item in &expected {
            assert_eq!(restored.scene.get(item.id), Some(item));
        }
        assert_eq!(restored.scene.len(), expected.len());
        restored
            .request(Request::apply(
                Command::SetRect {
                    id: note.id,
                    rect: Rect {
                        x: 10.,
                        ..note.rect
                    },
                },
                None,
            ))
            .unwrap();
        restored.request(Request::Undo).unwrap();
        assert_eq!(restored.scene.get(note.id), Some(&note));
        let saved = root.join("saved.moth");
        restored.save(saved.clone(), false).unwrap();
        assert_eq!(
            board::read(&mut File::open(saved).unwrap())
                .unwrap()
                .scene
                .len(),
            expected.len()
        );
        assert_eq!(std::fs::read(&source).unwrap(), b"external replacement");
        drop(restored);
        drop(opened);
        std::fs::remove_dir_all(root).unwrap();
        if restored_root.exists() {
            std::fs::remove_dir_all(restored_root).unwrap();
        }
    }

    #[test]
    fn snapshot_falls_back_for_old_damaged_or_bloated_boards() {
        for case in ["old", "damaged", "bloated"] {
            let mut opened = state();
            let root = opened.storage.base_directory().unwrap();
            std::fs::create_dir_all(&root).unwrap();
            let path = root.join("input.moth");
            let mut bytes = if case == "old" {
                include_bytes!("../../../corpus/moth/v4.moth").to_vec()
            } else {
                include_bytes!("../../../corpus/moth/v7.moth").to_vec()
            };
            if case == "damaged" {
                bytes.extend_from_slice(b"torn tail");
            }
            std::fs::write(&path, &bytes).unwrap();
            if case == "bloated" {
                let loaded = board::read(&mut std::io::Cursor::new(&bytes)).unwrap();
                let mut bloated = Vec::new();
                board::initialize(&mut bloated).unwrap();
                let offset = bloated.len() as u64;
                board::append(&mut bloated, offset, 1, &vec![42; 64 * 1024]).unwrap();
                for blob in loaded.blobs.values() {
                    let offset = bloated.len() as u64;
                    board::append(
                        &mut bloated,
                        offset,
                        1,
                        &bytes[blob.offset as usize..(blob.offset + blob.length) as usize],
                    )
                    .unwrap();
                }
                let offset = bloated.len() as u64;
                board::append(
                    &mut bloated,
                    offset,
                    3,
                    &board::snapshot(&loaded.scene).unwrap(),
                )
                .unwrap();
                std::fs::write(&path, bloated).unwrap();
            }
            let mut file = File::open(&path).unwrap();
            let loaded = board::read(&mut file).unwrap();
            assert!(
                opened.snapshot(&file, Some(&path), None).unwrap().is_none(),
                "{case}"
            );
            assert!(opened.journal.is_none());
            opened.request(Request::OpenSnapshot(path)).unwrap();
            assert_eq!(opened.scene.len(), loaded.scene.len());
            let journal = opened
                .storage
                .recovery_directory()
                .unwrap()
                .join("board.moth");
            assert!(
                !board::read(&mut File::open(journal).unwrap())
                    .unwrap()
                    .recovered
            );
            assert!(
                !std::fs::read_dir(opened.storage.recovery_directory().unwrap())
                    .unwrap()
                    .any(|e| e.unwrap().path().extension().is_some_and(|x| x == "tmp"))
            );
            drop(opened);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn invalid_snapshot_input_does_not_poison_the_next_open() {
        let mut opened = state();
        let root = opened.storage.base_directory().unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("input.moth");
        let mut bytes = include_bytes!("../../../corpus/moth/v7.moth").to_vec();
        bytes[..4].copy_from_slice(b"NOPE");
        std::fs::write(&source, bytes).unwrap();
        assert!(
            opened
                .request(Request::OpenSnapshot(source.clone()))
                .is_err()
        );
        assert!(!opened.poisoned);
        assert!(opened.journal.is_none());
        std::fs::write(&source, include_bytes!("../../../corpus/moth/v7.moth")).unwrap();
        opened.request(Request::OpenSnapshot(source)).unwrap();
        assert!(!opened.scene.is_empty());
        drop(opened);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn snapshot_open_crash_writer() {
        let Some(root) = std::env::var_os("MOTHREF_SNAPSHOT_CRASH_ROOT") else {
            return;
        };
        let root = PathBuf::from(root);
        let ready = root.join("ready");
        let storage = Arc::new(DesktopStorage::in_directory(root.join("recovery")));
        let worker = Worker::new_tab(
            storage,
            Arc::new(move || {
                std::fs::write(&ready, b"durable loading batch").unwrap();
                loop {
                    std::thread::park();
                }
            }),
        )
        .unwrap();
        worker
            .requests
            .send(Request::OpenSnapshot(root.join("input.moth")))
            .unwrap();
        loop {
            std::thread::park();
        }
    }

    #[test]
    fn snapshot_open_recovers_when_killed_after_first_loading_ack() {
        for _ in 0..5 {
            let root = std::env::temp_dir()
                .join(format!("mothref-snapshot-crash-{}", uuid::Uuid::now_v7()));
            std::fs::create_dir_all(&root).unwrap();
            let source = root.join("input.moth");
            let bytes = include_bytes!("../../../corpus/moth/v7.moth");
            std::fs::write(&source, bytes).unwrap();
            let preparing = DesktopStorage::in_directory(root.join("preparing"));
            let handle = preparing.register(source.clone()).unwrap();
            board::compact(&preparing, handle).unwrap();
            let bytes = std::fs::read(&source).unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "boards::tests::snapshot_open_crash_writer",
                    "--nocapture",
                ])
                .env("MOTHREF_SNAPSHOT_CRASH_ROOT", &root)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !root.join("ready").exists() && std::time::Instant::now() < deadline {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let ready = root.join("ready").exists();
            let _ = child.kill();
            child.wait().unwrap();
            assert!(ready, "child must publish durable loading progress");
            let storage = DesktopStorage::in_directory(root.join("recovery"));
            let journals = recovery::discover(&storage).unwrap();
            assert_eq!(journals.len(), 1);
            let recovered = board::read(&mut File::open(&journals[0].journal).unwrap()).unwrap();
            assert!(!recovered.scene.is_empty());
            for item in recovered.scene.items() {
                if let Some(hash) = item.blob() {
                    assert!(recovered.blobs.contains_key(&hash));
                }
            }
            assert_eq!(std::fs::read(source).unwrap(), bytes);
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    #[test]
    fn cancel_open_stops_after_first_progress_batch() {
        let mut state = state();
        let directory = state.storage.base_directory().unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("input.moth");
        std::fs::write(&path, include_bytes!("../../../corpus/moth/v17.moth")).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (results, _progress) = crossbeam_channel::bounded(32);
        state.progress = Some(Progress {
            results,
            wake: Arc::new(move || flag.store(true, Ordering::Relaxed)),
        });
        let result = state.request(Request::OpenInteractive {
            path,
            allow_copy: false,
            cancel,
        });
        assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::Interrupted));
        assert_eq!(state.scene.len(), 1);
        drop(state);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn opening_reads_originals_from_its_own_journal() {
        let mut state = state();
        let directory = state.storage.base_directory().unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("input.moth");
        std::fs::write(&path, include_bytes!("../../../corpus/moth/v4.moth")).unwrap();
        let (results, progress) = crossbeam_channel::bounded(32);
        state.progress = Some(Progress {
            results,
            wake: Arc::new(|| {}),
        });
        state.open(path.clone()).unwrap();
        assert!(
            matches!(progress.try_recv().unwrap(), Completion::Loading { commands, sources, bounds: Some(_) }
            if commands.len() == 1 && sources.len() == 1)
        );
        let items: Vec<_> = state.scene.items().cloned().collect();
        let assert_scene = |scene: &Scene| {
            assert_eq!(scene.len(), items.len());
            for item in &items {
                assert_eq!(scene.get(item.id), Some(item));
            }
        };
        let recovery = state.storage.recovery_directory().unwrap();
        let mut entries: Vec<_> = std::fs::read_dir(&recovery)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        entries.sort();
        assert_eq!(
            entries,
            ["active", "board.moth", "destination"],
            "opening keeps only the journal and its session metadata, without duplicating originals"
        );
        // Reads must survive replacement/compaction of the opened board.
        let handle = state.storage.register(path.clone()).unwrap();
        board::compact(state.storage.as_ref(), handle).unwrap();
        std::fs::remove_file(&path).unwrap();
        for (hash, handle) in &state.sources {
            assert_eq!(
                blake3::hash(&state.original(*hash, *handle).unwrap()),
                *hash
            );
        }
        let image = items.iter().find(|item| item.blob().is_some()).unwrap();
        let exported = directory.join("original.png");
        state
            .request(Request::Export(super::super::export::Target::Original {
                overwrite: false,
                path: exported.clone(),
                id: image.id,
            }))
            .unwrap();
        assert_eq!(
            blake3::hash(&std::fs::read(exported).unwrap()),
            image.blob().unwrap()
        );
        let output = directory.join("saved.moth");
        state.save(output.clone(), true).unwrap();
        let saved = board::read(&mut File::open(output).unwrap()).unwrap();
        assert_scene(&saved.scene);
        // Recovery itself must also open without any loose original files.
        state.journal = None;
        state.journal_guard = None;
        let mut restored = self::state();
        restored.open(recovery.join("board.moth")).unwrap();
        assert_scene(&restored.scene);
        for (hash, handle) in &restored.sources {
            assert_eq!(
                blake3::hash(&restored.original(*hash, *handle).unwrap()),
                *hash
            );
        }
        restored.journal = None;
        restored.journal_guard = None;
        restored.storage.discard().unwrap();
        std::fs::remove_dir_all(restored.storage.base_directory().unwrap()).unwrap();
        state.storage.discard().unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn bee_import_journals_embedded_images_and_notes() {
        let mut state = state();
        let fixture = std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../corpus/bee/tiny.bee"
        ));
        let (image_rect, note) = match state.request(Request::ImportBee(fixture)).unwrap() {
            Some(Completion::Imported(commands, sources, skipped)) => {
                assert_eq!(commands.len(), 2);
                assert_eq!(sources.len(), 1);
                assert_eq!(skipped, 0);
                let image = state.scene.items().find(|i| i.blob().is_some()).unwrap();
                let note = state
                    .scene
                    .items()
                    .find(|i| i.note().is_some())
                    .map(|i| (i.rect.x, i.rect.y, i.note().unwrap().to_owned()))
                    .unwrap();
                (image.rect, note)
            }
            _ => panic!("expected an import completion"),
        };
        assert_eq!(
            (
                image_rect.x,
                image_rect.y,
                image_rect.width,
                image_rect.height
            ),
            (10., 20., 2., 1.)
        );
        assert_eq!((note.0, note.1), (30., 40.));
        assert_eq!(note.2, "hi");
        // Every embedded original is journaled before it is acknowledged.
        let journal = state
            .storage
            .recovery_directory()
            .unwrap()
            .join("board.moth");
        let recovered = board::read(&mut File::open(journal).unwrap()).unwrap();
        assert_eq!(recovered.scene.len(), 2);
        assert!(recovered.scene.items().any(|i| i.note() == Some("hi")));
        state.journal = None;
        state.journal_guard = None;
        state.storage.discard().unwrap();
        std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
    }

    #[test]
    fn bee_import_applies_rotation_flip_and_scale() {
        let mut state = state();
        let fixture = std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../corpus/bee/transforms.bee"
        ));
        match state.request(Request::ImportBee(fixture)).unwrap() {
            Some(Completion::Imported(commands, _, skipped)) => {
                assert_eq!(commands.len(), 2);
                assert_eq!(skipped, 0);
            }
            _ => panic!("expected an import completion"),
        }
        let image = state.scene.items().find(|i| i.blob().is_some()).unwrap();
        assert!((image.transform.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert_eq!(image.transform.flip, [true, false]);
        assert_eq!((image.rect.width, image.rect.height), (8.0, 4.0));
        let note = state.scene.items().find(|i| i.note().is_some()).unwrap();
        assert!((note.transform.rotation - std::f32::consts::FRAC_PI_4).abs() < 1e-5);
        assert_eq!(note.transform.flip, [true, false]);
        let [w, h] = moth_scene::note_size("note");
        assert_eq!((note.rect.width, note.rect.height), (w * 1.5, h * 1.5));
        state.journal = None;
        state.journal_guard = None;
        state.storage.discard().unwrap();
        std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
    }

    #[test]
    fn failed_journal_write_stops_mutations_and_preserves_last_board() {
        let mut state = state();
        let handle = state.storage.stage_rgba(1, 1, &[4, 5, 6, 255]).unwrap();
        let mut bytes = Vec::new();
        state
            .storage
            .open(handle)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        let item = moth_scene::Item::image(
            blake3::hash(&bytes),
            moth_scene::Rect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
            None,
        );
        state
            .request(Request::apply(Command::Insert(item.clone()), Some(handle)))
            .unwrap();
        let path = state
            .storage
            .recovery_directory()
            .unwrap()
            .join("board.moth");
        state.journal = Some(File::open(&path).unwrap());
        assert!(
            state
                .request(Request::apply(Command::Remove(item.id), None))
                .is_err()
        );
        assert!(state.poisoned);
        assert_eq!(state.scene.get(item.id), Some(&item));
        assert!(state.request(Request::Undo).is_err());
        assert_eq!(
            board::read(&mut File::open(path).unwrap())
                .unwrap()
                .scene
                .get(item.id),
            Some(&item)
        );
        state.journal = None;
        state.journal_guard = None;
        state.storage.discard().unwrap();
        std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
    }
    #[test]
    fn failed_compaction_replacement_keeps_original_bytes() {
        struct FailReplace<'a>(&'a DesktopStorage);
        impl Storage for FailReplace<'_> {
            fn open(&self, h: Handle) -> io::Result<Box<dyn moth_format::ReadSeek>> {
                self.0.open(h)
            }
            fn append(&self, h: Handle) -> io::Result<Box<dyn Write + Send>> {
                self.0.append(h)
            }
            fn sync(&self, h: Handle) -> io::Result<()> {
                self.0.sync(h)
            }
            fn temporary(&self, h: Handle) -> io::Result<Handle> {
                self.0.temporary(h)
            }
            fn replace(&self, _: Handle, _: Handle) -> io::Result<()> {
                Err(io::Error::other("injected replacement failure"))
            }
        }
        let state = state();
        let directory = state.storage.recovery_directory().unwrap();
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("original.moth");
        let mut file = create(&path).unwrap();
        record(&mut file, 3, &board::snapshot(&Scene::default()).unwrap()).unwrap();
        drop(file);
        let before = std::fs::read(&path).unwrap();
        let h = state.storage.register(path.clone()).unwrap();
        assert!(board::compact(&FailReplace(state.storage.as_ref()), h).is_err());
        assert_eq!(std::fs::read(path).unwrap(), before);
        state.storage.discard().unwrap();
        std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
    }
    #[test]
    fn changed_source_is_not_acknowledged() {
        let mut state = state();
        let handle = state.storage.stage_rgba(1, 1, &[0, 0, 0, 255]).unwrap();
        let item = moth_scene::Item::image(
            blake3::hash(b"wrong"),
            moth_scene::Rect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
            None,
        );
        assert!(
            state
                .request(Request::apply(Command::Insert(item), Some(handle)))
                .is_err()
        );
        assert!(state.scene.is_empty());
        state.storage.discard().unwrap();
        std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
    }
    #[test]
    fn batch_syncs_once_before_acknowledgment() {
        let mut state = state();
        let commands: Vec<_> = (0..3)
            .map(|n| {
                (
                    Command::Insert(Item::text(
                        "note",
                        Rect {
                            x: n as f32 * 20.,
                            y: 0.,
                            width: 10.,
                            height: 10.,
                        },
                        None,
                    )),
                    None,
                )
            })
            .collect();
        assert!(
            matches!(state.request(Request::ApplyBatch(commands)).unwrap(),
            Some(Completion::AppliedBatch(commands, _)) if commands.len() == 3)
        );
        let commits = state.commits;
        let path = state
            .storage
            .recovery_directory()
            .unwrap()
            .join("board.moth");
        assert_eq!(
            board::read(&mut File::open(path).unwrap())
                .unwrap()
                .scene
                .len(),
            3
        );
        state.journal = None;
        state.journal_guard = None;
        state.storage.discard().unwrap();
        std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
        assert_eq!(
            commits, 1,
            "one durable batch acknowledgment needs one sync"
        );
    }

    #[test]
    fn move_batch_crash_writer() {
        let Some(root) = std::env::var_os("MOTHREF_MOVE_CRASH_ROOT") else {
            return;
        };
        let root = PathBuf::from(root);
        let mut state = state();
        state.storage = Arc::new(DesktopStorage::in_directory(root.clone()));
        let items: Vec<_> = (0..40)
            .map(|n| {
                Item::text(
                    "note",
                    Rect {
                        x: 0.,
                        y: n as f32 * 20.,
                        width: 10.,
                        height: 10.,
                    },
                    None,
                )
            })
            .collect();
        state
            .request(Request::ApplyBatch(
                items
                    .iter()
                    .cloned()
                    .map(|item| (Command::Insert(item), None))
                    .collect(),
            ))
            .unwrap();
        let mut acks = File::create(root.join("acks")).unwrap();
        for revision in 1..=10000 {
            state
                .request(Request::ApplyBatch(
                    items
                        .iter()
                        .map(|item| {
                            (
                                Command::SetRect {
                                    id: item.id,
                                    rect: Rect {
                                        x: revision as f32,
                                        ..item.rect
                                    },
                                },
                                None,
                            )
                        })
                        .collect(),
                ))
                .unwrap();
            writeln!(acks, "{revision}").unwrap();
            acks.flush().unwrap();
            std::thread::sleep(std::time::Duration::from_micros(100));
        }
    }

    #[test]
    fn move_batches_survive_50_process_kills() {
        for iteration in 0..50 {
            let root =
                std::env::temp_dir().join(format!("mothref-move-kill-{}", uuid::Uuid::now_v7()));
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "boards::tests::move_batch_crash_writer",
                    "--nocapture",
                ])
                .env("MOTHREF_MOVE_CRASH_ROOT", &root)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            let acknowledged = |root: &std::path::Path| {
                std::fs::read_to_string(root.join("acks"))
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|line| line.parse::<u32>().ok())
                    .max()
                    .unwrap_or(0)
            };
            while acknowledged(&root) == 0 && std::time::Instant::now() < deadline {
                if child.try_wait().unwrap().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            std::thread::sleep(std::time::Duration::from_micros((iteration * 7919) % 1500));
            let _ = child.kill();
            child.wait().unwrap();
            let ack = acknowledged(&root);
            assert!(
                ack > 0,
                "writer must acknowledge a move before being killed"
            );
            let journal = std::fs::read_dir(&root)
                .unwrap()
                .filter_map(Result::ok)
                .find(|entry| entry.path().join("board.moth").is_file())
                .unwrap()
                .path()
                .join("board.moth");
            let loaded = board::read(&mut File::open(journal).unwrap()).unwrap();
            assert_eq!(loaded.scene.len(), 40);
            assert!(
                loaded.scene.items().all(|item| item.rect.x >= ack as f32),
                "iteration {iteration}: an acknowledged member move was lost"
            );
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn first_large_save_syncs_together_without_redundant_compaction() {
        let mut state = state();
        let root = state.storage.base_directory().unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("input.png");
        for n in 0..4u32 {
            let mut bytes = include_bytes!("../../../corpus/images/rows.png").to_vec();
            bytes.extend_from_slice(&n.to_le_bytes());
            bytes.resize(512 * 1024, 0);
            std::fs::write(&source, &bytes).unwrap();
            let handle = state.storage.register(source.clone()).unwrap();
            let item = Item::image(
                blake3::hash(&bytes),
                Rect {
                    x: n as f32 * 10.,
                    y: 0.,
                    width: 9.,
                    height: 9.,
                },
                state.scene.top(),
            );
            state
                .apply_command(Command::Insert(item), Some(handle), false)
                .unwrap();
        }
        let path = root.join("saved.moth");
        let (send, receive) = crossbeam_channel::bounded(32);
        state.progress = Some(Progress {
            results: send,
            wake: Arc::new(|| {}),
        });
        state.save(path.clone(), true).unwrap();
        let loaded = board::read(&mut File::open(path).unwrap()).unwrap();
        assert_eq!(loaded.scene.len(), 4);
        assert_eq!(loaded.blobs.len(), 4);
        let syncs = state.save_syncs;
        let compactions = state.save_compactions;
        let stages: Vec<_> = receive
            .try_iter()
            .filter_map(|done| match done {
                Completion::Saving(stage) => Some(stage),
                _ => None,
            })
            .collect();
        assert_eq!(stages.first(), Some(&SaveProgress::Preparing));
        assert!(stages.contains(&SaveProgress::Images { done: 4, total: 4 }));
        assert_eq!(stages.last(), Some(&SaveProgress::Finishing));
        let removed = state
            .scene
            .items()
            .take(3)
            .map(|item| (Command::Remove(item.id), None))
            .collect();
        state.request(Request::ApplyBatch(removed)).unwrap();
        let subset = root.join("subset.moth");
        state.save(subset.clone(), true).unwrap();
        let subset = board::read(&mut File::open(subset).unwrap()).unwrap();
        assert_eq!(subset.scene.len(), 1);
        assert_eq!(
            subset.blobs.len(),
            1,
            "a new save copies only originals still in the scene"
        );
        assert_eq!(state.save_compactions, 0);
        state.journal = None;
        state.journal_guard = None;
        state.storage.discard().unwrap();
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(
            compactions, 0,
            "newly saved live originals must not trigger compaction"
        );
        assert_eq!(
            syncs, 2,
            "checkpoint and preview syncs cover all new originals"
        );
    }

    #[test]
    fn saving_again_keeps_the_file_the_size_of_the_board() {
        let mut state = state();
        let root = state.storage.base_directory().unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let add = |state: &mut State, n: u32| {
            let mut bytes = include_bytes!("../../../corpus/images/rows.png").to_vec();
            bytes.extend_from_slice(&n.to_le_bytes());
            bytes.resize(192 * 1024, 0);
            let source = root.join(format!("input-{n}.png"));
            std::fs::write(&source, &bytes).unwrap();
            let handle = state.storage.register(source).unwrap();
            let item = Item::image(
                blake3::hash(&bytes),
                Rect {
                    x: n as f32 * 10.,
                    y: 0.,
                    width: 9.,
                    height: 9.,
                },
                state.scene.top(),
            );
            let id = item.id;
            state
                .apply_command(Command::Insert(item), Some(handle), false)
                .unwrap();
            id
        };
        let ids: Vec<_> = (0..8).map(|n| add(&mut state, n)).collect();
        let path = root.join("board.moth");
        state.save(path.clone(), true).unwrap();
        // Moving items changes the compressed composite, not the retained history.
        let size = || {
            board::trailing_preview(&mut File::open(&path).unwrap())
                .unwrap()
                .unwrap()
        };
        let first = size();
        for (n, id) in ids.iter().enumerate() {
            let mut rect = state.scene.get(*id).unwrap().rect;
            rect.y += 1.;
            state
                .apply_command(Command::SetRect { id: *id, rect }, None, false)
                .unwrap();
            state.save(path.clone(), n % 2 == 0).unwrap();
            assert_eq!(
                size(),
                first,
                "a save after a move leaves no history behind"
            );
        }
        // New originals keep only one stranded checkpoint, never the old previews.
        let added = add(&mut state, 100);
        state.save(path.clone(), false).unwrap();
        let checkpoint = board::snapshot(&state.scene).unwrap().len() as u64;
        assert!(size() <= first + 192 * 1024 + checkpoint * 2 + 4 * 96);
        let loaded = board::read(&mut File::open(&path).unwrap()).unwrap();
        assert!(!loaded.recovered);
        assert_eq!(loaded.scene.len(), 9);
        for id in &ids {
            assert_eq!(loaded.scene.get(*id), state.scene.get(*id));
        }
        let preview = board::peek_preview(&mut File::open(&path).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(preview.items, 9);
        // The ninth image is far to the right of the first eight.
        let pixels = image::load_from_memory(&preview.composite().unwrap().image)
            .unwrap()
            .to_rgba8();
        assert_eq!(pixels.dimensions(), (256, 3));
        assert_eq!(pixels.get_pixel(128, 1)[3], 0);
        assert!(pixels.get_pixel(254, 1)[3] > 0);
        // Removing most originals strands them until a full rewrite pays off.
        let removed = ids.iter().map(|id| (Command::Remove(*id), None)).collect();
        state.request(Request::ApplyBatch(removed)).unwrap();
        state.save(path.clone(), false).unwrap();
        assert_eq!(state.save_compactions, 1);
        let loaded = board::read(&mut File::open(&path).unwrap()).unwrap();
        assert_eq!(loaded.scene.len(), 1);
        assert!(loaded.scene.get(added).is_some());
        assert!(size() < 192 * 1024 * 2);
        state.journal = None;
        state.journal_guard = None;
        state.storage.discard().unwrap();
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unchanged_saves_reuse_the_composite_even_after_reopening() {
        let mut writer = state();
        let root = writer.storage.base_directory().unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("preview.moth");
        let note = Item::text(
            "first",
            Rect {
                x: 0.,
                y: 0.,
                width: 120.,
                height: 40.,
            },
            None,
        );
        let id = note.id;
        writer
            .request(Request::apply(Command::Insert(note), None))
            .unwrap();
        writer.request(Request::Save(path.clone())).unwrap();
        writer
            .request(Request::apply(
                Command::SetText {
                    id,
                    text: "temporary".into(),
                },
                None,
            ))
            .unwrap();
        writer.request(Request::Undo).unwrap();
        writer.request(Request::Autosave(path.clone())).unwrap();
        assert_eq!(writer.thumbnails.renders, 1);
        let saved = board::peek_preview(&mut File::open(&path).unwrap())
            .unwrap()
            .unwrap();
        drop(writer);

        let mut reader = state();
        let other = reader.storage.base_directory().unwrap();
        reader.request(Request::Open(path.clone())).unwrap();
        reader.request(Request::Save(path.clone())).unwrap();
        assert_eq!(reader.thumbnails.renders, 0);
        assert_eq!(
            board::peek_preview(&mut File::open(&path).unwrap()).unwrap(),
            Some(saved.clone())
        );
        reader
            .request(Request::apply(
                Command::SetText {
                    id,
                    text: "second".into(),
                },
                None,
            ))
            .unwrap();
        reader.request(Request::Autosave(path.clone())).unwrap();
        assert_eq!(reader.thumbnails.renders, 1);
        assert_ne!(
            board::peek_preview(&mut File::open(&path).unwrap())
                .unwrap()
                .unwrap(),
            saved
        );
        drop(reader);
        std::fs::remove_dir_all(other).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn metadata_only_save_does_not_compact_a_new_snapshot() {
        let mut state = state();
        for n in 0..80 {
            let item = Item::text(
                "x".repeat(16 * 1024),
                Rect {
                    x: n as f32 * 10.,
                    y: 0.,
                    width: 9.,
                    height: 9.,
                },
                state.scene.top(),
            );
            state
                .apply_command(Command::Insert(item), None, false)
                .unwrap();
        }
        let root = state.storage.base_directory().unwrap();
        state.save(root.join("notes.moth"), true).unwrap();
        assert_eq!(
            state.save_compactions, 0,
            "the live snapshot itself belongs in the compaction budget"
        );
        state.journal = None;
        state.journal_guard = None;
        state.storage.discard().unwrap();
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn save_crash_writer() {
        let Some(root) = std::env::var_os("MOTHREF_SAVE_CRASH_ROOT") else {
            return;
        };
        let root = PathBuf::from(root);
        let mut state = state();
        state.storage = Arc::new(DesktopStorage::in_directory(root.clone()));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("input.png");
        let append_image = |state: &mut State, n: u32| {
            let mut bytes = include_bytes!("../../../corpus/images/rows.png").to_vec();
            bytes.extend_from_slice(&n.to_le_bytes());
            bytes.resize(16 * 1024, 0);
            std::fs::write(&source, &bytes).unwrap();
            let handle = state.storage.register(source.clone()).unwrap();
            let item = Item::image(
                blake3::hash(&bytes),
                Rect {
                    x: n as f32,
                    y: 0.,
                    width: 1.,
                    height: 1.,
                },
                state.scene.top(),
            );
            state
                .apply_command(Command::Insert(item), Some(handle), false)
                .unwrap();
        };
        for n in 0..40 {
            append_image(&mut state, n);
        }
        state
            .commit(3, &board::snapshot(&state.scene).unwrap())
            .unwrap();
        let mut acks = File::create(root.join("acks")).unwrap();
        std::fs::write(root.join("ready"), b"journaled").unwrap();
        let mover = state
            .scene
            .items()
            .find(|item| item.rect.x == 0.)
            .unwrap()
            .id;
        let mut moves = 0;
        for n in 40..10000 {
            // Alternate new originals with moves, whose saves rewrite history in place.
            if n > 40 && n % 2 == 0 {
                append_image(&mut state, n);
            } else if n > 40 {
                let mut rect = state.scene.get(mover).unwrap().rect;
                rect.x += 1.;
                state
                    .apply_command(Command::SetRect { id: mover, rect }, None, false)
                    .unwrap();
                moves += 1;
            }
            if n > 40 {
                state
                    .commit(3, &board::snapshot(&state.scene).unwrap())
                    .unwrap();
            }
            state.save(root.join("saved.moth"), n % 4 == 0).unwrap();
            writeln!(acks, "{} {moves}", state.scene.len()).unwrap();
            acks.flush().unwrap();
            std::thread::sleep(std::time::Duration::from_micros(100));
        }
    }

    #[test]
    fn saves_survive_50_process_kills() {
        for iteration in 0..50 {
            let root =
                std::env::temp_dir().join(format!("mothref-save-kill-{}", uuid::Uuid::now_v7()));
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "boards::tests::save_crash_writer", "--nocapture"])
                .env("MOTHREF_SAVE_CRASH_ROOT", &root)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let acknowledged_save = || {
                std::fs::read_to_string(root.join("acks"))
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|line| {
                        let (items, moves) = line.split_once(' ')?;
                        Some((items.parse::<usize>().ok()?, moves.parse::<u32>().ok()?))
                    })
                    .max()
                    .unwrap_or((0, 0))
            };
            let acknowledged = || acknowledged_save().0;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                let ready = if iteration % 2 == 0 {
                    root.join("ready").exists()
                } else {
                    acknowledged() > 0
                };
                if ready
                    || std::time::Instant::now() >= deadline
                    || child.try_wait().unwrap().is_some()
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            std::thread::sleep(std::time::Duration::from_micros((iteration * 7919) % 1500));
            let _ = child.kill();
            child.wait().unwrap();
            assert!(
                root.join("ready").exists(),
                "writer must journal the original board before the kill"
            );
            let journal = std::fs::read_dir(&root)
                .unwrap()
                .filter_map(Result::ok)
                .find(|entry| entry.path().join("board.moth").is_file())
                .unwrap()
                .path()
                .join("board.moth");
            let recovered = board::read(&mut File::open(journal).unwrap()).unwrap();
            assert!(recovered.scene.len() >= 40);
            assert!(recovered.scene.items().all(|item| {
                item.blob()
                    .is_some_and(|blob| recovered.blobs.contains_key(&blob))
            }));
            let ack = acknowledged();
            if iteration % 2 == 1 {
                assert!(ack > 0, "writer must acknowledge an initial save");
            }
            if ack > 0 {
                let saved = board::read(&mut File::open(root.join("saved.moth")).unwrap()).unwrap();
                assert!(
                    saved.scene.len() >= ack,
                    "iteration {iteration}: an acknowledged save was lost"
                );
                // The moved image is where the last acknowledged save or the one after
                // it left it; every other item matches the journal.
                let moves = acknowledged_save().1 as f32;
                for item in saved.scene.items() {
                    if item.rect.x != item.rect.x.floor() || item.rect.y != 0. {
                        panic!("iteration {iteration}: unexpected item {item:?}");
                    }
                    if recovered.scene.get(item.id) != Some(item) {
                        assert!(
                            item.rect.x == moves || item.rect.x == moves + 1.,
                            "iteration {iteration}: a moved image is not where a save left it"
                        );
                        continue;
                    }
                    assert!(
                        item.blob()
                            .is_some_and(|blob| saved.blobs.contains_key(&blob))
                    );
                }
            }
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    #[ignore = "manual real-disk save latency measurement"]
    fn measure_large_board_saves() {
        use std::fmt::Write as _;
        let mut report = String::from("run,phase,save_ms,bytes\n");
        let mut stages = String::from("run,phase,stage,ms\n");
        for run in 0..6 {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target")
                .join(format!("mothref-save-bench-{}", uuid::Uuid::now_v7()));
            let mut state = state();
            state.storage = Arc::new(DesktopStorage::in_directory(root.clone()));
            std::fs::create_dir_all(&root).unwrap();
            let source = std::env::temp_dir()
                .join(format!("mothref-save-input-{}.png", uuid::Uuid::now_v7()));
            for n in 0..1000u32 {
                let mut bytes = include_bytes!("../../../corpus/images/rows.png").to_vec();
                bytes.extend_from_slice(&n.to_le_bytes());
                bytes.resize(64 * 1024, 0);
                std::fs::write(&source, &bytes).unwrap();
                let handle = state.storage.register(source.clone()).unwrap();
                let item = Item::image(
                    blake3::hash(&bytes),
                    Rect {
                        x: n as f32 * 10.,
                        y: 0.,
                        width: 9.,
                        height: 9.,
                    },
                    state.scene.top(),
                );
                state
                    .apply_command(Command::Insert(item), Some(handle), false)
                    .unwrap();
            }
            state
                .commit(3, &board::snapshot(&state.scene).unwrap())
                .unwrap();
            std::fs::remove_file(&source).unwrap();
            let path = root.join("saved.moth");
            for phase in ["first", "repeat"] {
                let marks = Arc::new(Mutex::new(Vec::new()));
                let recorded = marks.clone();
                let (send, receive) = crossbeam_channel::bounded(32);
                state.progress = Some(Progress {
                    results: send,
                    wake: Arc::new(move || {
                        for done in receive.try_iter() {
                            if let Completion::Saving(stage) = done {
                                recorded
                                    .lock()
                                    .unwrap()
                                    .push((stage, std::time::Instant::now()));
                            }
                        }
                    }),
                });
                let start = std::time::Instant::now();
                assert!(matches!(
                    state.save(path.clone(), true).unwrap(),
                    Completion::Saved
                ));
                let elapsed = start.elapsed();
                let mut marks = marks.lock().unwrap();
                marks.push((SaveProgress::Finishing, start + elapsed));
                for pair in marks.windows(2) {
                    let stage = match pair[0].0 {
                        SaveProgress::Images { .. } => "Images".to_owned(),
                        stage => format!("{stage:?}"),
                    };
                    writeln!(
                        stages,
                        "{run},{phase},{stage},{:.3}",
                        pair[1].1.duration_since(pair[0].1).as_secs_f64() * 1000.
                    )
                    .unwrap();
                }
                let saved = board::read(&mut File::open(&path).unwrap()).unwrap();
                assert_eq!(saved.scene.len(), 1000);
                assert_eq!(saved.blobs.len(), 1000);
                writeln!(
                    report,
                    "{run},{phase},{:.3},{}",
                    elapsed.as_secs_f64() * 1000.,
                    std::fs::metadata(&path).unwrap().len()
                )
                .unwrap();
            }
            state.journal = None;
            state.journal_guard = None;
            state.storage.discard().unwrap();
            drop(state);
            std::fs::remove_dir_all(root).unwrap();
        }
        std::fs::write("/tmp/mothref-save-latency.csv", report).unwrap();
        std::fs::write("/tmp/mothref-save-stages.csv", stages).unwrap();
    }

    #[test]
    #[ignore = "manual real-disk move latency measurement"]
    fn measure_bulk_moves() {
        use std::fmt::Write as _;
        let mut report = String::from("count,grouped,run,move_ms,commits\n");
        for grouped in [false, true] {
            for count in [1, 100, 1316] {
                let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target")
                    .join(format!("mothref-move-bench-{}", uuid::Uuid::now_v7()));
                let mut state = state();
                state.storage = Arc::new(DesktopStorage::in_directory(root.clone()));
                let handle = state.storage.stage_rgba(1, 1, &[10, 20, 30, 255]).unwrap();
                let mut bytes = Vec::new();
                state
                    .storage
                    .open(handle)
                    .unwrap()
                    .read_to_end(&mut bytes)
                    .unwrap();
                let hash = blake3::hash(&bytes);
                let mut ids = Vec::new();
                let parent = grouped.then(|| {
                    let group = Item::group(
                        moth_scene::Group::default(),
                        Rect {
                            x: 0.,
                            y: 0.,
                            width: 10.,
                            height: 10.,
                        },
                        Default::default(),
                    );
                    let id = group.id;
                    state
                        .apply_command(Command::Insert(group), None, false)
                        .unwrap();
                    ids.push(id);
                    id
                });
                for n in 0..count {
                    let mut item = Item::image(
                        hash,
                        Rect {
                            x: (n % 40) as f32 * 20.,
                            y: (n / 40) as f32 * 20.,
                            width: 10.,
                            height: 10.,
                        },
                        state.scene.top(),
                    );
                    item.parent = parent;
                    ids.push(item.id);
                    state
                        .apply_command(Command::Insert(item), Some(handle), false)
                        .unwrap();
                }
                state
                    .commit(3, &board::snapshot(&state.scene).unwrap())
                    .unwrap();
                for run in 0..5 {
                    let commands = ids
                        .iter()
                        .map(|id| {
                            let item = state.scene.get(*id).unwrap();
                            (
                                Command::SetRect {
                                    id: *id,
                                    rect: Rect {
                                        x: item.rect.x + 1.,
                                        y: item.rect.y + 1.,
                                        ..item.rect
                                    },
                                },
                                None,
                            )
                        })
                        .collect();
                    let commits = state.commits;
                    let start = std::time::Instant::now();
                    let completion = state.request(Request::ApplyBatch(commands)).unwrap();
                    let elapsed = start.elapsed();
                    assert!(
                        matches!(completion, Some(Completion::AppliedBatch(commands, _)) if commands.len() == ids.len())
                    );
                    writeln!(
                        report,
                        "{count},{grouped},{run},{:.3},{}",
                        elapsed.as_secs_f64() * 1000.,
                        state.commits - commits
                    )
                    .unwrap();
                }
                state.journal = None;
                state.journal_guard = None;
                state.storage.discard().unwrap();
                std::fs::remove_dir_all(root).unwrap();
            }
        }
        std::fs::write("/tmp/mothref-move-latency.csv", report).unwrap();
    }

    #[test]
    fn arrangement_batch_stays_inside_the_import_undo_group() {
        let mut state = state();
        let item = Item::text(
            "note",
            Rect {
                x: 0.,
                y: 0.,
                width: 20.,
                height: 20.,
            },
            None,
        );
        let id = item.id;
        state.request(Request::BeginBatch).unwrap();
        state
            .request(Request::apply(Command::Insert(item), None))
            .unwrap();
        state
            .request(Request::ApplyBatch(vec![(
                Command::SetRect {
                    id,
                    rect: Rect {
                        x: 100.,
                        y: 100.,
                        width: 20.,
                        height: 20.,
                    },
                },
                None,
            )]))
            .unwrap();
        state.request(Request::EndBatch).unwrap();
        assert_eq!(state.undo.len(), 1);
        state.request(Request::Undo).unwrap();
        assert!(state.scene.is_empty());
        state.request(Request::Redo).unwrap();
        assert_eq!(state.scene.get(id).unwrap().rect.x, 100.);
        state.request(Request::Undo).unwrap();
        assert!(state.scene.is_empty());
        state.storage.discard().unwrap();
        std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
    }
    #[test]
    fn batch_group_undoes_and_redoes_as_one_step() {
        let mut state = state();
        let handle = state.storage.stage_rgba(1, 1, &[9, 9, 9, 255]).unwrap();
        let mut bytes = Vec::new();
        state
            .storage
            .open(handle)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        let hash = blake3::hash(&bytes);
        let rect = moth_scene::Rect {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 1.,
        };
        state.request(Request::BeginBatch).unwrap();
        for _ in 0..3 {
            let item = moth_scene::Item::image(hash, rect, None);
            state
                .request(Request::apply(Command::Insert(item), Some(handle)))
                .unwrap();
        }
        state.request(Request::EndBatch).unwrap();
        assert_eq!(state.scene.len(), 3);

        match state.request(Request::Undo).unwrap() {
            Some(Completion::AppliedBatch(commands, _)) => assert_eq!(commands.len(), 3),
            _ => panic!("expected an applied batch"),
        }
        assert!(state.scene.is_empty());

        match state.request(Request::Redo).unwrap() {
            Some(Completion::AppliedBatch(commands, _)) => assert_eq!(commands.len(), 3),
            _ => panic!("expected an applied batch"),
        }
        assert_eq!(state.scene.len(), 3);

        state.journal = None;

        state.journal_guard = None;
        state.storage.discard().unwrap();
        std::fs::remove_dir_all(state.storage.base_directory().unwrap()).unwrap();
    }
}

#[cfg(test)]
mod destination_locks {
    use super::*;

    #[test]
    fn external_destination_lock_blocks_a_writer_and_releases_on_drop() {
        let root =
            std::env::temp_dir().join(format!("mothref-agent-lock-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(root.join("locks")).unwrap();
        let path = root.join("board.moth");
        let canonical = root.canonicalize().unwrap().join("board.moth");
        let lock_path = root.join("locks").join(
            blake3::hash(canonical.as_os_str().as_encoded_bytes())
                .to_hex()
                .as_str(),
        );
        let guard = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
            .unwrap();
        guard.try_lock().unwrap();
        let worker = Worker::new_tab(
            Arc::new(DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
        )
        .unwrap();
        worker.requests.send(Request::Save(path.clone())).unwrap();
        loop {
            match worker.results.recv().unwrap() {
                Completion::Saving(_) => {}
                Completion::Failed(message) => {
                    assert!(message.contains("another process"));
                    break;
                }
                _ => panic!("locked board must not be saved"),
            }
        }
        assert!(!path.exists());
        drop(guard);
        worker.requests.send(Request::Save(path.clone())).unwrap();
        loop {
            match worker.results.recv().unwrap() {
                Completion::Saving(_) => {}
                Completion::Saved => break,
                _ => panic!("released board must save"),
            }
        }
        worker.finish().unwrap();
        assert!(path.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
