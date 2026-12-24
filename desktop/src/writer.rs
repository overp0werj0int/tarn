//! Desktop Rune adapter over the UI-free `tarn_core::writer` rules.

use rune::{Color, Span};

use crate::roles::Roles;

pub use tarn_core::writer::*;

/// The colours the source uses (WR-197 to WR-209), backed by `rune::Color`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub text: Color,
    pub strong: Color,
    pub dim: Color,
    pub faint: Color,
    /// The paragraph focus fade (WR-201).
    pub ghost: Color,
    pub mark: Color,
    pub link: Color,
    pub code: Color,
    pub code_bg: Color,
    /// `==highlight==` (WR-208).
    pub wash: Color,
}

#[inline]
fn to_core_color(c: Color) -> tarn_core::writer::Color {
    tarn_core::writer::Color::new(c.r, c.g, c.b, c.a)
}

#[inline]
fn from_core_color(c: tarn_core::writer::Color) -> Color {
    Color { r: c.r, g: c.g, b: c.b, a: c.a }
}

impl Ink {
    pub fn new(c: &Roles) -> Ink {
        Ink {
            text: c.text,
            strong: c.strong,
            dim: c.dim,
            faint: c.faint,
            ghost: c.editor_ghost,
            mark: c.mark,
            link: c.readable_link(),
            code: c.code_text,
            code_bg: c.code_bg,
            wash: c.accent.alpha(0.22),
        }
    }

    fn to_core(self) -> tarn_core::writer::Ink {
        tarn_core::writer::Ink {
            text: to_core_color(self.text),
            strong: to_core_color(self.strong),
            dim: to_core_color(self.dim),
            faint: to_core_color(self.faint),
            ghost: to_core_color(self.ghost),
            mark: to_core_color(self.mark),
            link: to_core_color(self.link),
            code: to_core_color(self.code),
            code_bg: to_core_color(self.code_bg),
            wash: to_core_color(self.wash),
        }
    }
}

/// A line's formatting, in byte offsets within the line, ready for Rune's editor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Styled {
    pub spans: Vec<Span>,
    pub strikes: Vec<(usize, usize, Color)>,
    pub code_spans: Vec<(usize, usize)>,
    pub hang: (usize, usize),
}

fn to_rune_span(s: tarn_core::writer::Span) -> Span {
    Span {
        weight: s.weight,
        mono: s.mono,
        size: s.size,
        color: s.color.map(from_core_color),
        bg: s.bg.map(from_core_color),
        bg_pad: s.bg_pad,
        underline: s.underline.map(from_core_color),
        italic: s.italic,
        ..Span::new(s.start as usize, s.end as usize)
    }
}

fn from_rune_span(s: &Span) -> tarn_core::writer::Span {
    tarn_core::writer::Span {
        start: s.start,
        end: s.end,
        weight: s.weight,
        mono: s.mono,
        size: s.size,
        color: s.color.map(to_core_color),
        bg: s.bg.map(to_core_color),
        bg_pad: s.bg_pad,
        underline: s.underline.map(to_core_color),
        italic: s.italic,
    }
}

fn from_core_styled(s: tarn_core::writer::Styled) -> Styled {
    Styled {
        spans: s.spans.into_iter().map(to_rune_span).collect(),
        strikes: s.strikes.into_iter().map(|(a, b, c)| (a, b, from_core_color(c))).collect(),
        code_spans: s.code_spans,
        hang: s.hang,
    }
}

fn to_core_styled(s: &Styled) -> tarn_core::writer::Styled {
    tarn_core::writer::Styled {
        spans: s.spans.iter().map(from_rune_span).collect(),
        strikes: s.strikes.iter().map(|&(a, b, c)| (a, b, to_core_color(c))).collect(),
        code_spans: s.code_spans.clone(),
        hang: s.hang,
    }
}

/// Formats one source line via `tarn_core::writer::line` into Rune spans.
pub fn line(ln: &str, first: bool, st: State, e: f32, ink: &Ink, resolves: &dyn Fn(&str) -> bool) -> (Styled, State) {
    let (styled, next) = tarn_core::writer::line(ln, first, st, e, &ink.to_core(), resolves);
    (from_core_styled(styled), next)
}

/// A line outside the current paragraph (WR-82): swaps colours to `ghost` and drops backgrounds.
pub fn fade(s: &Styled, len: usize, ghost: Color) -> Styled {
    from_core_styled(tarn_core::writer::fade(&to_core_styled(s), len, to_core_color(ghost)))
}

/// One line's paragraph layout style for `hang = (lead, end)` at `gutter`.
#[inline]
pub fn paragraph_style((lead, end): (usize, usize), gutter: f32) -> rune::ParagraphStyle {
    let base = rune::ParagraphStyle::new().indent(gutter);
    if end > 0 { base.hang(end).lead(lead) } else { base }
}

/// Each line's layout in a field whose lines start `gutter` in (WR-16, WR-19, WR-22, WR-25, WR-225).
pub fn paragraph_styles(hangs: &[(usize, usize)], gutter: f32) -> Vec<rune::ParagraphStyle> {
    hangs.iter().map(|&h| paragraph_style(h, gutter)).collect()
}
