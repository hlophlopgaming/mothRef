// SPDX-License-Identifier: GPL-3.0-or-later
use super::{App, Intent, bindings::Action, document::Document};
use moth_scene::{Command, Composition, Guide, Transform, Uuid};
use moth_ui::{Text, text};

pub(super) struct Draft {
    board: Uuid,
    ids: Vec<Uuid>,
    value: Composition,
    committed: Composition,
}

impl App {
    pub(super) fn composition_enabled(&self, action: Action) -> bool {
        let board = &self.workspace.board;
        match action {
            Action::CancelComposition => self.modal.composition.is_some(),
            Action::UpdateComposition => self
                .modal
                .composition
                .as_ref()
                .is_some_and(|draft| draft.targets_selection(board) && draft.value.valid()),
            _ => {
                self.modal.composition.is_none()
                    && !board.selection.is_empty()
                    && board.selection.iter().all(|id| {
                        board
                            .scene
                            .get(*id)
                            .is_some_and(|item| item.blob().is_some())
                    })
            }
        }
    }

    pub(super) fn run_composition(&mut self, action: Action) -> Option<Intent> {
        let board = &self.workspace.board;
        let (ids, update): (Vec<_>, _) = match action {
            Action::ConfigureComposition => {
                let items = Self::selected_items(board, action);
                let value = items.last()?.transform.composition;
                self.modal.composition = Some(Draft {
                    board: board.ui_id(),
                    ids: items.iter().map(|item| item.id).collect(),
                    value,
                    committed: value,
                });
                return None;
            }
            Action::CancelComposition => {
                self.modal.composition = None;
                return None;
            }
            Action::UpdateComposition => {
                let draft = self.modal.composition.as_mut()?;
                draft.committed = draft.value;
                (draft.ids.clone(), Some(draft.value))
            }
            _ => (board.selection.iter().copied().collect(), None),
        };
        let hide = action == Action::ToggleComposition
            && ids.iter().any(|id| {
                board
                    .scene
                    .get(*id)
                    .is_some_and(|item| item.transform.composition.enabled)
            });
        let commands = ids
            .into_iter()
            .filter_map(|id| {
                let item = board.scene.get(id)?;
                let previous = item.transform.composition;
                let composition = update.unwrap_or_else(|| {
                    let mut next = previous;
                    if action == Action::CycleComposition {
                        next.cycle();
                    } else {
                        next.set_visible(!hide);
                    }
                    next
                });
                (composition != previous).then_some(Command::SetTransform {
                    id,
                    transform: Transform {
                        composition,
                        ..item.transform
                    },
                })
            })
            .collect::<Vec<_>>();
        (!commands.is_empty()).then_some(Intent::Commands(commands))
    }
}

impl Draft {
    fn targets_selection(&self, board: &Document) -> bool {
        self.board == board.ui_id()
            && self.ids.len() == board.selection.len()
            && self.ids.iter().all(|id| {
                board.selection.contains(id)
                    && board
                        .scene
                        .get(*id)
                        .is_some_and(|item| item.blob().is_some())
            })
    }

    pub(super) fn show(
        slot: &mut Option<Self>,
        ui: &mut egui::Ui,
        board: &Document,
        enabled: &[bool],
        intents: &mut Vec<Intent>,
    ) {
        let Some(draft) = slot else { return };
        if !draft.targets_selection(board) {
            *slot = None;
            return;
        }
        let editable = enabled[Action::UpdateComposition as usize];
        if board.idle()
            && draft.value == draft.committed
            && let Some(item) = draft.ids.last().and_then(|id| board.scene.get(*id))
        {
            draft.value = item.transform.composition;
            draft.committed = draft.value;
        }
        let mut open = true;
        let tokens = moth_ui::tokens(ui.ctx());
        let viewport = ui.ctx().content_rect();
        let width = (f32::from(tokens.space_xl) * 19.)
            .min(viewport.width() - f32::from(tokens.space_xl) * 2.)
            .max(1.);
        egui::Window::new(text(Text::Composition))
            .id(egui::Id::unique("image_composition"))
            .open(&mut open)
            .default_pos(egui::pos2(
                viewport.right() - width - f32::from(tokens.space_xl),
                viewport.top() + f32::from(tokens.space_xl),
            ))
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.set_width(width);
                ui.add_enabled_ui(editable, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(viewport.height() * 0.65)
                        .show(ui, |ui| draft.controls(ui));
                });
            });
        if editable
            && draft.value != draft.committed
            && !ui.ctx().input(|input| input.pointer.any_down())
        {
            intents.push(Intent::Action(Action::UpdateComposition));
        }
        if !open {
            intents.push(Intent::Action(Action::CancelComposition));
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.value;
        let mut visible = c.enabled;
        if ui
            .checkbox(&mut visible, text(Text::CompositionShow))
            .changed()
        {
            c.set_visible(visible);
        }
        guide_picker(ui, c);
        ui.separator();
        if c.guides & Guide::Grid.bit() != 0 {
            number(ui, Text::CompositionColumns, &mut c.grid[0]);
            number(ui, Text::CompositionRows, &mut c.grid[1]);
        }
        if c.guides & Guide::Squares.bit() != 0 {
            number(ui, Text::CompositionSquareCount, &mut c.square_count);
        }
        if c.guides & (Guide::Phi.bit() | Guide::Spiral.bit() | Guide::Triangles.bit()) != 0 {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut c.inscribed, false, text(Text::CompositionStretch));
                ui.selectable_value(&mut c.inscribed, true, text(Text::CompositionInscribed));
            });
        }
        if c.guides & Guide::Spiral.bit() != 0 {
            ui.horizontal_wrapped(|ui| {
                ui.label(text(Text::CompositionOrientation));
                for turn in 0..4 {
                    ui.selectable_value(&mut c.turn, turn, format!("{}°", u32::from(turn) * 90));
                }
            });
            ui.checkbox(&mut c.mirror, text(Text::CompositionMirror));
        }
        if c.guides & Guide::Aspect.bit() != 0 {
            ui.horizontal_wrapped(|ui| {
                ui.label(text(Text::CompositionRatio));
                ui.add(
                    egui::DragValue::new(&mut c.ratio)
                        .range(0.01..=100.)
                        .speed(0.01),
                );
            });
        }
        ui.horizontal(|ui| {
            ui.label(text(Text::CompositionColor));
            ui.color_edit_button_srgb(&mut c.color);
        });
        ui.add(
            egui::Slider::new(&mut c.opacity, 0..=100)
                .suffix("%")
                .text(text(Text::Opacity)),
        );
    }
}

fn guide_picker(ui: &mut egui::Ui, draft: &mut Composition) {
    let tokens = moth_ui::tokens(ui.ctx());
    let width = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    let columns = if width >= f32::from(tokens.space_xl) * 15. {
        2
    } else {
        1
    };
    let cell_width = (width - gap * (columns - 1) as f32) / columns as f32;
    let thumbnail = egui::vec2(
        f32::from(tokens.space_xl) * 2.,
        f32::from(tokens.space_xl) * 1.5,
    );
    let thumbnail_id = egui::IdSalt::new("guide_thumbnail");
    for row in Guide::ALL.chunks(columns) {
        ui.horizontal(|ui| {
            for &guide in row {
                ui.allocate_ui_with_layout(
                    egui::vec2(cell_width, thumbnail.y),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let selected = draft.enabled && draft.guides & guide.bit() != 0;
                        let button = egui::Button::selectable(
                            selected,
                            (
                                egui::Atom::custom(thumbnail_id, thumbnail),
                                guide_name(guide),
                            ),
                        )
                        .min_size(egui::vec2(
                            cell_width,
                            thumbnail.y + f32::from(tokens.space_s),
                        ))
                        .wrap()
                        .atom_ui(ui);
                        if let Some(bounds) = button.rect(thumbnail_id) {
                            guide_thumbnail(
                                ui,
                                bounds,
                                Composition {
                                    guides: guide.bit(),
                                    ..*draft
                                },
                                selected,
                            );
                        }
                        if button.response.clicked() {
                            draft.toggle_guide(guide);
                        }
                    },
                );
            }
        });
    }
}

fn guide_thumbnail(ui: &egui::Ui, bounds: egui::Rect, mut guide: Composition, selected: bool) {
    let tokens = moth_ui::tokens(ui.ctx());
    let painter = ui.painter_at(bounds);
    painter.rect_filled(bounds, tokens.radius_s, tokens.canvas);
    let bounds = bounds.shrink(f32::from(tokens.space_xs));
    let line = egui::Stroke::new(
        ui.visuals().widgets.inactive.fg_stroke.width,
        if selected {
            tokens.accent_text
        } else {
            tokens.text
        },
    );
    let frame = moth_scene::Rect {
        x: 0.,
        y: 0.,
        width: bounds.width(),
        height: bounds.height(),
    };
    painter.rect_stroke(
        bounds,
        tokens.radius_none,
        egui::Stroke::new(line.width, tokens.border),
        egui::StrokeKind::Inside,
    );
    guide.enabled = true;
    guide.opacity = 100;
    guide.segments(frame, Transform::default(), [48, 36], |segment| {
        painter.line_segment(
            segment.map(|[x, y]| bounds.lerp_inside(egui::vec2(x, y))),
            line,
        );
    });
}

fn number(ui: &mut egui::Ui, label: Text, value: &mut u8) {
    ui.horizontal_wrapped(|ui| {
        ui.label(text(label));
        ui.add(egui::DragValue::new(value).range(1..=64));
    });
}

fn guide_name(guide: Guide) -> &'static str {
    text(match guide {
        Guide::Thirds => Text::CompositionThirds,
        Guide::Grid => Text::CompositionGrid,
        Guide::Squares => Text::CompositionSquares,
        Guide::Cross => Text::CompositionCross,
        Guide::Phi => Text::CompositionPhi,
        Guide::Spiral => Text::CompositionSpiral,
        Guide::Triangles => Text::CompositionTriangles,
        Guide::Diagonals => Text::CompositionDiagonals,
        Guide::Baroque => Text::CompositionBaroque,
        Guide::Sinister => Text::CompositionSinister,
        Guide::Armature => Text::CompositionArmature,
        Guide::Aspect => Text::CompositionAspect,
        _ => return guide.name(),
    })
}
