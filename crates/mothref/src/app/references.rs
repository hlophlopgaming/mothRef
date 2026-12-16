// SPDX-License-Identifier: GPL-3.0-or-later
//! Search, camera history and temporary views belong to the tab, never the scene.
use super::*;
use bindings::Action::{self, *};
use moth_platform::library::references::{Bookmark, References};
use moth_scene::ImageMark;
use moth_ui::{Text, text};
use std::collections::VecDeque;
mod preview;
use preview::{CompareView, Textures};

const SAVE: [Action; 9] = [
    SaveView1, SaveView2, SaveView3, SaveView4, SaveView5, SaveView6, SaveView7, SaveView8,
    SaveView9,
];
const RECALL: [Action; 9] = [
    RecallView1,
    RecallView2,
    RecallView3,
    RecallView4,
    RecallView5,
    RecallView6,
    RecallView7,
    RecallView8,
    RecallView9,
];

#[derive(Default)]
pub(super) struct State {
    pub data: References,
    pub pending: bool,
    pub saving_view: bool,
    pub failed: bool,
    pub unsaved: bool,
    panel: Option<Action>,
    query: String,
    pub hits: Option<Vec<Uuid>>,
    tag: String,
    mark: Option<ImageMark>,
    focus: bool,
    names: [String; 9],
    draft: String,
    history: History,
    compare: Option<CompareView>,
    pub quick: Option<Uuid>,
    pub held: Option<egui::Key>,
    pub textures: std::cell::RefCell<Textures>,
}
impl State {
    pub fn active(&self) -> bool {
        self.panel.is_some()
    }
    pub fn stage(&self) -> bool {
        self.quick.is_some() || self.compare.is_some()
    }
    pub fn close(&mut self) {
        self.panel = None;
        self.hits = None;
        self.quick = None;
        self.held = None;
        self.compare = None;
        self.textures.get_mut().clear();
    }
    pub fn separate_jump(&mut self) {
        self.history.moved = None;
    }
    pub fn observe(&mut self, camera: Camera) {
        self.history.observe(camera, Instant::now());
    }
}

#[derive(Default)]
struct History {
    back: VecDeque<Camera>,
    forward: Vec<Camera>,
    current: Option<Camera>,
    moved: Option<Instant>,
}
impl History {
    fn observe(&mut self, camera: Camera, now: Instant) {
        let Some(old) = self.current.replace(camera) else {
            return;
        };
        if old.origin == camera.origin && old.zoom == camera.zoom {
            return;
        }
        if self
            .moved
            .is_none_or(|t| now.duration_since(t) > Duration::from_millis(350))
        {
            if self.back.len() >= 100 {
                self.back.pop_front();
            }
            self.back.push_back(old);
        }
        self.forward.clear();
        self.moved = Some(now);
    }
    fn step(&mut self, back: bool) -> Option<Camera> {
        let old = self.current?;
        let next = if back {
            let next = self.back.pop_back()?;
            self.forward.push(old);
            next
        } else {
            let next = self.forward.pop()?;
            self.back.push_back(old);
            next
        };
        self.current = Some(next);
        self.moved = None;
        Some(next)
    }
}
pub(super) fn clean_tags(value: &str) -> String {
    let mut seen = HashSet::new();
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && seen.insert(s.to_lowercase()))
        .collect::<Vec<_>>()
        .join(", ")
}
pub(super) fn matches(
    item: &Item,
    data: &References,
    query: &str,
    tag: &str,
    mark: Option<ImageMark>,
) -> bool {
    if mark.is_some_and(|m| item.blob().is_none() || item.transform.image_mark != m) {
        return false;
    }
    if !tag.is_empty()
        && !data
            .tags
            .get(&item.id.to_string())
            .is_some_and(|tags| tags.split(',').any(|t| t.trim().to_lowercase() == tag))
    {
        return false;
    }
    query.is_empty()
        || item.name.to_lowercase().contains(query)
        || item
            .note()
            .is_some_and(|s| s.to_lowercase().contains(query))
        || item
            .group_style()
            .is_some_and(|g| g.title.to_lowercase().contains(query))
        || matches!(&item.source,Some(moth_scene::Source::Url(url)) if url.to_lowercase().contains(query))
}
impl Document {
    pub(super) fn reference_data(&mut self, data: Option<Box<References>>) {
        if self.file.path.is_empty() {
            if let Some(data) = data {
                self.refs.data = *data;
                self.refs.unsaved = true;
            }
            return;
        }
        let request =
            moth_platform::boards::Request::References(self.file.path.clone().into(), data);
        if self.boards().requests.try_send(request).is_ok() {
            self.intake.in_flight += 1;
            self.refs.pending = true;
        } else {
            self.refs.failed = true;
            self.notices.flash = Some((Text::LocalFailure.into(), false, Instant::now()));
        }
    }
    fn images(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.selection
            .iter()
            .copied()
            .filter(|id| self.scene.get(*id).is_some_and(|i| i.blob().is_some()))
    }
}

impl App {
    pub(super) fn reference_enabled(&self, a: Action) -> bool {
        let b = &self.workspace.board;
        let r = &b.refs;
        let ready = !r.failed && !r.pending && !b.intake.loading;
        match a {
            CloseReferences => r.active(),
            SwapImages | PickPoints | ResetCompare => r.compare.is_some(),
            ApplyTags => ready && r.panel == Some(ImageTags) && clean_tags(&r.draft).len() <= 1024,
            ImageTags => ready && b.images().next().is_some(),
            Compare => b.selection.len() == 2 && b.images().count() == 2,
            HistoryBack => !r.history.back.is_empty(),
            HistoryForward => !r.history.forward.is_empty(),
            Bookmarks => ready,
            _ => {
                if let Some(i) = RECALL.iter().position(|v| *v == a) {
                    ready && r.data.views[i].is_some()
                } else {
                    !SAVE.contains(&a) || ready
                }
            }
        }
    }
    pub(super) fn reference_action(&mut self, a: Action) {
        let b = &mut self.workspace.board;
        let mut target = None;
        if matches!(
            a,
            FindBoard | ImageTags | Bookmarks | Compare | QuickPreview
        ) {
            self.input.held.clear();
            self.input.pending_focus = None;
        }
        match a {
            FindBoard | ImageTags | Bookmarks => {
                b.refs.panel = Some(a);
                b.refs.focus = true;
                b.refs.names = std::array::from_fn(|i| {
                    b.refs.data.views[i]
                        .as_ref()
                        .map(|v| v.name.clone())
                        .unwrap_or_default()
                });
                if a == ImageTags {
                    let mut tags = Vec::new();
                    for id in b.images() {
                        if let Some(s) = b.refs.data.tags.get(&id.to_string()) {
                            tags.push(s.as_str());
                        }
                    }
                    b.refs.draft = clean_tags(&tags.join(", "));
                }
            }
            ApplyTags => {
                let mut data = b.refs.data.clone();
                let value = clean_tags(&b.refs.draft);
                for id in b.images() {
                    if value.is_empty() {
                        data.tags.remove(&id.to_string());
                    } else {
                        data.tags.insert(id.to_string(), value.clone());
                    }
                }
                b.reference_data(Some(Box::new(data)));
                b.refs.close();
            }
            HistoryBack | HistoryForward => target = b.refs.history.step(a == HistoryBack),
            Compare => {
                let mut ids: Vec<_> = b.images().collect();
                ids.sort_by(|x, y| {
                    b.scene
                        .get(*x)
                        .map(|i| &i.z)
                        .cmp(&b.scene.get(*y).map(|i| &i.z))
                });
                if let [left, right] = ids[..] {
                    b.refs.compare = Some(CompareView::new([left, right]));
                    b.refs.panel = Some(a);
                    self.camera_motion.stop();
                }
            }
            SwapImages | PickPoints | ResetCompare => {
                if let Some(c) = &mut b.refs.compare {
                    c.action(a)
                }
            }
            CloseReferences => b.refs.close(),
            QuickPreview => {
                let hit = self
                    .input
                    .cursor
                    .and_then(|p| canvas::hit_at(b, &b.view, p.into(), 0.))
                    .filter(|i| i.blob().is_some())
                    .map(|i| i.id);
                let selected = b.images().next();
                if let Some(id) = hit.or(selected) {
                    b.refs.quick = Some(id);
                    b.refs.panel = Some(a);
                    self.camera_motion.stop();
                } else {
                    b.notices.flash = Some((Text::PreviewHint.into(), false, Instant::now()));
                }
            }
            _ => {
                if let Some(i) = SAVE.iter().position(|v| *v == a) {
                    let mut data = b.refs.data.clone();
                    let name = if b.refs.panel == Some(Bookmarks) {
                        b.refs.names[i].trim().to_owned()
                    } else {
                        data.views[i]
                            .as_ref()
                            .map(|v| v.name.clone())
                            .unwrap_or_default()
                    };
                    let Camera { origin, zoom } = b.view.camera;
                    data.views[i] = Some(Bookmark {
                        name,
                        origin,
                        zoom,
                        size: b.view.viewport.size().into(),
                    });
                    b.reference_data(Some(Box::new(data)));
                    if b.refs.pending {
                        b.refs.saving_view = true;
                    } else if !b.refs.failed {
                        b.notices.flash = Some((Text::BookmarkSaved.into(), true, Instant::now()));
                    }
                } else if let Some(i) = RECALL.iter().position(|v| *v == a)
                    && let Some(view) = &b.refs.data.views[i]
                {
                    target = Some(Camera {
                        origin: view.origin,
                        zoom: view.zoom,
                    });
                    b.refs.close();
                }
            }
        }
        if let Some(camera) = target {
            self.camera_motion.stop();
            b.view.camera = camera;
            b.view.focus_return = None;
            b.view.needs_fit = false;
            b.refs.history.moved = None;
        }
        self.redraw();
    }
}
impl Document {
    pub(super) fn reference_ui(
        &mut self,
        ui: &mut egui::Ui,
        registry: &bindings::Registry,
        out: &mut Vec<Intent>,
    ) {
        let Some(panel) = self.refs.panel else { return };
        if self.refs.quick.is_some() {
            if self.refs.held.is_none() {
                egui::Area::new(egui::Id::unique("close-preview"))
                    .anchor(egui::Align2::RIGHT_TOP, egui::Vec2::ZERO)
                    .show(ui.ctx(), |ui| {
                        if ui.button(text(Text::CloseSummary)).clicked() {
                            out.push(Intent::Action(CloseReferences));
                        }
                    });
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                out.push(Intent::Action(CloseReferences));
            }
            return;
        }
        if self.refs.stage() {
            self.stage(ui, out);
            return;
        }
        let ctx = ui.ctx().clone();
        let size = ctx.content_rect().size();
        let tokens = moth_ui::tokens(&ctx);
        let unit = tokens.space_xl as f32;
        let dialog =
            moth_ui::theme::dialog(&ctx, egui::Id::unique("reference-panel")).show(&ctx, |ui| {
                ui.set_width((unit * 20.).min(size.x * 0.88));
                moth_ui::icons::dialog_title(ui, text(panel.label()));
                if self.refs.failed {
                    ui.label(text(Text::LocalFailure));
                }
                match panel {
                    FindBoard => {
                        let previous_mark = self.refs.mark;
                        let input = ui.add(
                            egui::TextEdit::singleline(&mut self.refs.query)
                                .hint_text(text(Text::Search))
                                .desired_width(f32::INFINITY),
                        );
                        if std::mem::take(&mut self.refs.focus) {
                            input.request_focus();
                        }
                        let mut changed = input.changed();
                        ui.horizontal_wrapped(|ui| {
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.refs.tag)
                                        .hint_text(text(Text::TagFilter))
                                        .desired_width(unit * 6.),
                                )
                                .changed();
                            ui.selectable_value(&mut self.refs.mark, None, text(Text::All));
                            for a in [MarkStar, MarkDiamond, MarkYellow, MarkBlue, MarkGreen] {
                                ui.selectable_value(
                                    &mut self.refs.mark,
                                    a.image_mark(),
                                    text(a.label()),
                                );
                            }
                        });
                        if changed || previous_mark != self.refs.mark || self.refs.hits.is_none() {
                            let tag = self.refs.tag.trim().to_lowercase();
                            let q = self.refs.query.trim().to_lowercase();
                            self.refs.hits = Some(
                                self.scene
                                    .items()
                                    .filter(|item| {
                                        matches(item, &self.refs.data, &q, &tag, self.refs.mark)
                                    })
                                    .map(|item| item.id)
                                    .collect(),
                            );
                        }
                        let results = self.refs.hits.as_deref().unwrap_or_default();
                        if results.is_empty() {
                            ui.label(text(Text::NoBoardResults));
                        }
                        let mut jump = None;
                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            jump = results.first().copied();
                        }
                        egui::ScrollArea::vertical()
                            .max_height(size.y * 0.5)
                            .show_rows(ui, unit, results.len(), |ui, range| {
                                for &id in &results[range] {
                                    let Some(item) = self.scene.get(id) else {
                                        continue;
                                    };
                                    ui.horizontal(|ui| {
                                        let (area, response) = ui.allocate_exact_size(
                                            egui::Vec2::splat(unit),
                                            egui::Sense::click(),
                                        );
                                        self.thumbnail(ui, item.id, area);
                                        let label = groups::row_label(item);
                                        let label = if let Some(tags) =
                                            self.refs.data.tags.get(&item.id.to_string())
                                        {
                                            format!("{label}   ·   {tags}")
                                        } else {
                                            label
                                        };
                                        if response.clicked()
                                            || ui.add(egui::Button::new(label).truncate()).clicked()
                                        {
                                            jump = Some(item.id);
                                        }
                                    });
                                }
                            });
                        if let Some(id) = jump {
                            out.push(Intent::Action(CloseReferences));
                            out.push(Intent::SelectItem(id));
                            out.push(Intent::JumpToItem(id));
                        }
                    }
                    ImageTags => {
                        ui.label(text(Text::TagsReplace));
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.refs.draft)
                                .hint_text(text(Text::TagsHint))
                                .char_limit(1024)
                                .desired_width(f32::INFINITY),
                        );
                        if std::mem::take(&mut self.refs.focus) {
                            edit.request_focus();
                        }
                        if ui
                            .add_enabled(
                                clean_tags(&self.refs.draft).len() <= 1024,
                                egui::Button::new(text(Text::ApplyTags)),
                            )
                            .clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            out.push(Intent::Action(ApplyTags));
                        }
                    }
                    Bookmarks => {
                        egui::ScrollArea::vertical()
                            .max_height(size.y * 0.6)
                            .show(ui, |ui| {
                                for i in 0..9 {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label((i + 1).to_string());
                                        let (area, response) = ui.allocate_exact_size(
                                            egui::vec2(unit * 2.7, unit * 1.6),
                                            egui::Sense::click(),
                                        );
                                        let view = self.refs.data.views[i].as_ref();
                                        if let Some(view) = view {
                                            self.bookmark_preview(ui, view, area);
                                        }
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.refs.names[i])
                                                .hint_text(text(Text::Name))
                                                .desired_width(unit * 5.)
                                                .char_limit(64),
                                        );
                                        if ui
                                            .add_enabled(
                                                !self.refs.pending,
                                                egui::Button::new(text(Text::Save)),
                                            )
                                            .on_hover_text(registry.label(SAVE[i]))
                                            .clicked()
                                        {
                                            out.push(Intent::Action(SAVE[i]));
                                        }
                                        let label = view.map_or_else(
                                            || text(Text::BookmarkEmpty).to_owned(),
                                            |v| {
                                                format!(
                                                    "{} · {:.0}%",
                                                    text(RECALL[i].label()),
                                                    v.zoom * 100.
                                                )
                                            },
                                        );
                                        if ui
                                            .add_enabled(view.is_some(), egui::Button::new(label))
                                            .on_hover_text(registry.label(RECALL[i]))
                                            .clicked()
                                            || response.clicked()
                                        {
                                            out.push(Intent::Action(RECALL[i]));
                                        }
                                    });
                                }
                            });
                    }
                    _ => {}
                }
                if panel != FindBoard {
                    ui.label(text(Text::LocalData));
                }
                if ui.button(text(Text::CloseSummary)).clicked() {
                    out.push(Intent::Action(CloseReferences));
                }
            });
        if dialog.should_close() {
            out.push(Intent::Action(CloseReferences));
        }
    }
    fn bookmark_preview(&self, ui: &egui::Ui, v: &Bookmark, area: egui::Rect) {
        let bounds = Rect {
            x: v.origin[0],
            y: v.origin[1],
            width: v.size[0] / v.zoom,
            height: v.size[1] / v.zoom,
        };
        let tokens = moth_ui::tokens(ui.ctx());
        let scale = (area.width() / bounds.width).min(area.height() / bounds.height);
        let map = egui::Rect::from_center_size(
            area.center(),
            egui::vec2(bounds.width, bounds.height) * scale,
        );
        let painter = ui.painter_at(map);
        painter.rect_filled(map, 0., tokens.canvas);
        if !ui.is_rect_visible(area) {
            return;
        }
        // shortcut: sample twelve items per slot to stay within the thumbnail budget, use composite thumbnails for denser views.
        let items = self.scene.query(bounds);
        for item in &items[items.len().saturating_sub(12)..] {
            let r = item.rect;
            let rect = egui::Rect::from_min_size(
                map.min + egui::vec2(r.x - bounds.x, r.y - bounds.y) * scale,
                egui::vec2(r.width, r.height) * scale,
            );
            let clipped = rect.intersect(map);
            if clipped.is_positive() && !self.thumbnail(ui, item.id, clipped) {
                painter.rect_filled(clipped, 0., tokens.minimap_item);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_coalesces_motion_and_drops_the_old_branch() {
        let mut h = History::default();
        let now = Instant::now();
        let camera = |zoom| Camera {
            zoom,
            ..Default::default()
        };
        h.observe(camera(1.), now);
        h.observe(camera(2.), now);
        h.observe(camera(3.), now + Duration::from_millis(100));
        assert_eq!(h.step(true).unwrap().zoom, 1.);
        assert_eq!(h.step(false).unwrap().zoom, 3.);
        h.step(true);
        h.observe(camera(4.), now + Duration::from_secs(1));
        assert!(h.step(false).is_none());
        assert_eq!(h.step(true).unwrap().zoom, 1.);
    }
    #[test]
    fn existing_chords_win_over_new_defaults() {
        let mut keys = bindings::Registry::default();
        assert!(keys.load(&std::collections::BTreeMap::from([(
            "binding_Fit".into(),
            "Cmd+F".into()
        )])));
        assert_eq!(keys.get(FindBoard), None);
        assert_eq!(keys.get(Fit), bindings::Chord::parse("Cmd+F"));
        for a in SAVE.into_iter().chain(RECALL) {
            assert!(keys.get(a).is_some());
        }
    }
}
