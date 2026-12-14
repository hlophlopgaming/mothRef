// SPDX-License-Identifier: GPL-3.0-or-later
use egui::{Context, Id, Rect, Vec2};

/// Stable identity for the toolbar's animation and area state.
pub fn toolbar_id() -> Id {
    Id::unique("bottom_toolbar")
}

/// The selection bar needs its last measured size before it can be positioned.
pub fn selection_id() -> Id {
    Id::unique("selection_bar")
}

// Egui's visible_layer_ids includes the previous pass. Stamp occupied edges
// explicitly so disappearing controls free space immediately, even in View.
fn edge(ctx: &Context, id: Id) -> Option<f32> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64, f32)>(id))
        .filter(|(measured, _)| *measured == pass)
        .map(|(_, y)| y)
}

fn record(ctx: &Context, id: Id, y: f32) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(id, (pass, y)));
}

/// Publish the space occupied by the window bar in this pass.
pub fn window_bar(ctx: &Context, bottom: f32) {
    record(ctx, Id::unique("window_bar_bottom"), bottom);
}

/// First usable row for side panels and camera framing.
pub fn top(ctx: &Context, viewport: Rect) -> f32 {
    edge(ctx, Id::unique("window_bar_bottom"))
        .unwrap_or(viewport.top())
        .max(viewport.top())
}

/// Stack the next notice above the controls already drawn this pass.
pub fn bottom(ctx: &Context, viewport: Rect) -> f32 {
    edge(ctx, Id::unique("occupied_bottom"))
        .unwrap_or(viewport.bottom())
        .min(viewport.bottom())
}

/// Reserve the measured toolbar, badge or notice for subsequent overlays.
pub fn reserve_bottom(ctx: &Context, rect: Rect) {
    let id = Id::unique("occupied_bottom");
    let y = edge(ctx, id).map_or(rect.top(), |previous| previous.min(rect.top()));
    record(ctx, id, y);
}

/// Toolbar bounds alone affect camera fit. Badges and notices are transient.
pub fn toolbar(ctx: &Context, rect: Rect) {
    record(ctx, toolbar_id(), rect.top());
    reserve_bottom(ctx, rect);
}

/// Space between bars, with optional clearance above the toolbar.
pub fn available(ctx: &Context, mut viewport: Rect, clearance: f32) -> Rect {
    viewport.min.y = top(ctx, viewport).min(viewport.bottom());
    if let Some(y) = edge(ctx, toolbar_id()) {
        viewport.max.y = (y - clearance).clamp(viewport.top(), viewport.bottom());
    }
    viewport
}

/// Keep the measured width across deselection so the bar reopens centered.
pub fn selection_size(ctx: &Context, viewport: Rect) -> Vec2 {
    ctx.memory(|memory| memory.area_rect(selection_id()))
        .map_or_else(
            || {
                let style = ctx.global_style();
                egui::vec2(
                    viewport.width(),
                    style.spacing.interact_size.y + style.spacing.menu_margin.sum().y,
                )
            },
            |rect| rect.size(),
        )
        .min(viewport.size())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reselecting_after_a_hidden_frame_keeps_the_measured_bar_size() {
        let ctx = Context::default();
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        ctx.run_ui(Default::default(), |ui| {
            egui::Area::new(selection_id()).show(ui.ctx(), |ui| {
                ui.set_min_size(egui::vec2(320., 48.));
            });
        })
        .textures_delta
        .clear();
        let measured = selection_size(&ctx, viewport);
        assert!(measured.x < viewport.width());
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        assert_eq!(selection_size(&ctx, viewport), measured);
    }

    #[test]
    fn wrapping_and_hiding_bars_releases_space_in_the_same_pass() {
        let ctx = Context::default();
        for height in [40., 80., 0., 40.] {
            ctx.run_ui(Default::default(), |ui| {
                let viewport = ui.max_rect();
                let ctx = ui.ctx();
                assert_eq!(available(ctx, viewport, 0.), viewport);
                assert_eq!(bottom(ctx, viewport), viewport.bottom());
                if height > 0. {
                    window_bar(ctx, viewport.top() + 30.);
                    toolbar(ctx, viewport.with_min_y(viewport.bottom() - height));
                    reserve_bottom(ctx, viewport.with_min_y(viewport.bottom() - height - 20.));
                    let area = available(ctx, viewport, 0.);
                    assert_eq!(area.top(), viewport.top() + 30.);
                    assert_eq!(area.bottom(), viewport.bottom() - height);
                    assert_eq!(bottom(ctx, viewport), area.bottom() - 20.);
                }
            })
            .textures_delta
            .clear();
        }
    }
}
