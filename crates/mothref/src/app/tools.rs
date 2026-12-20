// SPDX-License-Identifier: GPL-3.0-or-later
//! Drafts for specialised editors; all effects run registered actions.
use super::arrange;
use super::{
    Document,
    bindings::{Action, Registry},
    intent::Intent,
    settings::Settings,
    snap,
};
use moth_scene::{Rect, Transform, Uuid};
use moth_ui::{Text, text};
/// The small editor windows opened by actions, each with its own draft.
#[derive(Default)]
pub(super) struct Tools {
    /// Edit selection: exact frame and content values of one item.
    pub edit: ItemEditor,
    pub arrange: ArrangeOptions,
    pub export: ExportForm,
    pub pickers: Pickers,
    pub gamut: GamutPanel,
    /// Alignment guides of the move being dragged, in world coordinates.
    pub guides: Vec<super::snap::Guide>,
    /// Open original: the short notice shown while the system viewer starts.
    pub viewer: Option<ViewerNotice>,
}
/// The Color gamut panel: the measured image and how the panel shows it.
#[derive(Default)]
pub(super) struct GamutPanel {
    pub open: bool,
    /// The image being measured or shown.
    pub image: Option<Uuid>,
    pub view: u8,
    pub sort: u8,
    /// The HEX code just copied from a swatch, shown for a moment.
    pub copied: Option<(String, std::time::Instant)>,
}
/// Whether dark text reads better than white on this color.
pub(super) fn light_color([r, g, b]: [u8; 3]) -> bool {
    0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b) > 150.
}
/// Main colors placed on the wheel by hue and saturation, numbered in display order.
pub(super) fn gamut_marks(colors: &[([u8; 3], u8)]) -> Vec<([u8; 3], f32, f32)> {
    colors
        .iter()
        .map(|(rgb, _)| {
            let (hue, saturation) = moth_scene::hue_saturation(*rgb);
            (*rgb, hue, saturation)
        })
        .collect()
}
/// An export waiting for its destination from the system "Save as" dialog.
pub(super) enum PendingExport {
    /// The board, or the selection, rendered to PNG, JPEG, SVG or PDF (chosen by extension).
    Scene {
        selection: bool,
        image_name: Option<String>,
        ids: Vec<Uuid>,
        region: Option<Rect>,
        side: u32,
        with_overlays: bool,
    },
    /// One rendered file per image, in a newly named folder.
    EditedImages {
        ids: Vec<Uuid>,
        side: u32,
        with_overlays: bool,
        format: moth_platform::export::EditedImageFormat,
    },
    /// One image's original file, with the item name offered as the file name.
    Original(Uuid, String),
    /// Originals of the selection (or the board when empty), each as its own file in a
    /// new folder named in the dialog.
    Originals(Vec<Uuid>),
    /// Originals of the selection (or the board when empty) in a ZIP archive.
    Archive(Vec<Uuid>),
}
impl PendingExport {
    /// The system dialog for this export: its title, file types and suggested name.
    pub fn dialog(&self, board: &str) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new();
        match self {
            Self::Scene {
                selection,
                image_name,
                ..
            } => {
                let title = if image_name.is_some() {
                    Text::ExportEditedImage
                } else if *selection {
                    Text::ExportSelection
                } else {
                    Text::ExportScene
                };
                let stem = image_name
                    .as_deref()
                    .and_then(|name| std::path::Path::new(name).file_stem())
                    .and_then(std::ffi::OsStr::to_str)
                    .filter(|stem| !stem.is_empty())
                    .unwrap_or(board);
                dialog
                    .set_title(text(title))
                    .add_filter("PNG", &["png"])
                    .add_filter("JPEG", &["jpg", "jpeg"])
                    .add_filter("SVG", &["svg"])
                    .add_filter("PDF", &["pdf"])
                    .set_file_name(format!("{stem}.png"))
            }
            Self::EditedImages { .. } => dialog
                .set_title(text(Text::ExportEditedFolder))
                .set_file_name(format!("{board} {}", text(Text::ExportEditedFolderName))),
            Self::Original(_, name) => dialog
                .set_title(text(Text::ExportOriginal))
                .set_file_name(name.as_str()),
            Self::Originals(_) => dialog
                .set_title(text(Text::ExportOriginals))
                .set_file_name(format!("{board} {}", text(Text::OriginalsFolder))),
            Self::Archive(_) => dialog
                .set_title(text(Text::ExportZip))
                .add_filter("ZIP", &["zip"])
                .set_file_name(format!("{board}.zip")),
        }
    }
    /// Only a single output file can be replaced by the save dialog.
    pub fn is_directory(&self) -> bool {
        matches!(self, Self::EditedImages { .. } | Self::Originals(_))
    }

    /// Match the output path the worker will open, including a default extension.
    pub fn destination(&self, mut path: std::path::PathBuf) -> std::path::PathBuf {
        if path.extension().is_none() {
            match self {
                Self::Scene { .. } => {
                    path.set_extension("png");
                }
                Self::Archive(_) => {
                    path.set_extension("zip");
                }
                _ => {}
            }
        }
        path
    }

    /// The export to run at the chosen path.
    pub fn target(
        self,
        path: std::path::PathBuf,
        overwrite: bool,
    ) -> moth_platform::export::Target {
        use moth_platform::export::Target;
        let path = self.destination(path);
        match self {
            Self::Scene {
                ids,
                region,
                side,
                with_overlays,
                ..
            } => Target::Scene {
                path,
                ids,
                region,
                side,
                with_overlays,
                overwrite,
            },
            Self::EditedImages {
                ids,
                side,
                with_overlays,
                format,
            } => Target::EditedImages {
                directory: path,
                ids,
                side,
                with_overlays,
                format,
            },
            Self::Original(id, _) => Target::Original {
                path,
                id,
                overwrite,
            },
            Self::Originals(ids) => Target::Originals {
                directory: path,
                ids,
            },
            Self::Archive(ids) => Target::Archive {
                path,
                ids,
                overwrite,
            },
        }
    }
}
/// "Open original" hands the image to the system viewer; the board only shows a short
/// notice near the bottom toolbar, never a window of its own.
#[derive(Clone, Copy)]
pub(super) struct ViewerNotice {
    /// When the action ran; a request that never answers stops showing after a while.
    pub started: std::time::Instant,
    /// When the viewer answered (opened or failed); the notice fades after it.
    pub answered: Option<std::time::Instant>,
}
impl ViewerNotice {
    pub fn new() -> Self {
        Self {
            started: std::time::Instant::now(),
            answered: None,
        }
    }
}
#[derive(Default)]
pub(super) struct ItemEditor {
    pub open: bool,
    /// Values being typed, applied by "Apply".
    pub draft: Option<(Uuid, Rect, Transform)>,
    /// The item as the draft last saw it, so outside edits refresh the draft.
    pub observed: Option<(Uuid, Rect, Transform)>,
}
/// Layout options, and the state that makes repeating a layout reverse it.
pub(super) struct ArrangeOptions {
    pub open: bool,
    pub layout_counts: [usize; 2],
    pub order: u8,
    pub last_arrange: Option<(u8, u8, u64)>,
    pub reversed: bool,
    pub random_salt: u128,
    /// Scale factor for "Scale selection".
    pub factor: f32,
}
impl Default for ArrangeOptions {
    fn default() -> Self {
        Self {
            open: false,
            layout_counts: [1, 1],
            order: 0,
            last_arrange: None,
            reversed: false,
            random_salt: 0,
            factor: 1.,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportMode {
    Picture,
    Images,
    Originals,
    Archive,
}

pub(super) struct ExportForm {
    pub open: bool,
    pub selection_only: bool,
    mode: ExportMode,
    pub image_format: moth_platform::export::EditedImageFormat,
    /// Longest side of a scene export, in pixels.
    pub side: u32,
    /// World region exported when `crop` is on.
    pub region: Rect,
    pub crop: bool,
    pub with_overlays: bool,
}
impl Default for ExportForm {
    fn default() -> Self {
        Self {
            open: false,
            selection_only: false,
            mode: ExportMode::Picture,
            image_format: Default::default(),
            side: 2048,
            region: Rect {
                x: 0.,
                y: 0.,
                width: 1024.,
                height: 1024.,
            },
            crop: false,
            with_overlays: true,
        }
    }
}
#[derive(Default)]
pub(super) struct Pickers {
    pub open: bool,
    /// The screen pixel under the held pointer outside the window.
    pub hover: Option<[u8; 3]>,
    /// The last color picked from the screen, shown as a sample.
    pub last_screen: Option<[u8; 3]>,
    /// The system lets the picker read the screen while dragging outside the window.
    pub screen_drag: bool,
    /// HEX, RGB or HSV for sampled colors.
    pub color_format: u8,
}
const MIB: u64 = 1024 * 1024;
fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / (1024. * MIB as f64))
}
/// Adapter, its memory and the limit derived from it, for settings and the status line.
pub(super) fn video_summary(video: &moth_platform::gpu::VideoMemory) -> String {
    let memory = match video.dedicated {
        Some(bytes) => gib(bytes),
        None => format!(
            "{}{}",
            text(Text::VideoShared),
            video
                .system
                .map(|b| format!(" ({})", gib(b)))
                .unwrap_or_default()
        ),
    };
    format!(
        "{}: {} · {} — {}: {}",
        text(Text::VideoCard),
        video.name,
        memory,
        text(Text::VideoLimitIs),
        gib(video.limit)
    )
}
fn number(ui: &mut egui::Ui, key: Text, value: &mut f32, range: std::ops::RangeInclusive<f32>) {
    ui.horizontal(|ui| {
        ui.label(text(key));
        ui.add(egui::DragValue::new(value).range(range));
    });
}
impl Tools {
    pub fn blocked(&self) -> bool {
        self.edit.open || self.arrange.open || self.export.open
    }
    pub(super) fn notices(&mut self, ctx: &egui::Context, board: &Document, reduced_motion: bool) {
        viewer_notice(ctx, &mut self.viewer, board, reduced_motion);
        import_notice(ctx, board, reduced_motion);
        flash_notice(ctx, board, reduced_motion);
        save_notice(ctx, board, reduced_motion);
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        board: &Document,
        settings: &mut Settings,
        tool: &mut super::gesture::Tool,
        enabled: &[bool],
        registry: &Registry,
    ) -> Vec<Intent> {
        if !self.edit.open
            && !self.arrange.open
            && !self.export.open
            && !self.pickers.open
            && !self.gamut.open
        {
            return Vec::new();
        }
        let mut intents = Vec::new();
        let items: Vec<_> = board
            .selection
            .iter()
            .filter_map(|id| board.scene.get(*id))
            .collect();
        // Side panels stack down the right edge, under the window bar.
        let mut top = None;
        let mut open = self.edit.open;
        side_panel(
            ui.ctx(),
            "edit_item",
            Text::EditItem,
            &mut open,
            &mut top,
            |ui| {
                if items.len() == 1 {
                    let item = items[0];
                    if self.edit.observed != Some((item.id, item.rect, item.transform)) {
                        self.edit.observed = Some((item.id, item.rect, item.transform));
                        self.edit.draft = Some((item.id, item.rect, item.transform));
                    }
                    let rotation_snap = settings.rotation_snap;
                    ui.scope(|ui| {
                        let Some((_, frame, t)) = &mut self.edit.draft else {
                            return;
                        };
                        let previous_width = frame.width;
                        let muted = moth_ui::tokens(ui.ctx()).text_muted;
                        ui.label(egui::RichText::new(&item.name).color(muted));
                        pairs(
                            ui,
                            &mut [
                                (Text::PositionX, &mut frame.x, -1e9..=1e9),
                                (Text::PositionY, &mut frame.y, -1e9..=1e9),
                                (Text::Width, &mut frame.width, 0.001..=1e9),
                                (Text::Height, &mut frame.height, 0.001..=1e9),
                            ],
                        );
                        if item.note().is_some() {
                            if t.note_font_size == 0. {
                                t.note_font_size = item.note_font_size();
                            }
                            if frame.width != previous_width {
                                t.note_wrap = true;
                            }
                            ui.checkbox(&mut t.note_wrap, text(Text::NoteWrap));
                            number(ui, Text::NoteFontSize, &mut t.note_font_size, 0.001..=1e9);
                        }
                        let mut degrees = t.rotation.to_degrees();
                        number(ui, Text::Rotation, &mut degrees, -36000.0..=36000.0);
                        t.rotation = degrees.to_radians();
                        if rotation_snap {
                            t.rotation = snap::snap_angle(t.rotation, 15.0_f32.to_radians());
                        }
                        ui.horizontal(|ui| {
                            ui.label(text(Text::Opacity));
                            ui.add(egui::Slider::new(&mut t.opacity, 0.0..=1.0));
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.add_enabled(
                                item.blob().is_some(),
                                egui::Checkbox::new(&mut t.grayscale, text(Text::Grayscale)),
                            );
                            ui.add_enabled(
                                item.blob().is_some(),
                                egui::Checkbox::new(&mut t.flip[0], text(Text::FlipHorizontal)),
                            );
                            ui.add_enabled(
                                item.blob().is_some(),
                                egui::Checkbox::new(&mut t.flip[1], text(Text::FlipVertical)),
                            );
                        });
                        if item.blob().is_some() {
                            let labels = [
                                Text::SamplingDefault,
                                Text::SamplingSmooth,
                                Text::SamplingNearest,
                                Text::SamplingAutomatic,
                            ];
                            egui::ComboBox::from_id_salt("image_sampling")
                                .selected_text(text(labels[t.sampling as usize]))
                                .show_ui(ui, |ui| {
                                    for (index, label) in labels.into_iter().enumerate() {
                                        if let Some(sampling) =
                                            moth_scene::Sampling::from_code(index as u8)
                                        {
                                            ui.selectable_value(
                                                &mut t.sampling,
                                                sampling,
                                                text(label),
                                            );
                                        }
                                    }
                                });
                        }
                        ui.add_enabled_ui(item.blob().is_some(), |ui| {
                            ui.collapsing(text(Text::Content), |ui| {
                                number(ui, Text::ContentScale, &mut t.content_scale, 0.001..=1000.);
                                number(
                                    ui,
                                    Text::OffsetX,
                                    &mut t.content_offset[0],
                                    -1000.0..=1000.0,
                                );
                                number(
                                    ui,
                                    Text::OffsetY,
                                    &mut t.content_offset[1],
                                    -1000.0..=1000.0,
                                );
                                let mut degrees = t.content_rotation.to_degrees();
                                number(ui, Text::Rotation, &mut degrees, -36000.0..=36000.0);
                                t.content_rotation = degrees.to_radians();
                            });
                        });
                        footer(
                            ui,
                            enabled,
                            &mut intents,
                            Action::CancelItem,
                            Action::ApplyItem,
                        );
                    });
                } else {
                    self.edit.draft = None;
                    self.edit.observed = None;
                    ui.label(
                        egui::RichText::new(text(Text::SelectOneItem))
                            .color(moth_ui::tokens(ui.ctx()).text_muted),
                    );
                }
            },
        );
        self.edit.open = open;
        let mut open = self.arrange.open;
        side_panel(
            ui.ctx(),
            "arrange_options",
            Text::ArrangeOptions,
            &mut open,
            &mut top,
            |ui| {
                let previous_gap = settings.gap;
                let (scope, count) = if board.selection.is_empty() {
                    (
                        Text::ExportWholeBoard,
                        if board.scene.group_count() == 0 {
                            board.scene.len()
                        } else {
                            board.arrange_targets().count()
                        },
                    )
                } else {
                    (Text::ExportSelectedItems, board.arrange_targets().count())
                };
                ui.horizontal_wrapped(|ui| {
                    ui.strong(format!("{} · {count}", text(scope)));
                    ui.separator();
                    ui.label(text(Text::Gap));
                    ui.add(egui::DragValue::new(&mut settings.gap).range(1.0..=10000.));
                });
                ui.horizontal(|ui| {
                    ui.label(text(Text::ArrangeOrder));
                    egui::ComboBox::from_id_salt("arrange_order")
                        .selected_text(text(order_label(self.arrange.order)))
                        .show_ui(ui, |ui| {
                            for i in [0, 1, 4, 2, 3] {
                                ui.selectable_value(
                                    &mut self.arrange.order,
                                    i,
                                    text(order_label(i)),
                                );
                            }
                        });
                });
                let mut layout_button = |ui: &mut egui::Ui, action: Action| {
                    let on = enabled.get(action as usize).copied().unwrap_or(false);
                    if ui
                        .add_enabled_ui(on, |ui| {
                            moth_ui::icons::labeled_button(
                                ui,
                                action.icon().expect("layout icon"),
                                text(action.label()),
                                false,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        intents.push(Intent::Action(action));
                    }
                };
                let narrow = ui.available_width() < ui.spacing().slider_width * 3.;
                let slider_width = if narrow {
                    ui.spacing().slider_width
                } else {
                    ui.available_width() * 0.21
                };
                egui::Grid::new("flow_layouts").show(ui, |ui| {
                    ui.spacing_mut().slider_width = slider_width;
                    for (i, (action, label)) in [
                        (Action::Horizontal, Text::LayoutRows),
                        (Action::Vertical, Text::LayoutColumns),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        layout_button(ui, action);
                        if narrow {
                            ui.end_row();
                        }
                        ui.add_enabled(
                            count >= 2,
                            egui::Slider::new(&mut self.arrange.layout_counts[i], 1..=count.max(1))
                                .text(text(label)),
                        );
                        ui.end_row();
                    }
                });
                ui.weak(text(Text::ArrangeRepeat));
                ui.separator();
                ui.horizontal(|ui| {
                    layout_button(ui, Action::Grid);
                    layout_button(ui, Action::Optimal);
                });
                layout_button(ui, Action::PackFit);
                ui.weak(text(Text::ArrangePacking));
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.label(text(Text::ScaleSelection));
                    ui.add(
                        egui::DragValue::new(&mut self.arrange.factor)
                            .range(0.001..=1000.)
                            .speed(0.01),
                    );
                    if ui
                        .add_enabled(
                            enabled
                                .get(Action::ScaleApply as usize)
                                .copied()
                                .unwrap_or(false),
                            egui::Button::new(text(Text::ScaleApply))
                                .shortcut_text(registry.label(Action::ScaleApply)),
                        )
                        .clicked()
                    {
                        intents.push(Intent::Action(Action::ScaleApply));
                    }
                });
                if previous_gap != settings.gap {
                    intents.push(Intent::PreferencesDirty);
                }
            },
        );
        self.arrange.open = open;
        if self.export.open {
            self.export_dialog(ui.ctx(), board, enabled, &mut intents);
        }
        let mut open = self.pickers.open;
        side_panel(
            ui.ctx(),
            "image_pickers",
            Text::ImagePickers,
            &mut open,
            &mut top,
            |ui| {
                let tokens = moth_ui::tokens(ui.ctx());
                for action in [
                    Action::SampleColor,
                    Action::PickScreen,
                    Action::CoordinatePicker,
                ] {
                    // The system picker only where the system has one.
                    if action == Action::PickScreen
                        && !enabled.get(action as usize).copied().unwrap_or(false)
                    {
                        continue;
                    }
                    let active = match action {
                        Action::SampleColor => *tool == super::gesture::Tool::PickColor,
                        Action::PickScreen => false,
                        _ => *tool == super::gesture::Tool::PickInfo,
                    };
                    let response = ui.add_enabled_ui(
                        enabled.get(action as usize).copied().unwrap_or(false),
                        |ui| {
                            moth_ui::icons::labeled_button(
                                ui,
                                action.icon().unwrap_or(moth_ui::icons::Icon::Pointer),
                                text(action.label()),
                                active,
                            )
                        },
                    );
                    if response.inner.clicked() {
                        intents.push(Intent::Action(action));
                    }
                }
                ui.add_space(tokens.space_s as f32);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(text(Text::ColorFormat)).color(tokens.text_muted));
                    for (i, label) in ["HEX", "RGB", "HSV"].into_iter().enumerate() {
                        ui.selectable_value(&mut self.pickers.color_format, i as u8, label);
                    }
                });
                // The color under the held pointer outside the window, else the last one
                // taken from the screen.
                let screen = self
                    .pickers
                    .hover
                    .map(|rgb| (Text::ScreenColorHover, rgb))
                    .or(self
                        .pickers
                        .last_screen
                        .map(|rgb| (Text::ScreenColorLast, rgb)));
                if let Some((label, rgb)) = screen {
                    ui.add_space(tokens.space_s as f32);
                    ui.horizontal(|ui| {
                        // The ring keeps white and canvas-colored samples visible.
                        moth_ui::icons::swatch(ui, rgb, true);
                        let (hex, _, _) = moth_platform::screen_color::texts(rgb);
                        ui.label(egui::RichText::new(text(label)).color(tokens.text_muted));
                        ui.label(egui::RichText::new(hex).monospace());
                    });
                }
                if let Some(info) = &board.notices.pixel_info {
                    ui.add_space(tokens.space_s as f32);
                    pixel_info(ui, info, board);
                }
                if tool.picks() {
                    ui.add_space(tokens.space_xs as f32);
                    ui.label(
                        egui::RichText::new(text(if *tool == super::gesture::Tool::PickInfo {
                            Text::PickCoordinatesHint
                        } else if self.pickers.screen_drag {
                            Text::PickColorDragHint
                        } else {
                            Text::PickColorHint
                        }))
                        .color(tokens.text_muted),
                    );
                }
                export_feedback(ui, board);
            },
        );
        self.pickers.open = open;
        if !open {
            *tool = super::gesture::Tool::Select;
        }
        let mut open = self.gamut.open;
        side_panel(
            ui.ctx(),
            "color_gamut",
            Text::ColorGamut,
            &mut open,
            &mut top,
            |ui| self.gamut_panel(ui, board, &mut intents),
        );
        self.gamut.open = open;
        intents
    }
    fn gamut_panel(&mut self, ui: &mut egui::Ui, board: &Document, intents: &mut Vec<Intent>) {
        let tokens = moth_ui::tokens(ui.ctx());
        let Some(measured) = &board.notices.gamut else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new(text(Text::MeasuringColors)).color(tokens.text_muted));
            });
            export_feedback(ui, board);
            return;
        };
        let mut gamut = measured.clone();
        gamut.view = self.gamut.view;
        gamut.sort = self.gamut.sort;
        ui.horizontal_wrapped(|ui| {
            for (view, label) in [Text::GamutWindows, Text::GamutCells, Text::GamutShares]
                .into_iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.gamut.view, view as u8, text(label));
            }
        });
        ui.add_space(tokens.space_s as f32);
        let side = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
        let ordered = gamut.ordered();
        let marks = gamut_marks(&ordered);
        moth_ui::gamut::Wheel {
            grid: &gamut.grid,
            hues: moth_scene::GAMUT_HUES,
            rings: moth_scene::GAMUT_RINGS,
            view: gamut.view,
            marks: &marks,
        }
        .paint(ui.painter(), rect.center(), side / 2. - 2.);
        ui.add_space(tokens.space_s as f32);
        ui.label(egui::RichText::new(text(Text::GamutOrder)).color(tokens.text_muted));
        ui.horizontal_wrapped(|ui| {
            for (sort, label) in [
                Text::GamutSortShare,
                Text::GamutSortWarm,
                Text::GamutSortLight,
                Text::GamutSortHue,
                Text::GamutSortSaturation,
            ]
            .into_iter()
            .enumerate()
            {
                ui.selectable_value(&mut self.gamut.sort, sort as u8, text(label));
            }
        });
        ui.add_space(tokens.space_xs as f32);
        let count = ordered.len().max(1) as f32;
        let gap = tokens.space_xs as f32;
        let width = (ui.available_width() - gap * (count - 1.)) / count;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (number, (rgb, share)) in ordered.iter().enumerate() {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, 34.), egui::Sense::click());
                let fill = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                ui.painter().rect_filled(rect, tokens.radius_s, fill);
                if response.hovered() {
                    ui.painter().rect_stroke(
                        rect,
                        tokens.radius_s,
                        egui::Stroke::new(2., tokens.accent),
                        egui::StrokeKind::Outside,
                    );
                }
                let hex = format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
                if gamut.view == 2 {
                    let ink = if light_color(*rgb) {
                        egui::Color32::from_gray(25)
                    } else {
                        egui::Color32::WHITE
                    };
                    ui.painter().text(
                        rect.left_top() + egui::vec2(5., 3.),
                        egui::Align2::LEFT_TOP,
                        (number + 1).to_string(),
                        egui::FontId::proportional(11.),
                        ink,
                    );
                }
                let response =
                    response.on_hover_text(format!("{hex} · {:.0}%", f32::from(*share) / 2.55));
                if response.clicked() {
                    ui.ctx().copy_text(hex.clone());
                    self.gamut.copied = Some((hex, std::time::Instant::now()));
                }
            }
        });
        let copied = self
            .gamut
            .copied
            .as_ref()
            .filter(|(_, at)| at.elapsed().as_secs_f32() < 2.);
        let hint = match copied {
            Some((hex, at)) => {
                ui.ctx().request_repaint_after(
                    std::time::Duration::from_secs(2).saturating_sub(at.elapsed()),
                );
                moth_ui::translated(moth_ui::locale(), Text::HexCopied).replace("{hex}", hex)
            }
            None => text(Text::GamutHint).to_owned(),
        };
        ui.label(egui::RichText::new(hint).color(tokens.text_muted).small());
        ui.add_space(tokens.space_s as f32);
        let image = self.gamut.image.and_then(|id| board.scene.get(id));
        if ui
            .add_enabled(image.is_some(), egui::Button::new(text(Text::PutOnBoard)))
            .clicked()
            && let Some(image) = image
        {
            let bounds = moth_scene::footprint(image);
            let width = (bounds.width.max(bounds.height) * 0.6).clamp(240., 4000.);
            let rect = Rect {
                x: bounds.x + bounds.width + width * 0.25,
                y: bounds.y,
                width,
                height: width * 1.3,
            };
            let card = moth_scene::Item::gamut_card(gamut, rect, board.scene.top());
            intents.push(Intent::Commands(vec![moth_scene::Command::Insert(card)]));
        }
    }
}
/// A tool panel at the right edge, under the window bar: title, close button and
/// content in the dialog style. `top` stacks several open panels instead of overlapping.
fn side_panel(
    ctx: &egui::Context,
    id: &str,
    title: Text,
    open: &mut bool,
    top: &mut Option<f32>,
    add: impl FnOnce(&mut egui::Ui),
) {
    if !*open {
        return;
    }
    let tokens = moth_ui::tokens(ctx);
    let gap = tokens.space_m as f32;
    let viewport = ctx.content_rect();
    let start = top.unwrap_or_else(|| moth_ui::layout::top(ctx, viewport) + gap);
    let width = (tokens.space_xl as f32 * 13.)
        .min(viewport.width() - gap * 4.)
        .max(1.);
    let shown = egui::Area::new(egui::Id::unique(id))
        .order(egui::Order::Middle)
        .constrain_to(viewport)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(egui::pos2(viewport.right() - gap, start))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .corner_radius(tokens.radius_l)
                .inner_margin(egui::Margin::same(tokens.space_m as i8))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        moth_ui::icons::dialog_title(ui, text(title));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if moth_ui::icons::button(
                                ui,
                                moth_ui::icons::Icon::Close,
                                text(Text::ClosePanel),
                                false,
                            )
                            .clicked()
                            {
                                *open = false;
                            }
                        });
                    });
                    ui.add_space(tokens.space_xs as f32);
                    // Shows all the content when it fits below `start`, else scrolls; the
                    // minimum keeps egui from shrinking the scroll area to its first guess.
                    let room = (viewport.bottom() - start - gap * 6.).max(gap * 4.);
                    egui::ScrollArea::vertical()
                        .id_salt(id)
                        .max_height(room)
                        .min_scrolled_height(room)
                        .show(ui, add);
                });
        });
    *top = Some(shown.response.rect.bottom() + gap);
}
/// The Cancel / Apply pair at the end of a panel; Apply is the filled one.
fn footer(
    ui: &mut egui::Ui,
    enabled: &[bool],
    intents: &mut Vec<Intent>,
    cancel: Action,
    apply: Action,
) {
    let tokens = moth_ui::tokens(ui.ctx());
    let on = |action: Action| enabled.get(action as usize).copied().unwrap_or(false);
    ui.add_space(tokens.space_s as f32);
    // A horizontal row first, so the right-to-left layout takes one line, not the
    // whole remaining height of the panel.
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if moth_ui::icons::primary_button(ui, text(Text::Apply), on(apply)).clicked() {
                intents.push(Intent::Action(apply));
            }
            if ui
                .add_enabled(on(cancel), egui::Button::new(text(Text::Cancel)))
                .clicked()
            {
                intents.push(Intent::Action(cancel));
            }
        })
    });
}
/// Label–value pairs two to a row (X and Y, width and height), labels muted.
fn pairs(ui: &mut egui::Ui, fields: &mut [(Text, &mut f32, std::ops::RangeInclusive<f32>)]) {
    let tokens = moth_ui::tokens(ui.ctx());
    egui::Grid::new(ui.next_auto_id())
        .num_columns(4)
        .spacing([tokens.space_s as f32, tokens.space_xs as f32])
        .show(ui, |ui| {
            for (index, (key, value, range)) in fields.iter_mut().enumerate() {
                ui.label(egui::RichText::new(text(*key)).color(tokens.text_muted));
                ui.add(egui::DragValue::new(&mut **value).range(range.clone()));
                if index % 2 == 1 {
                    ui.end_row();
                }
            }
        });
}
/// The coordinate picker's answer as labelled rows, plus the current selection's size.
fn pixel_info(ui: &mut egui::Ui, info: &moth_platform::export::PixelInfo, board: &Document) {
    let tokens = moth_ui::tokens(ui.ctx());
    let selection = board
        .selection
        .iter()
        .filter_map(|id| board.scene.get(*id))
        .map(|item| {
            let corners = item.rect.rotated_envelope(item.transform.rotation);
            egui::Rect::from_min_max(
                egui::pos2(corners.lower()[0], corners.lower()[1]),
                egui::pos2(corners.upper()[0], corners.upper()[1]),
            )
        })
        .reduce(|a, b| a.union(b));
    let rows = [
        (Text::PixelInfoName, info.name.clone()),
        (
            Text::PixelInfoPixel,
            format!("X {} · Y {}", info.pixel[0], info.pixel[1]),
        ),
        (
            Text::PixelInfoOriginal,
            format!(
                "{} × {} {}",
                info.size[0],
                info.size[1],
                text(Text::PixelsShort)
            ),
        ),
        (
            Text::PixelInfoFile,
            format!("{} · {}", info.format, file_size(info.bytes)),
        ),
        (
            Text::PixelInfoFrame,
            format!("{:.0} × {:.0}", info.frame[0], info.frame[1]),
        ),
    ];
    egui::Grid::new("pixel_info")
        .num_columns(2)
        .spacing([tokens.space_m as f32, tokens.space_xs as f32])
        .show(ui, |ui| {
            for (label, value) in rows {
                ui.label(egui::RichText::new(text(label)).color(tokens.text_muted));
                ui.add(egui::Label::new(value).truncate());
                ui.end_row();
            }
            if let Some(bounds) = selection {
                ui.label(
                    egui::RichText::new(text(Text::PixelInfoSelection)).color(tokens.text_muted),
                );
                ui.label(format!("{:.0} × {:.0}", bounds.width(), bounds.height()));
                ui.end_row();
            }
        });
}
/// A file size in the unit people read: bytes, KB or MB (decimal, as file managers show).
fn file_size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.0} KB", bytes as f64 / 1e3),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}
impl Tools {
    /// Longest side and the optional crop region of a board picture.
    fn picture_options(&mut self, ui: &mut egui::Ui, combined: bool) {
        ui.horizontal(|ui| {
            ui.label(text(Text::ExportSide));
            ui.add(
                egui::DragValue::new(&mut self.export.side)
                    .range(1..=4096)
                    .suffix(format!(" {}", text(Text::PixelsShort))),
            );
        });
        ui.checkbox(
            &mut self.export.with_overlays,
            text(Text::CompositionExport),
        );
        if !combined {
            return;
        }
        ui.checkbox(&mut self.export.crop, text(Text::CropRegion));
        if self.export.crop {
            let region = &mut self.export.region;
            pairs(
                ui,
                &mut [
                    (Text::PositionX, &mut region.x, -1e9..=1e9),
                    (Text::PositionY, &mut region.y, -1e9..=1e9),
                    (Text::Width, &mut region.width, 0.001..=1e9),
                    (Text::Height, &mut region.height, 0.001..=1e9),
                ],
            );
        }
    }
    /// Configure the scope and output before asking the system for a destination.
    fn export_dialog(
        &mut self,
        ctx: &egui::Context,
        board: &Document,
        enabled: &[bool],
        intents: &mut Vec<Intent>,
    ) {
        let tokens = moth_ui::tokens(ctx);
        let on = |action: Action| enabled.get(action as usize).copied().unwrap_or(false);
        let has_selection = !board.selection.is_empty();
        if !has_selection {
            self.export.selection_only = false;
        }
        let modal =
            moth_ui::theme::dialog(ctx, egui::Id::unique("export_dialog")).show(ctx, |ui| {
                let width = (f32::from(tokens.space_xl) * 18.)
                    .min(ctx.content_rect().width() - f32::from(tokens.space_xl) * 3.)
                    .max(1.);
                ui.set_width(width);
                moth_ui::icons::dialog_title(ui, text(Text::Export));
                ui.add_space(f32::from(tokens.space_s));
                egui::ScrollArea::vertical()
                    .max_height(ctx.content_rect().height() * 0.63)
                    .show(ui, |ui| {
                        moth_ui::icons::dialog_section(ui, text(Text::ExportScope));
                        ui.horizontal_wrapped(|ui| {
                            ui.selectable_value(
                                &mut self.export.selection_only,
                                false,
                                text(Text::ExportWholeBoard),
                            );
                            ui.add_enabled_ui(has_selection, |ui| {
                                ui.selectable_value(
                                    &mut self.export.selection_only,
                                    true,
                                    text(Text::ExportSelectedItems),
                                );
                            });
                        });
                        ui.add_space(f32::from(tokens.space_m));
                        moth_ui::icons::dialog_section(ui, text(Text::ExportOutput));
                        for (mode, label) in [
                            (ExportMode::Picture, Text::ExportOnePicture),
                            (ExportMode::Images, Text::ExportSeparateImages),
                            (ExportMode::Originals, Text::ExportOriginalFiles),
                            (ExportMode::Archive, Text::ExportZip),
                        ] {
                            ui.radio_value(&mut self.export.mode, mode, text(label));
                        }
                        if self.export.mode == ExportMode::Images {
                            use moth_platform::export::EditedImageFormat::{Jpeg, Png};
                            ui.horizontal_wrapped(|ui| {
                                ui.label(text(Text::ExportImageFormat));
                                ui.selectable_value(&mut self.export.image_format, Png, "PNG");
                                ui.selectable_value(&mut self.export.image_format, Jpeg, "JPEG");
                            });
                        }
                        if matches!(self.export.mode, ExportMode::Picture | ExportMode::Images) {
                            ui.add_space(f32::from(tokens.space_m));
                            egui::CollapsingHeader::new(text(Text::ExportPictureSettings)).show(
                                ui,
                                |ui| {
                                    self.picture_options(
                                        ui,
                                        self.export.mode == ExportMode::Picture,
                                    )
                                },
                            );
                        }
                    });
                let action = match self.export.mode {
                    ExportMode::Picture if self.export.selection_only => Action::ExportSelection,
                    ExportMode::Picture => Action::ExportScene,
                    ExportMode::Images => Action::ExportEditedImages,
                    ExportMode::Originals
                        if self.export.selection_only && on(Action::ExportOriginal) =>
                    {
                        Action::ExportOriginal
                    }
                    ExportMode::Originals => Action::ExportOriginals,
                    ExportMode::Archive => Action::ExportZip,
                };
                ui.separator();
                ui.horizontal_wrapped(|ui| export_feedback(ui, board));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if moth_ui::icons::primary_button(ui, text(Text::ExportContinue), on(action))
                        .clicked()
                    {
                        intents.push(Intent::Action(action));
                    }
                    if moth_ui::icons::dialog_button(ui, text(Text::Close)).clicked() {
                        self.export.open = false;
                    }
                });
            });
        if modal.should_close() {
            self.export.open = false;
        }
    }
}
/// Shows "Opening original…" until the viewer answers, then the result for a moment.
fn viewer_notice(
    ctx: &egui::Context,
    slot: &mut Option<ViewerNotice>,
    board: &Document,
    reduced_motion: bool,
) {
    const SHOWN: f32 = NOTICE_SHOWN;
    const FADE: f32 = NOTICE_FADE;
    const PATIENCE: f32 = 30.;
    let Some(notice) = slot else {
        return;
    };
    let answer = board
        .notices
        .export_message
        .as_ref()
        .filter(|_| !board.file.exporting);
    if answer.is_some() && notice.answered.is_none() {
        notice.answered = Some(std::time::Instant::now());
    }
    let alpha = match notice.answered {
        Some(at) => {
            let age = at.elapsed().as_secs_f32();
            if age < SHOWN {
                ctx.request_repaint_after(std::time::Duration::from_secs_f32(SHOWN - age));
                1.
            } else {
                ctx.request_repaint();
                ((SHOWN + FADE - age) / FADE).clamp(0., 1.)
            }
        }
        None if notice.started.elapsed().as_secs_f32() > PATIENCE => 0.,
        None => 1.,
    };
    if alpha == 0. {
        *slot = None;
        return;
    }
    let content = match answer {
        None => NoticeContent::Busy(Text::OpeningOriginal),
        Some(message) => NoticeContent::Done {
            ok: matches!(message, moth_ui::Message::Text(Text::ViewerOpened)),
            message,
        },
    };
    bottom_notice(ctx, "viewer_feedback", alpha, reduced_motion, content);
}
/// How long a finished notice stays, then how long it fades.
const NOTICE_SHOWN: f32 = 2.4;
const NOTICE_FADE: f32 = 0.35;
/// What a bottom notice says: work under way, or how it ended.
enum NoticeContent<'a> {
    Busy(Text),
    Opening(&'a mut Vec<Intent>),
    /// A spinner with a text that changes as work goes on.
    Progress(String),
    Done {
        message: &'a moth_ui::Message,
        ok: bool,
    },
}
pub(super) fn opening_notice(ctx: &egui::Context, cancelling: bool, intents: &mut Vec<Intent>) {
    let content = if cancelling {
        NoticeContent::Busy(Text::CancellingOpen)
    } else {
        NoticeContent::Opening(intents)
    };
    bottom_notice(ctx, "opening_board", 1., false, content);
}
/// "Adding images: 240 of 1365" while several files are being added.
fn import_notice(ctx: &egui::Context, board: &Document, reduced_motion: bool) {
    let Some((done, total)) = board.import_progress() else {
        return;
    };
    bottom_notice(
        ctx,
        "import_progress",
        1.,
        reduced_motion,
        NoticeContent::Progress(
            text(Text::AddingImages)
                .replace("{done}", &done.to_string())
                .replace("{total}", &total.to_string()),
        ),
    );
}
/// Save stages share the same non-interactive bottom notice as import progress.
fn save_notice(ctx: &egui::Context, board: &Document, reduced_motion: bool) {
    use moth_platform::boards::SaveProgress;
    let Some(progress) = board.file.saving.filter(|_| !board.file.autosaving) else {
        return;
    };
    let label = match progress {
        SaveProgress::Preparing => text(Text::SavePreparing).to_owned(),
        SaveProgress::Backup => text(Text::SaveBackup).to_owned(),
        SaveProgress::Images { done, total } => text(Text::SaveImages)
            .replace("{done}", &done.to_string())
            .replace("{total}", &total.to_string()),
        SaveProgress::Layout => text(Text::SaveLayout).to_owned(),
        SaveProgress::Compacting => text(Text::SaveCompacting).to_owned(),
        SaveProgress::Preview => text(Text::SavePreview).to_owned(),
        SaveProgress::Finishing => text(Text::SaveFinishing).to_owned(),
    };
    bottom_notice(
        ctx,
        "save_progress",
        1.,
        reduced_motion,
        NoticeContent::Progress(label),
    );
}
/// A short-lived message about something that did not happen (for now: a paste with
/// nothing usable on the clipboard), so it is seen instead of hiding in the status line.
fn flash_notice(ctx: &egui::Context, board: &Document, reduced_motion: bool) {
    let Some((message, ok, at)) = &board.notices.flash else {
        return;
    };
    let age = at.elapsed().as_secs_f32();
    if age >= NOTICE_SHOWN + NOTICE_FADE {
        return;
    }
    let alpha = if age < NOTICE_SHOWN {
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(NOTICE_SHOWN - age));
        1.
    } else {
        ctx.request_repaint();
        ((NOTICE_SHOWN + NOTICE_FADE - age) / NOTICE_FADE).clamp(0., 1.)
    };
    bottom_notice(
        ctx,
        "flash_feedback",
        alpha,
        reduced_motion,
        NoticeContent::Done { message, ok: *ok },
    );
}
/// The pill above the bottom toolbar shared by the short notices.
fn bottom_notice(
    ctx: &egui::Context,
    id: &str,
    alpha: f32,
    reduced_motion: bool,
    content: NoticeContent<'_>,
) {
    let tokens = moth_ui::tokens(ctx);
    let gap = tokens.space_m as f32;
    let viewport = ctx.content_rect();
    let bottom = moth_ui::layout::bottom(ctx, viewport);
    let notice = egui::Area::new(egui::Id::unique(id))
        .order(egui::Order::Foreground)
        .interactable(matches!(content, NoticeContent::Opening(_)))
        .constrain_to(viewport)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(egui::pos2(viewport.center().x, bottom - gap))
        .show(ctx, |ui| {
            ui.set_opacity(if reduced_motion { alpha.ceil() } else { alpha });
            ui.set_max_width((viewport.width() - gap * 2.).max(1.));
            egui::Frame::popup(ui.style())
                .corner_radius(tokens.radius_l)
                .inner_margin(egui::Margin::symmetric(
                    tokens.space_m as i8,
                    tokens.space_xs as i8,
                ))
                .show(ui, |ui| {
                    ui.horizontal(|ui| match content {
                        NoticeContent::Opening(intents) => {
                            ui.spinner();
                            ui.label(text(Text::OpeningBoard));
                            if moth_ui::icons::dialog_button(ui, text(Text::CancelOpen)).clicked() {
                                intents.push(Intent::Action(Action::CloseTab));
                            }
                        }
                        NoticeContent::Busy(label) => {
                            ui.spinner();
                            ui.label(text(label));
                        }
                        NoticeContent::Progress(label) => {
                            ui.spinner();
                            ui.label(label);
                        }
                        NoticeContent::Done { message, ok } => {
                            let (icon, _) = ui.allocate_exact_size(
                                egui::Vec2::splat(ui.text_style_height(&egui::TextStyle::Body)),
                                egui::Sense::hover(),
                            );
                            // Success gets a check; an error a cross in the danger tone.
                            let (glyph, color) = if ok {
                                (moth_ui::icons::Icon::Check, tokens.accent_text)
                            } else {
                                (moth_ui::icons::Icon::Close, tokens.danger)
                            };
                            moth_ui::icons::paint(ui, icon, glyph, color);
                            ui.label(message.render(moth_ui::locale()));
                        }
                    });
                });
        });
    moth_ui::layout::reserve_bottom(ctx, notice.response.rect);
}
fn export_feedback(ui: &mut egui::Ui, board: &Document) {
    if board.file.exporting {
        ui.spinner();
    }
    if let Some(message) = &board.notices.export_message {
        ui.label(message.render(moth_ui::locale()));
    }
}
pub(super) fn layout(i: u8) -> (Text, arrange::Arrange) {
    match i {
        1 => (Text::Vertical, arrange::Arrange::Vertical),
        2 => (Text::Grid, arrange::Arrange::Grid),
        3 => (Text::Optimal, arrange::Arrange::Optimal),
        _ => (Text::Horizontal, arrange::Arrange::Horizontal),
    }
}
pub(super) fn layout_icon(mode: arrange::Arrange) -> moth_ui::icons::Icon {
    use moth_ui::icons::Icon;
    match mode {
        arrange::Arrange::Horizontal => Icon::ArrangeHorizontal,
        arrange::Arrange::Vertical => Icon::ArrangeVertical,
        arrange::Arrange::Grid => Icon::ArrangeGrid,
        arrange::Arrange::Optimal => Icon::ArrangeOptimal,
    }
}
fn order_label(i: u8) -> Text {
    match i {
        1 => Text::ByFilename,
        2 => Text::ByTime,
        3 => Text::Random,
        4 => Text::ByPath,
        _ => Text::ByLayer,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_notice_routes_cancel_to_close_tab_and_shows_wait_state() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let mut intents = Vec::new();
        let mut frame = |cancelling, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640., 480.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| opening_notice(ui.ctx(), cancelling, &mut intents),
            );
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some((
                        t.galley.text().to_owned(),
                        t.visual_bounding_rect().center(),
                    )),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        frame(false, vec![]);
        let labels = frame(false, vec![]);
        let pos = labels
            .iter()
            .find(|(t, _)| t == text(Text::CancelOpen))
            .unwrap()
            .1;
        for pressed in [true, false] {
            frame(
                false,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        let waiting = frame(true, vec![]);
        assert!(waiting.iter().any(|(t, _)| t == text(Text::CancellingOpen)));
        assert!(!waiting.iter().any(|(t, _)| t == text(Text::CancelOpen)));
        assert!(matches!(
            intents.as_slice(),
            [Intent::Action(Action::CloseTab)]
        ));
    }
    #[test]
    fn export_destinations_get_a_default_extension_only_when_typed_without_one() {
        use moth_platform::export::Target;
        let scene = || PendingExport::Scene {
            selection: false,
            image_name: None,
            ids: Vec::new(),
            region: None,
            side: 2048,
            with_overlays: false,
        };
        let Target::Scene { path, .. } = scene().target("/tmp/board".into(), false) else {
            panic!("scene export");
        };
        assert_eq!(path, std::path::Path::new("/tmp/board.png"));
        let Target::Scene { path, .. } = scene().target("/tmp/board.pdf".into(), false) else {
            panic!("scene export");
        };
        assert_eq!(path, std::path::Path::new("/tmp/board.pdf"));
        let Target::Archive { path, .. } =
            PendingExport::Archive(Vec::new()).target("/tmp/refs".into(), false)
        else {
            panic!("archive export");
        };
        assert_eq!(path, std::path::Path::new("/tmp/refs.zip"));
        // A folder name is used as typed: the worker creates it fresh.
        let id = Uuid::from_u128(7);
        let Target::Originals { directory, ids } =
            PendingExport::Originals(vec![id]).target("/tmp/refs v2".into(), false)
        else {
            panic!("originals export");
        };
        assert_eq!(directory, std::path::Path::new("/tmp/refs v2"));
        assert_eq!(ids, [id]);
    }
}
