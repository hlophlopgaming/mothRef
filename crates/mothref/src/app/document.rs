// SPDX-License-Identifier: GPL-3.0-or-later
//! A tab owns its journal and workers; switching tabs never swaps persistence identities.
use super::*;
pub(super) const MAX_TABS: usize = 4;
/// Per-tab camera and viewport state, independent of scene and journal identity.
#[derive(Clone, Copy)]
pub(super) struct View {
    pub compact: bool,
    pub camera: Camera,
    pub focus_return: Option<(Uuid, Camera)>,
    pub needs_fit: bool,
    pub viewport: egui::Rect,
    pub safe_area: egui::Rect,
    pub selection_bar_height: f32,
    pub selection_bar_visible: bool,
}
impl Default for View {
    fn default() -> Self {
        Self {
            compact: false,
            camera: Camera::default(),
            focus_return: None,
            needs_fit: false,
            viewport: egui::Rect::NOTHING,
            safe_area: egui::Rect::NOTHING,
            selection_bar_height: 0.,
            selection_bar_visible: false,
        }
    }
}
impl View {
    pub(super) fn fit(&mut self, scene: &Scene) {
        self.fit_bounds(scene.bounds());
    }
    pub(super) fn fit_selection(&mut self, scene: &Scene, selection: &HashSet<Uuid>) {
        let bounds = arrange::visible_bounds(selection.iter().filter_map(|id| scene.get(*id)));
        let visible = self.selection_bar_visible;
        self.selection_bar_visible = !selection.is_empty();
        self.fit_bounds(bounds.or_else(|| scene.bounds()));
        self.selection_bar_visible = visible;
    }
    pub(super) fn frame_area(&self) -> egui::Rect {
        let mut area = if self.safe_area.is_positive() {
            self.safe_area
        } else {
            self.viewport
        };
        if self.selection_bar_visible {
            area.min.y += self.selection_bar_height;
        }
        area
    }
    pub(super) fn fit_bounds(&mut self, bounds: Option<Rect>) {
        self.needs_fit = true;
        let area = self.frame_area();
        if !area.is_finite() || !area.is_positive() {
            return;
        }
        if let Some(bounds) = bounds {
            self.camera.zoom = (area.width() / bounds.width)
                .min(area.height() / bounds.height)
                .clamp(0.01, 64.);
            self.camera.origin = [
                bounds.x + bounds.width / 2. - area.center().x / self.camera.zoom,
                bounds.y + bounds.height / 2. - area.center().y / self.camera.zoom,
            ];
        }
        self.needs_fit = false;
    }
}
pub(super) struct Document {
    pub(super) view: View,
    pub(super) refs: references::State,
    pub(super) gif: super::gif::Player,
    pub(super) appearance: super::window_mode::Appearance,
    pub(super) motion: super::item_motion::Items,
    ui_id: Uuid,
    storage: Arc<moth_platform::DesktopStorage>,
    decode: moth_io::DecodePool,
    clipboard: moth_platform::ClipboardWorker,
    pub(super) scene: Scene,
    pub(super) image_count: usize,
    /// Gamut cards, so the status counts notes without them.
    pub(super) gamut_count: usize,
    pub(super) stroke_count: usize,
    boards: moth_platform::boards::Worker,
    pub(super) locked: bool,
    pub(super) grayscale: bool,
    pub(super) selection: HashSet<Uuid>,
    /// The group the user stepped into: clicks select its members instead of the group.
    pub(super) entered: Option<Uuid>,
    /// The drawing session on this board, from setup to summary.
    pub(super) session: Option<super::session_ui::State>,
    pub(super) sources: HashMap<BlobId, Handle>,
    pub(super) intake: Intake,
    pub(super) notices: Notices,
    pub(super) file: FileState,
    pub(super) group_edits: GroupEdits,
}
/// Images coming into the board: decoding, pasting, opening and the
/// full-resolution preload.
#[derive(Default)]
pub(super) struct Intake {
    pub(super) in_flight: usize,
    /// Ink stays visible between release and the durable journal acknowledgement.
    pub(super) pending_ink: std::collections::VecDeque<Item>,
    /// Fit this layout only after its journal batch is acknowledged.
    pub(super) layout_fit: Option<HashSet<Uuid>>,
    pub(super) loading: bool,
    /// Only a fresh native open may be cancelled without a save prompt.
    pub(super) open_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub(super) loading_bounds: Option<Rect>,
    pub(super) pasting: usize,
    /// Board state of the last whole-board bake offer, so unchanged boards offer nothing.
    pub(super) board_bake: Option<(usize, moth_io::BakeMode, bool)>,
    /// Originals offered to the full-resolution preload; `None` until the first offer.
    pub(super) preload_offered: Option<usize>,
    /// The board exceeded the video memory limit: the rest loads on demand.
    pub(super) preload_overflow: bool,
    /// The initial preload finished; later additions load without covering the board.
    pub(super) preload_ready: bool,
    pub(super) pending: HashMap<Handle, Pending>,
    pub(super) failed: HashSet<Handle>,
    pub(super) waiting: Vec<Handle>,
    /// Added files waiting for the clipboard worker to reduce them (Settings › Adding).
    pub(super) reducing: std::collections::VecDeque<std::path::PathBuf>,
    pub(super) burst: super::intake::Burst,
}
/// Messages and prompts waiting for the user.
#[derive(Default)]
pub(super) struct Notices {
    pub(super) message: moth_ui::Message,
    pub(super) export_message: Option<moth_ui::Message>,
    /// A short notice above the bottom toolbar, for things that did not happen.
    /// `true` when it reports success (a check), `false` for a problem (a cross).
    pub(super) flash: Option<(moth_ui::Message, bool, Instant)>,
    /// The coordinate picker's last answer, shown in the Image pickers panel.
    pub(super) pixel_info: Option<moth_platform::export::PixelInfo>,
    /// The last measured color gamut, shown in the Color gamut panel.
    pub(super) gamut: Option<moth_scene::Gamut>,
    /// A board that could not open because another MothRef process holds it,
    /// with the path to show in the dialog.
    pub(super) board_busy: Option<String>,
    pub(super) conversion_prompt: bool,
}
/// Where the board lives on disk and where saving, closing and conversion stand.
#[derive(Default)]
pub(super) struct FileState {
    pub(super) path: String,
    pub(super) conversion: Option<(std::path::PathBuf, usize)>,
    pub(super) restoring: Option<std::path::PathBuf>,
    /// Keep the old journal until the saved file has successfully reopened.
    pub(super) restart_journal: Option<std::path::PathBuf>,
    pub(super) backup_origin: Option<std::path::PathBuf>,
    pub(super) dirty: bool,
    pub(super) close_after_save: bool,
    pub(super) exporting: bool,
    /// When the board last went from saved to unsaved, for the autosave timer.
    pub(super) dirty_since: Option<Instant>,
    /// The save under way is a timed one: it finishes without a message.
    pub(super) autosaving: bool,
    /// Transient worker progress, also set while the save waits in the queue.
    pub(super) saving: Option<moth_platform::boards::SaveProgress>,
    pub(super) discarding: bool,
    pub(super) discarded: bool,
}
/// Group titles and colors chosen but not journaled yet, shown at once.
#[derive(Default)]
pub(super) struct GroupEdits {
    pub(super) first: Option<Uuid>,
    pub(super) solo: Option<(Uuid, Camera, bool)>,
    /// Group whose title is being typed, with the draft; shown once the group exists.
    pub(super) renaming: Option<(Uuid, String)>,
    /// Titles and colors already chosen but not yet journaled, shown at once so a slow
    /// disk never makes a rename look ignored.
    pub(super) pending_styles: HashMap<Uuid, moth_scene::Group>,
    /// Frame of a group whose insert is still being journaled, for its title field.
    pub(super) pending_group: Option<(Uuid, Rect)>,
}
/// The window's board takes confirmed changes through the shared rules, keeping its
/// item counts and motion in step with them.
impl super::confirmed::Board for Document {
    fn scene(&self) -> &Scene {
        &self.scene
    }
    fn apply(&mut self, command: Command) -> Result<(), moth_scene::SceneError> {
        self.apply_visual(command).map(|_| ())
    }
    fn replace(&mut self, scene: Scene) {
        self.replace_scene(scene);
    }
    fn sources(&mut self) -> &mut HashMap<BlobId, Handle> {
        &mut self.sources
    }
    fn set_dirty(&mut self, dirty: bool) {
        self.file.dirty = dirty;
    }
}

impl Document {
    pub(super) fn show_session(
        &mut self,
        ui: &mut egui::Ui,
        plans: &[session_ui::Plan],
        intents: &mut Vec<Intent>,
    ) {
        let group = selection::single_group(&self.scene, &self.selection).or(self.entered);
        let events = session_ui::show(
            ui,
            &mut self.session,
            &session_ui::Board {
                scene: &self.scene,
                selection: &self.selection,
                group,
                plans,
            },
        );
        intents.extend(events.into_iter().map(Intent::Session));
    }

    /// Shows the last of the scene's refusals, if any.
    pub(super) fn notify_errors(&mut self, errors: Vec<moth_scene::SceneError>) {
        if let Some(error) = errors.last() {
            self.notices.message = error.to_string().into();
        }
    }
    /// Opening a scene recounts once; normal edits maintain the count incrementally.
    /// Every image joins the player's probe queue, so GIFs on a reopened board
    /// start playing without being added again.
    pub(super) fn replace_scene(&mut self, scene: Scene) {
        self.refs = Default::default();
        self.image_count = scene.items().filter(|item| item.blob().is_some()).count();
        self.gamut_count = scene.items().filter(|item| item.gamut().is_some()).count();
        self.stroke_count = scene.items().filter(|item| item.stroke().is_some()).count();
        for item in scene.items().filter(|item| item.blob().is_some()) {
            self.gif.inserted(item.id);
        }
        self.scene = scene;
    }
    /// Called only for commands acknowledged by the journal worker.
    pub(super) fn apply_visual(
        &mut self,
        command: Command,
    ) -> Result<Command, moth_scene::SceneError> {
        let id = match &command {
            Command::Insert(item) => Some(item.id),
            Command::Remove(id) | Command::SetRect { id, .. } => Some(*id),
            _ => None,
        };
        let delta = |matches: fn(&Item) -> bool| match &command {
            Command::Insert(item) if matches(item) => 1,
            Command::Remove(id) if self.scene.get(*id).is_some_and(matches) => -1,
            _ => 0,
        };
        let image_delta = delta(|item| item.blob().is_some());
        let gamut_delta = delta(|item| item.gamut().is_some());
        let stroke_delta = delta(|item| item.stroke().is_some());
        let now = Instant::now();
        let before = id.and_then(|id| {
            self.motion
                .get(id, now)
                .or_else(|| self.scene.get(id).cloned())
        });
        let inverse = self.scene.apply(command)?;
        self.refs.hits = None;
        if image_delta > 0
            && !self.intake.loading
            && let Some(id) = id
        {
            self.gif.inserted(id);
        }
        self.image_count = self.image_count.saturating_add_signed(image_delta);
        self.gamut_count = self.gamut_count.saturating_add_signed(gamut_delta);
        self.stroke_count = self.stroke_count.saturating_add_signed(stroke_delta);
        if let Some(id) = id {
            self.motion.record(before, self.scene.get(id).cloned(), now);
        }
        Ok(inverse)
    }
    /// A group's title and color as the user last chose them, journaled or not.
    pub(super) fn group_style(&self, id: Uuid) -> Option<moth_scene::Group> {
        self.group_edits
            .pending_styles
            .get(&id)
            .cloned()
            .or_else(|| {
                self.scene
                    .get(id)
                    .and_then(|item| item.group_style())
                    .cloned()
                    .or_else(|| {
                        self.group_edits
                            .pending_group
                            .filter(|(group, _)| *group == id)
                            .map(|_| moth_scene::Group::default())
                    })
            })
    }
    /// Keeps group view state valid after an edit: a selected group carries its members,
    /// and a removed group can no longer be entered or renamed.
    pub(super) fn settle_groups(&mut self) {
        super::selection::with_members(&self.scene, &mut self.selection, None);
        if self.entered.is_some_and(|id| self.scene.get(id).is_none()) {
            self.entered = None;
        }
        if self
            .group_edits
            .solo
            .is_some_and(|(id, _, _)| self.scene.get(id).is_none())
        {
            self.leave_solo();
        }
        let scene = &self.scene;
        self.group_edits.pending_styles.retain(|id, style| {
            scene
                .get(*id)
                .and_then(|item| item.group_style())
                .is_none_or(|current| current != style)
        });
        if self
            .group_edits
            .pending_group
            .is_some_and(|(id, _)| self.scene.get(id).is_some())
        {
            self.group_edits.pending_group = None;
        }
        if self.intake.in_flight == 0 {
            // Nothing is on its way any more: whatever did not arrive failed.
            self.group_edits.pending_styles.clear();
            self.group_edits.pending_group = None;
        }
        if self.intake.in_flight == 0
            && self
                .group_edits
                .renaming
                .as_ref()
                .is_some_and(|(id, _)| self.scene.get(*id).is_none())
        {
            self.group_edits.renaming = None;
        }
    }
    pub(super) fn boards(&self) -> &moth_platform::boards::Worker {
        &self.boards
    }

    pub(super) fn clipboard(&self) -> &moth_platform::ClipboardWorker {
        &self.clipboard
    }

    pub(super) fn decode(&self) -> &moth_io::DecodePool {
        &self.decode
    }

    pub(super) fn storage(&self) -> &Arc<moth_platform::DesktopStorage> {
        &self.storage
    }

    pub(super) fn ui_id(&self) -> Uuid {
        self.ui_id
    }

    pub(super) fn leave_solo(&mut self) {
        if let Some((id, camera, view)) = self.group_edits.solo.take() {
            self.view.camera = camera;
            self.appearance.view = view;
            self.entered = self.scene.get(id).and_then(|i| i.parent);
            self.selection.clear();
            if self.scene.get(id).is_some() {
                self.selection.insert(id);
                self.selection.extend(self.scene.descendants(id));
            }
        }
    }

    pub(super) fn arrange_targets(&self) -> impl Iterator<Item = &Item> {
        let all = self.selection.is_empty();
        let board = all.then(|| self.scene.items()).into_iter().flatten();
        let selected = self.selection.iter().filter_map(|id| self.scene.get(*id));
        board.chain(selected).filter(move |item| {
            self.in_solo_scope(item)
                && arrange::layout_unit(&self.scene, item, |id| all || self.selection.contains(&id))
        })
    }

    pub(super) fn in_solo_scope(&self, item: &Item) -> bool {
        self.group_edits.solo.is_none_or(|(group, _, _)| {
            item.id == group || self.scene.ancestors(item.id).any(|p| p == group)
        })
    }

    pub(super) fn presented(&self, item: &Item) -> bool {
        self.in_solo_scope(item) && self.appearance.presents(self.view.compact, item)
    }
    pub(super) fn visible(&self, library: bool) -> Vec<&Item> {
        let p = self
            .view
            .camera
            .world([self.view.viewport.min.x, self.view.viewport.min.y]);
        self.scene.query(Rect {
            x: p[0],
            y: p[1],
            width: if library {
                0.
            } else {
                self.view.viewport.width() / self.view.camera.zoom
            },
            height: self.view.viewport.height() / self.view.camera.zoom,
        })
    }
    /// Queues the board's originals for background tile baking when they or the bake
    /// preference change; the pool ignores it unless whole-board baking is selected.
    pub(super) fn offer_board_bakes(&mut self, format: moth_io::ImageFormat) {
        let cache = self.decode.cache();
        let state = (self.sources.len(), cache.bake_mode(), cache.bakes());
        if self.intake.board_bake == Some(state) {
            return;
        }
        self.intake.board_bake = Some(state);
        self.decode.offer_board(
            format,
            self.scene
                .items()
                .filter(|item| item.pdf_index().is_none())
                .filter_map(|item| {
                    let hash = item.blob()?;
                    self.sources.get(&hash).map(|&handle| (handle, hash))
                }),
        );
    }
    /// Offers the board's originals to the full-resolution preload whenever new ones
    /// arrive; already offered images are skipped by the pool.
    pub(super) fn offer_preload(&mut self, format: moth_io::ImageFormat) {
        if self.intake.preload_overflow || self.intake.preload_offered == Some(self.sources.len()) {
            return;
        }
        self.intake.preload_offered = Some(self.sources.len());
        if let Err(error) = self.decode.preload(
            format,
            self.scene
                .items()
                .filter(|item| item.pdf_index().is_none())
                .filter_map(|item| {
                    let hash = item.blob()?;
                    self.sources.get(&hash).map(|&handle| (handle, hash))
                }),
        ) {
            self.notices.message = error.to_string().into();
        }
    }
    /// Whether a full-resolution preload was offered since the last reset.
    pub(super) fn preload_started(&self) -> bool {
        self.intake.preload_offered.is_some()
    }
    /// Starts preloading from scratch after video memory was cleared or the mode changed.
    pub(super) fn reset_preload(&mut self) {
        self.intake.preload_offered = None;
        self.intake.preload_overflow = false;
        self.intake.preload_ready = false;
        self.decode.restart_preload();
    }
    /// Marks the initial preload done once the board finished loading and every
    /// offered image was prepared.
    pub(super) fn settle_preload(&mut self) {
        if !self.intake.loading
            && self.intake.preload_offered.is_some()
            && !self.preload_progress().active()
            && self.decode.preloaded().is_empty()
        {
            self.intake.preload_ready = true;
        }
    }
    /// Stops preloading because the next image would exceed the video memory limit.
    pub(super) fn overflow_preload(&mut self) {
        self.intake.preload_overflow = true;
        self.intake.preload_ready = true;
        self.decode.cancel_preload();
        self.notices.message = moth_ui::Text::PreloadOverflow.into();
    }
    /// Images of the current preload pass prepared so far.
    pub(super) fn preload_progress(&self) -> moth_io::PreloadProgress {
        self.decode.preload_progress()
    }
    /// The next prepared image, if any.
    pub(super) fn next_preloaded(&self) -> Option<moth_io::Decoded> {
        self.decode.preloaded().try_recv().ok()
    }
    /// Images of this board waiting for a background tile bake.
    pub(super) fn bake_pending(&self) -> usize {
        self.decode.bake_pending()
    }
    pub(super) fn request_images(
        &self,
        registry: &mut moth_render::Registry,
        visible: &[&Item],
        library: bool,
        pixels_per_point: f32,
        target: Camera,
        floating: &[(&Item, Camera, [f32; 2])],
    ) {
        if library && floating.is_empty() {
            self.decode.requests.schedule([]);
            registry.retain_tiles(&HashSet::new());
            return;
        }
        let stage = self.session.as_ref().filter(|s| s.covers_board());
        let (viewport, camera) = image_residency::request_view(
            self.view.viewport,
            self.view.camera,
            stage
                .map(|s| s.clip.unwrap_or(self.view.viewport))
                .or_else(|| self.refs.quick.map(|_| self.view.viewport)),
            target,
        );
        let mode = self.decode.cache().mode();
        registry.tile_detail = mode != moth_io::CacheMode::MemoryLowQuality;
        let screen = [viewport.max.x.max(1.), viewport.max.y.max(1.)];
        let clip = [
            viewport.min.x,
            viewport.min.y,
            viewport.max.x,
            viewport.max.y,
        ];
        let mut wanted_tiles = HashSet::new();
        let mut candidates =
            HashMap::<(BlobId, Option<moth_io::tiles::Tile>), (moth_io::Request, f32, f32)>::new();
        let mut scheduling = visible.to_vec();
        if !library
            && stage.is_none()
            && self.refs.quick.is_none()
            && (target.zoom != self.view.camera.zoom || target.origin != self.view.camera.origin)
        {
            let ids: HashSet<_> = visible.iter().map(|item| item.id).collect();
            let min = target.world([viewport.min.x, viewport.min.y]);
            scheduling.extend(
                self.scene
                    .query(Rect {
                        x: min[0],
                        y: min[1],
                        width: viewport.width() / target.zoom,
                        height: viewport.height() / target.zoom,
                    })
                    .into_iter()
                    .filter(|item| !ids.contains(&item.id)),
            );
        }
        registry.fit_tile_budget(
            &scheduling,
            [camera, target],
            screen,
            clip,
            pixels_per_point,
        );
        for item in &scheduling {
            let Some(blob) = item.render_key() else {
                continue;
            };
            let Some(&handle) = item.blob().and_then(|source| self.sources.get(&source)) else {
                continue;
            };
            if item.pdf_index().is_some() {
                wanted_tiles.insert(blob);
            }
            if self.intake.failed.contains(&handle) {
                continue;
            }
            let side = image_residency::preview_side(
                item.rect.width.max(item.rect.height) * target.zoom * pixels_per_point,
                registry.original_dimensions(blob),
                mode,
            );
            let envelope = item.rect.rotated_envelope(item.transform.rotation);
            let min = target.screen(envelope.lower());
            let max = target.screen(envelope.upper());
            let rect =
                egui::Rect::from_min_max(egui::pos2(min[0], min[1]), egui::pos2(max[0], max[1]));
            let area = rect.intersect(viewport).area().max(0.);
            let distance = rect.center().distance_sq(viewport.center());
            let request = moth_io::Request {
                pdf_page: item.pdf_index(),
                tile: None,
                handle,
                side,
                format: registry.image_format(),
                blob: Some(blob),
            };
            if !registry.resident(blob, side) {
                candidates
                    .entry((blob, None))
                    .and_modify(|entry| {
                        entry.0.side = entry.0.side.max(side);
                        entry.1 = entry.1.max(area);
                        entry.2 = entry.2.min(distance);
                    })
                    .or_insert((request, area, distance));
            }
            for camera in [camera, target] {
                for tile in registry.visible_tiles(item, camera, screen, clip, pixels_per_point) {
                    let key = tile.key(blob);
                    wanted_tiles.insert(key);
                    // Coarser tiles stay resident to stand in while this one loads.
                    for levels in 1..=moth_render::PARENT_LEVELS {
                        if let Some(parent) = tile.parent(levels) {
                            wanted_tiles.insert(parent.key(blob));
                        }
                    }
                    if camera.origin != target.origin
                        || camera.zoom != target.zoom
                        || registry.resident(key, moth_io::tiles::SIDE)
                    {
                        continue;
                    }
                    let Some([x, y, right, bottom]) =
                        registry.tile_screen_bounds(item, tile, target, screen)
                    else {
                        continue;
                    };
                    let rect =
                        egui::Rect::from_min_max(egui::pos2(x, y), egui::pos2(right, bottom));
                    let area = rect.intersect(viewport).area().max(0.);
                    let distance = rect.center().distance_sq(viewport.center());
                    candidates.entry((blob, Some(tile))).or_insert((
                        moth_io::Request {
                            tile: Some(tile),
                            side: moth_io::tiles::SIDE,
                            ..request
                        },
                        area,
                        distance,
                    ));
                }
            }
        }
        for &(item, camera, screen) in floating {
            let Some(blob) = item.render_key() else {
                continue;
            };
            let Some(&handle) = item.blob().and_then(|source| self.sources.get(&source)) else {
                continue;
            };
            if item.pdf_index().is_some() {
                wanted_tiles.insert(blob);
            }
            if self.intake.failed.contains(&handle) {
                continue;
            }
            let side = image_residency::preview_side(
                item.rect.width.max(item.rect.height) * camera.zoom,
                registry.original_dimensions(blob),
                mode,
            );
            let request = moth_io::Request {
                pdf_page: item.pdf_index(),
                tile: None,
                handle,
                side,
                format: registry.image_format(),
                blob: Some(blob),
            };
            if !registry.resident(blob, side) {
                candidates
                    .entry((blob, None))
                    .and_modify(|entry| {
                        entry.0.side = entry.0.side.max(side);
                        entry.1 = entry.1.max(screen[0] * screen[1]);
                        entry.2 = 0.;
                    })
                    .or_insert((request, screen[0] * screen[1], 0.));
            }
            for tile in
                registry.visible_tiles(item, camera, screen, [0., 0., screen[0], screen[1]], 1.)
            {
                let key = tile.key(blob);
                wanted_tiles.insert(key);
                for levels in 1..=moth_render::PARENT_LEVELS {
                    if let Some(parent) = tile.parent(levels) {
                        wanted_tiles.insert(parent.key(blob));
                    }
                }
                if !registry.resident(key, moth_io::tiles::SIDE) {
                    candidates.entry((blob, Some(tile))).or_insert((
                        moth_io::Request {
                            tile: Some(tile),
                            side: moth_io::tiles::SIDE,
                            ..request
                        },
                        screen[0] * screen[1],
                        0.,
                    ));
                }
            }
        }
        registry.retain_tiles(&wanted_tiles);
        let mut candidates: Vec<_> = candidates.into_values().collect();
        candidates.sort_by(image_residency::request_priority);
        self.decode
            .requests
            .schedule(candidates.into_iter().map(|entry| entry.0));
    }
    pub(super) fn cursor_point(&self, cursor: Option<[f32; 2]>, fallback: [f32; 2]) -> [f32; 2] {
        let point = cursor
            .filter(|p| {
                self.view.viewport.is_finite()
                    && self.view.viewport.contains(egui::pos2(p[0], p[1]))
            })
            .unwrap_or_else(|| {
                if self.view.viewport.is_finite() {
                    [self.view.viewport.center().x, self.view.viewport.center().y]
                } else {
                    fallback
                }
            });
        self.view.camera.world(point)
    }

    pub(super) fn new(wake: Arc<dyn Fn() + Send + Sync>, discover: bool) -> anyhow::Result<Self> {
        let storage = Arc::new(moth_platform::DesktopStorage::default());
        Self::with_storage(storage, wake, discover)
    }
    fn with_storage(
        storage: Arc<moth_platform::DesktopStorage>,
        wake: Arc<dyn Fn() + Send + Sync>,
        discover: bool,
    ) -> anyhow::Result<Self> {
        let pdf = moth_platform::pdf::Pool::new(storage.clone(), std::env::current_exe()?);
        let decode = moth_io::DecodePool::with_pdf(
            storage.clone(),
            wake.clone(),
            moth_io::LodCache::shared(),
            Some(Arc::new(move |request, cancel| {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                pdf.decode(request, Some(cancel))
            })),
        )?;
        let clipboard = moth_platform::ClipboardWorker::new(storage.clone(), wake.clone())?;
        let boards = if discover {
            moth_platform::boards::Worker::new(storage.clone(), wake)?
        } else {
            moth_platform::boards::Worker::new_tab(storage.clone(), wake)?
        };
        Ok(Self {
            view: View::default(),
            refs: Default::default(),
            gif: super::gif::Player::default(),
            appearance: super::window_mode::Appearance::default(),
            motion: super::item_motion::Items::default(),
            ui_id: Uuid::now_v7(),
            storage,
            decode,
            clipboard,
            scene: Scene::default(),
            image_count: 0,
            gamut_count: 0,
            stroke_count: 0,
            boards,
            locked: false,
            grayscale: false,
            selection: HashSet::new(),
            entered: None,
            session: None,
            sources: HashMap::new(),
            intake: Intake::default(),
            notices: Notices::default(),
            file: FileState::default(),
            group_edits: GroupEdits::default(),
        })
    }
    pub(super) fn fit(&mut self) {
        if let Some((id, _, _)) = self.group_edits.solo {
            self.view.fit_bounds(self.scene.get(id).map(|i| i.rect));
        } else if self.intake.loading_bounds.is_some() {
            self.view.fit_bounds(self.intake.loading_bounds);
        } else {
            self.view.fit(&self.scene);
        }
    }
    /// Files added and still to come in the current burst, while more than one file is
    /// being added.
    pub(super) fn import_progress(&self) -> Option<(usize, usize)> {
        let total = self.intake.burst.queued();
        let remaining = self.intake.waiting.len()
            + self.intake.reducing.len()
            + self.intake.pasting
            + self.intake.pending.len();
        (total > 1 && remaining > 0).then(|| (total.saturating_sub(remaining), total))
    }
    /// Snapshot the durable source without saving changes over the original.
    pub(super) fn restart_board(&self) -> std::io::Result<Option<moth_platform::update::Board>> {
        use moth_platform::update::Board;
        if self.file.dirty {
            return Ok(Some(Board::Journal(
                self.storage.journal_path()?.into_os_string(),
            )));
        }
        if !self.file.path.is_empty() {
            return Ok(Some(Board::Saved {
                path: self.file.path.clone().into(),
                journal: self.storage.journal_path()?.into_os_string(),
            }));
        }
        if !self.scene.is_empty() {
            return Ok(Some(Board::Journal(
                self.storage.journal_path()?.into_os_string(),
            )));
        }
        Ok(None)
    }

    pub(super) fn cancelling_open(&self) -> bool {
        self.intake
            .open_cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }
    pub(super) fn idle(&self) -> bool {
        self.intake.in_flight == 0 && self.intake_clear()
    }

    /// Another stroke may start while only previous strokes await the journal.
    pub(super) fn accepts_ink(&self) -> bool {
        !self.intake.loading
            && self.intake.in_flight == self.intake.pending_ink.len()
            && self.intake_clear()
    }

    fn intake_clear(&self) -> bool {
        self.intake.pasting == 0
            && self.intake.pending.is_empty()
            && self.intake.waiting.is_empty()
            && self.intake.reducing.is_empty()
            && !self.file.discarding
    }
    pub(super) fn title(&self) -> &str {
        let path = if self.file.path.is_empty() {
            self.file
                .conversion
                .as_ref()
                .map(|(path, _)| path.as_path())
                .or(self.file.backup_origin.as_deref())
                .unwrap_or(std::path::Path::new(&self.file.path))
        } else {
            std::path::Path::new(&self.file.path)
        };
        path.file_stem()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(moth_ui::text(moth_ui::Text::Untitled))
    }
    /// Enqueue a journaled save; the caller resolves the path first.
    pub(super) fn save(&mut self) {
        if self.intake.loading || self.file.saving.is_some() {
            self.notices.message = moth_ui::Text::StorageBusy.into();
            return;
        }
        match self
            .boards
            .requests
            .try_send(moth_platform::boards::Request::Save(
                std::path::PathBuf::from(&self.file.path),
            )) {
            Ok(()) => {
                self.intake.in_flight += 1;
                self.file.saving = Some(moth_platform::boards::SaveProgress::Preparing);
            }
            Err(_) => self.notices.message = moth_ui::Text::StorageBusy.into(),
        }
    }
    /// Saves on the autosave timer once the board has been unsaved for `interval`,
    /// and returns when it next needs a look. Only a board with its own `.moth`
    /// file is saved: a new board has no destination yet, and a converted
    /// `.bee` / `.pur` board waits for the user's choice of file.
    pub(super) fn autosave(&mut self, interval: Duration, now: Instant) -> Option<Instant> {
        if !self.file.dirty {
            self.file.dirty_since = None;
            return None;
        }
        let due = *self.file.dirty_since.get_or_insert(now) + interval;
        let own_file = std::path::Path::new(&self.file.path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("moth"));
        if !own_file
            || self.file.conversion.is_some()
            || self.file.close_after_save
            || self.session.is_some()
        {
            return None;
        }
        if now < due || self.intake.loading || !self.idle() {
            return Some(due.max(now));
        }
        match self
            .boards
            .requests
            .try_send(moth_platform::boards::Request::Autosave(
                std::path::PathBuf::from(&self.file.path),
            )) {
            Ok(()) => {
                self.intake.in_flight += 1;
                self.file.autosaving = true;
                self.file.saving = Some(moth_platform::boards::SaveProgress::Preparing);
                self.file.dirty_since = None;
                None
            }
            // The storage queue is full: try again shortly.
            Err(_) => Some(now + interval.min(Duration::from_secs(5))),
        }
    }
    /// Begin discarding staged originals and the journal; guarded by in-flight
    /// work so a close never loses journaled but unsaved edits.
    pub(super) fn discard(&mut self) {
        if self.intake.in_flight > 0
            || self.intake.pasting > 0
            || !self.intake.pending.is_empty()
            || !self.intake.waiting.is_empty()
        {
            self.notices.message = moth_ui::Text::StorageBusy.into();
            return;
        }
        if !self.file.discarding {
            match self
                .clipboard
                .requests
                .try_send(moth_platform::ClipboardRequest::Discard)
            {
                Ok(()) => self.file.discarding = true,
                Err(_) => self.notices.message = moth_ui::Text::ClipboardBusy.into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn arrange_panel_limits_counts_to_selection_and_routes_clicks() {
        use super::super::{bindings, gesture, settings::Settings, tools::Tools};
        let root = std::env::temp_dir().join(format!("mothref-arrange-{}", Uuid::now_v7()));
        let mut board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        for n in 0..5 {
            let item = Item::text(
                "ref",
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 100.,
                    height: 100.,
                },
                board.scene.top(),
            );
            if n < 2 {
                board.selection.insert(item.id);
            }
            board.scene.apply(Command::Insert(item)).unwrap();
        }
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::DARK);
        let mut tools = Tools::default();
        tools.arrange.open = true;
        tools.arrange.layout_counts = [5, 4];
        let mut settings = Settings::default();
        let enabled = vec![true; bindings::ACTIONS.len()];
        let registry = bindings::Registry::default();
        let mut intents = Vec::new();
        let mut frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(390., 540.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    intents.extend(tools.show(
                        ui,
                        &board,
                        &mut settings,
                        &mut gesture::Tool::default(),
                        &enabled,
                        &registry,
                    ));
                },
            );
            output.textures_delta.clear();
            output.shapes.into_iter().find_map(|s| match s.shape {
                egui::Shape::Text(t)
                    if t.galley.text() == moth_ui::text(moth_ui::Text::Vertical) =>
                {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        frame(vec![]);
        frame(vec![]);
        let pos = frame(vec![]).unwrap();
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(tools.arrange.layout_counts, [2, 2]);
        assert!(
            intents
                .iter()
                .any(|i| matches!(i, Intent::Action(bindings::Action::Vertical)))
        );
        board.boards.finish().unwrap();
        if root.exists() {
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn settings_columns_stack_their_controls_after_resize() {
        use super::super::settings::{Settings, SettingsWindow};
        let root = std::env::temp_dir().join(format!("mothref-settings-{}", Uuid::now_v7()));
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let mut window = SettingsWindow::default();
        window.open = true;
        let mut settings = Settings::default();
        let mut diagnostics = super::super::settings::Diagnostics::default();
        let enabled = vec![true; super::super::bindings::ACTIONS.len()];
        for (size, narrow) in [
            (egui::vec2(1440., 900.), false),
            (egui::vec2(900., 600.), false),
            (egui::vec2(480., 800.), true),
            (egui::vec2(1440., 900.), false),
        ] {
            for frame in 0..3 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ui| {
                        window.show(ui, &mut settings, &mut diagnostics, &board, "", &enabled);
                    },
                );
                output.textures_delta.clear();
                // egui measures a newly opened window before painting its labels.
                if frame == 0 {
                    continue;
                }
                let find_label = |label| {
                    output.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) if t.galley.text() == moth_ui::text(label) => {
                            Some(t.pos)
                        }
                        _ => None,
                    })
                };
                let position = |label| {
                    find_label(label).unwrap_or_else(|| {
                        panic!("settings label {label:?} is missing at {size:?}, frame {frame}")
                    })
                };
                let general = position(moth_ui::Text::GeneralSettings);
                let language = position(moth_ui::Text::Language);
                if narrow {
                    assert!(find_label(moth_ui::Text::AppearanceSettings).is_none());
                    assert!(language.y > general.y);
                } else {
                    let appearance = position(moth_ui::Text::AppearanceSettings);
                    assert!((general.x - appearance.x).abs() < 1.);
                    assert!(appearance.y > general.y);
                }
                let reset = position(moth_ui::Text::ResetSection);
                assert!(reset.y > language.y);
            }
        }
        board.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frames_inside_chrome() {
        let mut view = super::View {
            viewport: egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(900., 600.)),
            safe_area: egui::Rect::from_min_max(egui::pos2(0., 60.), egui::pos2(900., 520.)),
            selection_bar_height: 48.,
            selection_bar_visible: true,
            ..super::View::default()
        };
        view.fit_bounds(Some(super::Rect {
            x: 0.,
            y: 0.,
            width: 800.,
            height: 600.,
        }));
        let top = view.camera.screen([0., 0.]);
        let bottom = view.camera.screen([800., 600.]);
        assert!((top[1] - 108.).abs() < 0.001 && (bottom[1] - 520.).abs() < 0.001);
        assert!((view.camera.screen([400., 300.])[1] - 314.).abs() < 0.001);
    }
    #[test]
    fn selection_fit_uses_rotated_bounds_and_empty_selection_fits_board() {
        let mut scene = super::Scene::default();
        let mut selected = moth_scene::Item::text(
            "selected",
            super::Rect {
                x: 0.,
                y: 0.,
                width: 100.,
                height: 50.,
            },
            None,
        );
        selected.transform.rotation = std::f32::consts::FRAC_PI_2;
        let id = selected.id;
        scene.apply(super::Command::Insert(selected)).unwrap();
        scene
            .apply(super::Command::Insert(moth_scene::Item::text(
                "other",
                super::Rect {
                    x: 500.,
                    y: 500.,
                    width: 200.,
                    height: 200.,
                },
                None,
            )))
            .unwrap();
        let mut view = super::View {
            viewport: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 600.)),
            ..super::View::default()
        };
        view.fit_selection(&scene, &std::collections::HashSet::from([id]));
        let center = view.camera.screen([50., 25.]);
        assert!((center[0] - 400.).abs() < 0.001 && (center[1] - 300.).abs() < 0.001);
        assert!((view.camera.zoom - 6.).abs() < 0.001);
        view.fit_selection(&scene, &std::collections::HashSet::new());
        let camera = view.camera;
        view.fit(&scene);
        assert_eq!(view.camera.origin, camera.origin);
        assert_eq!(view.camera.zoom, camera.zoom);
    }
    use super::*;
    #[test]
    fn complete_file_list_waits_for_every_worker_queue() {
        let root = std::env::temp_dir().join(format!("mothref-intake-ready-{}", Uuid::now_v7()));
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        workspace.board.intake.burst.files_received();
        assert!(workspace.intake_settled().is_ok());
        workspace.board.intake.waiting.push(Handle(1));
        assert!(workspace.intake_settled().is_err());
        workspace.board.intake.waiting.clear();
        workspace
            .board
            .intake
            .pending
            .insert(Handle(1), Pending::Import);
        assert!(workspace.intake_settled().is_err());
        workspace.board.intake.pending.clear();
        workspace
            .board
            .intake
            .reducing
            .push_back(root.join("pending.png"));
        assert!(workspace.intake_settled().is_err());
        workspace.board.intake.reducing.clear();
        workspace.board.intake.pasting = 1;
        assert!(workspace.intake_settled().is_err());
        workspace.board.intake.pasting = 0;
        workspace.board.intake.in_flight = 1;
        assert!(workspace.intake_settled().is_err());
        workspace.board.intake.in_flight = 0;
        assert!(workspace.intake_settled().is_ok());
        workspace.board.boards.finish().unwrap();
        if root.exists() {
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    #[test]
    fn large_file_list_keeps_every_image_under_storage_backpressure() {
        let root = std::env::temp_dir().join(format!("mothref-import-pressure-{}", Uuid::now_v7()));
        let (entered, stalled) = crossbeam_channel::bounded(1);
        let (resume, waiting) = crossbeam_channel::bounded(1);
        let first = std::sync::atomic::AtomicBool::new(true);
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(move || {
                if std::thread::current().name() == Some("storage")
                    && first.swap(false, std::sync::atomic::Ordering::SeqCst)
                {
                    entered.send(()).unwrap();
                    waiting.recv_timeout(Duration::from_secs(10)).unwrap();
                }
            }),
            false,
        )
        .unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/images/rows.png");
        workspace.receiving_drop = true;
        for _ in 0..1316 {
            workspace.import(path.clone(), moth_io::ImageFormat::Rgba8);
        }
        workspace.receiving_drop = false;
        workspace.board.intake.burst.files_received();
        // Every image is a synced journal record; slow CI disks (Windows) need minutes.
        let deadline = Instant::now() + Duration::from_secs(120);
        // Hold the real storage worker after its first acknowledgment, simulating a
        // slow disk while the bounded decoder queue continues producing images.
        loop {
            workspace.pump(workspace::Pump {
                format: moth_io::ImageFormat::Rgba8,
                cursor: None,
                fallback: [0.; 2],
                upload: &mut |_| {},
                events: Vec::new(),
            });
            if stalled.try_recv().is_ok() {
                break;
            }
            assert!(Instant::now() < deadline, "storage worker did not start");
            std::thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..128 {
            workspace.pump(workspace::Pump {
                format: moth_io::ImageFormat::Rgba8,
                cursor: None,
                fallback: [0.; 2],
                upload: &mut |_| {},
                events: Vec::new(),
            });
            std::thread::sleep(Duration::from_millis(1));
        }
        let requests = &workspace.board.boards().requests;
        assert!(requests.len() + 3 > requests.capacity().unwrap());
        resume.send(()).unwrap();
        loop {
            workspace.pump(workspace::Pump {
                format: moth_io::ImageFormat::Rgba8,
                cursor: None,
                fallback: [0.; 2],
                upload: &mut |_| {},
                events: Vec::new(),
            });
            if workspace.board.idle() {
                break;
            }
            assert!(Instant::now() < deadline, "import did not drain");
            std::thread::sleep(Duration::from_millis(1));
        }
        let count = workspace.board.scene.len();
        let prompt = workspace.board.intake.burst.prompt().map_or(0, Vec::len);
        workspace.board.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(count, 1316, "every accepted file must reach the scene");
        assert_eq!(
            prompt, 1316,
            "every inserted image must reach the arrange prompt"
        );
    }
    #[test]
    fn only_accepted_first_file_drop_reveals_blank_board_and_clears_stale_cursor() {
        let root = std::env::temp_dir().join(format!("mothref-first-drop-{}", Uuid::now_v7()));
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        workspace.library = true;
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/images/rows.png");
        let mut cursor = Some([123., 45.]);
        workspace.board.locked = true;
        workspace.drop_without_position(path.clone(), moth_io::ImageFormat::Rgba8, &mut cursor);
        assert!(workspace.library && cursor.is_some());
        workspace.board.locked = false;
        let change =
            workspace.drop_without_position(path, moth_io::ImageFormat::Rgba8, &mut cursor);
        assert!(matches!(change, workspace::TabChange::Revealed));
        assert!(!workspace.library && cursor.is_none());
        assert!(workspace.tabs.is_empty());
        workspace.board.boards.finish().unwrap();
        if root.exists() {
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn native_drop_waits_for_its_end_even_when_workers_are_idle() {
        let root = std::env::temp_dir().join(format!("mothref-drop-end-{}", Uuid::now_v7()));
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        workspace.receiving_drop = true;
        workspace.begin_batch();
        let ids: Vec<_> = (0..1014).map(|_| Uuid::now_v7()).collect();
        for part in ids.chunks(400) {
            for &id in part {
                workspace.board.intake.burst.add(id);
            }
            workspace.pump(workspace::Pump {
                format: moth_io::ImageFormat::Rgba8,
                cursor: None,
                fallback: [0.; 2],
                upload: &mut |_| {},
                events: Vec::new(),
            });
            assert!(workspace.board.idle());
            assert!(
                workspace.intake_settled().is_err(),
                "the native list is still arriving"
            );
            assert!(workspace.board.intake.burst.prompt().is_none());
        }
        workspace.receiving_drop = false;
        workspace.board.intake.burst.files_received();
        workspace.pump(workspace::Pump {
            format: moth_io::ImageFormat::Rgba8,
            cursor: None,
            fallback: [0.; 2],
            upload: &mut |_| {},
            events: Vec::new(),
        });
        assert_eq!(workspace.board.intake.burst.prompt(), Some(&ids));
        assert!(workspace.intake_settled().is_ok());
        workspace.board.boards.finish().unwrap();
        if root.exists() {
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    #[test]
    fn consecutive_strokes_remain_drawable_before_the_first_journal_reply() {
        use moth_platform::boards::Completion;
        let root = std::env::temp_dir().join(format!("mothref-pending-ink-{}", Uuid::now_v7()));
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        // Hold the replies so this exercises the slow-disk path on any machine.
        let (send, requests) = crossbeam_channel::bounded(2);
        let (replies, receive) = crossbeam_channel::bounded(2);
        workspace.board.boards.requests = send;
        workspace.board.boards.results = receive;
        let drawing = gesture::Drawing {
            owner: (moth_platform::input::Kind::Mouse, 0),
            style: moth_scene::StrokeStyle::Pen,
            from: None,
            width: 4.,
            color: [0; 3],
            points: vec![[0., 0.]],
            spacing: 1.,
            tip: [10., 0.],
        };
        let first = drawing.item(&workspace.board, false).unwrap();
        workspace.persist_ink(first.clone(), true);
        assert!(!workspace.board.idle());
        assert!(workspace.board.accepts_ink());
        let second = drawing.item(&workspace.board, false).unwrap();
        assert!(first.z < second.z);
        workspace.persist_ink(second.clone(), true);
        // A full transport refuses an extra stroke without leaving a phantom preview.
        workspace.persist_ink(drawing.item(&workspace.board, false).unwrap(), true);
        assert_eq!(workspace.board.intake.pending_ink.len(), 2);
        assert!(workspace.board.scene.is_empty());

        let pump = |workspace: &mut workspace::Workspace| {
            workspace.pump(workspace::Pump {
                format: moth_io::ImageFormat::default(),
                cursor: None,
                fallback: [0.; 2],
                upload: &mut |_| {},
                events: Vec::new(),
            });
        };
        let moth_platform::boards::Request::ApplyBatch(batch) = requests.try_recv().unwrap() else {
            panic!("expected ink batch")
        };
        assert_eq!(batch.len(), 2);
        let layer = workspace.board.intake.pending_ink[0].parent.unwrap();
        assert_eq!(workspace.board.intake.pending_ink[1].parent, Some(layer));
        let moth_platform::boards::Request::ApplyBatch(next) = requests.try_recv().unwrap() else {
            panic!("expected second batch")
        };
        assert_eq!(next.len(), 1);
        replies
            .send(Completion::AppliedBatch(
                batch.into_iter().map(|(command, _)| command).collect(),
                vec![],
            ))
            .unwrap();
        pump(&mut workspace);
        assert_eq!(workspace.board.scene.drawing_layer(), Some(layer));
        assert_eq!(
            workspace.board.scene.get(first.id).unwrap().parent,
            Some(layer)
        );
        assert!(
            workspace
                .board
                .motion
                .get(first.id, Instant::now())
                .is_none()
        );
        assert_eq!(
            workspace.board.intake.pending_ink.front().unwrap().id,
            second.id
        );
        replies
            .send(Completion::Failed("disk full".into()))
            .unwrap();
        pump(&mut workspace);
        assert!(workspace.board.idle());
        assert!(workspace.board.intake.pending_ink.is_empty());
        assert!(workspace.board.scene.get(second.id).is_none());
        workspace.board.boards.finish().unwrap();
        if root.exists() {
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn refused_layout_and_batch_end_preserve_the_intake_for_retry() {
        use moth_platform::boards::Request;
        let root = std::env::temp_dir().join(format!("mothref-intake-retry-{}", Uuid::now_v7()));
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        // Substitute only the transport to control backpressure without a slow disk.
        let (sender, receiver) = crossbeam_channel::bounded(1);
        let original = std::mem::replace(&mut workspace.board.boards.requests, sender);
        workspace.begin_batch();
        let item = Item::text(
            "new",
            Rect {
                x: 0.,
                y: 0.,
                width: 100.,
                height: 100.,
            },
            None,
        );
        let ids = vec![item.id];
        workspace.board.intake.burst.add(item.id);
        workspace.board.intake.burst.files_received();
        workspace.settle_intake();
        let mode = arrange::Arrange::Horizontal;
        let layout = || {
            vec![Command::SetRect {
                id: item.id,
                rect: item.rect,
            }]
        };
        assert!(!workspace.arrange_added(layout(), ids.clone(), mode));
        assert_eq!(workspace.board.intake.burst.prompt(), Some(&ids));
        assert!(workspace.board.intake.burst.added().is_none());
        assert_eq!(workspace.board.intake.in_flight, 0);
        assert!(matches!(receiver.try_recv().unwrap(), Request::BeginBatch));

        assert!(workspace.arrange_added(layout(), ids.clone(), mode));
        assert!(workspace.board.intake.burst.prompt().is_none());
        assert_eq!(workspace.board.intake.in_flight, 1);
        // A refused replacement keeps the previously accepted layout and toast.
        assert!(!workspace.arrange_added(layout(), ids.clone(), arrange::Arrange::Vertical));
        let added = workspace.board.intake.burst.added().unwrap();
        assert_eq!(added.ids, ids);
        assert!(matches!(added.mode, arrange::Arrange::Horizontal));
        let camera = workspace.board.view.camera;
        workspace.settle_intake();
        assert!(workspace.board.intake.burst.added().unwrap().needs_fit);
        assert_eq!(workspace.board.view.camera.origin, camera.origin);
        assert_eq!(workspace.board.view.camera.zoom, camera.zoom);
        assert!(
            !workspace.finish_added(),
            "EndBatch must not be lost to a full queue"
        );
        assert!(workspace.board.intake.burst.added().is_some());
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Request::ApplyBatch(_)
        ));

        assert!(workspace.finish_added());
        assert!(workspace.board.intake.burst.added().is_none());
        assert!(matches!(receiver.try_recv().unwrap(), Request::EndBatch));
        assert!(
            receiver.try_recv().is_err(),
            "no extra batch end or layout was enqueued"
        );
        assert!(
            workspace.board.scene.is_empty(),
            "unacknowledged commands stay off the scene"
        );
        workspace.board.boards.requests = original;
        workspace.board.boards.finish().unwrap();
        if root.exists() {
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    #[test]
    fn import_layout_choices_share_one_undo_and_fit_only_after_acknowledgment() {
        let root = std::env::temp_dir().join(format!("mothref-import-feedback-{}", Uuid::now_v7()));
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        workspace.board.view.viewport =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        fn drain(workspace: &mut workspace::Workspace) {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                workspace.pump(workspace::Pump {
                    format: moth_io::ImageFormat::Rgba8,
                    cursor: None,
                    fallback: [0.; 2],
                    upload: &mut |_| {},
                    events: Vec::new(),
                });
                if workspace.board.idle() {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "journal acknowledgment must arrive"
                );
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let base = Item::text(
            "existing",
            Rect {
                x: -100.,
                y: -100.,
                width: 50.,
                height: 50.,
            },
            None,
        );
        workspace.persist_batch(vec![(Command::Insert(base.clone()), None)]);
        drain(&mut workspace);
        let a = Item::text(
            "a",
            Rect {
                x: 200.,
                y: 200.,
                width: 200.,
                height: 100.,
            },
            Some(&base.z),
        );
        let b = Item::text(
            "b",
            Rect {
                x: 220.,
                y: 220.,
                width: 100.,
                height: 200.,
            },
            Some(&a.z),
        );
        let ids = vec![a.id, b.id];
        workspace.begin_batch();
        workspace.persist_batch(vec![
            (Command::Insert(a.clone()), None),
            (Command::Insert(b.clone()), None),
        ]);
        assert!(workspace.arrange_added(Vec::new(), ids.clone(), arrange::Arrange::Horizontal));
        drain(&mut workspace);
        for mode in [arrange::Arrange::Horizontal, arrange::Arrange::Vertical] {
            let items: Vec<_> = ids
                .iter()
                .map(|id| workspace.board.scene.get(*id).unwrap())
                .collect();
            let commands = arrange::counted(&items, mode, 1, 24.);
            let camera = workspace.board.view.camera;
            assert!(workspace.arrange_added(commands, ids.clone(), mode));
            assert!(workspace.board.intake.burst.added().unwrap().needs_fit);
            assert_eq!(workspace.board.view.camera.origin, camera.origin);
            drain(&mut workspace);
            assert!(!workspace.board.intake.burst.added().unwrap().needs_fit);
            let mut expected = workspace.board.view;
            expected.fit_selection(&workspace.board.scene, &ids.iter().copied().collect());
            assert_eq!(workspace.board.view.camera.origin, expected.camera.origin);
            assert_eq!(workspace.board.view.camera.zoom, expected.camera.zoom);
        }
        let final_a = workspace.board.scene.get(a.id).unwrap().clone();
        let moved = Rect {
            x: -150.,
            ..base.rect
        };
        workspace.persist_batch(vec![(
            Command::SetRect {
                id: base.id,
                rect: moved,
            },
            None,
        )]);
        assert!(workspace.board.intake.burst.added().is_none());
        drain(&mut workspace);
        workspace.persist(moth_platform::boards::Request::Undo);
        drain(&mut workspace);
        assert_eq!(workspace.board.scene.get(base.id), Some(&base));
        assert!(workspace.board.scene.get(a.id).is_some());
        workspace.persist(moth_platform::boards::Request::Undo);
        drain(&mut workspace);
        assert_eq!(workspace.board.scene.len(), 1);
        assert_eq!(workspace.board.scene.get(base.id), Some(&base));
        workspace.persist(moth_platform::boards::Request::Redo);
        drain(&mut workspace);
        assert_eq!(workspace.board.scene.get(a.id), Some(&final_a));
        assert_eq!(workspace.board.scene.len(), 3);
        workspace.board.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn single_paste_preserves_camera_after_automatic_arrangement() {
        for existing in [false, true] {
            let root =
                std::env::temp_dir().join(format!("mothref-paste-camera-{}", Uuid::now_v7()));
            let board = Document::with_storage(
                Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
                Arc::new(|| {}),
                false,
            )
            .unwrap();
            let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
            let drain = |workspace: &mut workspace::Workspace| {
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    workspace.pump(workspace::Pump {
                        format: moth_io::ImageFormat::Rgba8,
                        cursor: None,
                        fallback: [300., 200.],
                        upload: &mut |_| {},
                        events: Vec::new(),
                    });
                    if workspace.board.idle() {
                        break;
                    }
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(1));
                }
            };
            if existing {
                let item = Item::text(
                    "existing",
                    Rect {
                        x: 0.,
                        y: 0.,
                        width: 100.,
                        height: 50.,
                    },
                    None,
                );
                workspace.persist(moth_platform::boards::Request::apply(
                    Command::Insert(item),
                    None,
                ));
                drain(&mut workspace);
            }
            workspace.board.view.viewport =
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 800.));
            workspace.board.view.camera = Camera {
                origin: [-123., 45.],
                zoom: 0.75,
            };
            let before = workspace.board.view.camera;
            let (handle, image) = workspace
                .board
                .storage
                .stage_preview(1, 1, &[12, 34, 56, 255])
                .unwrap();
            workspace
                .board
                .intake
                .pending
                .insert(handle, Pending::Paste);
            workspace.complete(
                moth_io::Completion {
                    request: moth_io::Request {
                        pdf_page: None,
                        tile: None,
                        handle,
                        side: 256,
                        format: moth_io::ImageFormat::Rgba8,
                        blob: None,
                    },
                    result: Ok(image),
                    failure_hash: None,
                },
                [300., 200.],
                true,
                &mut workspace::Pump {
                    format: moth_io::ImageFormat::Rgba8,
                    cursor: None,
                    fallback: [300., 200.],
                    upload: &mut |_| {},
                    events: Vec::new(),
                },
            );
            drain(&mut workspace);
            let ids = workspace.board.intake.burst.prompt().cloned().unwrap();
            assert_eq!(ids.len(), 1);
            assert!(workspace.arrange_added(Vec::new(), ids, arrange::Arrange::Horizontal));
            drain(&mut workspace);
            assert_eq!(workspace.board.scene.len(), usize::from(existing) + 1);
            assert_eq!(workspace.board.view.camera.zoom, before.zoom);
            assert_eq!(workspace.board.view.camera.origin, before.origin);
            assert!(!workspace.board.view.needs_fit);
            assert!(!workspace.board.intake.burst.added().unwrap().needs_fit);
            workspace.board.boards.finish().unwrap();
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn batch_edits_and_layout_preserve_camera() {
        let root = std::env::temp_dir().join(format!("mothref-batch-{}", Uuid::now_v7()));
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        workspace.board.view.viewport =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 600.));
        workspace.board.view.camera = Camera {
            origin: [-123., 45.],
            zoom: 0.75,
        };
        let camera = workspace.board.view.camera;
        let items: Vec<_> = (0..3)
            .map(|n| {
                Item::text(
                    "note",
                    Rect {
                        x: n as f32 * 30.,
                        y: 0.,
                        width: 20.,
                        height: 10.,
                    },
                    None,
                )
            })
            .collect();
        let drain = |workspace: &mut workspace::Workspace| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while workspace.board.intake.in_flight > 0 {
                workspace.pump(workspace::Pump {
                    format: moth_io::ImageFormat::default(),
                    cursor: None,
                    fallback: [0.; 2],
                    upload: &mut |_| {},
                    events: Vec::new(),
                });
                assert!(Instant::now() < deadline, "batch must be acknowledged");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        workspace.persist_batch(
            items
                .iter()
                .cloned()
                .map(|i| (Command::Insert(i), None))
                .collect(),
        );
        drain(&mut workspace);
        workspace.board.selection.clear();
        workspace.persist_batch(
            items
                .iter()
                .take(2)
                .map(|i| {
                    (
                        Command::SetRect {
                            id: i.id,
                            rect: Rect { y: 50., ..i.rect },
                        },
                        None,
                    )
                })
                .collect(),
        );
        drain(&mut workspace);
        assert_eq!(
            workspace.board.selection,
            items.iter().take(2).map(|i| i.id).collect()
        );
        assert_eq!(workspace.board.view.camera.origin, camera.origin);
        assert_eq!(workspace.board.view.camera.zoom, camera.zoom);
        assert_eq!(workspace.board.scene.get(items[2].id), Some(&items[2]));
        workspace.persist(moth_platform::boards::Request::Undo);
        drain(&mut workspace);
        assert_eq!(workspace.board.view.camera.origin, camera.origin);
        assert_eq!(workspace.board.view.camera.zoom, camera.zoom);
        for item in &items {
            assert_eq!(workspace.board.scene.get(item.id), Some(item));
        }
        workspace.persist(moth_platform::boards::Request::Redo);
        drain(&mut workspace);
        assert_eq!(workspace.board.view.camera.origin, camera.origin);
        assert_eq!(workspace.board.view.camera.zoom, camera.zoom);
        for item in &items[..2] {
            assert_eq!(workspace.board.scene.get(item.id).unwrap().rect.y, 50.);
        }
        let arranged: Vec<_> = workspace.board.scene.items().collect();
        let commands = arrange::counted(&arranged, arrange::Arrange::Horizontal, 1, 12.);
        assert!(!commands.is_empty());
        workspace.persist_batch(commands.into_iter().map(|c| (c, None)).collect());
        drain(&mut workspace);
        assert_eq!(workspace.board.view.camera.zoom, camera.zoom);
        assert_eq!(workspace.board.view.camera.origin, camera.origin);
        workspace.board.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn resize_grabs_the_selection_first_then_a_hovered_corner() {
        let root = std::env::temp_dir().join(format!("mothref-grab-{}", Uuid::now_v7()));
        let mut board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let square = |x: f32| Rect {
            x,
            y: 0.,
            width: 100.,
            height: 100.,
        };
        let loose = Item::image(BlobId::from_bytes([1; 32]), square(0.), None);
        let group = Item::group(
            moth_scene::Group::default(),
            square(300.),
            Default::default(),
        );
        let mut member = Item::image(BlobId::from_bytes([2; 32]), square(300.), None);
        member.parent = Some(group.id);
        for item in [loose.clone(), group.clone(), member.clone()] {
            board.apply_visual(Command::Insert(item)).unwrap();
        }
        let camera = moth_scene::Camera::default();
        let grab = |board: &Document, at: [f32; 2]| {
            super::super::resize::grab(board, camera, at, 12.).map(|g| (g.select, g.corner))
        };
        // A corner of an unselected image is grabbed without clicking it first;
        // its middle is not a handle.
        assert_eq!(grab(&board, [98., 101.]), Some((Some(loose.id), 3)));
        assert_eq!(grab(&board, [50., 50.]), None);
        // A member of a group not entered moves with the group instead.
        let corner = board.scene.get(member.id).unwrap().rect;
        assert_eq!(grab(&board, [corner.x, corner.y]), None);
        board.entered = Some(group.id);
        assert_eq!(
            grab(&board, [corner.x, corner.y]),
            Some((Some(member.id), 0))
        );
        // The selection's frame comes first.
        board.entered = None;
        board.selection = HashSet::from([loose.id]);
        assert_eq!(grab(&board, [0., 0.]), Some((None, 0)));
        board.selection.clear();
        board.group_edits.solo = Some((group.id, camera, false));
        board.entered = Some(group.id);
        board.view.camera.zoom = 3.;
        assert_eq!(
            board
                .arrange_targets()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [member.id]
        );
        assert!(!board.presented(&loose));
        assert!(board.presented(&member));
        assert_eq!(grab(&board, [98., 101.]), None);
        board.leave_solo();
        assert_eq!(board.view.camera.zoom, camera.zoom);
        assert!(board.presented(&loose));
        assert_eq!(board.selection, HashSet::from([group.id, member.id]));
        board.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn autosave_waits_for_the_interval_and_only_saves_own_files() {
        let root = std::env::temp_dir().join(format!("mothref-autosave-{}", Uuid::now_v7()));
        let mut board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let interval = Duration::from_secs(15);
        let start = Instant::now();
        assert_eq!(board.autosave(interval, start), None, "nothing unsaved");
        board.file.dirty = true;
        // A new board has no file of its own yet.
        assert_eq!(board.autosave(interval, start), None);
        board.file.path = root.join("Board.moth").to_string_lossy().into_owned();
        board.file.dirty_since = None;
        assert_eq!(board.autosave(interval, start), Some(start + interval));
        // The timer counts from the first unsaved change, not the latest.
        let later = start + Duration::from_secs(10);
        assert_eq!(board.autosave(interval, later), Some(start + interval));
        assert_eq!(board.autosave(interval, start + interval), None);
        assert!(board.file.autosaving);
        assert_eq!(board.intake.in_flight, 1);
        // A converted .bee / .pur board waits for its own .moth file.
        let mut converted = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(
                root.join("other"),
            )),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        converted.file.dirty = true;
        converted.file.path = root.join("Board.pur").to_string_lossy().into_owned();
        assert_eq!(converted.autosave(interval, start + interval * 2), None);
        assert!(!converted.file.autosaving);
        board.boards.finish().unwrap();
        converted.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn image_count_tracks_successful_commands_undo_and_opened_scenes() {
        let root = std::env::temp_dir().join(format!("mothref-image-count-{}", Uuid::now_v7()));
        let mut board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: 40.,
            height: 60.,
        };
        let image = Item::image(BlobId::from_bytes([1; 32]), rect, None);
        let remove = board.apply_visual(Command::Insert(image.clone())).unwrap();
        assert_eq!(board.image_count, 1);
        board
            .apply_visual(Command::Insert(Item::text("note", rect, None)))
            .unwrap();
        assert_eq!(board.image_count, 1);
        assert!(board.apply_visual(Command::Insert(image.clone())).is_err());
        assert_eq!(board.image_count, 1);
        let insert = board.apply_visual(remove).unwrap();
        assert_eq!(board.image_count, 0);
        board.apply_visual(insert).unwrap();
        assert_eq!(board.image_count, 1);
        let mut opened = Scene::default();
        opened.apply(Command::Insert(image)).unwrap();
        board.replace_scene(opened);
        assert_eq!(board.image_count, 1);
        board.replace_scene(Scene::default());
        assert_eq!(board.image_count, 0);
        drop(board);
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn replacing_a_scene_queues_every_image_for_gif_discovery() {
        let root = std::env::temp_dir().join(format!("mothref-gif-open-{}", Uuid::now_v7()));
        let mut board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: 40.,
            height: 60.,
        };
        let image = Item::image(BlobId::from_bytes([1; 32]), rect, None);
        let mut opened = Scene::default();
        opened.apply(Command::Insert(image.clone())).unwrap();
        opened
            .apply(Command::Insert(Item::text("note", rect, None)))
            .unwrap();
        board.replace_scene(opened);
        assert_eq!(
            board.gif.inserted,
            vec![image.id],
            "notes are skipped, images join the probe queue"
        );
        drop(board);
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn parked_tabs_keep_separate_journals_and_resume_their_own_scene() {
        let root = std::env::temp_dir().join(format!("mothref-tabs-{}", Uuid::now_v7()));
        let mut first = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let second = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let (source, image) = first
            .storage
            .stage_preview(1, 1, &[12, 34, 56, 255])
            .unwrap();
        let item = Item::image(
            image.hash,
            Rect {
                x: 10.,
                y: 20.,
                width: 30.,
                height: 40.,
            },
            None,
        );
        let id = item.id;
        first
            .boards
            .requests
            .send(moth_platform::boards::Request::apply(
                Command::Insert(item),
                Some(source),
            ))
            .unwrap();
        match first
            .boards
            .results
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
        {
            moth_platform::boards::Completion::Applied(command, _) => {
                first.scene.apply(command).unwrap();
            }
            _ => panic!("insert must be acknowledged after journaling"),
        }
        assert!(second.scene.is_empty());
        first.fit();
        assert!(first.view.needs_fit);
        assert!(first.view.camera.origin.iter().all(|v| v.is_finite()));
        first.view.viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300., 200.));
        first.fit();
        assert!(!first.view.needs_fit);
        let center = first.view.camera.screen([25., 40.]);
        assert!((center[0] - 150.).abs() < 0.01 && (center[1] - 100.).abs() < 0.01);
        let original_identity = first.ui_id;
        let mut workspace = workspace::Workspace::new(first, Arc::new(|| {}));
        assert!(matches!(
            workspace.activate(0),
            workspace::TabChange::Revealed
        ));
        assert!(!workspace.library);
        assert_eq!(workspace.board.ui_id, original_identity);
        workspace.tabs.push(second);
        assert!(matches!(
            workspace.activate(1),
            workspace::TabChange::Switched
        ));
        assert!(workspace.board.scene.is_empty());
        assert!(workspace.tabs[0].scene.get(id).is_some());
        assert_eq!(workspace.tabs[0].ui_id, original_identity);
        workspace.tabs[0]
            .boards()
            .requests
            .send(moth_platform::boards::Request::Undo)
            .unwrap();
        workspace.tabs[0].intake.in_flight += 1;
        let deadline = Instant::now() + Duration::from_secs(10);
        while workspace.tabs[0].scene.get(id).is_some() {
            workspace.pump(workspace::Pump {
                format: moth_io::ImageFormat::default(),
                cursor: None,
                fallback: [0., 0.],
                upload: &mut |_| panic!("parked tab must not upload"),
                events: Vec::new(),
            });
            assert!(Instant::now() < deadline, "parked undo must complete");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(workspace.board.scene.is_empty());
        assert!(matches!(
            workspace.activate(1),
            workspace::TabChange::Switched
        ));
        assert_eq!(workspace.board.ui_id, original_identity);
        assert!(workspace.board.scene.is_empty());
        workspace.board.boards.finish().unwrap();
        workspace.tabs.pop().unwrap().boards.finish().unwrap();
        // Decode/clipboard handles keep no files open after their owning sessions are dropped.
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn backup_open_is_unnamed_dirty_and_keeps_the_copy_unchanged() {
        let root = std::env::temp_dir().join(format!("mothref-backup-open-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&root).unwrap();
        let backup = root.join("backup.moth");
        let original = root.join("lost-board.moth");
        let bytes = include_bytes!("../../../../corpus/moth/v10.moth");
        std::fs::write(&backup, bytes).unwrap();
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        assert!(matches!(
            workspace.open_backup(original.clone(), backup.clone()),
            workspace::TabChange::Switched
        ));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !workspace.board.idle() {
            workspace.pump(workspace::Pump {
                format: moth_io::ImageFormat::Rgba8,
                cursor: None,
                fallback: [0.; 2],
                upload: &mut |_| {},
                events: Vec::new(),
            });
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(workspace.board.scene.len(), 8);
        assert!(workspace.board.file.path.is_empty());
        assert!(workspace.board.file.dirty);
        assert_eq!(workspace.board.title(), "lost-board");
        assert_eq!(workspace.board.file.backup_origin.as_ref(), Some(&original));
        assert!(
            workspace
                .board
                .autosave(Duration::from_secs(1), Instant::now())
                .is_none()
        );
        assert!(workspace.board.file.saving.is_none());
        assert!(!original.exists());
        assert_eq!(std::fs::read(&backup).unwrap(), bytes);
        workspace.board.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn foreign_conversion_offers_native_save_and_requires_close_confirmation() {
        for fixture in ["bee/tiny.bee", "pur/v2.1-redbar.pur"] {
            let root = std::env::temp_dir().join(format!("mothref-conversion-{}", Uuid::now_v7()));
            let board = Document::with_storage(
                Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
                Arc::new(|| {}),
                false,
            )
            .unwrap();
            let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
            let source = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../corpus")
                .join(fixture);
            workspace.import_foreign(source.clone());
            let deadline = Instant::now() + Duration::from_secs(10);
            while workspace.board.intake.loading {
                workspace.pump(workspace::Pump {
                    format: moth_io::ImageFormat::default(),
                    cursor: None,
                    fallback: [0., 0.],
                    upload: &mut |_| {},
                    events: Vec::new(),
                });
                assert!(Instant::now() < deadline, "conversion must finish");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(workspace.board.notices.conversion_prompt);
            assert!(workspace.board.file.dirty);
            assert!(workspace.board.file.path.is_empty());
            assert_eq!(workspace.board.file.conversion.as_ref().unwrap().0, source);
            assert_eq!(
                workspace.board.title(),
                source.file_stem().unwrap().to_str().unwrap()
            );
            // Continuing without saving retains the unsaved close guard.
            workspace.board.notices.conversion_prompt = false;
            workspace.request_close(false);
            assert!(workspace.confirm_close);
            assert!(!workspace.board.file.discarding);
            workspace.board.boards.finish().unwrap();
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    fn board_paused_at_first_reply(
        root: &std::path::Path,
    ) -> (
        Document,
        crossbeam_channel::Receiver<()>,
        crossbeam_channel::Sender<()>,
    ) {
        let (entered, stalled) = crossbeam_channel::bounded(1);
        let (resume, waiting) = crossbeam_channel::bounded(1);
        let first = std::sync::atomic::AtomicBool::new(true);
        let board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.to_owned())),
            Arc::new(move || {
                if std::thread::current().name() == Some("storage")
                    && first.swap(false, std::sync::atomic::Ordering::SeqCst)
                {
                    entered.send(()).unwrap();
                    waiting.recv_timeout(Duration::from_secs(10)).unwrap();
                }
            }),
            false,
        )
        .unwrap();
        (board, stalled, resume)
    }

    fn pump(workspace: &mut workspace::Workspace) {
        workspace.pump(workspace::Pump {
            format: moth_io::ImageFormat::Rgba8,
            cursor: None,
            fallback: [0.; 2],
            upload: &mut |_| {},
            events: Vec::new(),
        });
    }

    #[test]
    fn close_partly_loaded_board_then_reopen_without_losing_items() {
        use moth_format::board;
        // Cross multiple progress batches without a large binary fixture.
        let png = include_bytes!("../../../../corpus/images/rows.png");
        let hash = moth_io::decode(png, 256).unwrap().hash;
        let mut bytes = Vec::new();
        board::initialize(&mut bytes).unwrap();
        let mut offset = board::append(&mut bytes, 16, 1, png).unwrap();
        let mut ids = Vec::new();
        for x in 0..130 {
            let item = Item::image(
                hash,
                Rect {
                    x: x as f32 * 32.,
                    y: 0.,
                    width: 30.,
                    height: 30.,
                },
                None,
            );
            ids.push(item.id);
            let record = board::encode(&Command::Insert(item));
            offset = board::append(&mut bytes, offset, 2, &record).unwrap();
        }
        for window in [false, true] {
            let root = std::env::temp_dir().join(format!("mothref-cancel-{}", Uuid::now_v7()));
            let (board, stalled, resume) = board_paused_at_first_reply(&root);
            let journal = board.storage().journal_path().unwrap();
            let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
            let path = root.join("source.moth");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(&path, &bytes).unwrap();
            workspace.open_in_tab(path.clone());
            stalled.recv_timeout(Duration::from_secs(10)).unwrap();
            pump(&mut workspace);
            assert!(workspace.board.intake.loading);
            assert!((1..ids.len()).contains(&workspace.board.scene.len()));
            workspace.request_close(window);
            assert!(!workspace.confirm_close);
            assert!(workspace.board.cancelling_open());
            // Simulate an interrupted write on a copy, never on the active journal.
            let mut torn = std::fs::read(&journal).unwrap();
            torn.extend_from_slice(b"partial next record");
            let recovered = board::read(&mut std::io::Cursor::new(torn)).unwrap();
            assert!(recovered.recovered);
            for item in workspace.board.scene.items() {
                assert_eq!(recovered.scene.get(item.id), Some(item));
            }
            resume.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while !workspace.board.file.discarded {
                pump(&mut workspace);
                assert!(Instant::now() < deadline, "close stalled");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(workspace.closing_window, window);
            workspace.board.boards.finish().unwrap();
            assert!(!journal.exists(), "cancelled open left a recovery entry");
            assert_eq!(std::fs::read(&path).unwrap(), bytes);

            let board = Document::with_storage(
                Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
                Arc::new(|| {}),
                false,
            )
            .unwrap();
            let mut reopened = workspace::Workspace::new(board, Arc::new(|| {}));
            reopened.open_in_tab(path);
            let deadline = Instant::now() + Duration::from_secs(10);
            while !reopened.board.idle() {
                pump(&mut reopened);
                assert!(Instant::now() < deadline, "reopen stalled");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(!reopened.board.file.dirty);
            assert_eq!(reopened.board.scene.len(), ids.len());
            assert!(ids.iter().all(|id| reopened.board.scene.get(*id).is_some()));
            reopened.board.boards.finish().unwrap();
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn request_close_preserves_an_unsaved_board_until_confirmed() {
        let root = std::env::temp_dir().join(format!("mothref-close-request-{}", Uuid::now_v7()));
        let mut board = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();
        let item = Item::image(
            BlobId::from([7; 32]),
            Rect {
                x: 0.,
                y: 0.,
                width: 30.,
                height: 40.,
            },
            None,
        );
        let id = item.id;
        board.scene.apply(Command::Insert(item)).unwrap();
        board.file.dirty = true;
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        let identity = workspace.board.ui_id;
        workspace.library = false;
        assert!(
            matches!(workspace.activate(0), workspace::TabChange::None),
            "closing the active tab must not reset its image residency before confirmation"
        );
        assert!(matches!(
            workspace.request_close(true),
            workspace::TabChange::None
        ));
        assert!(workspace.confirm_close && workspace.closing_window);
        assert!(!workspace.board.file.discarding && !workspace.board.file.discarded);
        assert!(workspace.board.scene.get(id).is_some());
        assert_eq!(workspace.board.ui_id, identity);
        assert!(matches!(workspace.activate(0), workspace::TabChange::None));
        workspace.board.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn save_progress_is_visible_pending_and_cleared_on_success_or_failure() {
        use moth_platform::boards::SaveProgress;
        let root = std::env::temp_dir().join(format!("mothref-save-progress-{}", Uuid::now_v7()));
        let (mut board, stalled, resume) = board_paused_at_first_reply(&root);
        board.file.path = root.join("saved.moth").to_string_lossy().into_owned();
        board.file.dirty = true;
        board.save();
        assert_eq!(board.file.saving, Some(SaveProgress::Preparing));
        stalled.recv_timeout(Duration::from_secs(10)).unwrap();
        let mut workspace = workspace::Workspace::new(board, Arc::new(|| {}));
        pump(&mut workspace);
        assert_eq!(
            workspace.board.intake.in_flight, 1,
            "progress is not a save acknowledgment"
        );
        assert!(workspace.board.file.dirty);
        workspace.board.file.saving = Some(SaveProgress::Images {
            done: 32,
            total: 1000,
        });
        let expected = moth_ui::text(moth_ui::Text::SaveImages)
            .replace("{done}", "32")
            .replace("{total}", "1000");
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let mut tools = tools::Tools::default();
        let mut settings = settings::Settings::default();
        let registry = super::bindings::Registry::default();
        let enabled = vec![true; super::bindings::ACTIONS.len()];
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 600.));
        let mut counter = None;
        for _ in 0..3 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    ..Default::default()
                },
                |ui| {
                    super::super::surfaces::toolbar(
                        ui.ctx(),
                        viewport,
                        &enabled,
                        &registry,
                        super::super::surfaces::ToolbarView {
                            zoom: 1.,
                            tool: super::gesture::Tool::Select,
                            writing: true,
                        },
                        &mut settings,
                    );
                    tools.notices(ui.ctx(), &workspace.board, settings.reduced_motion);
                },
            );
            counter = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == expected => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            });
            output.textures_delta.clear();
        }
        let counter = counter.expect("the pending save counter must be visible");
        let toolbar = ctx
            .memory(|memory| memory.area_rect(moth_ui::layout::toolbar_id()))
            .expect("the board toolbar was drawn");
        assert!(viewport.contains_rect(counter) && counter.bottom() < toolbar.top());
        resume.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !workspace.board.idle() {
            pump(&mut workspace);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(workspace.board.file.saving, None);
        assert!(!workspace.board.file.dirty);
        assert!(workspace.board.notices.flash.as_ref().unwrap().1);
        let blocked = root.join("directory.moth");
        std::fs::create_dir_all(&blocked).unwrap();
        workspace.board.file.path = blocked.to_string_lossy().into_owned();
        workspace.board.file.dirty = true;
        workspace.board.save();
        while !workspace.board.idle() {
            pump(&mut workspace);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(workspace.board.file.saving, None);
        assert!(workspace.board.file.dirty);
        assert!(!workspace.board.notices.flash.as_ref().unwrap().1);
        workspace.board.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn save_and_close_never_discards_before_the_save_completes() {
        let root = std::env::temp_dir().join(format!("mothref-close-{}", Uuid::now_v7()));
        let save_path = root.join("board.moth");
        let mut session = Document::with_storage(
            Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
            Arc::new(|| {}),
            false,
        )
        .unwrap();

        // SaveAndClose on a board with a path enqueues the save and marks the close.
        session.file.path = save_path.to_string_lossy().into_owned();
        session.file.close_after_save = true;
        session.save();
        assert_eq!(session.intake.in_flight, 1);

        // Discard must not drop the in-flight save: the guard loses nothing.
        session.discard();
        assert!(!session.file.discarding);
        assert!(!session.file.discarded);
        assert!(!session.notices.message.render(moth_ui::locale()).is_empty());

        // Route the actual save acknowledgment through the workspace, including discard.
        let mut workspace = workspace::Workspace::new(session, Arc::new(|| {}));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !workspace.board.file.discarded {
            workspace.pump(workspace::Pump {
                format: moth_io::ImageFormat::default(),
                cursor: None,
                fallback: [0., 0.],
                upload: &mut |_| panic!("empty board has no images"),
                events: Vec::new(),
            });
            assert!(Instant::now() < deadline, "save and discard must complete");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(workspace.board.intake.in_flight, 0);
        assert!(!workspace.board.file.dirty);
        assert!(save_path.is_file());
        workspace.board.boards.finish().unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod latency {
    use crate::app::{Document, bindings::Registry, settings::Settings, workspace::Pump};
    use crate::app::{Intent, modal::Modal, workspace::Workspace};
    use std::{
        fmt::Write as _,
        sync::Arc,
        time::{Duration, Instant},
    };

    #[test]
    #[ignore = "manual import latency measurement; run on an idle machine"]
    fn measure_import_latency() {
        let mut report =
            String::from("count,run,first_upload_ms,all_items_ms,arrange_ms,post_import_wait_ms\n");
        for count in [1, 10, 100] {
            for run in 0..5 {
                let root = std::env::temp_dir()
                    .join(format!("mothref-latency-{}", moth_scene::Uuid::now_v7()));
                let board = Document::with_storage(
                    Arc::new(moth_platform::DesktopStorage::in_directory(root.clone())),
                    Arc::new(|| {}),
                    false,
                )
                .unwrap();
                let mut workspace = Workspace::new(board, Arc::new(|| {}));
                workspace.library = false;
                let context = egui::Context::default();
                moth_ui::theme(&context, &moth_ui::Tokens::LIGHT);
                let settings = Settings {
                    auto_arrange: true,
                    ..Settings::default()
                };
                let registry = Registry::default();
                let mut modal = Modal::default();
                let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../images/foxes/fox-in-snow.jpg");
                let start = Instant::now();
                for _ in 0..count {
                    workspace.import(path.clone(), moth_io::ImageFormat::Rgba8);
                }
                workspace.board.intake.burst.files_received();
                let mut first = None;
                let mut all = None;
                let arranged = loop {
                    workspace.pump(Pump {
                        format: moth_io::ImageFormat::Rgba8,
                        cursor: None,
                        fallback: [0.; 2],
                        upload: &mut |_| {
                            first.get_or_insert(start.elapsed());
                        },
                        events: Vec::new(),
                    });
                    if workspace.board.scene.len() == count && workspace.board.idle() {
                        all.get_or_insert(start.elapsed());
                    }
                    let mut ready = false;
                    let mut output = context.run_ui(Default::default(), |ui| {
                        ready = modal.show(ui, &workspace, &settings, &[], &registry)
                            .iter().any(|intent| matches!(intent, Intent::Arrange(_, ids) if ids.len() == count));
                    });
                    output.textures_delta.clear();
                    if ready {
                        break start.elapsed();
                    }
                    assert!(
                        start.elapsed() < Duration::from_secs(20),
                        "import did not finish: {} of {count}, {}",
                        workspace.board.scene.len(),
                        workspace.board.notices.message.render(moth_ui::locale())
                    );
                    std::thread::sleep(Duration::from_millis(1));
                };
                let all = all.unwrap();
                writeln!(
                    report,
                    "{count},{run},{:.3},{:.3},{:.3},{:.3}",
                    first.unwrap().as_secs_f64() * 1000.,
                    all.as_secs_f64() * 1000.,
                    arranged.as_secs_f64() * 1000.,
                    (arranged - all).as_secs_f64() * 1000.
                )
                .unwrap();
                workspace.board.boards.finish().unwrap();
                std::fs::remove_dir_all(root).unwrap();
            }
        }
        std::fs::write("/tmp/mothref-import-latency.csv", report).unwrap();
    }
}
