// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing items: clipboard and history, notes, delete and duplicate,
//! transforms, crop, stacking order, nudging and image smoothing.
use super::*;
fn selected_link_target(board: &Document) -> Option<Uuid> {
    super::super::selection::single_group(&board.scene, &board.selection).or_else(|| {
        if board.selection.len() != 1 {
            return None;
        }
        let id = *board.selection.iter().next()?;
        board.scene.get(id).map(|item| item.id)
    })
}

impl App {
    /// Whether an action of this area is available once its [`Gate`] is passed.
    pub(super) fn edit_enabled(&self, action: Action) -> bool {
        use Action::*;
        let single = |kind: fn(&moth_scene::Item) -> bool| {
            self.workspace.board.selection.len() == 1
                && self
                    .workspace
                    .board
                    .selection
                    .iter()
                    .any(|id| self.workspace.board.scene.get(*id).is_some_and(kind))
        };
        match action {
            MarkStar | MarkDiamond | MarkYellow | MarkBlue | MarkGreen | MarkRemove
            | SamplingDefault | SamplingSmooth | SamplingNearest | SamplingAutomatic => {
                self.workspace.board.idle()
                    && !self.workspace.board.locked
                    && !self.workspace.board.selection.is_empty()
                    && self.workspace.board.selection.iter().all(|id| {
                        self.workspace
                            .board
                            .scene
                            .get(*id)
                            .is_some_and(|item| item.blob().is_some())
                    })
            }
            CopyItemLink => selected_link_target(&self.workspace.board).is_some(),
            EditNote => {
                self.workspace.board.idle()
                    && !self.workspace.board.locked
                    && single(|item| item.note().is_some())
            }
            NoteColorDefault | NoteColorYellow | NoteColorPink | NoteColorBlue | NoteColorGreen
            | NoteColorPurple | NoteColorOrange | NoteColorGray => {
                self.workspace.board.idle()
                    && !self.workspace.board.locked
                    && single(|item| item.note().is_some())
            }
            EditItem | CancelItem => self.workspace.board.selection.len() == 1,
            ApplyItem => {
                self.workspace.board.selection.len() == 1
                    && self.tools.edit.draft.is_some_and(|(id, r, t)| {
                        self.workspace.board.selection.contains(&id) && r.valid() && t.valid()
                    })
            }
            NoteInsertLink | NoteTitle | NoteQuote | NoteCode | NoteCenter | NoteCopyStyle
            | NotePasteStyle | NoteHeading | NoteBullet | NoteNumbered | NoteChecklist
            | NoteBold | NoteItalic | NoteUnderline | NoteStrike | NoteHighlight => {
                self.editing.as_ref().is_some_and(|edit| {
                    edit.kind != moth_scene::NoteKind::Label
                        && (action != NotePasteStyle
                            || super::super::note_edit::copied_style(self.shell.context())
                                .is_some())
                        && (!matches!(action, NoteHeading | NoteTitle)
                            || edit.kind != moth_scene::NoteKind::List)
                })
            }
            SaveNoteDraft | CancelNoteDraft => self.editing.is_some(),
            NoteClearFormatting => self.editing.as_ref().is_some_and(|editing| {
                super::super::note_edit::can_clear_inline(
                    self.shell.context(),
                    canvas::note_editor_id(editing.id),
                    editing,
                )
            }),
            Paste | Undo | Redo | Note | AddHeading | AddLabel | AddList => true,
            _ => !self.workspace.board.selection.is_empty(),
        }
    }
    /// Runs an action of this area; `None` when it finished without an intent.
    pub(super) fn run_edit(
        &mut self,
        action: Action,
        _event_loop: &ActiveEventLoop,
    ) -> Option<Intent> {
        use Action::*;
        let items = Self::selected_items(&self.workspace.board, action);
        let intent = match action {
            MarkStar | MarkDiamond | MarkYellow | MarkBlue | MarkGreen | MarkRemove => {
                let image_mark = action.image_mark()?;
                Intent::Commands(
                    items
                        .into_iter()
                        .filter(|item| item.transform.image_mark != image_mark)
                        .map(|item| Command::SetTransform {
                            id: item.id,
                            transform: Transform {
                                image_mark,
                                ..item.transform
                            },
                        })
                        .collect(),
                )
            }
            NoteInsertLink | NoteTitle | NoteQuote | NoteCode | NoteCenter | NoteCopyStyle
            | NotePasteStyle | NoteHeading | NoteBullet | NoteNumbered | NoteChecklist => {
                if action == NoteInsertLink {
                    super::super::note_edit::insert_link(
                        self.shell.context(),
                        self.editing.as_mut()?,
                    );
                    return None;
                }
                if matches!(action, NoteCopyStyle | NotePasteStyle) {
                    let edit = self.editing.as_mut()?;
                    super::super::note_edit::transfer_style(
                        self.shell.context(),
                        edit,
                        action == NotePasteStyle,
                    );
                    return None;
                }
                let style = match action {
                    NoteTitle => moth_scene::NoteLine::Title,
                    NoteQuote => moth_scene::NoteLine::Quote,
                    NoteCode => moth_scene::NoteLine::Code,
                    NoteCenter => moth_scene::NoteLine::Center,
                    NoteHeading => moth_scene::NoteLine::Heading,
                    NoteBullet => moth_scene::NoteLine::Bullet,
                    NoteNumbered => moth_scene::NoteLine::Numbered(1),
                    _ => moth_scene::NoteLine::Check(false),
                };
                self.format_note_line(style);
                return None;
            }
            NoteBold | NoteItalic | NoteUnderline | NoteStrike | NoteHighlight => {
                self.format_note_inline(action.note_style());
                return None;
            }
            NoteClearFormatting => {
                self.format_note_inline(0);
                return None;
            }
            NoteColorDefault | NoteColorYellow | NoteColorPink | NoteColorBlue | NoteColorGreen
            | NoteColorPurple | NoteColorOrange | NoteColorGray => {
                let code = super::super::bindings::NOTE_COLORS
                    .iter()
                    .position(|candidate| *candidate == action)
                    .unwrap_or(0) as u8;
                if let Some(editing) = &mut self.editing {
                    let id = canvas::note_editor_id(editing.id);
                    super::super::note_edit::set_color(self.shell.context(), id, editing, code);
                    return None;
                }
                let items = items
                    .into_iter()
                    .filter(|item| item.note().is_some() && item.transform.note_color != code)
                    .map(|item| Command::SetTransform {
                        id: item.id,
                        transform: Transform {
                            note_color: code,
                            ..item.transform
                        },
                    })
                    .collect();
                Intent::Commands(items)
            }
            SaveNoteDraft => Intent::CommitNote,
            CancelNoteDraft => {
                self.editing = None;
                return None;
            }
            CopyItemLink => {
                let id = selected_link_target(&self.workspace.board)?;
                self.shell
                    .context()
                    .copy_text(super::super::canvas::item_link(id));
                return None;
            }
            EditNote => {
                let [item] = items.as_slice() else {
                    return None;
                };
                Intent::EditNote(item.id)
            }
            EditItem => {
                self.tools.edit.open = true;
                return None;
            }
            SamplingDefault | SamplingSmooth | SamplingNearest | SamplingAutomatic => {
                let sampling = match action {
                    SamplingSmooth => moth_scene::Sampling::Smooth,
                    SamplingNearest => moth_scene::Sampling::Nearest,
                    SamplingAutomatic => moth_scene::Sampling::Automatic,
                    _ => moth_scene::Sampling::Default,
                };
                Intent::Commands(
                    items
                        .iter()
                        .filter(|item| item.transform.sampling != sampling)
                        .map(|item| Command::SetTransform {
                            id: item.id,
                            transform: Transform {
                                sampling,
                                ..item.transform
                            },
                        })
                        .collect(),
                )
            }
            ApplyItem => {
                let (id, mut rect, transform) = self.tools.edit.draft?;
                let item = self.workspace.board.scene.get(id)?;
                if let Some(text) = item.note() {
                    let [width, height] = canvas::measure_note_frame(
                        self.shell.context(),
                        text,
                        transform.note_font_size.max(0.001),
                        transform.note_wrap.then_some(rect.width),
                        transform.note_markup,
                        transform.note_kind,
                    );
                    rect.width = width;
                    rect.height = height;
                }
                if !rect.valid() || !transform.valid() {
                    return None;
                }
                let mut commands = Vec::new();
                if item.rect != rect {
                    commands.push(Command::SetRect { id, rect });
                }
                if item.transform != transform {
                    commands.push(Command::SetTransform { id, transform });
                }
                Intent::Commands(commands)
            }
            CancelItem => {
                self.tools.edit.draft = None;
                self.tools.edit.observed = None;
                return None;
            }
            ResetRotation | ResetFlip => Intent::Commands(transform_selection(
                &self.workspace.board.scene,
                &self.workspace.board.selection,
                |t| {
                    let mut t = t;
                    if action == ResetRotation {
                        t.rotation = 0.;
                    } else {
                        t.flip = [false; 2];
                    }
                    t
                },
            )),
            ResetScale | NormalizeScale => Intent::OriginalGeometry(
                items
                    .iter()
                    .filter(|i| i.blob().is_some())
                    .map(|i| i.id)
                    .collect(),
                if action == ResetScale {
                    moth_platform::export::Geometry::Scale
                } else {
                    moth_platform::export::Geometry::Normalize
                },
            ),
            Paste => Intent::Paste,
            Undo | Redo if self.editing.is_some() => {
                if let Some(editing) = &mut self.editing {
                    let id = canvas::note_editor_id(editing.id);
                    super::super::note_edit::restore_history(
                        self.shell.context(),
                        id,
                        editing,
                        action == Redo,
                    );
                }
                return None;
            }
            Undo => Intent::Undo,
            Redo => Intent::Redo,
            AddHeading => {
                let view = &self.workspace.board.view;
                self.add_note(
                    view.camera.world(view.viewport.center().into()),
                    moth_scene::NoteKind::Label,
                );
                if let Some(edit) = self.editing.as_mut() {
                    edit.font_size *= moth_scene::NoteLine::Title.scale();
                    edit.width *= moth_scene::NoteLine::Title.scale();
                }
                return None;
            }
            Note | AddLabel | AddList => {
                let view = &self.workspace.board.view;
                Intent::AddNote(
                    view.camera.world(view.viewport.center().into()),
                    match action {
                        AddLabel => moth_scene::NoteKind::Label,
                        AddList => moth_scene::NoteKind::List,
                        _ => moth_scene::NoteKind::Card,
                    },
                )
            }
            Delete => Intent::Commands(groups::removal(
                &self.workspace.board.scene,
                items.iter().map(|i| i.id).collect(),
            )),
            Duplicate => Intent::Commands(arrange::translate(
                &items,
                [24., 24.],
                true,
                self.workspace.board.scene.top(),
            )),
            RotateCw | RotateCcw | FlipHorizontal | FlipVertical => {
                Intent::Commands(transform_selection(
                    &self.workspace.board.scene,
                    &self.workspace.board.selection,
                    |t| match action {
                        RotateCw => rotated(t, 1.),
                        RotateCcw => rotated(t, -1.),
                        FlipHorizontal => mirrored(t, 0),
                        _ => mirrored(t, 1),
                    },
                ))
            }
            ResetTransform | ResetCrop => Intent::OriginalGeometry(
                items.iter().map(|i| i.id).collect(),
                if action == ResetCrop {
                    moth_platform::export::Geometry::Crop
                } else {
                    moth_platform::export::Geometry::All
                },
            ),
            NudgeLeft | NudgeRight | NudgeUp | NudgeDown | NudgeLeftFast | NudgeRightFast
            | NudgeUpFast | NudgeDownFast => {
                let delta = match action {
                    NudgeLeft => [-1., 0.],
                    NudgeRight => [1., 0.],
                    NudgeUp => [0., -1.],
                    NudgeDown => [0., 1.],
                    NudgeLeftFast => [-10., 0.],
                    NudgeRightFast => [10., 0.],
                    NudgeUpFast => [0., -10.],
                    _ => [0., 10.],
                };
                Intent::Commands(arrange::translate(
                    &items,
                    delta,
                    false,
                    self.workspace.board.scene.top(),
                ))
            }
            BringFront | SendBack | BringForward | SendBackward => {
                Intent::Commands(arrange::reorder(
                    &self.workspace.board.scene,
                    &items.iter().map(|item| item.id).collect(),
                    matches!(action, BringFront | BringForward),
                    matches!(action, BringFront | SendBack),
                ))
            }
            _ => return None,
        };
        Some(intent)
    }
}
