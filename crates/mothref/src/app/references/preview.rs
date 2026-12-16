// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use egui::Rect as Frame;
use egui::{Pos2, TextureHandle, Ui, Vec2};

type Key = (BlobId, u32);
type Loaded = (Key, Option<egui::ColorImage>);
/// Only visible rows ask for a thumbnail. One decode per tab can be in flight.
#[derive(Default)]
pub(in crate::app) struct Textures {
    cache: VecDeque<(Key, Option<TextureHandle>)>,
    pending: Option<crossbeam_channel::Receiver<Loaded>>,
    used: bool,
}
impl Textures {
    pub fn clear(&mut self) {
        self.cache.clear();
    }
    pub fn begin(&mut self) {
        if !self.used {
            self.clear();
        }
        self.used = false;
    }
    fn get(
        &mut self,
        ctx: &egui::Context,
        b: &Document,
        id: Uuid,
        side: u32,
    ) -> Option<TextureHandle> {
        self.used = true;
        if let Some(rx) = &self.pending
            && let Ok((key, image)) = rx.try_recv()
        {
            self.pending = None;
            if key.1 > 96 && !b.refs.stage() {
                ctx.request_repaint();
                return None;
            }
            let texture =
                image.map(|i| ctx.load_texture("Reference", i, egui::TextureOptions::LINEAR));
            if key.1 > 96 && self.cache.iter().filter(|(k, _)| k.1 > 96).count() >= 2 {
                self.cache.retain(|(k, _)| k.1 <= 96);
            }
            if self.cache.len() >= 128 {
                self.cache.pop_front();
            }
            self.cache.push_back((key, texture));
        }
        let item = b.scene.get(id)?;
        let key = (item.render_key()?, side);
        if let Some(index) = self.cache.iter().position(|(k, _)| *k == key) {
            let hit = self.cache.remove(index)?;
            let result = hit.1.clone();
            self.cache.push_back(hit);
            return result;
        }
        if self.pending.is_some() {
            return None;
        }
        let blob = item.blob()?;
        let source = *b.sources.get(&blob)?;
        let storage = b.storage().clone();
        let item = item.clone();
        let wake = ctx.clone();
        let (tx, rx) = crossbeam_channel::bounded(1);
        let job = move || {
            let image = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let decoded = moth_platform::export::raster(
                    &storage,
                    &HashMap::from([(blob, source)]),
                    &item,
                    side,
                )
                .ok()?;
                let mip = decoded.mips.first()?;
                Some(egui::ColorImage::from_rgba_unmultiplied(
                    [mip.width as usize, mip.height as usize],
                    &mip.bytes,
                ))
            }))
            .unwrap_or_default();
            if tx.send((key, image)).is_ok() {
                wake.request_repaint();
            }
        };
        if std::thread::Builder::new()
            .name("reference-preview".into())
            .spawn(job)
            .is_ok()
        {
            self.pending = Some(rx);
        }
        None
    }
}
fn fit(size: Vec2, area: Frame) -> Frame {
    Frame::from_center_size(area.center(), size * (area.size() / size).min_elem())
}
fn paint(painter: &egui::Painter, t: &TextureHandle, rect: Frame, alpha: f32) {
    painter.image(
        t.id(),
        rect,
        Frame::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
        moth_ui::theme::IMAGE_TINT.gamma_multiply(alpha),
    );
}
impl Document {
    pub(in crate::app) fn thumbnail(&self, ui: &Ui, id: Uuid, area: Frame) -> bool {
        if let Some(t) = self.refs.textures.borrow_mut().get(ui.ctx(), self, id, 96) {
            paint(&ui.painter_at(area), &t, fit(t.size_vec2(), area), 1.);
            return true;
        }
        false
    }
    pub(super) fn stage(&mut self, ui: &mut Ui, out: &mut Vec<Intent>) {
        let Some(c) = &self.refs.compare else { return };
        // shortcut: compare bounded original previews, use tiled rendering for pixel inspection beyond 2048 px.
        let images = c.ids.map(|id| {
            self.refs
                .textures
                .borrow_mut()
                .get(ui.ctx(), self, id, 2048)
        });
        let loading = self.refs.textures.borrow().pending.is_some();
        let tokens = moth_ui::tokens(ui.ctx());
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tokens.canvas))
            .show(ui, |ui| {
                if let Some(c) = &mut self.refs.compare {
                    c.controls(ui, out);
                }
                let area = ui
                    .available_rect_before_wrap()
                    .shrink(tokens.space_s as f32);
                if !area.is_positive() {
                    return;
                }
                match &images {
                    [Some(l), Some(r)] => {
                        if let Some(c) = &mut self.refs.compare {
                            c.draw(ui, area, [l, r]);
                        }
                    }
                    _ => {
                        ui.centered_and_justified(|ui| {
                            if loading {
                                ui.spinner();
                            } else {
                                ui.label(text(Text::NoPreview));
                            }
                        });
                    }
                }
            });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            out.push(Intent::Action(CloseReferences));
        }
    }
}
pub(super) struct CompareView {
    ids: [Uuid; 2],
    mode: usize,
    zoom: f32,
    pan: Vec2,
    points: [Vec2; 2],
    split: f32,
    opacity: f32,
    pick: Option<Option<Vec2>>,
}
impl CompareView {
    pub fn new(ids: [Uuid; 2]) -> Self {
        Self {
            ids,
            mode: 0,
            zoom: 1.,
            pan: Vec2::ZERO,
            points: [Vec2::ZERO; 2],
            split: 0.5,
            opacity: 0.5,
            pick: None,
        }
    }
    pub fn action(&mut self, a: Action) {
        match a {
            SwapImages => {
                self.ids.swap(0, 1);
                self.points.swap(0, 1);
                self.pick = None;
            }
            PickPoints => {
                self.mode = 0;
                self.pick = Some(None);
            }
            ResetCompare => *self = Self::new(self.ids),
            _ => {}
        }
    }
    fn controls(&mut self, ui: &mut Ui, out: &mut Vec<Intent>) {
        ui.horizontal_wrapped(|ui| {
            for (index, label) in [Text::SideBySide, Text::SwipeCompare, Text::BlendCompare]
                .into_iter()
                .enumerate()
            {
                if ui
                    .selectable_value(&mut self.mode, index, text(label))
                    .changed()
                {
                    self.pick = None;
                }
            }
            if self.mode == 2 {
                ui.add(egui::Slider::new(&mut self.opacity, 0.0..=1.0).text(text(Text::Opacity)));
            }
            for a in [SwapImages, PickPoints, ResetCompare, CloseReferences] {
                if ui.button(text(a.label())).clicked() {
                    out.push(Intent::Action(a));
                }
            }
        });
        if let Some(p) = self.pick {
            ui.label(text(if p.is_some() {
                Text::PickSecond
            } else {
                Text::PickFirst
            }));
        }
    }
    fn draw(&mut self, ui: &mut Ui, area: Frame, images: [&TextureHandle; 2]) {
        let mut panels = [area; 2];
        if self.mode == 0 {
            panels[0].max.x = area.center().x;
            panels[1].min.x = area.center().x;
        }
        let response = ui.interact(
            area,
            ui.scope_id().with("compare"),
            egui::Sense::click_and_drag(),
        );
        if response.hovered() {
            let factor = ui.input(|i| i.zoom_delta() * (i.smooth_scroll_delta().y * 0.003).exp());
            self.zoom = (self.zoom * factor).clamp(0.1, 32.);
        }
        let unit = panels[0].size().min_elem() * self.zoom;
        if response.dragged() {
            self.pan += response.drag_delta() / unit;
        }
        let mut clip = panels;
        let tokens = moth_ui::tokens(ui.ctx());
        if self.mode == 1 {
            let mut x = area.left() + self.split * area.width();
            let grip = Frame::from_center_size(
                egui::pos2(x, area.center().y),
                egui::vec2(tokens.space_l as f32, area.height()),
            );
            let handle = ui
                .interact(grip, ui.scope_id().with("swipe"), egui::Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if handle.dragged()
                && let Some(p) = handle.interact_pointer_pos()
            {
                self.split = ((p.x - area.left()) / area.width()).clamp(0., 1.);
                x = area.left() + self.split * area.width();
            }
            clip[0].max.x = x;
            clip[1].min.x = x;
        }
        for (i, t) in images.into_iter().enumerate() {
            let size = fit(t.size_vec2(), panels[i]).size() * self.zoom;
            let dst = Frame::from_center_size(
                panels[i].center() + self.pan * unit - self.points[i] * size,
                size,
            );
            paint(
                &ui.painter_at(clip[i]),
                t,
                dst,
                if i == 1 && self.mode == 2 {
                    self.opacity
                } else {
                    1.
                },
            );
            if let Some(first) = self.pick
                && usize::from(first.is_some()) == i
                && response.clicked()
                && let Some(p) = response.interact_pointer_pos()
                && panels[i].contains(p)
                && dst.contains(p)
            {
                let point = (p - dst.center()) / size;
                if let Some(left) = first {
                    self.points = [left, point];
                    self.pan = Vec2::ZERO;
                    self.opacity = 0.5;
                    self.mode = 2;
                    self.pick = None;
                } else {
                    self.pick = Some(Some(point));
                }
            }
        }
        if self.mode == 1 {
            ui.painter().vline(
                clip[0].right(),
                area.y_range(),
                egui::Stroke::new(2., tokens.accent),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swapping_keeps_alignment_points_with_their_images() {
        let ids = [Uuid::now_v7(), Uuid::now_v7()];
        let mut c = CompareView::new(ids);
        let point = egui::vec2(0.25, -0.1);
        c.points[0] = point;
        c.zoom = 2.;
        c.action(SwapImages);
        assert_eq!(c.ids, [ids[1], ids[0]]);
        assert_eq!(c.points[1], point);
        assert_eq!(c.zoom, 2.);
        c.action(ResetCompare);
        assert_eq!(c.points, [Vec2::ZERO; 2]);
        assert_eq!(c.zoom, 1.);
    }
}
