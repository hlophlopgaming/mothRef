// SPDX-License-Identifier: GPL-3.0-or-later
//! The infinite canvas: notes, selection frames, drag overlays and the tool rail.
use super::document::View;
use super::{Document, Editing, Intent};
use crate::gpu::Gpu;
use moth_scene::{Camera, ImageMark, Item, NoteKind, NoteLine, Rect, Uuid};
use moth_ui::Actions;

/// Read-only inputs the canvas draws from; bundled to keep the call small.
pub(super) struct Canvas<'a> {
    pub board: &'a Document,
    pub tools: &'a mut super::tools::Tools,
    pub tool: &'a mut super::gesture::Tool,
    pub settings: &'a mut super::settings::Settings,
    pub enabled: &'a [bool],
    pub registry: &'a super::bindings::Registry,
    pub editing: &'a mut Option<Editing>,
    pub drag: Option<([f32; 2], [f32; 2], bool)>,
    pub moving: Option<(Uuid, Rect)>,
    pub resizing: Option<&'a super::resize::Resize>,
    pub pointer: Option<[f32; 2]>,
    pub drawing: Option<&'a super::gesture::Drawing>,
    pub erasing: Option<&'a super::gesture::Erasing>,
    pub motion: &'a super::motion::DragMotion,
    pub duplicate: bool,
    pub gpu: &'a Gpu,
    pub compact: bool,
    pub overlay: bool,
    pub secondary_gesture: bool,
    pub activate: bool,
}

/// Draws the canvas panel and the tools window, emitting intents for board edits.
/// Layers paint in order: items, selection, canvas input, minimap, marquee.
pub(super) fn canvas(ui: &mut egui::Ui, mut c: Canvas<'_>) -> Vec<Intent> {
    let mut actions = Actions::default();
    let mut intents = Vec::new();
    let mut view = c.board.view;
    moth_ui::canvas::clear_minimap(ui.ctx());
    if !c.compact {
        intents.extend(
            c.tools
                .show(ui, c.board, c.settings, c.tool, c.enabled, c.registry),
        );
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            let (hover_id, fade, hot) = hover(ui, &c, &view);
            layout(ui, &mut c, &mut view, &mut actions, &mut intents);
            let returning = items(ui, &c, &view, hover_id, fade, hot, &mut intents);
            for item in &c.board.intake.pending_ink {
                draw_stroke(ui, &view.camera, item);
            }
            if let Some(drawing) = c.drawing {
                if !drawing.style.freehand() {
                    if let Some(item) = drawing.item(c.board, true) {
                        draw_stroke(ui, &view.camera, &item);
                    }
                } else {
                    draw_live_ink(ui, &view.camera, drawing);
                }
            }
            if c.moving.is_some() {
                guides(ui, &view.camera, &c.tools.guides);
            }
            if !c.overlay {
                if c.editing.is_none() && !c.tool.annotates() {
                    selection(ui, &mut c, &view, &returning, hot, &mut intents);
                }
                input(ui, &mut c, &view, &mut intents);
            }
            minimap(ui, &mut c, &mut view, &mut intents);
            marquee(ui, &c);
            annotation_cursor(ui, &c, &view);
        });
    if c.board.group_edits.solo.is_some() && !c.overlay {
        egui::Area::new(egui::Id::unique("exit_solo"))
            .anchor(
                egui::Align2::CENTER_TOP,
                egui::vec2(
                    0.,
                    view.safe_area.top() + f32::from(moth_ui::tokens(ui.ctx()).space_s),
                ),
            )
            .show(ui.ctx(), |ui| {
                let action = super::bindings::Action::LeaveSolo;
                if super::surfaces::button(ui, action, c.enabled, c.registry, true, false) {
                    intents.push(Intent::Action(action));
                }
            });
    }
    intents.insert(0, Intent::View(view));
    intents.extend(super::intent::intents_from_actions(actions));
    intents
}

/// The item under the pointer, the cursor for it, and how far its hover outline
/// has faded in.
/// The resize handle under the pointer: a corner of the selection (`item` is
/// `None`) or of a hovered item that is not selected yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct HotCorner {
    pub item: Option<Uuid>,
    pub corner: usize,
}
/// Diagonal resize cursor for a corner in `Rect::corners` order.
fn resize_cursor(corner: usize) -> egui::CursorIcon {
    if corner == 0 || corner == 3 {
        egui::CursorIcon::ResizeNwSe
    } else {
        egui::CursorIcon::ResizeNeSw
    }
}
fn hover(ui: &mut egui::Ui, c: &Canvas<'_>, view: &View) -> (Option<Uuid>, f32, Option<HotCorner>) {
    let board = c.board;
    let settings = &*c.settings;
    let drag = c.drag;
    let moving = c.moving;
    let resizing = c.resizing.and_then(super::resize::Resize::corner);
    let (pointer, tool) = (c.pointer, *c.tool);
    let hover = pointer
        .filter(|p| !tool.annotates() && view.viewport.contains(egui::pos2(p[0], p[1])))
        .and_then(|[x, y]| hit_at(board, view, egui::pos2(x, y), 3.))
        .map(|item| item.id);
    let over_canvas = pointer.is_some_and(|p| view.viewport.contains(egui::pos2(p[0], p[1])));
    // The same rule the press uses (`resize::grab`), so a lit handle is exactly what
    // a drag will pull.
    let hot = pointer
        .filter(|_| {
            over_canvas
                && drag.is_none()
                && resizing.is_none()
                && tool == super::gesture::Tool::Select
                && settings.show_outlines
                && !board.locked
                && board.idle()
        })
        .and_then(|p| {
            super::resize::grab(
                board,
                view.camera,
                p,
                moth_ui::tokens(ui.ctx()).space_m as f32,
            )
        })
        .map(|grab| HotCorner {
            item: grab.select,
            corner: grab.corner,
        });
    if over_canvas || drag.is_some() {
        ui.ctx().set_cursor_icon(if let Some(corner) = resizing {
            resize_cursor(corner)
        } else if let Some(hot) = hot {
            resize_cursor(hot.corner)
        } else if drag.is_some_and(|(_, _, pan)| pan) || moving.is_some() {
            egui::CursorIcon::Grabbing
        } else if tool != super::gesture::Tool::Select {
            egui::CursorIcon::Crosshair
        } else if let Some(item) = hover.and_then(|id| board.scene.get(id))
            && let Some([x, y]) = pointer
            && c.editing.is_none()
            && note_link_at(ui.ctx(), item, &view.camera, egui::pos2(x, y)).is_some()
        {
            egui::CursorIcon::PointingHand
        } else if hover.is_some_and(|id| board.selection.contains(&id)) {
            egui::CursorIcon::Move
        } else if hover.is_some() {
            egui::CursorIcon::Grab
        } else {
            egui::CursorIcon::Default
        });
    }
    let hover_key = egui::Id::unique("canvas_hover_item");
    if let Some(id) = hover {
        ui.ctx().data_mut(|data| data.insert_temp(hover_key, id));
    }
    let fade = ui.ctx().animate_bool_with_time(
        hover_key,
        settings.show_outlines && hover.is_some() && moving.is_none(),
        if settings.reduced_motion || !settings.show_outlines {
            0.
        } else {
            0.09
        },
    );
    let hover_id = (!tool.annotates())
        .then(|| ui.ctx().data(|data| data.get_temp::<Uuid>(hover_key)))
        .flatten();
    (hover_id, fade, hot)
}

/// Fits the view to this frame: toolbar, the area bars leave free, scaling with
/// the window, the first fit after loading, and the empty-board prompt.
fn layout(
    ui: &mut egui::Ui,
    c: &mut Canvas<'_>,
    view: &mut View,
    actions: &mut Actions,
    intents: &mut Vec<Intent>,
) {
    let board = c.board;
    let enabled = c.enabled;
    let registry = c.registry;
    let compact = c.compact;
    let previous = view.viewport;
    view.viewport = ui.max_rect();
    if !compact {
        intents.extend(super::surfaces::toolbar(
            ui.ctx(),
            view.viewport,
            enabled,
            registry,
            super::surfaces::ToolbarView {
                zoom: view.camera.zoom,
                tool: *c.tool,
                writing: board.intake.in_flight != 0
                    && !board.intake.loading
                    && !board.locked
                    && c.editing.is_none()
                    && board.session.is_none(),
            },
            c.settings,
        ));
    }
    let settings = &*c.settings;
    view.safe_area = view.viewport;
    view.selection_bar_visible = !compact
        && !c.overlay
        && !c.tool.annotates()
        && c.editing.is_none()
        && !board.selection.is_empty();
    view.selection_bar_height = 0.;
    if !compact {
        let gap = f32::from(moth_ui::tokens(ui.ctx()).space_s);
        view.safe_area = moth_ui::layout::available(ui.ctx(), view.viewport, gap);
        view.selection_bar_height =
            moth_ui::layout::selection_size(ui.ctx(), view.safe_area).y + 2. * gap;
    }

    if settings.scale_with_window
        && previous.is_positive()
        && previous.size() != view.viewport.size()
    {
        let anchor = view
            .camera
            .world([previous.center().x, previous.center().y]);
        view.camera.zoom = (view.camera.zoom
            * (view.viewport.width() / previous.width())
                .min(view.viewport.height() / previous.height()))
        .clamp(0.01, 64.);
        view.camera.origin = [
            anchor[0] - view.viewport.center().x / view.camera.zoom,
            anchor[1] - view.viewport.center().y / view.camera.zoom,
        ];
    }
    if view.needs_fit && board.intake.in_flight == 0 {
        view.fit(&board.scene);
    }
    if board.scene.is_empty() && !c.tool.annotates() {
        let empty = moth_ui::empty_board(ui);
        actions.paste |= empty.paste;
        if empty.open {
            intents.push(Intent::Action(super::bindings::Action::Images));
        }
    }
}

/// Paints placeholders, notes and outlines of the visible items, including items
/// in motion and the ghosts of moves being undone. Returns the items returning
/// to place, which the selection frame follows.
fn items(
    ui: &mut egui::Ui,
    c: &Canvas<'_>,
    view: &View,
    hover_id: Option<Uuid>,
    fade: f32,
    hot: Option<HotCorner>,
    intents: &mut Vec<Intent>,
) -> std::collections::HashMap<Uuid, Item> {
    let board = c.board;
    let settings = &*c.settings;
    let editing = &*c.editing;
    let drag = c.drag;
    let moving = c.moving;
    let resizing = c.resizing;
    let motion = c.motion;
    let duplicate = c.duplicate;
    let gpu = c.gpu;
    let compact = c.compact;
    let overlay = c.overlay;
    let bounds = view
        .viewport
        .expand(moth_ui::theme::IMAGE_MARK_SIZE + f32::from(moth_ui::tokens(ui.ctx()).space_tight));
    let origin = view.camera.world([bounds.min.x, bounds.min.y]);
    let mut returning: std::collections::HashMap<_, _> = motion
        .returning(&board.scene, motion.now(), settings.reduced_motion)
        .into_iter()
        .map(|item| (item.id, item))
        .collect();
    if let Some(resizing) = resizing {
        returning.extend(resizing.previews().into_iter().map(|item| (item.id, item)));
    }
    let mut visible = board.scene.query(Rect {
        x: origin[0],
        y: origin[1],
        width: bounds.width() / view.camera.zoom,
        height: bounds.height() / view.camera.zoom,
    });

    let transitions = board.motion.copies(motion.now());
    let mut endpoint_previews = std::collections::HashMap::new();
    if moving.is_some() || !transitions.is_empty() || !returning.is_empty() {
        let mut ids: std::collections::HashSet<_> = visible.iter().map(|item| item.id).collect();
        let changed = board
            .selection
            .iter()
            .filter(|_| moving.is_some())
            .copied()
            .chain(transitions.iter().map(|item| item.id))
            .chain(returning.keys().copied());
        for id in changed {
            if ids.insert(id)
                && let Some(item) = board.scene.get(id)
            {
                visible.push(item);
            }
            let mut arrows = board.scene.connectors_to(id).peekable();
            if arrows.peek().is_none() {
                continue;
            }
            endpoint_previews.entry(id).or_insert_with(|| {
                let item = board.scene.get(id)?;
                if moving.is_some() && !duplicate && board.selection.contains(&id) {
                    motion
                        .preview(item, drag, view.camera.zoom, settings.reduced_motion)
                        .connector_frame()
                } else if let Some(item) = returning.get(&id) {
                    item.connector_frame()
                } else if let Some(item) = board.motion.get(id, motion.now()) {
                    item.connector_frame()
                } else {
                    item.connector_frame()
                }
            });
            for arrow in arrows {
                if ids.insert(arrow)
                    && let Some(item) = board.scene.get(arrow)
                {
                    visible.push(item);
                }
            }
        }
    }
    let mut groups = Vec::new();
    for item in visible.into_iter().filter(|item| board.presented(item)) {
        if c.erasing
            .is_some_and(|erase| erase.strokes.contains(&item.id))
        {
            continue;
        }
        let mut presented = board
            .motion
            .get(item.id, motion.now())
            .map(std::borrow::Cow::Owned)
            .unwrap_or(std::borrow::Cow::Borrowed(item));
        let attached = item.connected_stroke();
        if attached.is_none()
            && moving.is_some()
            && board.selection.contains(&item.id)
            && !board.locked
            && !board.intake.loading
        {
            presented = std::borrow::Cow::Owned(motion.preview(
                item,
                drag,
                view.camera.zoom,
                settings.reduced_motion,
            ));
            if duplicate && item.blob().is_none() {
                draw_note(ui, &view.camera, item);
            }
        }
        if moving.is_none()
            && let Some(returning) = returning.get(&item.id).cloned()
        {
            presented = std::borrow::Cow::Owned(returning);
        }
        if let Some(arrow) = attached {
            if arrow
                .attachment
                .targets
                .iter()
                .any(|id| endpoint_previews.contains_key(id))
                && let Some((rect, stroke)) = arrow.resolved(|id| {
                    endpoint_previews
                        .get(&id)
                        .copied()
                        .unwrap_or_else(|| board.scene.get(id).and_then(Item::connector_frame))
                })
            {
                let item = presented.to_mut();
                if let moth_scene::Content::ConnectedStroke(arrow) = &mut item.content {
                    item.rect = rect;
                    arrow.stroke = stroke;
                }
            } else if presented.rect != item.rect {
                // Keep the fade animation without shrinking away from the endpoints.
                presented.to_mut().rect = item.rect;
            }
        }
        let item = &presented;
        let selected = board.selection.len() == 1 && board.selection.contains(&item.id);
        if selected {
            intents.extend(
                board
                    .gif
                    .show(ui, item, view.camera, view.viewport, c.enabled),
            );
        }
        if item.is_group()
            && (!item.is_drawing_layer()
                || board
                    .group_edits
                    .renaming
                    .as_ref()
                    .is_some_and(|(id, _)| *id == item.id))
        {
            groups.push(item.as_ref().clone());
        }
        match item.render_key() {
            // Non-resident images show a placeholder until decoded.
            Some(blob) if !gpu.registry.resident(blob, 1) => {
                let p = view.camera.screen([item.rect.x, item.rect.y]);
                let rect = egui::Rect::from_min_size(
                    egui::pos2(p[0], p[1]),
                    egui::vec2(
                        item.rect.width * view.camera.zoom,
                        item.rect.height * view.camera.zoom,
                    ),
                );
                ui.painter().rect_filled(
                    rect,
                    moth_ui::tokens(ui.ctx()).radius_placeholder as f32,
                    moth_ui::tokens(ui.ctx()).canvas,
                );
                ui.painter().rect_stroke(
                    rect,
                    moth_ui::tokens(ui.ctx()).radius_placeholder as f32,
                    egui::Stroke::new(1., moth_ui::tokens(ui.ctx()).accent),
                    egui::StrokeKind::Inside,
                );
            }
            // Notes and gamut cards are drawn by the UI layer in screen space.
            None => {
                if item.gamut().is_some() {
                    draw_gamut(ui, &view.camera, item, &board.scene);
                } else if item.stroke().is_some() {
                    draw_stroke(ui, &view.camera, item);
                } else if editing.as_ref().is_none_or(|e| e.id != item.id) {
                    draw_note(ui, &view.camera, item);
                }
            }
            Some(_) => {}
        }
        draw_image_mark(ui, &view.camera, item);
        if !overlay && editing.as_ref().is_none_or(|e| e.id != item.id) && !c.tool.annotates() {
            let hot = hot
                .filter(|hot| hot.item.map_or(selected, |id| id == item.id))
                .map(|hot| hot.corner);
            // Hovered items show faint handles where they can be resized; members of
            // a group the user has not entered move with the group instead.
            let resizable = !item.is_group()
                && !board.locked
                && super::selection::target(&board.scene, board.entered, item.id) == item.id;
            outline(
                ui,
                &view.camera,
                item,
                selected
                    && !(duplicate
                        && moving.is_none()
                        && !returning.is_empty()
                        && !returning.contains_key(&item.id)),
                if hover_id == Some(item.id) { fade } else { 0. },
                settings.show_outlines,
                Handles { resizable, hot },
            );
        }
    }
    if !overlay && !(compact && board.appearance.over && board.appearance.images_only) {
        intents.extend(super::groups::chips(ui, board, &view.camera, &mut groups));
        if !compact && !board.scene.is_empty() {
            intents.extend(super::groups::layers(ui.ctx(), board, view.safe_area));
        }
    }
    for ghost in returning.values().filter(|item| board.presented(item)) {
        if ghost.blob().is_none() && board.scene.get(ghost.id).is_none() {
            draw_stroke(ui, &view.camera, ghost);
            draw_note(ui, &view.camera, ghost);
        }
        if !overlay && board.scene.get(ghost.id).is_none() {
            outline(
                ui,
                &view.camera,
                ghost,
                true,
                0.,
                settings.show_outlines,
                Handles::default(),
            );
        }
    }
    for ghost in transitions.into_iter().filter(|item| board.presented(item)) {
        if ghost.blob().is_none() && board.scene.get(ghost.id).is_none() {
            draw_stroke(ui, &view.camera, &ghost);
            draw_note(ui, &view.camera, &ghost);
        }
    }
    returning
}

/// The selection frame, the size badge and the selection bar for the selection
/// or the rectangle being dragged.
fn selection(
    ui: &mut egui::Ui,
    c: &mut Canvas<'_>,
    view: &View,
    returning: &std::collections::HashMap<Uuid, Item>,
    hot: Option<HotCorner>,
    intents: &mut Vec<Intent>,
) {
    let board = c.board;
    let settings = &*c.settings;
    let enabled = c.enabled;
    let registry = c.registry;
    let drag = c.drag;
    let moving = c.moving;
    let motion = c.motion;
    let compact = c.compact;
    let overlay = c.overlay;
    if !overlay {
        let marquee = drag
            .filter(|(_, _, pan)| !pan && moving.is_none())
            .map(|(a, b, _)| {
                let a = view.camera.world(a);
                let b = view.camera.world(b);
                Rect {
                    x: a[0].min(b[0]),
                    y: a[1].min(b[1]),
                    width: (a[0] - b[0]).abs(),
                    height: (a[1] - b[1]).abs(),
                }
            });
        let mut bounds = egui::Rect::NOTHING;
        let mut count = 0;
        for item in board
            .selection
            .iter()
            .filter_map(|id| board.scene.get(*id))
            .filter(|i| board.presented(i))
        {
            let presented = if moving.is_some() && !board.locked && !board.intake.loading {
                Some(motion.preview(item, drag, view.camera.zoom, settings.reduced_motion))
            } else {
                selection_presentation(item, board.motion.get(item.id, motion.now()), returning)
            };
            let item = presented.as_ref().unwrap_or(item);
            let envelope = item.rect.rotated_envelope(item.transform.rotation);
            let lo = envelope.lower();
            let hi = envelope.upper();
            bounds = bounds.union(egui::Rect::from_min_max(
                egui::pos2(lo[0], lo[1]),
                egui::pos2(hi[0], hi[1]),
            ));
            count += 1;
        }
        if let Some(rect) = marquee {
            count = board
                .scene
                .query(rect)
                .into_iter()
                .filter(|item| board.presented(item))
                .count();
            bounds = egui::Rect::from_min_size(
                egui::pos2(rect.x, rect.y),
                egui::vec2(rect.width, rect.height),
            );
        }
        if bounds.is_finite() {
            moth_ui::canvas::selection_badge(ui.ctx(), view.viewport, count, bounds.size());
            if marquee.is_none() && !board.selection.is_empty() {
                let screen = |p: egui::Pos2| {
                    let p = view.camera.screen([p.x, p.y]);
                    egui::pos2(p[0], p[1])
                };
                let frame = egui::Rect::from_min_max(screen(bounds.min), screen(bounds.max));
                selection_frame(
                    ui,
                    frame,
                    board.selection.len() > 1,
                    settings.show_outlines,
                    hot.filter(|hot| hot.item.is_none()).map(|hot| hot.corner),
                );
                if !compact {
                    let group = super::selection::single_group(&board.scene, &board.selection);
                    let kind = if let Some(group) = group {
                        super::surfaces::SelectionKind::Group(board.scene.children(group).count())
                    } else if !board.selection.is_empty()
                        && board
                            .selection
                            .iter()
                            .all(|id| board.scene.get(*id).is_some_and(|i| i.gamut().is_some()))
                    {
                        super::surfaces::SelectionKind::Gamut
                    } else if board.selection.len() > 1 {
                        super::surfaces::SelectionKind::Several
                    } else if board
                        .selection
                        .iter()
                        .any(|id| board.scene.get(*id).is_some_and(|i| i.note().is_some()))
                    {
                        super::surfaces::SelectionKind::Note
                    } else if board
                        .selection
                        .iter()
                        .any(|id| board.scene.get(*id).is_some_and(|i| i.stroke().is_some()))
                    {
                        super::surfaces::SelectionKind::Stroke
                    } else {
                        super::surfaces::SelectionKind::Image
                    };
                    intents.extend(super::surfaces::selection(
                        ui.ctx(),
                        frame,
                        view.viewport,
                        kind,
                        c.settings,
                        enabled,
                        registry,
                    ));
                }
            }
        }
    }
}

pub(super) fn hit_at<'a>(
    board: &'a super::document::Document,
    view: &View,
    pos: egui::Pos2,
    tolerance: f32,
) -> Option<&'a Item> {
    let world = view.camera.world([pos.x, pos.y]);
    board
        .scene
        .query(Rect {
            x: world[0],
            y: world[1],
            width: 1. / view.camera.zoom,
            height: 1. / view.camera.zoom,
        })
        .into_iter()
        .rev()
        .find(|item| board.presented(item) && item.hits(world, tolerance / view.camera.zoom))
}

/// Link presses belong to the canvas text, so a short click cannot move the note.
pub(super) fn hits_note_link(ctx: &egui::Context, board: &Document, pos: [f32; 2]) -> bool {
    let point = egui::pos2(pos[0], pos[1]);
    hit_at(board, &board.view, point, 0.)
        .is_some_and(|item| note_link_at(ctx, item, &board.view.camera, point).is_some())
}

/// The context menu, double-click (edit a note, enter a group, focus an image,
/// add a note) and the inline note editor.
fn input(ui: &mut egui::Ui, c: &mut Canvas<'_>, view: &View, intents: &mut Vec<Intent>) {
    let board = c.board;
    let enabled = c.enabled;
    let registry = c.registry;
    let editing = &mut *c.editing;
    let overlay = c.overlay;
    let secondary_gesture = c.secondary_gesture;
    let activate = c.activate;
    if !overlay {
        let response = ui.interact(
            view.viewport,
            egui::Id::unique("canvas_context"),
            egui::Sense::click(),
        );
        if !secondary_gesture {
            if response.secondary_clicked()
                && activate
                && board.idle()
                && !board.locked
                && editing.is_none()
                && let Some(pos) = response.interact_pointer_pos()
                && let Some(item) = hit_at(board, view, pos, 0.)
            {
                let target = super::selection::target(&board.scene, board.entered, item.id);
                if !board.selection.contains(&target) {
                    intents.push(Intent::SelectItem(target));
                    ui.ctx().request_repaint();
                }
            }
            response.context_menu(|ui| {
                super::surfaces::context(ui, c.settings, enabled, registry, intents)
            });
        }
        // Double-click edits a note in place, or creates one on empty canvas.
        if response.double_clicked()
            && *c.tool == super::gesture::Tool::Select
            && activate
            && board.idle()
            && editing.is_none()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let world = view.camera.world([pos.x, pos.y]);
            let hit = hit_at(board, view, pos, 3.);
            let chip = super::groups::chip_rects(ui.ctx())
                .into_iter()
                .rev()
                .find(|(_, rect)| rect.contains(pos))
                .map(|(id, _)| id);
            match hit {
                _ if chip.is_some() => {
                    intents.push(Intent::Action(super::bindings::Action::RenameGroup))
                }
                Some(item)
                    if super::selection::target(&board.scene, board.entered, item.id)
                        != item.id =>
                {
                    intents.push(Intent::EnterGroup(item.id))
                }
                Some(item) if item.is_group() => intents.push(Intent::EnterGroup(item.id)),
                Some(item) if item.note().is_some() => intents.push(Intent::EditNote(item.id)),
                Some(item) => intents.push(Intent::FocusItem(item.id)),
                None => intents.push(Intent::AddNote(world, NoteKind::Card)),
            }
        }
        if response.clicked()
            && !response.double_clicked()
            && *c.tool == super::gesture::Tool::Select
            && editing.is_none()
            && board.idle()
            && let Some(pos) = response.interact_pointer_pos()
            && let Some(item) = hit_at(board, view, pos, 0.)
        {
            if let Some(target) = note_link_at(ui.ctx(), item, &view.camera, pos) {
                intents.push(match target {
                    NoteTarget::Item(id) => Intent::JumpToItem(id),
                    NoteTarget::File(path) if super::is_board_file(path) => {
                        Intent::OpenPath(path.to_owned())
                    }
                    NoteTarget::File(path) => {
                        Intent::Export(moth_platform::export::Target::NoteFile(path.to_owned()))
                    }
                });
            } else if !board.locked
                && super::selection::target(&board.scene, board.entered, item.id) == item.id
                && let Some(at) = note_checkbox_at(ui.ctx(), item, &view.camera, pos)
            {
                intents.push(Intent::ToggleNoteCheck(item.id, at));
            }
        }
        if let Some(editing) = editing {
            let anchor = view.camera.screen(editing.anchor);
            let zoom = view.camera.zoom;
            let viewport = view.safe_area;
            let editor = egui::Area::new(egui::Id::unique("note_editor"))
                .constrain_to(viewport)
                .fixed_pos(egui::pos2(anchor[0], anchor[1]))
                .show(ui.ctx(), |ui| {
                    ui.set_max_width(viewport.width().max(1.));
                    use super::bindings::Action::*;
                    let id = note_editor_id(editing.id);
                    let text_focused = ui.memory(|memory| memory.has_focus(id));
                    let mut editor_action = ui.input_mut(|input| {
                        let (index, action) =
                            input.events.iter().enumerate().find_map(|(index, event)| {
                                let egui::Event::Key {
                                    key,
                                    pressed: true,
                                    modifiers,
                                    ..
                                } = event
                                else {
                                    return None;
                                };
                                let mods = super::bindings::Mods::from_egui(*modifiers);
                                let action = if *key == egui::Key::Escape && !modifiers.any() {
                                    CancelNoteDraft
                                } else if let Some(action) = registry.key(*key, mods) {
                                    action
                                } else if *key == egui::Key::Z
                                    && modifiers.matches_logically(
                                        egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                                    )
                                {
                                    Redo
                                } else {
                                    return None;
                                };
                                let available =
                                    enabled.get(action as usize).copied().unwrap_or(false);
                                match action {
                                    CancelNoteDraft | SaveNoteDraft | Undo | Redo => {
                                        Some((index, action))
                                    }
                                    Save | Library | CloseTab | NextTab if available => {
                                        Some((index, action))
                                    }
                                    NoteInsertLink | NoteTitle | NoteQuote | NoteCode
                                    | NoteCenter | NoteCopyStyle | NotePasteStyle | NoteHeading
                                    | NoteBullet | NoteNumbered | NoteChecklist | NoteBold
                                    | NoteItalic | NoteUnderline | NoteStrike | NoteHighlight
                                    | NoteClearFormatting
                                        if text_focused && available =>
                                    {
                                        Some((index, action))
                                    }
                                    _ => None,
                                }
                            })?;
                        input.events.remove(index);
                        Some(action)
                    });
                    let response = egui::ScrollArea::vertical()
                        .max_height((viewport.height() * 0.65).max(1.))
                        .show(ui, |ui| note_editor(ui, editing, zoom))
                        .inner;
                    let active = super::note_edit::active_inline(
                        editing,
                        response.cursor_range.unwrap_or_default(),
                    );
                    let active_line = super::note_edit::active_lines(
                        editing,
                        response.cursor_range.unwrap_or_default(),
                    );
                    let mut controls = enabled.to_vec();
                    controls[Undo as usize] =
                        super::note_edit::history_available(ui.ctx(), id, editing, false);
                    controls[Redo as usize] =
                        super::note_edit::history_available(ui.ctx(), id, editing, true);
                    controls[NoteClearFormatting as usize] =
                        super::note_edit::can_clear_inline(ui.ctx(), id, editing);
                    let tokens = moth_ui::tokens(ui.ctx());
                    ui.add_space(f32::from(tokens.space_xs));
                    egui::Frame::popup(ui.style())
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = f32::from(tokens.space_xs);
                            let row = |ui: &mut egui::Ui, actions: &[super::bindings::Action]| {
                                let mut clicked = None;
                                let row = ui.horizontal_wrapped(|ui| {
                                    for &action in actions {
                                        if super::surfaces::button(
                                            ui,
                                            action,
                                            &controls,
                                            registry,
                                            true,
                                            action == SaveNoteDraft
                                                || active & action.note_style() != 0
                                                || matches!(
                                                    (action, active_line),
                                                    (NoteHeading, Some(NoteLine::Heading))
                                                        | (NoteTitle, Some(NoteLine::Title))
                                                        | (NoteQuote, Some(NoteLine::Quote))
                                                        | (NoteCode, Some(NoteLine::Code))
                                                        | (NoteCenter, Some(NoteLine::Center))
                                                        | (NoteBullet, Some(NoteLine::Bullet))
                                                        | (
                                                            NoteNumbered,
                                                            Some(NoteLine::Numbered(_))
                                                        )
                                                        | (NoteChecklist, Some(NoteLine::Check(_)))
                                                ),
                                        ) {
                                            clicked = Some(action);
                                        }
                                    }
                                });
                                if actions.contains(&NoteBullet) {
                                    row.response.on_hover_text(moth_ui::text(
                                        moth_ui::Text::NoteFormattingHint,
                                    ));
                                }
                                clicked
                            };
                            if editing.kind != NoteKind::Label {
                                let formatting = [
                                    NoteTitle,
                                    NoteHeading,
                                    NoteBold,
                                    NoteItalic,
                                    NoteUnderline,
                                    NoteStrike,
                                    NoteHighlight,
                                ];
                                let start = 2 * usize::from(editing.kind == NoteKind::List);
                                editor_action = row(ui, &formatting[start..]).or(editor_action);
                                editor_action = row(
                                    ui,
                                    &[
                                        NoteBullet,
                                        NoteNumbered,
                                        NoteChecklist,
                                        NoteClearFormatting,
                                        NoteQuote,
                                        NoteCode,
                                        NoteCenter,
                                        NoteInsertLink,
                                        NoteCopyStyle,
                                        NotePasteStyle,
                                    ],
                                )
                                .or(editor_action);
                            }

                            let mut size = editing.font_size;
                            let size_changed = ui
                                .horizontal_wrapped(|ui| {
                                    if editing.kind != NoteKind::Label {
                                        ui.menu_button(
                                            moth_ui::text(moth_ui::Text::NoteColor),
                                            |ui| {
                                                for (code, &action) in
                                                    super::bindings::NOTE_COLORS.iter().enumerate()
                                                {
                                                    if super::surfaces::button(
                                                        ui,
                                                        action,
                                                        &controls,
                                                        registry,
                                                        false,
                                                        usize::from(editing.color) == code,
                                                    ) {
                                                        editor_action = Some(action);
                                                        ui.close();
                                                    }
                                                }
                                            },
                                        );
                                    }
                                    let label =
                                        ui.label(moth_ui::text(moth_ui::Text::NoteFontSize));
                                    let field = ui
                                        .add(
                                            egui::DragValue::new(&mut size)
                                                .range(0.001..=1e9)
                                                .speed((editing.font_size / 30.).max(0.01)),
                                        )
                                        .labelled_by(label.id);
                                    editor_action =
                                        row(ui, &[Undo, Redo, CancelNoteDraft, SaveNoteDraft])
                                            .or(editor_action);
                                    field.changed()
                                })
                                .inner;
                            if size_changed && size.is_finite() {
                                super::note_edit::set_font_size(ui.ctx(), id, editing, size);
                            }
                            if let Some(error) = editing.error {
                                ui.colored_label(ui.visuals().error_fg_color, moth_ui::text(error));
                            }

                            if editing.focus {
                                response.response.request_focus();
                                intents.push(Intent::NoteFocused);
                            }
                            if let Some(action) = editor_action {
                                intents.push(Intent::Action(action));
                            }
                            editor_action.is_none()
                        })
                        .inner
                });
            if editor.inner
                && !egui::Popup::is_any_open(ui.ctx())
                && ui.input(|input| {
                    input.pointer.any_pressed()
                        && input
                            .pointer
                            .interact_pos()
                            .is_some_and(|point| !editor.response.rect.contains(point))
                })
            {
                intents.push(Intent::CommitNote);
            }
        }
    }
}

/// The navigator: clicking it moves the camera, its corner grip resizes it.
fn minimap(ui: &mut egui::Ui, c: &mut Canvas<'_>, view: &mut View, intents: &mut Vec<Intent>) {
    let board = c.board;
    let settings = &*c.settings;
    let compact = c.compact;
    if !compact
        && settings.show_minimap
        && let Some(bounds) = board.scene.bounds()
    {
        let normalize = |x: f32, y: f32| {
            egui::pos2(
                (x - bounds.x) / bounds.width,
                (y - bounds.y) / bounds.height,
            )
        };
        // The minimap samples at most 128 items; the indexed bounds still include every item.
        let samples: Vec<_> = board
            .scene
            .items()
            .take(128)
            .map(|item| {
                let envelope = item.rect.rotated_envelope(item.transform.rotation);
                let lower = envelope.lower();
                let upper = envelope.upper();
                egui::Rect::from_min_max(
                    normalize(lower[0], lower[1]),
                    normalize(upper[0], upper[1]),
                )
            })
            .collect();
        let world_min = view
            .camera
            .world([view.viewport.left(), view.viewport.top()]);
        let world_max = view
            .camera
            .world([view.viewport.right(), view.viewport.bottom()]);
        let response = moth_ui::canvas::minimap(
            ui.ctx(),
            view.safe_area,
            &samples,
            egui::vec2(bounds.width, bounds.height),
            moth_ui::canvas::Minimap {
                size: settings.minimap_size,
                alignment: settings.minimap_alignment(),
                opacity: settings.minimap_opacity / 100.,
                distance: settings.minimap_distance / 100.,
                images: settings.minimap_images,
            },
            egui::Rect::from_min_max(
                normalize(world_min[0], world_min[1]),
                normalize(world_max[0], world_max[1]),
            ),
        );
        // While the grip moves only the shown size changes; the setting is saved
        // once, on release.
        if let Some(size) = response.size {
            c.settings.minimap_size = size;
        }
        if response.resized {
            intents.push(Intent::PreferencesDirty);
        }
        if let Some(p) = response.navigate {
            view.camera.origin = [
                bounds.x + p.x * bounds.width - view.viewport.center().x / view.camera.zoom,
                bounds.y + p.y * bounds.height - view.viewport.center().y / view.camera.zoom,
            ];
        }
    }
}

/// The rectangle of a selection drag in progress.
fn marquee(ui: &mut egui::Ui, c: &Canvas<'_>) {
    let drag = c.drag;
    let moving = c.moving;
    if let Some((a, b, false)) = drag
        && moving.is_none()
    {
        ui.painter().rect_stroke(
            egui::Rect::from_two_pos(egui::pos2(a[0], a[1]), egui::pos2(b[0], b[1])),
            moth_ui::tokens(ui.ctx()).radius_none as f32,
            egui::Stroke::new(1., moth_ui::tokens(ui.ctx()).accent),
            egui::StrokeKind::Inside,
        );
    }
}

fn selection_frame(
    ui: &mut egui::Ui,
    frame: egui::Rect,
    multiple: bool,
    show: bool,
    hot: Option<usize>,
) {
    if multiple && show {
        moth_ui::canvas::selection(
            ui,
            [
                frame.left_top(),
                frame.right_top(),
                frame.left_bottom(),
                frame.right_bottom(),
            ],
            hot,
        );
    }
}

/// Outlines share the displayed geometry, including sway, lift and transitions.
/// Resize handles of an outline: whether a hovered item shows them, and the corner
/// under the pointer.
#[derive(Clone, Copy, Default)]
struct Handles {
    resizable: bool,
    hot: Option<usize>,
}
fn outline(
    ui: &mut egui::Ui,
    camera: &Camera,
    item: &Item,
    selected: bool,
    hover: f32,
    enabled: bool,
    Handles { resizable, hot }: Handles,
) {
    if !enabled || (!selected && hover <= 0. && hot.is_none()) {
        return;
    }
    let opacity = ui.opacity();
    ui.multiply_opacity(item.transform.opacity);
    let corners = screen_corners(camera, item.rect, item.transform.rotation);
    if selected {
        moth_ui::canvas::selection(ui, corners, hot);
    } else {
        let alpha = if hot.is_some() { 1f32 } else { hover }.max(hover) * 0.65;
        ui.painter().add(egui::Shape::closed_line(
            vec![corners[0], corners[1], corners[3], corners[2]],
            egui::Stroke::new(1., moth_ui::tokens(ui.ctx()).accent.gamma_multiply(alpha)),
        ));
        if resizable {
            moth_ui::canvas::handles(ui, corners, alpha, hot);
        }
    }
    ui.set_opacity(opacity);
}

/// Frame corners in screen space, so the canvas can outline a rotated selection.
fn screen_corners(camera: &Camera, rect: Rect, rotation: f32) -> [egui::Pos2; 4] {
    rect.corners(rotation).map(|corner| {
        let point = camera.screen(corner);
        egui::pos2(point[0], point[1])
    })
}

fn draw_image_mark(ui: &egui::Ui, camera: &Camera, item: &Item) {
    use moth_ui::{
        icons::{self, Icon},
        theme::{IMAGE_MARK_ICON_SIZE, IMAGE_MARK_SIZE},
    };
    let mark = item.transform.image_mark;
    let icon = match mark {
        ImageMark::None => return,
        ImageMark::Star => Icon::Star,
        ImageMark::Diamond => Icon::Diamond,
        ImageMark::Yellow | ImageMark::Blue | ImageMark::Green => Icon::Dot,
    };
    let envelope = item.rect.rotated_envelope(item.transform.rotation);
    let [x, y] = camera.screen([item.rect.x + item.rect.width / 2., envelope.lower()[1]]);
    let tokens = moth_ui::tokens(ui.ctx());
    let radius = IMAGE_MARK_SIZE / 2.;
    let center = egui::pos2(x, y - radius - f32::from(tokens.space_tight));
    ui.painter().circle(
        center,
        radius,
        tokens.surface,
        egui::Stroke::new(1., tokens.border),
    );
    let color = super::surfaces::mark_color(tokens, mark).unwrap_or(tokens.accent_text);
    icons::paint(
        ui,
        egui::Rect::from_center_size(center, egui::Vec2::splat(IMAGE_MARK_ICON_SIZE)),
        icon,
        color,
    );
}

/// Draws a color gamut card in screen space: its title, the wheel in the card's view,
/// the main colors in its order, and a dashed arrow to the image it was measured from
/// while that image is on the board. Like notes, it is drawn above images.
fn draw_gamut(ui: &egui::Ui, camera: &Camera, item: &Item, scene: &moth_scene::Scene) {
    let Some(gamut) = item.gamut() else {
        return;
    };
    let tokens = moth_ui::tokens(ui.ctx());
    let opacity = item.transform.opacity;
    let corners = item.rect.corners(0.).map(|corner| {
        let s = camera.screen(corner);
        egui::pos2(s[0], s[1])
    });
    let card = egui::Rect::from_min_max(corners[0], corners[3]);
    if !ui.clip_rect().expand(card.width()).intersects(card) {
        return;
    }
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    let image = gamut.image.and_then(|id| scene.get(id));
    // Arrow first, so the card covers its start.
    if let Some(image) = image {
        let bounds = moth_scene::footprint(image);
        let a = camera.screen([bounds.x, bounds.y]);
        let b = camera.screen([bounds.x + bounds.width, bounds.y + bounds.height]);
        let target = egui::Rect::from_min_max(egui::pos2(a[0], a[1]), egui::pos2(b[0], b[1]));
        let from = edge_point(card, target.center());
        let to = edge_point(target, card.center());
        if (to - from).length() > 12. {
            let color = tokens.accent.gamma_multiply(0.85 * opacity);
            let width = (card.width() / 160.).clamp(1., 4.);
            let direction = (to - from).normalized();
            let tip = to - direction * width * 2.;
            painter.extend(egui::Shape::dashed_line(
                &[from, tip],
                egui::Stroke::new(width, color),
                width * 4.,
                width * 3.,
            ));
            let size = width * 5.;
            let side = egui::vec2(-direction.y, direction.x);
            painter.line_segment(
                [tip, tip - direction * size + side * size * 0.6],
                egui::Stroke::new(width, color),
            );
            painter.line_segment(
                [tip, tip - direction * size - side * size * 0.6],
                egui::Stroke::new(width, color),
            );
        }
    }
    let unit = card.width() / 320.;
    let radius = tokens.radius_l as f32 * unit;
    painter.rect_filled(card, radius, tokens.note_fill().gamma_multiply(opacity));
    painter.rect_stroke(
        card,
        radius,
        egui::Stroke::new(1., tokens.border.gamma_multiply(opacity)),
        egui::StrokeKind::Inside,
    );
    let pad = 16. * unit;
    let readable = 13. * unit >= 6.;
    let header = if readable {
        painter.text(
            card.left_top() + egui::vec2(pad, pad),
            egui::Align2::LEFT_TOP,
            moth_ui::text(moth_ui::Text::ColorGamut),
            egui::FontId::proportional(15. * unit),
            tokens.text.gamma_multiply(opacity),
        );
        pad + 22. * unit
    } else {
        pad
    };
    if readable && image.is_some_and(|image| gamut.stale(image)) {
        // The image was cropped, flipped or reframed after measuring.
        let font = egui::FontId::proportional(11. * unit);
        let label = moth_ui::text(moth_ui::Text::GamutStale).to_owned();
        let galley = painter.layout_no_wrap(label, font, tokens.on_accent);
        let size = galley.size() + egui::vec2(16. * unit, 8. * unit);
        let badge = egui::Rect::from_min_size(
            egui::pos2(card.right() - pad - size.x, card.top() + pad - 2. * unit),
            size,
        );
        painter.rect_filled(badge, size.y / 2., tokens.accent.gamma_multiply(opacity));
        painter.galley(
            badge.min + egui::vec2(8. * unit, 4. * unit),
            galley,
            tokens.on_accent,
        );
    }
    let ordered = gamut.ordered();
    let swatch = 30. * unit;
    let label = if readable { 16. * unit } else { 0. };
    let bottom = pad + swatch + label;
    let room = egui::Rect::from_min_max(
        card.left_top() + egui::vec2(pad, header + pad * 0.5),
        card.right_bottom() - egui::vec2(pad, bottom + pad * 0.5),
    );
    let diameter = room.width().min(room.height());
    if diameter > 8. {
        let marks = super::tools::gamut_marks(&ordered);
        moth_ui::gamut::Wheel {
            grid: &gamut.grid,
            hues: moth_scene::GAMUT_HUES,
            rings: moth_scene::GAMUT_RINGS,
            view: gamut.view,
            marks: &marks,
        }
        .paint(&painter, room.center(), diameter / 2.);
    }
    let count = ordered.len().max(1) as f32;
    let gap = 6. * unit;
    let width = (card.width() - pad * 2. - gap * (count - 1.)) / count;
    let top = card.bottom() - pad - swatch - label;
    for (number, (rgb, _)) in ordered.iter().enumerate() {
        let left = card.left() + pad + number as f32 * (width + gap);
        let rect = egui::Rect::from_min_size(egui::pos2(left, top), egui::vec2(width, swatch));
        let fill = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]).gamma_multiply(opacity);
        painter.rect_filled(rect, 6. * unit, fill);
        if readable {
            if gamut.view == 2 {
                painter.text(
                    rect.left_top() + egui::vec2(4. * unit, 3. * unit),
                    egui::Align2::LEFT_TOP,
                    (number + 1).to_string(),
                    egui::FontId::proportional(10. * unit),
                    if super::tools::light_color(*rgb) {
                        egui::Color32::from_gray(25)
                    } else {
                        egui::Color32::WHITE
                    },
                );
            }
            painter.text(
                egui::pos2(rect.left(), rect.bottom() + 3. * unit),
                egui::Align2::LEFT_TOP,
                format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
                egui::FontId::monospace((9. * unit).min(width / 6.)),
                tokens.text_muted.gamma_multiply(opacity),
            );
        }
    }
}

/// The lines a dragged selection snapped to, in the accent color, with a small cross
/// at each end.
fn guides(ui: &egui::Ui, camera: &Camera, guides: &[super::snap::Guide]) {
    let color = moth_ui::tokens(ui.ctx()).accent;
    let stroke = egui::Stroke::new(1., color);
    for [a, b] in guides {
        let [a, b] = [a, b].map(|p| {
            let s = camera.screen(*p);
            egui::pos2(s[0], s[1])
        });
        ui.painter().line_segment([a, b], stroke);
        for end in [a, b] {
            let d = 3.;
            ui.painter()
                .line_segment([end + egui::vec2(-d, -d), end + egui::vec2(d, d)], stroke);
            ui.painter()
                .line_segment([end + egui::vec2(-d, d), end + egui::vec2(d, -d)], stroke);
        }
    }
}

/// Smallest distance between grid marks on screen, in points; a finer grid steps up
/// to every [`GRID_MAJOR`]-th line so it never turns into a gray haze.
const GRID_MIN_SCREEN: f32 = 12.;
/// Every this many grid lines one is drawn stronger.
pub(super) const GRID_MAJOR: u32 = 4;
/// The board grid at the current zoom, in logical points, or `None` when hidden.
pub(super) fn board_grid(
    settings: &super::settings::Settings,
    camera: Camera,
    tokens: &moth_ui::theme::Tokens,
) -> Option<moth_render::Grid> {
    let points = settings.snap_points;
    let step = if points {
        settings.grid_spacing
    } else {
        settings.grid_size
    };
    let mut world = grid_spacing(step, camera.zoom);
    if !world.is_finite() || world <= 0. {
        return None;
    }
    world = world.max(f32::MIN_POSITIVE);
    let lines = !points && settings.grid_style == 1;
    let [r, g, b, a] = if points { tokens.grid } else { tokens.text }.to_array();
    Some(moth_render::Grid {
        offset: camera.screen([0., 0.]),
        spacing: world * camera.zoom,
        lines,
        color: [
            f32::from(r) / 255.,
            f32::from(g) / 255.,
            f32::from(b) / 255.,
            if points {
                f32::from(a) / 255.
            } else if lines {
                0.16
            } else {
                0.32
            },
        ],
        major: GRID_MAJOR,
        minor: if lines { 0.45 } else { 0.6 },
        size: if points {
            tokens.grid_radius
        } else if lines {
            0.5
        } else {
            1.2
        },
    })
}
/// The world spacing actually drawn: the grid size, or a multiple of it by powers of
/// [`GRID_MAJOR`] when zoomed out so far that marks would crowd.
pub(super) fn grid_spacing(size: f32, zoom: f32) -> f32 {
    let mut world = size;
    let mut steps = 0;
    while world * zoom < GRID_MIN_SCREEN && steps < 12 {
        world *= GRID_MAJOR as f32;
        steps += 1;
    }
    world
}

/// Where the line from `rect`'s center towards `toward` leaves the rectangle.
fn edge_point(rect: egui::Rect, toward: egui::Pos2) -> egui::Pos2 {
    let d = toward - rect.center();
    if d.x.abs() < f32::EPSILON && d.y.abs() < f32::EPSILON {
        return rect.center();
    }
    let scale = (rect.width() / 2. / d.x.abs()).min(rect.height() / 2. / d.y.abs());
    rect.center() + d * scale.min(1.)
}

fn draw_stroke(ui: &egui::Ui, camera: &Camera, item: &Item) {
    let Some(stroke) = item.stroke() else { return };
    let r = item.rect;
    let (sin, cos) = item.transform.rotation.sin_cos();
    let screen = |[x, y]: [f32; 2]| {
        let dx = (x - 0.5) * r.width * if item.transform.flip[0] { -1. } else { 1. };
        let dy = (y - 0.5) * r.height * if item.transform.flip[1] { -1. } else { 1. };
        let [x, y] = camera.screen([
            r.x + r.width / 2. + dx * cos - dy * sin,
            r.y + r.height / 2. + dx * sin + dy * cos,
        ]);
        egui::pos2(x, y)
    };
    let points = match stroke.dot_center() {
        Some(center) => vec![screen(center)],
        None => stroke.points.iter().copied().map(screen).collect(),
    };
    paint_ink(
        ui,
        points,
        stroke.world_width(r) * camera.zoom,
        stroke.color,
        item.transform.opacity,
    );
}

// Paint directly from the gesture. A frame should never build a scene item or
// wait for the journal to show a freehand mark under the pointer.
fn draw_live_ink(ui: &egui::Ui, camera: &Camera, drawing: &super::gesture::Drawing) {
    let points = drawing
        .freehand_path()
        .into_iter()
        .map(|world| {
            let [x, y] = camera.screen(world);
            egui::pos2(x, y)
        })
        .collect();
    paint_ink(
        ui,
        points,
        drawing.width * camera.zoom,
        drawing.color,
        drawing.style.opacity(),
    );
}

// A translucent polyline cannot use overlapping triangles at tight bends.
// Rasterize the entire outline once, then blend disjoint spans in canvas order.
fn marker_mesh(
    points: &[egui::Pos2],
    width: f32,
    color: egui::Color32,
    clip: egui::Rect,
    scale: f32,
) -> Option<egui::Mesh> {
    use tiny_skia::{FillRule, LineCap, LineJoin, Mask, PathBuilder, Stroke, Transform};
    let bounds = egui::Rect::from_points(points)
        .expand(width * 0.5)
        .intersect(clip);
    if !bounds.is_positive() || !bounds.is_finite() {
        return None;
    }
    let origin = (bounds.min * scale).floor();
    let size = (bounds.max * scale).ceil() - origin;
    let mut path = PathBuilder::new();
    let start = *points.first()? * scale - origin;
    path.move_to(start.x, start.y);
    for point in &points[1..] {
        let p = *point * scale - origin;
        path.line_to(p.x, p.y);
    }
    let outline = path.finish()?.stroke(
        &Stroke {
            width: width * scale,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        },
        1.,
    )?;
    let mut mask = Mask::new(size.x as u32, size.y as u32)?;
    mask.fill_path(&outline, FillRule::Winding, true, Transform::identity());
    let mut mesh = egui::Mesh::default();
    for (y, row) in mask.data().chunks_exact(mask.width() as usize).enumerate() {
        let mut x = 0;
        for span in row.chunk_by(|a, b| a == b) {
            if span[0] != 0 {
                let min = origin + egui::vec2(x as f32, y as f32);
                let max = min + egui::vec2(span.len() as f32, 1.);
                mesh.add_colored_rect(
                    egui::Rect::from_min_max(min / scale, max / scale),
                    color.gamma_multiply(f32::from(span[0]) / 255.),
                );
            }
            x += span.len();
        }
    }
    Some(mesh)
}

fn paint_ink(
    ui: &egui::Ui,
    mut points: Vec<egui::Pos2>,
    width: f32,
    [r, g, b]: [u8; 3],
    opacity: f32,
) {
    if opacity <= 0. || !width.is_finite() || width <= 0. {
        return;
    }
    let color = egui::Color32::from_rgb(r, g, b).gamma_multiply(opacity);
    let painter = ui.painter();
    let stroke = egui::Stroke::new(width, color);
    let cap = |point| painter.circle_filled(point, width / 2., color);
    match points.as_slice() {
        [point] => {
            cap(*point);
        }
        [_, _, ..] if opacity < 1. => {
            if let Some(mesh) = marker_mesh(
                &points,
                width,
                color,
                painter.clip_rect(),
                painter.pixels_per_point(),
            ) {
                painter.add(egui::Shape::mesh(mesh));
            }
        }
        [start, end] => {
            painter.line_segment([*start, *end], stroke);
            cap(*start);
            cap(*end);
        }
        // An arrow retraces one wing. Joining that reversal as a polyline doubles its width.
        [start, tip, left, back, right] if tip == back => {
            for point in [start, left, right] {
                painter.line_segment([*point, *tip], stroke);
                cap(*point);
            }
            cap(*tip);
        }
        _ if points.len() > 3 && points.first() == points.last() => {
            points.pop();
            painter.add(egui::Shape::closed_line(points, stroke));
        }
        _ => {
            painter.add(egui::Shape::line(points, stroke));
        }
    }
}

fn annotation_cursor(ui: &egui::Ui, c: &Canvas<'_>, view: &View) {
    use super::gesture::{ERASER_RADIUS, Tool, connector_target};
    let Some([x, y]) = c.pointer else { return };
    let point = egui::pos2(x, y);
    let ctx = ui.ctx();
    if c.overlay
        || c.board.locked
        || c.board.intake.loading
        || c.tools.blocked()
        || c.drag.is_some()
        || !view.viewport.contains(point)
        || ctx
            .layer_id_at(point)
            .is_some_and(|layer| layer.order != egui::Order::Background)
    {
        return;
    }
    let tokens = moth_ui::tokens(ctx);
    match *c.tool {
        Tool::Draw(style) if c.drawing.is_none() && style.freehand() => {
            let radius = c.settings.annotation_width(style) / 2.;
            let [r, g, b] = c.settings.annotation_rgb(style);
            let ink = egui::Color32::from_rgb(r, g, b).gamma_multiply(style.opacity());
            ui.painter()
                .circle(point, radius, ink, egui::Stroke::new(1., tokens.text));
        }
        Tool::Erase => {
            ui.painter()
                .circle_stroke(point, ERASER_RADIUS, egui::Stroke::new(3., tokens.canvas));
            ui.painter()
                .circle_stroke(point, ERASER_RADIUS, egui::Stroke::new(1., tokens.text));
        }
        Tool::Connect => {
            let from = c.drawing.and_then(|drawing| drawing.from);
            let world = view.camera.world([x, y]);
            if let Some(item) = connector_target(c.board, world, from) {
                let corners = item.rect.corners(item.transform.rotation);
                let path = [0, 1, 3, 2, 0].map(|index| {
                    let [x, y] = view.camera.screen(corners[index]);
                    egui::pos2(x, y)
                });
                ui.painter().add(egui::Shape::line(
                    path.to_vec(),
                    egui::Stroke::new(2., tokens.accent),
                ));
            }
        }
        _ => {}
    }
}

// Below this physical size glyph contours collapse; draw only the note's silhouette.
const MIN_NOTE_TEXT_PX: f32 = 6.;

fn note_text_visible(item: &Item, zoom: f32, pixels_per_point: f32) -> bool {
    item.note_font_size() * zoom * pixels_per_point >= MIN_NOTE_TEXT_PX
}

/// Draws a note's card and text in screen space. shortcut: notes render in the
/// UI layer, above images, ignoring z-interleave with images; upgrade with a
/// text pipeline in the renderer when stacking between the two matters.
fn draw_note(ui: &egui::Ui, camera: &Camera, item: &Item) {
    let Some(text) = item.note() else {
        return;
    };
    let zoom = camera.zoom;
    if item.transform.opacity <= 0. {
        return;
    }
    let tokens = moth_ui::tokens(ui.ctx());
    let readable = note_text_visible(item, zoom, ui.ctx().pixels_per_point());
    let rotation = item.transform.rotation;
    let corners = item.rect.corners(rotation).map(|corner| {
        let s = camera.screen(corner);
        egui::pos2(s[0], s[1])
    });
    if item.transform.note_kind != NoteKind::Label || !readable {
        let center = corners[0].lerp(corners[3], 0.5);
        let card = egui::Rect::from_center_size(
            center,
            egui::vec2(item.rect.width * zoom, item.rect.height * zoom),
        );
        let paper = tokens.note_paper(item.transform.note_color, zoom, item.transform.opacity);
        if readable {
            ui.painter().add(
                paper
                    .shadow
                    .as_shape(card, paper.corner_radius)
                    .with_angle(rotation),
            );
        }
        let fill = if item.transform.note_kind == NoteKind::Label {
            tokens.text_muted.gamma_multiply(item.transform.opacity)
        } else {
            paper.fill
        };
        ui.painter().add(
            egui::epaint::RectShape::filled(card, paper.corner_radius, fill).with_angle(rotation),
        );
    }
    if !readable {
        return;
    }
    let color = note_ink(tokens, item.transform.note_kind).gamma_multiply(item.transform.opacity);
    let (galley, inset, scale) = fitted_note(ui.ctx(), item, text, zoom, color);
    let (sin, cos) = rotation.sin_cos();
    let inset = inset * scale;
    let start = corners[0] + egui::vec2(inset * (cos - sin), inset * (sin + cos));
    let clip = egui::Rect::from_points(&corners);
    let painter = ui.painter().with_clip_rect(clip);
    let origin = if scale == 1. { start } else { egui::Pos2::ZERO };
    let index =
        painter.add(egui::epaint::TextShape::new(origin, galley, color).with_angle(rotation));
    if scale != 1. {
        ui.ctx().graphics_mut(|layers| {
            layers
                .entry(painter.layer_id())
                .mutate_shape(index, |shape| {
                    shape.transform_after_tessellation =
                        egui::emath::TSTransform::new(start.to_vec2(), scale);
                });
        });
    }
}

fn note_ink(tokens: moth_ui::Tokens, kind: NoteKind) -> egui::Color32 {
    if kind == NoteKind::Label {
        tokens.text
    } else {
        tokens.note_ink
    }
}

pub(super) fn note_editor_id(id: Uuid) -> egui::Id {
    egui::Id::unique(("note_text", id))
}

fn note_editor(
    ui: &mut egui::Ui,
    editing: &mut Editing,
    zoom: f32,
) -> egui::text_edit::TextEditOutput {
    let id = note_editor_id(editing.id);
    super::note_edit::list_indent_key(ui, id, editing);
    let cursor = super::note_edit::cursor(ui.ctx(), id);
    super::note_edit::record_input(ui.ctx(), editing, cursor);
    let tokens = moth_ui::tokens(ui.ctx());
    let font_size = editing.font_size * zoom;
    let width = (editing.width * zoom).min(ui.available_width()).max(1.);
    let padding = editing
        .kind
        .padding(font_size, editing.wrap)
        .min(width / 4.);
    let ink = note_ink(tokens, editing.kind);
    let markup = editing.markup || editing.inline_typing.is_some_and(|style| style != 0);
    let indent = markup && !editing.draft.text.is_empty();
    let frame = if editing.kind == NoteKind::Label {
        egui::Frame::new()
    } else {
        let visuals = ui.visuals_mut();
        visuals.text_cursor.stroke.color = ink;
        visuals.weak_text_color = Some(ink.gamma_multiply(0.8));
        tokens.note_paper(editing.color, zoom, 1.)
    };
    let min_height = if editing.kind == NoteKind::Card && editing.wrap {
        font_size * moth_ui::theme::NOTE_HEIGHT_EM
    } else {
        0.
    };
    let hint = if editing.kind == NoteKind::Card {
        moth_ui::text(moth_ui::Text::NoteDraftPlaceholder)
    } else {
        ""
    };
    let output = {
        let list_breaks = if markup {
            ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter_map(super::note_edit::ListBreak::from_event)
                    .collect()
            })
        } else {
            Default::default()
        };
        let styles = std::cell::RefCell::new(&mut editing.draft.styles);
        let mut buffer = super::note_edit::Buffer {
            text: &mut editing.draft.text,
            styles: &styles,
            typing: editing.inline_typing,
            replaced_style: None,
            list_breaks,
        };
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, available: f32| {
            let text = text.as_str();
            let width = available.max(1.);
            let styles = styles.borrow();
            if markup && styles.len() == text.len() {
                let job = editable_note_job(text, &styles, font_size, width, ink);
                center_rows(
                    ui.ctx().fonts_mut(|fonts| fonts.layout_job(job)),
                    text,
                    Some(width),
                )
            } else {
                note_galley(ui.ctx(), text, font_size, Some(width), ink)
            }
        };
        egui::TextEdit::multiline(&mut buffer)
            .hint_text(hint)
            .font(egui::FontId::proportional(font_size))
            .layouter(&mut layouter)
            .id(id)
            .event_filter(egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                tab: indent,
                escape: true,
            })
            .char_limit(moth_scene::MAX_NOTE_BYTES)
            .desired_width(width)
            .desired_rows(1)
            .min_size(egui::vec2(0., min_height))
            .frame(frame.inner_margin(padding))
            .show(ui)
    };
    if output.response.changed() {
        editing.markup = markup;
        editing.error = None;
        super::note_edit::record_input(ui.ctx(), editing, output.cursor_range.unwrap_or_default());
    } else if output.cursor_range.is_some_and(|next| next != cursor) {
        editing.inline_typing = None;
    }
    super::note_edit::show_typed_marker(ui.ctx(), editing, &output);
    output
}

fn editable_note_job(
    text: &str,
    styles: &[u8],
    font_size: f32,
    width: f32,
    ink: egui::Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let highlight = moth_ui::Tokens::LIGHT.highlight;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let (_, style, body) = NoteLine::parse(line);
        let size = font_size * style.scale();
        let prefix = line.len() - body.len();
        if prefix > 0 {
            let format = if matches!(
                style,
                NoteLine::Heading
                    | NoteLine::Title
                    | NoteLine::Center
                    | NoteLine::Code
                    | NoteLine::Plain
            ) {
                egui::TextFormat {
                    font_id: egui::FontId::proportional(0.01),
                    color: egui::Color32::TRANSPARENT,
                    ..span_format(0, size, ink, highlight)
                }
            } else {
                span_format(0, size, ink, highlight)
            };
            job.append(&line[..prefix], 0., format);
        }
        let mut start = 0;
        for group in styles[offset + prefix..offset + line.len()].chunk_by(|a, b| a == b) {
            let end = start + group.len();
            job.append(
                &body[start..end],
                0.,
                paragraph_format(style, group[0], size, ink, highlight),
            );
            start = end;
        }
        offset += line.len();
    }
    job
}

fn note_galley(
    ctx: &egui::Context,
    text: &str,
    font_size: f32,
    width: Option<f32>,
    color: egui::Color32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_format(
        text.to_owned(),
        egui::TextFormat {
            font_id: egui::FontId::proportional(font_size),
            color,
            line_height: Some(font_size * 1.3),
            ..Default::default()
        },
    );
    job.wrap.max_width = width.unwrap_or(f32::INFINITY);
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

fn center_rows(
    mut galley: std::sync::Arc<egui::Galley>,
    text: &str,
    width: Option<f32>,
) -> std::sync::Arc<egui::Galley> {
    if text.contains("-> ") {
        let width = width.unwrap_or_else(|| galley.size().x);
        let mut lines = text.split('\n');
        let mut line = lines.next();
        for row in &mut std::sync::Arc::make_mut(&mut galley).rows {
            if line.is_some_and(|s| NoteLine::parse(s).1 == NoteLine::Center) {
                row.pos.x = ((width - row.size.x) * 0.5).max(0.);
            }
            if row.ends_with_newline {
                line = lines.next();
            }
        }
    }
    galley
}

fn formatted_note(
    ctx: &egui::Context,
    text: &str,
    size: f32,
    width: Option<f32>,
    color: egui::Color32,
    markup: bool,
    kind: NoteKind,
) -> std::sync::Arc<egui::Galley> {
    if !markup && !has_link(text) {
        return note_galley(ctx, text, size, width, color);
    }
    let highlight = if kind == NoteKind::Label {
        moth_ui::tokens(ctx).highlight
    } else {
        moth_ui::Tokens::LIGHT.highlight
    };
    let style = NoteLayout {
        size: size.to_bits(),
        width: width.unwrap_or(f32::INFINITY).to_bits(),
        color,
        highlight,
        markup,
        link_label: moth_ui::text(moth_ui::Text::JumpToItem),
    };
    // Keep parsed jobs across frames. Egui still owns the galleys and can replace
    // them when the font atlas or screen scale changes.
    let job = if text.len() <= 1024 {
        ctx.memory_mut(|memory| memory.caches.cache::<NoteLayouts>().job(text, style))
    } else {
        note_layout_job(text, style)
    };
    let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
    if markup {
        center_rows(galley, text, width)
    } else {
        galley
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct NoteLayout {
    size: u32,
    width: u32,
    color: egui::Color32,
    highlight: egui::Color32,
    markup: bool,
    link_label: &'static str,
}

#[derive(Default)]
struct NoteLayouts(std::collections::HashMap<u64, CachedNoteLayout>);

struct CachedNoteLayout {
    text: String,
    style: NoteLayout,
    job: egui::text::LayoutJob,
    used: bool,
}

impl NoteLayouts {
    fn job(&mut self, text: &str, style: NoteLayout) -> egui::text::LayoutJob {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        (text, style).hash(&mut hasher);
        let key = hasher.finish();
        if let Some(entry) = self.0.get_mut(&key)
            && entry.text == text
            && entry.style == style
        {
            entry.used = true;
            return entry.job.clone();
        }
        let job = note_layout_job(text, style);
        if self.0.len() < 128 {
            self.0.insert(
                key,
                CachedNoteLayout {
                    text: text.to_owned(),
                    style,
                    job: job.clone(),
                    used: true,
                },
            );
        }
        job
    }
}

impl egui::cache::CacheTrait for NoteLayouts {
    fn update(&mut self) {
        self.0.retain(|_, entry| std::mem::take(&mut entry.used));
    }

    fn len(&self) -> usize {
        self.0.len()
    }
}

fn note_layout_job(text: &str, style: NoteLayout) -> egui::text::LayoutJob {
    let size = f32::from_bits(style.size);
    let color = style.color;
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::from_bits(style.width);
    for line in text.split_inclusive('\n') {
        let (indent, line_style, body) = note_line(line, style.markup);
        let font = size * line_style.scale();
        let base = egui::TextFormat {
            font_id: egui::FontId::proportional(font),
            color,
            line_height: Some(font * 1.3),
            ..Default::default()
        };
        job.append(indent, 0., base.clone());
        job.append(&line_style.marker(), 0., base.clone());
        if line_style == NoteLine::Code {
            job.append(
                body,
                0.,
                paragraph_format(line_style, 0, font, color, style.highlight),
            );
        } else if let Some((_, label)) = parse_note_link(body, style.link_label) {
            job.append(
                label,
                0.,
                span_format(moth_scene::span::UNDERLINE, font, color, style.highlight),
            );
            if body.ends_with('\n') {
                job.append("\n", 0., base);
            }
        } else if !style.markup {
            job.append(body, 0., base);
        } else {
            for run in moth_scene::inline_spans(body) {
                job.append(
                    run.text,
                    0.,
                    paragraph_format(line_style, run.style, font, color, style.highlight),
                );
            }
        }
    }
    job
}

fn paragraph_format(
    line: NoteLine,
    bits: u8,
    size: f32,
    color: egui::Color32,
    highlight: egui::Color32,
) -> egui::TextFormat {
    let mut format = span_format(bits, size, color, highlight);
    match line {
        NoteLine::Code => {
            format.font_id = egui::FontId::monospace(size);
            format.background = highlight.gamma_multiply(0.35);
        }
        NoteLine::Quote => format.italics = true,
        _ => {}
    }
    format
}

/// The [`egui::TextFormat`] for one inline run, carrying bold/italic faces and the
/// underline, strike and highlight decorations.
fn span_format(
    style: u8,
    size: f32,
    color: egui::Color32,
    highlight: egui::Color32,
) -> egui::TextFormat {
    use moth_scene::span;
    let family = match style & (span::BOLD | span::ITALIC) {
        3 => "Noto Sans Bold Italic",
        1 => "Noto Sans Bold",
        2 => "Noto Sans Italic",
        _ => "",
    };
    let font_id = if family.is_empty() {
        egui::FontId::proportional(size)
    } else {
        egui::FontId::new(size, egui::FontFamily::Name(family.into()))
    };
    let line = egui::Stroke::new((size / 16.).max(1.), color);
    egui::TextFormat {
        font_id,
        color,
        line_height: Some(size * 1.3),
        underline: if style & span::UNDERLINE != 0 {
            line
        } else {
            egui::Stroke::NONE
        },
        strikethrough: if style & span::STRIKE != 0 {
            line
        } else {
            egui::Stroke::NONE
        },
        background: if style & span::HIGHLIGHT != 0 {
            highlight
        } else {
            egui::Color32::TRANSPARENT
        },
        ..Default::default()
    }
}

pub(super) fn measure_note_frame(
    ctx: &egui::Context,
    text: &str,
    font_size: f32,
    width: Option<f32>,
    markup: bool,
    kind: NoteKind,
) -> [f32; 2] {
    let padding = kind.padding(font_size, width.is_some());
    let padding = width.map_or(padding, |w| padding.min(w / 4.));
    let galley = formatted_note(
        ctx,
        text,
        font_size,
        width.map(|w| (w - 2. * padding).max(1.)),
        note_ink(moth_ui::tokens(ctx), kind),
        markup,
        kind,
    );
    let min_height = if kind == NoteKind::Card && width.is_some() {
        font_size * moth_ui::theme::NOTE_HEIGHT_EM
    } else {
        0.
    };
    [
        width.unwrap_or(
            galley
                .rect
                .union(galley.mesh_bounds)
                .width()
                .max(font_size * 0.6)
                + 2. * padding,
        ),
        (galley
            .rect
            .union(galley.mesh_bounds)
            .height()
            .max(font_size * 1.3)
            + 2. * padding)
            .max(min_height),
    ]
}

/// Lay out the visible note in raster coordinates and return its scale to screen points.
fn fitted_note(
    ctx: &egui::Context,
    item: &Item,
    text: &str,
    zoom: f32,
    color: egui::Color32,
) -> (std::sync::Arc<egui::Galley>, f32, f32) {
    let font_size = item.note_font_size();
    let pixels_per_point = ctx.pixels_per_point();
    let screen_px = font_size * zoom * pixels_per_point;
    // Keep layouts and atlas glyphs stable over a continuous zoom gesture.
    let raster_px = if screen_px >= 64. {
        64.
    } else if screen_px >= 48. {
        48.
    } else {
        [8., 10., 12., 16., 20., 24., 28., 32.]
            .into_iter()
            .find(|&size| screen_px <= size + 0.001)
            .unwrap_or(32.)
    };
    let size = raster_px / pixels_per_point;
    let layout_zoom = size / font_size;
    let scale = zoom / layout_zoom;
    let w = item.rect.width * layout_zoom;
    let h = item.rect.height * layout_zoom;
    let inset = item
        .transform
        .note_kind
        .padding(size, item.transform.note_wrap)
        .min(w.min(h) / 4.);
    let wrap = item.transform.note_wrap.then_some((w - 2. * inset).max(1.));
    let markup = item.transform.note_markup;
    let kind = item.transform.note_kind;
    let mut galley = formatted_note(ctx, text, size, wrap, color, markup, kind);
    let bounds = galley.rect.union(galley.mesh_bounds);
    if bounds.max.x <= w - inset && bounds.max.y <= h - inset {
        return (galley, inset, scale);
    }
    let factor = ((w - 2. * inset) / bounds.width().max(f32::EPSILON))
        .min((h - 2. * inset) / bounds.height().max(f32::EPSILON))
        .clamp(0.00001, 1.);
    if factor < 1. {
        galley = formatted_note(
            ctx,
            text,
            (size * factor).max(0.01),
            wrap.map(|w| w * factor),
            color,
            markup,
            kind,
        );
    }
    (galley, inset, scale)
}

pub(super) fn has_link(text: &str) -> bool {
    text.contains(ITEM_LINK_PREFIX) || text.contains("file://") || text.contains("](")
}

const ITEM_LINK_PREFIX: &str = "mothref://item/";

pub(super) fn item_link(id: Uuid) -> String {
    format!("{ITEM_LINK_PREFIX}{id}")
}

#[derive(Debug, PartialEq)]
enum NoteTarget<'a> {
    Item(Uuid),
    File(&'a std::path::Path),
}

pub(super) fn link_line(body: &str) -> bool {
    parse_note_link(body, "•").is_some()
}

fn parse_note_link<'a>(body: &'a str, default_label: &'a str) -> Option<(NoteTarget<'a>, &'a str)> {
    let body = body.trim();
    let (destination, label) = if let Some(link) = body.strip_prefix('[') {
        let (label, destination) = link.strip_suffix(')')?.split_once("](")?;
        (destination, label)
    } else {
        (body, default_label)
    };
    if label.is_empty() {
        return None;
    }
    if let Some(value) = destination.strip_prefix(ITEM_LINK_PREFIX) {
        let id = Uuid::try_parse(value).ok()?;
        return (id.get_version_num() == 7).then_some((NoteTarget::Item(id), label));
    }
    let raw = destination.strip_prefix("file://").unwrap_or(destination);
    let path = if raw.as_bytes().get(2) == Some(&b':')
        && raw.starts_with('/')
        && raw.as_bytes()[1].is_ascii_alphabetic()
        && std::path::MAIN_SEPARATOR == '\\'
    {
        &raw[1..]
    } else {
        raw
    };
    if path.starts_with("//")
        || path.starts_with("\\\\")
        || path.contains(['"', '\0'])
        || path.chars().any(char::is_control)
    {
        return None;
    }
    let path = std::path::Path::new(path);
    (path.is_absolute()
        && path.file_name().is_some()
        && (body.starts_with('[') || destination.starts_with("file://")))
    .then_some((
        NoteTarget::File(path),
        if body.starts_with('[') { label } else { raw },
    ))
}

fn note_line(line: &str, markup: bool) -> (&str, NoteLine, &str) {
    if markup {
        NoteLine::parse(line)
    } else {
        ("", NoteLine::Plain, line)
    }
}

fn note_body_chars(body: &str, markup: bool, style: NoteLine) -> usize {
    if style == NoteLine::Code {
        return body.chars().count();
    }
    if let Some((_, label)) = parse_note_link(body, moth_ui::text(moth_ui::Text::JumpToItem)) {
        label.chars().count() + usize::from(body.ends_with('\n'))
    } else if markup {
        moth_scene::inline_spans(body)
            .iter()
            .map(|run| run.text.chars().count())
            .sum()
    } else {
        body.chars().count()
    }
}

fn note_position(
    ctx: &egui::Context,
    item: &Item,
    camera: &Camera,
    text: &str,
    pos: egui::Pos2,
) -> (std::sync::Arc<egui::Galley>, egui::Pos2) {
    let [x, y] = camera.screen(item.rect.corners(item.transform.rotation)[0]);
    let (sin, cos) = item.transform.rotation.sin_cos();
    let (galley, inset, scale) = fitted_note(
        ctx,
        item,
        text,
        camera.zoom,
        note_ink(moth_ui::tokens(ctx), item.transform.note_kind),
    );
    let dx = pos.x - x;
    let dy = pos.y - y;
    let local = egui::pos2(
        (dx * cos + dy * sin) / scale - inset,
        (-dx * sin + dy * cos) / scale - inset,
    );
    (galley, local)
}

fn note_link_at<'a>(
    ctx: &egui::Context,
    item: &'a Item,
    camera: &Camera,
    pos: egui::Pos2,
) -> Option<NoteTarget<'a>> {
    let text = item.note()?;
    if item.transform.opacity <= 0.
        || !has_link(text)
        || !note_text_visible(item, camera.zoom, ctx.pixels_per_point())
    {
        return None;
    }
    let (galley, point) = note_position(ctx, item, camera, text, pos);
    let mut offset = 0;
    let mut character = None;
    for row in &galley.rows {
        if row.rect().contains(point) {
            let x = point.x - row.pos.x;
            character = row
                .glyphs
                .iter()
                .position(|glyph| x >= glyph.pos.x && x < glyph.max_x())
                .map(|column| offset + column);
            break;
        }
        offset += row.glyphs.len() + usize::from(row.ends_with_newline);
    }
    let character = character?;
    let markup = item.transform.note_markup;
    let label = moth_ui::text(moth_ui::Text::JumpToItem);
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let (indent, style, body) = note_line(line, markup);
        start += indent.chars().count() + style.marker().chars().count();
        if style != NoteLine::Code
            && let Some((id, label)) = parse_note_link(body, label)
            && (start..start + label.chars().count()).contains(&character)
        {
            return Some(id);
        }
        start += note_body_chars(body, markup, style);
    }
    None
}

fn note_checkbox_at(
    ctx: &egui::Context,
    item: &Item,
    camera: &Camera,
    pos: egui::Pos2,
) -> Option<usize> {
    let text = item.note()?;
    if !item.transform.note_markup
        || !note_text_visible(item, camera.zoom, ctx.pixels_per_point())
        || !text.contains(['[', '□', '▣'])
    {
        return None;
    }
    let (galley, local) = note_position(ctx, item, camera, text, pos);
    let mut raw_offset = 0;
    let mut display_offset = 0;
    for line in text.split_inclusive('\n') {
        let (indent, style, body) = NoteLine::parse(line);
        if matches!(style, NoteLine::Check(_)) {
            let marker_pos = display_offset + indent.len();
            let marker = galley.pos_from_cursor(egui::text::CCursor::new(marker_pos));
            let after = galley.pos_from_cursor(egui::text::CCursor::new(marker_pos + 1));
            if egui::Rect::from_min_max(
                marker.min,
                egui::pos2(
                    after.left().max(marker.left() + marker.height() / 2.),
                    marker.bottom(),
                ),
            )
            .contains(local)
            {
                return Some(raw_offset + indent.len());
            }
        }
        raw_offset += line.len();
        display_offset += indent.chars().count()
            + style.marker().chars().count()
            + note_body_chars(body, true, style);
    }
    None
}

/// The canvas viewport as a clip rectangle in physical pixels.
/// Covers the board while the full-resolution mode loads it into video memory, so the
/// user first sees the finished board rather than images appearing one by one.
pub(super) fn preload_cover(
    ui: &mut egui::Ui,
    viewport: egui::Rect,
    progress: moth_io::PreloadProgress,
) {
    if !viewport.is_finite() || !viewport.is_positive() {
        return;
    }
    // Called with the root UI after the canvas panel: the canvas images are drawn below
    // egui, so this opaque rect hides them while windows such as Settings stay above it.
    ui.painter().rect_filled(
        viewport,
        moth_ui::tokens(ui.ctx()).radius_none as f32,
        ui.visuals().panel_fill,
    );
    let width = viewport.width().clamp(1., 360.);
    egui::Area::new(egui::Id::unique("preload_progress"))
        .order(egui::Order::Foreground)
        .fixed_pos(viewport.center() - egui::vec2(width / 2., 24.))
        .interactable(false)
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.vertical_centered(|ui| {
                ui.label(moth_ui::text(moth_ui::Text::PreloadProgress));
                let fraction = if progress.total == 0 {
                    0.
                } else {
                    progress.done as f32 / progress.total as f32
                };
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .text(format!("{} / {}", progress.done, progress.total)),
                );
            });
        });
}
pub(super) fn canvas_clip(viewport: egui::Rect, scale: f32, size: [u32; 2]) -> [u32; 4] {
    if !viewport.is_finite() || !viewport.is_positive() {
        return [0, 0, size[0], size[1]];
    }
    let min = [
        (viewport.left() * scale).clamp(0., size[0].saturating_sub(1) as f32) as u32,
        (viewport.top() * scale).clamp(0., size[1].saturating_sub(1) as f32) as u32,
    ];
    let max = [
        (viewport.right() * scale).clamp((min[0] + 1) as f32, size[0] as f32) as u32,
        (viewport.bottom() * scale).clamp((min[1] + 1) as f32, size[1] as f32) as u32,
    ];
    [min[0], min[1], max[0] - min[0], max[1] - min[1]]
}

// Released previews remain authoritative until the journal acknowledges the move.
fn selection_presentation(
    item: &Item,
    transition: Option<Item>,
    returning: &std::collections::HashMap<Uuid, Item>,
) -> Option<Item> {
    returning.get(&item.id).cloned().or(transition)
}

/// The same logical displacement is used for preview and the eventual command.
pub(super) fn preview_rect(
    rect: Rect,
    drag: Option<([f32; 2], [f32; 2], bool)>,
    zoom: f32,
) -> Rect {
    if let Some((a, b, false)) = drag {
        Rect {
            x: rect.x + (b[0] - a[0]) / zoom,
            y: rect.y + (b[1] - a[1]) / zoom,
            ..rect
        }
    } else {
        rect
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn marker_turns_and_caps_have_single_coverage() {
        use egui::{Color32, Rect, pos2};
        let color = Color32::WHITE.gamma_multiply(0.35);
        let clip = Rect::from_min_max(pos2(0., 0.), pos2(100., 100.));
        let points = [pos2(20., 40.), pos2(80., 40.), pos2(20., 44.)];
        for scale in [1., 2.] {
            let mesh = super::marker_mesh(&points, 20., color, clip, scale).unwrap();
            let alpha = |x, y| {
                mesh.vertices
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|quad| {
                        Rect::from_min_max(quad[0].pos, quad[3].pos).contains(pos2(x, y))
                    })
                    .map(|quad| u32::from(quad[0].color.a()))
                    .sum::<u32>()
            };
            for x in 12..88 {
                assert_eq!(alpha(x as f32 + 0.25, 40.25), u32::from(color.a()));
            }
            assert_eq!(alpha(11.25, 32.25), 0);
            assert_eq!(alpha(88.25, 32.25), 0);
            assert_eq!(alpha(91.25, 40.25), 0);
        }
    }

    #[test]
    fn outlines_close_without_a_seam_and_arrow_wings_never_retrace() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let a = egui::pos2(20., 20.);
            let b = egui::pos2(60., 20.);
            let c = egui::pos2(60., 60.);
            let d = egui::pos2(20., 60.);
            super::paint_ink(ui, vec![a, b, c, d, a], 12., [200, 0, 0], 1.);
            super::paint_ink(ui, vec![d, b, a, b, c], 12., [200, 0, 0], 1.);
        });
        let mut segments = 0;
        let mut closed = 0;
        for shape in &output.shapes {
            match &shape.shape {
                egui::Shape::LineSegment { .. } => segments += 1,
                egui::Shape::Path(path) if path.closed && path.points.len() == 4 => closed += 1,
                _ => {}
            }
        }
        assert_eq!((closed, segments), (1, 3));
        output.textures_delta.clear();
    }

    #[test]
    fn preload_cover_waits_until_the_viewport_has_a_size() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            super::preload_cover(ui, egui::Rect::NOTHING, moth_io::PreloadProgress::default());
        });
        output.textures_delta.clear();
    }

    use super::*;
    #[test]
    fn local_links_require_an_absolute_path_and_preserve_spaces() {
        let path = std::env::temp_dir().join("Этюд 1.moth");
        let text = format!("[Доска]({})", path.display());
        assert_eq!(
            parse_note_link(&text, "Jump"),
            Some((NoteTarget::File(&path), "Доска"))
        );
        for invalid in [
            "[Bad](../board.moth)",
            "file://host/a",
            "[Bad](//host/path)",
            "[Bad](javascript:open)",
        ] {
            assert!(parse_note_link(invalid, "Jump").is_none());
        }
    }

    #[test]
    fn board_link_is_clickable_after_formatted_text_and_survives_zoom() {
        let ctx = egui::Context::default();
        let target = Uuid::now_v7();
        let text = format!("**Строка**\n[Next]({})\n- [ ] Continue", item_link(target));
        let mut item = Item::text(
            &text,
            Rect {
                x: 40.,
                y: 20.,
                width: 400.,
                height: 180.,
            },
            None,
        );
        item.transform.note_font_size = 24.;
        item.transform.note_markup = true;
        item.transform.note_wrap = true;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for zoom in [0.5, 1., 3.] {
                let camera = Camera {
                    zoom,
                    ..Default::default()
                };
                let (galley, inset, scale) = fitted_note(
                    ui.ctx(),
                    &item,
                    &text,
                    zoom,
                    note_ink(moth_ui::tokens(ui.ctx()), NoteKind::Card),
                );
                let row = galley.rows.iter().find(|row| row.text() == "Next").unwrap();
                let [x, y] = camera.screen([item.rect.x, item.rect.y]);
                let origin = egui::pos2(x + inset * scale, y + inset * scale);
                let on_link = origin + row.rect().center().to_vec2() * scale;
                assert_eq!(
                    note_link_at(ui.ctx(), &item, &camera, on_link),
                    Some(NoteTarget::Item(target))
                );
                let checkbox = galley
                    .rows
                    .iter()
                    .find(|row| row.text().starts_with('□'))
                    .unwrap();
                let on_check = origin
                    + (checkbox.pos.to_vec2()
                        + checkbox.glyphs[0].logical_rect().center().to_vec2())
                        * scale;
                assert_eq!(note_link_at(ui.ctx(), &item, &camera, on_check), None);
                assert_eq!(
                    note_checkbox_at(ui.ctx(), &item, &camera, on_check),
                    text.find("- [ ]")
                );
            }
        });
        output.textures_delta.clear();
        assert_eq!(
            parse_note_link(&item_link(target), "Jump"),
            Some((NoteTarget::Item(target), "Jump"))
        );
        assert!(parse_note_link("[External](https://example.com)", "Jump").is_none());
    }

    #[test]
    fn draft_and_saved_sticky_note_use_the_same_paper_and_soft_shadow() {
        let ctx = egui::Context::default();
        let tokens = moth_ui::Tokens::DARK;
        moth_ui::theme(&ctx, &tokens);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let text = "Study";
            let [width, height] = measure_note_frame(
                ui.ctx(),
                text,
                24.,
                Some(24. * moth_ui::theme::NOTE_WIDTH_EM),
                false,
                NoteKind::Card,
            );
            let mut item = Item::text(
                text,
                Rect {
                    x: 320.,
                    y: 50.,
                    width,
                    height,
                },
                None,
            );
            item.transform.note_font_size = 24.;
            item.transform.note_color = 2;
            item.transform.note_wrap = true;
            let mut editing = Editing {
                parent: None,
                id: item.id,
                original: super::super::note_edit::Draft::from_source(text, false),
                draft: super::super::note_edit::Draft::from_source(text, false),
                anchor: [0.; 2],
                font_size: 24.,
                original_font_size: 24.,
                color: 2,
                original_color: 2,
                width,
                wrap: true,
                markup: false,
                inline_typing: None,
                history: super::super::note_edit::history(),
                error: None,
                kind: NoteKind::Card,
                focus: false,
            };
            let editor = note_editor(ui, &mut editing, 1.);
            assert!((editor.response.rect.width() - width).abs() <= 1.);
            assert!((editor.response.rect.height() - height).abs() <= 1.);
            draw_note(ui, &Camera::default(), &item);
        });
        let paper = tokens.note_paper(2, 1., 1.);
        let count = |fill: egui::Color32, blur: f32| {
            output
                .shapes
                .iter()
                .flat_map(|clipped| match &clipped.shape {
                    egui::Shape::Vec(shapes) => shapes.as_slice(),
                    shape => std::slice::from_ref(shape),
                })
                .filter(|shape| {
                    matches!(shape, egui::Shape::Rect(rect)
                if rect.fill == fill && (rect.blur_width - blur).abs() <= 0.5)
                })
                .count()
        };
        assert_eq!(count(paper.fill, 0.), 2);
        assert_eq!(count(paper.shadow.color, f32::from(paper.shadow.blur)), 2);
        output.textures_delta.clear();
    }

    #[test]
    fn enter_continues_a_checklist_after_text_in_the_same_input_frame() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let mut editing = Editing {
            parent: None,
            id: Uuid::now_v7(),
            original: super::super::note_edit::Draft::default(),
            draft: super::super::note_edit::Draft::from_source("□ ", true),
            anchor: [0.; 2],
            font_size: 24.,
            original_font_size: 24.,
            color: 0,
            original_color: 0,
            width: 240.,
            wrap: true,
            markup: true,
            inline_typing: None,
            history: super::super::note_edit::history(),
            error: None,
            kind: NoteKind::List,
            focus: true,
        };
        let mut output = ctx.run_ui(Default::default(), |ui| {
            note_editor(ui, &mut editing, 1.).response.request_focus();
        });
        output.textures_delta.clear();
        let enter = |modifiers| egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        for (events, expected) in [
            (
                vec![
                    egui::Event::Text("Первый".into()),
                    enter(egui::Modifiers::NONE),
                ],
                "□ Первый\n□ ",
            ),
            (
                vec![
                    egui::Event::Ime(egui::ImeEvent::Commit("Второй".into())),
                    enter(egui::Modifiers::NONE),
                ],
                "□ Первый\n□ Второй\n□ ",
            ),
            (vec![enter(egui::Modifiers::NONE)], "□ Первый\n□ Второй\n"),
            (
                vec![
                    egui::Event::Text("□ Третий".into()),
                    enter(egui::Modifiers::SHIFT),
                    egui::Event::Text("продолжение".into()),
                ],
                "□ Первый\n□ Второй\n□ Третий\n  продолжение",
            ),
            (
                vec![
                    egui::Event::Paste("\n".into()),
                    egui::Event::Text("без маркера".into()),
                ],
                "□ Первый\n□ Второй\n□ Третий\n  продолжение\nбез маркера",
            ),
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    note_editor(ui, &mut editing, 1.);
                },
            );
            output.textures_delta.clear();
            assert_eq!(editing.draft.text, expected);
        }
    }

    #[test]
    fn note_editor_shows_bold_as_you_type_without_showing_markers() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let mut editing = Editing {
            parent: None,
            id: Uuid::now_v7(),
            original: super::super::note_edit::Draft::default(),
            draft: super::super::note_edit::Draft::default(),
            anchor: [0.; 2],
            font_size: 24.,
            original_font_size: 24.,
            color: 0,
            original_color: 0,
            width: 200.,
            wrap: true,
            markup: false,
            inline_typing: None,
            history: super::super::note_edit::history(),
            error: None,
            kind: NoteKind::Card,
            focus: true,
        };
        let id = note_editor_id(editing.id);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            note_editor(ui, &mut editing, 1.).response.request_focus();
        });
        output.textures_delta.clear();
        super::super::note_edit::format_inline(&ctx, id, &mut editing, moth_scene::span::BOLD);
        assert!(editing.draft.text.is_empty());
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Text("ёж".to_owned())],
                ..Default::default()
            },
            |ui| {
                note_editor(ui, &mut editing, 1.);
            },
        );
        output.textures_delta.clear();
        assert_eq!(editing.draft.text, "ёж");
        // With hint text egui paints the first keystroke one frame later.
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let editor = note_editor(ui, &mut editing, 1.);
            let job = &editor.galley.job;
            assert_eq!(job.text, "ёж");
            let sections = &job.sections;
            assert_eq!(sections.len(), 1);
            assert_eq!(
                sections[0].format.font_id.family,
                egui::FontFamily::Name("Noto Sans Bold".into())
            );
            let selection = editor.cursor_range.unwrap().as_sorted_char_range();
            assert_eq!(selection.start.0..selection.end.0, 2..2);
        });
        output.textures_delta.clear();

        let editor = &mut editing;
        super::super::note_edit::set_font_size(&ctx, id, editor, 32.);
        super::super::note_edit::set_color(&ctx, id, editor, 4);
        super::super::note_edit::restore_history(&ctx, id, editor, false);
        assert_eq!((editor.font_size, editor.color), (32., 0));
        super::super::note_edit::restore_history(&ctx, id, editor, false);
        assert_eq!((editor.font_size, editor.color), (24., 0));
        super::super::note_edit::restore_history(&ctx, id, editor, true);
        assert_eq!((editor.font_size, editor.color), (32., 0));
        let mut state = egui::TextEdit::load_state(&ctx, id).unwrap();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(2),
            )));
        egui::TextEdit::store_state(&ctx, id, state);
        assert!(super::super::note_edit::can_clear_inline(&ctx, id, editor));
        super::super::note_edit::format_inline(&ctx, id, editor, 0);
        assert_eq!(editor.draft.source(true), "ёж");
        super::super::note_edit::restore_history(&ctx, id, editor, false);
        assert_eq!(editor.draft.source(true), "**ёж**");
    }

    #[test]
    fn wrapped_note_uses_one_layout_for_editor_measurement_and_painting() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let text = "Reference image with several words\nРусская заметка";
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let auto = measure_note_frame(ui.ctx(), text, 24., None, false, NoteKind::Card);
            let wrapped =
                measure_note_frame(ui.ctx(), text, 24., Some(100.), false, NoteKind::Card);
            assert_eq!(wrapped[0], 100.);
            assert!(wrapped[1] > auto[1]);
            let mut item = Item::text(
                text,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 100.,
                    height: wrapped[1],
                },
                None,
            );
            item.transform.note_font_size = 24.;
            item.transform.note_wrap = true;
            let mut editing = Editing {
                parent: None,
                id: item.id,
                original: super::super::note_edit::Draft::from_source(text, false),
                draft: super::super::note_edit::Draft::from_source(text, false),
                anchor: [0.; 2],
                font_size: 24.,
                original_font_size: 24.,
                color: 0,
                original_color: 0,
                width: 100.,
                wrap: true,
                markup: false,
                inline_typing: None,
                history: super::super::note_edit::history(),
                error: None,
                kind: NoteKind::Card,
                focus: false,
            };
            let editor = note_editor(ui, &mut editing, 1.);
            assert!((editor.response.rect.height() - wrapped[1]).abs() <= 1.);
            assert_eq!(
                editor.galley.rows.len(),
                note_galley(
                    ui.ctx(),
                    text,
                    24.,
                    Some(100. - 2. * NoteKind::Card.padding(24., true)),
                    moth_ui::tokens(ui.ctx()).text
                )
                .rows
                .len()
            );
            draw_note(ui, &Camera::default(), &item);
            assert_eq!(item.note_font_size(), 24.);
            let larger = measure_note_frame(ui.ctx(), text, 48., Some(200.), false, NoteKind::Card);
            assert!((larger[1] - wrapped[1] * 2.).abs() < 1.);
        });
        output.textures_delta.clear();
    }
    #[test]
    fn note_commit_at_35_percent_preserves_editor_text_height() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::DARK);
        let zoom = 0.35;
        let font_size = moth_scene::NOTE_FONT_SIZE / zoom;
        let rect = Rect {
            x: 20.,
            y: 30.,
            width: font_size * moth_ui::theme::NOTE_WIDTH_EM,
            height: font_size * 1.3,
        };
        let mut item = Item::text("", rect, None);
        item.transform.note_font_size = font_size;
        let mut editing = Editing {
            parent: None,
            id: item.id,
            original: super::super::note_edit::Draft::default(),
            draft: super::super::note_edit::Draft::from_source("Reference\nSecond line", false),
            anchor: [rect.x, rect.y],
            font_size: item.note_font_size(),
            original_font_size: item.note_font_size(),
            color: 0,
            original_color: 0,
            width: rect.width,
            wrap: false,
            markup: false,
            inline_typing: None,
            history: super::super::note_edit::history(),
            error: None,
            kind: NoteKind::Card,
            focus: false,
        };
        let mut editor_height = 0.;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let editor = note_editor(ui, &mut editing, zoom);
            assert_eq!(
                editor.galley.text(),
                editing.draft.text,
                "the editor must lay out its actual draft"
            );
            editor_height = editor.galley.rows[0].glyphs[0].font_height;
            assert!((editing.font_size * zoom - moth_scene::NOTE_FONT_SIZE).abs() < 0.001);
            let [width, height] = measure_note_frame(
                ui.ctx(),
                &editing.draft.text,
                editing.font_size,
                None,
                false,
                NoteKind::Card,
            );
            item.rect.width = width;
            item.rect.height = height;
            item.content = moth_scene::Content::Text(editing.draft.text.clone());
            draw_note(
                ui,
                &Camera {
                    origin: [0., 0.],
                    zoom,
                },
                &item,
            );
            assert!((item.note_font_size() - editing.font_size).abs() < 0.001);
        });
        let drawn: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Reference\nSecond line" => {
                    Some(text.galley.rows[0].glyphs[0].font_height)
                }
                _ => None,
            })
            .collect();
        output.textures_delta.clear();
        assert_eq!(
            drawn.len(),
            2,
            "both the editor and committed note are painted"
        );
        for height in drawn {
            assert!((height - editor_height).abs() < 0.01);
        }
        output.textures_delta.clear();
    }

    #[test]
    fn note_zoom_reuses_glyphs_and_keeps_checkboxes_clickable() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let mut note = Item::text(
            "- [ ] a wrapped checklist entry",
            Rect {
                x: 20.,
                y: 30.,
                width: 400.,
                height: 150.,
            },
            None,
        );
        note.transform.note_markup = true;
        note.transform.note_wrap = true;
        note.transform.note_font_size = 24.;
        note.transform.rotation = 0.1;
        let mut previous = None;
        for (index, zoom) in [0.85, 0.90, 0.95, 4., 5., 8., 12.].into_iter().enumerate() {
            let camera = Camera {
                zoom,
                ..Default::default()
            };
            let mut output = ctx.run_ui(Default::default(), |ui| draw_note(ui, &camera, &note));
            let (shape, transform) = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((text, clipped.transform_after_tessellation)),
                    _ => None,
                })
                .unwrap();
            if let Some(previous) = &previous
                && index != 3
            {
                assert!(std::sync::Arc::ptr_eq(previous, &shape.galley));
            }
            previous = Some(shape.galley.clone());
            let marker = shape.galley.pos_from_cursor(egui::text::CCursor::new(0));
            let after = shape.galley.pos_from_cursor(egui::text::CCursor::new(1));
            let marker_center = egui::vec2((marker.left() + after.left()) / 2., marker.center().y);
            let hit = transform
                * (shape.pos + egui::emath::Rot2::from_angle(shape.angle) * marker_center);
            assert_eq!(note_checkbox_at(&ctx, &note, &camera, hit), Some(0));
            output.textures_delta.clear();
        }
    }

    #[test]
    fn distant_notes_keep_their_cards_without_laying_out_text() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let camera = Camera {
            zoom: 0.15,
            ..Default::default()
        };
        let mut note = Item::text(
            "- [ ] a wrapped checklist entry",
            Rect {
                x: 10.,
                y: 10.,
                width: 120.,
                height: 60.,
            },
            None,
        );
        note.transform.note_markup = true;
        note.transform.note_font_size = 24.;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for y in 0..400 {
                note.rect.y = y as f32 * 60.;
                draw_note(ui, &camera, &note);
            }
            assert_eq!(
                note_checkbox_at(ui.ctx(), &note, &camera, egui::pos2(10., 10.)),
                None
            );
        });
        assert!(
            !output
                .shapes
                .iter()
                .any(|entry| matches!(entry.shape, egui::Shape::Text(_)))
        );
        assert_eq!(
            output
                .shapes
                .iter()
                .filter(|entry| matches!(entry.shape, egui::Shape::Rect(_)))
                .count(),
            400
        );
        output.textures_delta.clear();
    }

    #[test]
    fn cached_note_layout_tracks_checklist_text_changes() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        for checked in [false, true, true, false] {
            let raw = if checked { "- [x] task" } else { "- [ ] task" };
            let mut output = ctx.run_ui(Default::default(), |ui| {
                let layout = formatted_note(
                    ui.ctx(),
                    raw,
                    24.,
                    Some(100.),
                    egui::Color32::BLACK,
                    true,
                    NoteKind::Card,
                );
                let marker = NoteLine::Check(checked).marker();
                assert!(layout.job.text.starts_with(marker.as_ref()));
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn legacy_note_stays_inside_its_frame_and_formatted_checkboxes_are_clickable() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let frame = Rect {
            x: 20.,
            y: 30.,
            width: 120.,
            height: 27.,
        };
        let mut old = Item::text("Headwear, fabrics and shapes", frame, None);
        old.transform.note_font_size = 25.;
        let camera = Camera::default();
        let card = egui::Rect::from_min_size(
            egui::pos2(frame.x, frame.y),
            egui::vec2(frame.width, frame.height),
        );
        let mut output = ctx.run_ui(Default::default(), |ui| {
            draw_note(ui, &camera, &old);
            let body = "# Costume study\n- [ ] Add warm light";
            let [width, height] =
                measure_note_frame(ui.ctx(), body, 24., None, true, NoteKind::Card);
            let mut note = Item::text(
                body,
                Rect {
                    width,
                    height,
                    ..frame
                },
                None,
            );
            note.transform.note_markup = true;
            note.transform.note_font_size = 24.;
            let pos = egui::pos2(
                frame.x + NoteKind::Card.padding(24., false) + 3.,
                frame.y + NoteKind::Card.padding(24., false) + 24. * 1.35 * 1.3 + 12.,
            );
            assert_eq!(
                note_checkbox_at(ui.ctx(), &note, &camera, pos),
                Some("# Costume study\n".len())
            );
            note.transform.note_markup = false;
            assert_eq!(note_checkbox_at(ui.ctx(), &note, &camera, pos), None);
        });
        let bounds = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == old.note().unwrap() => {
                    Some(shape.transform_after_tessellation * text.visual_bounding_rect())
                }
                _ => None,
            })
            .unwrap();
        assert!(
            card.expand(0.75).contains_rect(bounds),
            "{bounds:?} outside {card:?}"
        );
        output.textures_delta.clear();
    }

    #[test]
    fn selection_keeps_released_positions_until_storage_acknowledges() {
        for reduced in [false, true] {
            let mut scene = moth_scene::Scene::default();
            let items: Vec<_> = [10., 90.]
                .into_iter()
                .map(|x| {
                    Item::text(
                        "reference",
                        Rect {
                            x,
                            y: 20.,
                            width: 40.,
                            height: 60.,
                        },
                        None,
                    )
                })
                .collect();
            for item in &items {
                scene
                    .apply(moth_scene::Command::Insert(item.clone()))
                    .unwrap();
            }
            let commands = super::super::arrange::translate(
                &items.iter().collect::<Vec<_>>(),
                [100., 50.],
                false,
                scene.top(),
            );
            let mut motion = super::super::motion::DragMotion::default();
            motion.start([10., 20.], 140.);
            motion.release(&commands, &scene, [100., 50.], reduced);
            let now = std::time::Instant::now() + std::time::Duration::from_secs(1);
            motion.step(now, reduced, false);
            let returning = motion
                .returning(&scene, now, reduced)
                .into_iter()
                .map(|item| (item.id, item))
                .collect();
            for source in &items {
                // Both stale scene geometry and an old transition must lose to the release preview.
                let presented =
                    selection_presentation(source, Some(source.clone()), &returning).unwrap();
                assert_eq!(presented.rect.x, source.rect.x + 100.);
                assert_eq!(presented.rect.y, source.rect.y + 50.);
                assert_eq!(scene.get(source.id).unwrap().rect, source.rect);
            }
        }
    }

    #[test]
    fn image_marks_keep_their_screen_size_above_a_rotated_image() {
        let mut item = Item::image(
            moth_scene::BlobId::from_bytes([7; 32]),
            Rect {
                x: 120.,
                y: 120.,
                width: 40.,
                height: 20.,
            },
            None,
        );
        item.transform.rotation = std::f32::consts::FRAC_PI_2;
        for zoom in [0.5, 2.] {
            let camera = Camera {
                zoom,
                ..Default::default()
            };
            for mark in ImageMark::ALL {
                item.transform.image_mark = mark;
                let context = egui::Context::default();
                let mut output = context.run_ui(Default::default(), |ui| {
                    draw_image_mark(ui, &camera, &item);
                });
                output.textures_delta.clear();
                let backing = output.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Circle(circle) if !circle.stroke.is_empty() => Some(circle),
                    _ => None,
                });
                if mark == ImageMark::None {
                    assert!(backing.is_none());
                } else {
                    let disk = backing.unwrap();
                    assert_eq!(disk.radius * 2., moth_ui::theme::IMAGE_MARK_SIZE);
                    let [x, y] = camera.screen([140., 110.]);
                    assert!((disk.center.x - x).abs() < 0.01);
                    assert!(disk.center.y + disk.radius < y);
                }
            }
        }
    }

    #[test]
    fn view_mode_keeps_multiple_selection_visible() {
        let context = egui::Context::default();
        moth_ui::theme(&context, &moth_ui::Tokens::DARK);
        let frame = egui::Rect::from_min_size(egui::pos2(20., 30.), egui::vec2(100., 80.));
        let mut output = context.run_ui(Default::default(), |ui| {
            selection_frame(ui, frame, true, true, None);
        });
        output.textures_delta.clear();
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| matches!(shape.shape, egui::Shape::Path(_))),
            "Tab mode must paint a selection frame"
        );
    }

    #[test]
    fn hidden_outlines_paint_neither_selection_handles_nor_hover() {
        let item = Item::text(
            "reference",
            Rect {
                x: 20.,
                y: 30.,
                width: 60.,
                height: 40.,
            },
            None,
        );
        for selected in [false, true] {
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                outline(
                    ui,
                    &Camera::default(),
                    &item,
                    selected,
                    1.,
                    false,
                    Handles::default(),
                )
            });
            output.textures_delta.clear();
            assert!(
                output
                    .shapes
                    .iter()
                    .all(|shape| matches!(shape.shape, egui::Shape::Noop))
            );
        }
    }
    #[test]
    fn selection_and_hover_follow_the_animated_image_corners() {
        let camera = Camera {
            origin: [-20., 10.],
            zoom: 2.,
        };
        let source = Item::text(
            "reference",
            Rect {
                x: 20.,
                y: 30.,
                width: 60.,
                height: 40.,
            },
            None,
        );
        let mut motion = super::super::motion::DragMotion::default();
        motion.start([20., 30.], 72.);
        let start = std::time::Instant::now();
        motion.sample(0., start);
        motion.sample(100., start + std::time::Duration::from_millis(50));
        motion.step(start + std::time::Duration::from_millis(90), false, true);
        motion.step(start + std::time::Duration::from_millis(100), false, true);
        let presented = motion.preview(
            &source,
            Some(([0., 0.], [80., 60.], false)),
            camera.zoom,
            false,
        );
        assert_ne!(presented.transform.rotation, source.transform.rotation);
        assert_eq!(presented.rect.width, source.rect.width);
        assert_eq!(presented.rect.height, source.rect.height);
        let corners = screen_corners(&camera, presented.rect, presented.transform.rotation);
        for selected in [true, false] {
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                outline(
                    ui,
                    &camera,
                    &presented,
                    selected,
                    1.,
                    true,
                    Handles::default(),
                )
            });
            output.textures_delta.clear();
            let path = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Path(path) => Some(path),
                    _ => None,
                })
                .unwrap();
            assert_eq!(
                path.points,
                [corners[0], corners[1], corners[3], corners[2]]
            );
        }
    }
    #[test]
    fn preview_preserves_source_and_matches_translation() {
        let rect = Rect {
            x: 10.,
            y: 20.,
            width: 30.,
            height: 40.,
        };
        let moved = preview_rect(rect, Some(([100., 200.], [120., 180.], false)), 2.);
        assert_eq!(
            moved,
            Rect {
                x: 20.,
                y: 10.,
                ..rect
            }
        );
        assert_eq!(rect.x, 10.);
        assert_eq!(preview_rect(rect, None, 2.), rect);
    }
    #[test]
    fn zoom_during_drag_keeps_the_grabbed_point_under_the_cursor() {
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: 100.,
            height: 100.,
        };
        let mut camera = Camera {
            origin: [0., 0.],
            zoom: 1.,
        };
        // Grab the image at its centre, then wheel-zoom 2x around the cursor.
        let grab = [50., 50.];
        let anchor = camera.world(grab);
        let cursor = [80., 60.];
        camera.zoom_at(cursor, 2.);
        // App::rebase_drag re-projects the start through the new camera.
        let start = camera.screen(anchor);
        let moved = preview_rect(rect, Some((start, cursor, false)), camera.zoom);
        let grabbed = camera.screen([moved.x + 50., moved.y + 50.]);
        assert!((grabbed[0] - cursor[0]).abs() < 0.001);
        assert!((grabbed[1] - cursor[1]).abs() < 0.001);
    }
    #[test]
    fn library_and_resized_canvas_keep_scissors_inside_the_surface() {
        assert_eq!(
            canvas_clip(egui::Rect::NOTHING, 1., [1440, 900]),
            [0, 0, 1440, 900]
        );
        assert_eq!(
            canvas_clip(
                egui::Rect::from_min_max(egui::pos2(-10., 20.), egui::pos2(2000., 3000.)),
                2.,
                [800, 600]
            ),
            [0, 40, 800, 560]
        );
    }
}
