// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Content, FractionalIndex, Item, Rect, Uuid};

/// Bound both pointer capture and the encoded size of one annotation.
pub const MAX_STROKE_POINTS: usize = 2048;

/// How a drawing gesture produces an annotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeStyle {
    /// An opaque freehand line.
    Pen,
    /// A broad, translucent freehand line.
    Marker,
    /// A straight shaft with an open head.
    Arrow,
    /// Straight segment between two endpoints.
    Line,
    /// Outline between opposite corners.
    Rectangle,
    /// Outline inscribed in the dragged bounds.
    Ellipse,
}

impl StrokeStyle {
    /// Only freehand gestures accumulate samples between press and release.
    pub fn freehand(self) -> bool {
        matches!(self, Self::Pen | Self::Marker)
    }

    /// Default width in screen points for the GUI, or board units for native operations.
    pub fn width(self) -> f32 {
        match self {
            Self::Pen | Self::Arrow | Self::Line | Self::Rectangle | Self::Ellipse => 4.,
            Self::Marker => 18.,
        }
    }

    /// The marker lets the reference show through the ink.
    pub fn opacity(self) -> f32 {
        if self == Self::Marker { 0.35 } else { 1. }
    }
}

/// Endpoints of an arrow attached to two items. Missing items use the original
/// edge points, allowing a deleted target to reconnect when restored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowAttachment {
    /// Source and destination item IDs.
    pub targets: [Uuid; 2],
    /// Board-space edge positions at creation.
    pub fallback: [[f32; 2]; 2],
    /// Stroke width in board units, independent of the distance between targets.
    pub width: f32,
}

impl ArrowAttachment {
    /// Reject malformed records before adding their targets to the scene index.
    pub fn valid(self) -> bool {
        self.targets.iter().all(|id| id.get_version_num() == 7)
            && self.targets[0] != self.targets[1]
            && self.width > 0.
            && self.width <= 1e9
            && self
                .fallback
                .iter()
                .flatten()
                .all(|v| v.is_finite() && v.abs() <= 1e9)
    }
}

/// A stored connector and its derived stroke. Keeping this separate leaves
/// ordinary annotations and other items at their existing size.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectedStroke {
    /// Path within the current connector frame.
    pub stroke: Stroke,
    /// Stable endpoint references and fallback positions.
    pub attachment: ArrowAttachment,
}

impl ConnectedStroke {
    /// Reprojects attached geometry using current or preview endpoint frames.
    pub fn resolved(&self, frame: impl Fn(Uuid) -> Option<(Rect, f32)>) -> Option<(Rect, Stroke)> {
        let points = edge_points(self.attachment.targets.map(frame), self.attachment.fallback);
        self.geometry(points)
            .or_else(|| self.geometry(self.attachment.fallback))
    }

    fn geometry(&self, points: [[f32; 2]; 2]) -> Option<(Rect, Stroke)> {
        Stroke::attached_geometry(self.attachment.width, points, self.stroke.color)
    }
}

/// An editable polyline in frame-local coordinates. Resizing the frame scales the path.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    /// Coordinates normalized to the item's unrotated frame.
    pub points: Vec<[f32; 2]>,
    /// Line width as a fraction of the frame's shorter side.
    pub width: f32,
    /// Opaque sRGB swatch. Translucency is part of the item transform.
    pub color: [u8; 3],
}

impl Stroke {
    /// Rejects invalid data before it can enter the spatial index or painter.
    pub fn valid(&self) -> bool {
        (2..=MAX_STROKE_POINTS).contains(&self.points.len())
            && self.width > 0.
            && self.width <= 1.
            && self.points.iter().flatten().all(|v| (0. ..=1.).contains(v))
    }

    /// Width in board units after resizing.
    pub fn world_width(&self, frame: Rect) -> f32 {
        self.width * frame.width.min(frame.height)
    }

    /// Constructs an item with half a line-width of padding around the path.
    pub fn item(
        input: Vec<[f32; 2]>,
        style: StrokeStyle,
        width: f32,
        color: [u8; 3],
        above: Option<&FractionalIndex>,
    ) -> Option<Item> {
        let (rect, stroke) = Self::geometry(input, style, width, color)?;
        Some(Self::annotation(rect, stroke, style, above))
    }

    /// A tap with a pen or marker is a round mark, stored as a zero-length path.
    pub fn dot(
        point: [f32; 2],
        style: StrokeStyle,
        width: f32,
        color: [u8; 3],
        above: Option<&FractionalIndex>,
    ) -> Option<Item> {
        if !style.freehand() {
            return None;
        }
        let (rect, stroke) = Self::dot_geometry(point, width, color)?;
        Some(Self::annotation(rect, stroke, style, above))
    }

    /// Where a zero-length stroke paints its round mark, in frame coordinates.
    pub fn dot_center(&self) -> Option<[f32; 2]> {
        self.points
            .first()
            .copied()
            .filter(|first| self.points.iter().all(|point| point == first))
    }

    fn annotation(
        rect: Rect,
        stroke: Self,
        style: StrokeStyle,
        above: Option<&FractionalIndex>,
    ) -> Item {
        let mut item = Item::text("", rect, above);
        item.content = Content::Stroke(stroke);
        item.transform.opacity = style.opacity();
        item
    }

    /// Attaches an arrow to the facing edges of two item frames.
    pub fn connector(
        from: &Item,
        to: &Item,
        width: f32,
        color: [u8; 3],
        above: Option<&FractionalIndex>,
    ) -> Option<Item> {
        let frames = [from.connector_frame()?, to.connector_frame()?];
        let fallback = edge_points(frames.map(Some), frames.map(|(rect, _)| center(rect)));
        let attachment = ArrowAttachment {
            targets: [from.id, to.id],
            fallback,
            width,
        };
        if !attachment.valid() {
            return None;
        }
        let (rect, stroke) = Self::attached_geometry(width, fallback, color)?;
        let mut item = Item::text("", rect, above);
        item.content = Content::ConnectedStroke(Box::new(ConnectedStroke { attachment, stroke }));
        Some(item)
    }

    fn attached_geometry(
        width: f32,
        points: [[f32; 2]; 2],
        color: [u8; 3],
    ) -> Option<(Rect, Self)> {
        let length = (points[1][0] - points[0][0]).hypot(points[1][1] - points[0][1]);
        if length == 0. {
            // The facing edges meet; leave a point until they separate.
            Self::dot_geometry(points[0], width, color)
        } else {
            Self::geometry(
                points.to_vec(),
                StrokeStyle::Arrow,
                width.min(length),
                color,
            )
        }
    }

    fn dot_geometry(point: [f32; 2], width: f32, color: [u8; 3]) -> Option<(Rect, Self)> {
        let half = width / 2.;
        let rect = Rect {
            x: point[0] - half,
            y: point[1] - half,
            width,
            height: width,
        };
        rect.valid().then(|| {
            (
                rect,
                Self {
                    points: vec![[0.5, 0.5]; 2],
                    width: 1.,
                    color,
                },
            )
        })
    }

    fn geometry(
        input: Vec<[f32; 2]>,
        style: StrokeStyle,
        width: f32,
        color: [u8; 3],
    ) -> Option<(Rect, Self)> {
        if !(2..=MAX_STROKE_POINTS).contains(&input.len())
            || !width.is_finite()
            || width <= 0.
            || !input.iter().flatten().all(|v| v.is_finite())
        {
            return None;
        }
        if !style.freehand() && input.len() != 2 {
            return None;
        }
        let mut points = input;
        if matches!(style, StrokeStyle::Rectangle | StrokeStyle::Ellipse) {
            let [x, y] = points[0];
            let [u, v] = points[1];
            if x == u || y == v {
                return None;
            }
            if style == StrokeStyle::Rectangle {
                let (left, right) = (x.min(u), x.max(u));
                let (top, bottom) = (y.min(v), y.max(v));
                let radius = ((right - left).min(bottom - top) * 0.08).min(width * 3.);
                points.clear();
                for (corner, [cx, cy]) in [
                    [right - radius, bottom - radius],
                    [left + radius, bottom - radius],
                    [left + radius, top + radius],
                    [right - radius, top + radius],
                ]
                .into_iter()
                .enumerate()
                {
                    for i in 0..=8 {
                        let angle = (corner * 8 + i) as f32 * std::f32::consts::TAU / 32.;
                        let (sin, cos) = angle.sin_cos();
                        points.push([cx + radius * cos, cy + radius * sin]);
                    }
                }
                points.push(points[0]);
            } else {
                // Keep the outline smooth relative to the ink width, even after resizing.
                let radius = (u - x).abs().max((v - y).abs()) * 0.5;
                let quarters = (4. * (radius / width).sqrt()).ceil().clamp(32., 128.) as usize;
                points = (0..4 * quarters)
                    .map(|i| {
                        let (sin, cos) =
                            (std::f32::consts::FRAC_PI_2 * i as f32 / quarters as f32).sin_cos();
                        [
                            x + (u - x) * 0.5 * (1. + cos),
                            y + (v - y) * 0.5 * (1. + sin),
                        ]
                    })
                    .collect();
                points.push(points[0]);
            }
        }
        if style == StrokeStyle::Arrow {
            let start = points[0];
            let end = *points.last()?;
            let d = [end[0] - start[0], end[1] - start[1]];
            let length = d[0].hypot(d[1]);
            if length < width / 2. {
                return None;
            }
            let head = (width * 5.).min(length / 2.);
            let [x, y] = d.map(|v| v / length * head);
            points = vec![
                start,
                end,
                [end[0] - x - y * 0.55, end[1] - y + x * 0.55],
                end,
                [end[0] - x + y * 0.55, end[1] - y - x * 0.55],
            ];
        } else if points.iter().all(|p| *p == points[0]) {
            return None;
        }
        let mut lo = points[0];
        let mut hi = points[0];
        for point in &points {
            for axis in 0..2 {
                lo[axis] = lo[axis].min(point[axis]);
                hi[axis] = hi[axis].max(point[axis]);
            }
        }
        let rect = Rect {
            x: lo[0] - width / 2.,
            y: lo[1] - width / 2.,
            width: hi[0] - lo[0] + width,
            height: hi[1] - lo[1] + width,
        };
        if !rect.valid() {
            return None;
        }
        for [x, y] in &mut points {
            *x = (*x - rect.x) / rect.width;
            *y = (*y - rect.y) / rect.height;
        }
        let stroke = Self {
            points,
            width: width / rect.width.min(rect.height),
            color,
        };
        stroke.valid().then_some((rect, stroke))
    }

    /// Tests the actual path with some picking tolerance, leaving empty corners clickable.
    pub fn hits(
        &self,
        frame: Rect,
        rotation: f32,
        flip: [bool; 2],
        point: [f32; 2],
        tolerance: f32,
    ) -> bool {
        let [dx, dy] = [
            point[0] - frame.x - frame.width / 2.,
            point[1] - frame.y - frame.height / 2.,
        ];
        let (sin, cos) = rotation.sin_cos();
        let [x, y] = [
            (dx * cos + dy * sin) * if flip[0] { -1. } else { 1. } + frame.width / 2.,
            (-dx * sin + dy * cos) * if flip[1] { -1. } else { 1. } + frame.height / 2.,
        ];
        let radius = self.world_width(frame) / 2. + tolerance;
        self.points.windows(2).any(|pair| {
            let [a, b] = [pair[0], pair[1]];
            let [ax, ay] = [a[0] * frame.width, a[1] * frame.height];
            let [vx, vy] = [(b[0] - a[0]) * frame.width, (b[1] - a[1]) * frame.height];
            let length = vx * vx + vy * vy;
            let along = if length > 0. {
                (((x - ax) * vx + (y - ay) * vy) / length).clamp(0., 1.)
            } else {
                0.
            };
            (x - ax - vx * along).hypot(y - ay - vy * along) <= radius
        })
    }
}

fn center(rect: Rect) -> [f32; 2] {
    [rect.x + rect.width / 2., rect.y + rect.height / 2.]
}

fn edge_points(frames: [Option<(Rect, f32)>; 2], fallback: [[f32; 2]; 2]) -> [[f32; 2]; 2] {
    let centers = [0, 1].map(|i| frames[i].map_or(fallback[i], |(rect, _)| center(rect)));
    [0, 1].map(|i| {
        let Some((rect, angle)) = frames[i] else {
            return fallback[i];
        };
        let [x, y] = centers[i];
        let [tx, ty] = centers[1 - i];
        let (sin, cos) = angle.sin_cos();
        let delta = if [x, y] == [tx, ty] {
            [if i == 0 { 1. } else { -1. }, 0.]
        } else {
            [tx - x, ty - y]
        };
        let [dx, dy] = [
            delta[0] * cos + delta[1] * sin,
            -delta[0] * sin + delta[1] * cos,
        ];
        let scale = (dx.abs() / rect.width).max(dy.abs() / rect.height);
        let [dx, dy] = [dx / (2. * scale), dy / (2. * scale)];
        [x + dx * cos - dy * sin, y + dx * sin + dy * cos]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn outlines_leave_the_center_clear_and_reject_flat_bounds() {
        for style in [StrokeStyle::Rectangle, StrokeStyle::Ellipse] {
            let shape = Stroke::item(vec![[80., 40.], [0., 0.]], style, 4., [0; 3], None).unwrap();
            assert!(shape.hits([40., 0.], 0.));
            assert!(!shape.hits([40., 20.], 5.));
            assert_eq!(shape.hits([8., 0.], 0.), style == StrokeStyle::Rectangle);
            assert!(Stroke::item(vec![[0., 0.], [0., 40.]], style, 4., [0; 3], None).is_none());
        }
    }

    proptest! {
        #[test]
        fn attached_arrow_tracks_indexed_geometry_and_undo(
            x in -1000f32..1000.,
            y in -1000f32..1000.,
            change in 10f32..300.,
        ) {
            use crate::{Command, Scene};

            let from = Item::text("From", Rect { x, y, width: 20., height: 20. }, None);
            let to = Item::text("To", Rect { x: x + 250., y, ..from.rect }, None);
            let arrow = Stroke::connector(&from, &to, 4., [7; 3], None).unwrap();
            let id = arrow.id;
            let mut scene = Scene::default();
            for item in [from.clone(), to.clone(), arrow.clone()] {
                scene.apply(Command::Insert(item)).unwrap();
            }
            prop_assert_eq!(scene.get(id), Some(&arrow));
            let original = scene.get(id).unwrap().rect;
            let undo = scene.apply(Command::SetRect {
                id: to.id,
                rect: Rect { y: y + change, height: 35., ..to.rect },
            }).unwrap();
            let moved = scene.get(id).unwrap();
            prop_assert!(moved.rect.height > original.height);
            prop_assert!(scene.query(moved.rect).iter().any(|item| item.id == id));
            let moved = moved.clone();
            let restore = scene.apply(Command::Remove(to.id)).unwrap();
            prop_assert_ne!(scene.get(id), Some(&moved));
            scene.apply(restore).unwrap();
            prop_assert_eq!(scene.get(id), Some(&moved));
            scene.apply(undo).unwrap();
            prop_assert_eq!(scene.get(id), Some(&arrow));
        }

        #[test]
        fn stroke_is_reversible(x in -1000f32..1000., y in -1000f32..1000.,
            style in prop::sample::select(vec![StrokeStyle::Arrow, StrokeStyle::Line, StrokeStyle::Rectangle, StrokeStyle::Ellipse])) {
            use crate::{Command, Scene};
            let item = Stroke::item(vec![[x,y],[x + 20., y + 40.]], style, 4., [7;3], None).unwrap();
            let mut scene = Scene::default();
            let remove = scene.apply(Command::Insert(item.clone())).unwrap();
            let restore = scene.apply(remove).unwrap();
            prop_assert!(scene.is_empty());
            scene.apply(restore).unwrap();
            prop_assert_eq!(scene.get(item.id), Some(&item));
        }
    }
}
