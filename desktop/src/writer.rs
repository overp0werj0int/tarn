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

    fn to_core(&self) -> tarn_core::writer::Ink {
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
        hang: s.hang,
    }
}

fn to_core_styled(s: &Styled) -> tarn_core::writer::Styled {
    tarn_core::writer::Styled {
        spans: s.spans.iter().map(from_rune_span).collect(),
        strikes: s.strikes.iter().map(|&(a, b, c)| (a, b, to_core_color(c))).collect(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn livepace_bench_long_line_and_fade_spans_are_sorted_and_disjoint() {
        let c = |r: u8| Color::BLACK.alpha(r as f32 / 16.0);
        let ink = Ink { text: c(1), strong: c(2), dim: c(3), faint: c(4), ghost: c(5), mark: c(6), link: c(7), code: c(8), code_bg: c(9), wash: c(10) };
        let mut st = State::default();
        for (idx, ln) in crate::bench::LONG.split('\n').enumerate() {
            let (flat, next_flat) = line(ln, idx == 0, st, 14.0, &ink, &|t| t == "Ideas");
            assert!(
                flat.spans.iter().all(|s| s.start < s.end) && flat.spans.windows(2).all(|w| w[0].end <= w[1].start),
                "line {idx} spans must be strictly non-empty, sorted, and disjoint: {:?}",
                flat.spans
            );
            let faded = fade(&flat, ln.len(), ink.ghost);
            assert!(
                faded.spans.iter().all(|s| s.start < s.end) && faded.spans.windows(2).all(|w| w[0].end <= w[1].start),
                "line {idx} faded spans must be strictly non-empty, sorted, and disjoint: {:?}",
                faded.spans
            );
            st = next_flat;
        }
    }

    /// Source writes a link in the page's lifted link ink, so it reads at 4.5:1 in every theme.
    #[test]
    fn source_link_ink_reads_on_the_page_in_every_theme() {
        for t in crate::theme::THEMES {
            let c = Roles::new(crate::theme::theme_pal(t.id, t.dark));
            let r = crate::theme::contrast(Ink::new(&c).link, c.bg);
            assert!(r >= 4.5, "{}: {r:.2}:1", t.id);
        }
    }
}
