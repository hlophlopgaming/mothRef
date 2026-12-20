// SPDX-License-Identifier: GPL-3.0-or-later
//! Small vector icons stay crisp without a second icon font or image cache.
use egui::{Color32, Pos2, Rect, Response, Stroke, Ui, Vec2};
/// House icons use one stroke weight across touch and desktop controls.
#[derive(Clone, Copy)]
pub enum Icon {
    /// Rotate an item clockwise.
    RotateCw,
    /// Rotate an item counterclockwise.
    RotateCcw,
    /// Mirror an item across its vertical axis.
    FlipHorizontal,
    /// Mirror an item across its horizontal axis.
    FlipVertical,
    /// Edit a crop frame.
    Crop,
    /// Duplicate a selection.
    Duplicate,
    /// Delete selected items.
    Trash,
    /// Settings control.
    Settings,
    /// Palette control.
    Palette,
    /// ImagePlus control.
    ImagePlus,
    /// Gauge control.
    Gauge,
    /// Keyboard control.
    Keyboard,
    /// Plug control.
    Plug,
    /// Code control.
    Code,
    /// ChevronRight control.
    ChevronRight,
    /// An expanded tree row.
    ChevronDown,
    /// Start or resume a timer.
    Play,
    /// Pause a timer.
    Pause,
    /// Previous image of a sequence.
    Previous,
    /// Next image of a sequence.
    Next,
    /// Repeat animated playback.
    Repeat,
    /// Sound cue on or off.
    Sound,
    /// Grow to full screen.
    Expand,
    /// Shrink to a small window.
    Shrink,
    /// Mark an item for later.
    Star,
    /// A diamond mark.
    Diamond,
    /// A solid color dot.
    Dot,
    /// Stacked layers: the board's tree.
    Layers,
    /// Done, confirmed.
    Check,
    /// Freehand annotation.
    Pen,
    /// Translucent annotation.
    Marker,
    /// Shape picker.
    Shapes,
    /// Straight line.
    Line,
    /// Rectangular outline.
    Rectangle,
    /// Elliptical outline.
    Ellipse,
    /// Straight annotation with an arrowhead.
    Arrow,
    /// A link between two canvas items.
    Connector,
    /// Erase annotations.
    Eraser,

    /// Return to the board catalog.
    Home,
    /// Select canvas items.
    Select,
    /// Open navigation and view controls.
    Compass,
    /// Move the camera.
    Pan,
    /// Clipboard import.
    Paste,
    /// Browse a board path.
    Folder,
    /// Durable checkpoint.
    Save,
    /// Undo the last command.
    Undo,
    /// Redo the last command.
    Redo,
    /// Zoom to content.
    Fit,
    /// Move the selection to the left canvas edge.
    FrameLeft,
    /// Move the selection to the right canvas edge.
    FrameRight,
    /// Move the selection to the top canvas edge.
    FrameTop,
    /// Move the selection to the bottom canvas edge.
    FrameBottom,
    /// Keep a window visible.
    Pin,
    /// Transparent reference view.
    Overlay,
    /// Add a board.
    Plus,
    /// Close a tab or window.
    Close,
    /// Grid library view.
    Grid,
    /// Unequal rectangles in a row.
    ArrangeHorizontal,
    /// Unequal rectangles in a column.
    ArrangeVertical,
    /// Rectangles filling a square with gutters.
    ArrangeGrid,
    /// Rectangles filling a square without gutters.
    ArrangeOptimal,
    /// List library view.
    List,
    /// Heading in a text card.
    Heading,
    /// List with ordinal numbers.
    NumberedList,
    /// List with checkboxes.
    Checklist,
    /// Bold inline text.
    Bold,
    /// Italic inline text.
    Italic,
    /// Underlined inline text.
    Underline,
    /// Struck-through inline text.
    Strike,
    /// Highlighted inline text.
    Highlight,
    /// Find boards.
    Search,
    /// Recently used boards.
    Clock,
    /// Board preview placeholder.
    Image,
    /// Minimize a window.
    Minus,
    /// Maximize a window.
    Maximize,
    /// Restore a maximized window.
    Restore,
    /// Drag handle that moves the window.
    Grip,
    /// More actions: three dots in a row.
    More,
    /// Click-through control.
    Pointer,
    /// Closed group or locked board.
    Locked,
    /// Attached note in a group.
    Comment,
    /// Open in another application (the system image viewer).
    OpenExternal,
}
/// Paints into a reserved rectangle so icons cannot change text layout.
pub fn paint(ui: &Ui, rect: Rect, icon: Icon, color: Color32) {
    // Drawn on an 18-unit grid; a smaller slot (menus) shrinks the icon to fit, a
    // larger one (buttons) keeps it at its natural size in the middle.
    let scale = (rect.width().min(rect.height()) / 18.).min(1.);
    let r = Rect::from_center_size(rect.center(), Vec2::splat(18. * scale));
    let p = |x: f32, y: f32| Pos2::new(r.left() + x * scale, r.top() + y * scale);
    let stroke = Stroke::new(1.5 * scale.max(0.85), color);
    let line = |points: &[(f32, f32)]| {
        ui.painter().add(egui::Shape::line(
            points.iter().map(|&(x, y)| p(x, y)).collect(),
            stroke,
        ));
    };
    match icon {
        Icon::RotateCw | Icon::RotateCcw => {
            let points = [
                (4., 4.),
                (9., 2.),
                (14., 5.),
                (15., 11.),
                (11., 15.),
                (5., 14.),
                (2., 10.),
            ];
            if matches!(icon, Icon::RotateCw) {
                line(&points);
                line(&[(1., 13.), (2., 10.), (5., 11.)]);
            } else {
                line(&points.map(|(x, y)| (18. - x, y)));
                line(&[(17., 13.), (16., 10.), (13., 11.)]);
            }
        }
        Icon::FlipHorizontal => {
            line(&[(9., 1.), (9., 17.)]);
            line(&[(6., 4.), (1., 14.), (6., 14.), (6., 4.)]);
            line(&[(12., 4.), (17., 14.), (12., 14.), (12., 4.)]);
        }
        Icon::FlipVertical => {
            line(&[(1., 9.), (17., 9.)]);
            line(&[(4., 6.), (14., 1.), (14., 6.), (4., 6.)]);
            line(&[(4., 12.), (14., 17.), (14., 12.), (4., 12.)]);
        }
        Icon::Crop => {
            line(&[(5., 1.), (5., 13.), (17., 13.)]);
            line(&[(1., 5.), (13., 5.), (13., 17.)]);
        }
        Icon::Duplicate => {
            line(&[(4., 12.), (2., 12.), (2., 2.), (12., 2.), (12., 4.)]);
            line(&[(6., 6.), (16., 6.), (16., 16.), (6., 16.), (6., 6.)]);
        }
        Icon::Trash => {
            line(&[(2., 5.), (16., 5.)]);
            line(&[(6., 5.), (6., 2.), (12., 2.), (12., 5.)]);
            line(&[(4., 5.), (5., 16.), (13., 16.), (14., 5.)]);
            line(&[(7., 8.), (7., 13.)]);
            line(&[(11., 8.), (11., 13.)]);
        }
        Icon::Settings => {
            ui.painter().circle_stroke(p(9., 9.), 5. * scale, stroke);
            ui.painter().circle_stroke(p(9., 9.), 2. * scale, stroke);
            for (a, b) in [
                ((9., 0.), (9., 4.)),
                ((9., 14.), (9., 18.)),
                ((0., 9.), (4., 9.)),
                ((14., 9.), (18., 9.)),
                ((2., 2.), (5., 5.)),
                ((13., 13.), (16., 16.)),
                ((2., 16.), (5., 13.)),
                ((13., 5.), (16., 2.)),
            ] {
                line(&[a, b]);
            }
        }
        Icon::Palette => {
            line(&[
                (16., 12.),
                (11., 16.),
                (4., 15.),
                (1., 10.),
                (3., 4.),
                (9., 1.),
                (15., 4.),
                (16., 8.),
                (11., 8.),
                (11., 11.),
                (16., 12.),
            ]);
            for (x, y) in [(5., 6.), (9., 4.), (5., 10.)] {
                ui.painter().circle_filled(p(x, y), 1. * scale, color);
            }
        }
        Icon::ImagePlus => {
            line(&[
                (2., 3.),
                (12., 3.),
                (12., 8.),
                (8., 8.),
                (2., 14.),
                (2., 3.),
            ]);
            line(&[(13., 10.), (13., 17.)]);
            line(&[(10., 13.), (17., 13.)]);
        }
        Icon::Gauge => {
            line(&[
                (2., 14.),
                (1., 9.),
                (3., 4.),
                (9., 1.),
                (15., 4.),
                (17., 9.),
                (16., 14.),
            ]);
            line(&[(9., 11.), (13., 5.)]);
            line(&[(5., 15.), (13., 15.)]);
        }
        Icon::Keyboard => {
            line(&[(1., 4.), (17., 4.), (17., 15.), (1., 15.), (1., 4.)]);
            for x in [4., 7., 10., 13.] {
                line(&[(x, 7.), (x, 9.)]);
            }
            line(&[(5., 12.), (13., 12.)]);
        }
        Icon::Plug => {
            line(&[(5., 1.), (5., 6.), (13., 6.), (13., 1.)]);
            line(&[
                (3., 6.),
                (15., 6.),
                (14., 11.),
                (9., 14.),
                (4., 11.),
                (3., 6.),
            ]);
            line(&[(9., 14.), (9., 18.)]);
        }
        Icon::Code => {
            line(&[(6., 4.), (1., 9.), (6., 14.)]);
            line(&[(12., 4.), (17., 9.), (12., 14.)]);
            line(&[(10., 2.), (8., 16.)]);
        }
        Icon::ChevronRight => line(&[(6., 3.), (12., 9.), (6., 15.)]),
        Icon::ChevronDown => line(&[(3., 6.), (9., 12.), (15., 6.)]),
        Icon::Play => line(&[(5., 3.), (15., 9.), (5., 15.), (5., 3.)]),
        Icon::Pause => {
            line(&[(6., 3.), (6., 15.)]);
            line(&[(12., 3.), (12., 15.)]);
        }
        Icon::Previous => {
            line(&[(4., 3.), (4., 15.)]);
            line(&[(15., 3.), (6., 9.), (15., 15.), (15., 3.)]);
        }
        Icon::Next => {
            line(&[(14., 3.), (14., 15.)]);
            line(&[(3., 3.), (12., 9.), (3., 15.), (3., 3.)]);
        }
        Icon::Repeat => {
            line(&[(2., 9.), (2., 6.), (4., 4.), (15., 4.)]);
            line(&[(12., 1.), (15., 4.), (12., 7.)]);
            line(&[(16., 9.), (16., 12.), (14., 14.), (3., 14.)]);
            line(&[(6., 11.), (3., 14.), (6., 17.)]);
        }
        Icon::Sound => {
            line(&[
                (2., 7.),
                (5., 7.),
                (9., 3.),
                (9., 15.),
                (5., 11.),
                (2., 11.),
                (2., 7.),
            ]);
            line(&[(12., 6.), (13.5, 9.), (12., 12.)]);
            line(&[(14.5, 4.), (17., 9.), (14.5, 14.)]);
        }
        Icon::Expand => {
            line(&[(2., 6.), (2., 2.), (6., 2.)]);
            line(&[(12., 2.), (16., 2.), (16., 6.)]);
            line(&[(2., 12.), (2., 16.), (6., 16.)]);
            line(&[(12., 16.), (16., 16.), (16., 12.)]);
        }
        Icon::Shrink => {
            line(&[(6., 2.), (6., 6.), (2., 6.)]);
            line(&[(12., 2.), (12., 6.), (16., 6.)]);
            line(&[(6., 16.), (6., 12.), (2., 12.)]);
            line(&[(12., 16.), (12., 12.), (16., 12.)]);
        }
        Icon::Pen => {
            line(&[
                (3., 15.),
                (4., 11.),
                (12., 3.),
                (15., 6.),
                (7., 14.),
                (3., 15.),
            ]);
            line(&[(10., 5.), (13., 8.)]);
        }
        Icon::Marker => {
            line(&[
                (3., 13.),
                (7., 13.),
                (15., 5.),
                (12., 2.),
                (4., 10.),
                (3., 13.),
            ]);
            line(&[(2., 16.), (9., 16.)]);
        }
        Icon::Connector => {
            line(&[(2., 12.), (6., 12.), (6., 16.), (2., 16.), (2., 12.)]);
            line(&[(12., 2.), (16., 2.), (16., 6.), (12., 6.), (12., 2.)]);
            line(&[(6., 14.), (9., 14.), (9., 4.), (12., 4.)]);
        }
        Icon::Eraser => {
            line(&[
                (2., 11.),
                (10., 3.),
                (16., 9.),
                (10., 15.),
                (6., 15.),
                (2., 11.),
            ]);
            line(&[(6., 7.), (12., 13.)]);
            line(&[(10., 15.), (16., 15.)]);
        }
        Icon::Shapes => {
            line(&[(6., 11.), (2., 11.), (2., 2.), (11., 2.), (11., 6.)]);
            ui.painter()
                .circle_stroke(p(11.5, 11.5), 4.5 * scale, stroke);
        }
        Icon::Line => line(&[(3., 15.), (15., 3.)]),
        Icon::Rectangle => line(&[(2., 4.), (16., 4.), (16., 14.), (2., 14.), (2., 4.)]),
        Icon::Ellipse => {
            ui.painter().add(egui::Shape::ellipse_stroke(
                p(9., 9.),
                Vec2::new(7., 5.) * scale,
                stroke,
            ));
        }
        Icon::Arrow => {
            line(&[(3., 15.), (15., 3.), (15., 10.)]);
            line(&[(8., 3.), (15., 3.)]);
        }
        Icon::Locked => {
            line(&[
                (5., 8.),
                (5., 5.),
                (7., 3.),
                (11., 3.),
                (13., 5.),
                (13., 8.),
            ]);
            line(&[(3., 8.), (15., 8.), (15., 16.), (3., 16.), (3., 8.)]);
            line(&[(9., 11.), (9., 13.)]);
        }
        Icon::Comment => {
            line(&[
                (2., 3.),
                (16., 3.),
                (16., 13.),
                (8., 13.),
                (4., 16.),
                (4., 13.),
                (2., 13.),
                (2., 3.),
            ]);
            line(&[(5., 7.), (13., 7.)]);
            line(&[(5., 10.), (10., 10.)]);
        }
        Icon::Heading => {
            line(&[(4., 4.), (4., 14.)]);
            line(&[(4., 9.), (14., 9.)]);
            line(&[(14., 4.), (14., 14.)]);
        }
        Icon::NumberedList => {
            line(&[(3., 4.), (4., 3.), (4., 7.)]);
            line(&[
                (2., 11.),
                (4.5, 11.),
                (4.5, 12.),
                (2., 14.),
                (2., 15.),
                (5., 15.),
            ]);
            line(&[(8., 5.), (16., 5.)]);
            line(&[(8., 13.), (16., 13.)]);
        }
        Icon::Checklist => {
            line(&[(2., 5.), (4., 7.), (6.5, 3.)]);
            line(&[(8., 5.), (16., 5.)]);
            line(&[(2., 11.), (6., 11.), (6., 15.), (2., 15.), (2., 11.)]);
            line(&[(8., 13.), (16., 13.)]);
        }
        Icon::Bold | Icon::Italic | Icon::Underline | Icon::Strike | Icon::Highlight => {
            let (letter, family) = match icon {
                Icon::Bold => ("B", egui::FontFamily::Name("Noto Sans Bold".into())),
                Icon::Italic => ("I", egui::FontFamily::Name("Noto Sans Italic".into())),
                _ => ("T", egui::FontFamily::Proportional),
            };
            let glyph = |text: &str| {
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::new(14. * scale, family.clone()),
                    color,
                );
            };
            match icon {
                Icon::Underline => {
                    glyph("U");
                    line(&[(5., 14.5), (13., 14.5)]);
                }
                Icon::Strike => {
                    glyph("S");
                    line(&[(4., 9.), (14., 9.)]);
                }
                Icon::Highlight => {
                    ui.painter().rect_filled(
                        egui::Rect::from_center_size(
                            r.center(),
                            egui::vec2(13. * scale, 9. * scale),
                        ),
                        egui::CornerRadius::same((2. * scale) as u8),
                        color.gamma_multiply(0.28),
                    );
                    glyph("A");
                }
                _ => glyph(letter),
            }
        }
        Icon::Check => line(&[(3., 9.5), (7.5, 14.), (15., 4.5)]),
        Icon::OpenExternal => {
            // A frame open at its top-right corner, with an arrow leaving through it.
            line(&[(8., 3.), (3., 3.), (3., 15.), (15., 15.), (15., 10.)]);
            line(&[(8.5, 9.5), (15.5, 2.5)]);
            line(&[(10.5, 2.5), (15.5, 2.5), (15.5, 7.5)]);
        }
        Icon::Layers => {
            line(&[(2., 6.), (9., 2.5), (16., 6.), (9., 9.5), (2., 6.)]);
            line(&[(2., 9.5), (9., 13.), (16., 9.5)]);
            line(&[(2., 13.), (9., 16.5), (16., 13.)]);
        }
        Icon::Diamond => line(&[(9., 2.), (16., 9.), (9., 16.), (2., 9.), (9., 2.)]),
        Icon::Dot => {
            ui.painter().circle_filled(r.center(), 5. * scale, color);
        }
        Icon::Star => line(&[
            (9., 1.5),
            (11.2, 6.5),
            (16.5, 7.),
            (12.5, 10.5),
            (13.7, 16.),
            (9., 13.2),
            (4.3, 16.),
            (5.5, 10.5),
            (1.5, 7.),
            (6.8, 6.5),
            (9., 1.5),
        ]),
        Icon::Home => {
            line(&[
                (2., 8.),
                (9., 2.),
                (16., 8.),
                (16., 16.),
                (2., 16.),
                (2., 8.),
            ]);
            line(&[(7., 16.), (7., 10.), (11., 10.), (11., 16.)]);
        }
        Icon::Select | Icon::Pointer => {
            line(&[(3., 2.), (15., 8.), (10., 10.), (8., 16.), (3., 2.)])
        }
        Icon::Compass => {
            ui.painter().circle_stroke(p(9., 9.), 8. * scale, stroke);
            line(&[(12., 5.), (10., 11.), (6., 13.), (8., 7.), (12., 5.)]);
        }
        Icon::Pan => {
            line(&[
                (3., 10.),
                (3., 8.),
                (6., 10.),
                (6., 3.),
                (8., 3.),
                (8., 9.),
                (8., 2.),
                (10., 2.),
                (10., 9.),
                (10., 3.),
                (12., 3.),
                (12., 10.),
                (12., 5.),
                (14., 5.),
                (14., 12.),
                (11., 16.),
                (7., 16.),
                (3., 10.),
            ]);
        }
        Icon::Paste => {
            ui.painter().rect_stroke(
                Rect::from_min_max(p(4., 4.), p(15., 16.)),
                crate::tokens(ui.ctx()).radius_placeholder as f32,
                stroke,
                egui::StrokeKind::Inside,
            );
            ui.painter().rect_filled(
                Rect::from_min_max(p(7., 2.), p(12., 5.)),
                crate::tokens(ui.ctx()).radius_icon as f32,
                color,
            );
        }
        Icon::Folder => line(&[
            (2., 5.),
            (7., 5.),
            (9., 7.),
            (16., 7.),
            (16., 15.),
            (2., 15.),
            (2., 5.),
        ]),
        Icon::Save => {
            line(&[
                (3., 2.),
                (13., 2.),
                (16., 5.),
                (16., 16.),
                (3., 16.),
                (3., 2.),
            ]);
            line(&[(6., 2.), (6., 7.), (12., 7.), (12., 2.)]);
            line(&[(6., 16.), (6., 11.), (13., 11.), (13., 16.)]);
        }
        Icon::Undo => {
            line(&[(6., 3.), (2., 7.), (6., 11.)]);
            line(&[(2., 7.), (10., 7.), (14., 9.), (15., 14.)]);
        }
        Icon::Redo => {
            line(&[(12., 3.), (16., 7.), (12., 11.)]);
            line(&[(16., 7.), (8., 7.), (4., 9.), (3., 14.)]);
        }
        Icon::Fit => {
            for (x, y, sx, sy) in [
                (2., 2., 1., 1.),
                (16., 2., -1., 1.),
                (2., 16., 1., -1.),
                (16., 16., -1., -1.),
            ] {
                line(&[(x + 4. * sx, y), (x, y), (x, y + 4. * sy)]);
            }
        }
        Icon::FrameLeft | Icon::FrameRight | Icon::FrameTop | Icon::FrameBottom => {
            let point = |(x, y)| match icon {
                Icon::FrameRight => (18. - x, y),
                Icon::FrameTop => (y, x),
                Icon::FrameBottom => (y, 18. - x),
                _ => (x, y),
            };
            line(&[(2., 3.), (2., 15.)].map(point));
            line(&[(10., 5.), (6., 9.), (10., 13.)].map(point));
            line(&[(6., 9.), (16., 9.)].map(point));
        }
        Icon::Pin => {
            line(&[
                (6., 2.),
                (13., 2.),
                (12., 7.),
                (15., 10.),
                (4., 10.),
                (7., 7.),
                (6., 2.),
            ]);
            line(&[(9., 10.), (9., 17.)]);
        }
        Icon::Overlay => {
            line(&[(9., 2.), (17., 7.), (9., 12.), (1., 7.), (9., 2.)]);
            line(&[(2., 11.), (9., 15.), (16., 11.)]);
        }
        Icon::Plus => {
            line(&[(9., 3.), (9., 15.)]);
            line(&[(3., 9.), (15., 9.)]);
        }
        Icon::Close => {
            line(&[(4., 4.), (14., 14.)]);
            line(&[(14., 4.), (4., 14.)]);
        }
        Icon::Grid => {
            for x in [2., 10.] {
                for y in [2., 10.] {
                    ui.painter().rect_stroke(
                        Rect::from_min_size(p(x, y), Vec2::splat(5. * scale)),
                        crate::tokens(ui.ctx()).radius_none as f32,
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
        Icon::ArrangeHorizontal
        | Icon::ArrangeVertical
        | Icon::ArrangeGrid
        | Icon::ArrangeOptimal => {
            let boxes: &[[f32; 4]] = match icon {
                Icon::ArrangeHorizontal => {
                    &[[1., 5., 4., 9.], [7., 3., 4., 11.], [13., 7., 4., 7.]]
                }
                Icon::ArrangeVertical => &[[3., 1., 11., 4.], [5., 7., 9., 4.], [1., 13., 13., 4.]],
                Icon::ArrangeGrid => &[[1., 1., 7., 16.], [10., 1., 7., 7.], [10., 10., 7., 7.]],
                _ => &[[2., 2., 8., 14.], [10., 2., 6., 8.], [10., 10., 6., 6.]],
            };
            for &[x, y, w, h] in boxes {
                ui.painter().rect_stroke(
                    Rect::from_min_size(p(x, y), Vec2::new(w, h) * scale),
                    crate::tokens(ui.ctx()).radius_none as f32,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        Icon::List => {
            for y in [4., 9., 14.] {
                line(&[(3., y), (15., y)]);
            }
        }
        Icon::Search => {
            ui.painter().circle_stroke(p(7., 7.), 5. * scale, stroke);
            line(&[(11., 11.), (16., 16.)]);
        }
        Icon::Clock => {
            ui.painter().circle_stroke(p(9., 9.), 7. * scale, stroke);
            line(&[(9., 4.), (9., 9.), (13., 11.)]);
        }
        Icon::Image => {
            ui.painter().rect_stroke(
                r,
                crate::tokens(ui.ctx()).radius_placeholder as f32,
                stroke,
                egui::StrokeKind::Inside,
            );
            ui.painter().circle_stroke(p(5., 5.), 2. * scale, stroke);
            line(&[(1., 16.), (10., 8.), (17., 14.)]);
        }
        Icon::Minus => line(&[(4., 9.), (14., 9.)]),
        Icon::Maximize => {
            ui.painter().rect_stroke(
                Rect::from_min_max(p(3., 3.), p(15., 15.)),
                crate::tokens(ui.ctx()).radius_icon as f32,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Icon::Restore => {
            let radius = crate::tokens(ui.ctx()).radius_icon as f32;
            ui.painter().rect_stroke(
                Rect::from_min_max(p(3., 6.), p(12., 15.)),
                radius,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(&[(6., 6.), (6., 3.), (15., 3.), (15., 12.), (12., 12.)]);
        }
        Icon::Grip => {
            for x in [7., 11.] {
                for y in [5., 9., 13.] {
                    ui.painter().circle_filled(p(x, y), 1.2 * scale, color);
                }
            }
        }
        Icon::More => {
            for x in [4., 9., 14.] {
                ui.painter().circle_filled(p(x, 9.), 1.5 * scale, color);
            }
        }
    }
}
/// Icon buttons retain native egui focus, tooltips and accessibility labels.
pub fn button(ui: &mut Ui, icon: Icon, label: &str, selected: bool) -> Response {
    enabled_button(ui, icon, label, selected, true)
}
/// Uses native disabled-button layout so wrapped surfaces measure the button itself.
pub fn enabled_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    selected: bool,
    enabled: bool,
) -> Response {
    button_with_ink(ui, icon, label, selected, enabled, enabled)
}

/// Keeps the icon legible while a brief input block makes the button unavailable.
pub fn button_with_ink(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    selected: bool,
    enabled: bool,
    bright: bool,
) -> Response {
    let tokens = crate::tokens(ui.ctx());
    button_with_colors(ui, icon, label, selected, enabled, bright, tokens)
}

/// Keeps controls legible over pictures regardless of the window theme.
pub fn theater_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    selected: bool,
    enabled: bool,
) -> Response {
    let theme = crate::tokens(ui.ctx());
    let mut tokens = crate::Tokens::DARK;
    tokens.text = theme.on_theater;
    tokens.accent_text = theme.on_theater;
    button_with_colors(ui, icon, label, selected, enabled, enabled, tokens)
}

fn button_with_colors(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    selected: bool,
    enabled: bool,
    bright: bool,
    tokens: crate::Tokens,
) -> Response {
    // Ghost buttons: no idle fill, so bars of icons read as one calm surface; hover
    // and the selected state paint a soft background instead of an outline.
    let response = ui.add_enabled(
        enabled,
        egui::Button::new("").frame(false).min_size(Vec2::splat(
            if ui.ctx().content_rect().width() < 600. {
                44.
            } else {
                36.
            },
        )),
    );
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        if enabled {
            response.hovered()
        } else {
            bright && response.contains_pointer()
        },
        ui.style().animation_time,
    );
    let pressed = response.is_pointer_button_down_on();
    let radius = tokens.radius_m as f32;
    let area = response.rect.shrink(2.);
    if selected {
        ui.painter()
            .rect_filled(area, radius, tokens.accent.gamma_multiply(0.22));
    }
    if hover > 0. {
        let fill = if pressed {
            tokens.selection
        } else {
            tokens.hover
        };
        ui.painter().rect_filled(
            area,
            radius,
            fill.gamma_multiply(hover * if selected { 0.5 } else { 1. }),
        );
    }
    let color = if !bright {
        tokens.text_muted.gamma_multiply(0.6)
    } else if selected {
        tokens.accent_text
    } else if hover > 0. {
        tokens.text
    } else {
        tokens.text.gamma_multiply(0.85)
    };
    paint(ui, response.rect, icon, color);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), label));
    response.on_hover_text(label)
}

/// A full-width choice in a dialog list: icon, label and one muted line saying what
/// it does. Disabled rows stay in place, dimmed, so the list never reflows.
pub fn option_row(ui: &mut Ui, icon: Icon, label: &str, detail: &str, enabled: bool) -> Response {
    let tokens = crate::tokens(ui.ctx());
    let pad = f32::from(tokens.space_s);
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let height = pad * 2. + ui.fonts_mut(|f| f.row_height(&body) + f.row_height(&small));
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        enabled && response.hovered(),
        ui.style().animation_time,
    );
    let painter = ui.painter();
    let dim = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
    painter.rect(
        rect,
        tokens.radius_m,
        tokens.surface.lerp_to_gamma(tokens.surface_raised, hover),
        Stroke::new(1., tokens.border.lerp_to_gamma(tokens.accent, hover)),
        egui::StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + pad + 11., rect.center().y),
        Vec2::splat(22.),
    );
    paint(
        ui,
        icon_rect,
        icon,
        dim(if hover > 0.5 {
            tokens.accent_text
        } else {
            tokens.text
        }),
    );
    let left = icon_rect.right() + pad;
    let top = rect.top() + pad;
    painter.text(
        egui::pos2(left, top),
        egui::Align2::LEFT_TOP,
        label,
        body.clone(),
        dim(tokens.text),
    );
    painter.text(
        egui::pos2(left, rect.bottom() - pad),
        egui::Align2::LEFT_BOTTOM,
        detail,
        small,
        dim(tokens.text_muted),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}
/// A muted, small heading above a group of controls in a dialog.
pub fn dialog_section(ui: &mut Ui, label: &str) {
    let tokens = crate::tokens(ui.ctx());
    ui.label(
        egui::RichText::new(label)
            .small()
            .strong()
            .color(tokens.text_muted),
    );
}
/// A square choice: icon above its label, all tiles of a row the same size.
pub fn tile(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let tokens = crate::tokens(ui.ctx());
    let size = Vec2::new(tokens.space_xl as f32 * 3.6, tokens.space_xl as f32 * 3.);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered(),
        ui.style().animation_time,
    );
    ui.painter().rect(
        rect,
        tokens.radius_m,
        tokens.surface_raised,
        Stroke::new(1., tokens.border.lerp_to_gamma(tokens.accent, hover)),
        egui::StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(rect.center() - Vec2::new(0., 10.), Vec2::splat(22.));
    paint(
        ui,
        icon_rect,
        icon,
        if hover > 0.5 {
            tokens.accent_text
        } else {
            tokens.text
        },
    );
    ui.painter().text(
        rect.center() + Vec2::new(0., 16.),
        egui::Align2::CENTER_CENTER,
        label,
        egui::TextStyle::Button.resolve(ui.style()),
        tokens.text,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
}
/// Dialog titles: one step above body text, not the page heading.
pub fn dialog_title(ui: &mut Ui, title: &str) {
    ui.label(egui::RichText::new(title).size(17.).strong());
}
/// A submenu entry with the house chevron instead of egui's arrow glyph, which the
/// bundled font does not have.
pub fn submenu(ui: &mut Ui, label: &str, add_contents: impl FnOnce(&mut Ui)) -> Response {
    const ICON: f32 = 16.;
    let button = egui::Button::new(label).right_text(egui::Atom::custom(
        egui::IdSalt::new("submenu_arrow"),
        Vec2::splat(ICON),
    ));
    let (response, _) =
        egui::containers::menu::SubMenuButton::from_button(button).ui(ui, add_contents);
    let size = ICON - 4.;
    let rect = Rect::from_center_size(
        egui::pos2(
            response.rect.right() - ui.spacing().button_padding.x - size / 2.,
            response.rect.center().y,
        ),
        Vec2::splat(size),
    );
    paint(ui, rect, Icon::ChevronRight, ui.visuals().text_color());
    response
}
/// A round color sample to click; a ring marks the chosen one.
pub fn swatch(ui: &mut Ui, [r, g, b]: [u8; 3], chosen: bool) -> Response {
    let tokens = crate::tokens(ui.ctx());
    let side = ui.spacing().interact_size.y;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::click());
    let radius = side / 2. - f32::from(tokens.space_xs) / 2.;
    ui.painter()
        .circle_filled(rect.center(), radius, egui::Color32::from_rgb(r, g, b));
    if chosen || response.hovered() {
        ui.painter().circle_stroke(
            rect.center(),
            radius + 1.5,
            egui::Stroke::new(if chosen { 2. } else { 1. }, tokens.text),
        );
    }
    response
}
/// The one filled button of a dialog: what Enter does. Filled in the text color
/// rather than the accent: a user's accent may be red, which reads as danger on a
/// safe choice such as Save.
pub fn primary_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let tokens = crate::tokens(ui.ctx());
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(label).color(tokens.surface).strong())
            .fill(tokens.text)
            .min_size(Vec2::new(
                0.,
                ui.spacing().interact_size.y + tokens.space_xs as f32,
            )),
    )
}
/// A dialog button that loses work, kept apart from the safe choices.
pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    let tokens = crate::tokens(ui.ctx());
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(tokens.danger)).min_size(Vec2::new(
            0.,
            ui.spacing().interact_size.y + tokens.space_xs as f32,
        )),
    )
}
/// A plain dialog button the same height as [`primary_button`].
pub fn dialog_button(ui: &mut Ui, label: &str) -> Response {
    let tokens = crate::tokens(ui.ctx());
    ui.add(egui::Button::new(label).min_size(Vec2::new(
        0.,
        ui.spacing().interact_size.y + tokens.space_xs as f32,
    )))
}
/// A reserved vector slot keeps labels, focus and touch targets in the native button layout.
pub fn labeled_button(ui: &mut Ui, icon: Icon, label: &str, selected: bool) -> Response {
    let id = egui::IdSalt::new("icon");
    let result = egui::Button::new((egui::Atom::custom(id, Vec2::splat(18.)), label))
        .selected(selected)
        .atom_ui(ui);
    if let Some(rect) = result.rect(id) {
        paint(ui, rect, icon, ui.visuals().text_color());
    }
    result.response
}

/// Full-width section selector with an icon and a stable label position.
pub fn navigation_row(ui: &mut Ui, icon: Icon, label: &str, selected: bool) -> Response {
    let id = egui::IdSalt::new("section_icon");
    let tokens = crate::tokens(ui.ctx());
    let icon_side = f32::from(tokens.space_l);
    let glyph = egui::Atom::custom(id, Vec2::new(f32::from(tokens.space_xl), icon_side));
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.y = f32::from(tokens.space_xs);
        ui.spacing_mut().interact_size.y = f32::from(tokens.space_section);
        let row = egui::Button::selectable(selected, (glyph, label))
            .min_size(egui::vec2(
                ui.available_width(),
                f32::from(tokens.space_section),
            ))
            .wrap()
            .atom_ui(ui);
        if let Some(slot) = row.rect(id) {
            let rect = Rect::from_min_size(slot.min, Vec2::splat(icon_side));
            paint(ui, rect, icon, ui.visuals().text_color());
        }
        row.response.on_hover_text(label)
    })
    .inner
}

/// A preference switch with a full-height target and a compact track.
pub fn switch(ui: &mut Ui, value: &mut bool) -> Response {
    let tokens = crate::tokens(ui.ctx());
    let height = f32::from(tokens.space_content);
    let width = f32::from(tokens.space_l) + height;
    let (rect, mut response) = ui.allocate_exact_size(
        Vec2::new(width, ui.spacing().interact_size.y),
        egui::Sense::click(),
    );
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::accesskit::Role::Switch, ui.is_enabled(), *value, "")
    });
    let track = Rect::from_center_size(rect.center(), Vec2::new(width, height));
    let fill = if *value {
        tokens.accent
    } else {
        tokens.surface_raised
    };
    let border = if response.has_focus() || response.hovered() {
        tokens.accent_text
    } else {
        tokens.border
    };
    ui.painter().rect(
        track,
        tokens.radius_badge,
        fill,
        egui::Stroke::new(1., border),
        egui::StrokeKind::Inside,
    );
    let x = if *value {
        track.right() - height / 2.
    } else {
        track.left() + height / 2.
    };
    ui.painter().circle_filled(
        egui::pos2(x, track.center().y),
        height / 2. - f32::from(tokens.space_tight),
        if *value {
            tokens.on_accent
        } else {
            tokens.text_muted
        },
    );
    response
}
