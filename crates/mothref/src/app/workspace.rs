// SPDX-License-Identifier: GPL-3.0-or-later
//! Owns tabs, persistence identities and worker completion routing.
use super::*;
use document::MAX_TABS;

/// Files queued for adding at once. The queue holds only small handles (the files
/// are read later by the bounded decode workers), so a drop of thousands of images
/// fits; past this the rest are refused with a notice.
const MAX_WAITING: usize = moth_platform::MAX_IMPORT_FILES;
pub(super) enum TabChange {
    None,
    Revealed,
    Switched,
    Closed,
    WindowClosed,
}
pub(super) enum Event {
    TabChanged,
    Opened,
    Saved,
    RecoveryResolved(std::path::PathBuf),
    Preferences(std::collections::BTreeMap<String, String>),
    Language(moth_ui::Locale),
}
pub(super) struct Pump<'a> {
    pub format: moth_io::ImageFormat,
    pub cursor: Option<[f32; 2]>,
    pub fallback: [f32; 2],
    pub upload: &'a mut dyn FnMut(&moth_io::Decoded),
    pub events: Vec<Event>,
}
pub(super) struct Workspace {
    pub(super) board: Document,
    pub(super) tabs: Vec<Document>,
    pub(super) library: bool,
    recovery_paths: Vec<moth_platform::boards::Recovery>,
    recent_paths: Vec<std::path::PathBuf>,
    pub(super) refresh_library: bool,
    /// Longest side added images are reduced to, or 0 to keep them (Settings › Adding).
    pub(super) reduce_side: u32,
    pub(super) auto_group_origin: bool,
    pub(super) confirm_close: bool,
    pub(super) closing_window: bool,
    /// Native Wayland drops span several drains of the bounded input queue.
    pub(super) receiving_drop: bool,
    pub(super) pdf: Option<pdf::Picker>,
    pdf_waiting: std::collections::VecDeque<std::path::PathBuf>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
impl Workspace {
    pub(super) fn next_pdf(&mut self) {
        if self
            .pdf
            .as_ref()
            .is_some_and(|picker| picker.board != self.board.ui_id())
        {
            self.pdf = None;
            self.pdf_waiting.clear();
        }
        if self.pdf.is_none()
            && let Some(path) = self.pdf_waiting.pop_front()
        {
            let zip = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
            match pdf::Picker::open(path, self.board.ui_id(), self.wake.clone()) {
                Ok(picker) => self.pdf = Some(picker),
                Err(error) => {
                    tracing::warn!(%error, "could not start import picker");
                    self.board.notices.message = if zip {
                        moth_ui::Text::ZipOpenFailed
                    } else {
                        moth_ui::Text::PdfOpenFailed
                    }
                    .into();
                }
            }
        }
    }

    pub(super) fn pdf_answer(&mut self, answer: pdf::Answer, format: moth_io::ImageFormat) {
        let Some(picker) = &mut self.pdf else { return };
        match answer {
            pdf::Answer::All => picker.select_all(true),
            pdf::Answer::None => picker.select_all(false),
            pdf::Answer::Cancel => self.pdf = None,
            pdf::Answer::Add
                if picker.can_add() && !self.board.locked && picker.board == self.board.ui_id() =>
            {
                let original = match &picker.original {
                    Some(pdf::Selection::Pdf(original)) => original,
                    Some(pdf::Selection::Zip(path, names)) => {
                        let selected = picker.selected();
                        let path = path.clone();
                        let names = names.clone();
                        if selected.len() + self.board.intake.waiting.len() > MAX_WAITING {
                            self.board.notices.message = moth_ui::Text::ImportBusy.into();
                            return;
                        }
                        if self.board.scene.len()
                            + self.board.intake.waiting.len()
                            + self.board.intake.pending.len()
                            + selected.len()
                            > 1_000_000
                        {
                            self.board.notices.message = moth_ui::Text::BoardFull.into();
                            return;
                        }
                        if !self.prepare_intake() {
                            return;
                        }
                        self.pdf = None;
                        for index in selected {
                            self.import_zip(path.clone(), names[index].clone(), format);
                        }
                        self.board.intake.burst.files_received();
                        self.next_pdf();
                        return;
                    }
                    None => return,
                };
                let view = &self.board.view;
                let center = view.viewport.center();
                let point = if center.is_finite() {
                    view.camera.world([center.x, center.y])
                } else {
                    [0.0, 0.0]
                };
                let batch = original.batch(
                    self.board.storage(),
                    &self.board.scene,
                    &picker.selected(),
                    point,
                );
                match batch {
                    Ok(batch) => {
                        if self.try_persist(moth_platform::boards::Request::ApplyBatch(batch)) {
                            self.pdf = None;
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "could not prepare PDF import");
                        self.board.notices.message = moth_ui::Text::PdfOpenFailed.into();
                    }
                }
            }
            pdf::Answer::Add => {}
        }
        self.next_pdf();
    }

    pub(super) fn recent_paths(&self) -> &[std::path::PathBuf] {
        &self.recent_paths
    }
    /// Whether a board file is open in this window, as the current board or a tab.
    pub(super) fn is_open(&self, path: &std::path::Path) -> bool {
        std::iter::once(&self.board)
            .chain(&self.tabs)
            .any(|document| std::path::Path::new(&document.file.path) == path)
    }
    /// A board left the library list: it must not come back with the next refresh.
    pub(super) fn forget_recent(&mut self, path: &std::path::Path) {
        self.recent_paths.retain(|p| p != path);
    }
    /// A board file was found at a new place: the recent list follows it.
    pub(super) fn move_recent(&mut self, from: &std::path::Path, to: &std::path::Path) {
        for path in &mut self.recent_paths {
            if path == from {
                *path = to.to_owned();
            }
        }
    }
    /// Boards whose recovery journal from an earlier session still holds changes.
    pub(super) fn unsaved_boards(&self) -> impl Iterator<Item = &std::path::Path> {
        self.recovery_paths
            .iter()
            .filter_map(|entry| entry.destination.as_deref())
    }
    pub(super) fn recovery_paths(&self) -> &[moth_platform::boards::Recovery] {
        &self.recovery_paths
    }
    pub(super) fn forget_recovery(&mut self, journal: &std::path::Path) -> bool {
        let before = self.recovery_paths.len();
        self.recovery_paths.retain(|entry| entry.journal != journal);
        self.recovery_paths.len() != before
    }
    pub(super) fn dismiss_recovery(&mut self, index: usize) {
        if let Some(entry) = self.recovery_paths.get(index) {
            self.persist(moth_platform::boards::Request::DiscardRecovery(
                entry.journal.clone(),
            ));
        }
    }
    pub(super) fn restore_recovery(&mut self, index: usize) {
        if self.board.scene.is_empty()
            && self.board.idle()
            && let Some(entry) = self.recovery_paths.get(index)
        {
            let journal = entry.journal.clone();
            self.restore_journal(journal);
        }
    }

    pub(super) fn restore_journal(&mut self, journal: std::path::PathBuf) {
        self.library = false;
        if self.try_persist(moth_platform::boards::Request::Restore(journal.clone())) {
            self.board.file.restoring = Some(journal);
        }
    }

    pub(super) fn new(board: Document, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            board,
            tabs: Vec::new(),
            library: true,
            recovery_paths: Vec::new(),
            recent_paths: Vec::new(),
            reduce_side: 0,
            auto_group_origin: false,
            refresh_library: false,
            confirm_close: false,
            closing_window: false,
            receiving_drop: false,
            pdf: None,
            pdf_waiting: Default::default(),
            wake,
        }
    }
    // A close targets the active tab until its journal has been released.
    fn navigation_blocked(&self) -> bool {
        self.confirm_close || self.board.cancelling_open()
    }
    /// Removes a board for another window. `None` for the only board: a window
    /// always shows one.
    pub(super) fn take(&mut self, slot: usize) -> Option<Document> {
        if self.navigation_blocked() || self.tabs.is_empty() || slot > self.tabs.len() {
            return None;
        }
        let board = if slot == 0 {
            let next = self.tabs.pop()?;
            std::mem::replace(&mut self.board, next)
        } else {
            self.tabs.remove(slot - 1)
        };
        board.decode().requests.schedule([]);
        self.library = false;
        Some(board)
    }
    /// Shows a board from another window as the active tab.
    pub(super) fn adopt(&mut self, board: Document) {
        let previous = std::mem::replace(&mut self.board, board);
        // A blank board that was never used is not worth a tab.
        if previous.scene.is_empty() && previous.file.path.is_empty() && previous.idle() {
            drop(previous);
        } else {
            self.tabs.push(previous);
        }
        self.library = false;
    }
    /// Every board of a window that is closing, except a blank unused one.
    pub(super) fn into_documents(self) -> Vec<Document> {
        std::iter::once(self.board)
            .chain(self.tabs)
            .filter(|b| !(b.scene.is_empty() && b.file.path.is_empty() && b.idle()))
            .collect()
    }
    pub(super) fn activate(&mut self, index: usize) -> TabChange {
        if self.navigation_blocked() || index > self.tabs.len() || (index == 0 && !self.library) {
            return TabChange::None;
        }
        self.library = false;
        if index == 0 {
            return TabChange::Revealed;
        }
        self.board.decode().requests.schedule([]);
        std::mem::swap(&mut self.board, &mut self.tabs[index - 1]);
        TabChange::Switched
    }
    pub(super) fn request_close(&mut self, window: bool) -> TabChange {
        if self.board.cancelling_open() {
            self.closing_window |= window;
            return TabChange::None;
        }
        self.closing_window = window;
        self.library = false;
        if let Some(cancel) = &self.board.intake.open_cancel
            && !self.board.file.dirty
        {
            cancel.store(true, Ordering::Relaxed);
            self.board.decode().requests.schedule([]);
        } else if self.board.file.dirty || !self.board.idle() {
            self.confirm_close = true;
        } else {
            self.board.discard();
        }
        TabChange::None
    }
    pub(super) fn finish_close(&mut self) -> anyhow::Result<TabChange> {
        self.confirm_close = false;
        if let Some(board) = self.tabs.pop() {
            self.board = board;
            self.library = false;
            if self.closing_window {
                self.request_close(true);
            }
            Ok(TabChange::Switched)
        } else if self.closing_window {
            Ok(TabChange::WindowClosed)
        } else {
            self.board = Document::new(self.wake.clone(), false)?;
            self.library = true;
            self.refresh_library = true;
            Ok(TabChange::Closed)
        }
    }
    pub(super) fn new_board(&mut self) -> TabChange {
        if self.navigation_blocked() {
            return TabChange::None;
        }
        if self.board.scene.is_empty()
            && self.board.file.path.is_empty()
            && !self.board.file.dirty
            && self.board.idle()
        {
            return self.activate(0);
        }
        if self.tabs.len() + 1 >= MAX_TABS {
            self.board.notices.message = moth_ui::Text::TabLimit.into();
            return TabChange::None;
        }
        match Document::new(self.wake.clone(), false) {
            Ok(board) => {
                self.board.decode().requests.schedule([]);
                let previous = std::mem::replace(&mut self.board, board);
                self.tabs.push(previous);
                self.library = false;
                return TabChange::Switched;
            }
            Err(error) => self.board.notices.message = error.to_string().into(),
        }
        TabChange::None
    }
    pub(super) fn open_in_tab(&mut self, path: std::path::PathBuf) -> TabChange {
        if self.navigation_blocked() {
            return TabChange::None;
        }
        if std::path::Path::new(&self.board.file.path) == path {
            return self.activate(0);
        }
        if let Some(index) = self
            .tabs
            .iter()
            .position(|b| std::path::Path::new(&b.file.path) == path)
        {
            return self.activate(index + 1);
        }
        if !self.board.scene.is_empty() || !self.board.file.path.is_empty() || !self.board.idle() {
            let count = self.tabs.len();
            self.new_board();
            if self.tabs.len() == count {
                return TabChange::None;
            }
        }
        self.library = false;
        self.open_board(path);
        TabChange::Switched
    }
    pub(super) fn persist(&mut self, request: moth_platform::boards::Request) {
        self.try_persist(request);
    }
    /// Keep each accepted stroke visible until its own journal reply arrives.
    pub(super) fn persist_ink(&mut self, mut item: Item, shared: bool) {
        let mut batch = Vec::new();
        if shared {
            // A parent missing from the scene is queued ahead of us in the journal.
            let pending = self
                .board
                .intake
                .pending_ink
                .iter()
                .filter_map(|stroke| stroke.parent)
                .find(|id| self.board.scene.get(*id).is_none());
            if let Some(layer) =
                super::groups::drawing_parent(&self.board.scene, &mut item, pending)
            {
                batch.push((Command::Insert(layer), None));
            }
        }
        batch.push((Command::Insert(item.clone()), None));
        if self.try_persist(moth_platform::boards::Request::ApplyBatch(batch)) {
            self.board.intake.pending_ink.push_back(item);
        }
    }
    pub(super) fn try_persist(&mut self, request: moth_platform::boards::Request) -> bool {
        use moth_platform::boards::Request;
        if self.board.intake.loading
            && !matches!(&request, Request::Preferences(_) | Request::SaveSettings(_))
        {
            self.board.notices.message = moth_ui::Text::StorageBusy.into();
            return false;
        }
        if !matches!(
            &request,
            Request::Preferences(_) | Request::SaveSettings(_) | Request::Export(_)
        ) && !self.finish_added()
        {
            self.board.notices.message = moth_ui::Text::StorageBusy.into();
            return false;
        }
        let loading = matches!(
            &request,
            Request::Open(_)
                | Request::OpenSnapshot(_)
                | Request::OpenInteractive { .. }
                | Request::OpenBackup(_)
                | Request::Restore(_)
                | Request::ImportBee(_)
                | Request::ImportPur(_)
        );
        if self.board.locked
            && matches!(
                &request,
                Request::Apply(..)
                    | Request::ApplyBatch(..)
                    | Request::OriginalGeometry { .. }
                    | Request::Undo
                    | Request::Redo
                    | Request::ImportBee(..)
                    | Request::ImportPur(..)
            )
        {
            return false;
        }
        let exporting = matches!(&request, Request::Export(_));
        match self.board.boards().requests.try_send(request) {
            Ok(()) => {
                if exporting {
                    self.board.file.exporting = true;
                    self.board.notices.export_message = None;
                }
                self.board.intake.in_flight += 1;
                self.board.intake.loading |= loading;
                true
            }
            Err(_) => {
                self.board.notices.message = moth_ui::Text::StorageBusy.into();
                false
            }
        }
    }
    pub(super) fn persist_batch(&mut self, commands: Vec<(Command, Option<Handle>)>) {
        self.persist(moth_platform::boards::Request::ApplyBatch(commands));
    }
    pub(super) fn discard(&mut self) {
        self.board.discard();
    }
    pub(super) fn open_board(&mut self, path: std::path::PathBuf) {
        if self.board.scene.is_empty() && self.board.idle() && !self.board.file.dirty {
            self.pdf = None;
            self.pdf_waiting.clear();
            self.board.file.conversion = None;
            self.board.notices.conversion_prompt = false;
            self.board.file.path = path.to_string_lossy().into_owned();
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let allow_copy = self.board.decode().cache().mode() == moth_io::CacheMode::Full;
            if self.try_persist(moth_platform::boards::Request::OpenInteractive {
                path,
                allow_copy,
                cancel: cancel.clone(),
            }) {
                self.board.intake.open_cancel = Some(cancel);
            }
        } else {
            self.board.notices.message = moth_ui::Text::OpenEmpty.into();
        }
    }
    pub(super) fn open_backup(
        &mut self,
        original: std::path::PathBuf,
        backup: std::path::PathBuf,
    ) -> TabChange {
        if self.navigation_blocked() {
            return TabChange::None;
        }
        if !self.board.scene.is_empty()
            || !self.board.file.path.is_empty()
            || self.board.file.dirty
            || !self.board.idle()
        {
            let count = self.tabs.len();
            self.new_board();
            if self.tabs.len() == count {
                return TabChange::None;
            }
        }
        self.library = false;
        self.board.file.conversion = None;
        self.board.notices.conversion_prompt = false;
        self.board.file.backup_origin = Some(original);
        self.persist(moth_platform::boards::Request::OpenBackup(backup));
        TabChange::Switched
    }
    pub(super) fn import_foreign(&mut self, path: std::path::PathBuf) -> TabChange {
        if self.navigation_blocked() {
            return TabChange::None;
        }
        if !self.board.scene.is_empty() || !self.board.file.path.is_empty() || !self.board.idle() {
            let count = self.tabs.len();
            self.new_board();
            if self.tabs.len() == count {
                return TabChange::None;
            }
        }
        self.library = false;
        self.board.file.path = String::new();
        if self.board.idle() {
            self.board.file.conversion = Some((path.clone(), 0));
            let request = if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pur"))
            {
                moth_platform::boards::Request::ImportPur(path)
            } else {
                moth_platform::boards::Request::ImportBee(path)
            };
            self.persist(request);
        }
        TabChange::Switched
    }
    /// Windows OLE supplies no release position. Reveal only an accepted first
    /// image drop, ignoring the stale pointer from before the drag.
    pub(super) fn drop_without_position(
        &mut self,
        path: std::path::PathBuf,
        format: moth_io::ImageFormat,
        cursor: &mut Option<[f32; 2]>,
    ) -> TabChange {
        let blank = self.board.scene.is_empty()
            && self.board.file.path.is_empty()
            && !self.board.file.dirty;
        let queued = self.board.intake.burst.queued();
        let change = self.import(path, format);
        if blank && self.board.intake.burst.queued() > queued {
            *cursor = None;
            if self.library {
                return self.activate(0);
            }
        }
        change
    }

    pub(super) fn import(
        &mut self,
        path: std::path::PathBuf,
        format: moth_io::ImageFormat,
    ) -> TabChange {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf") || ext.eq_ignore_ascii_case("zip"))
        {
            if !self.board.locked
                && !self.board.intake.loading
                && self.pdf_waiting.len() < MAX_WAITING
            {
                self.pdf_waiting.push_back(path);
                self.next_pdf();
                if self.library {
                    self.library = false;
                    return TabChange::Revealed;
                }
            }
            return TabChange::None;
        }
        self.board.intake.burst.receiving_files();
        let image = !path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["moth", "bee", "pur"]
                .iter()
                .any(|board| e.eq_ignore_ascii_case(board))
        });
        if self.reduce_side > 0
            && image
            && !self.board.locked
            && !self.board.intake.loading
            && !self.board.file.discarding
        {
            // Reduction reads the file, so it runs on the clipboard worker; the file
            // comes back as a reduced copy or, when it already fits, unchanged.
            self.board.intake.reducing.push_back(path);
            self.board.intake.burst.queue_file();
            self.send_reductions();
            return TabChange::None;
        }
        self.import_source(path, None, format)
    }
    /// Hands queued files to the clipboard worker, one at a time (its queue holds one).
    pub(super) fn send_reductions(&mut self) {
        while let Some(path) = self.board.intake.reducing.pop_front() {
            match self
                .board
                .clipboard()
                .requests
                .try_send(moth_platform::ClipboardRequest::Reduce(
                    path,
                    self.reduce_side,
                )) {
                Ok(()) => self.board.intake.pasting += 1,
                Err(error) => {
                    if let moth_platform::ClipboardRequest::Reduce(path, _) = error.into_inner() {
                        self.board.intake.reducing.push_front(path);
                    }
                    break;
                }
            }
        }
    }
    pub(super) fn import_zip(
        &mut self,
        path: std::path::PathBuf,
        member: String,
        format: moth_io::ImageFormat,
    ) -> TabChange {
        self.board.intake.burst.receiving_files();
        self.import_source(path, Some(member), format)
    }
    fn import_source(
        &mut self,
        path: std::path::PathBuf,
        member: Option<String>,
        format: moth_io::ImageFormat,
    ) -> TabChange {
        if !self.prepare_intake() {
            return TabChange::None;
        }
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("moth"))
        {
            self.open_board(path);
            return TabChange::None;
        }
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("bee") || e.eq_ignore_ascii_case("pur"))
        {
            return self.import_foreign(path);
        }
        if self.board.scene.len()
            + self.board.intake.waiting.len()
            + self.board.intake.pending.len()
            >= 1_000_000
        {
            self.board.notices.message = moth_ui::Text::BoardFull.into();
            return TabChange::None;
        }
        if self.board.intake.waiting.len() >= MAX_WAITING {
            self.board.notices.message = moth_ui::Text::ImportBusy.into();
            return TabChange::None;
        }
        let source = match member {
            Some(member) => self.board.storage().register_zip(path, member),
            None => self.board.storage().register(path),
        };
        match source {
            Ok(h) => {
                self.board.intake.waiting.push(h);
                self.board.intake.burst.queue_file();
            }
            Err(e) => self.board.notices.message = e.to_string().into(),
        }
        self.queue_decodes(format);
        TabChange::None
    }
    pub(super) fn queue_decodes(&mut self, format: moth_io::ImageFormat) {
        while let Some(&handle) = self.board.intake.waiting.last() {
            match self.board.decode().requests.try_send(moth_io::Request {
                pdf_page: None,
                tile: None,
                handle,
                side: 256,
                format,
                blob: None,
            }) {
                Ok(()) => {
                    self.board.intake.waiting.pop();
                    self.board.intake.pending.insert(handle, Pending::Import);
                }
                Err(_) => break,
            }
        }
    }
    pub(super) fn complete(
        &mut self,
        done: moth_io::Completion,
        point: [f32; 2],
        active: bool,
        pump: &mut Pump<'_>,
    ) {
        if let Some(hash) = done.request.blob {
            self.board.decode().requests.acknowledge(done.request);
            if !active || !self.board.decode().requests.current(done.request) {
                return;
            }
            match done.result {
                Ok(image) if image.hash == hash => (pump.upload)(&image),
                Ok(_) => {
                    self.board.intake.failed.insert(done.request.handle);
                    self.board.notices.message = moth_ui::Text::SourceChanged.into();
                }
                Err(error) => {
                    self.board.intake.failed.insert(done.request.handle);
                    self.board.notices.message = error.to_string().into();
                }
            }
            return;
        }
        let Some(pending) = self.board.intake.pending.remove(&done.request.handle) else {
            return;
        };
        let paste = !matches!(pending, Pending::Import);
        let point = match pending {
            Pending::Positioned(point) => point,
            _ => point,
        };
        match done.result {
            Ok(image) => {
                self.begin_batch();
                // Both pastes and drops land under the cursor; drops cascade to stay visible.
                let (p, offset) = if paste {
                    (point, 0.)
                } else {
                    (point, (self.board.scene.len() % 10) as f32 * 24.)
                };
                let width = (image.original[0] as f32).min(600.);
                let height = width * image.original[1] as f32 / image.original[0] as f32;
                let mut item = Item::image(
                    image.hash,
                    Rect {
                        x: p[0] - width / 2. + offset,
                        y: p[1] - height / 2. + offset,
                        width,
                        height,
                    },
                    self.board.scene.top(),
                );
                if !paste {
                    item.name = self.board.storage().source_name(done.request.handle);
                }
                item.source = self.board.storage().source_of(done.request.handle);
                item.parent = super::groups::landing(&self.board.scene, point);
                self.board.intake.burst.add(item.id);
                self.persist(moth_platform::boards::Request::apply(
                    Command::Insert(item),
                    Some(done.request.handle),
                ));
                if active {
                    (pump.upload)(&image);
                }
            }
            Err(e) => {
                if let Some(hash) = done.failure_hash {
                    self.begin_batch();
                    let p = point;
                    let mut item = Item::image(
                        hash,
                        Rect {
                            x: p[0] - 120.,
                            y: p[1] - 90.,
                            width: 240.,
                            height: 180.,
                        },
                        self.board.scene.top(),
                    );
                    if !paste {
                        item.name = self.board.storage().source_name(done.request.handle);
                    }
                    item.source = self.board.storage().source_of(done.request.handle);
                    item.parent = super::groups::landing(&self.board.scene, point);
                    self.board.intake.burst.add(item.id);
                    self.persist(moth_platform::boards::Request::apply(
                        Command::Insert(item),
                        Some(done.request.handle),
                    ));
                }
                self.board.intake.failed.insert(done.request.handle);
                self.board.notices.message = e.to_string().into();
                tracing::warn!(error=%e,"image load failed");
            }
        }
    }
    fn drain_results(&mut self, active: bool, pump: &mut Pump<'_>) {
        let point = self.board.cursor_point(pump.cursor, pump.fallback);
        // Edits answered by the worker, journaled once the queue has been read.
        let mut deferred: Vec<Vec<(Command, Option<Handle>)>> = Vec::new();
        while let Ok(done) = self.board.boards().results.try_recv() {
            use super::confirmed::{self, Change};
            use moth_platform::boards::Completion;
            let finishes = !matches!(
                done,
                Completion::Saving(_)
                    | Completion::Loading { .. }
                    | Completion::Recovery(_)
                    | Completion::Recent(_)
                    | Completion::Preferences(_)
                    | Completion::Settings(_)
            );
            let mut confirmed_ink = None;
            if finishes {
                self.board.intake.in_flight = self.board.intake.in_flight.saturating_sub(1);
                // Ink can only be queued behind other ink, so its replies form a
                // FIFO prefix. Progress messages above never consume a preview.
                confirmed_ink = self
                    .board
                    .intake
                    .pending_ink
                    .pop_front()
                    .map(|item| item.id);
            }
            if self.board.cancelling_open() {
                // A completion may already be queued when the user clicks Close.
                if matches!(
                    done,
                    Completion::Loading { .. } | Completion::Opened(..) | Completion::Failed(_)
                ) {
                    continue;
                }
            } else if matches!(done, Completion::Opened(..) | Completion::Failed(_)) {
                self.board.intake.open_cancel = None;
            }
            // A new board starts without the old one's motion; its own may begin now.
            let fresh = match &done {
                Completion::Loading { .. } => self.board.scene.is_empty(),
                Completion::Opened(..) | Completion::Imported(..) => true,
                _ => false,
            };
            if fresh {
                self.board.motion.clear();
            }
            match confirmed::confirm(&mut self.board, done) {
                Change::Loading {
                    first,
                    bounds,
                    errors,
                } => {
                    self.board.notify_errors(errors);
                    if bounds.is_some() {
                        self.board.intake.loading_bounds = bounds;
                    }
                    if first {
                        self.board.intake.loading_bounds = self
                            .board
                            .intake
                            .loading_bounds
                            .or_else(|| self.board.scene.bounds());
                        self.board.fit();
                        if active {
                            pump.events.push(Event::Opened);
                        }
                    }
                    self.board.notices.message = moth_ui::Text::StorageBusy.into();
                }
                Change::Applied {
                    ids,
                    inserted,
                    batch,
                    errors,
                } => {
                    self.board.notify_errors(errors);
                    if let Some(id) = confirmed_ink {
                        self.board.motion.remove(id);
                        // Select the stroke consistently even when its layer was inserted with it.
                        self.board.selection = HashSet::from([id]);
                    } else if batch {
                        if !inserted.is_empty() {
                            self.board.selection = inserted.into_iter().collect();
                        } else if self.board.selection.is_empty() {
                            self.board.selection = ids.into_iter().collect();
                        }
                    }
                    self.board
                        .selection
                        .retain(|id| self.board.scene.get(*id).is_some());
                    self.board.settle_groups();
                }
                Change::Opened {
                    recovered,
                    destination,
                } => {
                    if let Some(journal) = self.board.file.restoring.take() {
                        self.forget_recovery(&journal);
                        pump.events.push(Event::RecoveryResolved(journal));
                    }
                    self.board.file.path = destination
                        .map_or_else(String::new, |path| path.to_string_lossy().into_owned());
                    let progressed = self.board.intake.loading_bounds.take().is_some();
                    self.board.intake.loading = false;
                    if !self.board.file.path.is_empty() {
                        self.board.reference_data(None);
                    }
                    if let Some(journal) = self.board.file.restart_journal.take() {
                        self.persist(moth_platform::boards::Request::DiscardRecovery(journal));
                    }
                    if active {
                        pump.events.push(Event::Opened);
                    }
                    self.board.notices.message = (if self.board.file.backup_origin.is_some() {
                        moth_ui::Text::BackupOpened
                    } else if recovered {
                        moth_ui::Text::Recovered
                    } else {
                        moth_ui::Text::Opened
                    })
                    .into();
                    if !progressed {
                        self.board.fit();
                    }
                }
                Change::Imported { skipped, errors } => {
                    self.board.notify_errors(errors);
                    if let Some((_, count)) = &mut self.board.file.conversion {
                        *count = skipped;
                    }
                    self.board.notices.conversion_prompt = true;
                    self.board.intake.loading = false;
                    self.board.intake.loading_bounds = None;
                    if active {
                        pump.events.push(Event::Opened);
                    }
                    self.board.file.path = String::new();
                    self.board.notices.message = if skipped == 0 {
                        moth_ui::Text::Imported.into()
                    } else {
                        moth_ui::Message::Count(moth_ui::Text::ImportSkippedCount, skipped)
                    };
                    self.board.fit();
                }
                Change::Saved => {
                    self.board.file.backup_origin = None;
                    self.board.file.saving = None;
                    if self.board.refs.unsaved {
                        self.board
                            .reference_data(Some(Box::new(self.board.refs.data.clone())));
                    }
                    if active {
                        pump.events.push(Event::Saved);
                    }
                    let timed = std::mem::take(&mut self.board.file.autosaving);
                    let path = std::path::PathBuf::from(&self.board.file.path);
                    self.recent_paths.retain(|p| p != &path);
                    self.recent_paths.insert(0, path);
                    self.recent_paths
                        .truncate(moth_platform::library::MAX_BOARDS);
                    self.refresh_library = true;
                    if !timed {
                        self.board.notices.message = moth_ui::Text::Saved.into();
                        self.board.notices.flash =
                            Some((moth_ui::Text::Saved.into(), true, Instant::now()));
                    }
                    if self.board.file.close_after_save {
                        self.discard();
                    }
                }
                Change::Other(done) => match *done {
                    Completion::Saving(progress) => self.board.file.saving = Some(progress),
                    Completion::Recovery(paths) => self.recovery_paths = paths,
                    Completion::Recent(paths) => {
                        if self.recent_paths.is_empty() {
                            self.recent_paths = paths;
                            self.refresh_library = true;
                        }
                    }
                    Completion::References(result) => {
                        self.board.refs.pending = false;
                        let saved_view = std::mem::take(&mut self.board.refs.saving_view);
                        self.board.refs.hits = None;
                        match result {
                            Ok(data) => {
                                self.board.refs.data = *data;
                                if saved_view {
                                    self.board.notices.flash = Some((
                                        moth_ui::Text::BookmarkSaved.into(),
                                        true,
                                        Instant::now(),
                                    ));
                                }
                                self.board.refs.unsaved = false;
                            }
                            Err(error) => {
                                tracing::warn!(%error,"local references unavailable");
                                self.board.refs.failed = true;
                                self.board.notices.flash = Some((
                                    moth_ui::Text::LocalFailure.into(),
                                    false,
                                    Instant::now(),
                                ));
                            }
                        }
                    }
                    Completion::Preferences(values) => {
                        pump.events.push(Event::Preferences(values));
                    }
                    Completion::Settings(code) => {
                        if let Some(language) = moth_ui::Locale::from_code(&code) {
                            pump.events.push(Event::Language(language));
                        }
                    }
                    Completion::RecoveryDiscarded(path) => {
                        self.forget_recovery(&path);
                        pump.events.push(Event::RecoveryResolved(path));
                    }
                    Completion::Gamut(mut gamut, card) => {
                        self.board.file.exporting = false;
                        let Some(card) = card else {
                            self.board.notices.gamut = Some(gamut);
                            continue;
                        };
                        // Updating a card keeps its place, view and order.
                        if let Some(item) = self.board.scene.get(card)
                            && let Some(old) = item.gamut()
                        {
                            gamut.view = old.view;
                            gamut.sort = old.sort;
                            let mut updated = item.clone();
                            updated.content = moth_scene::Content::Gamut(Box::new(gamut));
                            deferred.push(vec![
                                (Command::Remove(card), None),
                                (Command::Insert(updated), None),
                            ]);
                        }
                    }
                    Completion::Source(outcome) => {
                        use moth_platform::export::SourceOutcome;
                        self.board.file.exporting = false;
                        let language = moth_ui::locale();
                        let say = |key| moth_ui::translated(language, key);
                        let (message, ok): (moth_ui::Message, bool) = match outcome {
                            SourceOutcome::Shown => (moth_ui::Text::SourceShown.into(), true),
                            SourceOutcome::Opened => (moth_ui::Text::SourceOpened.into(), true),
                            SourceOutcome::InArchive(entry) => (
                                say(moth_ui::Text::SourceInArchive)
                                    .replace("{name}", &entry)
                                    .into(),
                                true,
                            ),
                            SourceOutcome::Missing(path) => (
                                say(moth_ui::Text::SourceMissing)
                                    .replace("{path}", &path)
                                    .into(),
                                false,
                            ),
                            SourceOutcome::Unknown => (moth_ui::Text::NoSource.into(), false),
                        };
                        self.board.notices.message = message.clone();
                        self.board.notices.flash = Some((message, ok, Instant::now()));
                    }
                    Completion::PixelInfo(info) => {
                        self.board.file.exporting = false;
                        self.board.notices.message = info.summary().into();
                        self.board.notices.export_message = None;
                        self.board.notices.pixel_info = Some(info);
                    }
                    Completion::Exported(value) => {
                        self.board.file.exporting = false;
                        self.board.notices.message = if value == "Image opened in system viewer" {
                            moth_ui::Text::ViewerOpened.into()
                        } else if value.is_empty() {
                            moth_ui::Text::Exported.into()
                        } else {
                            value.into()
                        };
                        self.board.notices.export_message =
                            Some(self.board.notices.message.clone());
                    }
                    Completion::Failed(e) => {
                        if self.board.file.saving.take().is_some() {
                            self.board.notices.flash =
                                Some((e.clone().into(), false, Instant::now()));
                        }
                        self.board.file.autosaving = false;
                        if self.board.file.exporting {
                            self.board.file.exporting = false;
                            self.board.notices.export_message = Some(e.clone().into());
                        }
                        self.finish_added();
                        self.board.file.restoring = None;
                        // An open refused by another process gets a dialog instead
                        // of the notice; capture the path before loading clears it.
                        let busy = (e == "This board is already open in another process.")
                            .then(|| self.board.file.path.clone())
                            .filter(|path| !path.is_empty());
                        if self.board.intake.loading {
                            self.board.file.restart_journal = None;
                            self.board.intake.loading = false;
                            self.board.intake.loading_bounds = None;
                            self.board.file.path.clear();
                            self.board.file.dirty = !self.board.scene.is_empty();
                        }
                        if let Some(path) = busy {
                            self.board.notices.board_busy = Some(path);
                        } else {
                            self.board.notices.message = e.into();
                        }
                        self.board.file.close_after_save = false;
                    }
                    _ => {}
                },
            }
        }
        if self.board.cancelling_open() && self.board.intake.in_flight == 0 {
            self.board.discard();
        }
        for batch in deferred {
            self.persist_batch(batch);
        }
        while self.can_complete_import() {
            let Ok(done) = self.board.decode().results.try_recv() else {
                break;
            };
            self.complete(done, point, active, pump);
        }
        while self.can_complete_import() {
            let Ok(result) = self.board.clipboard().results.try_recv() else {
                break;
            };
            match result {
                moth_platform::ClipboardCompletion::Discarded(result) => match result {
                    Ok(()) => self.board.file.discarded = true,
                    Err(error) => {
                        self.board.file.discarding = false;
                        if self.board.cancelling_open() {
                            self.board.intake.open_cancel = None;
                            self.board.intake.loading = false;
                            self.board.file.path.clear();
                            self.board.file.dirty = !self.board.scene.is_empty();
                        }
                        self.board.notices.message = error.to_string().into();
                    }
                },
                completion @ (moth_platform::ClipboardCompletion::Pasted(Ok(_))
                | moth_platform::ClipboardCompletion::Dropped(_, _)
                | moth_platform::ClipboardCompletion::GifFrame(Ok(_), _)) => {
                    let ((handle, image), pending) = match completion {
                        moth_platform::ClipboardCompletion::Pasted(Ok(image)) => {
                            (image, Pending::Paste)
                        }
                        moth_platform::ClipboardCompletion::Dropped(image, at)
                        | moth_platform::ClipboardCompletion::GifFrame(Ok(image), at) => {
                            (image, Pending::Positioned(at))
                        }
                        _ => unreachable!("successful image staging matched above"),
                    };
                    self.board.intake.pasting = self.board.intake.pasting.saturating_sub(1);
                    if self.board.scene.len()
                        + self.board.intake.waiting.len()
                        + self.board.intake.pending.len()
                        < 1_000_000
                    {
                        self.board.intake.pending.insert(handle, pending);
                        self.complete(
                            moth_io::Completion {
                                request: moth_io::Request {
                                    pdf_page: None,
                                    tile: None,
                                    handle,
                                    side: 256,
                                    format: pump.format,
                                    blob: None,
                                },
                                result: Ok(image),
                                failure_hash: None,
                            },
                            point,
                            active,
                            pump,
                        );
                    } else {
                        self.board.notices.message = moth_ui::Text::BoardFull.into();
                    }
                    self.board.intake.burst.files_received();
                }
                moth_platform::ClipboardCompletion::GifFrame(Err(error), _) => {
                    self.board.intake.pasting = self.board.intake.pasting.saturating_sub(1);
                    tracing::warn!(%error, "could not stage GIF frame");
                    self.board.notices.message = moth_ui::Text::GifFailed.into();
                }
                moth_platform::ClipboardCompletion::Reduced(Ok((handle, image))) => {
                    self.board.intake.pasting = self.board.intake.pasting.saturating_sub(1);
                    self.board.intake.pending.insert(handle, Pending::Import);
                    self.complete(
                        moth_io::Completion {
                            request: moth_io::Request {
                                pdf_page: None,
                                tile: None,
                                handle,
                                side: 256,
                                format: pump.format,
                                blob: None,
                            },
                            result: Ok(image),
                            failure_hash: None,
                        },
                        point,
                        active,
                        pump,
                    );
                    self.send_reductions();
                }
                moth_platform::ClipboardCompletion::Reduced(Err(error)) => {
                    self.board.intake.pasting = self.board.intake.pasting.saturating_sub(1);
                    self.board.notices.message = error.to_string().into();
                    self.send_reductions();
                }
                moth_platform::ClipboardCompletion::Keep(path) => {
                    self.board.intake.pasting = self.board.intake.pasting.saturating_sub(1);
                    let change = self.import_source(path, None, pump.format);
                    if active && matches!(change, TabChange::Switched) {
                        pump.events.push(Event::TabChanged);
                    }
                    self.send_reductions();
                }
                moth_platform::ClipboardCompletion::Files(paths) => {
                    self.board.intake.pasting = self.board.intake.pasting.saturating_sub(1);
                    for path in paths {
                        let change = self.import(path, pump.format);
                        if active && matches!(change, TabChange::Switched) {
                            pump.events.push(Event::TabChanged);
                        }
                    }
                    self.board.intake.burst.files_received();
                }
                moth_platform::ClipboardCompletion::Pasted(Err(
                    moth_platform::PlatformError::EmptyClipboard,
                )) => {
                    self.board.intake.pasting = self.board.intake.pasting.saturating_sub(1);
                    self.board.notices.message = moth_ui::Text::ClipboardEmpty.into();
                    self.board.notices.flash = Some((
                        moth_ui::Text::ClipboardEmpty.into(),
                        false,
                        std::time::Instant::now(),
                    ));
                }
                moth_platform::ClipboardCompletion::Pasted(Err(e)) => {
                    self.board.intake.pasting = self.board.intake.pasting.saturating_sub(1);
                    self.board.notices.message = e.to_string().into();
                    self.board.notices.flash =
                        Some((e.to_string().into(), false, std::time::Instant::now()));
                }
            }
        }
        self.queue_decodes(pump.format);
        self.settle_intake();
        if self.board.idle()
            && let Some(ids) = self.board.intake.layout_fit.take()
            && !ids.is_empty()
        {
            self.board.view.fit_selection(&self.board.scene, &ids);
        }
    }
    /// Runs the autosave timer of every open board, the background tabs too, and
    /// returns the earliest moment one of them needs another look.
    pub(super) fn autosave(&mut self, interval: Duration, now: Instant) -> Option<Instant> {
        std::iter::once(&mut self.board)
            .chain(self.tabs.iter_mut())
            .filter_map(|board| board.autosave(interval, now))
            .min()
    }
    pub(super) fn pump(&mut self, mut pump: Pump<'_>) -> Vec<Event> {
        self.next_pdf();
        for index in 0..self.tabs.len() {
            std::mem::swap(&mut self.board, &mut self.tabs[index]);
            self.drain_results(false, &mut pump);
            std::mem::swap(&mut self.board, &mut self.tabs[index]);
        }
        self.drain_results(true, &mut pump);
        pump.events
    }
}
