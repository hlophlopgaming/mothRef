// SPDX-License-Identifier: GPL-3.0-or-later
use egui::text::{CCursor, CharIndex};
use egui::{Event, Key, Modifiers, TextBuffer};
use moth_scene::{NoteLine, span};
use std::{cell::RefCell, collections::VecDeque, ops::Range};

/// Origin and intent of a single newline that egui will insert this frame.
pub(in crate::app) enum ListBreak {
    Continue,
    Soft,
    Literal,
}

impl ListBreak {
    pub fn from_event(event: &Event) -> Option<Self> {
        match event {
            Event::Key {
                key: Key::Enter,
                pressed: true,
                modifiers,
                ..
            } if modifiers.matches_logically(Modifiers::NONE) => Some(if modifiers.alt {
                Self::Literal
            } else if modifiers.shift {
                Self::Soft
            } else {
                Self::Continue
            }),
            Event::Paste(text) if text == "\n" => Some(Self::Literal),
            _ => None,
        }
    }
}

/// Cursor offsets refer to visible UTF-8 text. Inline styles follow each byte
/// of a character and become delimiters only when writing a note to the board.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::app) struct Draft {
    pub text: String,
    pub styles: Vec<u8>,
}

impl Draft {
    pub fn from_source(text: &str, markup: bool) -> Self {
        let mut draft = Self::default();
        if !markup {
            draft.push(text, 0);
            return draft;
        }
        for line in text.split_inclusive('\n') {
            let (indent, style, body) = NoteLine::parse(line);
            if style == NoteLine::Code || super::super::canvas::link_line(body) {
                draft.push(line, 0);
                continue;
            }
            match style {
                NoteLine::Bullet | NoteLine::Check(_) => {
                    draft.push(indent, 0);
                    draft.push(&style.prefix(), 0);
                }
                _ => draft.push(&line[..line.len() - body.len()], 0),
            }
            for run in moth_scene::inline_spans(body) {
                draft.push(run.text, run.style);
            }
        }
        draft
    }

    fn push(&mut self, text: &str, style: u8) {
        self.text.push_str(text);
        self.styles.resize(self.text.len(), style);
    }

    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        self.styles
            .splice(range.clone(), std::iter::repeat_n(0, text.len()));
        self.text.replace_range(range, text);
    }

    pub fn source(&self, markup: bool) -> String {
        if !markup {
            return self.text.clone();
        }
        let mut result = String::new();
        let mut start = 0;
        for line in self.text.split_inclusive('\n') {
            let (_, style, body) = NoteLine::parse(line);
            if style == NoteLine::Code || super::super::canvas::link_line(body) {
                result.push_str(line);
                start += line.len();
                continue;
            }
            let prefix = line.len() - body.len();
            result.push_str(&line[..prefix]);
            if let Some(body) = body.strip_suffix('\n') {
                self.write_runs(&mut result, start + prefix, body);
                result.push('\n');
            } else {
                self.write_runs(&mut result, start + prefix, body);
            }
            start += line.len();
        }
        result
    }

    fn write_runs(&self, result: &mut String, offset: usize, body: &str) {
        let mut start = 0;
        for group in self.styles[offset..offset + body.len()].chunk_by(|a, b| a == b) {
            let style = group[0];
            let emphasis = match style & (span::BOLD | span::ITALIC) {
                3 => "***",
                span::BOLD => "**",
                span::ITALIC => "*",
                _ => "",
            };
            let marks = [
                (span::STRIKE, "~~"),
                (span::UNDERLINE, "__"),
                (span::HIGHLIGHT, "=="),
                (span::BOLD | span::ITALIC, emphasis),
            ];
            for (bit, marker) in marks {
                if style & bit != 0 {
                    result.push_str(marker);
                }
            }
            let end = start + group.len();
            for ch in body[start..end].chars() {
                if matches!(ch, '\\' | '*' | '_' | '~' | '=') {
                    result.push('\\');
                }
                result.push(ch);
            }
            for (bit, marker) in marks.into_iter().rev() {
                if style & bit != 0 {
                    result.push_str(marker);
                }
            }
            start = end;
        }
    }
}

/// Lets egui edit visible text using its normal keyboard, clipboard and IME handling.
pub(in crate::app) struct Buffer<'a> {
    pub text: &'a mut String,
    pub styles: &'a RefCell<&'a mut Vec<u8>>,
    pub typing: Option<u8>,
    pub replaced_style: Option<(usize, u8)>,
    pub list_breaks: VecDeque<ListBreak>,
}

impl TextBuffer for Buffer<'_> {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        self.text
    }

    fn insert_text(&mut self, text: &str, index: CharIndex) -> usize {
        let at = self.byte_index_from_char_index(index).0;
        let allowed = moth_scene::MAX_NOTE_BYTES.saturating_sub(self.text.len());
        let text = &text[..text.floor_char_boundary(text.len().min(allowed))];
        let mut styles = self.styles.borrow_mut();
        let replaced = self.replaced_style.take().filter(|(index, _)| *index == at);
        let style = self
            .typing
            .or(replaced.map(|(_, style)| style))
            .unwrap_or_else(|| {
                self.text[..at]
                    .chars()
                    .next_back()
                    .filter(|ch| *ch != '\n')
                    .map_or(0, |ch| styles[at - ch.len_utf8()])
            });
        styles.splice(
            at..at,
            text.bytes()
                .map(|byte| if byte == b'\n' { 0 } else { style }),
        );
        self.text.insert_str(at, text);
        text.chars().count()
    }

    fn insert_text_at(&mut self, cursor: &mut CCursor, text: &str, char_limit: usize) {
        // TextEdit dispatches the break after preceding text, IME and cursor events.
        // That position can differ from the widget state at the start of the frame.
        let line_break = (text == "\n")
            .then(|| self.list_breaks.pop_front())
            .flatten();
        if let Some(line_break @ (ListBreak::Continue | ListBreak::Soft)) = line_break {
            let at = self.byte_index_from_char_index(cursor.index).0;
            let mut styles = self.styles.borrow_mut();
            let mut draft = Draft {
                text: std::mem::take(self.text),
                styles: std::mem::take(&mut **styles),
            };
            let next = super::enter(&mut draft, at..at, matches!(line_break, ListBreak::Soft));
            *self.text = draft.text;
            **styles = draft.styles;
            drop(styles);
            self.replaced_style = None;
            if let Some(next) = next {
                *cursor = super::caret(self.text, next);
                return;
            }
        }

        // Preserve the usual TextEdit character limit for ordinary insertions.
        let remaining = char_limit.saturating_sub(self.text.chars().count());
        let end = text
            .char_indices()
            .nth(remaining)
            .map_or(text.len(), |(offset, _)| offset);
        cursor.index += self.insert_text(&text[..end], cursor.index);
    }

    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        let start = self.byte_index_from_char_index(range.start).0;
        let end = self.byte_index_from_char_index(range.end).0;
        let mut styles = self.styles.borrow_mut();
        if start < end {
            self.replaced_style = Some((start, styles[start]));
        }
        styles.drain(start..end);
        self.text.replace_range(start..end, "");
    }

    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Buffer<'static>>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_code_and_attachment_survive_reopening() {
        let path = std::env::temp_dir().join("study__a__b.moth");
        let text = format!(
            "## Заголовок\n> Цитата\n``` **literal** = a_b\n[Этюд]({})",
            path.display()
        );
        let draft = Draft::from_source(&text, true);
        assert_eq!(draft.text, text);
        assert_eq!(draft.source(true), text);
    }

    #[test]
    fn adjacent_styles_and_literal_markers_round_trip() {
        for first in 0..32 {
            for second in 0..32 {
                let mut draft = Draft::default();
                draft.push("ёж*", first);
                draft.push(r"_~\=", second);
                draft.push("\n", 0);
                draft.push("б", second);
                let source = draft.source(true);
                assert_eq!(Draft::from_source(&source, true), draft, "{source:?}");
            }
        }
    }

    #[test]
    fn editing_across_style_boundaries_uses_visible_characters() {
        for style in [
            span::BOLD,
            span::ITALIC,
            span::UNDERLINE,
            span::STRIKE,
            span::HIGHLIGHT,
            31,
        ] {
            let mut draft = Draft::default();
            draft.push("ёж", style);
            draft.push(" хвост", 0);
            {
                let styles = RefCell::new(&mut draft.styles);
                let mut buffer = Buffer {
                    text: &mut draft.text,
                    styles: &styles,
                    typing: None,
                    replaced_style: None,
                    list_breaks: VecDeque::new(),
                };
                buffer.insert_text("\n", CharIndex(1));
                buffer.delete_char_range(CharIndex(2)..CharIndex(3));
                buffer.insert_text("ы", CharIndex(2));
            }
            assert_eq!(draft.text, "ё\nы хвост");
            let source = draft.source(true);
            assert_eq!(Draft::from_source(&source, true), draft, "{source:?}");
            assert_eq!(&draft.styles[3..5], &[style; 2]);
        }
    }
}
