// SPDX-License-Identifier: GPL-3.0-or-later
use hayro::{
    PixmapSettings, RenderCache, RenderSettings,
    hayro_interpret::{InterpreterSettings, util::TransformExt},
    hayro_syntax::{LoadPdfError, Pdf, page::Page},
    kurbo::Affine,
    vello_cpu::{
        Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit,
        color::palette::css::WHITE,
    },
};
use moth_io::tiles::{SIDE, Tile};
use std::{
    ffi::OsString,
    io::{self, BufReader, Read, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Condvar, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const WORKER: &str = "--pdf-worker";
const INPUT_BYTES: u32 = 256 * 1024 * 1024;
const WORKER_BYTES: usize = 768 * 1024 * 1024;
const MAX_PAGES: usize = moth_scene::MAX_PDF_PAGES as usize;
const MAX_PAGE_POINTS: f32 = 32_768.0;
const MAX_BITMAP_SIDE: u16 = 4096;
const REQUEST_TIME: Duration = Duration::from_secs(30);
/// Parsed documents alive at once, including the page picker's (decision 0035).
const MAX_PROCESSES: usize = 2;

enum Watch {
    Busy,
    Idle,
}

/// The watcher checks the current request's cancellation flag while a pipe is
/// blocked. Pooled documents change the flag per request, so it lives behind a
/// lock shared with the watcher instead of being captured once at open.
#[derive(Default)]
struct CancelCell {
    flag: Mutex<Option<Arc<AtomicBool>>>,
}

impl CancelCell {
    fn set(&self, flag: Option<Arc<AtomicBool>>) {
        *self
            .flag
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = flag;
    }

    fn cancelled(&self) -> bool {
        self.flag
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }
}

/// One parsed document in a separate process. Call it from a background worker,
/// and keep only the current document open while filling the page picker.
pub struct Document {
    watch: crossbeam_channel::Sender<Watch>,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    pages: Vec<[f32; 2]>,
    cancel: Arc<CancelCell>,
}

impl Document {
    /// Streams an original of known length to the MothRef executable's private worker.
    /// The caller can supply a file or a bounded reader for a board blob.
    pub fn open(executable: &Path, original: impl Read, length: u64) -> io::Result<Self> {
        Self::open_cancellable(executable, original, length, None)
    }

    /// Lets a picker or viewport request stop the child even while a pipe is blocked.
    pub fn open_cancellable(
        executable: &Path,
        original: impl Read,
        length: u64,
        cancel: Option<Arc<AtomicBool>>,
    ) -> io::Result<Self> {
        let length = u32::try_from(length)
            .ok()
            .filter(|length| (1..=INPUT_BYTES).contains(length))
            .ok_or_else(|| invalid("PDF exceeds the input budget"))?;
        let permit = Permit::acquire(cancel.as_deref())?;
        let child = Command::new(executable)
            .arg(WORKER)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let mut process = Process {
            child,
            _permit: permit,
        };
        let (watch, receiver) = crossbeam_channel::bounded(2);
        let cancel_cell = Arc::new(CancelCell::default());
        cancel_cell.set(cancel.clone());
        let mut document = Self {
            input: process
                .child
                .stdin
                .take()
                .expect("stdin was configured as piped"),
            output: BufReader::new(
                process
                    .child
                    .stdout
                    .take()
                    .expect("stdout was configured as piped"),
            ),
            watch,
            pages: Vec::new(),
            cancel: cancel_cell.clone(),
        };
        std::thread::Builder::new()
            .name("pdf-process".into())
            .spawn(move || {
                use crossbeam_channel::RecvTimeoutError;
                let mut deadline = None;
                loop {
                    let result = if deadline.is_some() {
                        receiver.recv_timeout(Duration::from_millis(32))
                    } else {
                        receiver.recv().map_err(|_| RecvTimeoutError::Disconnected)
                    };
                    match result {
                        Ok(Watch::Busy) => deadline = Some(Instant::now() + REQUEST_TIME),
                        Ok(Watch::Idle) => deadline = None,
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {
                            if deadline.is_some_and(|time| Instant::now() >= time)
                                || cancel_cell.cancelled()
                            {
                                break;
                            }
                        }
                    }
                }
                drop(process);
            })?;
        document.signal(Watch::Busy)?;
        document.input.write_all(&length.to_le_bytes())?;
        if io::copy(&mut original.take(u64::from(length)), &mut document.input)?
            != u64::from(length)
        {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        let count = u32::from_le_bytes(read_field(&mut document.output)?) as usize;
        if count == 0 || count > MAX_PAGES {
            return Err(invalid("Invalid PDF worker page count"));
        }
        document.pages.reserve_exact(count);
        for _ in 0..count {
            let width = f32::from_le_bytes(read_field(&mut document.output)?);
            let height = f32::from_le_bytes(read_field(&mut document.output)?);
            if !valid_dimension(width) || !valid_dimension(height) {
                return Err(invalid("Invalid PDF worker page dimensions"));
            }
            document.pages.push([width, height]);
        }
        // Streaming is done; per-request cancellation takes over in raster().
        document.cancel.set(None);
        document.signal(Watch::Idle)?;
        Ok(document)
    }

    fn signal(&self, state: Watch) -> io::Result<()> {
        self.watch
            .send(state)
            .map_err(|_| io::ErrorKind::BrokenPipe.into())
    }

    /// Lists the rotated page dimensions in document order, in PDF points.
    pub fn pages(&self) -> &[[f32; 2]] {
        &self.pages
    }

    /// Produces a bounded RGBA bitmap for a zero-based page index.
    pub fn render(&mut self, index: u32, side: u16) -> io::Result<moth_io::Mip> {
        self.raster(index, side, None, None)
    }

    fn raster(
        &mut self,
        index: u32,
        side: u16,
        tile: Option<Tile>,
        cancel: Option<Arc<AtomicBool>>,
    ) -> io::Result<moth_io::Mip> {
        if index as usize >= self.pages.len() || side == 0 || side > MAX_BITMAP_SIDE {
            return Err(invalid("Invalid PDF render request"));
        }
        self.cancel.set(cancel.clone());
        let mut request = [0; 18];
        request[..4].copy_from_slice(&index.to_le_bytes());
        request[4..6].copy_from_slice(&side.to_le_bytes());
        let tile = tile.unwrap_or(Tile {
            level: u32::MAX,
            x: 0,
            y: 0,
        });
        for (field, value) in request[6..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip([tile.level, tile.x, tile.y])
        {
            field.copy_from_slice(&value.to_le_bytes());
        }
        self.signal(Watch::Busy)?;
        self.input.write_all(&request)?;
        let width = u16::from_le_bytes(read_field(&mut self.output)?);
        let height = u16::from_le_bytes(read_field(&mut self.output)?);
        if !(1..=side).contains(&width) || !(1..=side).contains(&height) {
            return Err(invalid("Invalid PDF worker bitmap dimensions"));
        }
        let mut bytes = vec![0; usize::from(width) * usize::from(height) * 4];
        self.output.read_exact(&mut bytes)?;
        self.signal(Watch::Idle)?;
        self.cancel.set(None);
        // A fast render can finish between two watchdog polls. Discard its
        // result if the caller cancelled while the worker was rendering.
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(moth_io::Mip {
            width: u32::from(width),
            height: u32::from(height),
            bytes,
        })
    }
}

/// Opens a native PDF and hashes the exact bytes streamed into the child.
pub fn open_file(
    path: &Path,
    cancel: Option<Arc<AtomicBool>>,
) -> io::Result<(Document, moth_scene::BlobId)> {
    struct HashInput<'a> {
        file: std::fs::File,
        hash: &'a mut blake3::Hasher,
    }
    impl Read for HashInput<'_> {
        fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
            let count = self.file.read(data)?;
            self.hash.update(&data[..count]);
            Ok(count)
        }
    }
    let file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    let mut hash = blake3::Hasher::new();
    let reader = HashInput {
        file,
        hash: &mut hash,
    };
    let document = Document::open_cancellable(&std::env::current_exe()?, reader, length, cancel)?;
    Ok((document, hash.finalize()))
}

pub(super) fn virtual_size([width, height]: [f32; 2]) -> [u32; 2] {
    let scale = moth_io::MAX_DIMENSION as f32 / width.max(height);
    [width, height].map(|size| (size * scale).round().max(1.0) as u32)
}

/// Rasterizes one page preview or one detail tile of an open document.
fn raster_request(
    document: &mut Document,
    request: moth_io::Request,
    cancel: Option<Arc<AtomicBool>>,
) -> io::Result<(moth_io::Mip, [u32; 2])> {
    let page = request
        .pdf_page
        .ok_or_else(|| invalid("PDF page required"))?;
    let dimensions = *document
        .pages()
        .get(page as usize)
        .ok_or_else(|| invalid("Invalid PDF page"))?;
    let original = virtual_size(dimensions);
    let bitmap = document.raster(
        page,
        request.side.clamp(1, u32::from(MAX_BITMAP_SIDE)) as u16,
        request.tile,
        cancel,
    )?;
    Ok((bitmap, original))
}

/// Decodes a page preview or a single bounded detail tile from a stored PDF,
/// reopening the document for this one request. Export and other one-shot paths
/// use this; the canvas goes through [`Pool`] instead.
pub fn decode(
    storage: &dyn moth_format::Storage,
    request: moth_io::Request,
    cancel: Option<Arc<AtomicBool>>,
) -> io::Result<(moth_io::Mip, [u32; 2])> {
    let mut document = open_stored(storage, request.handle, cancel.clone())?;
    raster_request(&mut document, request, cancel)
}

pub(super) fn open_stored(
    storage: &dyn moth_format::Storage,
    handle: moth_format::Handle,
    cancel: Option<Arc<AtomicBool>>,
) -> io::Result<Document> {
    open_stored_with(&std::env::current_exe()?, storage, handle, cancel)
}

fn open_stored_with(
    executable: &Path,
    storage: &dyn moth_format::Storage,
    handle: moth_format::Handle,
    cancel: Option<Arc<AtomicBool>>,
) -> io::Result<Document> {
    use std::io::SeekFrom;
    let mut source = storage.open(handle)?;
    let length = source.seek(SeekFrom::End(0))?;
    source.seek(SeekFrom::Start(0))?;
    Document::open_cancellable(executable, source, length, cancel)
}

/// Parsed documents the canvas decode path keeps alive between requests, so
/// panning and zooming pay for rasterization only instead of reopening,
/// streaming and reparsing the original for every tile. Entries hold a
/// [`Permit`] for their whole lifetime, so the two-process budget of decision
/// 0035 still applies: opening a third document first reclaims the least
/// recently used idle entry, and a stuck or cancelled request drops its entry
/// so the next one reopens a clean document.
pub struct Pool {
    executable: PathBuf,
    shared: Arc<Shared>,
}

struct Shared {
    storage: Arc<dyn moth_format::Storage>,
    entries: Mutex<Vec<Arc<Entry>>>,
}

struct Entry {
    key: moth_format::Handle,
    used: Mutex<Instant>,
    document: Mutex<Document>,
}

/// Pools register here so [`Permit::acquire`] can free an idle document when a
/// third PDF (for example the page picker) needs a process.
static POOLS: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());

impl Pool {
    /// Creates a pool for one board's decode path. `executable` is the current
    /// app binary, which serves the private `--pdf-worker` protocol.
    pub fn new(storage: Arc<dyn moth_format::Storage>, executable: PathBuf) -> Self {
        let pool = Self {
            executable,
            shared: Arc::new(Shared {
                storage,
                entries: Mutex::new(Vec::new()),
            }),
        };
        POOLS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Arc::downgrade(&pool.shared));
        pool
    }

    /// Rasterizes one request, reusing the parsed document when it is already open.
    pub fn decode(
        &self,
        request: moth_io::Request,
        cancel: Option<Arc<AtomicBool>>,
    ) -> io::Result<(moth_io::Mip, [u32; 2])> {
        for attempt in 0..2 {
            let entry = self.entry(request.handle, cancel.clone())?;
            let mut document = entry
                .document
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match raster_request(&mut document, request, cancel.clone()) {
                Ok(bitmap) => {
                    *entry
                        .used
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = Instant::now();
                    return Ok(bitmap);
                }
                Err(error) => {
                    // A cancelled sibling request can kill the shared process
                    // while this request waits for the document lock. A wanted
                    // request must not fail for that: reopen once and retry.
                    let transient = !cancel
                        .as_ref()
                        .is_some_and(|flag| flag.load(Ordering::Relaxed))
                        && matches!(
                            error.kind(),
                            io::ErrorKind::BrokenPipe
                                | io::ErrorKind::NotConnected
                                | io::ErrorKind::UnexpectedEof
                        );
                    drop(document);
                    drop(entry);
                    self.evict(request.handle);
                    if attempt == 0 && transient {
                        continue;
                    }
                    return Err(error);
                }
            }
        }
        unreachable!("the bounded loop returns on both attempts")
    }

    fn entry(
        &self,
        key: moth_format::Handle,
        cancel: Option<Arc<AtomicBool>>,
    ) -> io::Result<Arc<Entry>> {
        let found = self
            .shared
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|entry| entry.key == key)
            .cloned();
        if let Some(entry) = found {
            return Ok(entry);
        }
        // Permit::acquire reclaims an idle pooled document when the process
        // budget is full, so the page picker is never stalled by resident ones.
        let document =
            open_stored_with(&self.executable, self.shared.storage.as_ref(), key, cancel)?;
        let entry = Arc::new(Entry {
            key,
            used: Mutex::new(Instant::now()),
            document: Mutex::new(document),
        });
        let mut entries = self
            .shared
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = entries.iter().find(|existing| existing.key == key) {
            // Another worker opened the same document meanwhile; keep the winner.
            drop(entry);
            return Ok(existing.clone());
        }
        // The permit gate keeps the process count at two; this pool can only be
        // full here when a competing worker or the picker raced ahead.
        while entries.len() >= MAX_PROCESSES {
            if !reclaim(&mut entries) {
                drop(entry);
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "PDF workers are busy",
                ));
            }
        }
        entries.push(entry.clone());
        Ok(entry)
    }

    fn evict(&self, key: moth_format::Handle) {
        self.shared
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|entry| entry.key != key);
    }
}

/// Drops the least recently used idle entry of one pool. An entry with extra
/// strong references is rendering elsewhere; removing it from the pool still
/// lets that request finish before its process dies.
fn reclaim(entries: &mut Vec<Arc<Entry>>) -> bool {
    let mut oldest: Option<(usize, Instant)> = None;
    for (index, entry) in entries.iter().enumerate() {
        if Arc::strong_count(entry) > 1 {
            continue;
        }
        let used = *entry
            .used
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if oldest.is_none_or(|(_, time)| used < time) {
            oldest = Some((index, used));
        }
    }
    if let Some((index, _)) = oldest {
        entries.remove(index);
        return true;
    }
    false
}

/// Frees one idle parsed document across all pools, if any.
fn reclaim_idle() -> bool {
    let pools = POOLS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut reclaimed = false;
    for pool in pools.iter().filter_map(Weak::upgrade) {
        let mut entries = pool
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        reclaimed |= reclaim(&mut entries);
    }
    reclaimed
}

struct Process {
    child: Child,
    _permit: Permit,
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static ACTIVE: Mutex<usize> = Mutex::new(0);
static AVAILABLE: Condvar = Condvar::new();
struct Permit;

impl Permit {
    fn acquire(cancel: Option<&AtomicBool>) -> io::Result<Self> {
        let deadline = Instant::now() + REQUEST_TIME;
        let mut active = ACTIVE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if *active < MAX_PROCESSES {
                *active += 1;
                return Ok(Self);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "PDF workers are busy",
                ));
            }
            // Free an idle parsed document before waiting, so a third PDF (the
            // page picker, another board) is not stalled for thirty seconds by
            // resident documents.
            drop(active);
            if !reclaim_idle() {
                active = ACTIVE
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                (active, _) = AVAILABLE
                    .wait_timeout(active, Duration::from_millis(32))
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            } else {
                active = ACTIVE
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        }
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        *ACTIVE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) -= 1;
        AVAILABLE.notify_one();
    }
}

fn read_field<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut field = [0; N];
    input.read_exact(&mut field)?;
    Ok(field)
}

/// Handles the private worker entry point before the app starts any normal services.
pub fn run_helper(args: &[OsString]) -> Option<io::Result<()>> {
    (args.len() == 2 && args[1] == WORKER).then(|| {
        let _limit = limit::apply()?;
        catch_unwind(AssertUnwindSafe(|| {
            run(io::stdin().lock(), io::stdout().lock())
        }))
        .map_err(|_| io::Error::other("PDF renderer panicked"))?
    })
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Renders one preview or one detail tile with a caller-provided cache, as
/// values instead of panicking into the worker protocol.
fn render_page<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    raster: &Raster<'_>,
) -> io::Result<Pixmap> {
    let Some(tile) = raster.detail else {
        return Ok(hayro::render(
            page,
            cache,
            raster.interpreter,
            raster.render,
            raster.settings,
        ));
    };
    if tile.level > 15 || u32::from(raster.side) != SIDE {
        return Err(invalid("Invalid PDF tile level"));
    }
    let original = virtual_size(raster.points);
    let [x, y, ..] = tile
        .bounds(original)
        .ok_or_else(|| invalid("Invalid PDF tile"))?;
    let divisor = f64::from(1u32 << tile.level);
    let transform = Affine::translate((1.0 - f64::from(x), 1.0 - f64::from(y)))
        * Affine::scale_non_uniform(
            f64::from(original[0]) / (f64::from(raster.points[0]) * divisor),
            f64::from(original[1]) / (f64::from(raster.points[1]) * divisor),
        )
        * page.initial_transform(true).to_kurbo();
    let mut context = RenderContext::new(raster.side, raster.side);
    hayro::render_into(
        page,
        cache,
        raster.interpreter,
        raster.render,
        &mut context,
        transform,
    );
    context.flush();
    let mut bitmap = Pixmap::new(raster.side, raster.side);
    context.render_with(
        &mut bitmap,
        &mut Resources::default(),
        RasterizerSettings {
            target_init: TargetInit::Clear(WHITE),
            ..Default::default()
        },
    );
    Ok(bitmap)
}

/// One worker request: what to draw and how, beside the page and its cache.
struct Raster<'a> {
    interpreter: &'a InterpreterSettings,
    render: &'a RenderSettings,
    settings: &'a PixmapSettings,
    detail: Option<Tile>,
    side: u16,
    points: [f32; 2],
}

// All fields are little endian. Start with a length-prefixed document. The
// worker replies with the page count and an ordered array of page dimensions in
// PDF points (f32 pairs). Each subsequent request is a zero-based u32 page and
// a u16 longest side and three u32 tile coordinates (level MAX for a preview).
// The reply is two u16 dimensions and tightly packed RGBA8.
fn run(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let length = u32::from_le_bytes(read_field(&mut input)?);
    if length == 0 || length > INPUT_BYTES {
        return Err(invalid("PDF exceeds the input budget"));
    }
    let mut original = vec![0; length as usize];
    input.read_exact(&mut original)?;
    if !original[..original.len().min(1024)]
        .windows(5)
        .any(|signature| signature == b"%PDF-")
    {
        return Err(invalid("Invalid PDF header"));
    }
    let pdf = Pdf::new(original).map_err(|error| match error {
        LoadPdfError::Decryption(_) => invalid("PDF requires a password"),
        LoadPdfError::Invalid => invalid("Invalid PDF"),
    })?;
    let pages = pdf.pages();
    if pages.is_empty() || pages.len() > MAX_PAGES {
        return Err(invalid("PDF is empty or exceeds the page count budget"));
    }
    let mut dimensions = Vec::with_capacity(pages.len());
    for page in pages.iter() {
        let (width, height) = page.render_dimensions();
        if !valid_dimension(width) || !valid_dimension(height) {
            return Err(invalid("PDF page dimensions exceed the budget"));
        }
        dimensions.push((width, height));
    }
    output.write_all(&(dimensions.len() as u32).to_le_bytes())?;
    for (width, height) in dimensions {
        output.write_all(&width.to_le_bytes())?;
        output.write_all(&height.to_le_bytes())?;
    }
    output.flush()?;

    let interpreter = InterpreterSettings::default();
    let render = RenderSettings::default();
    // Hayro's render caches have no eviction API. Keeping one page's cache
    // (fonts, embedded images) for the consecutive tile requests of that page
    // avoids re-interpreting them per tile, and replacing it on every page
    // change bounds the worker's memory by one page.
    let mut page_cache: Option<(usize, RenderCache)> = None;
    let mut request = [0; 18];
    while input.read(&mut request[..1])? != 0 {
        input.read_exact(&mut request[1..])?;
        let index = u32::from_le_bytes([request[0], request[1], request[2], request[3]]) as usize;
        let side = u16::from_le_bytes([request[4], request[5]]);
        if side == 0 || side > MAX_BITMAP_SIDE {
            return Err(invalid("Invalid PDF render request"));
        }
        let page = pages
            .get(index)
            .ok_or_else(|| invalid("Invalid PDF page"))?;
        let (width, height) = page.render_dimensions();
        let scale = f32::from(side) / width.max(height);
        // The rasterizer truncates scaled dimensions. Keep both sides positive,
        // even at thumbnail scale on unusually narrow pages.
        let settings = PixmapSettings {
            x_scale: scale.max(1.0_f32.next_up() / width),
            y_scale: scale.max(1.0_f32.next_up() / height),
            bg_color: WHITE,
        };
        let field = |at| {
            u32::from_le_bytes([
                request[at],
                request[at + 1],
                request[at + 2],
                request[at + 3],
            ])
        };
        let level = field(6);
        let detail = (level != u32::MAX).then(|| Tile {
            level,
            x: field(10),
            y: field(14),
        });
        let cache = if let Some((cached, cache)) = page_cache.as_mut() {
            if *cached != index {
                *cache = RenderCache::new();
                *cached = index;
            }
            cache
        } else {
            &mut page_cache.insert((index, RenderCache::new())).1
        };
        let raster = Raster {
            interpreter: &interpreter,
            render: &render,
            settings: &settings,
            detail,
            side,
            points: [width, height],
        };
        let bitmap = match catch_unwind(AssertUnwindSafe(|| render_page(page, cache, &raster))) {
            Ok(result) => result?,
            Err(_) => {
                // One page panicking the renderer must not kill the worker or
                // the reused cache for later pages; retry once with a fresh
                // cache, then reject the request.
                page_cache = None;
                let fresh = RenderCache::new();
                let retry = catch_unwind(AssertUnwindSafe(|| render_page(page, &fresh, &raster)))
                    .map_err(|_| invalid("PDF page failed to render"))?;
                retry?
            }
        };
        output.write_all(&bitmap.width().to_le_bytes())?;
        output.write_all(&bitmap.height().to_le_bytes())?;
        output.write_all(bitmap.data_as_u8_slice())?;
        output.flush()?;
    }
    Ok(())
}

fn valid_dimension(points: f32) -> bool {
    points.is_finite() && points > 0.0 && points <= MAX_PAGE_POINTS
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod limit {
    use super::{WORKER_BYTES, io};
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

    pub(super) struct Limit;

    pub(super) fn apply() -> io::Result<Limit> {
        let old = getrlimit(Resource::As);
        let bytes = WORKER_BYTES as u64;
        #[cfg(target_os = "macos")]
        let bytes = startup_address_space(old)?
            .saturating_add(bytes)
            .min(libc::RLIM_INFINITY - 1);
        let maximum = old.maximum.map_or(bytes, |limit| limit.min(bytes));
        let current = old.current.map_or(maximum, |limit| limit.min(maximum));
        setrlimit(
            Resource::As,
            Rlimit {
                current: Some(current),
                maximum: Some(maximum),
            },
        )?;
        Ok(Limit)
    }

    #[cfg(target_os = "macos")]
    fn startup_address_space(inherited: Rlimit) -> io::Result<u64> {
        use rustix::io::Errno;

        // Darwin counts mappings already reserved at launch. Find the smallest
        // limit the kernel accepts before adding the PDF allocation budget.
        let mut low = 0;
        let mut high = inherited.current.unwrap_or(libc::RLIM_INFINITY);
        while low < high {
            let midpoint = u64::midpoint(low, high);
            match setrlimit(
                Resource::As,
                Rlimit {
                    current: Some(midpoint),
                    maximum: inherited.maximum,
                },
            ) {
                Ok(()) => high = midpoint,
                Err(Errno::INVAL) => low = midpoint + 1,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(low)
    }
}

#[cfg(target_os = "windows")]
mod limit {
    use super::{WORKER_BYTES, io};
    use std::{
        mem::size_of_val,
        os::windows::io::{FromRawHandle, OwnedHandle},
        ptr::null,
    };
    use windows_sys::Win32::System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        Threading::GetCurrentProcess,
    };

    pub(super) fn apply() -> io::Result<OwnedHandle> {
        // SAFETY: Null attributes and name create a private, non-inheritable job.
        let job = unsafe { CreateJobObjectW(null(), null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: CreateJobObjectW returned a new, non-null owned handle.
        let owned = unsafe { OwnedHandle::from_raw_handle(job) };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        info.ProcessMemoryLimit = WORKER_BYTES;
        // SAFETY: The handle is live and the pointer and length describe the requested structure.
        if unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                size_of_val(&info) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Both the job handle and the current-process pseudo handle are valid.
        if unsafe { AssignProcessToJobObject(job, GetCurrentProcess()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(owned)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod limit {
    use super::io;

    pub(super) fn apply() -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "PDF worker requires an OS memory limit",
        ))
    }
}
