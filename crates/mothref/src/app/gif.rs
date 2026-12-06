// SPDX-License-Identifier: GPL-3.0-or-later
//! Playback belongs to the board. Selection only determines which controls are shown.
use super::{App, Intent, bindings::Action};
use crossbeam_channel::{Receiver, Sender};
use moth_format::{Handle, Storage};
use moth_io::{DecodeError, Decoded, gif_animation};
use moth_platform::{ClipboardRequest, DesktopStorage};
use moth_scene::{BlobId, Item, Uuid};
use moth_ui::{Text, icons, icons::Icon, text};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    document: Uuid,
    item: Uuid,
    hash: BlobId,
    handle: Handle,
}

const JOBS_PER_BATCH: usize = 128;
const PROBES_PER_BATCH: usize = 32;
const FRAME_BYTES_PER_BATCH: u64 = 16 * 1024 * 1024;
const SOURCE_PIXELS_PER_BATCH: u64 = 8 * 1024 * 1024;
const FRAME_CACHE_BYTES: u64 = 64 * 1024 * 1024;
/// Bound for parked compositor canvases on the decode threads. A fixed count of
/// four forced every GIF past the fourth to replay from frame zero on each tick;
/// a byte budget instead keeps one reader per animating GIF up to this much
/// memory — 256 MiB holds two dozen 1080p canvases. Released when idle.
const READER_CACHE_BYTES: u64 = 256 * 1024 * 1024;
/// Canvases this small survive a whole-clip prime (the prime itself may need admission).
const SMALL_CANVAS_BYTES: u64 = 512 * 512 * 4;

/// Decode threads per window: like the decode pool, one below the core count but
/// never more than four. Each thread owns a share of the reader budget, so total
/// decoder memory stays bounded no matter how many threads run.
fn gif_threads() -> usize {
    std::thread::available_parallelism()
        .map(|cores| cores.get().saturating_sub(1).max(1))
        .unwrap_or(1)
        .min(4)
}

/// Every GIF decodes on one fixed thread so its sequential reader never races.
fn shard(item: Uuid, threads: usize) -> usize {
    (item.as_u128() % threads as u128) as usize
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Preview {
    side: u32,
    sharp: bool,
}

impl Preview {
    fn estimated_bytes(self) -> u64 {
        // RGBA pixels plus the whole mip pyramid.
        u64::from(self.side).pow(2) * 16 / 3
    }
}

/// A pyramid at `have` already contains every mip of `want`: the renderer picks
/// the level it needs, so zooming out (or within one size class) needs no decode.
/// A different filter only matters when the sides are equal.
fn covered(have: Preview, want: Preview) -> bool {
    have.side > want.side || (have.side == want.side && have.sharp == want.sharp)
}

#[derive(Clone, Copy)]
enum Job {
    Probe {
        autoplay: bool,
    },
    Frame {
        index: usize,
        key: BlobId,
        preview: Preview,
        epoch: u32,
        prime: Option<(BlobId, usize)>,
    },
}

struct Work {
    storage: Arc<DesktopStorage>,
    jobs: Vec<(Identity, Job)>,
}

enum Output {
    Timeline(Option<Timeline>),
    Frame(Decoded),
    Clip(Vec<Decoded>),
}

type Reply = (Identity, Job, Result<Output, DecodeError>);

/// Parked compositor canvases so sequential GIF frames decode forward instead of
/// replaying from the first frame. Bounded by canvas bytes with least-recently-used
/// eviction, so every animating GIF keeps its reader up to the budget.
struct ReaderCache {
    entries: VecDeque<((Uuid, Handle), gif_animation::Reader, u64)>,
    bytes: u64,
    budget: u64,
}

impl ReaderCache {
    fn new(budget: u64) -> Self {
        Self {
            entries: VecDeque::new(),
            bytes: 0,
            budget,
        }
    }

    fn take(&mut self, identity: (Uuid, Handle)) -> gif_animation::Reader {
        self.entries
            .iter()
            .position(|(id, _, _)| *id == identity)
            .and_then(|position| {
                let (_, reader, bytes) = self.entries.remove(position)?;
                self.bytes -= bytes;
                Some(reader)
            })
            .unwrap_or_default()
    }

    fn park(&mut self, identity: (Uuid, Handle), reader: gif_animation::Reader, bytes: u64) {
        if bytes > self.budget {
            return;
        }
        while self.bytes + bytes > self.budget {
            let (_, _, dropped) = self
                .entries
                .pop_front()
                .expect("cache is over budget, so at least one entry remains");
            self.bytes -= dropped;
        }
        self.entries.push_back((identity, reader, bytes));
        self.bytes += bytes;
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    /// Frees room for a whole-clip prime by dropping canvases above [`SMALL_CANVAS_BYTES`].
    fn retain_small(&mut self) {
        self.entries
            .retain(|(_, _, bytes)| *bytes <= SMALL_CANVAS_BYTES);
        self.bytes = self.entries.iter().map(|(_, _, bytes)| *bytes).sum();
    }
}

struct Worker {
    send: Sender<Work>,
    receive: Receiver<Vec<Reply>>,
    busy: bool,
}

impl Worker {
    fn new(wake: Arc<dyn Fn() + Send + Sync>, budget: u64, index: usize) -> std::io::Result<Self> {
        let (send, jobs) = crossbeam_channel::bounded::<Work>(1);
        let (results, receive) = crossbeam_channel::bounded(1);
        std::thread::Builder::new()
            .name(format!("gif-player-{index}"))
            .spawn(move || {
                let mut readers = ReaderCache::new(budget);
                loop {
                    let work = match jobs.recv_timeout(Duration::from_secs(1)) {
                        Ok(work) => work,
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                            readers.clear();
                            match jobs.recv() {
                                Ok(work) => work,
                                Err(_) => break,
                            }
                        }
                        Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                    };
                    let storage = work.storage.as_ref();
                    let mut replies = Vec::with_capacity(work.jobs.len());
                    for (source, job) in work.jobs {
                        let handle = source.handle;
                        let result = match job {
                            Job::Probe { .. } => gif_animation::timeline(storage, handle)
                                .map(|timeline| Output::Timeline(timeline.map(Timeline::new))),
                            Job::Frame {
                                preview,
                                prime: Some((key, count)),
                                ..
                            } => {
                                // One pass through disposal and compositing. Drop
                                // large parked canvases before acquiring admission.
                                readers.retain_small();
                                prime_clip(storage, handle, key, count, preview).map(Output::Clip)
                            }
                            Job::Frame {
                                index,
                                key,
                                preview,
                                ..
                            } => {
                                let identity = (source.document, handle);
                                let mut reader = readers.take(identity);
                                reader.frame(storage, handle, index).map(|frame| {
                                    let bytes =
                                        u64::from(frame.width()) * u64::from(frame.height()) * 4;
                                    readers.park(identity, reader, bytes);
                                    Output::Frame(gif_animation::preview(
                                        frame,
                                        key,
                                        preview.side,
                                        preview.sharp,
                                    ))
                                })
                            }
                        };
                        replies.push((source, job, result));
                    }
                    if results.send(replies).is_err() {
                        break;
                    }
                    wake();
                }
            })?;
        Ok(Self {
            send,
            receive,
            busy: false,
        })
    }
}

/// One bounded batch in flight per decode thread, shared by the window's tabs.
#[derive(Default)]
pub(super) struct Decoder {
    workers: Vec<Worker>,
}

/// Cumulative end times in GIF ticks (10 ms). The format's delay and frame limits fit u32.
struct Timeline(Box<[u32]>);

impl Timeline {
    fn new(delays: Vec<Duration>) -> Self {
        let mut end = 0;
        Self(
            delays
                .into_iter()
                .map(|delay| {
                    end += (delay.as_millis() / 10) as u32;
                    end
                })
                .collect(),
        )
    }

    fn len(&self) -> usize {
        self.0.len()
    }
}

struct FrameCache {
    preview: Preview,
    keys: Box<[BlobId]>,
    primed: bool,
}

fn frame_key(key: BlobId, index: usize) -> BlobId {
    let mut identity = [0; 36];
    identity[..32].copy_from_slice(key.as_bytes());
    identity[32..].copy_from_slice(&(index as u32).to_le_bytes());
    moth_io::content_hash(&identity)
}

fn prime_clip(
    storage: &dyn Storage,
    handle: Handle,
    key: BlobId,
    count: usize,
    preview: Preview,
) -> Result<Vec<Decoded>, DecodeError> {
    let mut reader = gif_animation::Reader::default();
    (0..count)
        .map(|index| {
            let frame = reader.frame(storage, handle, index)?;
            Ok(gif_animation::preview(
                frame,
                frame_key(key, index),
                preview.side,
                preview.sharp,
            ))
        })
        .collect()
}

struct Playback {
    key: BlobId,
    hash: BlobId,
    timeline: Timeline,
    wanted: usize,
    displayed: Option<(usize, Preview, BlobId)>,
    cache: Option<FrameCache>,
    cache_refused: Option<Preview>,
    playing: bool,
    repeat: bool,
    speed: f32,
    step: usize,
    clock: Option<(Instant, usize)>,
    deadline: Option<Instant>,
    epoch: u32,
    last_request: Option<Instant>,
    blocked: bool,
}

impl Playback {
    fn new(hash: BlobId, timeline: Timeline, autoplay: bool) -> Self {
        Self {
            key: moth_io::content_hash(Uuid::now_v7().as_bytes()),
            hash,
            timeline,
            wanted: 0,
            displayed: None,
            cache: None,
            cache_refused: None,
            playing: autoplay,
            repeat: true,
            speed: 1.,
            step: 1,
            clock: None,
            deadline: None,
            epoch: 0,
            last_request: None,
            blocked: false,
        }
    }

    fn play_pause(&mut self) {
        self.playing = !self.playing;
        let mut index = self.wanted;
        if self.playing && !self.repeat && index + 1 == self.timeline.len() {
            index = 0;
        } else if !self.playing
            && let Some((displayed, _, _)) = self.displayed
        {
            index = displayed;
        }
        self.seek(index);
    }

    fn seek(&mut self, index: usize) {
        self.wanted = index.min(self.timeline.len() - 1);
        self.clock = None;
        self.deadline = None;
        self.epoch = self.epoch.wrapping_add(1);
        self.blocked = false;
    }

    fn tick(&mut self, now: Instant) {
        if !self.playing || self.displayed.is_none() {
            return;
        }
        let (start, first) = *self.clock.get_or_insert((now, self.wanted));
        let offset = if first == 0 {
            0
        } else {
            u64::from(self.timeline.0[first - 1])
        };
        let speed = f64::from(self.speed);
        let elapsed = now.saturating_duration_since(start).mul_f64(speed)
            + Duration::from_millis(offset * 10);
        let ticks = (elapsed.as_millis() / 10) as u64;
        let total = u64::from(self.timeline.0[self.timeline.len() - 1]);
        if !self.repeat && ticks >= total {
            self.wanted = self.timeline.len() - 1;
            self.playing = false;
            self.deadline = None;
            self.clock = None;
            return;
        }
        let within_loop = (ticks % total) as u32;
        self.wanted = self.timeline.0.partition_point(|end| *end <= within_loop);
        let next = ticks - u64::from(within_loop) + u64::from(self.timeline.0[self.wanted]);
        self.deadline = Some(start + Duration::from_millis((next - offset) * 10).div_f64(speed));
    }

    /// Keys of the cached frames when the cache exactly matches `preview`, the
    /// single transient slot otherwise. Exactness validates worker replies, so a
    /// stale decode from a previous zoom can never overwrite new frames.
    fn texture_key(&self, index: usize, preview: Preview) -> BlobId {
        self.cache
            .as_ref()
            .filter(|cache| cache.preview == preview)
            .map_or(self.key, |cache| cache.keys[index])
    }

    /// Key of the resident texture that can show `preview`: cached frames when
    /// the cache covers it, the transient slot otherwise. Reusing a larger
    /// pyramid lets the renderer pick the mip instead of re-decoding on zoom.
    fn shown_key(&self, index: usize, preview: Preview) -> BlobId {
        self.cache
            .as_ref()
            .filter(|cache| covered(cache.preview, preview))
            .map_or(self.key, |cache| cache.keys[index])
    }

    fn release_cache(&mut self, registry: &mut moth_render::Registry) {
        if let Some(cache) = self.cache.take() {
            registry.release_animations(&cache.keys);
        }
    }

    fn prepare_cache(
        &mut self,
        registry: &mut moth_render::Registry,
        preview: Preview,
        budget: u64,
    ) {
        // Keep only small, short clips in full. Dividing by the visible working
        // set bounds this cache, and the registry still enforces the VRAM limit.
        let frames = self.timeline.len();
        let fits = frames <= 32
            && preview.estimated_bytes() * frames as u64 <= budget.min(FRAME_BYTES_PER_BATCH)
            && self.cache_refused != Some(preview);
        if self
            .cache
            .as_ref()
            .is_some_and(|cache| covered(cache.preview, preview))
            && fits
        {
            // Zooming out keeps the larger cached pyramids: they already contain
            // the smaller mips, and rebuilding would re-decode the whole clip.
            return;
        }
        self.release_cache(registry);
        if fits {
            let keys = (0..frames)
                .map(|index| frame_key(self.key, index))
                .collect();
            if registry.resident(self.key, 1) {
                registry.release_animation(self.key);
            }
            self.cache = Some(FrameCache {
                preview,
                keys,
                primed: false,
            });
        }
    }

    fn release_textures(&mut self, registry: &mut moth_render::Registry) {
        self.release_cache(registry);
        self.cache_refused = None;
        if registry.resident(self.key, 1) {
            registry.release_animation(self.key);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Still {
    id: Uuid,
    frame: usize,
}

/// Only playback controls and the last frame's timing are retained per GIF.
#[derive(Default)]
pub(super) struct Player {
    pub(super) inserted: VecDeque<Uuid>,
    playbacks: HashMap<Uuid, Playback>,
    selected: Option<Uuid>,
    last_static: Option<Identity>,
    /// Items a probe already found non-animated, so opening a large board does
    /// not re-read them every tick.
    static_items: HashSet<Uuid>,
}

impl Player {
    pub(super) fn inserted(&mut self, id: Uuid) {
        self.inserted.push_back(id);
    }

    fn select(&mut self, selection: &HashSet<Uuid>, show_canvas: bool) {
        self.selected = (show_canvas && selection.len() == 1)
            .then(|| selection.iter().next().copied())
            .flatten();
    }

    fn playback(&self) -> Option<&Playback> {
        self.playbacks.get(&self.selected?)
    }

    fn playback_mut(&mut self) -> Option<&mut Playback> {
        self.playbacks.get_mut(&self.selected?)
    }

    fn still(&self) -> Option<Still> {
        Some(Still {
            id: self.selected?,
            frame: self.playback()?.displayed?.0,
        })
    }

    pub(super) fn show(
        &self,
        ui: &egui::Ui,
        item: &Item,
        camera: moth_scene::Camera,
        viewport: egui::Rect,
        enabled: &[bool],
    ) -> Vec<Intent> {
        let mut intents = Vec::new();
        let Some(playback) = self.playback() else {
            return intents;
        };
        if self.selected != Some(item.id) || !viewport.is_finite() || !viewport.is_positive() {
            return intents;
        }
        let image = player_bounds(item, camera).intersect(viewport);
        if !image.is_finite() || !image.is_positive() {
            return intents;
        }
        let tokens = moth_ui::tokens(ui.ctx());
        let margin = f32::from(tokens.space_xs);
        let inset = image.shrink(f32::from(tokens.space_s));
        let button = if ui.ctx().content_rect().width() < 600. {
            44.
        } else {
            36.
        };
        let row_gap = ui.spacing().item_spacing.y;
        let horizontal_gap = ui.spacing().item_spacing.x;
        let available = inset.width() - margin * 2.;
        let full = available >= button * 5. + horizontal_gap * 5. + 60.;
        let compact = available >= button * 3. + horizontal_gap * 2.;
        let slider = inset.height() >= button * 1.8 + margin * 2.;
        let height = button
            + margin * 2.
            + if slider {
                ui.spacing().interact_size.y + row_gap
            } else {
                0.
            };
        if available < button || inset.height() < height {
            return intents;
        }
        let width = if full {
            available.min(320.)
        } else if compact {
            available.min(button * 3. + horizontal_gap * 2.)
        } else {
            button
        };
        egui::Area::new(egui::Id::unique("gif_player"))
            .fixed_pos(egui::pos2(inset.center().x, inset.bottom()))
            .pivot(egui::Align2::CENTER_BOTTOM)
            .order(egui::Order::Foreground)
            .constrain_to(inset)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(tokens.theater.gamma_multiply(0.82))
                    .corner_radius(tokens.radius_m)
                    .inner_margin(egui::Margin::same(tokens.space_xs as i8))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        if slider && compact {
                            let mut frame = playback.wanted + 1;
                            ui.scope(|ui| {
                                ui.spacing_mut().slider_width = width;
                                ui.spacing_mut().interact_size.y *= 0.65;
                                ui.spacing_mut().slider_rail_height =
                                    f32::from(tokens.space_tight) * 2.;
                                let visuals = ui.visuals_mut();
                                visuals.widgets.inactive.bg_fill =
                                    tokens.on_theater.gamma_multiply(0.28);
                                for state in [
                                    &mut visuals.widgets.inactive,
                                    &mut visuals.widgets.hovered,
                                    &mut visuals.widgets.active,
                                ] {
                                    state.fg_stroke = egui::Stroke::new(1., tokens.on_theater);
                                }
                                visuals.widgets.hovered.bg_fill = tokens.on_theater;
                                visuals.widgets.active.bg_fill = tokens.on_theater;
                                visuals.selection.bg_fill = tokens.on_theater;
                                if ui
                                    .add(
                                        egui::Slider::new(&mut frame, 1..=playback.timeline.len())
                                            .show_value(false)
                                            .handle_shape(egui::style::HandleShape::Circle)
                                            .trailing_fill(true),
                                    )
                                    .on_hover_text(text(Text::GifFrame))
                                    .changed()
                                {
                                    intents.push(Intent::GifSeek(frame - 1));
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            if full {
                                self.transport_button(
                                    ui,
                                    Action::GifPrevious,
                                    Icon::Previous,
                                    enabled,
                                    &mut intents,
                                );
                            }
                            self.transport_button(
                                ui,
                                Action::GifPlay,
                                if playback.playing {
                                    Icon::Pause
                                } else {
                                    Icon::Play
                                },
                                enabled,
                                &mut intents,
                            );
                            if full {
                                self.transport_button(
                                    ui,
                                    Action::GifNext,
                                    Icon::Next,
                                    enabled,
                                    &mut intents,
                                );
                                ui.colored_label(
                                    tokens.on_theater,
                                    format!(
                                        "{} / {}",
                                        playback.wanted + 1,
                                        playback.timeline.len()
                                    ),
                                );
                            }
                            if compact {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let more = icons::theater_button(
                                            ui,
                                            Icon::More,
                                            text(Text::More),
                                            false,
                                            true,
                                        );
                                        egui::Popup::menu(&more)
                                            .align(egui::RectAlign::TOP_END)
                                            .show(|ui| {
                                                self.options(ui, enabled, &mut intents, full)
                                            });
                                        self.transport_button(
                                            ui,
                                            Action::GifLoop,
                                            Icon::Repeat,
                                            enabled,
                                            &mut intents,
                                        );
                                    },
                                );
                            }
                        });
                    });
            });
        intents
    }

    fn transport_button(
        &self,
        ui: &mut egui::Ui,
        action: Action,
        icon: Icon,
        enabled: &[bool],
        intents: &mut Vec<Intent>,
    ) {
        let Some(playback) = self.playback() else {
            return;
        };
        let label = if action == Action::GifPlay && playback.playing {
            Text::GifPause
        } else {
            action.label()
        };
        if icons::theater_button(
            ui,
            icon,
            text(label),
            action == Action::GifLoop && playback.repeat,
            enabled[action as usize],
        )
        .clicked()
        {
            intents.push(Intent::Action(action));
        }
    }

    fn options(&self, ui: &mut egui::Ui, enabled: &[bool], intents: &mut Vec<Intent>, full: bool) {
        let Some(playback) = self.playback() else {
            return;
        };
        if !full {
            ui.horizontal(|ui| {
                self.transport_button(ui, Action::GifPrevious, Icon::Previous, enabled, intents);
                ui.label(format!(
                    "{} / {}",
                    playback.wanted + 1,
                    playback.timeline.len()
                ));
                self.transport_button(ui, Action::GifNext, Icon::Next, enabled, intents);
            });
            ui.separator();
        }
        ui.label(text(Text::GifSpeed));
        ui.horizontal(|ui| {
            let mut speed = playback.speed;
            for value in [0.25, 0.5, 1., 1.5, 2.] {
                ui.selectable_value(&mut speed, value, format!("{value}×"));
            }
            if speed != playback.speed {
                intents.push(Intent::GifSpeed(speed));
            }
        });
        ui.label(text(Text::GifStep));
        ui.horizontal(|ui| {
            let mut step = playback.step;
            for value in [1, 2, 4, 5] {
                ui.selectable_value(&mut step, value, value.to_string());
            }
            if step != playback.step {
                intents.push(Intent::GifStep(step));
            }
        });
        ui.separator();
        for action in [Action::GifCopy, Action::GifAdd] {
            let mut button = egui::Button::new(text(action.label())).frame(false);
            if action == Action::GifAdd {
                button = button.sense(egui::Sense::click_and_drag());
            }
            let response = ui.add_enabled(enabled[action as usize], button);
            if response.clicked() {
                intents.push(Intent::Action(action));
                ui.close();
            }
            if action == Action::GifAdd
                && enabled[action as usize]
                && let Some(still) = self.still()
            {
                response.dnd_set_drag_payload(still);
                response.on_hover_text(text(Text::GifDragHint));
            }
        }
    }

    pub(super) fn draw_item(&self, item: &Item, registry: &moth_render::Registry) -> Option<Item> {
        let playback = self.playbacks.get(&item.id)?;
        let (_, _, key) = playback.displayed?;
        if item.blob() != Some(playback.hash) || !registry.resident(key, 1) {
            return None;
        }
        let mut transient = item.clone();
        transient.content = moth_scene::Content::Image(key);
        Some(transient)
    }
}

fn player_bounds(item: &Item, camera: moth_scene::Camera) -> egui::Rect {
    let [x, y] = camera.screen([
        item.rect.x + item.rect.width / 2.,
        item.rect.y + item.rect.height / 2.,
    ]);
    let (sin, cos) = item.transform.rotation.sin_cos();
    let (sin, cos) = (sin.abs(), cos.abs());
    let (w, h) = (item.rect.width, item.rect.height);
    let outer = egui::vec2(cos * w + sin * h, sin * w + cos * h);
    // Fit an upright rectangle inside the rotated image so the overlay never hangs off a corner.
    let fit = (w / (cos * outer.x + sin * outer.y)).min(h / (sin * outer.x + cos * outer.y));
    egui::Rect::from_center_size(egui::pos2(x, y), outer * (fit * camera.zoom))
}

impl App {
    pub(super) fn gif_action_enabled(&self, action: Action) -> bool {
        let board = &self.workspace.board;
        let ready = !self.workspace.library
            && !board.intake.loading
            && board.selection.len() == 1
            && board
                .gif
                .selected
                .is_some_and(|id| board.selection.contains(&id))
            && board.gif.playback().is_some();
        ready
            && match action {
                Action::GifCopy => self.workspace.board.gif.still().is_some(),
                Action::GifAdd => {
                    self.workspace.board.gif.still().is_some()
                        && !self.workspace.board.locked
                        && self.workspace.board.idle()
                }
                _ => true,
            }
    }

    pub(super) fn gif_action(&mut self, action: Action) {
        match action {
            Action::GifCopy => {
                if let Some(still) = self.workspace.board.gif.still() {
                    self.workspace
                        .persist(moth_platform::boards::Request::Export(
                            moth_platform::export::Target::GifClipboard(still.id, still.frame),
                        ));
                }
            }
            Action::GifAdd => {
                if let Some(still) = self.workspace.board.gif.still()
                    && let Some(item) = self.workspace.board.scene.get(still.id)
                {
                    let bounds = item.rect.rotated_envelope(item.transform.rotation);
                    self.add_gif_frame(
                        still,
                        [
                            bounds.upper()[0] + item.rect.width / 2. + 24.,
                            item.rect.y + item.rect.height / 2.,
                        ],
                    );
                }
            }
            _ => {
                let Some(playback) = self.workspace.board.gif.playback_mut() else {
                    return;
                };
                match action {
                    Action::GifPrevious => {
                        playback.seek(playback.wanted.saturating_sub(playback.step))
                    }
                    Action::GifNext => playback.seek(playback.wanted.saturating_add(playback.step)),
                    Action::GifPlay => playback.play_pause(),
                    Action::GifLoop => {
                        playback.repeat = !playback.repeat;
                        playback.seek(playback.wanted);
                    }
                    _ => unreachable!("GIF action list"),
                }
            }
        }
        self.redraw();
    }

    pub(super) fn gif_seek(&mut self, frame: usize) {
        if let Some(playback) = self.workspace.board.gif.playback_mut() {
            playback.seek(frame);
        }
        self.redraw();
    }

    pub(super) fn gif_speed(&mut self, speed: f32) {
        if let Some(playback) = self.workspace.board.gif.playback_mut() {
            playback.speed = speed;
            playback.seek(playback.wanted);
        }
        self.redraw();
    }

    pub(super) fn gif_step(&mut self, step: usize) {
        if let Some(playback) = self.workspace.board.gif.playback_mut() {
            playback.step = step;
        }
        self.redraw();
    }

    pub(super) fn add_gif_frame(&mut self, still: Still, point: [f32; 2]) {
        let board = &mut self.workspace.board;
        if board.locked || self.workspace.library || !board.idle() {
            return;
        }
        let Ok(handle) = moth_platform::export::gif_source(&board.scene, &board.sources, still.id)
        else {
            return;
        };
        if board
            .clipboard()
            .requests
            .try_send(ClipboardRequest::GifFrame(handle, still.frame, point))
            .is_ok()
        {
            board.intake.pasting += 1;
        } else {
            board.notices.message = Text::StorageBusy.into();
        }
    }

    pub(super) fn tick_gif(&mut self) {
        let Some(window) = &self.shell.window else {
            return;
        };
        let show_canvas = !self.workspace.library
            && !self.covered_by_preload()
            && self.workspace.board.session.is_none();
        let pixels_per_point = self.shell.context().pixels_per_point();
        let Some(gpu) = &mut self.shell.gpu else {
            return;
        };
        let board = &mut self.workspace.board;
        if board.intake.loading || board.file.discarding || board.file.discarded {
            return;
        }
        let document = board.ui_id();
        let source = |item: Uuid| {
            let hash = board.scene.get(item)?.blob()?;
            Some(Identity {
                document,
                item,
                hash,
                handle: *board.sources.get(&hash)?,
            })
        };
        let visible: HashSet<_> = if show_canvas
            && board.view.viewport.is_finite()
            && board.view.viewport.is_positive()
            && !board.gif.playbacks.is_empty()
        {
            board
                .visible(false)
                .into_iter()
                .map(|item| item.id)
                .collect()
        } else {
            HashSet::new()
        };
        let gif = &mut board.gif;
        gif.select(&board.selection, show_canvas);
        let redraw_floating = |id| {
            for image in &self.window.floating {
                if image.item == id {
                    image.window.request_redraw();
                }
            }
        };

        for worker in &mut self.gif_decoder.workers {
            if !worker.busy {
                continue;
            }
            let Ok(replies) = worker.receive.try_recv() else {
                continue;
            };
            worker.busy = false;
            for (identity, job, result) in replies {
                if document != identity.document {
                    continue;
                }
                if matches!(job, Job::Probe { autoplay: true })
                    && gif.inserted.front() == Some(&identity.item)
                {
                    gif.inserted.pop_front();
                }
                if source(identity.item) != Some(identity) {
                    continue;
                }
                match result {
                    Ok(Output::Timeline(Some(timeline))) => {
                        let autoplay = matches!(job, Job::Probe { autoplay: true });
                        gif.playbacks
                            .entry(identity.item)
                            .or_insert_with(|| Playback::new(identity.hash, timeline, autoplay));
                    }
                    Ok(Output::Timeline(None)) => {
                        gif.static_items.insert(identity.item);
                        if gif.selected == Some(identity.item) {
                            gif.last_static = Some(identity);
                        }
                    }
                    Ok(mut output) => {
                        let Job::Frame {
                            index,
                            key,
                            preview,
                            epoch,
                            prime,
                        } = job
                        else {
                            continue;
                        };
                        let Some(playback) = gif.playbacks.get_mut(&identity.item) else {
                            continue;
                        };
                        if playback.texture_key(index, preview) != key || playback.epoch != epoch {
                            continue;
                        }
                        let (decoded, requested) = match &mut output {
                            Output::Frame(frame) => (std::slice::from_mut(frame), 0),
                            Output::Clip(frames) => (frames.as_mut_slice(), index),
                            Output::Timeline(_) => continue,
                        };
                        let mut uploaded = decoded.iter().all(|frame| {
                            (frame.hash != playback.key && gpu.registry.resident(frame.hash, 1))
                                || gpu
                                    .registry
                                    .upload_animation(&gpu.device, &gpu.queue, frame)
                        });
                        let frame = &mut decoded[requested];
                        if !uploaded && frame.hash != playback.key {
                            // Keep playing with one slot when the whole clip cannot fit.
                            playback.release_cache(&mut gpu.registry);
                            playback.cache_refused = Some(preview);
                            frame.hash = playback.key;
                            uploaded =
                                gpu.registry
                                    .upload_animation(&gpu.device, &gpu.queue, frame);
                        } else if uploaded
                            && prime.is_some()
                            && let Some(cache) = &mut playback.cache
                        {
                            cache.primed = true;
                        }
                        if uploaded {
                            playback.displayed = Some((index, preview, frame.hash));
                            redraw_floating(identity.item);
                        } else {
                            playback.playing = false;
                            playback.blocked = true;
                            playback.deadline = None;
                            board.notices.message = Text::GifVideoMemory.into();
                        }
                    }
                    Err(error) => {
                        tracing::debug!(%error, "could not decode GIF");
                        if let Some(mut playback) = gif.playbacks.remove(&identity.item) {
                            playback.release_textures(&mut gpu.registry);
                        }
                        gif.last_static = Some(identity);
                        board.notices.message = Text::GifFailed.into();
                    }
                }
            }
        }

        let now = Instant::now();
        let canvas_sampling =
            moth_scene::Sampling::from_code(self.settings.sampling + 1).unwrap_or_default();
        let fast_preview = self.settings.gif_fast_preview;
        let visible_animations = visible
            .iter()
            .filter(|id| gif.playbacks.contains_key(id))
            .count()
            + self.window.floating.len();
        let cache_budget = FRAME_CACHE_BYTES / visible_animations.max(1) as u64;
        let threads = self.gif_decoder.workers.len();
        let busy: Vec<bool> = self
            .gif_decoder
            .workers
            .iter()
            .map(|worker| worker.busy)
            .collect();
        let mut frames = Vec::new();
        gif.playbacks.retain(|&id, playback| {
            let Some(source) = source(id).filter(|source| source.hash == playback.hash) else {
                playback.release_textures(&mut gpu.registry);
                return false;
            };
            let on_canvas = visible.contains(&id) || gif.selected == Some(id);
            let floating = self.window.floating.iter().find(|image| image.item == id);
            if !on_canvas && floating.is_none() {
                playback.release_textures(&mut gpu.registry);
                playback.deadline = None;
                return true;
            }
            playback.tick(now);
            if !playback.blocked {
                let item = board.scene.get(id).expect("playback source just resolved");
                let zoom = if on_canvas {
                    board.view.camera.zoom * pixels_per_point
                } else {
                    0.
                };
                let zoom = floating.map_or(zoom, |image| {
                    let size = image.window.inner_size();
                    zoom.max(
                        (size.width as f32 / item.rect.width)
                            .min(size.height as f32 / item.rect.height),
                    )
                });
                let extent =
                    item.rect.width.max(item.rect.height) * item.transform.content_scale * zoom;
                let original = gpu.registry.original_dimensions(source.hash);
                let side = moth_render::preview_side(
                    original.map_or(extent, |[w, h]| extent.min(w.max(h) as f32)),
                );
                let pixel_scale = original.map_or(0., |[w, h]| {
                    (item.rect.width / w as f32).max(item.rect.height / h as f32)
                        * item.transform.content_scale
                        * zoom
                });
                let preview = Preview {
                    side,
                    sharp: fast_preview
                        || item
                            .transform
                            .sampling
                            .nearest(canvas_sampling, pixel_scale),
                };
                playback.prepare_cache(&mut gpu.registry, preview, cache_budget);
                let key = playback.shown_key(playback.wanted, preview);
                // A kept cache at a larger side stays uniform: decode new frames at
                // its own size so replies validate and the pyramids stay consistent.
                let decode_preview = playback
                    .cache
                    .as_ref()
                    .filter(|cache| covered(cache.preview, preview) && cache.preview != preview)
                    .map_or(preview, |cache| cache.preview);
                let displayed = (playback.wanted, decode_preview, key);
                // A matching or larger resident pyramid already shows the frame.
                let resident = gpu.registry.resident(key, preview.side);
                let pixels = original.map_or(1024 * 1024, |[w, h]| u64::from(w) * u64::from(h));
                let prime = playback
                    .cache
                    .as_ref()
                    .filter(|cache| {
                        playback.playing
                            && !cache.primed
                            && pixels * cache.keys.len() as u64 <= SOURCE_PIXELS_PER_BATCH
                    })
                    .map(|cache| (playback.key, cache.keys.len()));
                if key != playback.key && resident && playback.displayed != Some(displayed) {
                    playback.displayed = Some(displayed);
                    redraw_floating(id);
                }
                let shown = playback.displayed.is_some_and(|(index, have, _)| {
                    index == playback.wanted && covered(have, preview)
                });
                if threads == 0
                    || !busy[shard(id, threads)] && (prime.is_some() || !resident || !shown)
                {
                    // Readers are cached per GIF now, so steady-state decode is one
                    // frame per job; prime jobs decode the whole clip.
                    let source_frames = prime.map_or(1, |(_, count)| count);
                    frames.push((
                        playback.last_request,
                        source,
                        pixels * source_frames as u64,
                        Job::Frame {
                            index: playback.wanted,
                            key,
                            preview: decode_preview,
                            epoch: playback.epoch,
                            prime,
                        },
                    ));
                }
            }
            true
        });
        let mut probes: Vec<(Identity, Job)> = Vec::new();
        // Drain newly added originals in order, and leave work in the same batch
        // for visible playbacks. Only the matching reply removes a probe.
        gif.static_items.retain(|&id| source(id).is_some());
        gif.inserted.retain(|&id| {
            source(id).is_some()
                && !gif.playbacks.contains_key(&id)
                && !gif.static_items.contains(&id)
        });
        let autoplay = self.settings.gif_autoplay;
        for identity in gif
            .inserted
            .iter()
            .filter_map(|&id| source(id))
            .take(PROBES_PER_BATCH)
        {
            probes.push((identity, Job::Probe { autoplay }));
        }
        if let Some(identity) = gif.selected.and_then(source)
            && !gif.playbacks.contains_key(&identity.item)
            && gif.last_static != Some(identity)
            && !gif.inserted.contains(&identity.item)
        {
            probes.push((identity, Job::Probe { autoplay: false }));
        }
        if probes.is_empty() && frames.is_empty() {
            return;
        }
        if self.gif_decoder.workers.is_empty() {
            let window = Arc::downgrade(window);
            let wake = Arc::new(move || {
                if let Some(window) = window.upgrade() {
                    window.request_redraw();
                }
            });
            let threads = gif_threads();
            let budget = READER_CACHE_BYTES / threads as u64;
            for index in 0..threads {
                match Worker::new(wake.clone(), budget, index) {
                    Ok(worker) => self.gif_decoder.workers.push(worker),
                    Err(error) => tracing::warn!(%error, "could not start GIF worker"),
                }
            }
            if self.gif_decoder.workers.is_empty() {
                return;
            }
        }
        let threads = self.gif_decoder.workers.len();
        let mut sub_batches: Vec<Vec<(Identity, Job)>> = vec![Vec::new(); threads];
        for (identity, job) in probes {
            sub_batches[shard(identity.item, threads)].push((identity, job));
        }
        frames.sort_unstable_by_key(|(last, source, _, _)| {
            (gif.selected != Some(source.item), *last, source.item)
        });
        let mut bytes = vec![0u64; threads];
        let mut pixels = vec![0u64; threads];
        for (_, identity, source_pixels, job) in frames {
            let Job::Frame { preview, prime, .. } = job else {
                continue;
            };
            let index = shard(identity.item, threads);
            let jobs = &mut sub_batches[index];
            let next_bytes = bytes[index]
                + preview.estimated_bytes() * prime.map_or(1, |(_, count)| count) as u64;
            let next_pixels = pixels[index] + source_pixels;
            if jobs.len() == JOBS_PER_BATCH
                || (bytes[index] != 0
                    && (next_bytes > FRAME_BYTES_PER_BATCH
                        || next_pixels > SOURCE_PIXELS_PER_BATCH))
            {
                // This thread's batch is full; the frame waits for the next tick.
                continue;
            }
            bytes[index] = next_bytes;
            pixels[index] = next_pixels;
            jobs.push((identity, job));
        }
        for jobs in &sub_batches {
            for (identity, job) in jobs {
                if matches!(job, Job::Frame { .. })
                    && let Some(playback) = gif.playbacks.get_mut(&identity.item)
                {
                    playback.last_request = Some(now);
                }
            }
        }
        let storage = board.storage().clone();
        for (index, jobs) in sub_batches.into_iter().enumerate() {
            if jobs.is_empty() {
                continue;
            }
            let worker = &mut self.gif_decoder.workers[index];
            if worker.busy {
                continue;
            }
            worker.busy = worker
                .send
                .try_send(Work {
                    storage: storage.clone(),
                    jobs,
                })
                .is_ok();
        }
    }

    /// Merge the GIF wake after rendering establishes egui's own deadline.
    pub(super) fn schedule_gif(&mut self) {
        if let Some(deadline) = self
            .workspace
            .board
            .gif
            .playbacks
            .values()
            .filter(|playback| playback.playing)
            .filter_map(|playback| playback.deadline)
            .min()
        {
            self.shell.deadline = Some(
                self.shell
                    .deadline
                    .map_or(deadline, |next| next.min(deadline)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priming_a_short_clip_opens_the_original_once() {
        use std::{
            io,
            sync::atomic::{AtomicUsize, Ordering},
        };

        #[derive(Default)]
        struct Original(AtomicUsize);
        impl Storage for Original {
            fn open(&self, _: Handle) -> io::Result<Box<dyn moth_format::ReadSeek>> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Ok(Box::new(io::Cursor::new(include_bytes!(
                    "../../../moth-io/tests/fixtures/animated.gif"
                ))))
            }
            fn append(&self, _: Handle) -> io::Result<Box<dyn io::Write + Send>> {
                Err(io::ErrorKind::Unsupported.into())
            }
            fn sync(&self, _: Handle) -> io::Result<()> {
                Err(io::ErrorKind::Unsupported.into())
            }
        }
        let original = Original::default();
        let key = moth_io::content_hash(b"clip");
        let frames = prime_clip(&original, Handle(1), key, 4, preview()).unwrap();
        assert_eq!(original.0.load(Ordering::Relaxed), 1);
        assert_eq!(frames.len(), 4);
        for (index, frame) in frames.into_iter().enumerate() {
            assert_eq!(frame.hash, frame_key(key, index));
        }
    }

    #[test]
    fn player_stays_inside_a_rotated_image() {
        let rect = moth_scene::Rect {
            x: 10.,
            y: 20.,
            width: 240.,
            height: 130.,
        };
        let mut item = Item::image(moth_io::content_hash(b"image"), rect, None);
        item.transform.rotation = 0.7;
        let bounds = player_bounds(&item, moth_scene::Camera::default());
        let (sin, cos) = item.transform.rotation.sin_cos();
        for x in [bounds.left(), bounds.right()] {
            for y in [bounds.top(), bounds.bottom()] {
                let [dx, dy] = [x - bounds.center().x, y - bounds.center().y];
                assert!((cos * dx + sin * dy).abs() <= rect.width / 2. + 0.001);
                assert!((-sin * dx + cos * dy).abs() <= rect.height / 2. + 0.001);
            }
        }
    }

    #[test]
    fn player_follows_the_uncommitted_drag_preview() {
        let hash = moth_io::content_hash(b"gif");
        let source = Item::image(
            hash,
            moth_scene::Rect {
                x: 40.,
                y: 40.,
                width: 220.,
                height: 130.,
            },
            None,
        );
        let mut player = Player::default();
        player.select(&HashSet::from([source.id]), true);
        player.playbacks.insert(source.id, playback(hash, false));
        let camera = moth_scene::Camera {
            zoom: 2.,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 600.));
        let show = |item: &Item| {
            // Give the area a sizing pass before reading its position.
            for _ in 0..2 {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(viewport),
                        ..Default::default()
                    },
                    |ui| {
                        player.show(
                            ui,
                            item,
                            camera,
                            viewport,
                            &[true; super::super::bindings::ACTIONS.len()],
                        );
                    },
                );
                output.textures_delta.clear();
            }
            ctx.memory(|memory| memory.area_rect(egui::Id::unique("gif_player")))
                .unwrap()
        };
        let initial = show(&source);
        let delta = egui::vec2(120., 80.);
        let preview = super::super::motion::DragMotion::default().preview(
            &source,
            Some(([100., 100.], [100. + delta.x, 100. + delta.y], false)),
            camera.zoom,
            true,
        );
        assert_eq!(show(&preview), initial.translate(delta));
        assert_eq!(source.rect.x, 40.);
    }

    fn playback(hash: BlobId, autoplay: bool) -> Playback {
        Playback::new(
            hash,
            Timeline::new(vec![Duration::from_millis(50); 3]),
            autoplay,
        )
    }

    fn preview() -> Preview {
        Preview {
            side: 16,
            sharp: false,
        }
    }

    #[test]
    fn loop_timing_does_not_accumulate_late_decodes() {
        let start = Instant::now();
        let mut gif = playback(moth_io::content_hash(b"GIF"), true);
        assert!(gif.playing && gif.repeat);
        gif.displayed = Some((0, preview(), gif.key));
        gif.tick(start);
        assert_eq!(gif.deadline, Some(start + Duration::from_millis(50)));

        // No new frame was uploaded at either of the first two deadlines.
        gif.tick(start + Duration::from_millis(120));
        assert_eq!(gif.wanted, 2);
        assert_eq!(gif.deadline, Some(start + Duration::from_millis(150)));

        gif.tick(start + Duration::from_millis(165));
        assert_eq!(gif.wanted, 0);
        assert_eq!(gif.deadline, Some(start + Duration::from_millis(200)));

        gif.repeat = false;
        gif.seek(2);
        gif.tick(start);
        gif.tick(start + Duration::from_millis(50));
        assert_eq!(gif.wanted, 2);
        assert!(!gif.playing);
        gif.displayed = Some((2, preview(), gif.key));
        gif.play_pause();
        assert_eq!(gif.wanted, 0);
        assert!(gif.playing);
    }

    #[test]
    fn play_continues_when_selection_moves_to_another_gif_or_clears() {
        let mut player = Player::default();
        let first = Uuid::now_v7();
        let second = Uuid::now_v7();
        let hash = moth_io::content_hash(b"GIF");
        player.playbacks.insert(first, playback(hash, false));
        player.playbacks.insert(second, playback(hash, true));

        player.select(&HashSet::from([first]), true);
        let playback = player.playback_mut().unwrap();
        playback.play_pause();
        let delay = Duration::from_millis(50);
        let now = Instant::now();
        playback.displayed = Some((0, preview(), playback.key));
        playback.tick(now);

        player.select(&HashSet::from([second]), true);
        assert_eq!(player.playback().unwrap().wanted, 0);
        player.select(&HashSet::new(), true);
        assert!(player.playback().is_none());
        let playback = player.playbacks.get_mut(&first).unwrap();
        playback.tick(now + delay);
        assert!(playback.playing);
        assert_eq!(playback.wanted, 1);
    }

    #[test]
    fn reader_cache_evicts_least_recently_used_within_a_byte_budget() {
        const MB: u64 = 1024 * 1024;
        let mut cache = ReaderCache::new(64 * MB);
        let handle = Handle(0);
        fn park(cache: &mut ReaderCache, handle: Handle, bytes: u64) -> (Uuid, Handle) {
            let id = (Uuid::now_v7(), handle);
            cache.park(id, gif_animation::Reader::default(), bytes);
            id
        }

        let first = park(&mut cache, handle, 32 * MB);
        let second = park(&mut cache, handle, 32 * MB);
        assert_eq!(cache.bytes, 64 * MB);

        // Over budget: the least recently used (first) is evicted, second survives.
        let third = park(&mut cache, handle, 32 * MB);
        assert_eq!(cache.bytes, 64 * MB);
        cache.take(second);
        assert_eq!(cache.bytes, 32 * MB);
        cache.take(first);
        assert_eq!(cache.bytes, 32 * MB, "first was already evicted");
        let _ = third;
    }

    #[test]
    fn a_canvas_larger_than_the_budget_is_not_parked() {
        let mut cache = ReaderCache::new(READER_CACHE_BYTES);
        let id = (Uuid::now_v7(), Handle(0));
        cache.park(id, gif_animation::Reader::default(), READER_CACHE_BYTES + 1);
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn shard_is_stable_and_within_range() {
        let id = Uuid::now_v7();
        for threads in 1..=4 {
            let index = shard(id, threads);
            assert!(index < threads);
            assert_eq!(shard(id, threads), index, "sharding is deterministic");
        }
    }

    #[test]
    fn a_larger_pyramid_covers_a_smaller_preview() {
        let preview = |side, sharp| Preview { side, sharp };
        assert!(covered(preview(1024, false), preview(512, false)));
        assert!(
            covered(preview(1024, true), preview(512, false)),
            "lower mips inherit the filter; only the same side needs it to match"
        );
        assert!(!covered(preview(512, false), preview(1024, false)));
        assert!(covered(preview(512, false), preview(512, false)));
        assert!(!covered(preview(512, true), preview(512, false)));
    }

    #[test]
    fn zoom_out_reuses_cached_frames_but_replies_stay_exact() {
        let mut gif = playback(moth_io::content_hash(b"GIF"), false);
        let keys: Box<[BlobId]> = (0..3).map(|index| frame_key(gif.key, index)).collect();
        gif.cache = Some(FrameCache {
            preview: Preview {
                side: 1024,
                sharp: false,
            },
            keys,
            primed: true,
        });
        let out = Preview {
            side: 512,
            sharp: false,
        };
        assert_eq!(
            gif.shown_key(0, out),
            frame_key(gif.key, 0),
            "the cached pyramid already contains the smaller mips"
        );
        assert_eq!(
            gif.texture_key(0, out),
            gif.key,
            "reply validation still requires an exact match"
        );
    }
}
