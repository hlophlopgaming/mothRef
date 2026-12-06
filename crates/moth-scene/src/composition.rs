// SPDX-License-Identifier: GPL-3.0-or-later
//! Composition guides live in the cropped frame; they never change its pixels.
use crate::{Rect, Transform};

macro_rules! presets {
    ($($kind:ident => $name:literal),+ $(,)?) => {
        /// Guide drawn over the visible frame of an image.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Guide {
            /// The default composition divides both axes into thirds.
            #[default]
            Thirds,
            $(#[doc = $name] $kind,)+
        }
        impl Guide {
            /// Presets in shortcut cycle and file-code order.
            pub const ALL: &[Self] = &[Self::Thirds, $(Self::$kind,)+];
            /// Bit in the persisted set of selected guides.
            pub const fn bit(self) -> u16 {
                1 << (self as u8)
            }
            /// Stable CLI name.
            pub fn name(self) -> &'static str {
                match self { Self::Thirds => "thirds", $(Self::$kind => $name,)+ }
            }
        }
    };
}
presets! {
    Grid => "grid",
    Squares => "squares",
    Cross => "cross",
    Phi => "phi",
    Spiral => "spiral",
    Triangles => "triangles",
    Diagonals => "diagonals",
    Baroque => "baroque",
    Sinister => "sinister",
    Armature => "armature",
    Portrait => "3:4",
    Landscape => "4:3",
    Square => "1:1",
    Wide => "16:9",
    Aspect => "custom",
}

/// Persisted per image, including while hidden so toggle restores the last preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Composition {
    /// Whether the guide is currently drawn.
    pub enabled: bool,
    /// Selected presets, one bit per guide, kept while the group is hidden.
    pub guides: u16,
    /// Custom rectangular grid columns and rows.
    pub grid: [u8; 2],
    /// Number of squares along the short side.
    pub square_count: u8,
    /// Spiral orientation in clockwise quarter turns.
    pub turn: u8,
    /// Mirrors the spiral before orienting it.
    pub mirror: bool,
    /// Fits the largest golden rectangle into the frame when enabled.
    pub inscribed: bool,
    /// Width divided by height for the custom aspect frame.
    pub ratio: f32,
    /// Straight sRGB line color.
    pub color: [u8; 3],
    /// Line opacity in percent.
    pub opacity: u8,
}
impl Default for Composition {
    fn default() -> Self {
        Self {
            enabled: false,
            guides: Guide::Thirds.bit(),
            grid: [5, 5],
            square_count: 5,
            turn: 0,
            mirror: false,
            inscribed: false,
            ratio: 1.5,
            color: [255; 3],
            opacity: 85,
        }
    }
}

type Point = [f32; 2];
const PHI: f32 = (1. + 2.236_068) / 2.;
const TL: Point = [0., 0.];
const TR: Point = [1., 0.];
const BL: Point = [0., 1.];
const BR: Point = [1., 1.];

impl Composition {
    /// Bounds user input and the number of grid lines any image can generate.
    pub fn valid(self) -> bool {
        self.grid.into_iter().all(|n| (1..=64).contains(&n))
            && (1..=64).contains(&self.square_count)
            && self.turn < 4
            && (0.01..=100.).contains(&self.ratio)
            && self.opacity <= 100
            && (!self.enabled || self.guides != 0)
    }

    /// The selected presets in normal drawing and cycle order.
    pub fn selected(self) -> impl Iterator<Item = Guide> {
        Guide::ALL
            .iter()
            .copied()
            .filter(move |guide| self.guides & guide.bit() != 0)
    }

    /// Show or hide the set. Showing an empty set starts with thirds.
    pub fn set_visible(&mut self, visible: bool) {
        if visible && self.guides == 0 {
            self.guides = Guide::Thirds.bit();
        }
        self.enabled = visible;
    }

    /// Clicking a preset toggles just that preset in the visible set.
    pub fn toggle_guide(&mut self, guide: Guide) {
        self.guides = if self.enabled {
            self.guides ^ guide.bit()
        } else {
            guide.bit()
        };
        self.enabled = self.guides != 0;
    }

    /// Cycle walks single presets. When hidden, it restores the previous set first.
    pub fn cycle(&mut self) {
        if self.enabled {
            let current = self.selected().next().unwrap_or_default();
            self.guides = Guide::ALL[(current as usize + 1) % Guide::ALL.len()].bit();
        }
        self.set_visible(true);
    }

    /// Emits crop-normalized segments with content spin and mirroring applied.
    /// The frame's own rotation and world position are the caller's responsibility.
    pub fn segments(
        self,
        rect: Rect,
        transform: Transform,
        pixels: [u32; 2],
        mut emit: impl FnMut([Point; 2]),
    ) {
        if !self.enabled
            || self.opacity == 0
            || !self.valid()
            || !rect.valid()
            || pixels.contains(&0)
        {
            return;
        }
        let size = [rect.width, rect.height];
        let aspect = (rect.width / rect.height).clamp(1e-12, 1e12);
        let pixels = pixels.map(|side| side as f32);
        let cover = (size[0] / pixels[0]).max(size[1] / pixels[1]) * transform.content_scale;
        let span = std::array::from_fn::<_, 2, _>(|axis| {
            (pixels[axis] * cover / size[axis]).max(transform.content_scale)
        });
        let lower =
            std::array::from_fn(|axis| 0.5 + transform.content_offset[axis] - span[axis] / 2.);
        let upper =
            std::array::from_fn(|axis| 0.5 + transform.content_offset[axis] + span[axis] / 2.);
        let (sin, cos) = transform.content_rotation.sin_cos();
        let signs = transform.flip.map(|flip| if flip { -1. } else { 1. });
        let mut line = |a: Point, b: Point| {
            let mirrored =
                [a, b].map(|[x, y]| [0.5 + (x - 0.5) * signs[0], 0.5 + (y - 0.5) * signs[1]]);
            let Some(visible) = clip(mirrored, lower, upper) else {
                return;
            };
            let spun = visible.map(|[x, y]| {
                let x = (x - 0.5) * size[0];
                let y = (y - 0.5) * size[1];
                [
                    (x * cos - y * sin) / size[0] + 0.5,
                    (x * sin + y * cos) / size[1] + 0.5,
                ]
            });
            if let Some(segment) = clip(spun, TL, BR) {
                emit(segment.map(|point| point.map(|v| v.clamp(0., 1.))));
            }
        };
        for guide in self.selected() {
            use Guide::*;
            match guide {
                Thirds | Grid | Cross => {
                    let [cols, rows] = match guide {
                        Thirds => [3, 3],
                        Cross => [2, 2],
                        _ => self.grid,
                    };
                    for i in 1..cols {
                        let x = f32::from(i) / f32::from(cols);
                        line([x, 0.], [x, 1.]);
                    }
                    for i in 1..rows {
                        let y = f32::from(i) / f32::from(rows);
                        line([0., y], [1., y]);
                    }
                }
                Squares => {
                    let step =
                        f64::from(rect.width.min(rect.height)) / f64::from(self.square_count);
                    for (axis, side) in size.into_iter().enumerate() {
                        let cells = f64::from(side) / step;
                        let count = (cells + 1e-8).min(128.).floor() as u32;
                        // shortcut: cap at 128 cells on the long side, revisit if larger grids are needed.
                        for i in 0..=count {
                            let p = (0.5 + (f64::from(i) - f64::from(count) / 2.) / cells) as f32;
                            if p > 0.00001 && p < 0.99999 {
                                if axis == 0 {
                                    line([p, 0.], [p, 1.]);
                                } else {
                                    line([0., p], [1., p]);
                                }
                            }
                        }
                    }
                }
                Phi | Spiral | Triangles => {
                    let turns = if guide == Spiral {
                        self.turn
                    } else {
                        u8::from(self.inscribed && aspect < 1.)
                    };
                    let ratio = if turns % 2 == 0 { PHI } else { 1. / PHI };
                    let span = if self.inscribed {
                        fit(aspect, ratio)
                    } else {
                        BR
                    };
                    let mut golden = |a, b| {
                        let orient = |[mut x, mut y]: Point| {
                            if guide == Spiral && self.mirror {
                                x = 1. - x;
                            }
                            for _ in 0..turns {
                                [x, y] = [1. - y, x];
                            }
                            [0.5 + (x - 0.5) * span[0], 0.5 + (y - 0.5) * span[1]]
                        };
                        line(orient(a), orient(b));
                    };
                    match guide {
                        Phi => {
                            for v in [1. - 1. / PHI, 1. / PHI] {
                                golden([v, 0.], [v, 1.]);
                                golden([0., v], [1., v]);
                            }
                        }
                        Spiral => spiral(golden),
                        _ => diagonal(TL, BR, [TR, BL], PHI, &mut golden),
                    }
                }
                Diagonals | Baroque | Sinister | Armature => {
                    if guide != Baroque {
                        if guide == Armature {
                            diagonal(TL, BR, [TR, BL], aspect, &mut line);
                        } else {
                            line(TL, BR);
                        }
                    }
                    if guide != Sinister {
                        if guide == Armature {
                            diagonal(BL, TR, [TL, BR], aspect, &mut line);
                        } else {
                            line(BL, TR);
                        }
                    }
                }
                Portrait | Landscape | Square | Wide | Aspect => {
                    let ratio = match guide {
                        Portrait => 3. / 4.,
                        Landscape => 4. / 3.,
                        Square => 1.,
                        Wide => 16. / 9.,
                        _ => self.ratio,
                    };
                    let [w, h] = fit(aspect, ratio);
                    let [l, t, r, b] = [0.5 - w / 2., 0.5 - h / 2., 0.5 + w / 2., 0.5 + h / 2.];
                    line([l, t], [r, t]);
                    line([r, t], [r, b]);
                    line([r, b], [l, b]);
                    line([l, b], [l, t]);
                }
            }
        }
    }
}

fn fit(aspect: f32, ratio: f32) -> Point {
    [(ratio / aspect).min(1.), (aspect / ratio).min(1.)]
}

fn diagonal(
    a: Point,
    b: Point,
    corners: [Point; 2],
    aspect: f32,
    line: &mut impl FnMut(Point, Point),
) {
    line(a, b);
    // Scaling x and y to the same units keeps the construction perpendicular.
    let x = if aspect >= 1. { 1. } else { aspect * aspect };
    let y = if aspect >= 1. {
        aspect.recip().powi(2)
    } else {
        1.
    };
    for corner in corners {
        let t = (x * (corner[0] - a[0]) * (b[0] - a[0]) + y * (corner[1] - a[1]) * (b[1] - a[1]))
            / (x + y);
        line(corner, [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
    }
}

fn spiral(mut line: impl FnMut(Point, Point)) {
    let (mut width, mut side) = (PHI, 1.);
    let (mut base, mut right, mut down) = (TL, TR, BL);
    // Each arc spans one square in a recursively divided golden rectangle.
    for _ in 0..10 {
        let point = |x: f32, y: f32| {
            [
                (base[0] + x * right[0] + y * down[0]) / PHI,
                base[1] + x * right[1] + y * down[1],
            ]
        };
        let mut previous = point(0., side);
        for i in 1..=12 {
            let angle = std::f32::consts::FRAC_PI_2 * i as f32 / 12.;
            let current = point(side * (1. - angle.cos()), side * (1. - angle.sin()));
            line(previous, current);
            previous = current;
        }
        base = [base[0] + width * right[0], base[1] + width * right[1]];
        (right, down) = (down, [-right[0], -right[1]]);
        (width, side) = (side, width - side);
    }
}

fn clip([a, b]: [Point; 2], lower: Point, upper: Point) -> Option<[Point; 2]> {
    if !a.into_iter().chain(b).all(f32::is_finite) {
        return None;
    }
    let delta = [b[0] - a[0], b[1] - a[1]];
    let (mut start, mut end) = (0_f32, 1_f32);
    for axis in 0..2 {
        if delta[axis] == 0. {
            if !(lower[axis]..=upper[axis]).contains(&a[axis]) {
                return None;
            }
        } else {
            let low = (lower[axis] - a[axis]) / delta[axis];
            let high = (upper[axis] - a[axis]) / delta[axis];
            start = start.max(low.min(high));
            end = end.min(low.max(high));
        }
    }
    (start < end).then(|| [start, end].map(|t| [a[0] + t * delta[0], a[1] + t * delta[1]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn guide_stays_in_rotated_crop_and_undo_restores_image(
            preset in 0..Guide::ALL.len(), width in 10f32..2000., height in 10f32..2000.,
            spin in -7f32..7., flip in any::<bool>(), turn in 0u8..4,
        ) {
            use crate::{Command, Item, Scene};
            let rect = Rect { x: 10., y: -4., width, height };
            let mut scene = Scene::default();
            let item = Item::image(blake3::hash(b"test"), rect, None);
            scene.apply(Command::Insert(item.clone())).unwrap();
            let composition = Composition { enabled: true, guides: Guide::ALL[preset].bit(), turn, ..Composition::default() };
            let transform = Transform { composition, content_rotation: spin, flip: [flip, false], ..item.transform };
            let mut lines = 0;
            composition.segments(rect, transform, [620, 480], |segment| {
                lines += 1;
                assert!(segment.into_iter().flatten().all(|v| (0. ..=1.).contains(&v)));
            });
            prop_assert!(lines <= 258);
            let inverse = scene.apply(Command::SetTransform { id: item.id, transform }).unwrap();
            scene.apply(inverse).unwrap();
            prop_assert_eq!(scene.get(item.id), Some(&item));
        }
    }

    #[test]
    fn each_preset_toggles_independently_and_all_selected_guides_render() {
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: 120.,
            height: 80.,
        };
        let mut composition = Composition::default();
        composition.toggle_guide(Guide::Cross);
        composition.toggle_guide(Guide::Thirds);
        let mut count = 0;
        composition.segments(rect, Transform::default(), [120, 80], |_| count += 1);
        assert_eq!(count, 6);
        composition.toggle_guide(Guide::Cross);
        assert_eq!(composition.selected().collect::<Vec<_>>(), [Guide::Thirds]);
        composition.toggle_guide(Guide::Thirds);
        assert!(!composition.enabled);
    }

    #[test]
    fn square_cells_match_in_world_units_and_guides_respect_the_visible_crop() {
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: 180.,
            height: 100.,
        };
        let mut lines = Vec::new();
        let mut guide = Composition {
            enabled: true,
            guides: Guide::Squares.bit(),
            grid: [5, 5],
            ..Default::default()
        };
        guide.segments(rect, Transform::default(), [180, 100], |line| {
            lines.push(line)
        });
        let vertical: Vec<_> = lines.iter().filter(|[a, b]| a[0] == b[0]).collect();
        let horizontal: Vec<_> = lines.iter().filter(|[a, b]| a[1] == b[1]).collect();
        assert_eq!((vertical.len(), horizontal.len()), (8, 4));
        for (pair, scale, axis) in [(&vertical, rect.width, 0), (&horizontal, rect.height, 1)] {
            for pair in pair.windows(2) {
                assert!(((pair[1][0][axis] - pair[0][0][axis]) * scale - 20.).abs() < 1e-4);
            }
        }
        lines.clear();
        guide.guides = Guide::Cross.bit();
        let t = Transform {
            content_offset: [0.25, 0.],
            ..Default::default()
        };
        guide.segments(rect, t, [180, 100], |line| lines.push(line));
        assert_eq!(
            lines,
            vec![[[0.5, 0.], [0.5, 1.]], [[0.25, 0.5], [1., 0.5]]]
        );
    }

    #[test]
    fn diagonals_use_physical_right_angles_and_spiral_arcs_join() {
        let mut lines = Vec::new();
        diagonal(TL, BR, [TR, BL], 2., &mut |a, b| lines.push([a, b]));
        for [a, b] in &lines[1..] {
            assert!((4. * (b[0] - a[0]) + b[1] - a[1]).abs() < 1e-6);
        }
        lines.clear();
        spiral(|a, b| lines.push([a, b]));
        for pair in lines.windows(2) {
            assert!((pair[0][1][0] - pair[1][0][0]).abs() < 1e-6);
            assert!((pair[0][1][1] - pair[1][0][1]).abs() < 1e-6);
        }
    }
}
