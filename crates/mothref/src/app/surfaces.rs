// SPDX-License-Identifier: GPL-3.0-or-later
//! Ordered surfaces share labels, shortcuts, availability and effects.
use super::{
    Intent,
    bindings::{Action, Registry},
};
use Action::*;
use moth_ui::{Text, text};
pub(super) enum Slot {
    Action(Action),
    Separator,
    Group(Text, &'static [Slot]),
    Zoom,
}
use Slot::{Action as A, Group as G, Separator as S};
pub(super) const ARRANGE: &[Slot] = &[
    A(Horizontal),
    A(Vertical),
    A(Grid),
    A(Optimal),
    A(PackFit),
    S,
    A(ArrangeName),
    A(ArrangeTime),
    A(ArrangePath),
    A(ArrangeOptions),
    G(Text::MoveToFrameEdge, FRAME_EDGES),
];
const FRAME_EDGES: &[Slot] = &[A(FrameLeft), A(FrameRight), A(FrameTop), A(FrameBottom)];
const NORMALIZE: &[Slot] = &[
    A(NormalizeWidth),
    A(NormalizeHeight),
    A(NormalizeSize),
    A(NormalizeArea),
    A(ResetScale),
    A(NormalizeScale),
];
const SAMPLING: &[Slot] = &[
    A(SamplingDefault),
    A(SamplingSmooth),
    A(SamplingNearest),
    A(SamplingAutomatic),
];
const TRANSFORM: &[Slot] = &[
    A(RotateCw),
    A(RotateCcw),
    A(FlipHorizontal),
    A(FlipVertical),
    A(ResetRotation),
    A(ResetFlip),
    A(ResetCrop),
    A(ResetTransform),
    A(EditItem),
];
const ORDER: &[Slot] = &[A(BringFront), A(SendBack), A(BringForward), A(SendBackward)];
const ALIGN: &[Slot] = &[
    A(AlignLeft),
    A(AlignRight),
    A(AlignTop),
    A(AlignBottom),
    A(DistributeHorizontal),
    A(DistributeVertical),
    A(Stack),
];
const INSERT: &[Slot] = &[
    A(Images),
    A(PdfFiles),
    A(ZipFiles),
    A(Paste),
    S,
    A(AddLabel),
    A(AddHeading),
    A(Note),
    A(AddList),
];
const FILE: &[Slot] = &[A(New), A(Open), A(Save), A(Library)];
pub(super) const VIEW_WINDOW: &[Action] = &[Minimize, Maximize, CloseWindow];
const WINDOW_MODES: &[Slot] = &[
    A(Bottom),
    A(LockWindow),
    A(ClickThrough),
    A(OverlaySelection),
    A(ResizeSelection),
    A(ResizeAll),
    A(OpacityUp),
    A(OpacityDown),
];
pub(super) const VIEW: &[Slot] = &[
    A(FindBoard),
    A(Bookmarks),
    A(HistoryBack),
    A(HistoryForward),
    A(QuickPreview),
    S,
    A(DrawingSession),
    A(WindowBar),
    A(Layers),
    A(ToggleView),
    A(Fit),
    A(Focus),
    A(Lock),
    A(Grayscale),
    A(ToggleGrid),
    A(ToggleSnapGrid),
    A(Overlay),
    G(Text::WindowSettings, WINDOW_MODES),
    A(Shortcuts),
    A(Palette),
];
const COMPOSITION: &[Slot] = &[
    A(ToggleComposition),
    A(CycleComposition),
    A(ConfigureComposition),
];
const IMAGE_MARK: &[Slot] = &[
    A(MarkStar),
    A(MarkDiamond),
    S,
    A(MarkYellow),
    A(MarkBlue),
    A(MarkGreen),
    S,
    A(MarkRemove),
];
pub(super) const CONTEXT_MENU: &[Slot] = &[
    G(Text::CategoryView, VIEW),
    G(Text::Content, TRANSFORM),
    G(Text::ImageSampling, SAMPLING),
    G(Text::ImageMark, IMAGE_MARK),
    G(Text::Composition, COMPOSITION),
    A(ExportEditedImage),
    G(Text::Arrange, ARRANGE),
    G(Text::Normalize, NORMALIZE),
    G(Text::AlignGroup, ALIGN),
    G(Text::OrderGroup, ORDER),
    S,
    A(SelectAll),
    A(Group),
    A(ParentFirst),
    A(GroupOrigin),
    A(Ungroup),
    A(EnterGroup),
    A(CloseGroup),
    A(SoloGroup),
    A(RenameGroup),
    G(Text::GroupColor, GROUP_COLOR),
    G(Text::NoteColor, NOTE_COLOR),
    S,
    A(Duplicate),
    A(CopyImage),
    A(CopyItemLink),
    A(OpenOriginal),
    A(OpenSource),
    A(ColorGamut),
    A(GamutRefresh),
    G(Text::GamutView, GAMUT_VIEW),
    G(Text::GamutOrder, GAMUT_SORT),
    A(SampleColor),
    A(CoordinatePicker),
    A(Export),
    S,
    A(Delete),
];
const GRID_ACTIONS: &[Action] = &[ToggleSnapPoints];
/// Mode controls live beside the mode choice, including on the touch More menu.
fn grid_menu(
    ui: &mut egui::Ui,
    enabled: &[bool],
    registry: &Registry,
    settings: &mut super::settings::Settings,
    intents: &mut Vec<Intent>,
) {
    ui.menu_button(text(Text::SnapGrid), |ui| {
        for action in GRID_ACTIONS {
            if button(ui, *action, enabled, registry, false, settings.snap_points) {
                intents.push(Intent::Action(*action));
            }
        }
        ui.horizontal(|ui| {
            ui.label(text(Text::GridSpacing));
            if ui
                .add(egui::DragValue::new(&mut settings.grid_spacing).range(1. ..=10000.))
                .changed()
            {
                intents.push(Intent::PreferencesDirty);
            }
        });
    })
    .response
    .on_hover_text(text(Text::SnapGridHint));
}

const SHAPES: &[Slot] = &[
    A(DrawLine),
    A(DrawRectangle),
    A(DrawEllipse),
    A(DrawArrow),
    A(DrawConnector),
];

const TOOLBAR: &[Slot] = &[
    A(Select),
    A(DrawPen),
    A(DrawMarker),
    G(Text::Shapes, SHAPES),
    A(EraseStroke),
    S,
    G(Text::Insert, INSERT),
    S,
    A(Undo),
    A(Redo),
    S,
    A(Fit),
    Slot::Zoom,
    G(Text::CategoryView, VIEW),
];
pub(super) enum SelectionKind {
    Image,
    /// One or more color gamut cards.
    Gamut,
    Several,
    Note,
    Stroke,
    /// One group, with the number of its direct members.
    Group(usize),
}
const IMAGE_BAR: &[Slot] = &[
    A(ImageTags),
    G(Text::ImageSampling, SAMPLING),
    G(Text::ImageMark, IMAGE_MARK),
    G(Text::Composition, COMPOSITION),
    A(ExportEditedImage),
    A(Focus),
    A(RotateCw),
    A(FlipHorizontal),
    A(EditItem),
    A(ArrangeOptions),
];
const MULTI_BAR: &[Slot] = &[
    A(Compare),
    A(ImageTags),
    G(Text::Composition, COMPOSITION),
    A(Group),
    A(ParentFirst),
    A(DrawingSession),
    A(Focus),
    G(Text::Arrange, ARRANGE),
    G(Text::Normalize, NORMALIZE),
    G(Text::AlignGroup, ALIGN),
    A(Duplicate),
];
const STROKE_BAR: &[Slot] = &[A(EditItem), A(Duplicate), A(Delete)];
const NOTE_BAR: &[Slot] = &[
    A(EditNote),
    A(EditItem),
    G(Text::NoteColor, NOTE_COLOR),
    A(Duplicate),
    A(Delete),
];
pub(super) const GAMUT_VIEW: &[Slot] = &[A(GamutWindows), A(GamutCells), A(GamutShares)];
pub(super) const GAMUT_SORT: &[Slot] = &[
    A(GamutSortShare),
    A(GamutSortWarm),
    A(GamutSortLight),
    A(GamutSortHue),
    A(GamutSortSaturation),
];
const GAMUT_BAR: &[Slot] = &[
    A(GamutRefresh),
    G(Text::GamutView, GAMUT_VIEW),
    G(Text::GamutOrder, GAMUT_SORT),
    A(Duplicate),
    A(Delete),
];
pub(super) const GROUP_COLOR: &[Slot] = &[
    A(GroupNeutral),
    A(GroupSage),
    A(GroupAmber),
    A(GroupSky),
    A(GroupWing),
    A(GroupLilac),
    A(GroupCustom),
];
pub(super) const NOTE_COLOR: &[Slot] = &[
    A(NoteColorDefault),
    A(NoteColorYellow),
    A(NoteColorPink),
    A(NoteColorBlue),
    A(NoteColorGreen),
    A(NoteColorPurple),
    A(NoteColorOrange),
    A(NoteColorGray),
];
const GROUP_BAR: &[Slot] = &[
    A(DrawingSession),
    A(EnterGroup),
    A(CloseGroup),
    A(SoloGroup),
    A(Ungroup),
    G(Text::GroupColor, GROUP_COLOR),
];
fn selection_bar(kind: SelectionKind) -> &'static [Slot] {
    match kind {
        SelectionKind::Image => IMAGE_BAR,
        SelectionKind::Several => MULTI_BAR,
        SelectionKind::Note => NOTE_BAR,
        SelectionKind::Stroke => STROKE_BAR,
        SelectionKind::Gamut => GAMUT_BAR,
        SelectionKind::Group(_) => GROUP_BAR,
    }
}
pub(super) fn button(
    ui: &mut egui::Ui,
    action: Action,
    enabled: &[bool],
    registry: &Registry,
    icon_only: bool,
    selected: bool,
) -> bool {
    action_button(ui, action, enabled, registry, icon_only, selected, false)
}

fn action_button(
    ui: &mut egui::Ui,
    action: Action,
    enabled: &[bool],
    registry: &Registry,
    icon_only: bool,
    selected: bool,
    keep_ink: bool,
) -> bool {
    let label = text(action.label());
    let swatch = super::bindings::GROUP_COLORS
        .iter()
        .position(|candidate| *candidate == action)
        .map(|code| moth_ui::tokens(ui.ctx()).group(code as u32))
        .or_else(|| {
            super::bindings::NOTE_COLORS
                .iter()
                .position(|candidate| *candidate == action)
                .map(|code| moth_ui::tokens(ui.ctx()).note_color(code as u8))
        });
    let enabled = enabled.get(action as usize).copied().unwrap_or(false);
    if icon_only && let Some(icon) = action.icon() {
        let response = moth_ui::icons::button_with_ink(
            ui,
            icon,
            &format!("{label} {}", registry.label(action)),
            selected,
            enabled,
            enabled || keep_ink,
        );
        return if matches!(action, ZoomIn | ZoomOut) {
            repeat_zoom(&response)
        } else {
            response.clicked()
        };
    }
    if icon_only {
        // Bars carry words without an icon slot or a shortcut; the tooltip has both.
        let shortcut = registry.label(action);
        let response = ui.add_enabled(enabled, egui::Button::new(label).selected(selected));
        let response = if shortcut.is_empty() {
            response
        } else {
            response.on_hover_text(format!("{label}  {shortcut}"))
        };
        return response.clicked();
    }
    let icon_id = egui::IdSalt::new("menu_icon");
    let icon_size = egui::Vec2::splat(MENU_ICON);
    let button = egui::Button::new((egui::Atom::custom(icon_id, icon_size), label))
        .shortcut_text(registry.label(action))
        .selected(selected)
        .min_size(egui::vec2(0., ui.spacing().interact_size.y));
    let result = ui.add_enabled_ui(enabled, |ui| {
        let result = button.atom_ui(ui);
        if let Some(rect) = result.rect(icon_id) {
            if let Some(color) = swatch {
                ui.painter()
                    .circle_filled(rect.center(), rect.height() / 2., color);
            } else if let Some(icon) = action.icon() {
                let color = action
                    .image_mark()
                    .and_then(|mark| mark_color(moth_ui::tokens(ui.ctx()), mark))
                    .unwrap_or_else(|| ui.visuals().text_color());
                moth_ui::icons::paint(ui, rect, icon, color);
            }
        }
        result.response
    });
    let response = result.inner;
    response.clicked()
}
pub(super) fn mark_color(
    tokens: moth_ui::Tokens,
    mark: moth_scene::ImageMark,
) -> Option<egui::Color32> {
    use moth_scene::ImageMark;
    Some(match mark {
        ImageMark::Yellow => tokens.group(2),
        ImageMark::Blue => tokens.group(3),
        ImageMark::Green => tokens.group(1),
        _ => return None,
    })
}
/// Repeat only while held; a release must not add another zoom step.
fn repeat_zoom(response: &egui::Response) -> bool {
    let ctx = &response.ctx;
    let id = response.id.with("zoom_repeat");
    let now = ctx.input(|input| input.time);
    let next = ctx.data(|data| data.get_temp::<f64>(id));
    if response.enabled() && response.is_pointer_button_down_on() {
        let fire = next.is_none_or(|next| now >= next);
        let next = if fire {
            now + if next.is_none() { 0.3 } else { 0.06 }
        } else {
            next.unwrap_or(now)
        };
        ctx.data_mut(|data| data.insert_temp(id, next));
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((next - now).max(0.)));
        fire
    } else {
        ctx.data_mut(|data| data.remove::<f64>(id));
        response.clicked() && next.is_none()
    }
}
/// Icon column of menus: one size for every row, so labels line up.
const MENU_ICON: f32 = 16.;
/// Menus are lists, not toolbars: rows a little taller than the text.
fn compact(ui: &mut egui::Ui) {
    let spacing = ui.spacing_mut();
    spacing.interact_size.y = 28.;
    spacing.button_padding.y = 4.;
    spacing.item_spacing.y = 1.;
}
/// Whether a slot has anything the user can run now.
fn available(slot: &Slot, enabled: &[bool]) -> bool {
    match slot {
        A(action) => enabled.get(*action as usize).copied().unwrap_or(false),
        G(_, children) => children.iter().any(|child| available(child, enabled)),
        S | Slot::Zoom => false,
    }
}
/// A context menu: only what applies to the click, without empty separators.
pub(super) fn context(
    ui: &mut egui::Ui,
    settings: &mut super::settings::Settings,
    enabled: &[bool],
    registry: &Registry,
    intents: &mut Vec<Intent>,
) {
    grid_menu(ui, enabled, registry, settings, intents);
    items(ui, CONTEXT_MENU, enabled, registry, intents, true);
}
/// A menu that shows every entry, greyed out when unavailable, so it can be learned.
pub(super) fn menu(
    ui: &mut egui::Ui,
    slots: &[Slot],
    enabled: &[bool],
    registry: &Registry,
    intents: &mut Vec<Intent>,
) {
    items(ui, slots, enabled, registry, intents, false);
}
fn items(
    ui: &mut egui::Ui,
    slots: &[Slot],
    enabled: &[bool],
    registry: &Registry,
    intents: &mut Vec<Intent>,
    only_available: bool,
) {
    compact(ui);
    let shown: Vec<&Slot> = if only_available {
        // Drop unavailable entries, then separators that no longer separate anything.
        let kept: Vec<&Slot> = slots
            .iter()
            .filter(|slot| matches!(slot, S) || available(slot, enabled))
            .collect();
        let mut out: Vec<&Slot> = Vec::new();
        for slot in kept {
            if matches!(slot, S) && out.last().is_none_or(|last| matches!(last, S)) {
                continue;
            }
            out.push(slot);
        }
        while out.last().is_some_and(|last| matches!(last, S)) {
            out.pop();
        }
        out
    } else {
        slots.iter().collect()
    };
    for slot in shown {
        match slot {
            A(action) => {
                if button(ui, *action, enabled, registry, false, false) {
                    intents.push(Intent::Action(*action));
                    if egui::containers::menu::is_in_menu(ui) {
                        ui.close();
                    }
                }
            }
            S => {
                ui.separator();
            }
            G(label, children) => {
                let button = egui::Button::new((
                    egui::Atom::custom(
                        egui::IdSalt::new("group_icon"),
                        egui::Vec2::splat(MENU_ICON),
                    ),
                    text(*label),
                ))
                .right_text(egui::Atom::custom(
                    egui::IdSalt::new("submenu_arrow"),
                    egui::Vec2::splat(MENU_ICON),
                ));
                let (response, _) = egui::containers::menu::SubMenuButton::from_button(button)
                    .ui(ui, |ui| {
                        items(ui, children, enabled, registry, intents, only_available)
                    });
                let size = MENU_ICON - 4.;
                let rect = egui::Rect::from_center_size(
                    egui::pos2(
                        response.rect.right() - ui.spacing().button_padding.x - size / 2.,
                        response.rect.center().y,
                    ),
                    egui::Vec2::splat(size),
                );
                moth_ui::icons::paint(
                    ui,
                    rect,
                    moth_ui::icons::Icon::ChevronRight,
                    ui.visuals().text_color(),
                );
            }
            Slot::Zoom => {}
        }
    }
}
fn row(
    ui: &mut egui::Ui,
    slots: &[Slot],
    enabled: &[bool],
    registry: &Registry,
    intents: &mut Vec<Intent>,
    zoom: f32,
    active: Option<Action>,
) {
    let busy_id = moth_ui::layout::toolbar_id().with("writing");
    let started = ui.ctx().data(|data| data.get_temp::<f64>(busy_id));
    let keep_ink = started.is_some_and(|start| ui.input(|i| i.time) - start < WRITE_GRACE);
    for slot in slots {
        match slot {
            A(action) => {
                if action_button(
                    ui,
                    *action,
                    enabled,
                    registry,
                    true,
                    active == Some(*action),
                    // Export checks board.idle() inside export_enabled, outside Gate::Ready.
                    keep_ink
                        && (*action == ExportEditedImage
                            || super::actions::gate(*action) == super::actions::Gate::Ready),
                ) {
                    intents.push(Intent::Action(*action));
                }
            }
            S => {
                ui.separator();
            }
            G(label, children) => {
                let selected = active.filter(|a| {
                    children
                        .iter()
                        .any(|slot| matches!(slot, A(child) if child == a))
                });
                let icon = match label {
                    Text::Shapes => selected
                        .and_then(Action::icon)
                        .or(Some(moth_ui::icons::Icon::Shapes)),
                    Text::CategoryView => Some(moth_ui::icons::Icon::Compass),
                    Text::Composition => Some(moth_ui::icons::Icon::Grid),
                    _ => None,
                };
                if let Some(icon) = icon {
                    let response =
                        moth_ui::icons::button(ui, icon, text(*label), selected.is_some());
                    egui::Popup::menu(&response).show(|ui| {
                        menu(ui, children, enabled, registry, intents);
                    });
                } else {
                    ui.menu_button(format!("{} ▾", text(*label)), |ui| {
                        menu(ui, children, enabled, registry, intents)
                    });
                }
            }
            Slot::Zoom => {
                if button(ui, ZoomOut, enabled, registry, true, false) {
                    intents.push(Intent::Action(ZoomOut));
                }
                let mut percent = zoom * 100.;
                // Whole percents in a field as wide as the widest value, so the toolbar
                // keeps its width while zooming.
                let font = egui::TextStyle::Button.resolve(ui.style());
                let color = ui.visuals().text_color();
                let widest = ui
                    .fonts_mut(|fonts| fonts.layout_no_wrap("6400%".into(), font, color))
                    .size()
                    .x;
                let size = egui::vec2(
                    widest + ui.spacing().button_padding.x * 2.,
                    ui.spacing().interact_size.y,
                );
                if ui
                    .add_sized(
                        size,
                        egui::DragValue::new(&mut percent)
                            .range(1.0..=6400.)
                            .max_decimals(0)
                            .suffix("%"),
                    )
                    .changed()
                    && percent.is_finite()
                {
                    intents.push(Intent::ZoomTo(percent / 100.));
                }
                if button(ui, ZoomIn, enabled, registry, true, false) {
                    intents.push(Intent::Action(ZoomIn));
                }
            }
        }
    }
}
/// The optional classic menu bar (Settings › Appearance › Show menu bar): every
/// command grouped the way desktop programs do, built from the same action lists as
/// the other surfaces.
pub(super) fn menu_bar(
    ui: &mut egui::Ui,
    enabled: &[bool],
    registry: &Registry,
    intents: &mut Vec<Intent>,
) {
    const MENU_FILE: &[Slot] = &[
        A(New),
        A(Open),
        A(Save),
        A(Library),
        S,
        A(Images),
        A(Export),
        S,
        A(CloseTab),
        A(CloseWindow),
    ];
    const MENU_EDIT: &[Slot] = &[
        A(Undo),
        A(Redo),
        S,
        A(Paste),
        A(Duplicate),
        A(Delete),
        S,
        A(SelectAll),
        A(Deselect),
        S,
        A(Note),
        A(EditNote),
        A(EditItem),
        S,
        A(Group),
        A(ParentFirst),
        A(Ungroup),
        A(EnterGroup),
        A(CloseGroup),
        A(SoloGroup),
        A(RenameGroup),
        G(Text::GroupColor, GROUP_COLOR),
        S,
        A(Settings),
    ];
    const MENU_VIEW: &[Slot] = &[
        A(LeaveSolo),
        A(FindBoard),
        A(Bookmarks),
        A(HistoryBack),
        A(HistoryForward),
        A(QuickPreview),
        S,
        A(ZoomIn),
        A(ZoomOut),
        A(ZoomReset),
        A(Fit),
        A(Focus),
        S,
        A(ToggleView),
        A(Layers),
        A(Lock),
        A(Grayscale),
        A(ToggleGrid),
        A(ToggleSnapGrid),
        A(DrawingSession),
    ];
    const MENU_IMAGE: &[Slot] = &[
        G(Text::Content, TRANSFORM),
        G(Text::ImageSampling, SAMPLING),
        G(Text::ImageMark, IMAGE_MARK),
        G(Text::Composition, COMPOSITION),
        S,
        A(CopyImage),
        A(CopyItemLink),
        A(OpenOriginal),
        A(ExportEditedImage),
        A(OpenSource),
        A(ColorGamut),
        S,
        A(SampleColor),
        A(PickScreen),
        A(CoordinatePicker),
    ];
    const MENU_ARRANGE: &[Slot] = &[
        A(Horizontal),
        A(Vertical),
        A(Grid),
        A(Optimal),
        A(PackFit),
        S,
        A(ArrangeName),
        A(ArrangeTime),
        A(ArrangePath),
        A(ArrangeOptions),
        S,
        G(Text::Normalize, NORMALIZE),
        G(Text::AlignGroup, ALIGN),
        G(Text::MoveToFrameEdge, FRAME_EDGES),
        G(Text::OrderGroup, ORDER),
    ];
    const MENU_WINDOW: &[Slot] = &[
        A(Overlay),
        A(Pin),
        G(Text::WindowSettings, WINDOW_MODES),
        S,
        A(Fullscreen),
        A(Minimize),
        A(Maximize),
        A(NextTab),
    ];
    const MENU_HELP: &[Slot] = &[A(Shortcuts), A(Palette), A(BindingSettings)];
    egui::MenuBar::new().ui(ui, |ui| {
        for (title, slots) in [
            (Text::MenuFile, MENU_FILE),
            (Text::MenuEdit, MENU_EDIT),
            (Text::MenuView, MENU_VIEW),
            (Text::MenuImage, MENU_IMAGE),
            (Text::Arrange, MENU_ARRANGE),
            (Text::MenuWindow, MENU_WINDOW),
            (Text::MenuHelp, MENU_HELP),
        ] {
            ui.menu_button(text(title), |ui| {
                menu(ui, slots, enabled, registry, intents)
            });
        }
    });
}
pub(super) fn window_menu(
    ui: &mut egui::Ui,
    enabled: &[bool],
    registry: &Registry,
    intents: &mut Vec<Intent>,
) {
    ui.menu_button(text(Text::Title), |ui| {
        menu(ui, FILE, enabled, registry, intents);
        ui.separator();
        menu(ui, &[A(Settings)], enabled, registry, intents);
    });
}

const WRITE_GRACE: f64 = 0.15;

pub(super) struct ToolbarView {
    pub zoom: f32,
    pub tool: super::gesture::Tool,
    pub writing: bool,
}

fn annotation_controls(
    ui: &mut egui::Ui,
    settings: &mut super::settings::Settings,
    style: moth_scene::StrokeStyle,
    intents: &mut Vec<Intent>,
) {
    let custom = settings.annotation_color;
    let mut color = settings.annotation_rgb(style);
    let mut width = settings.annotation_width(style);
    ui.horizontal_wrapped(|ui| {
        ui.label(text(Text::AnnotationColor));
        if ui.color_edit_button_srgb(&mut color).changed() {
            settings.annotation_color = Some(color);
        }
        for swatch in moth_ui::theme::ACCENTS {
            if moth_ui::icons::swatch(ui, swatch, color == swatch).clicked() {
                settings.annotation_color = Some(swatch);
            }
        }
        if ui
            .add_enabled(
                custom.is_some(),
                egui::Button::new(text(Text::ResetColor)).small(),
            )
            .clicked()
        {
            settings.annotation_color = None;
        }
        ui.separator();
        ui.label(text(Text::Width));
        if ui
            .add(
                egui::DragValue::new(&mut width)
                    .range(f32::EPSILON..=f32::MAX)
                    .max_decimals(1)
                    .suffix(" pt"),
            )
            .changed()
        {
            settings.set_annotation_width(style, width);
            intents.push(Intent::PreferencesDirty);
        }
    });
    if custom != settings.annotation_color {
        intents.push(Intent::PreferencesDirty);
    }
}

pub(super) fn toolbar(
    ctx: &egui::Context,
    viewport: egui::Rect,
    enabled: &[bool],
    registry: &Registry,
    view: ToolbarView,
    settings: &mut super::settings::Settings,
) -> Vec<Intent> {
    use super::gesture::Tool;
    use moth_scene::StrokeStyle;
    let active = match view.tool {
        Tool::Select => Some(Select),
        Tool::Draw(StrokeStyle::Pen) => Some(DrawPen),
        Tool::Draw(StrokeStyle::Marker) => Some(DrawMarker),
        Tool::Draw(StrokeStyle::Line) => Some(DrawLine),
        Tool::Draw(StrokeStyle::Rectangle) => Some(DrawRectangle),
        Tool::Draw(StrokeStyle::Ellipse) => Some(DrawEllipse),
        Tool::Draw(StrokeStyle::Arrow) => Some(DrawArrow),
        Tool::Connect => Some(DrawConnector),
        Tool::Erase => Some(EraseStroke),
        _ => None,
    };
    let mut intents = Vec::new();
    let id = moth_ui::layout::toolbar_id();
    // A journal acknowledgement can land one frame later. Keep the ink steady
    // for a short write while the actual action gate still blocks input.
    let now = ctx.input(|input| input.time);
    let busy_id = id.with("writing");
    if view.writing {
        let started = ctx.data_mut(|data| *data.get_temp_mut_or(busy_id, now));
        let remaining = WRITE_GRACE - (now - started);
        if remaining > 0. {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        }
    } else {
        ctx.data_mut(|data| data.remove::<f64>(busy_id));
    }
    let inset = f32::from(moth_ui::tokens(ctx).space_m);
    let toolbar = egui::Area::new(id)
        .constrain_to(viewport)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(viewport.center_bottom() - egui::vec2(0., inset))
        .show(ctx, |ui| {
            ui.set_max_width((viewport.width() - 2. * inset).max(1.));
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                if let Some(style) = view.tool.annotation_style() {
                    annotation_controls(ui, settings, style, &mut intents);
                    ui.add_space(f32::from(moth_ui::tokens(ui.ctx()).space_xs));
                }
                ui.horizontal_wrapped(|ui| {
                    row(
                        ui,
                        TOOLBAR,
                        enabled,
                        registry,
                        &mut intents,
                        view.zoom,
                        active,
                    );
                });
            });
        });
    moth_ui::layout::toolbar(ctx, toolbar.response.rect);
    intents
}
fn selection_position(
    bounds: egui::Rect,
    viewport: egui::Rect,
    size: egui::Vec2,
    gap: f32,
) -> egui::Pos2 {
    // Above the selection, else below it, else (a selection filling the window) at
    // the top of the free area, so the bar never sits on the toolbar.
    let y = if bounds.top() - gap - size.y >= viewport.top() {
        bounds.top() - gap - size.y
    } else if bounds.bottom() + gap + size.y <= viewport.bottom() {
        bounds.bottom() + gap
    } else {
        viewport.top() + gap
    };
    egui::pos2(
        (bounds.center().x - size.x / 2.).clamp(
            viewport.left(),
            (viewport.right() - size.x).max(viewport.left()),
        ),
        y.clamp(
            viewport.top(),
            (viewport.bottom() - size.y).max(viewport.top()),
        ),
    )
}

pub(super) fn selection(
    ctx: &egui::Context,
    bounds: egui::Rect,
    viewport: egui::Rect,
    kind: SelectionKind,
    settings: &mut super::settings::Settings,
    enabled: &[bool],
    registry: &Registry,
) -> Vec<Intent> {
    let mut intents = Vec::new();
    let gap = moth_ui::tokens(ctx).space_s as f32;
    let viewport = moth_ui::layout::available(ctx, viewport, gap);
    let size = moth_ui::layout::selection_size(ctx, viewport);
    let position = selection_position(bounds, viewport, size, gap);
    egui::Area::new(moth_ui::layout::selection_id())
        .constrain_to(viewport)
        .pivot(egui::Align2::LEFT_TOP)
        .fixed_pos(position)
        .show(ctx, |ui| {
            ui.set_max_width(viewport.width().max(1.));
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let SelectionKind::Group(count) = kind {
                        ui.weak(format!("{} · {count}", text(Text::GroupLabel)));
                    }
                    row(
                        ui,
                        selection_bar(kind),
                        enabled,
                        registry,
                        &mut intents,
                        1.,
                        None,
                    );
                    ui.menu_button(text(Text::More), |ui| {
                        context(ui, settings, enabled, registry, &mut intents)
                    });
                });
            });
        });
    intents
}
pub(super) fn added(
    ctx: &egui::Context,
    viewport: egui::Rect,
    added: &super::intake::Added,
    enabled: &[bool],
    registry: &Registry,
) -> Vec<Intent> {
    let mut intents = Vec::new();
    let gap = moth_ui::tokens(ctx).space_m as f32;
    let bottom = moth_ui::layout::bottom(ctx, viewport);
    let notice = egui::Area::new(egui::Id::unique("added_feedback"))
        .order(egui::Order::Foreground)
        .constrain_to(viewport)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(egui::pos2(viewport.center().x, bottom - gap))
        .show(ctx, |ui| {
            ui.set_max_width((viewport.width() - gap * 2.).max(1.));
            let tokens = moth_ui::tokens(ui.ctx());
            egui::Frame::popup(ui.style())
                .corner_radius(tokens.radius_l)
                .inner_margin(egui::Margin {
                    left: tokens.space_m as i8,
                    right: tokens.space_xs as i8,
                    top: tokens.space_xs as i8,
                    bottom: tokens.space_xs as i8,
                })
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let (check, _) = ui.allocate_exact_size(
                            egui::Vec2::splat(MENU_ICON),
                            egui::Sense::hover(),
                        );
                        moth_ui::icons::paint(
                            ui,
                            check,
                            moth_ui::icons::Icon::Check,
                            tokens.accent_text,
                        );
                        ui.label(
                            moth_ui::Message::Count(Text::AddedImages, added.ids.len())
                                .render(moth_ui::locale()),
                        );
                        let (label, _) = super::tools::layout(added.mode as u8);
                        ui.menu_button(format!("{} ▾", text(label)), |ui| {
                            menu(
                                ui,
                                &[
                                    A(AddedHorizontal),
                                    A(AddedVertical),
                                    A(AddedGrid),
                                    A(AddedOptimal),
                                ],
                                enabled,
                                registry,
                                &mut intents,
                            );
                        });
                        // Undo reads as a link-like action in the accent, as in the design.
                        let undo = ui.add_enabled(
                            enabled.get(UndoAdded as usize).copied().unwrap_or(false),
                            egui::Button::new(
                                egui::RichText::new(text(UndoAdded.label()))
                                    .strong()
                                    .color(tokens.accent_text),
                            )
                            .frame(false),
                        );
                        if undo.clicked() {
                            intents.push(Intent::Action(UndoAdded));
                        }
                        if button(ui, DismissAdded, enabled, registry, true, false) {
                            intents.push(Intent::Action(DismissAdded));
                        }
                    });
                });
        });
    moth_ui::layout::reserve_bottom(ctx, notice.response.rect);
    intents
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn point_snapping_options_live_in_the_menu() {
        let ctx = egui::Context::default();
        let registry = Registry::default();
        let enabled = vec![true; super::super::bindings::ACTIONS.len()];
        let mut settings = super::super::settings::Settings::default();
        let mut intents = Vec::new();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            context(ui, &mut settings, &enabled, &registry, &mut intents);
        });
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(t) if t.galley.text() == text(Text::SnapGrid))));
        assert!(
            ctx.memory(|m| m.area_rect(egui::Id::unique("grid_controls")))
                .is_none()
        );
        assert!(intents.is_empty());
        output.textures_delta.clear();
    }

    #[test]
    fn zoom_buttons_repeat_while_held_and_stop_on_release() {
        for action in [ZoomIn, ZoomOut] {
            let ctx = egui::Context::default();
            let registry = Registry::default();
            let enabled = vec![true; super::super::bindings::ACTIONS.len()];
            let mut point = egui::pos2(0., 0.);
            let mut draw = |time, events| {
                let mut fired = false;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            let id = ui.next_auto_id();
                            fired = button(ui, action, &enabled, &registry, true, false);
                            point = ui
                                .ctx()
                                .read_response(id)
                                .expect("zoom button was just drawn")
                                .rect
                                .center();
                        });
                    },
                );
                output.textures_delta.clear();
                (fired, point)
            };
            let (_, point) = draw(0., vec![]);
            let press = |pressed| {
                vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            };
            assert!(draw(0.01, press(true)).0);
            assert!(!draw(0.1, vec![]).0);
            assert!(draw(0.32, vec![]).0);
            assert!(draw(0.39, vec![]).0);
            assert!(!draw(0.4, press(false)).0);
            assert!(!draw(0.8, vec![]).0);
            assert!(draw(0.9, press(true)).0);
            assert!(!draw(0.91, press(false)).0);
        }
    }

    #[test]
    fn application_menu_replaces_top_level_file_and_view_buttons() {
        let context = egui::Context::default();
        moth_ui::theme(&context, &moth_ui::Tokens::DARK);
        let registry = Registry::default();
        let enabled = vec![true; super::super::bindings::ACTIONS.len()];
        let mut output = context.run_ui(Default::default(), |ui| {
            window_menu(ui, &enabled, &registry, &mut Vec::new());
        });
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(shape) => Some(shape.galley.text()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&text(Text::Title)));
        assert!(!labels.contains(&text(Text::FileMenu)));
        assert!(!labels.contains(&text(Text::CategoryView)));
        assert!(
            TOOLBAR
                .iter()
                .any(|slot| matches!(slot, G(Text::CategoryView, _)))
        );
        assert_eq!(&VIEW_WINDOW[..3], &[Minimize, Maximize, CloseWindow]);
        assert!(!VIEW_WINDOW.contains(&MoveWindow));
        output.textures_delta.clear();
    }

    #[test]
    fn editor_action_rows_leave_their_window_open_for_feedback() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let registry = Registry::default();
        let enabled = vec![true; super::super::bindings::ACTIONS.len()];
        let mut intents = Vec::new();
        let mut expanded = false;
        let mut draw = |events| {
            ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    expanded = egui::Window::new("export regression")
                        .fixed_pos(egui::pos2(100., 100.))
                        .show(ui.ctx(), |ui| {
                            menu(ui, &[A(ExportScene)], &enabled, &registry, &mut intents)
                        })
                        .is_some_and(|window| window.inner.is_some());
                },
            )
        };
        for _ in 0..3 {
            draw(Vec::new()).textures_delta.clear();
        }
        let mut output = draw(Vec::new());
        let point = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == text(ExportScene.label()) => {
                    Some(t.pos + t.galley.size() / 2.)
                }
                _ => None,
            })
            .unwrap();
        output.textures_delta.clear();
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ])
            .textures_delta
            .clear();
        }
        draw(Vec::new()).textures_delta.clear();
        assert!(expanded);
        assert!(
            intents
                .iter()
                .any(|intent| matches!(intent, Intent::Action(ExportScene)))
        );
    }

    #[test]
    fn selection_bar_fits_above_or_below_without_crossing_window_edges() {
        let viewport = egui::Rect::from_min_max(egui::pos2(0., 60.), egui::pos2(900., 600.));
        let size = egui::vec2(360., 48.);
        let bounds = egui::Rect::from_min_max(egui::pos2(800., 200.), egui::pos2(880., 300.));
        let position = selection_position(bounds, viewport, size, 8.);
        assert_eq!(position, egui::pos2(540., 144.));
        let near_top = bounds.translate(egui::vec2(-790., -130.));
        let position = selection_position(near_top, viewport, size, 8.);
        assert_eq!(position, egui::pos2(0., near_top.bottom() + 8.));
        assert!(viewport.contains_rect(egui::Rect::from_min_size(position, size)));
        // A selection filling the window puts the bar at the top of the free area.
        let position = selection_position(viewport.expand(20.), viewport, size, 8.);
        assert_eq!(position.y, viewport.top() + 8.);
    }

    #[test]
    fn menu_icons_reserve_their_own_column_at_each_scale() {
        for scale in [0.75, 1., 2.] {
            let ctx = egui::Context::default();
            moth_ui::theme(&ctx, &moth_ui::Tokens::DARK);
            ctx.set_zoom_factor(scale);
            let enabled = vec![true; super::super::bindings::ACTIONS.len()];
            let registry = Registry::default();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.vertical(|ui| {
                        button(ui, Save, &enabled, &registry, false, false);
                        button(ui, CopyImage, &enabled, &registry, false, false);
                    });
                });
            });
            for label in [text(Save.label()), text(CopyImage.label())] {
                let text_shape = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => Some(text),
                        _ => None,
                    })
                    .unwrap();
                assert!(text_shape.pos.x >= f32::from(moth_ui::Tokens::DARK.space_m) + 18.);
            }
            output.textures_delta.clear();
        }
    }
    #[test]
    fn bottom_toolbar_stays_inside_touch_and_desktop_viewports() {
        let registry = Registry::default();
        let enabled = vec![true; super::super::bindings::ACTIONS.len()];
        for size in [
            egui::vec2(320., 640.),
            egui::vec2(390., 844.),
            egui::vec2(844., 390.),
            egui::vec2(1440., 900.),
        ] {
            let ctx = egui::Context::default();
            moth_ui::theme(&ctx, &moth_ui::Tokens::DARK);
            let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            for _ in 0..3 {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(viewport),
                        ..Default::default()
                    },
                    |ui| {
                        toolbar(
                            ui.ctx(),
                            viewport,
                            &enabled,
                            &registry,
                            ToolbarView {
                                zoom: 1.,
                                tool: super::super::gesture::Tool::Draw(
                                    moth_scene::StrokeStyle::Pen,
                                ),
                                writing: false,
                            },
                            &mut super::super::settings::Settings::default(),
                        );
                    },
                )
                .textures_delta
                .clear();
            }
            let rect = ctx
                .memory(|memory| memory.area_rect(moth_ui::layout::toolbar_id()))
                .expect("toolbar owns a visible area");
            assert!(rect.width() <= viewport.width(), "{size:?}: {rect:?}");
            assert!(rect.height() < viewport.height() / 2., "{size:?}: {rect:?}");
        }
    }
    #[test]
    fn toolbars_keep_their_ink_during_short_board_writes() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::DARK);
        let registry = Registry::default();
        let ready = vec![true; super::super::bindings::ACTIONS.len()];
        let mut blocked = ready.clone();
        for action in [
            DrawPen,
            DrawMarker,
            DrawLine,
            DrawRectangle,
            DrawEllipse,
            DrawArrow,
            Undo,
            Redo,
            RotateCw,
        ] {
            blocked[action as usize] = false;
        }
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440., 900.));
        let frame = |time, enabled: &[bool], writing| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    assert!(
                        toolbar(
                            ui.ctx(),
                            viewport,
                            enabled,
                            &registry,
                            ToolbarView {
                                zoom: 0.04,
                                tool: super::super::gesture::Tool::Select,
                                writing,
                            },
                            &mut super::super::settings::Settings::default(),
                        )
                        .is_empty()
                    );
                    assert!(
                        selection(
                            ui.ctx(),
                            egui::Rect::from_center_size(
                                viewport.center(),
                                egui::Vec2::splat(100.)
                            ),
                            viewport,
                            SelectionKind::Image,
                            &mut super::super::settings::Settings::default(),
                            enabled,
                            &registry,
                        )
                        .is_empty()
                    );
                },
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter_map(|clip| match clip.shape {
                    path @ egui::Shape::Path(_) => Some(path),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        frame(0., &ready, false);
        let idle = frame(0.25, &ready, false);
        assert!(!idle.is_empty());
        assert_eq!(frame(0.26, &blocked, true), idle);
        assert_eq!(frame(0.27, &ready, false), idle);
        for (time, action) in [(0.28, RotateCw), (0.29, ExportEditedImage)] {
            let mut selection_only = ready.clone();
            selection_only[action as usize] = false;
            assert_eq!(frame(time, &selection_only, true), idle);
            assert_ne!(frame(time + 0.005, &selection_only, false), idle);
        }
        assert_eq!(frame(0.30, &blocked, true), idle);
        assert_ne!(frame(0.46, &blocked, true), idle);
        assert_eq!(frame(0.47, &ready, false), idle);
        assert_ne!(frame(0.48, &blocked, false), idle);
    }

    #[test]
    fn idle_toolbar_stops_repainting() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::DARK);
        let registry = Registry::default();
        let enabled = vec![true; super::super::bindings::ACTIONS.len()];
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440., 900.));
        let mut delay = std::time::Duration::ZERO;
        for frame in 0..30 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    time: Some(frame as f64 / 60.),
                    ..Default::default()
                },
                |ui| {
                    toolbar(
                        ui.ctx(),
                        viewport,
                        &enabled,
                        &registry,
                        ToolbarView {
                            zoom: 1.,
                            tool: super::super::gesture::Tool::Select,
                            writing: false,
                        },
                        &mut super::super::settings::Settings::default(),
                    );
                },
            );
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            output.textures_delta.clear();
        }
        assert!(delay >= std::time::Duration::from_secs(1), "{delay:?}");
    }
    #[test]
    fn surfaces_reference_unique_registered_actions() {
        fn walk(slots: &[Slot]) {
            for slot in slots {
                match slot {
                    A(action) => assert!(super::super::bindings::ACTIONS.contains(action)),
                    G(_, children) => walk(children),
                    _ => {}
                }
            }
        }
        for slots in [TOOLBAR, CONTEXT_MENU, IMAGE_BAR, MULTI_BAR, NOTE_BAR] {
            walk(slots);
        }
    }
}
