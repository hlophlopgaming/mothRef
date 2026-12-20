// SPDX-License-Identifier: GPL-3.0-or-later
//! List editing works on the note source and keeps egui's selection and undo history.
use egui::text::{CCursor, CCursorRange};
use egui::{Event, Key, Modifiers, TextEdit};
use moth_scene::NoteLine;
use std::ops::Range;

use super::Editing;

mod draft;
pub(super) use draft::{Buffer, Draft, ListBreak};

fn byte(text: &str, cursor: CCursor) -> usize {
    text.char_indices()
        .nth(cursor.index.into())
        .map_or(text.len(), |(offset, _)| offset)
}

fn parse_line(line: &str, markup: bool) -> (&str, NoteLine, &str) {
    if markup {
        NoteLine::parse(line)
    } else {
        ("", NoteLine::Plain, line)
    }
}

fn caret(text: &str, offset: usize) -> CCursor {
    CCursor::new(text[..offset].chars().count())
}

fn lines(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = if range.start < range.end && text[..range.end].ends_with('\n') {
        range.end - 1
    } else {
        text[range.end..]
            .find('\n')
            .map_or(text.len(), |at| at + range.end)
    };
    start..end
}

fn apply_changes(
    draft: &mut Draft,
    selection: CCursorRange,
    changes: Vec<(Range<usize>, String)>,
) -> CCursorRange {
    let text = &draft.text;
    let mut ends = [
        byte(text, selection.primary),
        byte(text, selection.secondary),
    ];
    for (span, replacement) in changes.into_iter().rev() {
        for end in &mut ends {
            if *end >= span.start {
                *end = if *end >= span.end {
                    *end - span.len() + replacement.len()
                } else {
                    span.start + replacement.len()
                };
            }
        }
        draft.replace(span, &replacement);
    }
    CCursorRange {
        primary: caret(&draft.text, ends[0]),
        secondary: caret(&draft.text, ends[1]),
        h_pos: None,
    }
}

#[derive(Clone)]
pub(in crate::app) struct Snapshot {
    cursor: CCursorRange,
    draft: Draft,
    markup: bool,
    font_size: f32,
    color: u8,
}

impl Snapshot {
    fn new(editing: &Editing, cursor: CCursorRange) -> Self {
        Self {
            cursor,
            draft: editing.draft.clone(),
            markup: editing.markup,
            font_size: editing.font_size,
            color: editing.color,
        }
    }
}

impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.draft == other.draft
            && self.markup == other.markup
            && self.font_size == other.font_size
            && self.color == other.color
    }
}

pub(in crate::app) type History = egui::util::undoer::Undoer<Snapshot>;

/// Draft-level undo stores formatting alongside text and cursor positions.
pub(super) fn history() -> History {
    egui::util::undoer::Undoer::with_settings(egui::util::undoer::Settings {
        max_undos: 32,
        ..Default::default()
    })
}

fn record(
    ctx: &egui::Context,
    id: egui::Id,
    editing: &mut Editing,
    mut state: egui::text_edit::TextEditState,
    before: Snapshot,
    after: CCursorRange,
) {
    let current = Snapshot::new(editing, after);
    editing.history.add_undo(&before);
    editing.history.feed_state(ctx.input(|i| i.time), &current);
    editing.history.add_undo(&current);
    editing.error = None;
    state.cursor.set_char_range(Some(after));
    TextEdit::store_state(ctx, id, state);
}

pub(super) fn cursor(ctx: &egui::Context, id: egui::Id) -> CCursorRange {
    TextEdit::load_state(ctx, id)
        .and_then(|state| state.cursor.char_range())
        .unwrap_or_default()
}

pub(super) fn history_available(
    ctx: &egui::Context,
    id: egui::Id,
    editing: &Editing,
    redo: bool,
) -> bool {
    let current = Snapshot::new(editing, cursor(ctx, id));
    if redo {
        editing.history.has_redo(&current)
    } else {
        editing.history.has_undo(&current)
    }
}

pub(super) fn restore_history(
    ctx: &egui::Context,
    id: egui::Id,
    editing: &mut Editing,
    redo: bool,
) {
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let current = Snapshot::new(editing, state.cursor.char_range().unwrap_or_default());
    let restore = if redo {
        editing.history.redo(&current)
    } else {
        editing.history.undo(&current)
    };
    if let Some(snapshot) = restore {
        editing.draft = snapshot.draft.clone();
        editing.markup = snapshot.markup;
        editing.font_size = snapshot.font_size;
        editing.color = snapshot.color;
        editing.inline_typing = None;
        editing.error = None;
        editing.focus = true;
        state.cursor.set_char_range(Some(snapshot.cursor));
        TextEdit::store_state(ctx, id, state);
        ctx.request_repaint();
    }
}

pub(super) fn record_input(ctx: &egui::Context, editing: &mut Editing, cursor: CCursorRange) {
    let current = Snapshot::new(editing, cursor);
    editing.history.feed_state(ctx.input(|i| i.time), &current);
}

pub(super) fn set_font_size(ctx: &egui::Context, id: egui::Id, editing: &mut Editing, size: f32) {
    let state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let cursor = state.cursor.char_range().unwrap_or_default();
    let before = Snapshot::new(editing, cursor);
    editing.font_size = size;
    record(ctx, id, editing, state, before, cursor);
}

pub(super) fn set_color(ctx: &egui::Context, id: egui::Id, editing: &mut Editing, color: u8) {
    let state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let cursor = state.cursor.char_range().unwrap_or_default();
    let before = Snapshot::new(editing, cursor);
    editing.color = color;
    editing.focus = true;
    record(ctx, id, editing, state, before, cursor);
}

/// Applies a toolbar style to the current paragraph or every selected paragraph.
pub(super) fn format(ctx: &egui::Context, id: egui::Id, editing: &mut Editing, style: NoteLine) {
    let state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let selection = state.cursor.char_range().unwrap_or_default();
    let before = Snapshot::new(editing, selection);
    let left = byte(&before.draft.text, selection.primary);
    let right = byte(&before.draft.text, selection.secondary);
    let span = lines(&before.draft.text, left.min(right)..left.max(right));
    let selected = &before.draft.text[span.clone()];
    let markup = editing.markup;
    let same = |left, right| std::mem::discriminant(&left) == std::mem::discriminant(&right);
    let remove = selected
        .split('\n')
        .all(|line| same(parse_line(line, markup).1, style));
    let mut at = span.start;
    let mut number = 1u32;
    let mut changes = Vec::new();
    for line in selected.split('\n') {
        let (indent, old, body) = parse_line(line, markup);
        let start = at + indent.len();
        let end = at + line.len() - body.len();
        if !remove && old.is_list() && same(old, style) && !matches!(style, NoteLine::Numbered(_)) {
            at += line.len() + 1;
            continue;
        }
        let prefix = match style {
            _ if remove => String::new(),
            NoteLine::Numbered(_) => {
                let prefix = NoteLine::Numbered(number).prefix().into_owned();
                number += 1;
                prefix
            }
            _ => style.prefix().into_owned(),
        };
        changes.push((start..end, prefix));
        at += line.len() + 1;
    }
    let mut draft = before.draft.clone();
    let selection = apply_changes(&mut draft, selection, changes);
    if draft.text.len() <= moth_scene::MAX_NOTE_BYTES {
        editing.draft = draft;
        editing.markup = true;
        record(ctx, id, editing, state, before, selection);
    }
    editing.focus = true;
}

pub(super) fn insert_link(ctx: &egui::Context, editing: &mut Editing) {
    let id = super::canvas::note_editor_id(editing.id);
    let state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let selection = state.cursor.char_range().unwrap_or_default();
    let (begin, end) = selection_bytes(&editing.draft.text, selection);
    let text = &editing.draft.text;
    let label = &text[begin..end];
    if label.contains('\n') {
        return;
    }
    let label = if label.is_empty() {
        moth_ui::text(moth_ui::Text::JumpToItem)
    } else {
        label
    };
    let lead = if begin == 0 || text[..begin].ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let tail = if end == text.len() || text[end..].starts_with('\n') {
        ""
    } else {
        "\n"
    };
    let link = format!("{lead}[{label}](){tail}");
    if text.len() - (end - begin) + link.len() > moth_scene::MAX_NOTE_BYTES {
        return;
    }
    let at = begin + link.len() - tail.len() - 1;
    let before = Snapshot::new(editing, selection);
    editing.draft.replace(begin..end, &link);
    editing.markup = true;
    editing.focus = true;
    let cursor = CCursorRange::one(caret(&editing.draft.text, at));
    record(ctx, id, editing, state, before, cursor);
}

pub(super) fn copied_style(ctx: &egui::Context) -> Option<u8> {
    ctx.data(|d| d.get_temp(egui::Id::unique("note_format")))
}

pub(super) fn transfer_style(ctx: &egui::Context, editing: &mut Editing, paste: bool) {
    let id = super::canvas::note_editor_id(editing.id);
    let state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let selection = state.cursor.char_range().unwrap_or_default();
    if !paste {
        let style = active_inline(editing, selection);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("note_format"), style));
    } else if let Some(style) = copied_style(ctx) {
        let (start, end) = selection_bytes(&editing.draft.text, selection);
        if start == end {
            editing.inline_typing = Some(style);
        } else {
            let before = Snapshot::new(editing, selection);
            for (value, b) in editing.draft.styles[start..end]
                .iter_mut()
                .zip(editing.draft.text[start..end].bytes())
            {
                *value = if b == b'\n' { 0 } else { style };
            }
            editing.inline_typing = None;
            editing.markup = true;
            record(ctx, id, editing, state, before, selection);
        }
    }
    editing.focus = true;
}

/// Toggles a style independently of the other styles on the selection.
pub(super) fn format_inline(ctx: &egui::Context, id: egui::Id, editing: &mut Editing, bit: u8) {
    let state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let selection = state.cursor.char_range().unwrap_or_default();
    let (begin, end) = selection_bytes(&editing.draft.text, selection);
    let before = Snapshot::new(editing, selection);
    let active = active_inline(editing, selection);
    if begin == end {
        editing.inline_typing = Some(if bit == 0 { 0 } else { active ^ bit });
    } else {
        for (style, &byte) in editing.draft.styles[begin..end]
            .iter_mut()
            .zip(&editing.draft.text.as_bytes()[begin..end])
        {
            if byte == b'\n' {
                continue;
            }
            if bit == 0 {
                *style = 0;
            } else if active & bit != 0 {
                *style &= !bit;
            } else {
                *style |= bit;
            }
        }
        editing.markup = true;
        editing.inline_typing = None;
        record(ctx, id, editing, state, before, selection);
    }
    editing.focus = true;
    ctx.request_repaint();
}

pub(super) fn can_clear_inline(ctx: &egui::Context, id: egui::Id, editing: &Editing) -> bool {
    let selection = cursor(ctx, id);
    let (begin, end) = selection_bytes(&editing.draft.text, selection);
    if begin == end {
        active_inline(editing, selection) != 0
    } else {
        editing.draft.styles[begin..end]
            .iter()
            .any(|&style| style != 0)
    }
}

pub(super) fn active_lines(editing: &Editing, selection: CCursorRange) -> Option<NoteLine> {
    let text = &editing.draft.text;
    let (start, end) = selection_bytes(text, selection);
    let mut styles = text[lines(text, start..end)]
        .split('\n')
        .map(|line| std::mem::discriminant(&parse_line(line, editing.markup).1));
    let first = styles.next()?;
    [
        NoteLine::Title,
        NoteLine::Quote,
        NoteLine::Code,
        NoteLine::Center,
        NoteLine::Heading,
        NoteLine::Bullet,
        NoteLine::Numbered(1),
        NoteLine::Check(false),
    ]
    .into_iter()
    .find(|style| std::mem::discriminant(style) == first && styles.all(|style| style == first))
}

pub(super) fn active_inline(editing: &Editing, selection: CCursorRange) -> u8 {
    let (begin, end) = selection_bytes(&editing.draft.text, selection);
    if begin == end {
        editing.inline_typing.unwrap_or_else(|| {
            editing.draft.text[..begin]
                .chars()
                .next_back()
                .filter(|ch| *ch != '\n')
                .map_or(0, |ch| editing.draft.styles[begin - ch.len_utf8()])
        })
    } else {
        editing.draft.styles[begin..end]
            .iter()
            .copied()
            .zip(editing.draft.text[begin..end].bytes())
            .filter_map(|(style, byte)| (byte != b'\n').then_some(style))
            .reduce(|a, b| a & b)
            .unwrap_or(0)
    }
}

fn selection_bytes(text: &str, selection: CCursorRange) -> (usize, usize) {
    let a = byte(text, selection.primary);
    let b = byte(text, selection.secondary);
    (a.min(b), a.max(b))
}

/// Turns a typed dash/space or checklist prefix into its visible editor marker
/// after egui processes the text event, so the caret and IME stay in its control.
pub(super) fn show_typed_marker(
    ctx: &egui::Context,
    editing: &mut Editing,
    output: &egui::text_edit::TextEditOutput,
) {
    if !editing.markup || !output.response.changed() {
        return;
    }
    let Some(selection) = output
        .cursor_range
        .filter(|range| range.primary == range.secondary)
    else {
        return;
    };
    let offset = byte(&editing.draft.text, selection.primary);
    let start = editing.draft.text[..offset]
        .rfind('\n')
        .map_or(0, |at| at + 1);
    let raw = &editing.draft.text[start..offset];
    let (indent, style, body) = NoteLine::parse(raw);
    if !body.is_empty()
        || !matches!(style, NoteLine::Bullet | NoteLine::Check(_))
        || raw[indent.len()..] == style.prefix()
    {
        return;
    }
    let range = start + indent.len()..offset;
    let before = Snapshot::new(editing, selection);
    let selection = apply_changes(
        &mut editing.draft,
        selection,
        vec![(range, style.prefix().into_owned())],
    );
    record(
        ctx,
        output.response.id,
        editing,
        output.state.clone(),
        before,
        selection,
    );
    ctx.request_repaint();
}

const INDENT: &str = "  ";

fn enter(draft: &mut Draft, selection: Range<usize>, soft: bool) -> Option<usize> {
    let text = &draft.text;
    let line_start = text[..selection.start].rfind('\n').map_or(0, |at| at + 1);
    let line_end = text[selection.start..]
        .find('\n')
        .map_or(text.len(), |at| at + selection.start);
    let line = &text[line_start..line_end];
    let (indent, style, body) = NoteLine::parse(line);
    let item_start = line_start + line.len() - body.len();
    let (indent, style, body, item_start) =
        if style.is_list() || matches!(style, NoteLine::Code | NoteLine::Quote) {
            (indent, style, body, item_start)
        } else {
            // A soft return leaves an indented continuation of the preceding item.
            let (indent, style, _) = text[..line_start]
                .split_terminator('\n')
                .rev()
                .map(NoteLine::parse)
                .find(|(_, style, body)| style.is_list() || !body.starts_with(INDENT))?;
            if !style.is_list() || !line.starts_with(&format!("{indent}{INDENT}")) {
                return None;
            }
            (indent, style, line, line_start)
        };
    if selection.start < item_start {
        return None;
    }
    if !soft && body.trim().is_empty() && selection.is_empty() {
        draft.replace(line_start..line_end, "");
        return Some(line_start);
    }
    let next = match style {
        NoteLine::Numbered(number) => NoteLine::Numbered(number.saturating_add(1)),
        NoteLine::Check(_) => NoteLine::Check(false),
        _ => style,
    };
    let prefix = if soft {
        format!("\n{indent}{INDENT}")
    } else {
        format!("\n{indent}{}", next.prefix())
    };
    if text.len() - selection.len() + prefix.len() > moth_scene::MAX_NOTE_BYTES {
        return None;
    }
    let offset = selection.start + prefix.len();
    let depth = indent.len();
    draft.replace(selection, &prefix);
    if !soft && let NoteLine::Numbered(number) = next {
        renumber_following(draft, offset, number, depth);
    }
    Some(offset)
}

fn renumber_following(draft: &mut Draft, offset: usize, mut number: u32, depth: usize) {
    let text = &draft.text;
    let mut changes = Vec::new();
    let mut start = offset;
    for line in text[offset..].split('\n').skip(1) {
        start = text[start..]
            .find('\n')
            .map_or(text.len(), |at| start + at + 1);
        let (indent, style, body) = NoteLine::parse(line);
        if indent.len() > depth || (!style.is_list() && line.starts_with(INDENT)) {
            continue;
        }
        if indent.len() != depth || !matches!(style, NoteLine::Numbered(_)) {
            break;
        }
        number = number.saturating_add(1);
        changes.push((
            start + depth..start + line.len() - body.len(),
            NoteLine::Numbered(number).prefix(),
        ));
    }
    for (span, prefix) in changes.into_iter().rev() {
        if draft.text.len() - span.len() + prefix.len() <= moth_scene::MAX_NOTE_BYTES {
            draft.replace(span, &prefix);
        }
    }
}

fn indent(draft: &mut Draft, selection: CCursorRange, outdent: bool) -> Option<CCursorRange> {
    let text = &draft.text;
    let start = byte(text, selection.primary);
    let end = byte(text, selection.secondary);
    let span = lines(text, start.min(end)..start.max(end));
    let mut at = span.start;
    let mut changes = Vec::new();
    let selected = &text[span];
    if selected.is_empty() {
        return None;
    }
    for line in selected.split('\n') {
        if !line.is_empty() {
            if outdent {
                let remove = if line.starts_with('\t') {
                    1
                } else {
                    line.bytes()
                        .take(INDENT.len())
                        .take_while(|c| *c == b' ')
                        .count()
                };
                changes.push((at..at + remove, String::new()));
            } else {
                changes.push((at..at, INDENT.to_owned()));
            }
        }
        at += line.len() + 1;
    }
    Some(apply_changes(draft, selection, changes))
}

/// List indentation affects the full selected lines.
pub(super) fn list_indent_key(ui: &egui::Ui, id: egui::Id, editing: &mut Editing) {
    if !editing.markup || !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    let Some(state) = TextEdit::load_state(ui.ctx(), id) else {
        return;
    };
    let Some(selection) = state.cursor.char_range() else {
        return;
    };
    let key = ui.input(|input| {
        if input
            .events
            .iter()
            .any(|event| matches!(event, Event::Ime(_)))
        {
            return None;
        }
        input
            .events
            .iter()
            .enumerate()
            .find_map(|(index, event)| match event {
                Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } if matches!(*modifiers, Modifiers::NONE | Modifiers::SHIFT) => {
                    Some((index, modifiers.shift))
                }
                _ => None,
            })
    });
    let Some((index, shift)) = key else {
        return;
    };
    let before = Snapshot::new(editing, selection);
    let mut draft = before.draft.clone();
    let next = indent(&mut draft, selection, shift);
    let Some(next) = next else { return };
    if draft.text.len() > moth_scene::MAX_NOTE_BYTES {
        return;
    }
    ui.input_mut(|input| {
        input.events.remove(index);
    });
    editing.draft = draft;
    record(ui.ctx(), id, editing, state, before, next);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enter_continues_and_exits_nested_checklists() {
        let mut text = Draft::from_source("  - [x] Готово", false);
        let at = text.text.len();
        let tail = enter(&mut text, at..at, false).unwrap();
        assert_eq!(text.text, "  - [x] Готово\n  □ ");
        enter(&mut text, tail..tail, false).unwrap();
        assert_eq!(text.text, "  - [x] Готово\n");
    }

    #[test]
    fn a_soft_break_preserves_the_number_and_splitting_renumbers_following_items() {
        let mut text = Draft::from_source("1. Первый\n2. Следующий", false);
        let at = "1. Первый".len();
        let continuation = enter(&mut text, at..at, true).unwrap();
        assert_eq!(text.text, "1. Первый\n  \n2. Следующий");
        text.replace(continuation..continuation, "деталь");
        let at = continuation + "деталь".len();
        enter(&mut text, at..at, false).unwrap();
        assert_eq!(text.text, "1. Первый\n  деталь\n2. \n3. Следующий");
    }

    #[test]
    fn indent_and_outdent_preserve_a_multiline_unicode_selection() {
        let mut text = Draft::from_source("- ёж\n- лиса\nостальной текст", false);
        let end = caret(&text.text, "- ёж\n- лиса\n".len());
        let selected =
            indent(&mut text, CCursorRange::two(CCursor::default(), end), false).unwrap();
        assert_eq!(text.text, "  - ёж\n  - лиса\nостальной текст");
        indent(&mut text, selected, true).unwrap();
        assert_eq!(text.text, "- ёж\n- лиса\nостальной текст");
    }
}
