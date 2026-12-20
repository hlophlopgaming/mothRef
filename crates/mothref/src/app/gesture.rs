// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pointer does on the canvas: the active [`Tool`] decides what a press
//! starts, and the [`Gesture`] is the one thing a press is doing until release.
//!
//! A gesture is a single value, so the canvas can never be panning and moving
//! items at once, and each variant carries the pointer that owns it. New tools
//! (freehand, shapes, eraser) add a tool and, where a press does something new,
//! a gesture variant, instead of more flags beside the old ones.
use moth_platform::input::Kind;
use moth_scene::{MAX_STROKE_POINTS, Rect, Stroke, StrokeStyle, Uuid};

/// What a primary press on the canvas does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tool {
    /// Select, move and resize items; drag on empty canvas draws a selection.
    #[default]
    Select,
    /// The next click on an image reports the color under it.
    PickColor,
    /// The next click on an image reports its coordinates and details.
    PickInfo,
    /// Draws a vector annotation without changing the image.
    Draw(StrokeStyle),
    /// Draws an arrow between the frames under the press and release.
    Connect,
    /// Removes entire vector annotations without touching other items.
    Erase,
}
impl Tool {
    /// Tools that use the pointer to edit annotations instead of selecting items.
    pub(super) fn annotates(self) -> bool {
        matches!(self, Self::Draw(_) | Self::Connect | Self::Erase)
    }

    /// The brush whose size and ink the toolbar can adjust.
    pub(super) fn annotation_style(self) -> Option<StrokeStyle> {
        match self {
            Self::Draw(style) => Some(style),
            Self::Connect => Some(StrokeStyle::Arrow),
            _ => None,
        }
    }

    /// One-shot tools fall back to selection after their click.
    pub(super) fn picks(self) -> bool {
        matches!(self, Tool::PickColor | Tool::PickInfo)
    }
}

/// One press on the canvas, owned by the pointer that started it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Press {
    pub(super) owner: (Kind, u64),
    /// Screen point of the press; re-projected from `anchor` when the camera moves.
    pub(super) start: [f32; 2],
    pub(super) last: [f32; 2],
    /// World point of the press, so zooming mid-drag keeps the drag glued to the board.
    pub(super) anchor: [f32; 2],
}

/// Radius of the eraser's visible and hittable tip in screen points.
pub(super) const ERASER_RADIUS: f32 = 6.;

// Each rounded corner contributes at most three stored points.
const MAX_FREEHAND_SAMPLES: usize = (MAX_STROKE_POINTS - 2) / 3 + 2;

pub(super) struct Drawing {
    pub owner: (Kind, u64),
    pub style: StrokeStyle,
    pub from: Option<Uuid>,
    pub width: f32,
    pub color: [u8; 3],
    pub points: Vec<[f32; 2]>,
    pub spacing: f32,
    pub tip: [f32; 2],
}

impl Drawing {
    pub fn sample(&mut self, point: [f32; 2], final_point: bool, shift: bool) {
        self.tip = point;
        if !self.style.freehand() {
            if shift
                && self.from.is_none()
                && let Some(&[x, y]) = self.points.first()
            {
                let [dx, dy] = [point[0] - x, point[1] - y];
                let side = dx.abs().max(dy.abs());
                // tan(22.5°) separates the nearest axis from the diagonal.
                let threshold = side * (std::f32::consts::SQRT_2 - 1.);
                self.tip = if matches!(self.style, StrokeStyle::Rectangle | StrokeStyle::Ellipse) {
                    [x + side.copysign(dx), y + side.copysign(dy)]
                } else if dy.abs() < threshold {
                    [point[0], y]
                } else if dx.abs() < threshold {
                    [x, point[1]]
                } else {
                    let offset = dx.hypot(dy) * std::f32::consts::FRAC_1_SQRT_2;
                    [x + offset.copysign(dx), y + offset.copysign(dy)]
                };
            }
            return;
        }
        let Some(last) = self.points.last().copied() else {
            return;
        };
        let distance = (point[0] - last[0]).hypot(point[1] - last[1]);
        if distance == 0. || (!final_point && distance < self.spacing) {
            return;
        }
        if self.points.len() == MAX_FREEHAND_SAMPLES {
            // Keep the whole gesture even when a high-rate pen exceeds the budget.
            let mut i = 0;
            self.points.retain(|_| {
                let keep = i % 2 == 0;
                i += 1;
                keep
            });
            self.spacing *= 2.;
        }
        self.points.push(point);
    }

    pub fn item(&self, board: &super::Document, preview: bool) -> Option<moth_scene::Item> {
        let top = board
            .intake
            .pending_ink
            .back()
            .map(|item| &item.z)
            .or_else(|| board.scene.top());
        if let Some(from) = self.from {
            let arrow = board.scene.get(from).and_then(|item| {
                let to = connector_target(board, self.tip, Some(from))?;
                Stroke::connector(item, to, self.width, self.color, top)
            });
            if arrow.is_some() || !preview {
                return arrow;
            }
        }
        let start = *self.points.first()?;
        if !self.style.freehand() {
            return Stroke::item(
                vec![start, self.tip],
                self.style,
                self.width,
                self.color,
                top,
            );
        }
        let path = self.freehand_path();
        if path.len() == 1 {
            Stroke::dot(start, self.style, self.width, self.color, top)
        } else {
            Stroke::item(path, self.style, self.width, self.color, top)
        }
    }

    /// Paint and commit the same curve. The live tip follows every motion event,
    /// even when the movement is too small to keep as a permanent sample.
    pub(super) fn freehand_path(&self) -> Vec<[f32; 2]> {
        let mut points = self.points.clone();
        if points.last() != Some(&self.tip) {
            if points.len() == MAX_FREEHAND_SAMPLES {
                points.pop();
            }
            points.push(self.tip);
        }
        smooth_freehand(points)
    }
}

/// Soften gentle changes in direction while retaining deliberate corners and exact endpoints.
fn smooth_freehand(points: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    if points.len() < 3 {
        return points;
    }
    let mut path = Vec::with_capacity((points.len() - 2) * 3 + 2);
    path.push(points[0]);
    for triple in points.windows(3) {
        let [a, b, c] = [triple[0], triple[1], triple[2]];
        let incoming = [b[0] - a[0], b[1] - a[1]];
        let outgoing = [c[0] - b[0], c[1] - b[1]];
        let dot = incoming[0] * outgoing[0] + incoming[1] * outgoing[1];
        let lengths = incoming[0].hypot(incoming[1]) * outgoing[0].hypot(outgoing[1]);
        if dot > lengths * 0.6 {
            // Trim only a quarter of each adjacent segment so two neighboring
            // corners never overlap. The original turn is the quadratic control.
            let start = [b[0] - incoming[0] * 0.25, b[1] - incoming[1] * 0.25];
            let end = [b[0] + outgoing[0] * 0.25, b[1] + outgoing[1] * 0.25];
            path.extend([
                start,
                [
                    b[0] * 0.5 + (start[0] + end[0]) * 0.25,
                    b[1] * 0.5 + (start[1] + end[1]) * 0.25,
                ],
                end,
            ]);
        } else {
            path.push(b);
        }
    }
    path.push(points[points.len() - 1]);
    path
}

/// Picks an eligible canvas item from the actual (possibly rotated) frame.
pub(super) fn connector_target(
    board: &super::Document,
    point: [f32; 2],
    exclude: Option<Uuid>,
) -> Option<&moth_scene::Item> {
    let radius = 3. / board.view.camera.zoom;
    board
        .scene
        .query(Rect {
            x: point[0] - radius,
            y: point[1] - radius,
            width: radius * 2.,
            height: radius * 2.,
        })
        .into_iter()
        .rev()
        .find(|item| {
            Some(item.id) != exclude
                && item.connector_frame().is_some()
                && board.presented(item)
                && item.hits(point, 0.)
        })
}

pub(super) struct Erasing {
    pub owner: (Kind, u64),
    pub last: [f32; 2],
    pub strokes: std::collections::BTreeSet<Uuid>,
}

impl Erasing {
    pub(super) fn sample(&mut self, board: &super::Document, position: [f32; 2]) {
        let camera = board.view.camera;
        let delta = [position[0] - self.last[0], position[1] - self.last[1]];
        let steps = (delta[0].hypot(delta[1]) / 4.).ceil().clamp(1., 512.) as u32;
        let radius = ERASER_RADIUS / camera.zoom;
        for index in 1..=steps {
            let t = index as f32 / steps as f32;
            let screen = [self.last[0] + t * delta[0], self.last[1] + t * delta[1]];
            if !board
                .view
                .viewport
                .contains(egui::pos2(screen[0], screen[1]))
            {
                continue;
            }
            let point = camera.world(screen);
            let region = Rect {
                x: point[0] - radius,
                y: point[1] - radius,
                width: 2. * radius,
                height: 2. * radius,
            };
            self.strokes
                .extend(board.scene.query(region).into_iter().filter_map(|item| {
                    (item.stroke().is_some()
                        && board.presented(item)
                        && {
                            let target =
                                super::selection::target(&board.scene, board.entered, item.id);
                            target == item.id
                                || (item.parent == Some(target)
                                    && board
                                        .scene
                                        .get(target)
                                        .is_some_and(|group| group.is_drawing_layer()))
                        }
                        && item.hits(point, radius))
                    .then_some(item.id)
                }));
        }
        self.last = position;
    }
}

#[derive(Default)]
pub(super) enum Gesture {
    #[default]
    Idle,
    /// An annotation being drawn by a single pointer.
    Draw(Drawing),
    /// Strokes touched by the eraser, committed together on release.
    Erase(Erasing),
    /// The camera follows the pointer.
    Pan(Press),
    /// A selection rectangle from the press point.
    Marquee(Press),
    /// The selection follows the pointer; `grabbed` is the item under the press.
    Move {
        press: Press,
        grabbed: (Uuid, Rect),
        /// Drops copies and leaves the originals in place.
        duplicate: bool,
    },
    /// Handles of the selection frame scale or crop the selection.
    Resize {
        owner: (Kind, u64),
        resize: super::resize::Resize,
    },
    /// Vertical drag zooms around the press point.
    ZoomDrag {
        owner: (Kind, u64),
        anchor: [f32; 2],
        last: f32,
    },
}
impl Gesture {
    /// The pointer that owns the gesture; presses of other pointers are ignored.
    pub(super) fn owner(&self) -> Option<(Kind, u64)> {
        match self {
            Gesture::Idle => None,
            Gesture::Draw(drawing) => Some(drawing.owner),
            Gesture::Erase(erase) => Some(erase.owner),
            Gesture::Pan(press) | Gesture::Marquee(press) | Gesture::Move { press, .. } => {
                Some(press.owner)
            }
            Gesture::Resize { owner, .. } | Gesture::ZoomDrag { owner, .. } => Some(*owner),
        }
    }
    pub(super) fn press(&self) -> Option<&Press> {
        match self {
            Gesture::Pan(press) | Gesture::Marquee(press) | Gesture::Move { press, .. } => {
                Some(press)
            }
            _ => None,
        }
    }
    pub(super) fn press_mut(&mut self) -> Option<&mut Press> {
        match self {
            Gesture::Pan(press) | Gesture::Marquee(press) | Gesture::Move { press, .. } => {
                Some(press)
            }
            _ => None,
        }
    }
    /// `(start, last, pan)` of a press-and-drag, the shape the canvas and drag
    /// previews draw from.
    pub(super) fn drag(&self) -> Option<([f32; 2], [f32; 2], bool)> {
        self.press()
            .map(|press| (press.start, press.last, matches!(self, Gesture::Pan(_))))
    }
    pub(super) fn grabbed(&self) -> Option<(Uuid, Rect)> {
        match self {
            Gesture::Move { grabbed, .. } => Some(*grabbed),
            _ => None,
        }
    }
    pub(super) fn duplicate(&self) -> bool {
        matches!(
            self,
            Gesture::Move {
                duplicate: true,
                ..
            }
        )
    }
    pub(super) fn resize(&self) -> Option<&super::resize::Resize> {
        match self {
            Gesture::Resize { resize, .. } => Some(resize),
            _ => None,
        }
    }
}

/// What a finished gesture leaves on screen until the journal catches up.
#[derive(Default)]
pub(super) struct Settling {
    /// A released resize whose previews stay until its commands are acknowledged.
    pub(super) resize: Option<super::resize::Resize>,
    /// The last item press dropped copies; their originals keep a plain outline
    /// while the copies land.
    pub(super) copies: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freehand_preview_tracks_subsample_motion_before_release() {
        let start = [20., 30.];
        let mut drawing = Drawing {
            owner: (Kind::Mouse, 0),
            style: StrokeStyle::Pen,
            from: None,
            width: 4.,
            color: [30, 80, 140],
            points: vec![start],
            spacing: 1.5,
            tip: start,
        };
        let tip = [20.5, 30.];
        drawing.sample(tip, false, false);
        assert_eq!(drawing.points, vec![start]);
        let live = drawing.freehand_path();
        assert_eq!(live, vec![start, tip]);
        drawing.sample(tip, true, false);
        assert_eq!(drawing.freehand_path(), live);
    }

    #[test]
    fn shape_drag_uses_only_the_current_tip_and_shift_constraint() {
        let mut drawing = Drawing {
            owner: (Kind::Mouse, 0),
            style: StrokeStyle::Rectangle,
            from: None,
            width: 4.,
            color: [0; 3],
            points: vec![[10., 10.]],
            spacing: 1.,
            tip: [10., 10.],
        };
        for style in [StrokeStyle::Rectangle, StrokeStyle::Ellipse] {
            drawing.style = style;
            drawing.sample([-30., 20.], false, true);
            assert_eq!(drawing.tip, [-30., 50.]);
            drawing.sample([-30., 20.], true, false);
            assert_eq!(drawing.tip, [-30., 20.]);
        }
        drawing.style = StrokeStyle::Line;
        drawing.sample([11., -10.], false, true);
        assert_eq!(drawing.tip, [10., -10.]);
        drawing.sample([30., 12.], false, true);
        assert_eq!(drawing.tip, [30., 10.]);
        drawing.sample([30., 25.], true, true);
        assert_eq!(drawing.tip[0], drawing.tip[1]);
        assert_eq!(drawing.points, [[10., 10.]]);
    }

    #[test]
    fn freehand_softens_bends_without_rounding_a_sharp_corner() {
        let path = vec![[0., 0.], [8., 1.], [16., 0.], [16., 8.]];
        let smooth = smooth_freehand(path.clone());
        assert_eq!(smooth.first(), path.first());
        assert_eq!(smooth.last(), path.last());
        assert!(smooth.contains(&path[2]));
        assert!(!smooth.contains(&path[1]));
        let samples = (0..MAX_FREEHAND_SAMPLES).map(|i| [i as f32, 0.]).collect();
        assert!(smooth_freehand(samples).len() <= MAX_STROKE_POINTS);
    }

    fn press() -> Press {
        Press {
            owner: (Kind::Mouse, 0),
            start: [1., 2.],
            last: [3., 4.],
            anchor: [0., 0.],
        }
    }
    #[test]
    fn views_follow_the_variant() {
        assert_eq!(Gesture::Idle.drag(), None);
        assert_eq!(
            Gesture::Pan(press()).drag(),
            Some(([1., 2.], [3., 4.], true))
        );
        assert_eq!(
            Gesture::Marquee(press()).drag(),
            Some(([1., 2.], [3., 4.], false))
        );
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 1.,
        };
        let moving = Gesture::Move {
            press: press(),
            grabbed: (Uuid::nil(), rect),
            duplicate: true,
        };
        assert_eq!(moving.drag(), Some(([1., 2.], [3., 4.], false)));
        assert_eq!(moving.grabbed(), Some((Uuid::nil(), rect)));
        assert!(moving.duplicate());
        assert_eq!(moving.owner(), Some((Kind::Mouse, 0)));
        let zoom = Gesture::ZoomDrag {
            owner: (Kind::Pen, 7),
            anchor: [0., 0.],
            last: 0.,
        };
        assert_eq!(zoom.drag(), None);
        assert_eq!(zoom.owner(), Some((Kind::Pen, 7)));
        assert!(Tool::PickColor.picks() && !Tool::Select.picks());
    }
}
