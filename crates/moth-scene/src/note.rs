// SPDX-License-Identifier: GPL-3.0-or-later
//! Line formatting shared by the canvas and vector export.
use std::borrow::Cow;

/// Presentation and editor entry point of a text item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteKind {
    /// A note on a backed card.
    #[default]
    Card,
    /// Text over the board with no card background.
    Label,
    /// A card started as a list.
    List,
}

impl NoteKind {
    /// Name used by the native interface.
    pub fn code(self) -> &'static str {
        match self {
            Self::Card => "note",
            Self::Label => "label",
            Self::List => "list",
        }
    }

    /// Native name, shared by command options and callbacks.
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "note" => Some(Self::Card),
            "label" => Some(Self::Label),
            "list" => Some(Self::List),
            _ => None,
        }
    }
}

/// A formatting prefix recognized at the start of a note line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteLine {
    /// Ordinary text, including escaped formatting prefixes.
    Plain,
    /// A larger heading.
    Heading,
    /// An unordered list entry.
    Bullet,
    /// A numbered list entry.
    Numbered(u32),
    /// A checklist entry with its current state.
    Check(bool),
}

impl NoteLine {
    /// Interprets a line while preserving its raw text for editing.
    pub fn parse(line: &str) -> (&str, Self, &str) {
        let content = line.trim_start_matches([' ', '\t']);
        let indent = &line[..line.len() - content.len()];
        let (style, body) = Self::split_prefix(content);
        if style.is_list() || (indent.is_empty() && style == Self::Heading) {
            return (indent, style, body);
        }
        if let Some(body) = line.strip_prefix('\\')
            && Self::split_prefix(body.trim_start_matches([' ', '\t'])).0 != Self::Plain
        {
            return ("", Self::Plain, body);
        }
        ("", Self::Plain, line)
    }

    fn split_prefix(line: &str) -> (Self, &str) {
        for (prefix, style) in [
            ("# ", Self::Heading),
            ("- [ ] ", Self::Check(false)),
            ("- [x] ", Self::Check(true)),
            ("- [X] ", Self::Check(true)),
            ("• [ ] ", Self::Check(false)),
            ("• [x] ", Self::Check(true)),
            ("• [X] ", Self::Check(true)),
            ("□ ", Self::Check(false)),
            ("▣ ", Self::Check(true)),
            ("- ", Self::Bullet),
            ("• ", Self::Bullet),
        ] {
            if let Some(body) = line.strip_prefix(prefix) {
                return (style, body);
            }
        }
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0
            && let Some(body) = line[digits..].strip_prefix(". ")
            && let Ok(number) = line[..digits].parse()
        {
            return (Self::Numbered(number), body);
        }
        (Self::Plain, line)
    }

    /// Whether this prefix participates in a list.
    pub fn is_list(self) -> bool {
        matches!(self, Self::Bullet | Self::Numbered(_) | Self::Check(_))
    }

    /// The marker prepended to the visible body.
    pub fn marker(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::Bullet => "• ",
            Self::Check(false) => "□ ",
            Self::Check(true) => "▣ ",
            Self::Numbered(number) => return Cow::Owned(format!("{number}. ")),
            _ => "",
        })
    }

    /// Relative heading size in the note's coordinate space.
    pub fn scale(self) -> f32 {
        if self == Self::Heading { 1.35 } else { 1. }
    }

    /// The editable text prefix for this style. List markers stay visible while typing.
    pub fn prefix(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::Plain => "",
            Self::Heading => "# ",
            Self::Bullet => "• ",
            Self::Check(false) => "□ ",
            Self::Check(true) => "▣ ",
            Self::Numbered(number) => return Cow::Owned(format!("{number}. ")),
        })
    }
}

/// Inline style bits carried by a [`NoteSpan`].
pub mod span {
    /// Bold, rendered with the bold face.
    pub const BOLD: u8 = 1;
    /// Italic, rendered with the italic face.
    pub const ITALIC: u8 = 2;
    /// Underlined.
    pub const UNDERLINE: u8 = 4;
    /// Struck through.
    pub const STRIKE: u8 = 8;
    /// A highlighted background.
    pub const HIGHLIGHT: u8 = 16;
}

/// One inline formatting run inside a note line body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteSpan<'a> {
    /// Bitmask of [`span`] styles active on this run.
    pub style: u8,
    /// The run's text with its markup markers stripped.
    pub text: &'a str,
}

/// Markdown markers tested in this order, so `**` wins over `*` and `~~` over `~`.
const INLINE_MARKERS: [(&str, u8); 5] = [
    ("**", span::BOLD),
    ("~~", span::STRIKE),
    ("__", span::UNDERLINE),
    ("==", span::HIGHLIGHT),
    ("*", span::ITALIC),
];

/// Appends `body[start..end]` as a run with `style`, skipping empty spans.
fn push_span<'a>(
    spans: &mut Vec<NoteSpan<'a>>,
    body: &'a str,
    style: u8,
    start: usize,
    end: usize,
) {
    if start < end {
        spans.push(NoteSpan {
            style,
            text: &body[start..end],
        });
    }
}

/// Splits a note line body into inline runs, stripping `**bold**`, `*italic*`,
/// `~~strike~~`, `__underline__` and `==highlight==` markers. A backslash before a
/// marker keeps it literal; an unmatched marker stays literal too.
///
/// shortcut: markers do not nest across each other — a `*` inside `**…**` stays
/// literal. Fine for short notes; upgrade to a real tokenizer if rich notes grow.
pub fn inline_spans(body: &str) -> Vec<NoteSpan<'_>> {
    let marker_at = |at: usize| {
        INLINE_MARKERS
            .iter()
            .find(|(m, _)| body[at..].starts_with(m))
            .map(|&(m, b)| (m, b))
    };
    let mut spans: Vec<NoteSpan<'_>> = Vec::new();
    let style = 0u8;
    let mut run_start = 0usize;
    let mut i = 0usize;
    while i < body.len() {
        if body.as_bytes()[i] == b'\\'
            && let Some((marker, _)) = marker_at(i + 1)
        {
            // An escaped marker is literal text without its backslash.
            push_span(&mut spans, body, style, run_start, i);
            run_start = i + 1;
            i += 1 + marker.len();
            continue;
        }
        let Some((marker, bit)) = marker_at(i) else {
            i += body[i..].chars().next().unwrap().len_utf8();
            continue;
        };
        let close = body[i + marker.len()..]
            .find(marker)
            .map(|at| at + i + marker.len());
        if let Some(close) = close
            && !body[i + marker.len()..close].is_empty()
        {
            push_span(&mut spans, body, style, run_start, i);
            push_span(&mut spans, body, style ^ bit, i + marker.len(), close);
            run_start = close + marker.len();
            i = run_start;
            continue;
        }
        // No closing marker (or an empty run): keep the marker as literal text.
        i += marker.len();
    }
    push_span(&mut spans, body, style, run_start, body.len());
    spans
}

/// Interior space in board units between a note's content and its frame.
pub fn note_padding(font_size: f32) -> f32 {
    font_size / 4.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_prefixes_keep_text_and_escape_literals() {
        assert_eq!(
            NoteLine::parse("# Heading"),
            ("", NoteLine::Heading, "Heading")
        );
        assert_eq!(
            NoteLine::parse("- [X] task"),
            ("", NoteLine::Check(true), "task")
        );
        assert_eq!(NoteLine::parse("- item"), ("", NoteLine::Bullet, "item"));
        assert_eq!(
            NoteLine::parse("  12. Item"),
            ("  ", NoteLine::Numbered(12), "Item")
        );
        assert_eq!(
            NoteLine::parse(r"\- literal"),
            ("", NoteLine::Plain, "- literal")
        );
    }

    #[test]
    fn inline_spans_strip_markers_and_keep_literal_text() {
        use span::{BOLD, HIGHLIGHT, ITALIC, STRIKE, UNDERLINE};
        let run = |style, text| NoteSpan { style, text };
        assert_eq!(
            inline_spans("a **bold** b"),
            vec![run(0, "a "), run(BOLD, "bold"), run(0, " b")]
        );
        assert_eq!(
            inline_spans("*it* __u__ ~~s~~ ==h=="),
            vec![
                run(ITALIC, "it"),
                run(0, " "),
                run(UNDERLINE, "u"),
                run(0, " "),
                run(STRIKE, "s"),
                run(0, " "),
                run(HIGHLIGHT, "h"),
            ]
        );
        // An unmatched marker and an escaped marker stay literal.
        assert_eq!(inline_spans("2 * 3"), vec![run(0, "2 * 3")]);
        assert_eq!(inline_spans(r"a \* b"), vec![run(0, "a "), run(0, "* b")]);
        // Empty emphasis is literal.
        assert_eq!(inline_spans("**"), vec![run(0, "**")]);
    }
}
