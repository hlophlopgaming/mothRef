// SPDX-License-Identifier: GPL-3.0-or-later
//! Binding editor and command search consume the same action inventory as dispatch.
use super::bindings::{ACTIONS, Action, Chord, Registry};
use moth_ui::{Text, text};

struct Toast {
    action: Action,
    started: std::time::Instant,
}

#[derive(Default)]
pub(super) struct Shortcuts {
    pub registry: Registry,
    pub palette: bool,
    sheet: bool,
    toast: Option<Toast>,
    pub open: bool,
    query: String,
    selected: usize,
    focus: bool,
    draft: Option<Vec<String>>,
    filter: String,
}
impl Shortcuts {
    pub fn feedback(&mut self, action: Action, now: std::time::Instant) {
        // One slot also bounds feedback during rapid alternating shortcuts.
        self.toast = Some(Toast {
            action,
            started: now,
        });
    }
    /// A quiet pill naming the action a key ran: shown briefly, never in the way of
    /// the pointer, gone on its own.
    pub fn toast(&mut self, ctx: &egui::Context, enabled: bool, reduced_motion: bool) {
        const SHOWN: f32 = 1.4;
        const FADE: f32 = 0.35;
        if !enabled || self.palette {
            self.toast = None;
        }
        let Some(toast) = &mut self.toast else {
            return;
        };
        let age = toast.started.elapsed().as_secs_f32();
        let alpha = if age <= SHOWN {
            1.
        } else {
            ((SHOWN + FADE - age) / FADE).clamp(0., 1.)
        };
        if alpha == 0. {
            self.toast = None;
            return;
        }
        let tokens = moth_ui::tokens(ctx);
        let gap = tokens.space_m as f32;
        let viewport = ctx.content_rect();
        let bottom = moth_ui::layout::bottom(ctx, viewport);
        let label = text(toast.action.label());
        let keys = self.registry.label(toast.action);
        egui::Area::new(egui::Id::unique("hotkey_feedback"))
            .order(egui::Order::Foreground)
            .interactable(false)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(viewport.center().x, bottom - gap))
            .show(ctx, |ui| {
                ui.set_opacity(if reduced_motion { alpha.ceil() } else { alpha });
                egui::Frame::popup(ui.style())
                    .corner_radius(tokens.radius_l)
                    .inner_margin(egui::Margin::symmetric(
                        tokens.space_m as i8,
                        tokens.space_xs as i8,
                    ))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(label);
                            if !keys.is_empty() {
                                egui::Frame::new()
                                    .fill(tokens.surface_raised)
                                    .stroke(egui::Stroke::new(1., tokens.border))
                                    .corner_radius(tokens.radius_s)
                                    .inner_margin(egui::Margin::symmetric(tokens.space_xs as i8, 0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(keys)
                                                .monospace()
                                                .color(tokens.text_muted),
                                        );
                                    });
                            }
                        });
                    });
            });
        if age < SHOWN {
            ctx.request_repaint_after(std::time::Duration::from_secs_f32(SHOWN - age));
        } else {
            ctx.request_repaint();
        }
    }
    pub fn blocked(&self) -> bool {
        self.open || self.palette || self.sheet
    }
    pub fn open_cheatsheet(&mut self) {
        self.sheet = true;
        self.open = false;
        self.palette = false;
        self.filter.clear();
        self.focus = true;
    }
    pub fn open_palette(&mut self) {
        self.sheet = false;
        self.palette = true;
        self.open = false;
        self.query.clear();
        self.selected = 0;
        self.focus = true;
    }
    pub fn open_settings(&mut self) {
        self.sheet = false;
        self.open = true;
        self.palette = false;
        self.filter.clear();
        self.preview(self.registry.clone());
    }
    fn preview(&mut self, registry: Registry) {
        self.draft = Some(
            ACTIONS
                .iter()
                .map(|a| registry.get(*a).map_or_else(String::new, Chord::encode))
                .collect(),
        );
    }
    fn candidate(&self) -> Option<Registry> {
        let mut registry = self.registry.clone();
        for (action, value) in ACTIONS.iter().zip(self.draft.as_ref()?) {
            let chord = if value.is_empty() {
                None
            } else {
                let chord = Chord::parse(value)?;
                if action.pointer() != matches!(chord.trigger, super::bindings::Trigger::Drag(..)) {
                    return None;
                }
                Some(chord)
            };
            registry.entries[*action as usize] = chord;
        }
        Some(registry)
    }
    pub fn results(&self) -> Vec<Action> {
        let query = self.query.trim().to_lowercase();
        ACTIONS
            .iter()
            .copied()
            .filter(|a| {
                !a.pointer()
                    && !matches!(
                        a,
                        Action::Palette
                            | Action::AddedHorizontal
                            | Action::AddedVertical
                            | Action::AddedGrid
                            | Action::AddedOptimal
                            | Action::UndoAdded
                            | Action::DismissAdded
                            | Action::UpdateComposition
                            | Action::CloseReferences
                            | Action::SwapImages
                            | Action::PickPoints
                            | Action::ResetCompare
                            | Action::ApplyTags
                    )
                    && (text(a.label()).to_lowercase().contains(&query)
                        || a.id().to_lowercase().contains(&query)
                        || self.registry.label(*a).to_lowercase().contains(&query))
            })
            .collect()
    }
    fn settings_results(&self) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        super::settings::SCHEMA
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.in_settings()
                    && format!(
                        "{} {} {} {}",
                        text(Text::Settings),
                        text(e.section.label()),
                        text(e.label),
                        e.key
                    )
                    .to_lowercase()
                    .contains(&query)
            })
            .map(|(index, _)| index)
            .collect()
    }
    /// Returns one action and whether preferences changed; board writes stay in App.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        enabled: &impl Fn(Action) -> bool,
    ) -> (Option<Action>, bool, Option<usize>) {
        let mut action = None;
        let mut setting = None;
        let mut changed = false;
        if self.sheet {
            let response = moth_ui::theme::dialog(
                ui.ctx(),
                egui::Id::unique("shortcut_cheatsheet"),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width((ui.ctx().content_rect().width() - 40.).clamp(1., 480.));
                moth_ui::icons::dialog_title(ui, text(Text::CheatSheet));
                let input = ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text(text(Text::SearchActions))
                        .desired_width(f32::INFINITY)
                        .char_limit(128),
                );
                if self.focus {
                    input.request_focus();
                    self.focus = false;
                }
                let query = self.filter.to_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(ui.ctx().content_rect().height() * 0.65)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for category in [
                            Text::CategoryBoard,
                            Text::CategoryView,
                            Text::CategoryEdit,
                            Text::CategoryPointer,
                        ] {
                            let actions: Vec<_> = ACTIONS
                                .iter()
                                .filter(|a| {
                                    a.category() == category
                                        && (text(a.label()).to_lowercase().contains(&query)
                                            || a.id().to_lowercase().contains(&query)
                                            || self
                                                .registry
                                                .label(**a)
                                                .to_lowercase()
                                                .contains(&query)
                                            || text(category).to_lowercase().contains(&query))
                                })
                                .collect();
                            if actions.is_empty() {
                                continue;
                            }
                            ui.label(egui::RichText::new(text(category)).strong());
                            for action in actions {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.monospace(self.registry.label(*action));
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| ui.label(text(action.label())),
                                        );
                                    },
                                );
                            }
                        }
                    });
                if ui.button(text(Text::Shortcuts)).clicked() {
                    self.open_settings();
                }
                if ui.button(text(Text::Cancel)).clicked() {
                    self.sheet = false;
                }
            });
            if response.should_close() {
                self.sheet = false;
            }
        }
        if self.palette {
            let response = moth_ui::theme::dialog(ui.ctx(), egui::Id::unique("command_palette"))
                .show(ui.ctx(), |ui| {
                    ui.set_width((ui.ctx().content_rect().width() - 40.).clamp(1., 560.));
                    let height = (ui.ctx().content_rect().height() * 0.7).min(500.);
                    ui.set_height(height);
                    moth_ui::icons::dialog_title(ui, text(Text::CommandPalette));
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .hint_text(text(Text::SearchActions))
                            .char_limit(128)
                            .desired_width(f32::INFINITY),
                    );
                    let reset = self.focus || input.changed();
                    if self.focus {
                        input.request_focus();
                        self.focus = false;
                    }
                    let results = self.results();
                    let settings = self.settings_results();
                    let total = results.len() + settings.len();
                    let available: Vec<_> = results
                        .iter()
                        .enumerate()
                        .filter(|(_, action)| enabled(**action))
                        .map(|(index, _)| index)
                        .chain(results.len()..total)
                        .collect();
                    let reselect = reset || !available.contains(&self.selected);
                    if reselect {
                        self.selected = available.first().copied().unwrap_or(0);
                    }
                    let cursor = available
                        .iter()
                        .position(|index| *index == self.selected)
                        .unwrap_or(0);
                    let navigating = ui.input(|i| {
                        i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)
                    });
                    // egui schedules directional focus before the palette consumes the key.
                    if navigating && input.has_focus() {
                        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                    }
                    let reveal = reselect || navigating;
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown))
                    {
                        self.selected = available
                            .get((cursor + 1).min(available.len().saturating_sub(1)))
                            .copied()
                            .unwrap_or(0);
                    }
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                        self.selected = available
                            .get(cursor.saturating_sub(1))
                            .copied()
                            .unwrap_or(0);
                    }
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                        action = results.get(self.selected).copied().filter(|a| enabled(*a));
                        if self.selected >= results.len() {
                            setting = settings.get(self.selected - results.len()).copied();
                        }
                        if action.is_none() && setting.is_none() {
                            input.request_focus();
                        }
                    }
                    let footer = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
                    let mut list = egui::ScrollArea::vertical()
                        .animated(false)
                        .max_height((ui.available_height() - footer).max(1.))
                        .auto_shrink([false, false]);
                    if reset {
                        list = list.vertical_scroll_offset(0.);
                    }
                    list.show(ui, |ui| {
                        if total == 0 {
                            ui.label(text(Text::NoActions));
                        }
                        for (index, candidate) in results.iter().enumerate() {
                            let selected = !available.is_empty() && index == self.selected;
                            let response = ui
                                .add_enabled_ui(enabled(*candidate), |ui| {
                                    ui.add_sized(
                                        [ui.available_width(), ui.spacing().interact_size.y],
                                        egui::Button::selectable(selected, text(candidate.label()))
                                            .shortcut_text(self.registry.label(*candidate)),
                                    )
                                })
                                .inner;
                            if selected && reveal {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                action = Some(*candidate);
                            }
                        }
                        if !settings.is_empty() {
                            ui.strong(text(Text::Settings));
                        }
                        for (offset, index) in settings.iter().enumerate() {
                            let entry = &super::settings::SCHEMA[*index];
                            let label = format!(
                                "{} › {} › {}",
                                text(Text::Settings),
                                text(entry.section.label()),
                                text(entry.label)
                            );
                            let response = ui.add_sized(
                                [ui.available_width(), ui.spacing().interact_size.y],
                                egui::Button::selectable(
                                    self.selected == results.len() + offset,
                                    label,
                                )
                                .shortcut_text(""),
                            );
                            if response.clicked() {
                                setting = Some(*index);
                            }
                            if reveal && self.selected == results.len() + offset {
                                response.scroll_to_me(None);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button(text(Text::Cancel)).clicked() {
                            self.palette = false;
                        }
                        if !available.is_empty() {
                            let hint = ui.painter().layout_no_wrap(
                                text(Text::PaletteKeys).to_owned(),
                                egui::TextStyle::Body.resolve(ui.style()),
                                moth_ui::tokens(ui.ctx()).text_muted,
                            );
                            if hint.size().x <= ui.available_width() {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(hint);
                                    },
                                );
                            }
                        }
                    });
                });
            if response.should_close() || action.is_some() || setting.is_some() {
                self.palette = false;
            }
        }
        if self.open {
            let response = moth_ui::theme::dialog(ui.ctx(), egui::Id::unique("shortcut_settings"))
                .show(ui.ctx(), |ui| {
                    ui.set_width((ui.ctx().content_rect().width() - 40.).clamp(1., 700.));
                    egui::ScrollArea::vertical()
                        .id_salt("shortcut_modal_body")
                        .max_height((ui.ctx().content_rect().height() - 60.).max(1.))
                        .show(ui, |ui| {
                            moth_ui::icons::dialog_title(ui, text(Text::Shortcuts));
                            ui.label(text(Text::BindingHelp));
                            ui.label(text(Text::PresetHelp));
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(text(Text::Defaults)).clicked() {
                                    self.preview(Registry::default());
                                }
                                if ui.button("BeeRef").clicked() {
                                    self.preview(self.registry.preset(false));
                                }
                                if ui.button("PureRef").clicked() {
                                    self.preview(self.registry.preset(true));
                                }
                            });
                            ui.add(
                                egui::TextEdit::singleline(&mut self.filter)
                                    .hint_text(text(Text::SearchActions))
                                    .char_limit(128),
                            );
                            let filter = self.filter.to_lowercase();
                            if let Some(draft) = &mut self.draft {
                                egui::ScrollArea::vertical()
                                    .max_height(ui.ctx().content_rect().height() * 0.45)
                                    .show(ui, |ui| {
                                        egui::Grid::new("bindings").striped(true).show(ui, |ui| {
                                            ui.label(text(Text::BindingAction));
                                            ui.label(text(Text::BindingProposed));
                                            ui.label(text(Text::BindingCurrent));
                                            ui.end_row();
                                            for (index, action) in ACTIONS.iter().enumerate() {
                                                if *action == Action::UpdateComposition
                                                    || !text(action.label())
                                                        .to_lowercase()
                                                        .contains(&filter)
                                                        && !action
                                                            .id()
                                                            .to_lowercase()
                                                            .contains(&filter)
                                                {
                                                    continue;
                                                }
                                                let label = ui.label(text(action.label()));
                                                ui.add(
                                                    egui::TextEdit::singleline(&mut draft[index])
                                                        .char_limit(80)
                                                        .desired_width(
                                                            (ui.available_width() * 0.5)
                                                                .clamp(60., 170.),
                                                        ),
                                                )
                                                .labelled_by(label.id);
                                                ui.label(self.registry.label(*action));
                                                ui.end_row();
                                            }
                                        });
                                    });
                            }
                            let candidate = self.candidate();
                            let valid =
                                candidate.as_ref().is_some_and(|c| c.conflicts().is_empty());
                            if candidate.is_none() {
                                ui.colored_label(
                                    moth_ui::tokens(ui.ctx()).danger,
                                    text(Text::InvalidBinding),
                                );
                            }
                            if let Some(candidate) = &candidate {
                                for (a, b) in candidate.conflicts() {
                                    ui.colored_label(
                                        moth_ui::tokens(ui.ctx()).danger,
                                        format!(
                                            "{}: {} ↔ {} ({})",
                                            text(Text::BindingConflict),
                                            text(a.label()),
                                            text(b.label()),
                                            candidate.label(a)
                                        ),
                                    );
                                }
                                let changes: Vec<_> = ACTIONS
                                    .iter()
                                    .filter(|a| self.registry.get(**a) != candidate.get(**a))
                                    .collect();
                                if !changes.is_empty() {
                                    ui.label(text(Text::BindingPreview));
                                    egui::ScrollArea::vertical()
                                        .id_salt("binding_preview")
                                        .max_height(110.)
                                        .show(ui, |ui| {
                                            for a in changes {
                                                ui.label(format!(
                                                    "{}: {} → {}",
                                                    text(a.label()),
                                                    self.registry.label(*a),
                                                    candidate.label(*a)
                                                ));
                                            }
                                        });
                                }
                            }
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(valid, egui::Button::new(text(Text::Apply)))
                                    .clicked()
                                {
                                    if let Some(candidate) = candidate {
                                        self.registry = candidate;
                                        changed = true;
                                    }
                                    self.open = false;
                                }
                                if ui.button(text(Text::Cancel)).clicked() {
                                    self.open = false;
                                }
                            });
                        });
                });
            if response.should_close() {
                self.open = false;
            }
        }
        (action, changed, setting)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_feedback_stacks_above_the_bottom_toolbar() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::DARK);
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 600.));
        let mut state = Shortcuts::default();
        let enabled = vec![true; ACTIONS.len()];
        state.feedback(Action::Next, std::time::Instant::now());
        let mut settings = super::super::settings::Settings::default();
        for _ in 0..3 {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    ..Default::default()
                },
                |ui| {
                    super::super::surfaces::toolbar(
                        ui.ctx(),
                        viewport,
                        &enabled,
                        &state.registry,
                        super::super::surfaces::ToolbarView {
                            zoom: 1.,
                            tool: super::super::gesture::Tool::Select,
                            writing: false,
                        },
                        &mut settings,
                    );
                    state.toast(ui.ctx(), true, true);
                },
            )
            .textures_delta
            .clear();
        }
        ctx.memory(|memory| {
            let toolbar = memory.area_rect(moth_ui::layout::toolbar_id()).unwrap();
            let toast = memory
                .area_rect(egui::Id::unique("hotkey_feedback"))
                .unwrap();
            assert!(toast.bottom() < toolbar.top());
        });
    }
    #[test]
    fn settings_search_finds_sections_and_rows() {
        let mut state = Shortcuts::default();
        for query in ["settings", "memory", "  zoom  "] {
            state.query = query.into();
            assert!(!state.settings_results().is_empty(), "{query}");
        }
        assert_eq!(state.registry.label(Action::Shortcuts), "/");
    }
    #[test]
    fn feedback_replaces_repeats_and_expires_or_disables() {
        let ctx = egui::Context::default();
        let mut state = Shortcuts::default();
        let now = std::time::Instant::now();
        state.feedback(Action::Save, now - std::time::Duration::from_secs(10));
        state.feedback(Action::Save, now);
        assert_eq!(state.toast.as_ref().unwrap().started, now);
        state.feedback(Action::Next, now);
        assert_eq!(state.toast.as_ref().unwrap().action, Action::Next);
        state.toast.as_mut().unwrap().started = now - std::time::Duration::from_secs(5);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            state.toast(ui.ctx(), true, false)
        })
        .textures_delta
        .clear();
        assert!(state.toast.is_none());
        state.feedback(Action::Next, std::time::Instant::now());
        ctx.run_ui(egui::RawInput::default(), |ui| {
            state.toast(ui.ctx(), true, false)
        })
        .textures_delta
        .clear();
        assert!(state.toast.is_some());
        ctx.run_ui(egui::RawInput::default(), |ui| {
            state.toast(ui.ctx(), false, false)
        })
        .textures_delta
        .clear();
        assert!(state.toast.is_none());
    }
    #[test]
    fn cheat_sheet_and_image_navigation_use_the_registry() {
        let mut state = Shortcuts::default();
        assert_eq!(
            state.registry.key(egui::Key::Slash, Default::default()),
            Some(Action::Shortcuts)
        );
        assert_eq!(
            state.registry.key(egui::Key::PageUp, Default::default()),
            Some(Action::Previous)
        );
        assert_eq!(
            state.registry.key(egui::Key::PageDown, Default::default()),
            Some(Action::Next)
        );
        state.open_cheatsheet();
        assert!(state.blocked());
        state.open_settings();
        assert!(!state.sheet);
        state.open_palette();
        assert!(!state.open);
        for action in ACTIONS {
            assert!(
                [
                    Text::CategoryBoard,
                    Text::CategoryView,
                    Text::CategoryEdit,
                    Text::CategoryPointer
                ]
                .contains(&action.category())
            );
        }
    }
    #[test]
    fn palette_selects_an_enabled_match_before_enter() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let mut state = Shortcuts::default();
        state.open_palette();
        state.query.clear();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            state.show(ui, &|action| action == Action::EditItem);
        });
        assert_eq!(state.results()[state.selected], Action::EditItem);
        output.textures_delta.clear();
    }

    #[test]
    fn filtering_a_scrolled_palette_reveals_the_new_selection() {
        let ctx = egui::Context::default();
        moth_ui::theme(&ctx, &moth_ui::Tokens::LIGHT);
        let mut state = Shortcuts::default();
        state.open_palette();
        let mut frame = |events| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600., 600.),
                )),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                state.show(ui, &|_| true);
            });
            output.textures_delta.clear();
            output.shapes
        };
        frame(vec![]);
        for _ in 0..13 {
            frame(
                [true, false]
                    .map(|pressed| egui::Event::Key {
                        key: egui::Key::ArrowDown,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                    .into(),
            );
        }
        frame(vec![egui::Event::Text("e".into())]);
        let shapes = frame(vec![]);
        assert_eq!(state.query, "e");
        assert_eq!(state.selected, 0);
        let label = text(state.results()[0].label());
        assert!(shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == label && s.clip_rect.contains(t.visual_bounding_rect().center()))));
    }

    #[test]
    fn palette_arrows_enter_and_escape_are_isolated_from_canvas_actions() {
        let ctx = egui::Context::default();
        let mut state = Shortcuts::default();
        state.open_palette();
        let frame = |state: &mut Shortcuts, keys: &[egui::Key], enabled: bool| {
            let mut action = None;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600., 600.),
                )),
                events: keys
                    .iter()
                    .flat_map(|key| {
                        [true, false].map(|pressed| egui::Event::Key {
                            key: *key,
                            physical_key: Some(*key),
                            pressed,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        })
                    })
                    .collect(),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                action = state.show(ui, &|_| enabled).0;
            });
            output.textures_delta.clear();
            action
        };
        frame(&mut state, &[], true);
        frame(&mut state, &[egui::Key::ArrowDown], true);
        assert_eq!(state.selected, 1);
        let expected = state.results()[1];
        assert_eq!(frame(&mut state, &[egui::Key::Enter], true), Some(expected));
        assert!(!state.palette);
        state.open_palette();
        state.query = Action::RotateCw.id().to_owned();
        assert_eq!(state.results(), vec![Action::RotateCw]);
        assert!(state.settings_results().is_empty());
        frame(&mut state, &[], true);
        assert_eq!(frame(&mut state, &[egui::Key::Enter], false), None);
        assert!(state.palette);
        frame(&mut state, &[egui::Key::Escape], true);
        assert!(!state.palette);
    }
    #[test]
    fn search_uses_the_active_binding_and_invalid_drafts_cannot_apply() {
        let mut state = Shortcuts::default();
        state.registry.set(Action::Save, "Alt+F2");
        state.query = "  alt+f2  ".into();
        assert_eq!(state.results(), vec![Action::Save]);
        state.open_settings();
        state.draft.as_mut().unwrap()[Action::Save as usize] = "Mouse1".into();
        assert!(state.candidate().is_none());
        state.preview(state.registry.preset(true));
        assert!(state.candidate().unwrap().conflicts().is_empty());
        state.preview(Registry::default());
        assert_eq!(state.candidate().unwrap(), Registry::default());
    }
}
