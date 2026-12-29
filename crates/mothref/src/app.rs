// SPDX-License-Identifier: GPL-3.0-or-later
//! Coordinates native events, intents and the independent application subsystems.
use crate::gpu::Gpu;
use input::InputState;
use moth_format::Handle;
use moth_platform::Platform;
use moth_platform::input::{Input, NativeEvent, Phase};
use moth_scene::{BlobId, Camera, Command, Item, Rect, Scene, Transform, Uuid};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy},
    keyboard::{Key, NamedKey},
    window::{Window, WindowId},
};
#[derive(Debug)]
pub enum Wake {
    Shutdown,
    Global(moth_platform::shortcuts::Shortcut),
    Ready,
    NativeInput(WindowId),
    Repaint {
        window: WindowId,
        when: Instant,
        pass: u64,
    },
}
enum Pending {
    Import,
    Paste,
    Positioned([f32; 2]),
}
/// Inline note editor state; the draft is committed (or discarded) on focus loss.
struct Editing {
    id: Uuid,
    parent: Option<Uuid>,
    /// Text before editing began, so an unchanged note is not rewritten.
    original: note_edit::Draft,
    /// Live text as the user types.
    draft: note_edit::Draft,
    /// World anchor where the editor floats, independent of scene timing.
    anchor: [f32; 2],
    font_size: f32,
    original_font_size: f32,
    color: u8,
    original_color: u8,
    width: f32,
    wrap: bool,
    markup: bool,
    /// Explicit styles for text typed at the caret.
    inline_typing: Option<u8>,
    history: note_edit::History,
    error: Option<moth_ui::Text>,
    kind: moth_scene::NoteKind,
    focus: bool,
}
mod actions;
pub(crate) mod agent;
mod apply;
mod arrange;
mod bindings;
mod camera_motion;
mod canvas;
mod chrome;
mod composition;
mod confirmed;
mod document;
mod floating;
mod gesture;
mod gif;
mod groups;
mod image_residency;
mod input;
mod intake;
mod intent;
mod item_motion;
mod library;
mod modal;
mod motion;
mod note_edit;
mod overlay;
mod panes;
mod pdf;
mod references;
mod resize;
mod selection;
mod session;
mod session_ui;
mod session_window;
mod settings;
mod shell;
mod shortcuts;
mod snap;
/// How close, in screen points, a dragged edge or center must come to snap.
const SNAP_DISTANCE: f32 = 6.;
mod surfaces;
mod tools;
mod update;
mod window_mode;
mod workspace;
use document::Document;
use intent::Intent;

pub struct App {
    memory: moth_platform::memory::Monitor,
    /// Detected adapter memory; `None` until the detection worker reports.
    video: Option<moth_platform::gpu::VideoMemory>,
    video_detection: Option<crossbeam_channel::Receiver<moth_platform::gpu::VideoMemory>>,
    cache_maintenance: moth_platform::lod_store::Maintenance,
    workspace: workspace::Workspace,
    tools: tools::Tools,
    /// Snapshots for Settings › For developers.
    diagnostics: settings::Diagnostics,
    settings: settings::Settings,
    settings_window: settings::SettingsWindow,
    updates: update::Updates,
    gif_decoder: gif::Decoder,
    resolved_recoveries: Vec<std::path::PathBuf>,
    shortcuts: shortcuts::Shortcuts,
    global_shortcuts: Option<moth_platform::shortcuts::Shortcuts>,
    window_preferences: std::collections::BTreeMap<String, String>,
    window_preferences_dirty: bool,
    library_screen: library::LibraryScreen,
    modal: modal::Modal,
    camera_motion: camera_motion::CameraMotion,
    camera_active: bool,
    items_active: bool,
    motion: motion::DragMotion,
    editing: Option<Editing>,
    pub startup_error: Option<anyhow::Error>,
    /// What the previous run left when it did not close normally, shown once.
    pub crash_report: Option<moth_platform::crash::Report>,
    shell: shell::Shell,
    /// This main window's mode, pin and auxiliary windows; see `panes.rs`.
    window: panes::WindowState,
    input: InputState,
    /// What a press on the canvas does; see `gesture.rs`.
    tool: gesture::Tool,
    /// The color picker's press, held: outside the window it samples the screen.
    screen_pick: Option<(moth_platform::input::Kind, u64)>,
    /// Reads screen colors off the event loop; started on the picker's first use.
    screen_sampler: Option<moth_platform::screen_color::Sampler>,
    /// What the current press is doing, until release.
    gesture: gesture::Gesture,
    /// What the last gesture left on screen until the journal acknowledges it.
    settling: gesture::Settling,
    startup: Vec<std::path::PathBuf>,
    /// Command-line images and further boards, added once the first board has opened:
    /// opening is asynchronous and a loading board refuses new images.
    startup_pending: Vec<std::path::PathBuf>,
    /// Files were given on the command line (or nothing to reopen): the last board is
    /// not reopened over them. Cleared by the first preferences load.
    reopen_last: Option<bool>,
    /// The first command-line file is a board being opened; pending files wait for it.
    startup_board: bool,
    /// When the app started: pending files stop waiting for preferences after a while.
    started: Instant,
    /// The other main windows; see `panes.rs`.
    panes: Vec<panes::Pane>,
    /// Tab moves between windows, run after the frame that requested them.
    window_ops: Vec<(WindowId, panes::WindowOp)>,
}
impl App {
    /// Canvas texture format for decode requests; RGBA8 until the GPU exists.
    pub(crate) fn take_update_restart(&mut self) -> Option<moth_platform::update::Armed> {
        self.updates.restart.take()
    }
    fn image_format(&self) -> moth_io::ImageFormat {
        self.shell
            .gpu
            .as_ref()
            .map(|g| g.registry.image_format())
            .unwrap_or_default()
    }
    pub fn new(proxy: EventLoopProxy<Wake>) -> anyhow::Result<Self> {
        let ready = proxy.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = ready.send_event(Wake::Ready);
        });
        // Resolving the cache folder reads environment variables only; workers do the I/O.
        let disk = Arc::new(moth_platform::lod_store::DiskStore::new());
        moth_io::LodCache::shared().set_store(disk.clone());
        let cache_maintenance = moth_platform::lod_store::Maintenance::new(disk, wake.clone())?;
        let board = Document::new(wake.clone(), true)?;
        let memory = moth_platform::memory::Monitor::new(wake.clone())?;
        let library_worker = moth_platform::library::Worker::new(
            Arc::new(moth_platform::DesktopStorage::default()),
            wake.clone(),
        )?;
        let shell = shell::Shell::new(proxy, wake, std::env::args().any(|a| a == "--software"));
        Ok(Self {
            memory,
            video: None,
            video_detection: None,
            cache_maintenance,
            workspace: workspace::Workspace::new(board, shell.wake()),
            tools: tools::Tools::default(),
            diagnostics: settings::Diagnostics::default(),
            settings: settings::Settings::default(),
            settings_window: settings::SettingsWindow::default(),
            updates: update::Updates::new(),
            gif_decoder: gif::Decoder::default(),
            resolved_recoveries: Vec::new(),
            shortcuts: shortcuts::Shortcuts::default(),
            global_shortcuts: None,
            window_preferences: Default::default(),
            window_preferences_dirty: false,
            library_screen: library::LibraryScreen::new(library_worker),
            modal: modal::Modal::default(),
            camera_motion: camera_motion::CameraMotion::default(),
            camera_active: false,
            items_active: false,
            motion: motion::DragMotion::default(),
            editing: None,
            startup_error: None,
            crash_report: None,
            window: panes::WindowState::new(shell.wake()),
            shell,
            input: InputState::default(),
            tool: gesture::Tool::default(),
            screen_pick: None,
            screen_sampler: None,
            gesture: gesture::Gesture::default(),
            settling: gesture::Settling::default(),
            startup: std::env::args_os()
                .skip(1)
                .filter(|a| a != "--software")
                .map(std::path::PathBuf::from)
                .collect(),
            startup_pending: Vec::new(),
            reopen_last: Some(!moth_platform::update::resuming()),
            startup_board: false,
            started: Instant::now(),
            panes: Vec::new(),
            window_ops: Vec::new(),
        })
    }
    fn pick_window(&mut self) {
        self.window.applied_background = None;
        let Some(window) = &self.shell.window else {
            return;
        };
        if !moth_platform::Desktop
            .window_capabilities(window)
            .above_window
        {
            return;
        }
        let result = moth_platform::Desktop
            .pin_target(&mut self.window.pin, window, false)
            .and_then(|()| moth_platform::Desktop.window_effects(window, false, false, false));
        match result {
            Ok(()) => {
                self.cancel_drag();
                self.window.moving_window = false;
                self.window.picking_window = true;
            }
            Err(error) => self.workspace.board.notices.message = error.into(),
        }
    }
    fn cancel_window_mode(&mut self) {
        self.window.moving_window = false;
        if self.window.picking_window {
            self.window.picking_window = false;
            self.apply_pin(self.window.pinned);
        }
    }
    fn apply_pin(&mut self, enabled: bool) {
        if enabled {
            self.window.bottom = false;
        }
        self.window.applied_background = None;
        let Some(window) = &self.shell.window else {
            return;
        };
        let enabled = enabled && moth_platform::Desktop.window_capabilities(window).on_top;
        // Release the target pin first: leaving it may reset stacking that
        // above-all mode is about to set.
        let result = (|| {
            moth_platform::Desktop.pin_target(
                &mut self.window.pin,
                window,
                enabled && self.window.target_pin,
            )?;
            moth_platform::Desktop.window_effects(
                window,
                self.window.overlay.is_some(),
                enabled && !self.window.target_pin,
                false,
            )
        })();
        match result {
            Ok(()) => {
                self.window.pinned = enabled;
                if self.window.bottom {
                    moth_platform::Desktop.window_bottom(window, true);
                }
            }
            Err(error) => {
                self.window.pinned = false;
                self.workspace.board.notices.message = error.into();
            }
        }
    }
    fn toggle_overlay(&mut self, event_loop: &ActiveEventLoop) {
        self.window.applied_background = None;
        let Some(window) = self.shell.window.clone() else {
            return;
        };
        self.cancel_window_mode();
        if self.window.overlay.is_some() {
            if let Err(error) = moth_platform::Desktop.window_effects(
                &window,
                false,
                self.window.pinned && !self.window.target_pin,
                false,
            ) {
                self.workspace.board.notices.message = error.into();
            } else {
                self.window.overlay = None;
                self.workspace.board.appearance.over = false;
            }
        } else if self.shell.gpu.as_ref().is_some_and(|gpu| gpu.transparent) {
            self.window.bottom = false;
            match overlay::Overlay::new(
                event_loop,
                self.shell.repaint_proxy(),
                self.shell.software(),
                moth_platform::Desktop.window_capabilities(&window).on_top,
                self.settings.app_icon == 1,
            ) {
                Ok(mut overlay) => {
                    if self.settings.over_hint {
                        overlay.hint = Some(format!(
                            "{} {}",
                            moth_ui::text(moth_ui::Text::OverHint),
                            self.shortcuts.registry.label(bindings::Action::Overlay)
                        ));
                    }
                    if self.workspace.board.appearance.background == 0 {
                        self.workspace.board.appearance.background = 2;
                    }
                    self.workspace.board.appearance.over = true;
                    overlay.appearance = self.workspace.board.appearance;
                    if let Err(error) =
                        moth_platform::Desktop.pin_target(&mut self.window.pin, &window, false)
                    {
                        self.workspace.board.notices.message = error.into();
                    }
                    if let Err(error) = moth_platform::Desktop
                        .window_effects(&window, true, overlay.on_top, false)
                        .and_then(|()| overlay.restack())
                    {
                        self.workspace.board.notices.message = error.into();
                    }
                    self.window.overlay = Some(overlay);
                    self.workspace.library = false;
                    self.library_screen.hide();
                }
                Err(error) => self.workspace.board.notices.message = error.to_string().into(),
            }
        } else {
            self.workspace.board.notices.message = moth_ui::Text::OverlayUnsupported.into();
        }
        self.remember_appearance();
        if self.window.overlay.is_none() {
            self.apply_pin(self.window.pinned);
        }
        self.redraw();
    }

    fn reset_board_ui(&mut self) {
        self.reset_board_interaction();
        if let Some(gpu) = &mut self.shell.gpu {
            gpu.registry.clear();
        }
        self.workspace.board.reset_preload();
    }

    fn reset_board_interaction(&mut self) {
        self.window.floating.clear();
        if !self.workspace.board.intake.loading {
            self.remember_appearance();
        }
        self.tools = tools::Tools::default();
        self.library_screen.hide();
        self.editing = None;
        self.motion = motion::DragMotion::default();
        self.shell.refinements.clear();
        self.camera_motion.stop();
        self.gesture = gesture::Gesture::Idle;
        self.settling.resize = None;
        self.input.pending_focus = None;
        self.input.held.clear();
        self.input.pan_time = None;
        self.input.pointer_action = None;
        self.input.right_pan = false;
        self.input.gestures.cancel();
    }
    fn tab_change(&mut self, change: workspace::TabChange) {
        match change {
            workspace::TabChange::Switched | workspace::TabChange::Closed => {
                self.reset_board_ui();
            }
            workspace::TabChange::Revealed => self.reset_board_interaction(),
            _ => {}
        }
        self.redraw();
    }
    fn activate(&mut self, index: usize) {
        if index != 0 && !self.finish_note_before_navigation() {
            return;
        }
        let change = self.workspace.activate(index);
        self.tab_change(change);
    }
    fn new_board(&mut self) {
        if !self.finish_note_before_navigation() {
            return;
        }
        let change = self.workspace.new_board();
        self.tab_change(change);
    }
    fn open_in_tab(&mut self, path: std::path::PathBuf) {
        if !self.finish_note_before_navigation() {
            return;
        }
        let change = self.workspace.open_in_tab(path);
        self.tab_change(change);
    }
    fn import(&mut self, path: std::path::PathBuf) {
        if is_board_file(&path) && !self.finish_note_before_navigation() {
            return;
        }
        let change = self.workspace.import(path, self.image_format());
        self.tab_change(change);
    }
    fn request_close(&mut self, window: bool) {
        if !self.finish_note_before_navigation() {
            return;
        }
        let change = self.workspace.request_close(window);
        self.tab_change(change);
    }
    fn finish_close(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let change = self.workspace.finish_close()?;
        if matches!(change, workspace::TabChange::WindowClosed) {
            // Other windows keep running; `about_to_wait` drops this one.
            self.window.window_closed = true;
            if self.panes.is_empty() {
                event_loop.exit();
            }
        }
        self.tab_change(change);
        Ok(())
    }
    /// Whether the board is hidden behind the full-resolution preload progress.
    fn covered_by_preload(&self) -> bool {
        self.settings.performance_mode == moth_io::CacheMode::Full
            && !self.workspace.library
            && !self.workspace.board.intake.preload_ready
    }
    fn canvas_keys_blocked(&self) -> bool {
        self.workspace.board.refs.active()
            || self.modal.dialog.is_some()
            || self.workspace.board.notices.conversion_prompt
            || self.workspace.confirm_close
            || self.workspace.board.intake.burst.prompt().is_some()
            || self.shortcuts.blocked()
            || self.editing.is_some()
            || self.shell.context().text_edit_focused()
            || egui::Popup::is_any_open(self.shell.context())
    }
    fn redraw(&self) {
        for image in &self.window.floating {
            image.window.request_redraw();
        }
        self.redraw_main();
    }
    fn redraw_main(&self) {
        if let Some(w) = &self.shell.window {
            w.request_redraw();
        }
    }
    fn reset_renderer_ui(&mut self) {
        for image in &mut self.window.floating {
            image.surface = None;
        }
        self.input.native_pressed = None;
        // A recreated device starts with empty video memory.
        self.workspace.board.reset_preload();
        self.workspace.board.refs.textures.get_mut().clear();
        self.library_screen.hide();
        self.workspace.refresh_library = self.workspace.library;
    }
    fn recover(&mut self) -> anyhow::Result<()> {
        self.reset_renderer_ui();
        self.shell.recover()?;
        self.rebuild_window_surfaces();
        Ok(())
    }
    fn open_files(&mut self, intent: Intent) {
        if self.workspace.confirm_close || self.window.file_picker.is_some() {
            return;
        }
        use moth_ui::{Text, text};
        let dialog = rfd::FileDialog::new();
        let dialog = match intent {
            Intent::PdfFiles => dialog
                .set_title(text(Text::ImportPdf))
                .add_filter("PDF", &["pdf"]),
            Intent::ZipFiles => dialog
                .set_title(text(Text::ImportZip))
                .add_filter("ZIP", &["zip"]),
            Intent::Images => dialog
                .set_title(text(Text::InsertImages))
                .add_filter(text(Text::Images), moth_platform::IMAGE_EXTENSIONS),
            _ => dialog.set_title(text(Text::Open)),
        };
        let Some(window) = self.shell.window.clone() else {
            return;
        };
        let dialog = dialog.set_parent(window.as_ref());
        let (send, receive) = crossbeam_channel::bounded(1);
        let wake = self.shell.wake();
        // A fresh thread lets Windows initialize an STA independent of graphics/clipboard COM.
        match std::thread::Builder::new()
            .name("file-picker".into())
            .spawn(move || {
                let files = std::panic::catch_unwind(move || dialog.pick_files())
                    .unwrap_or_else(|_| {
                        tracing::error!("native file picker panicked");
                        None
                    })
                    .unwrap_or_default();
                let _ = send.send(files);
                wake();
                drop(window);
            }) {
            Ok(_) => self.window.file_picker = Some(receive),
            Err(error) => self.workspace.board.notices.message = error.to_string().into(),
        }
    }

    /// The library's "Find…": asks where a moved board file is now, with the system
    /// open dialog on its own thread; the answer relinks the library record.
    fn find_board(&mut self, old: std::path::PathBuf) {
        if self.library_screen.finding() {
            return;
        }
        let Some(window) = self.shell.window.clone() else {
            return;
        };
        let name = old
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut dialog = rfd::FileDialog::new()
            .set_title(moth_ui::text(moth_ui::Text::FindFileTitle).replace("{name}", &name))
            .add_filter(moth_ui::text(moth_ui::Text::Path), &["moth"])
            .set_parent(window.as_ref());
        if let Some(folder) = old.parent() {
            dialog = dialog.set_directory(folder);
        }
        let (send, receive) = crossbeam_channel::bounded(1);
        let wake = self.shell.wake();
        match std::thread::Builder::new()
            .name("find-board".into())
            .spawn(move || {
                let path =
                    std::panic::catch_unwind(move || dialog.pick_file()).unwrap_or_else(|_| {
                        tracing::error!("native file picker panicked");
                        None
                    });
                let _ = send.send(path);
                wake();
                drop(window);
            }) {
            Ok(_) => self.library_screen.find(old, receive),
            Err(error) => self.workspace.board.notices.message = error.to_string().into(),
        }
    }

    /// Asks where to save a board that has no file yet, with the system "Save as"
    /// dialog on its own thread like the open picker. `modal.dialog` marks it open,
    /// so the board stays blocked until it answers.
    fn choose_save_path(&mut self) {
        if self.window.save_picker.is_some() {
            return;
        }
        let Some(window) = self.shell.window.clone() else {
            return;
        };
        let board = &self.workspace.board;
        let mut dialog = rfd::FileDialog::new()
            .set_title(moth_ui::text(moth_ui::Text::PathDialog))
            .add_filter(moth_ui::text(moth_ui::Text::Path), &["moth"])
            .set_file_name(format!("{}.moth", board.title()))
            .set_parent(window.as_ref());
        // A converted .bee / .pur board is offered the folder it came from.
        if let Some(folder) = board
            .file
            .conversion
            .as_ref()
            .map(|(source, _)| source)
            .or(board.file.backup_origin.as_ref())
            .and_then(|source| source.parent())
        {
            dialog = dialog.set_directory(folder);
        }
        let (send, receive) = crossbeam_channel::bounded(1);
        let wake = self.shell.wake();
        match std::thread::Builder::new()
            .name("save-picker".into())
            .spawn(move || {
                let path =
                    std::panic::catch_unwind(move || dialog.save_file()).unwrap_or_else(|_| {
                        tracing::error!("native save dialog panicked");
                        None
                    });
                let _ = send.send(path);
                wake();
                drop(window);
            }) {
            Ok(_) => {
                self.window.save_picker = Some(receive);
                self.modal.dialog = Some(());
            }
            Err(error) => self.workspace.board.notices.message = error.to_string().into(),
        }
    }
    /// The "Save as" dialog answered: save there, or treat closing it as Cancel.
    fn picked_save_path(&mut self, event_loop: &ActiveEventLoop) {
        let Some(receive) = &self.window.save_picker else {
            return;
        };
        let path = match receive.try_recv() {
            Ok(path) => path,
            Err(crossbeam_channel::TryRecvError::Empty) => return,
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                tracing::error!("save dialog disconnected before returning a result");
                None
            }
        };
        self.window.save_picker = None;
        self.apply(
            match path {
                Some(path) => Intent::SaveAs(path),
                None => Intent::CancelDialog,
            },
            event_loop,
        );
    }
    fn picked_files(&mut self) {
        let Some(receive) = &self.window.file_picker else {
            return;
        };
        let files = match receive.try_recv() {
            Ok(files) => files,
            Err(crossbeam_channel::TryRecvError::Empty) => return,
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                tracing::error!("file picker disconnected before returning a result");
                Vec::new()
            }
        };
        self.window.file_picker = None;
        for path in files {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("moth"))
            {
                self.open_in_tab(path);
            } else {
                if self.workspace.library {
                    self.new_board();
                }
                self.import(path);
            }
        }
        self.workspace.board.intake.burst.files_received();
    }

    /// Opens a draft at a board point. A blank draft never enters the journal.
    fn add_note(&mut self, world: [f32; 2], kind: moth_scene::NoteKind) {
        use moth_scene::NoteKind;
        let board = &self.workspace.board;
        if board.locked
            || board.intake.loading
            || board.file.discarding
            || !board.idle()
            || self.editing.is_some()
        {
            return;
        }
        let font_size = moth_scene::NOTE_FONT_SIZE / board.view.camera.zoom;
        let width = if kind == NoteKind::Label {
            font_size * 8.
        } else {
            font_size * moth_ui::theme::NOTE_WIDTH_EM
        };
        let id = Uuid::now_v7();
        self.editing = Some(Editing {
            id,
            parent: groups::single_root(board)
                .filter(|id| {
                    board
                        .scene
                        .get(*id)
                        .is_some_and(|i| i.is_group() || i.blob().is_some())
                })
                .or(board.entered),
            original: note_edit::Draft::default(),
            draft: note_edit::Draft::from_source(
                if kind == NoteKind::List { "• " } else { "" },
                false,
            ),
            anchor: world,
            font_size,
            original_font_size: font_size,
            color: 0,
            original_color: 0,
            width,
            wrap: kind == NoteKind::Card,
            markup: kind != NoteKind::Label,
            inline_typing: None,
            history: note_edit::history(),
            error: None,
            kind,
            focus: true,
        });
    }
    /// Opens the inline editor over an existing note.
    fn edit_note(&mut self, id: Uuid) {
        if self.workspace.board.locked || self.workspace.board.intake.loading {
            return;
        }
        let Some(item) = self.workspace.board.scene.get(id) else {
            return;
        };
        let Some(text) = item.note() else {
            return;
        };
        let draft = note_edit::Draft::from_source(text, item.transform.note_markup);
        self.editing = Some(Editing {
            id,
            parent: item.parent,
            original: draft.clone(),
            draft,
            anchor: [item.rect.x, item.rect.y],
            font_size: item.note_font_size(),
            original_font_size: item.note_font_size(),
            color: item.transform.note_color,
            original_color: item.transform.note_color,
            width: item.rect.width,
            wrap: item.transform.note_wrap,
            markup: item.transform.note_markup,
            inline_typing: None,
            history: note_edit::history(),
            error: None,
            kind: item.transform.note_kind,
            focus: true,
        });
    }
    fn format_note_line(&mut self, style: moth_scene::NoteLine) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let id = canvas::note_editor_id(editing.id);
        note_edit::format(self.shell.context(), id, editing, style);
    }

    fn format_note_inline(&mut self, style: u8) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let id = canvas::note_editor_id(editing.id);
        note_edit::format_inline(self.shell.context(), id, editing, style);
    }

    fn toggle_note_check(&mut self, id: Uuid, at: usize) {
        let board = &self.workspace.board;
        if board.locked || !board.idle() {
            return;
        }
        let Some(item) = board.scene.get(id) else {
            return;
        };
        let Some(raw) = item.note() else { return };
        let Some(tail) = raw.get(at..) else { return };
        let line = tail.split('\n').next().unwrap_or_default();
        let (_, style, body) = moth_scene::NoteLine::parse(line);
        let moth_scene::NoteLine::Check(checked) = style else {
            return;
        };
        let end = at + line.len() - body.len();
        let next = moth_scene::NoteLine::Check(!checked);
        let mut text = raw.to_owned();
        // Preserve Markdown sources when toggling a checkbox created via the CLI.
        if matches!(line.as_bytes().first(), Some(b'-')) {
            text.replace_range(at + 3..at + 4, if checked { " " } else { "x" });
        } else {
            text.replace_range(at..end, &next.prefix());
        }
        let size = item.note_font_size();
        let [width, height] = canvas::measure_note_frame(
            self.shell.context(),
            &text,
            size,
            item.transform.note_wrap.then_some(item.rect.width),
            true,
            item.transform.note_kind,
        );
        let mut commands = vec![(Command::SetText { id, text }, None)];
        if item.transform.note_font_size == 0. {
            commands.push((
                Command::SetTransform {
                    id,
                    transform: Transform {
                        note_font_size: size,
                        ..item.transform
                    },
                },
                None,
            ));
        }
        let rect = Rect {
            width,
            height,
            ..item.rect
        };
        if rect != item.rect && rect.valid() {
            commands.push((Command::SetRect { id, rect }, None));
        }
        self.workspace.persist_batch(commands);
    }

    /// Keep a rejected draft attached to its current board.
    fn finish_note_before_navigation(&mut self) -> bool {
        self.finish_editing();
        self.editing.is_none()
    }

    /// Sends one undoable note edit and retains the draft if the queue is busy.
    fn finish_editing(&mut self) {
        let Some(mut editing) = self.editing.take() else {
            return;
        };
        self.redraw_main();
        let board = &self.workspace.board;
        let old = board.scene.get(editing.id);
        if editing.markup {
            let last = editing
                .draft
                .text
                .rsplit_once('\n')
                .map_or((0, editing.draft.text.as_str()), |(head, line)| {
                    (head.len() + 1, line)
                });
            let (_, style, body) = moth_scene::NoteLine::parse(last.1);
            if style.is_list() && body.trim().is_empty() {
                editing
                    .draft
                    .replace(last.0.saturating_sub(1)..editing.draft.text.len(), "");
            }
        }
        if editing.draft == editing.original
            && editing.font_size == editing.original_font_size
            && editing.color == editing.original_color
            && old.is_none_or(|item| item.transform.note_markup == editing.markup)
        {
            return;
        }
        let source = editing.draft.source(editing.markup);
        if source.len() > moth_scene::MAX_NOTE_BYTES {
            editing.error = Some(moth_ui::Text::NoteTooLong);
            editing.focus = true;
            self.editing = Some(editing);
            return;
        }

        let empty = editing.draft.text.lines().all(|line| {
            let body = if editing.markup {
                moth_scene::NoteLine::parse(line).2
            } else {
                line
            };
            body.trim().is_empty()
        });
        let request = if empty {
            if old.is_none() {
                return;
            }
            moth_platform::boards::Request::apply(Command::Remove(editing.id), None)
        } else {
            let [width, height] = canvas::measure_note_frame(
                self.shell.context(),
                &source,
                editing.font_size,
                editing.wrap.then_some(editing.width),
                editing.markup,
                editing.kind,
            );
            let rect = Rect {
                x: editing.anchor[0],
                y: editing.anchor[1],
                width,
                height,
            };
            if !rect.valid() {
                editing.error = Some(moth_ui::Text::NoteTooLarge);
                editing.focus = true;
                self.editing = Some(editing);
                return;
            }
            let transform = Transform {
                note_font_size: editing.font_size,
                note_markup: editing.markup,
                note_wrap: editing.wrap,
                note_kind: editing.kind,
                note_color: editing.color,
                ..old.map_or_else(Transform::default, |item| item.transform)
            };
            if let Some(item) = old {
                let mut changes = vec![(
                    Command::SetText {
                        id: editing.id,
                        text: source,
                    },
                    None,
                )];
                if item.transform != transform {
                    changes.push((
                        Command::SetTransform {
                            id: editing.id,
                            transform,
                        },
                        None,
                    ));
                }
                if item.rect != rect {
                    changes.push((
                        Command::SetRect {
                            id: editing.id,
                            rect,
                        },
                        None,
                    ));
                }
                moth_platform::boards::Request::ApplyBatch(changes)
            } else {
                let mut item = Item::text(source, rect, board.scene.top());
                item.id = editing.id;
                item.transform = transform;
                let Some(commands) = groups::insert_note(&board.scene, item, editing.parent) else {
                    editing.error = Some(moth_ui::Text::NoteParentUnavailable);
                    editing.parent = None;
                    editing.focus = true;
                    self.editing = Some(editing);
                    return;
                };
                moth_platform::boards::Request::ApplyBatch(
                    commands.into_iter().map(|c| (c, None)).collect(),
                )
            }
        };
        if !self.workspace.try_persist(request) {
            editing.error = Some(moth_ui::Text::StorageBusy);
            editing.focus = true;
            self.editing = Some(editing);
        }
    }

    fn adapt_gpu_budget(&mut self) {
        if self
            .cache_maintenance
            .update(self.settings_window.open, self.diagnostics.clear_disk_cache)
        {
            self.diagnostics.clear_disk_cache = false;
        }
        self.diagnostics.disk_cache_usage = self.cache_maintenance.usage.clone();
        self.diagnostics.disk_cache_busy = self.cache_maintenance.busy;
        let available = self.memory.available();
        let cache = moth_io::LodCache::shared();
        let mode = self.settings.performance_mode;
        if cache.mode() != mode {
            cache.set_mode(mode);
        }
        cache.set_memory_budget(moth_platform::memory::lod_cache_budget(
            available,
            cache.memory_bytes(),
            mode.uses_memory(),
        ));
        cache.set_bake_mode(self.settings.bake_mode);
        // A large WebP frame kept for zooming is let go once zooming has stopped.
        moth_io::release_idle_frames(Duration::from_secs(15));
        if let Some(gpu) = &self.shell.gpu {
            self.workspace
                .board
                .offer_board_bakes(gpu.registry.image_format());
        }
        self.diagnostics.bake_pending = self.workspace.board.bake_pending();
        self.detect_video_memory();
        let full = mode == moth_io::CacheMode::Full;
        if !full && self.workspace.board.preload_started() {
            self.workspace.board.reset_preload();
        }
        let windows = self.window_count();
        if let Some(gpu) = &mut self.shell.gpu {
            // Leave room for decoded imports awaiting their journal acknowledgement.
            let active = self.workspace.board.image_count > 0 || !self.workspace.board.idle();
            // Main windows share one device, so they share its limit.
            let limit = self
                .diagnostics
                .vram_limit(&self.settings)
                .unwrap_or(moth_render::TEXTURE_BUDGET)
                / windows;
            gpu.registry.set_hard_limit(limit);
            let ceiling = if gpu.kind == moth_platform::gpu::AdapterKind::Discrete {
                limit
            } else {
                // Shared-memory adapters take textures from RAM; stay below what is free.
                moth_platform::memory::shared_ceiling(available, gpu.registry.image_bytes(), limit)
            };
            gpu.registry.adapt_budget(active, ceiling);
            gpu.registry.tile_threshold = mode.tile_threshold();
            gpu.registry.keep_all = full && !self.workspace.board.intake.preload_overflow;
            // Preloading waits for the detected limit, so it never overflows a placeholder.
            if full && self.video.is_some() && !self.workspace.library {
                self.workspace
                    .board
                    .offer_preload(gpu.registry.image_format());
            }
        }
        if full {
            self.upload_preloaded();
            self.workspace.board.settle_preload();
        }
    }
    /// Starts video-memory detection once a GPU exists and applies its result.
    fn detect_video_memory(&mut self) {
        if self.video_detection.is_none()
            && let Some(gpu) = &self.shell.gpu
        {
            self.video_detection = Some(moth_platform::gpu::spawn(
                gpu.name.clone(),
                gpu.kind,
                self.shell.wake(),
            ));
        }
        if self.video.is_none()
            && let Some(video) = self
                .video_detection
                .as_ref()
                .and_then(|rx| rx.try_recv().ok())
        {
            self.video = Some(video);
        }
        if self.diagnostics.video != self.video {
            self.diagnostics.video = self.video.clone();
        }
    }
    /// Uploads prepared images for the full-resolution mode, a few milliseconds per
    /// frame so the progress bar stays responsive. Stops the pass, with a warning,
    /// at the first image that would exceed the video memory limit.
    fn upload_preloaded(&mut self) {
        let Some(gpu) = &mut self.shell.gpu else {
            return;
        };
        let board = &mut self.workspace.board;
        let started = std::time::Instant::now();
        let mut uploaded = false;
        while started.elapsed() < std::time::Duration::from_millis(12) {
            let Some(image) = board.next_preloaded() else {
                break;
            };
            if board.intake.preload_overflow {
                continue;
            }
            if !gpu.registry.fits(&image) {
                board.overflow_preload();
                break;
            }
            gpu.registry.upload(&gpu.device, &gpu.queue, &image);
            uploaded = true;
            // Video memory ran out below the detected limit: same as overflowing it.
            if gpu.registry.out_of_memory {
                board.overflow_preload();
                break;
            }
        }
        if uploaded {
            self.redraw();
        }
    }
    fn results(&mut self) {
        self.picked_files();
        self.adapt_gpu_budget();
        let cursor = self.input.cursor;
        let fallback = self
            .shell
            .window
            .as_ref()
            .map(|w| {
                let size = w.inner_size().to_logical::<f32>(w.scale_factor());
                [size.width / 2., size.height / 2.]
            })
            .unwrap_or([0., 0.]);
        let format = self.image_format();
        self.workspace.reduce_side = self.settings.reduce_side();
        self.workspace.auto_group_origin = self.settings.auto_group_origin;
        self.tools.pickers.screen_drag = self
            .shell
            .window
            .as_ref()
            .is_some_and(|w| moth_platform::screen_color::capabilities(w).drag);
        let events = self.workspace.pump(workspace::Pump {
            format,
            cursor,
            fallback,
            upload: &mut |image| self.shell.upload(image, self.settings.reduced_motion),
            events: Vec::new(),
        });
        self.adapt_gpu_budget();
        for event in events {
            match event {
                workspace::Event::TabChanged => self.reset_board_ui(),
                workspace::Event::Saved => self.remember_appearance(),
                workspace::Event::RecoveryResolved(path) => self.resolved_recoveries.push(path),
                workspace::Event::Opened => {
                    self.editing = None;
                    self.restore_appearance();
                }
                workspace::Event::Language(language) => {
                    self.settings.language = language;
                    moth_ui::set_locale(language);
                }
                workspace::Event::Preferences(values) => {
                    self.window_preferences = window_mode::preferences(&values);
                    self.restore_appearance();
                    let monitor = self
                        .shell
                        .window
                        .as_ref()
                        .and_then(|w| w.current_monitor().or_else(|| w.primary_monitor()));
                    let (size, scale) = monitor
                        .map(|m| {
                            let size = m.size();
                            ([size.width, size.height], m.scale_factor())
                        })
                        .unwrap_or(([1920, 1080], 1.));
                    if self.settings.load_for_display(&values, size, scale) {
                        self.workspace
                            .persist(moth_platform::boards::Request::Preferences(
                                [("ui_scale".to_owned(), self.settings.ui_scale.to_string())]
                                    .into(),
                            ));
                    }
                    self.updates
                        .check(self.settings.update_checks, self.shell.wake());
                    self.restyle_windows();
                    self.configure_global_shortcuts();
                    if !self.shortcuts.registry.load(&values) {
                        self.workspace.board.notices.message = moth_ui::Text::InvalidBinding.into();
                    }
                    moth_ui::theme::apply(self.shell.context(), &self.settings.tokens());
                    self.shell.context().set_zoom_factor(self.settings.ui_scale);
                    // Only on the first load: the recent list arrives just before it.
                    if self.reopen_last.take() == Some(true)
                        && self.settings.reopen_last
                        && self.workspace.library
                        && self.workspace.board.scene.is_empty()
                        && self.workspace.recovery_paths().is_empty()
                        && let Some(path) = self.workspace.recent_paths().first().cloned()
                    {
                        self.open_in_tab(path);
                    }
                }
            }
        }
        // Command-line images go into the first board once it has finished loading: an
        // import reports "opened" while it streams, then replaces the scene at the end.
        self.drain_screen_colors();
        let preferences_known =
            self.reopen_last.is_none() || self.started.elapsed() > Duration::from_secs(3);
        let board_ready = !self.startup_board
            || !self.workspace.board.scene.is_empty()
            || self.workspace.board.file.conversion.is_some();
        if !self.startup_pending.is_empty()
            && preferences_known
            && board_ready
            && !self.workspace.library
            && !self.workspace.board.intake.loading
            && self.workspace.board.idle()
        {
            // The preferences may have arrived in this very pump.
            self.workspace.reduce_side = self.settings.reduce_side();
            self.workspace.auto_group_origin = self.settings.auto_group_origin;
            for path in std::mem::take(&mut self.startup_pending) {
                if is_board_file(&path) {
                    self.open_in_tab(path);
                } else {
                    self.import(path);
                }
            }
            self.workspace.board.intake.burst.files_received();
        }
        if self.workspace.library
            && self.workspace.refresh_library
            && self
                .library_screen
                .send(moth_platform::library::Request::Refresh(
                    self.workspace.recent_paths().to_vec(),
                ))
        {
            self.workspace.refresh_library = false;
        }
        if !self.library_screen.poll_find() {
            self.workspace.board.notices.message = moth_ui::Text::StorageBusy.into();
        }
        let textures = self.shell.context().clone();
        while let Ok(result) = self.library_screen.worker.results.try_recv() {
            let update = match result {
                Ok(update) => update,
                Err(error) => {
                    self.workspace.board.notices.message = error.into();
                    continue;
                }
            };
            let boards = library::Boards {
                recent: self.workspace.recent_paths(),
                unsaved: self.workspace.unsaved_boards().collect(),
            };
            let effect =
                self.library_screen
                    .apply(update, &boards, &textures, self.workspace.library);
            match effect {
                Some(library::Effect::OpenBackup { original, path }) => {
                    let change = self.workspace.open_backup(original, path);
                    self.tab_change(change);
                }
                Some(library::Effect::BackupUnavailable) => {
                    self.workspace.board.notices.message = moth_ui::Text::BackupUnavailable.into();
                }
                Some(library::Effect::Moved { old, new }) => self.workspace.move_recent(&old, &new),
                Some(library::Effect::Forgotten(path)) => self.workspace.forget_recent(&path),
                None => {}
            }
        }
    }
    fn fit(&mut self) {
        let before = self.workspace.board.view.camera;
        self.workspace.board.fit();
        self.animate_camera(before);
    }
    fn animate_camera(&mut self, before: Camera) {
        let target = self.workspace.board.view.camera;
        if before.origin != target.origin || before.zoom != target.zoom {
            self.camera_motion
                .transition(before, target, self.settings.reduced_motion);
            if !self.settings.reduced_motion {
                self.workspace.board.view.camera = before;
            }
            self.redraw_main();
        }
    }
    /// Applies one user intent as a single side effect. Close-with-save ordering
    /// is expressed by `SaveAndClose` itself, never by the order intents arrive in.
    fn apply(&mut self, intent: Intent, event_loop: &ActiveEventLoop) {
        if self.workspace.board.intake.loading
            && matches!(
                &intent,
                Intent::Save | Intent::SaveAs(_) | Intent::SaveAndClose
            )
        {
            self.workspace.board.notices.message = moth_ui::Text::StorageBusy.into();
            return;
        }
        let before = self.workspace.board.view.camera;
        let animate = match intent {
            Intent::Action(action) => {
                self.run_action(action, event_loop);
                !matches!(
                    action,
                    bindings::Action::HistoryBack | bindings::Action::HistoryForward
                )
            }
            Intent::GifSeek(frame) => {
                self.gif_seek(frame);
                false
            }
            Intent::GifSpeed(speed) => {
                self.gif_speed(speed);
                false
            }
            Intent::GifStep(step) => {
                self.gif_step(step);
                false
            }
            Intent::GifDrop(still, point) => {
                self.add_gif_frame(still, point);
                false
            }
            Intent::Session(event) => {
                self.session_event(event);
                true
            }
            intent @ (Intent::View(..)
            | Intent::Fit
            | Intent::Zoom(..)
            | Intent::ZoomTo(..)
            | Intent::Pan(..)
            | Intent::ResetCamera
            | Intent::Focus(..)
            | Intent::FitSelection
            | Intent::FocusItem(..)
            | Intent::JumpToItem(..)) => self.apply_camera(intent, event_loop),
            intent @ (Intent::Paste
            | Intent::Undo
            | Intent::Redo
            | Intent::Commands(..)
            | Intent::AddNote(..)
            | Intent::EditNote(..)
            | Intent::CommitNote
            | Intent::ToggleNoteCheck(..)
            | Intent::NoteFocused
            | Intent::GroupTitle(..)
            | Intent::EnterGroup(..)
            | Intent::SelectItem(..)
            | Intent::MoveLayer(..)
            | Intent::Arrange(..)
            | Intent::OriginalGeometry(..)
            | Intent::Export(..)
            | Intent::DismissArrangePrompt) => self.apply_board(intent, event_loop),
            intent @ (Intent::Library(..)
            | Intent::RelinkBoard(..)
            | Intent::LibraryPreviews(..)
            | Intent::Home
            | Intent::New
            | Intent::Open
            | Intent::Images
            | Intent::ZipFiles
            | Intent::PdfFiles
            | Intent::Save
            | Intent::OpenPath(..)
            | Intent::SaveAs(..)
            | Intent::CancelDialog
            | Intent::SaveAndClose
            | Intent::Discard
            | Intent::KeepOpen
            | Intent::DismissRecovery
            | Intent::RestoreRecovery
            | Intent::Tab(..)
            | Intent::CloseTab(..)) => self.apply_file(intent, event_loop),
            intent @ (Intent::Appearance(..)
            | Intent::Overlay
            | Intent::Pin
            | Intent::PinChoice(..)
            | Intent::CancelWindowMode
            | Intent::Fullscreen
            | Intent::CloseWindow
            | Intent::Drag
            | Intent::WindowBar(..)
            | Intent::DetachTab(..)
            | Intent::MoveTab(..)
            | Intent::GatherTabs
            | Intent::Minimize
            | Intent::Maximize) => self.apply_window(intent, event_loop),
            intent
            @ (Intent::Language(..) | Intent::SettingsRow(..) | Intent::PreferencesDirty) => {
                self.apply_preferences(intent, event_loop)
            }
        };
        if animate {
            self.animate_camera(before);
        }
    }
    /// Fits the camera to the current selection, if any.
    fn fit_selection(&mut self) {
        let before = self.workspace.board.view.camera;
        self.workspace
            .board
            .view
            .fit_selection(&self.workspace.board.scene, &self.workspace.board.selection);
        self.animate_camera(before);
        self.redraw();
    }
    fn native_input(&mut self) {
        let events: Vec<_> = self.input.adapter.native().collect();
        for event in events {
            match event {
                NativeEvent::Pointer(mut p) => {
                    p.position = p
                        .position
                        .map(|value| value / self.shell.context().zoom_factor());
                    if p.kind == moth_platform::input::Kind::Pen && self.settings.swap_pen_buttons {
                        p.button = match p.button {
                            2 => 3,
                            3 => 2,
                            other => other,
                        };
                    }
                    self.input.pen(&p);
                    if p.kind == moth_platform::input::Kind::Touch
                        && self.input.reject_touch(
                            p.id,
                            p.phase == Phase::Down,
                            matches!(p.phase, Phase::Up | Phase::Cancel),
                        )
                    {
                        continue;
                    }
                    let modifiers = self.shell.context().input(|input| input.modifiers);
                    if let Some(state) = &mut self.shell.egui {
                        pen_ui(
                            state.egui_input_mut(),
                            p,
                            modifiers,
                            &mut self.input.native_pressed,
                        );
                    }
                    self.pointer(Input::Pointer(p));
                    self.redraw_main();
                }
                NativeEvent::DropStarted => self.workspace.receiving_drop = true,
                NativeEvent::DropFinished => {
                    self.workspace.receiving_drop = false;
                    self.workspace.board.intake.burst.files_received();
                    self.redraw();
                }
                NativeEvent::ImageDrop(image, position) => {
                    let position = position.map(|v| v / self.shell.context().zoom_factor());
                    let at = self.workspace.board.cursor_point(Some(position), position);
                    self.workspace
                        .stage_paste(moth_platform::ClipboardRequest::DropImage(image, at));
                }
                NativeEvent::Drop(path) => self.import(path),
                NativeEvent::ZipDrop { archive, member } => {
                    let change = self
                        .workspace
                        .import_zip(archive, member, self.image_format());
                    self.tab_change(change);
                }
                NativeEvent::Error(error) => {
                    tracing::warn!(%error, "native input failed");
                    self.workspace.board.notices.message = error.into();
                    self.redraw();
                }
            }
        }
    }
    fn pointer(&mut self, input: Input) {
        if let Input::Pointer(p) = &input
            && p.phase == Phase::Down
            && p.button == 1
            && !self.dragging()
            && let Some(edge) = self.resize_edge(p.position, p.kind)
        {
            self.drag_window(Some(edge));
            return;
        }
        if self.window.moving_window {
            if let Input::Pointer(p) = &input
                && p.phase == Phase::Down
                && p.button == 1
                && !self.shell.context().egui_wants_pointer_input()
            {
                self.window.moving_window = false;
                self.drag_window(None);
            }
            return;
        }
        if self.window.picking_window {
            return;
        }
        self.input.cursor = Some(match &input {
            Input::Zoom { position, .. } | Input::Pan { position, .. } => *position,
            Input::Pointer(p) => p.position,
        });
        if self.workspace.confirm_close
            || self.workspace.board.refs.active()
            || self.workspace.board.session.is_some()
            || self.workspace.board.notices.conversion_prompt
            || self.workspace.library
            || self.modal.dialog.is_some()
            || self.workspace.board.intake.burst.prompt().is_some()
            || self.shortcuts.blocked()
            || self.editing.is_some()
        {
            return;
        }
        match input {
            Input::Pan {
                position,
                delta,
                continuous,
                finished,
            } => {
                if input::canvas_navigation(
                    self.workspace.board.view.viewport,
                    self.tools.blocked() || self.settings_window.open,
                    self.over_panel(position),
                    position,
                ) {
                    self.camera_motion.stop();
                    if continuous {
                        if finished {
                            self.camera_motion
                                .release(Instant::now(), self.settings.reduced_motion);
                        } else {
                            self.camera_motion.pan_sample(delta, Instant::now());
                        }
                    }
                    self.workspace.board.view.camera.origin[0] -=
                        delta[0] / self.workspace.board.view.camera.zoom;
                    self.workspace.board.view.camera.origin[1] -=
                        delta[1] / self.workspace.board.view.camera.zoom;
                    self.rebase_drag();
                }
            }
            Input::Zoom {
                position,
                factor,
                continuous,
            } => {
                if input::canvas_navigation(
                    self.workspace.board.view.viewport,
                    self.tools.blocked() || self.settings_window.open,
                    self.over_panel(position),
                    position,
                ) {
                    if continuous {
                        self.camera_motion.stop();
                        self.workspace.board.view.camera.zoom_at(position, factor);
                    } else {
                        self.camera_motion.zoom(
                            &mut self.workspace.board.view.camera,
                            position,
                            factor,
                            self.settings.reduced_motion || !self.settings.smooth_zoom,
                        );
                    }
                    self.rebase_drag();
                }
            }
            Input::Pointer(mut p) => {
                // Smooth zoom and inertia move the camera between pointer events.
                self.rebase_drag();
                if p.phase == Phase::Down {
                    let mods = self.input.mods();
                    let action = self
                        .shortcuts
                        .registry
                        .pointer(p.button, mods, &self.input.held);
                    self.input.pointer_action = action;
                    self.input.right_pan = input::plain_right_press(p, mods, &self.input.held)
                        && matches!(
                            action,
                            None | Some(
                                bindings::Action::PanDrag
                                    | bindings::Action::PanSpaceDrag
                                    | bindings::Action::PanAltDrag
                            )
                        );
                    if action.is_none() && !self.input.right_pan {
                        return;
                    }
                }
                p.pan = self.input.right_pan
                    || matches!(
                        self.input.pointer_action,
                        Some(
                            bindings::Action::PanDrag
                                | bindings::Action::PanSpaceDrag
                                | bindings::Action::PanAltDrag
                        )
                    );
                self.input.hover = p.kind == moth_platform::input::Kind::Mouse
                    || (p.kind == moth_platform::input::Kind::Pen && p.pressure == 0.);
                if p.phase == Phase::Down
                    && self
                        .shell
                        .context()
                        .layer_id_at(egui::pos2(p.position[0], p.position[1]))
                        .is_some_and(|layer| layer.order != egui::Order::Background)
                {
                    return;
                }
                if p.phase == Phase::Down
                    && !self
                        .workspace
                        .board
                        .view
                        .viewport
                        .contains(egui::pos2(p.position[0], p.position[1]))
                {
                    return;
                }
                // The color picker answers on release: over an image it samples the
                // original, outside the window (where the system allows) the screen.
                if self.tool == gesture::Tool::PickColor
                    && !p.pan
                    && p.phase == Phase::Down
                    && self.workspace.board.idle()
                {
                    self.screen_pick = Some((p.kind, p.id));
                    self.tools.pickers.hover = None;
                    return;
                }
                if self.screen_pick == Some((p.kind, p.id)) {
                    match p.phase {
                        Phase::Move => self.screen_pick_move(p.position),
                        Phase::Up => self.screen_pick_up(p.position),
                        Phase::Cancel => {
                            self.screen_pick = None;
                            self.tools.pickers.hover = None;
                        }
                        Phase::Down => {}
                    }
                    return;
                }
                if self.tool.picks()
                    && !p.pan
                    && p.phase == Phase::Down
                    && self.workspace.board.idle()
                {
                    self.pick(p.position);
                    return;
                }
                if let gesture::Gesture::Resize { owner, .. } = &self.gesture {
                    if *owner == (p.kind, p.id) {
                        self.resize_pointer(p);
                        return;
                    }
                    self.gesture = gesture::Gesture::Idle;
                }
                if p.phase == Phase::Down
                    && p.button == 1
                    && !p.pan
                    && !self.workspace.board.locked
                    && !self.tools.blocked()
                    && !self.settings_window.open
                    && self.settings.show_outlines
                    && self.tool == gesture::Tool::Select
                    && self.workspace.board.idle()
                    && self.input.pointer_action == Some(bindings::Action::MoveDrag)
                    && self.start_resize(p)
                {
                    return;
                }
                if let Some(g) = self.input.gestures.update(p) {
                    self.camera_motion.stop();
                    self.camera_motion.pan_sample(g.pan, Instant::now());
                    self.gesture = gesture::Gesture::Idle;
                    self.workspace.board.view.camera.zoom_at(g.anchor, g.zoom);
                    self.workspace.board.view.camera.origin[0] -=
                        g.pan[0] / self.workspace.board.view.camera.zoom;
                    self.workspace.board.view.camera.origin[1] -=
                        g.pan[1] / self.workspace.board.view.camera.zoom;
                    return;
                }
                if p.phase == Phase::Up && p.kind == moth_platform::input::Kind::Touch {
                    self.camera_motion
                        .release(Instant::now(), self.settings.reduced_motion);
                }
                if self.input.gestures.active() {
                    self.gesture = gesture::Gesture::Idle;
                    return;
                }
                if self
                    .gesture
                    .owner()
                    .is_some_and(|owner| owner != (p.kind, p.id))
                {
                    return;
                }
                if self.input.pointer_action == Some(bindings::Action::ZoomDrag)
                    && (p.phase == Phase::Down
                        || matches!(self.gesture, gesture::Gesture::ZoomDrag { .. }))
                {
                    self.zoom_drag(p);
                    return;
                }
                if matches!(self.gesture, gesture::Gesture::Erase(_))
                    || (self.tool == gesture::Tool::Erase
                        && p.phase == Phase::Down
                        && p.button == 1
                        && !p.pan)
                {
                    self.erase_pointer(p);
                    return;
                }
                if matches!(self.gesture, gesture::Gesture::Draw(_))
                    || (matches!(self.tool, gesture::Tool::Draw(_) | gesture::Tool::Connect)
                        && p.phase == Phase::Down
                        && p.button == 1
                        && !p.pan)
                {
                    self.draw_pointer(p);
                    return;
                }
                match p.phase {
                    Phase::Down => self.press(p),
                    Phase::Move => self.drag_to(p),
                    Phase::Up => self.release(p),
                    Phase::Cancel => self.cancel_drag(),
                }
            }
        }
    }
    fn erase_pointer(&mut self, p: moth_platform::input::Pointer) {
        use gesture::{Erasing, Gesture};
        let board = &self.workspace.board;
        match p.phase {
            Phase::Down => {
                if !board.idle()
                    || board.locked
                    || board.intake.loading
                    || self.tools.blocked()
                    || self.settings_window.open
                    || self.window.overlay.is_some()
                    || !matches!(self.gesture, Gesture::Idle)
                {
                    return;
                }
                self.camera_motion.stop();
                let mut erase = Erasing {
                    owner: (p.kind, p.id),
                    last: p.position,
                    strokes: Default::default(),
                };
                erase.sample(board, p.position);
                self.gesture = Gesture::Erase(erase);
            }
            Phase::Move => {
                if let Gesture::Erase(erase) = &mut self.gesture {
                    erase.sample(board, p.position);
                }
            }
            Phase::Up => {
                if let Gesture::Erase(mut erase) = std::mem::take(&mut self.gesture)
                    && board.idle()
                    && !board.locked
                {
                    erase.sample(board, p.position);
                    if !erase.strokes.is_empty() {
                        self.workspace.persist_batch(
                            groups::removal(&board.scene, erase.strokes.into_iter().collect())
                                .into_iter()
                                .map(|command| (command, None))
                                .collect(),
                        );
                    }
                }
            }
            Phase::Cancel => self.cancel_drag(),
        }
    }

    fn draw_pointer(&mut self, p: moth_platform::input::Pointer) {
        use gesture::{Drawing, Gesture, Tool};
        let drop_on_canvas = p.phase != Phase::Up
            || (self
                .workspace
                .board
                .view
                .viewport
                .contains(egui::pos2(p.position[0], p.position[1]))
                && !self.over_panel(p.position));
        let board = &self.workspace.board;
        let zoom = board.view.camera.zoom;
        let point = board.view.camera.world(p.position);
        match p.phase {
            Phase::Down => {
                let (style, from) = match self.tool {
                    Tool::Draw(style) => (style, None),
                    Tool::Connect => {
                        let Some(item) = gesture::connector_target(board, point, None) else {
                            return;
                        };
                        (moth_scene::StrokeStyle::Arrow, Some(item.id))
                    }
                    _ => return,
                };
                if !board.accepts_ink()
                    || board.locked
                    || self.editing.is_some()
                    || self.tools.blocked()
                    || self.settings_window.open
                    || self.window.overlay.is_some()
                    || !matches!(self.gesture, Gesture::Idle)
                {
                    return;
                }
                self.camera_motion.stop();
                let color = self.settings.annotation_rgb(style);
                self.gesture = Gesture::Draw(Drawing {
                    owner: (p.kind, p.id),
                    style,
                    from,
                    width: (self.settings.annotation_width(style) / zoom).min(f32::MAX),
                    color,
                    points: vec![point],
                    spacing: 1.5 / zoom,
                    tip: point,
                });
            }
            Phase::Move => {
                if let Gesture::Draw(drawing) = &mut self.gesture {
                    drawing.sample(point, false, self.input.modifiers.shift);
                }
            }
            Phase::Up => {
                if let Gesture::Draw(mut drawing) = std::mem::take(&mut self.gesture)
                    && board.accepts_ink()
                    && !board.locked
                    && (drawing.from.is_none() || drop_on_canvas)
                {
                    drawing.sample(point, true, self.input.modifiers.shift);
                    if let Some(mut item) = drawing.item(board, false) {
                        item.parent = board.entered;
                        self.workspace.persist_ink(
                            item,
                            drawing.style.freehand() && self.settings.drawing_layers == 0,
                        );
                    }
                }
            }
            Phase::Cancel => self.cancel_drag(),
        }
    }

    /// The physical screen position of a window point, where the system reports it.
    fn screen_point(&self, position: [f32; 2]) -> Option<[i32; 2]> {
        let window = self.shell.window.as_ref()?;
        let origin = window.inner_position().ok()?;
        let scale = self.shell.context().pixels_per_point();
        Some([
            origin.x + (position[0] * scale).round() as i32,
            origin.y + (position[1] * scale).round() as i32,
        ])
    }
    /// Whether a window point lies outside the window, where the screen is sampled.
    fn outside_window(&self, position: [f32; 2]) -> bool {
        let rect = self.shell.context().content_rect();
        !rect.contains(egui::pos2(position[0], position[1]))
    }
    fn screen_sampler(&mut self) -> Option<&moth_platform::screen_color::Sampler> {
        if self.screen_sampler.is_none() {
            match moth_platform::screen_color::Sampler::new(self.shell.wake()) {
                Ok(sampler) => self.screen_sampler = Some(sampler),
                Err(error) => {
                    tracing::warn!(%error, "screen color picker unavailable");
                    return None;
                }
            }
        }
        self.screen_sampler.as_ref()
    }
    fn screen_pick_move(&mut self, position: [f32; 2]) {
        let drag = self
            .shell
            .window
            .as_ref()
            .is_some_and(|w| moth_platform::screen_color::capabilities(w).drag);
        if !drag || !self.outside_window(position) {
            self.tools.pickers.hover = None;
            return;
        }
        if let Some(point) = self.screen_point(position)
            && let Some(sampler) = self.screen_sampler()
        {
            sampler.sample(point);
        }
    }
    fn screen_pick_up(&mut self, position: [f32; 2]) {
        self.screen_pick = None;
        if self.outside_window(position) {
            if let Some(color) = self.tools.pickers.hover.take() {
                self.copy_screen_color(color);
            }
            self.tool = gesture::Tool::Select;
            return;
        }
        self.tools.pickers.hover = None;
        self.pick(position);
    }
    /// Copies a color from the screen in the chosen format and says so.
    fn copy_screen_color(&mut self, rgb: [u8; 3]) {
        let (hex, rgb_text, hsv) = moth_platform::screen_color::texts(rgb);
        let text = match self.tools.pickers.color_format {
            1 => rgb_text,
            2 => hsv,
            _ => hex,
        };
        self.shell.context().copy_text(text.clone());
        self.tools.pickers.last_screen = Some(rgb);
        self.workspace.board.notices.flash = Some((
            moth_ui::Message::Detail(format!(
                "{} {text}",
                moth_ui::text(moth_ui::Text::ColorCopied)
            )),
            true,
            Instant::now(),
        ));
    }
    /// Screen colors that arrived from the sampler: live hover, or the system picker.
    fn drain_screen_colors(&mut self) {
        let Some(sampler) = &self.screen_sampler else {
            return;
        };
        let picked: Vec<_> = sampler.results.try_iter().collect();
        for picked in picked {
            match picked {
                moth_platform::screen_color::Picked::Hover(rgb) => {
                    if self.screen_pick.is_some() {
                        self.tools.pickers.hover = Some(rgb);
                    }
                }
                moth_platform::screen_color::Picked::Chosen(Ok(Some(rgb))) => {
                    self.copy_screen_color(rgb)
                }
                moth_platform::screen_color::Picked::Chosen(Ok(None)) => {}
                moth_platform::screen_color::Picked::Chosen(Err(error)) => {
                    tracing::warn!(%error, "system color picker failed");
                    self.workspace.board.notices.flash =
                        Some((moth_ui::Text::NoSystemPicker.into(), false, Instant::now()));
                }
            }
        }
    }
    /// Starts the system color picker (the desktop portal, or the macOS sampler).
    fn pick_from_screen(&mut self) {
        let result = match self.screen_sampler() {
            Some(sampler) => sampler.interactive(),
            None => Err(std::io::Error::other("screen color picker unavailable")),
        };
        if let Err(error) = result {
            tracing::warn!(%error, "system color picker unavailable");
            self.workspace.board.notices.flash =
                Some((moth_ui::Text::NoSystemPicker.into(), false, Instant::now()));
        }
    }
    /// A one-shot picker tool: reports the color or details of the image under
    /// `position`, then falls back to selection.
    fn pick(&mut self, position: [f32; 2]) {
        let world = self.workspace.board.view.camera.world(position);
        let id = self
            .workspace
            .board
            .scene
            .query(Rect {
                x: world[0],
                y: world[1],
                width: 1. / self.workspace.board.view.camera.zoom,
                height: 1. / self.workspace.board.view.camera.zoom,
            })
            .into_iter()
            .rev()
            .find(|item| {
                item.blob().is_some() && item.rect.contains_rotated(item.transform.rotation, world)
            })
            .map(|item| item.id);
        if let Some(id) = id {
            self.workspace
                .persist(moth_platform::boards::Request::Export(
                    if self.tool == gesture::Tool::PickInfo {
                        moth_platform::export::Target::Info { id, point: world }
                    } else {
                        moth_platform::export::Target::Sample {
                            id,
                            point: world,
                            format: match self.tools.pickers.color_format {
                                1 => moth_platform::export::ColorFormat::Rgb,
                                2 => moth_platform::export::ColorFormat::Hsv,
                                _ => moth_platform::export::ColorFormat::Hex,
                            },
                        }
                    },
                ));
        }
        self.tool = gesture::Tool::Select;
    }
    /// A press on a selection handle starts resizing the selection.
    fn start_resize(&mut self, p: moth_platform::input::Pointer) -> bool {
        let radius = moth_ui::tokens(self.shell.context()).space_m as f32;
        let camera = self.workspace.board.view.camera;
        let Some(grab) = resize::grab(&self.workspace.board, camera, p.position, radius) else {
            return false;
        };
        let Some(resize) = resize::Resize::start(grab.items, camera, p.position, radius) else {
            return false;
        };
        // A corner of an unselected item selects it as the drag begins.
        if let Some(id) = grab.select {
            self.workspace.board.selection = HashSet::from([id]);
        }
        let _ = self.input.gestures.update(p);
        self.camera_motion.stop();
        self.motion
            .start(self.workspace.board.view.camera.world(p.position), 0.);
        // A new resize replaces one still waiting for the journal.
        self.settling.resize = None;
        self.gesture = gesture::Gesture::Resize {
            owner: (p.kind, p.id),
            resize,
        };
        true
    }
    /// Pointer events of the pointer that owns a resize.
    fn resize_pointer(&mut self, p: moth_platform::input::Pointer) {
        let _ = self.input.gestures.update(p);
        let wrap = self.input.modifiers.shift.then_some(self.shell.context());
        let point = self.workspace.board.view.camera.world(p.position);
        match p.phase {
            Phase::Move => {
                if let gesture::Gesture::Resize { resize, .. } = &mut self.gesture {
                    resize.update(point, wrap);
                }
            }
            Phase::Up => {
                let gesture::Gesture::Resize { mut resize, .. } = std::mem::take(&mut self.gesture)
                else {
                    return;
                };
                resize.update(point, wrap);
                let commands = resize.commands();
                if !commands.is_empty() {
                    let pending = self.workspace.board.intake.in_flight;
                    self.workspace
                        .persist_batch(commands.into_iter().map(|c| (c, None)).collect());
                    if self.workspace.board.intake.in_flight > pending {
                        resize.released = true;
                        self.settling.resize = Some(resize);
                    }
                }
            }
            Phase::Cancel => self.gesture = gesture::Gesture::Idle,
            _ => {}
        }
    }
    /// A press on the canvas: grabs the item under it (moving the selection),
    /// starts a selection rectangle on empty canvas, or pans with a pan binding.
    fn press(&mut self, p: moth_platform::input::Pointer) {
        if self.tool == gesture::Tool::Select
            && !p.pan
            && self.input.pointer_action == Some(bindings::Action::MoveDrag)
            && canvas::hits_note_link(self.shell.context(), &self.workspace.board, p.position)
        {
            return;
        }
        self.camera_motion.stop();
        self.camera_motion.clear_samples();
        let mut grabbed = None;
        if !p.pan && self.workspace.board.idle() {
            let world = self.workspace.board.view.camera.world(p.position);
            let chip = groups::chip_rects(self.shell.context())
                .into_iter()
                .rev()
                .find(|(_, rect)| rect.contains(egui::pos2(p.position[0], p.position[1])))
                .map(|(id, _)| id);
            let board = &mut self.workspace.board;
            let raw = chip.or_else(|| {
                board
                    .scene
                    .query(Rect {
                        x: world[0],
                        y: world[1],
                        width: 1. / board.view.camera.zoom,
                        height: 1. / board.view.camera.zoom,
                    })
                    .into_iter()
                    .rev()
                    // The index only guarantees the rotated envelope, so the
                    // click must still land inside the frame itself.
                    .find(|item| {
                        board.presented(item) && item.hits(world, 3. / board.view.camera.zoom)
                    })
                    .map(|item| item.id)
            });
            selection::keep_entered(&board.scene, &mut board.entered, raw);
            if let Some((solo, _, _)) = board.group_edits.solo {
                board.entered.get_or_insert(solo);
            }
            // The backdrop of the entered group is canvas: it starts a selection
            // rectangle among its members. Its title chip still grabs the whole group.
            if let Some(hit) = raw.filter(|hit| Some(*hit) != board.entered || chip.is_some()) {
                let id = if chip.is_some() {
                    hit
                } else {
                    selection::target(&board.scene, board.entered, hit)
                };
                if board.selection.is_empty()
                    || !matches!(
                        self.input.pointer_action,
                        Some(bindings::Action::ExtendDrag | bindings::Action::ToggleDrag)
                    ) && !board.selection.contains(&id)
                {
                    board.group_edits.first = Some(id);
                }
                if !selection::click(&mut board.selection, id, self.input.pointer_action) {
                    selection::with_members(&board.scene, &mut board.selection, Some(id));
                    return;
                }
                selection::with_members(&board.scene, &mut board.selection, None);
                grabbed = board.scene.get(id).map(|item| (item.id, item.rect));
                self.settling.copies =
                    self.input.pointer_action == Some(bindings::Action::DuplicateDrag);
                // Settings › Adding: a clicked selection comes to the front, unless
                // it is there already (no undo step for a click that changes nothing).
                if self.settings.raise_on_select
                    && !self.settling.copies
                    && !board.locked
                    && !arrange::is_front(&board.scene, &board.selection)
                {
                    let commands = arrange::reorder(&board.scene, &board.selection, true, true);
                    self.workspace
                        .persist_batch(commands.into_iter().map(|c| (c, None)).collect());
                }
            }
        }
        if grabbed.is_some() {
            let mut bounds = egui::Rect::NOTHING;
            for item in self
                .workspace
                .board
                .selection
                .iter()
                .filter_map(|id| self.workspace.board.scene.get(*id))
            {
                let corners = item.rect.rotated_envelope(item.transform.rotation);
                bounds = bounds.union(egui::Rect::from_min_max(
                    egui::pos2(corners.lower()[0], corners.lower()[1]),
                    egui::pos2(corners.upper()[0], corners.upper()[1]),
                ));
            }
            self.motion.start(
                self.workspace.board.view.camera.world(p.position),
                bounds.size().length() * self.workspace.board.view.camera.zoom,
            );
            self.motion.sample(p.position[0], Instant::now());
        }
        self.tools.guides.clear();
        let press = gesture::Press {
            owner: (p.kind, p.id),
            start: p.position,
            last: p.position,
            anchor: self.workspace.board.view.camera.world(p.position),
        };
        self.gesture = match grabbed {
            _ if p.pan => gesture::Gesture::Pan(press),
            Some(grabbed) => gesture::Gesture::Move {
                press,
                grabbed,
                duplicate: self.settling.copies,
            },
            None => gesture::Gesture::Marquee(press),
        };
        self.input.engaged = p.kind == moth_platform::input::Kind::Mouse && !self.input.right_pan;
    }
    /// The owning pointer moved during a press.
    fn drag_to(&mut self, p: moth_platform::input::Pointer) {
        let Some((start, _, _)) = self.gesture.drag() else {
            return;
        };
        if !self.input.focus_drag(start, p.position) {
            return;
        }
        if !self.input.engaged {
            let distance = (p.position[0] - start[0]).hypot(p.position[1] - start[1]);
            if self.input.right_pan {
                // Use the same threshold as egui's secondary click.
                let click_slop = self
                    .shell
                    .context()
                    .options(|o| o.input_options.max_click_dist);
                if distance <= click_slop {
                    return;
                }
            } else if distance < input::TAP_SLOP {
                return;
            }
            self.input.engaged = true;
        }
        if self.gesture.grabbed().is_some() {
            self.motion.sample(p.position[0], Instant::now());
        }
        let pan = matches!(self.gesture, gesture::Gesture::Pan(_));
        let Some(press) = self.gesture.press_mut() else {
            return;
        };
        if pan {
            let last = press.last;
            if p.kind != moth_platform::input::Kind::Mouse {
                self.camera_motion.pan_sample(
                    [p.position[0] - last[0], p.position[1] - last[1]],
                    Instant::now(),
                );
            }
            let camera = &mut self.workspace.board.view.camera;
            camera.origin[0] -= (p.position[0] - last[0]) / camera.zoom;
            camera.origin[1] -= (p.position[1] - last[1]) / camera.zoom;
        }
        press.last = p.position;
        if self.gesture.grabbed().is_some() {
            self.snap_move(start, p.position);
        }
    }
    fn refresh_move_snap(&mut self) {
        if self.gesture.grabbed().is_some()
            && self.input.engaged
            && let (Some(press), Some(point)) = (self.gesture.press(), self.input.cursor)
        {
            self.snap_move(press.start, point);
        }
    }
    /// Uses the same snapped endpoint for the preview and the committed move.
    fn snap_move(&mut self, start: [f32; 2], end: [f32; 2]) {
        self.tools.guides.clear();
        if let Some(press) = self.gesture.press_mut() {
            press.last = end;
        }
        if start == end
            || self.input.modifiers.command
            || (self.settings.snap_points && self.input.modifiers.shift)
        {
            return;
        }
        let board = &self.workspace.board;
        let zoom = board.view.camera.zoom;
        if self.settings.snap_points
            && let Some((id, _)) = self.gesture.grabbed()
            && let Some(item) = board.scene.get(id)
        {
            let spacing = canvas::grid_spacing(self.settings.grid_spacing, zoom);
            let point = snap::grid_point(moth_scene::footprint(item), start, end, zoom, spacing);
            if let Some(press) = self.gesture.press_mut() {
                press.last = point;
            }
            return;
        }
        let grid = (self.settings.snap_grid).then(|| {
            canvas::grid_spacing(
                self.settings.grid_size,
                self.workspace.board.view.camera.zoom,
            )
        });
        if grid.is_none() && !self.settings.snap_items {
            return;
        }
        let camera = board.view.camera;
        let moved = |id: moth_scene::Uuid| {
            let mut next = Some(id);
            for _ in 0..=moth_scene::MAX_GROUP_DEPTH {
                let Some(id) = next else {
                    return false;
                };
                if board.selection.contains(&id) {
                    return true;
                }
                next = board.scene.get(id).and_then(|item| item.parent);
            }
            false
        };
        let mut bounds: Option<Rect> = None;
        for id in &board.selection {
            if let Some(item) = board.scene.get(*id) {
                let f = moth_scene::footprint(item);
                bounds = Some(match bounds {
                    None => f,
                    Some(b) => {
                        let x = b.x.min(f.x);
                        let y = b.y.min(f.y);
                        Rect {
                            x,
                            y,
                            width: (b.x + b.width).max(f.x + f.width) - x,
                            height: (b.y + b.height).max(f.y + f.height) - y,
                        }
                    }
                });
            }
        }
        let Some(bounds) = bounds else {
            return;
        };
        let targets: Vec<Rect> = if self.settings.snap_items {
            let view = board.view.viewport;
            let a = camera.world([view.left(), view.top()]);
            let b = camera.world([view.right(), view.bottom()]);
            board
                .scene
                .query(Rect {
                    x: a[0],
                    y: a[1],
                    width: (b[0] - a[0]).max(f32::MIN_POSITIVE),
                    height: (b[1] - a[1]).max(f32::MIN_POSITIVE),
                })
                .into_iter()
                .filter(|item| !item.is_group() && !moved(item.id))
                .take(4096)
                .map(moth_scene::footprint)
                .collect()
        } else {
            Vec::new()
        };
        let delta = [(end[0] - start[0]) / zoom, (end[1] - start[1]) / zoom];
        let (snapped, guides) = snap::moving(bounds, delta, &targets, grid, SNAP_DISTANCE / zoom);
        if let Some(press) = self.gesture.press_mut() {
            press.last = [start[0] + snapped[0] * zoom, start[1] + snapped[1] * zoom];
        }
        self.tools.guides = guides;
    }
    /// The owning pointer was released: a move drops the selection (or copies),
    /// a selection rectangle selects what it covers.
    fn release(&mut self, mut p: moth_platform::input::Pointer) {
        // A pen or finger tap that stayed within the slop is a click.
        if !self.input.engaged
            && let Some((start, _, _)) = self.gesture.drag()
        {
            p.position = start;
        }
        if self.input.engaged
            && self.gesture.grabbed().is_some()
            && let Some(press) = self.gesture.press()
        {
            self.snap_move(press.start, p.position);
        }
        match std::mem::take(&mut self.gesture) {
            gesture::Gesture::Move {
                press, duplicate, ..
            } => {
                self.tools.guides.clear();
                // A drag ends where it was last drawn, snapped or not.
                let end = if self.input.engaged {
                    press.last
                } else {
                    p.position
                };
                self.drop_selection(press.start, end, duplicate)
            }
            gesture::Gesture::Marquee(press) => self.select_area(press.start, p.position),
            _ => {}
        }
    }
    /// Commits a move of the selection by the screen distance `start → end`.
    fn drop_selection(&mut self, start: [f32; 2], end: [f32; 2], duplicate: bool) {
        let zoom = self.workspace.board.view.camera.zoom;
        let dx = (end[0] - start[0]) / zoom;
        let dy = (end[1] - start[1]) / zoom;
        if self.workspace.board.locked
            || self.workspace.board.intake.loading
            || dx.abs() + dy.abs() <= 0.5 / zoom
        {
            return;
        }
        let mut items: Vec<_> = self
            .workspace
            .board
            .selection
            .iter()
            .filter_map(|id| self.workspace.board.scene.get(*id))
            .collect();
        items.sort_by(|a, b| a.z.cmp(&b.z).then(a.id.cmp(&b.id)));
        let mut commands = arrange::translate(
            &items,
            [dx, dy],
            duplicate,
            self.workspace.board.scene.top(),
        );
        if !duplicate {
            let world = self.workspace.board.view.camera.world(end);
            commands.extend(groups::regroup(
                &self.workspace.board.scene,
                &self.workspace.board.selection,
                world,
            ));
        }
        self.motion.release(
            &commands,
            &self.workspace.board.scene,
            [dx, dy],
            self.settings.reduced_motion,
        );
        self.workspace
            .persist_batch(commands.into_iter().map(|c| (c, None)).collect());
    }
    /// Selects what a selection rectangle from `start` to `end` (screen) covers.
    fn select_area(&mut self, start: [f32; 2], end: [f32; 2]) {
        let zoom = self.workspace.board.view.camera.zoom;
        let a = self.workspace.board.view.camera.world(start);
        let b = self.workspace.board.view.camera.world(end);
        let rect = Rect {
            x: a[0].min(b[0]),
            y: a[1].min(b[1]),
            width: (a[0] - b[0]).abs().max(1. / zoom),
            height: (a[1] - b[1]).abs().max(1. / zoom),
        };
        let board = &mut self.workspace.board;
        let entered = board.entered;
        let hits: HashSet<_> = board
            .scene
            .query(rect)
            .iter()
            .filter(|i| board.presented(i))
            .filter(|i| Some(i.id) != entered && !i.is_drawing_layer())
            .map(|i| selection::target(&board.scene, entered, i.id))
            .collect();
        selection::area(
            &mut board.selection,
            hits.into_iter(),
            self.input.pointer_action,
        );
        selection::with_members(&board.scene, &mut board.selection, None);
    }
    /// Saves boards whose autosave time came and wakes the window when the next
    /// one is due, so an idle app sleeps until then.
    fn schedule_autosave(&mut self) {
        let Some(interval) = self.settings.autosave_interval() else {
            return;
        };
        if let Some(next) = self.workspace.autosave(interval, Instant::now()) {
            self.shell.deadline = Some(self.shell.deadline.map_or(next, |d| d.min(next)));
        }
    }
    /// A panel or popup (Layers, toolbars, menus) lies under `position`, above the
    /// canvas, which egui paints in the background order.
    fn over_panel(&self, position: [f32; 2]) -> bool {
        self.shell
            .context()
            .layer_id_at(egui::pos2(position[0], position[1]))
            .is_some_and(|layer| layer.order != egui::Order::Background)
    }
    /// Vertical drag zooms around the press point: up zooms in, down zooms out.
    /// Reachable with a mouse wheel button or a pen side button plus Ctrl/⌘.
    fn zoom_drag(&mut self, p: moth_platform::input::Pointer) {
        match p.phase {
            Phase::Down
                if self
                    .workspace
                    .board
                    .view
                    .viewport
                    .contains(egui::pos2(p.position[0], p.position[1])) =>
            {
                self.camera_motion.stop();
                self.gesture = gesture::Gesture::ZoomDrag {
                    owner: (p.kind, p.id),
                    anchor: p.position,
                    last: p.position[1],
                };
            }
            Phase::Move => {
                if let gesture::Gesture::ZoomDrag { anchor, last, .. } = &mut self.gesture {
                    let factor = ((*last - p.position[1]) * input::ZOOM_DRAG_RATE).exp();
                    *last = p.position[1];
                    self.workspace.board.view.camera.zoom_at(*anchor, factor);
                }
            }
            Phase::Up | Phase::Cancel => {
                if matches!(self.gesture, gesture::Gesture::ZoomDrag { .. }) {
                    self.gesture = gesture::Gesture::Idle;
                }
            }
            _ => {}
        }
    }
    /// A press, move or resize is under way, or a released resize is settling;
    /// keyboard panning and window-edge resizing wait for it.
    fn dragging(&self) -> bool {
        self.gesture.press().is_some()
            || matches!(
                self.gesture,
                gesture::Gesture::Draw(_) | gesture::Gesture::Erase(_)
            )
            || self.gesture.resize().is_some()
            || self.settling.resize.is_some()
    }
    /// Keeps a board-space drag glued to the board while the camera changes under it.
    /// Item moves, rubber-band selection and cancel all derive their world delta from
    /// `(last - start) / zoom`; re-projecting `start` makes that equal to the real
    /// world distance under the current camera instead of mixing two zoom levels.
    fn rebase_drag(&mut self) {
        let pan = matches!(self.gesture, gesture::Gesture::Pan(_));
        if !pan && let Some(press) = self.gesture.press_mut() {
            press.start = self.workspace.board.view.camera.screen(press.anchor);
        }
        self.refresh_move_snap();
    }
    fn cancel_drag(&mut self) {
        if let Some((a, b, false)) = self.gesture.drag()
            && self.gesture.grabbed().is_some()
        {
            let items = self
                .workspace
                .board
                .selection
                .iter()
                .take(301)
                .filter_map(|id| self.workspace.board.scene.get(*id))
                .filter(|item| motion::copyable(item))
                .cloned()
                .collect();
            let zoom = self.workspace.board.view.camera.zoom;
            self.motion.cancel(
                items,
                [(b[0] - a[0]) / zoom, (b[1] - a[1]) / zoom],
                self.settings.reduced_motion,
            );
        }
        self.gesture = gesture::Gesture::Idle;
        self.settling.resize = None;
        self.input.pending_focus = None;
        self.input.held.clear();
        self.input.pan_time = None;
        self.input.pointer_action = None;
        self.input.right_pan = false;
        self.camera_motion.stop();
        self.redraw_main();
    }
    fn frame(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let _span =
            tracing::trace_span!("frame", zoom = self.workspace.board.view.camera.zoom).entered();
        if self.shell.lost() {
            self.recover()?;
        }
        let Some(window) = self.shell.window.clone() else {
            return Ok(());
        };
        let over = self.workspace.board.appearance.over && !self.workspace.library;
        if over != self.window.overlay.is_some() {
            if self.workspace.library {
                let appearance = self.workspace.board.appearance;
                self.toggle_overlay(event_loop);
                self.workspace.board.appearance = appearance;
                self.remember_appearance();
            } else {
                self.toggle_overlay(event_loop);
                // Unsupported windows must not retry creating an overlay on every frame.
                self.workspace.board.appearance.over = self.window.overlay.is_some();
            }
        }
        if let Some(overlay) = &mut self.window.overlay
            && overlay.appearance != self.workspace.board.appearance
        {
            overlay.appearance = self.workspace.board.appearance;
            overlay.window.request_redraw();
        }
        self.workspace.board.view.compact = self.compact();
        let board = &mut self.workspace.board;
        let appearance = board.appearance;
        let compact = board.view.compact;
        if compact && appearance.over && appearance.images_only {
            board.selection.retain(|id| {
                board
                    .scene
                    .get(*id)
                    .is_some_and(|item| appearance.presents(compact, item))
            });
        }
        let appearance = self.workspace.board.appearance;
        let background = (
            window.id(),
            (self.settings.window_outline == 1
                && self.shell.gpu.as_ref().is_some_and(|gpu| gpu.transparent))
                || (!self.workspace.library
                    && (appearance.background != 0 || appearance.window < 1.)),
            !self.workspace.library && appearance.background == 2,
        );
        if self.window.applied_background != Some(background) {
            moth_platform::Desktop.window_background(&window, background.1, background.2);
            self.window.applied_background = Some(background);
        }
        if self.window.picking_window {
            match moth_platform::Desktop.pick_pin_target(&mut self.window.pin, &window) {
                Some(true) => {
                    self.window.picking_window = false;
                    self.window.target_pin = true;
                    self.apply_pin(true);
                }
                Some(false) => self.cancel_window_mode(),
                None => self
                    .shell
                    .context()
                    .request_repaint_after(std::time::Duration::from_millis(30)),
            }
        }
        if self.window.pinned
            && self.window.target_pin
            && !moth_platform::Desktop.pin_target_available(&self.window.pin)
        {
            self.apply_pin(false);
        }
        if let Some(error) = moth_platform::Desktop.take_window_error() {
            self.workspace.board.notices.message = error.into();
        }
        self.results();
        self.picked_save_path(event_loop);
        self.picked_export_path(event_loop);
        if let Some(gpu) = &mut self.shell.gpu {
            let active = self.shell.refinements.step(
                Instant::now(),
                self.settings.reduced_motion,
                |hash, level| gpu.registry.set_detail_lod(*hash, level),
            );
            if active {
                self.shell.context().request_repaint();
            }
        }
        self.motion.sync(
            &self.workspace.board.scene,
            &mut self.workspace.board.motion,
            self.workspace.board.intake.in_flight == 0,
        );
        if self.workspace.board.idle()
            && let Some(resize) = self.settling.resize.take()
        {
            for item in resize.previews() {
                self.workspace.board.motion.remove(item.id);
            }
        }
        self.items_active = self
            .workspace
            .board
            .motion
            .step(Instant::now(), self.settings.reduced_motion);
        self.camera_active = self.camera_motion.step(
            &mut self.workspace.board.view.camera,
            Instant::now(),
            self.settings.reduced_motion,
        );
        if self.settings.keyboard_pan_mode == 1 {
            let blocked = self.canvas_keys_blocked()
                || self.workspace.library
                || self.tools.blocked()
                || self.settings_window.open
                || self.dragging()
                || self.window.moving_window
                || self.window.picking_window;
            if let Some(delta) = self.input.flying_pan(
                &self.shortcuts.registry,
                Instant::now(),
                self.settings.keyboard_pan_speed,
                blocked,
            ) {
                self.camera_motion.stop();
                let camera = &mut self.workspace.board.view.camera;
                camera.origin[0] += delta[0] / camera.zoom;
                camera.origin[1] += delta[1] / camera.zoom;
                self.camera_active = true;
            }
        } else {
            self.input.pan_time = None;
        }
        self.rebase_drag();
        self.motion
            .configure(self.settings.drag_animation, self.settings.drag_opacity);
        self.motion.step(
            Instant::now(),
            self.settings.reduced_motion,
            self.gesture.grabbed().is_some(),
        );
        if self.workspace.board.file.discarded {
            self.finish_close(event_loop)?;
            if self.workspace.closing_window
                && self.workspace.tabs.is_empty()
                && self.workspace.board.file.discarded
            {
                return Ok(());
            }
        }
        self.tick_gif();
        let Some((output, intents)) = self.run_ui(&window) else {
            return Ok(());
        };
        for intent in intents {
            self.apply(intent, event_loop);
        }
        self.settle_session_window();
        self.rebase_drag();
        let result = self.render(output);
        self.schedule_autosave();
        self.schedule_gif();
        result
    }
    fn run_ui(&mut self, window: &Window) -> Option<(egui::FullOutput, Vec<Intent>)> {
        let compact_mode = self.compact();
        let mut intents: Vec<Intent> = Vec::new();
        let ctx = self.shell.context().clone();
        let animation_time = if self.settings.reduced_motion {
            0.
        } else {
            0.1
        };
        if [egui::Theme::Light, egui::Theme::Dark]
            .into_iter()
            .any(|theme| ctx.style_of(theme).animation_time != animation_time)
        {
            ctx.all_styles_mut(|style| style.animation_time = animation_time);
        }
        let b = &mut self.workspace.board;
        b.refs.textures.get_mut().begin();
        if !self.workspace.library
            && !b.intake.loading
            && !b.view.needs_fit
            && b.view.viewport.is_positive()
        {
            b.refs.observe(self.camera_motion.target(b.view.camera));
        }
        self.shortcuts.registry.publish(&ctx);
        let enabled: Vec<_> = bindings::ACTIONS
            .iter()
            .map(|a| self.action_enabled(*a))
            .collect();
        // Read before the UI closure borrows parts of `self` mutably.
        let cover = self.covered_by_preload().then(|| {
            (
                self.workspace.board.view.viewport,
                self.workspace.board.preload_progress(),
            )
        });
        let window_titles = self.window_titles();
        let plans = if self.workspace.board.session.is_some() {
            self.session_plans()
        } else {
            Vec::new()
        };
        let dragging = self.dragging();
        let mut output = {
            let state = self.shell.egui.as_mut();
            let gpu = self.shell.gpu.as_ref();
            let (Some(state), Some(gpu)) = (state, gpu) else {
                return None;
            };
            ctx.run_ui(state.take_egui_input(window), |ui| {
                if self.settings.window_outline != 0 {
                    moth_ui::theme::paint_window_outline(
                        ui.ctx(),
                        self.settings.window_outline == 1 && gpu.transparent,
                    );
                }
                if self.motion.frames.active() || self.camera_active || self.items_active {
                    ui.ctx().request_repaint();
                }
                if self.window.picking_window || self.window.moving_window {
                    egui::Panel::top("pick_window").show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(moth_ui::text(if self.window.moving_window {
                                moth_ui::Text::MoveWindowHint
                            } else {
                                moth_ui::Text::PickWindow
                            }));
                            if ui.button(moth_ui::text(moth_ui::Text::Cancel)).clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                intents.push(Intent::CancelWindowMode);
                            }
                        });
                    });
                }
                let covered = self
                    .workspace
                    .board
                    .session
                    .as_ref()
                    .is_some_and(session_ui::State::covers_board);
                if covered {
                    self.workspace.board.show_session(ui, &plans, &mut intents);
                    return;
                }
                if !self.workspace.library
                    && self.workspace.board.refs.stage()
                    && !self.workspace.confirm_close
                {
                    self.workspace
                        .board
                        .reference_ui(ui, &self.shortcuts.registry, &mut intents);
                    return;
                }
                let (catalog, cards, folders) = self.library_screen.parts();
                let chrome = chrome::chrome(
                    ui,
                    chrome::Chrome {
                        compact: compact_mode,
                        controls_right: self.settings.view_controls_right,
                        zoom_increment: self.settings.zoom_increment,
                        board: &mut self.workspace.board,
                        tabs: &self.workspace.tabs,
                        gpu,
                        library: self.workspace.library,
                        pinned: self.window.pinned,
                        target_pin: self.window.target_pin,
                        catalog,
                        cards,
                        folders,
                        window,
                        window_bar: &mut self.window.window_bar,
                        windows: &window_titles,
                        enabled: &enabled,
                        registry: &self.shortcuts.registry,
                        menu_bar: self.settings.menu_bar,
                    },
                );
                if !self.workspace.library {
                    intents.extend(canvas::canvas(
                        ui,
                        canvas::Canvas {
                            board: &self.workspace.board,
                            tools: &mut self.tools,
                            tool: &mut self.tool,
                            settings: &mut self.settings,
                            enabled: &enabled,
                            registry: &self.shortcuts.registry,
                            editing: &mut self.editing,
                            drag: self.gesture.drag(),
                            moving: self.gesture.grabbed(),
                            resizing: self.gesture.resize().or(self.settling.resize.as_ref()),
                            pointer: self.input.cursor.filter(|_| self.input.hover),
                            drawing: match &self.gesture {
                                gesture::Gesture::Draw(drawing) => Some(drawing),
                                _ => None,
                            },
                            erasing: match &self.gesture {
                                gesture::Gesture::Erase(erase) => Some(erase),
                                _ => None,
                            },
                            motion: &self.motion,
                            duplicate: self.settling.copies,
                            gpu,
                            compact: compact_mode,
                            overlay: self.window.overlay.is_some(),
                            activate: !dragging,
                            secondary_gesture: !self.input.right_pan
                                && self
                                    .input
                                    .pointer_action
                                    .and_then(|a| self.shortcuts.registry.get(a))
                                    .is_some_and(|c| {
                                        matches!(c.trigger, bindings::Trigger::Drag(2, _))
                                    }),
                        },
                    ));
                }
                if let Some((viewport, progress)) = cover {
                    canvas::preload_cover(ui, viewport, progress);
                }
                if self.workspace.board.session.is_some() {
                    self.workspace.board.show_session(ui, &plans, &mut intents);
                }
                let board = &self.workspace.board;
                if !self.workspace.library
                    && board.selection.len() == 1
                    && ui.input(|input| input.pointer.any_released())
                    && let Some(point) =
                        ui.input(|input| input.pointer.interact_pos()).filter(|p| {
                            board.view.viewport.contains(*p)
                                && ui
                                    .ctx()
                                    .layer_id_at(*p)
                                    .is_none_or(|layer| layer.order == egui::Order::Background)
                        })
                    && let Some(still) = egui::DragAndDrop::take_payload::<gif::Still>(ui.ctx())
                {
                    intents.push(Intent::GifDrop(
                        *still,
                        board.view.camera.world([point.x, point.y]),
                    ));
                }
                intents.extend(chrome);
                if !self.workspace.library
                    && self.workspace.board.refs.active()
                    && !self.workspace.confirm_close
                {
                    self.workspace
                        .board
                        .reference_ui(ui, &self.shortcuts.registry, &mut intents);
                }
                if self.modal.dialog.is_none()
                    && !self.workspace.board.notices.conversion_prompt
                    && !self.workspace.confirm_close
                    && self.workspace.board.intake.burst.prompt().is_none()
                {
                    let (action, changed, setting) =
                        self.shortcuts.show(ui, &|a| enabled[a as usize]);
                    if let Some(action) = action {
                        intents.push(Intent::Action(action));
                    }
                    if let Some(index) = setting {
                        intents.push(Intent::SettingsRow(index));
                    }
                    if changed {
                        intents.push(Intent::PreferencesDirty);
                    }
                }
                intents.extend(self.settings_window.show(
                    ui,
                    &mut self.settings,
                    &mut self.diagnostics,
                    &self.workspace.board,
                    &format!(
                        "{} · {:.1}/{:.1} MiB",
                        gpu.adapter,
                        gpu.registry.allocated_bytes() as f64 / 1048576.,
                        gpu.registry.budget_bytes() as f64 / 1048576.
                    ),
                    &enabled,
                ));
                intents.extend(self.modal.show(
                    ui,
                    &self.workspace,
                    &self.settings,
                    &enabled,
                    &self.shortcuts.registry,
                ));
                if !self.workspace.library && self.workspace.board.intake.open_cancel.is_some() {
                    tools::opening_notice(
                        ui.ctx(),
                        self.workspace.board.cancelling_open(),
                        &mut intents,
                    );
                } else if !self.workspace.library && !compact_mode {
                    self.tools.notices(
                        ui.ctx(),
                        &self.workspace.board,
                        self.settings.reduced_motion,
                    );
                }
                self.shortcuts.toast(
                    ui.ctx(),
                    self.settings.shortcut_feedback,
                    self.settings.reduced_motion,
                );
                if let Some(answer) = self
                    .workspace
                    .pdf
                    .as_mut()
                    .and_then(|picker| picker.show(ui.ctx()))
                {
                    intents.push(Intent::Action(match answer {
                        pdf::Answer::Add => bindings::Action::PdfAdd,
                        pdf::Answer::Cancel => bindings::Action::PdfCancel,
                        pdf::Answer::All => bindings::Action::PdfAll,
                        pdf::Answer::None => bindings::Action::PdfNone,
                    }));
                }
                modal::crash(ui.ctx(), &mut self.crash_report);
                intents.extend(self.updates.show(ui, &enabled, window.id()));
            })
        };
        if !self.dragging()
            && let Some(position) = ctx.pointer_hover_pos()
            && let Some(edge) =
                self.resize_edge([position.x, position.y], moth_platform::input::Kind::Mouse)
        {
            use winit::window::ResizeDirection::*;
            output.platform_output.cursor_icon = match edge {
                East | West => egui::CursorIcon::ResizeHorizontal,
                North | South => egui::CursorIcon::ResizeVertical,
                NorthEast | SouthWest => egui::CursorIcon::ResizeNeSw,
                NorthWest | SouthEast => egui::CursorIcon::ResizeNwSe,
            };
        }
        Some((output, intents))
    }
    fn render(&mut self, output: egui::FullOutput) -> anyhow::Result<()> {
        let covered = self.covered_by_preload();
        let tokens = moth_ui::tokens(self.shell.context());
        let canvas_color = tokens.canvas;
        let stage = self.session_stage();
        let grid = ((self.settings.show_grid || self.settings.snap_points)
            && !self.workspace.library
            && stage.is_none()
            && !covered)
            .then(|| canvas::board_grid(&self.settings, self.workspace.board.view.camera, &tokens))
            .flatten();
        let Some(gpu) = self.shell.gpu.as_mut() else {
            return Ok(());
        };
        let frame = shell::Frame {
            corner_radius: if self.settings.window_outline == 1 && gpu.transparent {
                f32::from(tokens.radius_l)
            } else {
                0.
            },
            grid,
            ui_opacity: if self.workspace.library {
                1.
            } else {
                self.workspace.board.appearance.window
            },
            opacity: self.workspace.board.appearance.images
                * self.workspace.board.appearance.window,
            clear: {
                let [r, g, b, _] = canvas_color.to_array();
                let appearance = if self.workspace.library {
                    window_mode::Appearance::default()
                } else {
                    self.workspace.board.appearance
                };
                let alpha = if appearance.background == 0 {
                    1.
                } else {
                    appearance.canvas as f64
                } * appearance.window as f64;
                wgpu::Color {
                    r: r as f64 / 255. * alpha,
                    g: g as f64 / 255. * alpha,
                    b: b as f64 / 255. * alpha,
                    a: alpha,
                }
            },
            viewport: self.workspace.board.view.viewport,
            grayscale: self.workspace.board.grayscale,
            tint: self
                .settings
                .grayscale_tint
                .map(|rgb| rgb.map(|c| f32::from(c) / 255.)),
            sampling: moth_scene::Sampling::from_code(self.settings.sampling + 1)
                .unwrap_or_default(),
            fixed_view: !self.camera_active
                && !covered
                && !matches!(
                    self.gesture,
                    gesture::Gesture::Pan(_) | gesture::Gesture::ZoomDrag { .. }
                ),
        };
        let (frame, camera) = match &stage {
            // A session draws its slides in screen points on its own dark stage.
            Some((_, clip, color)) => (
                shell::Frame {
                    grid: None,
                    ui_opacity: 1.,
                    opacity: 1.,
                    clear: *color,
                    viewport: *clip,
                    fixed_view: false,
                    ..frame
                },
                moth_scene::Camera::default(),
            ),
            None => (frame, self.workspace.board.view.camera),
        };
        let mut previews: Vec<_> = if self.gesture.grabbed().is_some()
            && !self.workspace.board.locked
            && !self.workspace.board.intake.loading
            && !self.workspace.library
        {
            self.workspace
                .board
                .selection
                .iter()
                .filter_map(|id| self.workspace.board.scene.get(*id))
                .map(|item| {
                    self.motion.preview(
                        item,
                        self.gesture.drag(),
                        camera.zoom,
                        self.settings.reduced_motion,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        previews.extend(self.motion.returning(
            &self.workspace.board.scene,
            self.motion.now(),
            self.settings.reduced_motion,
        ));
        if let Some(resizing) = self.gesture.resize().or(self.settling.resize.as_ref()) {
            previews.extend(resizing.previews());
        }
        let drag_ids: HashSet<_> = previews.iter().map(|item| item.id).collect();
        previews.extend(
            self.workspace
                .board
                .motion
                .copies(self.motion.now())
                .into_iter()
                .filter(|item| !drag_ids.contains(&item.id)),
        );
        if self.workspace.library {
            previews.clear();
        }
        let preview_ids: HashSet<_> = previews.iter().map(|item| item.id).collect();
        let mut visible = self.workspace.board.visible(self.workspace.library);
        if !previews.is_empty() {
            visible.retain(|item| {
                !preview_ids.contains(&item.id)
                    || (self.gesture.duplicate() && drag_ids.contains(&item.id))
            });
            visible.extend(previews.iter());
            visible.sort_by(|a, b| a.z.cmp(&b.z).then(a.id.cmp(&b.id)));
        }
        visible.retain(|item| self.workspace.board.presented(item));
        // While the full-resolution preload covers the board, viewport requests would
        // only duplicate its work.
        if let Some((items, _, _)) = &stage {
            visible = items.iter().collect();
        }
        if !covered {
            self.workspace.board.request_images(
                &mut gpu.registry,
                &visible,
                self.workspace.library,
                output.pixels_per_point,
                if stage.is_some() {
                    camera
                } else {
                    self.camera_motion.target(camera)
                },
                &self
                    .window
                    .floating
                    .iter()
                    .filter_map(|image| {
                        let item = self.workspace.board.scene.get(image.item)?;
                        let size = image.window.inner_size();
                        let screen = [size.width as f32, size.height as f32];
                        if screen[0] == 0. || screen[1] == 0. {
                            return None;
                        }
                        let e = item.rect.rotated_envelope(item.transform.rotation);
                        let bounds = Rect {
                            x: e.lower()[0],
                            y: e.lower()[1],
                            width: e.upper()[0] - e.lower()[0],
                            height: e.upper()[1] - e.lower()[1],
                        };
                        Some((item, floating::fit_image(bounds, screen), screen))
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let mut animations = Vec::new();
        if stage.is_none() && !covered {
            for (index, item) in visible.iter().enumerate() {
                if let Some(frame) = self.workspace.board.gif.draw_item(item, &gpu.registry) {
                    animations.push((index, frame));
                }
            }
        }
        for (index, frame) in &animations {
            visible[*index] = frame;
        }
        groups::backdrops_first(&self.workspace.board.scene, &mut visible);
        let overlay = if stage.is_some() || self.workspace.library {
            Vec::new()
        } else {
            minimap_items(
                &self.workspace.board.scene,
                moth_ui::canvas::minimap_layout(self.shell.context()),
                camera,
            )
        };
        let overlay: Vec<_> = overlay.iter().collect();
        match self
            .shell
            .render(output, &visible, &overlay, camera, frame)?
        {
            shell::Present::Presented => self.updates.presented(self.shell.wake()),
            shell::Present::Recovered => {
                self.reset_renderer_ui();
                self.redraw();
                return Ok(());
            }
            shell::Present::Skipped => return Ok(()),
        }
        Ok(())
    }
}
impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.shell.window.is_none() {
            match event_loop.create_window(panes::attributes(self.settings.app_icon == 1)) {
                Ok(w) => {
                    tracing::info!("window created, attaching native input");
                    self.shell.window = Some(Arc::new(w));
                }
                Err(e) => {
                    tracing::error!(%e,"window creation failed");
                    self.startup_error = Some(e.into());
                    event_loop.exit();
                    return;
                }
            }
        }
        if let Some(window) = &self.shell.window
            && let Err(error) = self.input.adapter.attach(
                window.clone(),
                event_loop.owned_display_handle(),
                self.shell.native_wake(window.id()),
            )
        {
            tracing::warn!(%error, "native input startup failed");
            self.workspace.board.notices.message = error.to_string().into();
        }
        if let Err(e) = self.recover() {
            tracing::error!(%e,"renderer creation failed");
            self.workspace.board.notices.message = e.to_string().into();
            self.startup_error = Some(e);
            event_loop.exit();
        }
        let startup = std::mem::take(&mut self.startup);
        if !startup.is_empty() {
            self.workspace.library = false;
            self.reopen_last = Some(false);
        }
        let (first, rest) = startup_order(startup);
        // The first board opens here; images and other boards follow once it is open
        // and the preferences are known (they say whether to reduce large images).
        if let Some(board) = first {
            self.import(board);
            self.startup_board = true;
        }
        self.startup_pending = rest;
        self.redraw();
    }
    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.input.adapter.event(&WindowEvent::Focused(false), 1.);
        self.input.native_pressed = None;
        self.gesture = gesture::Gesture::Idle;
        self.settling.resize = None;
        self.input.gestures.cancel();
        self.input.modifiers = egui::Modifiers::NONE;
        self.input.super_key = false;
        self.input.held.clear();
        self.input.pending_focus = None;
        for image in &mut self.window.floating {
            image.surface = None;
        }
        self.shell.gpu = None;
        self.shell.egui = None;
    }
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Wake) {
        tracing::trace!(?event, "wake");
        match event {
            Wake::Shutdown => event_loop.exit(),
            Wake::Global(shortcut) => {
                if self.settings.global_shortcuts && !self.updates.switching_versions() {
                    use bindings::Action;
                    use moth_platform::shortcuts::Shortcut;
                    self.run_action(
                        match shortcut {
                            Shortcut::Overlay => Action::Overlay,
                            Shortcut::ClickThrough => Action::ClickThrough,
                            Shortcut::OpacityUp => Action::OpacityUp,
                            Shortcut::OpacityDown => Action::OpacityDown,
                        },
                        event_loop,
                    );
                    self.redraw();
                }
            }
            Wake::Ready => {
                self.each_pane(|app| app.ready(event_loop));
                self.update_results(event_loop);
            }
            Wake::NativeInput(window) => {
                if !self.updates.switching_versions() && self.enter(window) {
                    self.native_input();
                }
            }
            Wake::Repaint { window, when, pass } => {
                self.schedule_window_repaint(window, when, pass)
            }
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if !self.enter(id) {
            return;
        }
        self.current_window_event(event_loop, id, event);
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.run_window_ops(event_loop);
        let resolved = std::mem::take(&mut self.resolved_recoveries);
        if !resolved.is_empty() {
            self.each_pane(|app| {
                let mut changed = false;
                for path in &resolved {
                    changed |= app.workspace.forget_recovery(path);
                }
                if changed {
                    app.redraw();
                }
            });
        }
        if !self.reap_windows() {
            event_loop.exit();
            return;
        }
        let mut next: Option<Instant> = None;
        let now = Instant::now();
        let mut wake_due = |window: &Window, deadline: &mut Option<Instant>| {
            if let Some(when) = *deadline {
                if when <= now {
                    *deadline = None;
                    window.request_redraw();
                } else {
                    next = Some(next.map_or(when, |previous| previous.min(when)));
                }
            }
        };
        self.each_pane(|app| {
            app.flush_appearance();
            if let Some(window) = &app.shell.window {
                wake_due(window, &mut app.shell.deadline);
            }
            if let Some(overlay) = &mut app.window.overlay {
                wake_due(&overlay.window, &mut overlay.deadline);
            }
        });
        match next {
            Some(deadline)
                if deadline.duration_since(Instant::now()) < Duration::from_secs(3600) =>
            {
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
            _ => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
}

impl App {
    /// Worker wake-up for the current window: native input and board results.
    fn ready(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(error) = self
            .global_shortcuts
            .as_ref()
            .and_then(|keys| keys.errors.try_recv().ok())
        {
            self.workspace.board.notices.message = error.into();
            self.settings.global_shortcuts = false;
            self.global_shortcuts = None;
        }
        self.results();
        self.picked_save_path(event_loop);
        self.picked_export_path(event_loop);
        if self.workspace.board.file.discarded
            && let Err(error) = self.finish_close(event_loop)
        {
            self.workspace.board.notices.message = error.to_string().into();
        }
        self.redraw();
    }
    fn current_window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        event: WindowEvent,
    ) {
        if self.updates.switching_versions()
            && !matches!(
                &event,
                WindowEvent::RedrawRequested
                    | WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
            )
        {
            return;
        }
        if self.floating_event(id, &event) {
            return;
        }
        if self
            .window
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.window.id() == id)
        {
            let mut changed = false;
            if let Some(overlay) = &mut self.window.overlay {
                if matches!(event, WindowEvent::RedrawRequested) {
                    if let Err(error) = overlay.frame() {
                        self.workspace.board.notices.message = error.to_string().into();
                        overlay.exit = true;
                    }
                    if std::mem::take(&mut overlay.hint_dismissed) {
                        self.settings.over_hint = false;
                        self.workspace
                            .persist(moth_platform::boards::Request::Preferences(
                                self.settings
                                    .preferences()
                                    .into_iter()
                                    .map(|(k, v)| (k.to_owned(), v))
                                    .chain(self.shortcuts.registry.preferences())
                                    .collect(),
                            ));
                    }
                } else {
                    overlay.event(&event);
                }
                if overlay.applied != (overlay.on_top, overlay.click_through) {
                    changed = true;
                    self.window.applied_background = None;
                    if let Some(window) = &self.shell.window
                        && let Err(error) = moth_platform::Desktop.window_effects(
                            window,
                            true,
                            overlay.on_top,
                            overlay.click_through,
                        )
                    {
                        self.workspace.board.notices.message = error.into();
                        overlay.click_through = false;
                    } else {
                        overlay.applied = (overlay.on_top, overlay.click_through);
                        if let Err(error) = overlay.restack() {
                            self.workspace.board.notices.message = error.into();
                        }
                    }
                }
            }
            if let Some(overlay) = &self.window.overlay {
                let appearance = overlay.appearance;
                if appearance != self.workspace.board.appearance {
                    changed = true;
                    self.workspace.board.appearance = appearance;
                    self.remember_appearance();
                }
            }
            if self
                .window
                .overlay
                .as_ref()
                .is_some_and(|overlay| overlay.exit)
            {
                self.toggle_overlay(event_loop);
                changed = true;
            }
            if changed {
                self.redraw();
            }
            return;
        }
        let Some(window) = self.shell.window.clone() else {
            return;
        };
        if window.id() != id {
            return;
        }
        self.input.modifiers_event(&event);
        if let WindowEvent::Touch(touch) = &event
            && self.input.reject_touch(
                touch.id,
                touch.phase == winit::event::TouchPhase::Started,
                matches!(
                    touch.phase,
                    winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled
                ),
            )
        {
            return;
        }
        let egui_events_before = self
            .shell
            .egui
            .as_ref()
            .map_or(0, |state| state.egui_input().events.len());
        let mut repaint = false;
        if let Some(state) = &mut self.shell.egui {
            let response = state.on_window_event(&window, &event);
            if matches!(event, WindowEvent::ModifiersChanged(_)) {
                self.input.modifiers = state
                    .egui_input()
                    .events
                    .iter()
                    .rev()
                    .find_map(|event| match event {
                        egui::Event::ModifiersChanged(m) => Some(*m),
                        _ => None,
                    })
                    .unwrap_or_default();
            }
            repaint = response.repaint;
        }
        if matches!(event, WindowEvent::ModifiersChanged(_)) {
            self.refresh_move_snap();
        }
        self.input.adapter.wheel = self.settings.wheel;
        self.input.adapter.zoom_increment = self.settings.zoom_increment;
        if let Some(input) = self
            .input
            .event(&event, window.scale_factor(), self.shell.context())
        {
            self.pointer(input);
            repaint = true;
        }
        if repaint && !matches!(event, WindowEvent::RedrawRequested) {
            self.redraw_main();
        }
        match event {
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.frame(event_loop) {
                    tracing::error!(%e,"frame failed");
                    self.workspace.board.notices.message = e.to_string().into();
                    if self.window.overlay.is_some() {
                        self.toggle_overlay(event_loop);
                    }
                }
            }
            WindowEvent::Moved(position) => {
                if self.window_position_locked()
                    && !window.is_maximized()
                    && let Some(locked) = self.window.locked_position
                    && position != locked
                {
                    window.set_outer_position(locked);
                }
            }
            WindowEvent::Resized(size) => {
                if window.is_maximized() && !self.settings.lock_maximized {
                    self.window.locked_position = None;
                }
                if let Some(gpu) = &mut self.shell.gpu {
                    gpu.resize(size.width, size.height);
                }
                self.keep_restored(size);
                self.redraw();
            }
            WindowEvent::Occluded(false) | WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Some(gpu) = &mut self.shell.gpu {
                    gpu.resize(size.width, size.height);
                }
                self.redraw();
            }
            WindowEvent::CloseRequested => self.request_close(true),
            WindowEvent::Focused(true) => {
                if self.settings.disable_click_through_on_activate
                    && let Some(overlay) = &mut self.window.overlay
                {
                    overlay.click_through = false;
                    overlay.window.request_redraw();
                }
            }
            WindowEvent::Focused(false) => {
                if let (Some((kind, id)), Some(state)) =
                    (self.input.native_pressed, &mut self.shell.egui)
                {
                    pen_ui(
                        state.egui_input_mut(),
                        moth_platform::input::Pointer {
                            kind,
                            id,
                            position: [0.; 2],
                            pressure: 0.,
                            phase: Phase::Cancel,
                            pan: false,
                            button: 1,
                        },
                        egui::Modifiers::default(),
                        &mut self.input.native_pressed,
                    );
                }
                if self.workspace.board.refs.held.is_some() {
                    self.workspace.board.refs.close();
                }
                self.input.native_pressed = None;
                self.cancel_drag();
                self.input.gestures.cancel();
                self.input.modifiers = egui::Modifiers::NONE;
                self.input.super_key = false;
                self.input.pressed_keys.clear();
                self.input.held.clear();
                self.input.pan_time = None;
                self.input.pending_focus = None;
            }
            WindowEvent::DroppedFile(path) => {
                if moth_platform::input::CENTER_FIRST_FILE_DROP && !is_board_file(&path) {
                    let change = self.workspace.drop_without_position(
                        path,
                        self.image_format(),
                        &mut self.input.cursor,
                    );
                    self.tab_change(change);
                } else {
                    self.import(path);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let Some(key) = self.input.key(&event) else {
                    return;
                };
                if self.workspace.board.refs.active() && !self.workspace.confirm_close {
                    if event.state == ElementState::Released {
                        self.input.held.remove(&key);
                        if self.workspace.board.refs.held == Some(key) {
                            self.workspace.board.refs.close();
                        }
                    }
                    self.redraw();
                    return;
                }
                // A drawing session reads its own keys (Space, arrows, Esc) from egui.
                if self.workspace.board.session.is_some() {
                    self.redraw();
                    return;
                }
                let pressed = event.state == ElementState::Pressed;
                let blocked = self.canvas_keys_blocked();
                let action = self.input.key_action(
                    &self.shortcuts.registry,
                    key,
                    pressed,
                    event.repeat,
                    blocked,
                    self.dragging(),
                );
                if pressed && key == egui::Key::Escape && self.dragging() {
                    self.cancel_drag();
                    return;
                }
                if pressed && key == egui::Key::Escape {
                    let closing_surface = self.tools.blocked()
                        || self.tool != gesture::Tool::Select
                        || self.tools.pickers.open
                        || self.settings_window.open
                        || self.window.moving_window
                        || self.window.picking_window;
                    self.cancel_window_mode();
                    if !blocked
                        && !event.repeat
                        && !closing_surface
                        && self.action_enabled(bindings::Action::Deselect)
                    {
                        self.run_action(bindings::Action::Deselect, event_loop);
                        self.redraw();
                        return;
                    }
                    if !blocked {
                        self.tool = gesture::Tool::Select;
                        self.tools.pickers.open = false;
                        self.tools.edit.open = false;
                        self.tools.export.open = false;
                        self.tools.arrange.open = false;
                        self.settings_window.open = false;
                        self.redraw();
                    }
                }
                if pressed && !blocked && key == egui::Key::Escape && self.window.overlay.is_some()
                {
                    self.toggle_overlay(event_loop);
                    return;
                }
                if let Some(action) = action {
                    if self.settings.keyboard_pan_mode == 1 && action.pan_direction().is_some() {
                        self.redraw();
                        return;
                    }
                    if let Some(state) = &mut self.shell.egui {
                        state.egui_input_mut().events.truncate(egui_events_before);
                    }
                    if !(pressed && action == bindings::Action::Focus) {
                        if self.action_enabled(action) && self.settings.shortcut_feedback {
                            self.shortcuts.feedback(action, Instant::now());
                        }
                        self.run_action(action, event_loop);
                        if action == bindings::Action::QuickPreview
                            && self.workspace.board.refs.stage()
                        {
                            self.workspace.board.refs.held = Some(key);
                        }
                    }
                    self.redraw();
                }
            }
            _ => {}
        }
    }
}

/// The minimap as renderer items in board coordinates: an opaque panel, then a small
/// copy of every image (at most a few thousand, which covers the board's shape), placed
/// where the minimap shows it on screen.
fn minimap_items(
    scene: &Scene,
    layout: Option<(egui::Rect, egui::Rect, f32)>,
    camera: moth_scene::Camera,
) -> Vec<moth_scene::Item> {
    const MAX_THUMBNAILS: usize = 4000;
    let (Some((panel, map, opacity)), Some(bounds)) = (layout, scene.bounds()) else {
        return Vec::new();
    };
    let world = |p: egui::Pos2| camera.world([p.x, p.y]);
    let to_world = |rect: egui::Rect| {
        let (a, b) = (world(rect.min), world(rect.max));
        Rect {
            x: a[0],
            y: a[1],
            width: b[0] - a[0],
            height: b[1] - a[1],
        }
    };
    if opacity <= 0. {
        return Vec::new();
    }
    // The navigator's opacity preference reaches the renderer through the copies.
    let mut backdrop = moth_scene::Item::group(
        moth_scene::Group {
            title: String::new(),
            color: u32::from(moth_scene::GROUP_COLORS),
        },
        to_world(panel),
        Default::default(),
    );
    backdrop.transform.opacity = opacity;
    let mut items = vec![backdrop];
    let scale = egui::vec2(map.width() / bounds.width, map.height() / bounds.height);
    let mut sorted: Vec<_> = scene
        .items()
        .filter(|item| item.blob().is_some() || item.is_group())
        .take(MAX_THUMBNAILS)
        .collect();
    sorted.sort_by(|a, b| a.z.cmp(&b.z).then(a.id.cmp(&b.id)));
    groups::backdrops_first(scene, &mut sorted);
    for item in sorted {
        let screen = egui::Rect::from_min_size(
            map.min
                + egui::vec2(
                    (item.rect.x - bounds.x) * scale.x,
                    (item.rect.y - bounds.y) * scale.y,
                ),
            egui::vec2(item.rect.width * scale.x, item.rect.height * scale.y),
        );
        let rect = to_world(screen);
        if rect.valid() {
            let mut copy = item.clone();
            copy.rect = rect;
            copy.transform.opacity *= opacity;
            items.push(copy);
        }
    }
    items
}
/// Selection transforms share one definition so the menu and the keys cannot drift apart.
fn rotated(transform: Transform, quarters: f32) -> Transform {
    Transform {
        rotation: transform.rotation + quarters * std::f32::consts::FRAC_PI_2,
        ..transform
    }
}
/// Mirroring is a flag, not a sign, so repeated flips stay reversible.
fn mirrored(transform: Transform, axis: usize) -> Transform {
    let mut flip = transform.flip;
    flip[axis] = !flip[axis];
    Transform { flip, ..transform }
}
/// Double-clicking within a group focuses its combined bounds.
fn focus_selection(selection: &mut HashSet<Uuid>, id: Uuid) {
    if !selection.contains(&id) {
        *selection = HashSet::from([id]);
    }
}

/// One transform change per selected item, grouped into one undo step by the caller.
fn transform_selection(
    scene: &Scene,
    selection: &HashSet<Uuid>,
    change: impl Fn(Transform) -> Transform,
) -> Vec<Command> {
    let items: Vec<_> = selection
        .iter()
        .filter_map(|id| scene.get(*id))
        .filter(|item| !item.is_group())
        .collect();
    let mut bounds = egui::Rect::NOTHING;
    for item in &items {
        let envelope = item.rect.rotated_envelope(item.transform.rotation);
        bounds = bounds.union(egui::Rect::from_min_max(
            egui::pos2(envelope.lower()[0], envelope.lower()[1]),
            egui::pos2(envelope.upper()[0], envelope.upper()[1]),
        ));
    }
    let center = bounds.center();
    let mut commands = Vec::new();
    for item in items {
        let mut transform = change(item.transform);
        let delta = transform.rotation - item.transform.rotation;
        let mut offset = egui::vec2(
            item.rect.x + item.rect.width / 2. - center.x,
            item.rect.y + item.rect.height / 2. - center.y,
        );
        let (sin, cos) = delta.sin_cos();
        offset = egui::vec2(
            cos * offset.x - sin * offset.y,
            sin * offset.x + cos * offset.y,
        );
        for axis in 0..2 {
            if transform.flip[axis] != item.transform.flip[axis] {
                offset[axis] = -offset[axis];
                transform.rotation = -transform.rotation;
            }
        }
        let rect = Rect {
            x: center.x + offset.x - item.rect.width / 2.,
            y: center.y + offset.y - item.rect.height / 2.,
            ..item.rect
        };
        if !rect.valid() || !transform.valid() {
            return Vec::new();
        }
        commands.push(Command::SetRect { id: item.id, rect });
        commands.push(Command::SetTransform {
            id: item.id,
            transform,
        });
    }
    commands
}

fn pen_ui(
    input: &mut egui::RawInput,
    p: moth_platform::input::Pointer,
    modifiers: egui::Modifiers,
    pressed: &mut Option<(moth_platform::input::Kind, u64)>,
) {
    let owner = Some((p.kind, p.id));
    match p.phase {
        Phase::Down => *pressed = owner,
        Phase::Up | Phase::Cancel if *pressed != owner => {
            if p.phase == Phase::Cancel && pressed.is_none() {
                input.events.push(egui::Event::PointerGone);
            }
            return;
        }
        Phase::Up | Phase::Cancel => *pressed = None,
        Phase::Move if pressed.is_some() && *pressed != owner => return,
        _ => (),
    }
    // Release outside the window so cancellation cannot click a toolbar action.
    let pos = if p.phase == Phase::Cancel {
        egui::pos2(-1., -1.)
    } else {
        egui::pos2(p.position[0], p.position[1])
    };
    input.events.push(egui::Event::PointerMoved(pos));
    if matches!(p.phase, Phase::Down | Phase::Up | Phase::Cancel) {
        input.events.push(egui::Event::PointerButton {
            pos,
            // Pen side buttons arrive as secondary (context menu) and middle.
            button: match p.button {
                2 => egui::PointerButton::Secondary,
                3 => egui::PointerButton::Middle,
                _ => egui::PointerButton::Primary,
            },
            pressed: p.phase == Phase::Down,
            modifiers,
        });
    }
    if p.phase == Phase::Cancel {
        input.events.push(egui::Event::PointerGone);
    }
}

#[cfg(test)]
mod tests {
    proptest::proptest! {
        #[test]
        fn group_transforms_roundtrip_and_undo(x in -1000f32..1000., y in -1000f32..1000.) {
            let mut scene = Scene::default();
            let a = Item::text("a", Rect { x, y, width: 20., height: 10. }, None);
            let b = Item::text("b", Rect { x: x + 100., y, width: 20., height: 10. }, Some(&a.z));
            for item in [&a, &b] { scene.apply(Command::Insert(item.clone())).unwrap(); }
            let selected = HashSet::from([a.id, b.id]);
            for change in [
                (|t| rotated(t, 1.)) as fn(Transform) -> Transform,
                |t| mirrored(t, 0),
                |t| mirrored(t, 1),
            ] {
                let commands = transform_selection(&scene, &selected, change);
                let mut inverse = Vec::new();
                for command in commands { inverse.push(scene.apply(command).unwrap()); }
                let payload = moth_format::board::snapshot(&scene).unwrap();
                let mut bytes = Vec::new();
                moth_format::board::initialize(&mut bytes).unwrap();
                let offset = bytes.len() as u64;
                moth_format::board::append(&mut bytes, offset, 3, &payload).unwrap();
                let loaded = moth_format::board::read(&mut std::io::Cursor::new(bytes)).unwrap();
                for item in scene.items() { proptest::prop_assert_eq!(loaded.scene.get(item.id), Some(item)); }
                for command in inverse.into_iter().rev() { scene.apply(command).unwrap(); }
                proptest::prop_assert_eq!(scene.get(a.id), Some(&a));
                proptest::prop_assert_eq!(scene.get(b.id), Some(&b));
            }
        }
    }
    #[test]
    fn rotation_and_flip_move_the_group_around_its_center() {
        let mut scene = Scene::default();
        let a = Item::text(
            "a",
            Rect {
                x: 0.,
                y: 0.,
                width: 20.,
                height: 10.,
            },
            None,
        );
        let b = Item::text("b", Rect { x: 100., ..a.rect }, Some(&a.z));
        for item in [&a, &b] {
            scene.apply(Command::Insert(item.clone())).unwrap();
        }
        let selected = HashSet::from([a.id, b.id]);
        for command in transform_selection(&scene, &selected, |t| rotated(t, 1.)) {
            scene.apply(command).unwrap();
        }
        let first = scene.get(a.id).unwrap();
        assert!((first.rect.x - 50.).abs() < 0.001);
        assert!((first.rect.y + 50.).abs() < 0.001);
        for command in transform_selection(&scene, &selected, |t| mirrored(t, 1)) {
            scene.apply(command).unwrap();
        }
        assert!((scene.get(a.id).unwrap().rect.y - 50.).abs() < 0.001);
    }
    #[test]
    fn double_click_preserves_selected_group_but_focuses_an_unselected_image() {
        let ids = [
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        ];
        let mut selection = HashSet::from(ids);
        focus_selection(&mut selection, ids[2]);
        assert_eq!(selection, HashSet::from(ids));
        let outside = Uuid::now_v7();
        focus_selection(&mut selection, outside);
        assert_eq!(selection, HashSet::from([outside]));
    }
    #[test]
    fn resetting_geometry_keeps_image_appearance() {
        let transform = Transform {
            rotation: 1.,
            content_scale: 2.,
            opacity: 0.3,
            grayscale: true,
            ..Transform::default()
        };
        assert_eq!(
            transform.reset_geometry(),
            Transform {
                opacity: 0.3,
                grayscale: true,
                ..Transform::default()
            }
        );
    }
    use super::*;
    #[test]
    fn pen_side_buttons_reach_egui_as_secondary_and_middle() {
        for (button, expected) in [
            (1, egui::PointerButton::Primary),
            (2, egui::PointerButton::Secondary),
            (3, egui::PointerButton::Middle),
        ] {
            let mut raw = egui::RawInput::default();
            let p = moth_platform::input::Pointer {
                id: 5,
                kind: moth_platform::input::Kind::Pen,
                position: [10., 10.],
                pressure: 0.,
                phase: Phase::Down,
                pan: false,
                button,
            };
            pen_ui(&mut raw, p, egui::Modifiers::default(), &mut None);
            assert!(raw.events.iter().any(|e| matches!(
                e,
                egui::Event::PointerButton { button, pressed: true, .. } if *button == expected
            )));
        }
    }
    #[test]
    fn pen_hover_cancellation_does_not_release_another_pointer() {
        let p = moth_platform::input::Pointer {
            id: 42,
            kind: moth_platform::input::Kind::Pen,
            position: [10., 10.],
            pressure: 0.,
            phase: Phase::Cancel,
            pan: false,
            button: 1,
        };
        let mut raw = egui::RawInput::default();
        pen_ui(&mut raw, p, egui::Modifiers::default(), &mut None);
        assert!(
            !raw.events
                .iter()
                .any(|e| matches!(e, egui::Event::PointerButton { .. }))
        );
    }
    #[test]
    fn pen_release_clicks_but_cancellation_cannot_activate_a_button() {
        for (phases, expected) in [
            (vec![Phase::Up], true),
            (vec![Phase::Cancel], false),
            (vec![Phase::Up, Phase::Cancel], true),
        ] {
            let ctx = egui::Context::default();
            moth_ui::theme(&ctx, &moth_ui::Tokens::DARK);
            let raw = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(300., 200.),
                )),
                ..Default::default()
            };
            let mut rect = egui::Rect::NOTHING;
            ctx.run_ui(raw(), |ui| {
                rect = ui.button("Test").rect;
            })
            .textures_delta
            .clear();
            let p = moth_platform::input::Pointer {
                id: 42,
                kind: moth_platform::input::Kind::Pen,
                position: [rect.center().x, rect.center().y],
                pressure: 0.5,
                phase: Phase::Down,
                pan: false,
                button: 1,
            };
            let mut pressed = None;
            let mut down = raw();
            pen_ui(&mut down, p, egui::Modifiers::default(), &mut pressed);
            ctx.run_ui(down, |ui| {
                let _ = ui.button("Test");
            })
            .textures_delta
            .clear();
            let mut end = raw();
            for phase in &phases {
                pen_ui(
                    &mut end,
                    moth_platform::input::Pointer { phase: *phase, ..p },
                    egui::Modifiers::default(),
                    &mut pressed,
                );
            }
            let mut clicked = false;
            ctx.run_ui(end, |ui| {
                clicked = ui.button("Test").clicked();
            })
            .textures_delta
            .clear();
            assert_eq!(clicked, expected, "{phases:?}");
            assert!(!ctx.input(|input| input.pointer.primary_down()));
        }
    }
}
/// Whether a path names a board (opened) rather than an image (added).
fn is_board_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["moth", "bee", "pur"]
            .iter()
            .any(|b| e.eq_ignore_ascii_case(b))
    })
}
/// Command-line files: the first board, then the images (added to it), then the other
/// boards (each in its own tab). Without a board, everything is an image to add.
fn startup_order(
    paths: Vec<std::path::PathBuf>,
) -> (Option<std::path::PathBuf>, Vec<std::path::PathBuf>) {
    let (mut boards, images): (Vec<_>, Vec<_>) =
        paths.into_iter().partition(|path| is_board_file(path));
    if boards.is_empty() {
        return (None, images);
    }
    let first = boards.remove(0);
    (Some(first), images.into_iter().chain(boards).collect())
}
#[cfg(test)]
mod startup_tests {
    use super::*;
    #[test]
    fn command_line_opens_the_first_board_then_adds_images_then_other_boards() {
        let paths = ["a.png", "one.MOTH", "b.jpg", "two.pur"]
            .map(std::path::PathBuf::from)
            .to_vec();
        let (first, rest) = startup_order(paths);
        assert_eq!(first, Some("one.MOTH".into()));
        assert_eq!(
            rest,
            ["a.png", "b.jpg", "two.pur"]
                .map(std::path::PathBuf::from)
                .to_vec()
        );
        let (first, rest) = startup_order(vec!["x.webp".into()]);
        assert_eq!(first, None);
        assert_eq!(rest, vec![std::path::PathBuf::from("x.webp")]);
    }
}
