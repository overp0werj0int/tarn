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
    /// For reading a line's marks, where nothing is drawn.
    pub const CLEAR: Ink = Ink {
        text: Color::TRANSPARENT,
        strong: Color::TRANSPARENT,
        dim: Color::TRANSPARENT,
        faint: Color::TRANSPARENT,
        ghost: Color::TRANSPARENT,
        mark: Color::TRANSPARENT,
        link: Color::TRANSPARENT,
        code: Color::TRANSPARENT,
        code_bg: Color::TRANSPARENT,
        wash: Color::TRANSPARENT,
    };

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
    pub tags: Vec<(usize, usize)>,
    pub inline_tokens: Vec<tarn_core::writer::InlineToken>,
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
        tags: s.tags,
        inline_tokens: s.inline_tokens,
        hang: s.hang,
    }
}

fn to_core_styled(s: &Styled) -> tarn_core::writer::Styled {
    tarn_core::writer::Styled {
        spans: s.spans.iter().map(from_rune_span).collect(),
        strikes: s.strikes.iter().map(|&(a, b, c)| (a, b, to_core_color(c))).collect(),
        code_spans: s.code_spans.clone(),
        tags: s.tags.clone(),
        inline_tokens: s.inline_tokens.clone(),
        hang: s.hang,
    }
}

/// Formats one source line via `tarn_core::writer::line` into Rune spans.
pub fn line(ln: &str, first: bool, st: State, e: f32, ink: &Ink, resolves: &dyn Fn(&str) -> bool) -> (Styled, State) {
    let (styled, next) = tarn_core::writer::line(ln, first, st, e, &ink.to_core(), resolves);
    (from_core_styled(styled), next)
}

/// Formats a table cell's text via `tarn_core::writer::cell` into Rune spans.
pub fn cell(text: &str, e: f32, ink: &Ink, resolves: &dyn Fn(&str) -> bool) -> Styled {
    from_core_styled(tarn_core::writer::cell(text, e, &ink.to_core(), resolves))
}

/// A line outside the current paragraph (WR-82): swaps colours to `ghost` and drops backgrounds.
pub fn fade(s: &Styled, len: usize, ghost: Color) -> Styled {
    from_core_styled(tarn_core::writer::fade(&to_core_styled(s), len, to_core_color(ghost)))
}

/// One line's horizontal layout (`first_line_x`, `wrap_x`) for `hang = (lead, end)` at `gutter`.
#[inline]
pub fn line_layout(
    ln: &str,
    (lead, end): (usize, usize),
    gutter: f32,
    style: rune::TextStyle,
    line_spans: &[rune::Span],
) -> rune::LineLayout {
    if end == 0 {
        return rune::LineLayout { first_line_x: gutter, wrap_x: gutter, nowrap: false };
    }
    let lead = lead.min(ln.len());
    let end = end.min(ln.len());
    if !ln.is_char_boundary(lead) || !ln.is_char_boundary(end) || end <= lead {
        return rune::LineLayout { first_line_x: gutter, wrap_x: gutter, nowrap: false };
    }
    let lead_w = if lead > 0 {
        rune::text::measure(&ln[..lead], &[], style, None).0
    } else {
        0.0
    };
    let mark_spans: Vec<rune::Span> = line_spans
        .iter()
        .filter_map(|s| {
            let a = (s.start as usize).max(lead);
            let b = (s.end as usize).min(end);
            (a < b).then(|| rune::Span {
                start: (a - lead) as u32,
                end: (b - lead) as u32,
                ..s.clone()
            })
        })
        .collect();
    let mark_w = rune::text::measure(&ln[lead..end], &mark_spans, style, None).0;
    rune::LineLayout {
        first_line_x: (gutter - mark_w).max(0.0),
        wrap_x: gutter + lead_w,
        nowrap: false,
    }
}

/// Each line's horizontal layout in a field whose lines start `gutter` in (WR-16, WR-19, WR-22, WR-25, WR-225).
pub fn line_layouts(
    text: &str,
    hangs: &[(usize, usize)],
    gutter: f32,
    style: rune::TextStyle,
    spans: &[rune::Span],
) -> Vec<rune::LineLayout> {
    let mut out = Vec::with_capacity(hangs.len());
    let mut at = 0usize;
    let mut sp_idx = 0usize;
    for (ln, &h) in text.split('\n').zip(hangs.iter()) {
        let end = at + ln.len();
        while sp_idx < spans.len() && (spans[sp_idx].end as usize) <= at {
            sp_idx += 1;
        }
        if h.1 == 0 {
            out.push(rune::LineLayout { first_line_x: gutter, wrap_x: gutter, nowrap: false });
        } else {
            let mut local_spans = Vec::new();
            let mut j = sp_idx;
            while j < spans.len() && (spans[j].start as usize) < end {
                let s = &spans[j];
                let a = (s.start as usize).max(at);
                let b = (s.end as usize).min(end);
                if a < b {
                    local_spans.push(rune::Span {
                        start: (a - at) as u32,
                        end: (b - at) as u32,
                        ..s.clone()
                    });
                }
                j += 1;
            }
            out.push(line_layout(ln, h, gutter, style, &local_spans));
        }
        at = end + 1;
    }
    out
}

/// Where typing starts on `text`'s first line: after a heading's, list item's or quote's mark,
/// or the line's indent.
pub fn text_start(text: &str) -> usize {
    let first = text.split('\n').next().unwrap_or("");
    match crate::md::list_line(first) {
        Some(l) => l.task.as_ref().map_or(l.after, |t| t.end).min(first.len()),
        None => atx(first).map(|(_, start, _)| start).or_else(|| quote(first)).unwrap_or(first.len() - first.trim_start().len()),
    }
}
