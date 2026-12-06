// SPDX-License-Identifier: GPL-3.0-or-later
//! A corner drag scales a captured selection; only release journals the result.
use moth_scene::{Camera, Command, Item, Rect};

pub(super) struct Resize {
    items: Vec<Item>,
    anchor: [f32; 2],
    corner: [f32; 2],
    factor: f32,
    corner_index: usize,
    note_height: Option<f32>,
    pub released: bool,
}
/// Corners a resize grabs, in `Rect::corners` order (top left, top right, bottom
/// left, bottom right): the frame of one item, or the bounds of several.
fn corners(items: &[Item]) -> Option<[[f32; 2]; 4]> {
    let first = items.first()?;
    if items.len() == 1 {
        return Some(first.rect.corners(first.transform.rotation));
    }
    let bounds = items.iter().fold(egui::Rect::NOTHING, |bounds, item| {
        let e = item.rect.rotated_envelope(item.transform.rotation);
        bounds.union(egui::Rect::from_min_max(
            egui::pos2(e.lower()[0], e.lower()[1]),
            egui::pos2(e.upper()[0], e.upper()[1]),
        ))
    });
    Some(
        [
            bounds.left_top(),
            bounds.right_top(),
            bounds.left_bottom(),
            bounds.right_bottom(),
        ]
        .map(|p| [p.x, p.y]),
    )
}
/// The corner within `radius` screen pixels of `pointer`.
fn corner_near(
    corners: &[[f32; 2]; 4],
    camera: Camera,
    pointer: [f32; 2],
    radius: f32,
) -> Option<usize> {
    corners.iter().position(|corner| {
        let p = camera.screen(*corner);
        (p[0] - pointer[0]).hypot(p[1] - pointer[1]) <= radius
    })
}
/// What a press at the pointer would resize.
pub(super) struct Grab {
    pub items: Vec<Item>,
    pub corner: usize,
    /// An unselected item grabbed by its corner, selected when the press starts.
    pub select: Option<moth_scene::Uuid>,
}
/// The corner a press at `pointer` would grab: the selection's first, else a corner
/// of the topmost unselected item, so resizing needs no click beforehand. Items
/// of a group the user has not entered are moved with their group, not resized.
pub(super) fn grab(
    board: &super::Document,
    camera: Camera,
    pointer: [f32; 2],
    radius: f32,
) -> Option<Grab> {
    let selected: Vec<Item> = board
        .selection
        .iter()
        .filter_map(|id| board.scene.get(*id).cloned())
        .collect();
    if let Some(corner) = corners(&selected).and_then(|c| corner_near(&c, camera, pointer, radius))
    {
        return Some(Grab {
            items: selected,
            corner,
            select: None,
        });
    }
    let world = camera.world(pointer);
    let reach = radius / camera.zoom;
    board
        .scene
        .query(Rect {
            x: world[0] - reach,
            y: world[1] - reach,
            width: reach * 2.,
            height: reach * 2.,
        })
        .into_iter()
        .rev()
        .filter(|item| {
            !item.is_group()
                && !board.selection.contains(&item.id)
                && board.presented(item)
                && super::selection::target(&board.scene, board.entered, item.id) == item.id
        })
        .find_map(|item| {
            let items = vec![item.clone()];
            let corner = corners(&items).and_then(|c| corner_near(&c, camera, pointer, radius))?;
            Some(Grab {
                select: Some(item.id),
                items,
                corner,
            })
        })
}
impl Resize {
    pub fn start(items: Vec<Item>, camera: Camera, pointer: [f32; 2], radius: f32) -> Option<Self> {
        let corners = corners(&items)?;
        let index = corner_near(&corners, camera, pointer, radius)?;
        Some(Self {
            items,
            anchor: corners[3 - index],
            corner: corners[index],
            factor: 1.,
            corner_index: index,
            note_height: None,
            released: false,
        })
    }
    /// Released previews stay visible while journaling, but no longer own the cursor.
    pub fn corner(&self) -> Option<usize> {
        (!self.released).then_some(self.corner_index)
    }
    /// With Shift, a single note changes its wrapping width at the current font size.
    pub fn update(&mut self, point: [f32; 2], wrap: Option<&egui::Context>) {
        let diagonal = [
            self.corner[0] - self.anchor[0],
            self.corner[1] - self.anchor[1],
        ];
        let length = diagonal[0].powi(2) + diagonal[1].powi(2);
        let note = match (wrap, self.items.as_slice()) {
            (Some(ctx), [item]) => item.note().map(|text| (ctx, item, text)),
            _ => None,
        };
        let factor = if let Some((_, item, _)) = note {
            let (sin, cos) = item.transform.rotation.sin_cos();
            let width = (point[0] - self.anchor[0]) * cos + (point[1] - self.anchor[1]) * sin;
            width / item.rect.width * if self.corner_index & 1 == 0 { -1. } else { 1. }
        } else {
            ((point[0] - self.anchor[0]) * diagonal[0] + (point[1] - self.anchor[1]) * diagonal[1])
                / length
        };
        if factor.is_finite() {
            let factor = factor.clamp(0.001, 1000.);
            let previous_height = self.note_height;
            self.note_height = note.filter(|_| factor != 1.).map(|(ctx, item, text)| {
                super::canvas::measure_note_frame(
                    ctx,
                    text,
                    item.note_font_size(),
                    Some(item.rect.width * factor),
                    item.transform.note_markup,
                    item.transform.note_kind,
                )[1]
            });
            if self
                .items
                .iter()
                .all(|item| self.rect(item, factor).valid() && self.transform(item, factor).valid())
            {
                self.factor = factor;
            } else {
                self.note_height = previous_height;
            }
        }
    }
    fn transform(&self, item: &Item, factor: f32) -> moth_scene::Transform {
        if self.note_height.is_some() {
            moth_scene::Transform {
                note_font_size: item.note_font_size(),
                note_wrap: true,
                ..item.transform
            }
        } else {
            item.scaled_note_transform(factor)
        }
    }
    fn rect(&self, item: &Item, factor: f32) -> Rect {
        if let Some(height) = self.note_height {
            let width = item.rect.width * factor;
            let delta = [
                if self.corner_index & 1 == 0 {
                    -width
                } else {
                    width
                },
                if self.corner_index & 2 == 0 {
                    -height
                } else {
                    height
                },
            ];
            let (sin, cos) = item.transform.rotation.sin_cos();
            let center = [
                self.anchor[0] + (delta[0] * cos - delta[1] * sin) / 2.,
                self.anchor[1] + (delta[0] * sin + delta[1] * cos) / 2.,
            ];
            return Rect {
                x: center[0] - width / 2.,
                y: center[1] - height / 2.,
                width,
                height,
            };
        }
        Rect {
            x: self.anchor[0] + (item.rect.x - self.anchor[0]) * factor,
            y: self.anchor[1] + (item.rect.y - self.anchor[1]) * factor,
            width: item.rect.width * factor,
            height: item.rect.height * factor,
        }
    }
    pub fn previews(&self) -> Vec<Item> {
        self.items
            .iter()
            .map(|item| {
                let mut copy = item.clone();
                copy.rect = self.rect(item, self.factor);
                copy.transform = self.transform(item, self.factor);
                copy
            })
            .collect()
    }
    pub fn commands(&self) -> Vec<Command> {
        if (self.factor - 1.).abs() < f32::EPSILON {
            return Vec::new();
        }
        self.items
            .iter()
            .flat_map(|item| {
                let mut commands = vec![Command::SetRect {
                    id: item.id,
                    rect: self.rect(item, self.factor),
                }];
                if item.note().is_some() {
                    commands.push(Command::SetTransform {
                        id: item.id,
                        transform: self.transform(item, self.factor),
                    });
                }
                commands
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use moth_scene::{BlobId, Scene};
    fn item(x: f32, width: f32, rotation: f32) -> Item {
        let mut item = Item::image(
            BlobId::from_bytes([1; 32]),
            Rect {
                x,
                y: 20.,
                width,
                height: 80.,
            },
            Default::default(),
        );
        item.transform.rotation = rotation;
        item
    }
    #[test]
    fn released_resize_keeps_preview_without_holding_the_cursor() {
        let item = item(10., 120., 0.);
        let mut resize = Resize::start(vec![item], Camera::default(), [130., 100.], 12.).unwrap();
        resize.update([250., 180.], None);
        let previews = resize.previews();
        assert_eq!(resize.corner(), Some(3));
        resize.released = true;
        assert_eq!(resize.corner(), None);
        assert_eq!(resize.previews(), previews);
        assert!(
            matches!(resize.commands().as_slice(), [Command::SetRect { id, rect }]
            if *id == previews[0].id && *rect == previews[0].rect)
        );
    }
    #[test]
    fn rotated_corner_keeps_opposite_corner_fixed() {
        let item = item(10., 120., 0.7);
        let corners = item.rect.corners(item.transform.rotation);
        let camera = Camera::default();
        let mut drag =
            Resize::start(vec![item.clone()], camera, camera.screen(corners[3]), 12.).unwrap();
        drag.update(
            [
                corners[0][0] + (corners[3][0] - corners[0][0]) * 2.,
                corners[0][1] + (corners[3][1] - corners[0][1]) * 2.,
            ],
            None,
        );
        let preview = drag.previews().remove(0);
        let fixed = preview.rect.corners(preview.transform.rotation)[0];
        assert!((fixed[0] - corners[0][0]).abs() < 0.001);
        assert!((fixed[1] - corners[0][1]).abs() < 0.001);
        assert!((preview.rect.width - item.rect.width * 2.).abs() < 0.001);
    }
    #[test]
    fn a_single_card_shrinks_its_frame_and_font_with_the_corner() {
        let mut note = Item::text(
            "- [ ] a long checklist entry that wraps across several lines",
            Rect {
                x: 10.,
                y: 20.,
                width: 240.,
                height: 128.,
            },
            None,
        );
        note.transform.note_font_size = 24.;
        note.transform.note_wrap = true;
        note.transform.note_markup = true;
        note.transform.rotation = 0.5;
        let [anchor, _, _, corner] = note.rect.corners(note.transform.rotation);
        let mut drag = Resize::start(vec![note.clone()], Camera::default(), corner, 12.).unwrap();
        drag.update(
            [(anchor[0] + corner[0]) / 2., (anchor[1] + corner[1]) / 2.],
            None,
        );
        let preview = drag.previews().remove(0);
        assert!((preview.rect.width - 120.).abs() < 0.001);
        assert!((preview.rect.height - 64.).abs() < 0.001);
        assert!((preview.note_font_size() - 12.).abs() < 0.001);
        assert!(preview.transform.note_wrap);
        assert_eq!(preview.note(), note.note());
        let fixed = preview.rect.corners(preview.transform.rotation)[0];
        assert!((fixed[0] - anchor[0]).abs() < 0.001);
        assert!((fixed[1] - anchor[1]).abs() < 0.001);
    }

    #[test]
    fn a_single_note_wraps_on_resize_without_changing_its_font_or_anchor() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let mut note = Item::text(
                "one two three four five six",
                Rect {
                    x: 10.,
                    y: 20.,
                    width: 300.,
                    height: 32.,
                },
                None,
            );
            note.transform.note_font_size = 24.;
            let mut drag =
                Resize::start(vec![note.clone()], Camera::default(), [310., 52.], 12.).unwrap();
            drag.update([110., 31.], Some(ui.ctx()));
            let preview = drag.previews().remove(0);
            assert!(preview.rect.width < note.rect.width);
            assert!(preview.rect.height > note.rect.height);
            assert_eq!(preview.note_font_size(), 24.);
            assert!(preview.transform.note_wrap);
            assert_eq!(preview.rect.x, note.rect.x);
            assert_eq!(preview.rect.y, note.rect.y);
            let mut scene = Scene::default();
            scene.apply(Command::Insert(note.clone())).unwrap();
            let undo: Vec<_> = drag
                .commands()
                .into_iter()
                .map(|command| scene.apply(command).unwrap())
                .collect();
            assert_eq!(scene.get(note.id), Some(&preview));
            for command in undo.into_iter().rev() {
                scene.apply(command).unwrap();
            }
            assert_eq!(scene.get(note.id), Some(&note));
        });
        output.textures_delta.clear();
    }
    proptest::proptest! {
        #[test]
        fn resize_undo_and_checkpoint_preserve_scene(factor in 0.05f32..10., single in proptest::bool::ANY) {
            let mut note = Item::text("wrapped note text", Rect{x:10., y:20., width:120., height:80.}, None);
            note.transform.note_font_size = 24.;
            note.transform.note_wrap = true;
            let mut image = item(150., 60., 0.);
            let original = include_bytes!("../../../../corpus/images/rows.png");
            image.content = moth_scene::Content::Image(moth_io::decode(original, 1).unwrap().hash);
            let (items, width) = if single { (vec![note], 120.) } else { (vec![note, image], 200.) };
            let mut scene = Scene::default();
            for item in &items { scene.apply(Command::Insert(item.clone())).unwrap(); }
            let mut drag = Resize::start(items.clone(), Camera::default(), [10. + width, 100.], 12.).unwrap();
            drag.update([10. + width * factor, 20. + 80. * factor], None);
            let mut inverse = Vec::new();
            for command in drag.commands() { inverse.push(scene.apply(command).unwrap()); }
            let payload = moth_format::board::snapshot(&scene).unwrap();
            let mut bytes = Vec::new();
            moth_format::board::initialize(&mut bytes).unwrap();
            moth_format::board::append(&mut bytes, 16, 1, original).unwrap();
            let offset = bytes.len() as u64;
            moth_format::board::append(&mut bytes, offset, 3, &payload).unwrap();
            let loaded = moth_format::board::read(&mut std::io::Cursor::new(bytes)).unwrap();
            for preview in drag.previews() { proptest::prop_assert_eq!(loaded.scene.get(preview.id), Some(&preview)); }
            for command in inverse.into_iter().rev() { scene.apply(command).unwrap(); }
            for item in items { proptest::prop_assert_eq!(scene.get(item.id), Some(&item)); }
        }
    }
}
