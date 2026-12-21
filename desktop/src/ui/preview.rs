//! The preview: a note drawn as omarky's reader page, from `crate::blocks`. The numbers come
//! from `docs/reader-writer/behavior/page-and-typography.md` and `blocks.md`, by item id.

pub(super) mod code;
mod front;
mod list;
pub(super) mod mermaid;
pub(super) mod table;

use std::borrow::Cow;
use std::rc::Rc;

use rune::{Color, El, Family, LinkPaint, Span, TextCase, TextHighlight, TextStyle, Tx, col, el, icon, rich, row, text};

use super::V;
use super::icons;
use crate::app::App;
use crate::blocks::{Alert, Block, Doc, Footnote, GalleryItem, Kind, Link, Run};
use crate::md::Img;
use crate::page::{self, line, r};
use crate::roles::{Roles, mix};
use crate::theme;

/// The page's fonts, sizes and colours.
pub(super) struct Look {
    /// The body size `B` (PAGE-10).
    pub(super) b: f32,
    /// Body prose leading (`PAGE-11`: 1.6 at Default, scaled by `Settings::line_height`).
    pub(super) lead: f32,
    pub(super) family: Family,
    pub(super) mono: Family,
    /// The mono font's advance, in em.
    mono_w: f32,
    asc: f32,
    desc: f32,
    mono_asc: f32,
    mono_desc: f32,
    /// The prose font's x-height, in em.
    xh: f32,
    /// The column width (PAGE-24), or a map card's widest.
    pub(super) width: f32,
    dark: bool,
    /// The page's colours (`crate::roles`), named by `behavior/blocks.md`.
    pub(super) c: Roles,
    /// Onyx-inspired book-typeset layout (`preview-layout: typeset`).
    pub(super) typeset: bool,
}

impl Look {
    pub(super) fn prose(&self, size: f32, lead: f32) -> TextStyle {
        self.prose_weighted(size, 400.0, lead)
    }
    pub(super) fn prose_weighted(&self, size: f32, weight: f32, lead: f32) -> TextStyle {
        if self.typeset {
            TextStyle::new(size, weight)
                .family(self.family)
                .lh(line(size, lead))
                .features("'onum' 1, 'kern' 1, 'liga' 1")
        } else if self.family == theme::SANS {
            let w = if weight >= 600.0 { super::styles::weight::SEMIBOLD } else { weight };
            super::styles::ui(size, w, line(size, lead))
        } else {
            TextStyle::new(size, weight).family(self.family).lh(line(size, lead))
        }
    }
    /// Optical heading weight matching [`Cx::heading`] for `level` 1..=6.
    pub(super) fn heading_weight(&self, level: usize) -> f32 {
        if self.typeset {
            if level <= 4 { 700.0 } else { 400.0 }
        } else if level <= 4 {
            if self.family == theme::SANS { super::styles::weight::SEMIBOLD } else { 700.0 }
        } else {
            400.0
        }
    }
    pub(super) fn mono_at(&self, size: f32, lead: f32) -> TextStyle {
        if self.mono == super::styles::ui_mono_family() {
            super::styles::mono_code(size, line(size, lead))
        } else {
            TextStyle::new(size, 400.0).family(self.mono).lh(line(size, lead)).features("'liga' 0, 'clig' 0, 'calt' 0")
        }
    }
    /// A prose baseline below the top of a line box `lh` tall, matching Parley's device-pixel
    /// quantized `BoxMetrics::from_font`.
    pub(super) fn baseline(&self, size: f32, lh: f32) -> f32 {
        let s = theme::scale();
        let (a, d) = ((self.asc * size * s).round(), (self.desc * size * s).round());
        (a + ((lh * s - a - d) / 2.0).floor()) / s
    }
    /// The optical vertical centre for list bullets in that line box (BLK-25): centred on the
    /// x-height with subtle upward optical lift (and matching LaTeX's math axis in Typeset mode).
    pub(super) fn bullet_mid(&self, size: f32, lh: f32) -> f32 {
        let lift = if self.typeset { 0.58 } else { 0.56 };
        self.baseline(size, lh) - self.xh * size * lift
    }
    /// A light or dark factor.
    pub(super) fn ld(&self, light: f32, dark: f32) -> f32 {
        if self.dark { dark } else { light }
    }
}

/// How a container sets what it holds: size, colour tier and leading (BLK-10).
#[derive(Clone, Copy)]
pub(super) struct Tone {
    pub(super) color: Color,
    /// The text size `T`.
    pub(super) size: f32,
    pub(super) lead: f32,
    /// Inside a quote, alert or footnote: lists indent rather than hang (BLK-21).
    contained: bool,
    quote_depth: u8,
}

impl Tone {
    /// Top-level text in `color` at `size` and `lead`.
    pub(super) fn top(color: Color, size: f32, lead: f32) -> Tone {
        Tone { color, size, lead, contained: false, quote_depth: 0 }
    }
}

/// Optical body size for Latin Modern Roman in Typeset mode (`17 pt` at default `14 pt` so its
/// classic `0.431 em` x-height matches Quire's prose optical size and scales cleanly with zoom).
fn typeset_body_size(set_size: f32) -> f32 {
    r(set_size * 1.22).clamp(14.0, 28.0)
}

/// Book leading for Latin Modern Roman in Typeset mode (tighter LaTeX/Onyx rhythm than web prose).
fn typeset_lead(lh: crate::store::LineHeight) -> f32 {
    match lh {
        crate::store::LineHeight::Compact => 1.36,
        crate::store::LineHeight::Default => 1.46,
        crate::store::LineHeight::Relaxed => 1.60,
    }
}

/// True when `doc` contains at least one cited footnote that can appear as a Tufte sidenote.
fn doc_has_cited_footnotes(doc: &Doc) -> bool {
    doc.blocks.iter().any(|b| match &b.kind {
        Kind::Footnotes { items } => items.iter().any(|f| f.refs > 0),
        _ => false,
    })
}

/// Sidenote margin constants for Typeset layout.
const TYPESET_SN_GAP: f32 = 28.0;
const TYPESET_SN_MIN_W: f32 = 160.0;
const TYPESET_SN_TARGET_W: f32 = 200.0;
const TYPESET_SN_EDGE: f32 = 24.0;

/// The column the page sits in (PAGE-21 to PAGE-27). The editor lays the page out with it.
///
/// In Typeset layout:
/// - Notes without cited footnotes are ALWAYS dead-centered in the reading area (`left == right`).
/// - Notes with cited footnotes stay dead-centered when the right margin already fits sidenotes;
///   on medium-wide viewports where the combined `[column + gap + sidenote]` spread fits, the
///   entire spread is centered so left prose margin == right sidenote margin; on narrow viewports
///   the column stays dead-centered and footnotes fall back to classic LaTeX `\footnoterule`.
pub fn column(v: V) -> page::Column {
    if let Some(sp) = v.view {
        let pad_x = (sp.size[0] * 0.095).clamp(28.0, 38.0);
        let width = (sp.size[0] - 2.0 * pad_x).max(80.0);
        return page::Column { width, gutter: pad_x };
    }
    let set = v.s.settings();
    let (left, right) = super::editor::docked(v);
    let doc_w = v.vw - left - right;
    let typeset = v.s.mode == crate::app::Mode::Preview && v.s.preview_layout().is_typeset();
    if typeset {
        let b = typeset_body_size(set.size as f32);
        let side = 24f32.max(56f32.min(doc_w * 0.06));
        let measure = r(page::avg_char(theme::LATIN_MODERN) * b * if v.s.wide() { 96.0 } else { 66.0 });
        let width = 200f32.max(measure.min((doc_w - 2.0 * side).max(200.0)));
        let centered = r(((doc_w - width) / 2.0).max(side).min((doc_w - width).max(0.0)));
        if !v.s.wide() && doc_has_cited_footnotes(&v.s.doc()) {
            let reach = TYPESET_SN_GAP + TYPESET_SN_TARGET_W + TYPESET_SN_EDGE;
            let right_if_centered = (doc_w - centered - width).max(0.0);
            if right_if_centered >= reach {
                return page::Column { width, gutter: centered };
            }
            let spread = width + TYPESET_SN_GAP + TYPESET_SN_TARGET_W;
            if doc_w >= spread + 2.0 * TYPESET_SN_EDGE {
                let gutter = r(((doc_w - spread) / 2.0).max(TYPESET_SN_EDGE));
                return page::Column { width, gutter };
            }
            let min_spread = width + TYPESET_SN_GAP + TYPESET_SN_MIN_W;
            if doc_w >= min_spread + 2.0 * TYPESET_SN_EDGE {
                let gutter = r(((doc_w - min_spread) / 2.0).max(TYPESET_SN_EDGE));
                return page::Column { width, gutter };
            }
        }
        return page::Column { width, gutter: centered };
    }
    let prose = theme::resolve_prose_font(&set.preview_font);
    page::column(doc_w, set.size as f32, page::avg_char(prose.family), v.s.wide(), left - right)
}

/// Rich text for one block: its string, spans, struck ranges and links.
#[derive(Default)]
pub(super) struct Rich {
    pub(super) text: String,
    pub(super) spans: Vec<Span>,
    /// Per-range OpenType / family / tracking / line-height overrides (`El::span_styles`).
    span_styles: Vec<rune::text::SpanStyle>,
    strikes: Vec<(usize, usize, Option<Color>)>,
    links: Vec<(std::ops::Range<usize>, String, Color)>,
    /// Find matches painted over the text (RD-59).
    pub(super) marks: Vec<TextHighlight>,
    /// Inline-code chips, which get a hairline edge (PAGE-76).
    chips: Vec<(usize, usize, Color)>,
    /// Raised superscript / lowered subscript baseline shifts in points (`El::span_baseline_offsets`).
    baselines: Vec<(std::ops::Range<usize>, f32)>,
    /// Visual padding spaces around inline-code chips that copying skips.
    uncopied: Vec<std::ops::Range<usize>>,
    /// Main Preview page rich text wires hover and `Space` bloom handlers for footnotes and
    /// wikilinks (`P-PRV-05`).
    bloom: bool,
    /// Execution scope for link clicks inside mounted views (Primary = no swap).
    scope: crate::note_view::ViewScope,
}

impl Rich {
    fn push(&mut self, s: &str, sp: Span) {
        let a = self.text.len();
        self.text.push_str(s);
        let b = self.text.len();
        if a < b && (sp.weight.is_some() || sp.italic || sp.color.is_some() || sp.size.is_some() || sp.mono || sp.bg.is_some()) {
            self.spans.push(Span { start: a as u32, end: b as u32, ..sp });
        }
    }

    /// Runs (`crate::blocks::Run`) to styled text (PAGE-70 to PAGE-79).
    fn runs(&mut self, runs: &[Run], cx: &Cx, tone: Tone) {
        self.runs_with(runs, cx, tone, cx.look.typeset, false);
    }

    fn runs_with(&mut self, runs: &[Run], cx: &Cx, tone: Tone, allow_small_caps: bool, opening_lead: bool) {
        let look = cx.look;
        let c = &look.c;
        // Inline code is at the body's code size wherever it sits: a table cell, a footnote or a
        // heading (PAGE-75). In Typeset mode, renders as clean LaTeX `\texttt` in Latin Modern Mono.
        let code = if look.typeset { r(tone.size * 0.90) } else { r(look.b * 0.86) };
        // The resting link underline: in Typeset mode, a quiet book hairline under body ink;
        // otherwise link ink lifted to 3:1 across page, cards, and selection.
        let rest_line = || {
            if look.typeset {
                Some(c.faint)
            } else {
                cx.link_line.then(|| {
                    let line = crate::roles::mix(c.bg, c.readable_link(), 0.4);
                    [c.bg, c.on_page(c.card), c.on_page(c.selected)].into_iter().fold(line, |l, surf| Roles::readable_on(l, surf, 3.1))
                })
            }
        };
        let mut prev_char = ' ';
        let mut lead_done = !opening_lead;
        for run in runs {
            let a = self.text.len();
            if run.br {
                self.text.push('\n');
                prev_char = '\n';
                continue;
            }
            let linked = matches!(run.link, Some(Link::Url(_) | Link::Wiki(_) | Link::Anchor(_))) && run.img.is_none();
            let mark_wash = if look.typeset {
                c.yellow.alpha(look.ld(0.30, 0.20))
            } else {
                c.accent.alpha(look.ld(0.22, 0.28))
            };
            let mark_surf = run.mark.then(|| c.on_page(mark_wash));
            let base_color = if run.b && !linked {
                Some(match mark_surf {
                    Some(ms) => Roles::readable_on(c.strong, ms, 4.8),
                    None => c.strong,
                })
            } else {
                mark_surf.map(|ms| Roles::readable_on(tone.color, ms, 4.8))
            };
            let script_size = (run.sup || run.sub).then(|| r(tone.size * 0.72).max(9.0));
            let base = Span {
                weight: run.b.then_some(if look.family == theme::SANS { super::styles::weight::SEMIBOLD } else { 700.0 }),
                italic: run.i,
                color: base_color,
                size: script_size,
                bg: run.mark.then_some(mark_wash),
                bg_pad: if run.mark { 1.5 } else { 0.0 },
                ..Span::default()
            };
            if run.code {
                if look.typeset {
                    let start = self.text.len();
                    self.push(&run.t, Span { mono: true, size: Some(code), color: Some(c.strong), ..Span::default() });
                    let end = self.text.len();
                    if start < end {
                        self.span_styles.push(
                            rune::text::SpanStyle::new(start, end)
                                .feature(*b"liga", 0)
                                .feature(*b"calt", 0)
                                .feature(*b"onum", 0)
                                .feature(*b"lnum", 1),
                        );
                    }
                } else {
                    self.chip(&run.t, code, tone.size, look, Some(c.code_text));
                }
                prev_char = run.t.chars().last().unwrap_or(prev_char);
                lead_done = true;
                continue;
            }
            if run.kbd {
                let kbd_size = r(look.b * 0.82).max(10.0);
                self.kbd_chip(&run.t, kbd_size, tone.size, look);
                prev_char = run.t.chars().last().unwrap_or(prev_char);
                lead_done = true;
                continue;
            }
            if run.raw {
                self.push(&run.t, Span { mono: true, size: Some(code), color: Some(c.faint), ..Span::default() });
                prev_char = run.t.chars().last().unwrap_or(prev_char);
                lead_done = true;
                continue;
            }
            let run_text: Cow<'_, str> = if look.typeset && !run.code && !run.kbd && !run.raw && run.img.is_none() {
                let (transformed, next_prev) = crate::front_matter::typeset_prose_with_prev(&run.t, prev_char);
                prev_char = next_prev;
                Cow::Owned(transformed)
            } else {
                prev_char = run.t.chars().last().unwrap_or(prev_char);
                Cow::Borrowed(&run.t)
            };
            let plain_prose = run.link.is_none() && run.img.is_none() && !run.b && !run.sup && !run.sub;
            match &run.link {
                Some(Link::Tag(tag)) => {
                    let ink = match cx.tags {
                        Some(t) => self.tag_badge(&run.t, &super::components::TagBadge::new(cx.v.p, tag.as_str()).tone(t).scale(look.b / super::styles::scale::BODY), look),
                        None if look.typeset => {
                            let ink = c.readable_dim();
                            let start = self.text.len();
                            self.push(&run.t, Span { color: Some(ink), underline: Some(c.faint), ..base });
                            let end = self.text.len();
                            if start < end {
                                self.span_styles.push(
                                    rune::SpanStyle::new(start, end)
                                        .family(theme::LATIN_MODERN_CAPS)
                                        .letter_spacing(0.4),
                                );
                            }
                            ink
                        }
                        None => {
                            let ink = Roles::readable_on(c.accent, c.code_bg, 4.8);
                            self.chip(&run.t, code, tone.size, look, Some(ink));
                            ink
                        }
                    };
                    self.links.push((a..self.text.len(), format!("tag:{tag}"), ink));
                    lead_done = true;
                    continue;
                }
                Some(Link::Wiki(target)) => {
                    let (name, _) = crate::md::wiki_parts(target);
                    let ok = name.is_empty() || cx.v.s.names.resolve(&name).is_some();
                    let color = if look.typeset {
                        if ok { c.text } else { c.readable_dim() }
                    } else if ok {
                        c.readable_link()
                    } else {
                        c.readable_dim()
                    };
                    let underline = if ok { rest_line() } else { Some(c.faint) };
                    self.push(&run_text, Span { color: Some(color), underline, ..base });
                    self.links.push((a..self.text.len(), format!("wiki:{}", target.trim()), color));
                }
                Some(Link::Url(u)) if run.img.is_none() => {
                    let color = if look.typeset { c.text } else { c.readable_link() };
                    self.push(&run_text, Span { color: Some(color), underline: rest_line(), ..base });
                    self.links.push((a..self.text.len(), format!("url:{u}"), color));
                }
                Some(Link::Anchor(an)) => {
                    // In Typeset mode with active right-margin sidenotes, Onyx-style `{-}`
                    // unnumbered `\marginnote` entries omit their inline superscript marker.
                    if look.typeset
                        && run.note
                        && cx.sidenotes_active
                        && an.strip_prefix("fn-").and_then(|s| s.parse::<usize>().ok()).is_some_and(|n| cx.is_marginnote(n))
                    {
                        continue;
                    }
                    // A footnote reference is a superscript (PAGE-78). In Typeset mode, rides on
                    // the baseline grid (`expand_line_height(false)`) in crisp lining figures.
                    let color = if look.typeset {
                        if run.note { c.strong } else { c.text }
                    } else {
                        c.readable_link()
                    };
                    let sup = if run.note {
                        Span { size: Some(r(cx.look.b * if look.typeset { 0.68 } else { 0.7 })), ..base }
                    } else {
                        Span { underline: rest_line(), ..base }
                    };
                    self.push(&run_text, Span { color: Some(color), ..sup });
                    if run.note && a < self.text.len() {
                        let b_end = self.text.len();
                        let lift = r(cx.look.b * if look.typeset { 0.38 } else { 0.42 });
                        self.baselines.push((a..b_end, lift));
                        if look.typeset {
                            self.span_styles.push(
                                rune::text::SpanStyle::new(a, b_end)
                                    .expand_line_height(false)
                                    .feature(*b"onum", 0)
                                    .feature(*b"lnum", 1),
                            );
                        }
                    }
                    if cx.doc.is_none() || (run.note && cx.anchor_line(an).is_some()) {
                        self.links.push((a..self.text.len(), format!("anchor:{an}"), color));
                    } else if let Some(l) = cx.anchor_line(an) {
                        self.links.push((a..self.text.len(), format!("line:{l}"), color));
                    }
                }
                // An image inside a sentence shows its alt text.
                _ if run.img.is_some() => self.push(&run.t, Span { color: Some(c.dim), italic: true, ..base }),
                _ => {
                    if look.typeset && plain_prose && !lead_done {
                        lead_done = true;
                        if !run.i
                            && let Some(lead_end) = crate::front_matter::lead_in_byte_end(&run_text)
                        {
                            let head = &run_text[..lead_end];
                            let tail = &run_text[lead_end..];
                            let la = self.text.len();
                            self.push(head, base.clone());
                            let lb = self.text.len();
                            if la < lb {
                                self.span_styles.push(
                                    rune::text::SpanStyle::new(la, lb)
                                        .family(theme::LATIN_MODERN_CAPS)
                                        .letter_spacing(tone.size * 0.035)
                                        .feature(*b"onum", 0)
                                        .feature(*b"lnum", 1),
                                );
                            }
                            self.push_typeset_prose(tail, base, tone.size, allow_small_caps);
                        } else {
                            self.push_typeset_prose(&run_text, base, tone.size, allow_small_caps);
                        }
                    } else if look.typeset {
                        self.push_typeset_prose(&run_text, base, tone.size, plain_prose && allow_small_caps);
                    } else {
                        self.push(&run_text, base);
                    }
                }
            }
            if !plain_prose {
                lead_done = true;
            }
            let b = self.text.len();
            if a < b && !(matches!(run.link, Some(Link::Anchor(_))) && run.note) {
                if run.sup {
                    self.baselines.push((a..b, r(tone.size * 0.42)));
                    if look.typeset {
                        self.span_styles.push(
                            rune::text::SpanStyle::new(a, b)
                                .expand_line_height(false)
                                .feature(*b"onum", 0)
                                .feature(*b"lnum", 1),
                        );
                    }
                } else if run.sub {
                    self.baselines.push((a..b, -r(tone.size * 0.22)));
                    if look.typeset {
                        self.span_styles.push(
                            rune::text::SpanStyle::new(a, b)
                                .expand_line_height(false)
                                .feature(*b"onum", 0)
                                .feature(*b"lnum", 1),
                        );
                    }
                }
            }
            if run.s {
                self.spans.push(Span { color: Some(c.dim), ..Span::new(a, b) });
                self.strikes.push((a, b, Some(c.dim)));
            }
        }
    }

    /// Pushes prose in Typeset mode, giving all-caps acronyms (`HTTP`, `API`, `JSON`) refined
    /// small-cap optical sizing and tracking while keeping copied text 100% case-faithful, and
    /// optically tightening Latin Modern's wider `U+00A0` tie space (`500/1000 em`) down to match
    /// its normal `U+0020` word space (`333/1000 em`).
    fn push_typeset_prose(&mut self, s: &str, base: Span, size: f32, allow_small_caps: bool) {
        if s.is_empty() {
            return;
        }
        let start_in_text = self.text.len();
        if !allow_small_caps {
            self.push(s, base);
        } else {
            let ranges = crate::front_matter::small_caps_ranges(s);
            if ranges.is_empty() {
                self.push(s, base);
            } else {
                let sc_size = r(size * 0.87).max(9.0);
                let sc_track = size * 0.045;
                let mut at = 0usize;
                for rg in ranges {
                    if rg.start > at {
                        self.push(&s[at..rg.start], base.clone());
                    }
                    let a = self.text.len();
                    self.push(&s[rg.start..rg.end], Span { size: Some(sc_size), ..base.clone() });
                    let b = self.text.len();
                    if a < b {
                        self.span_styles.push(
                            rune::text::SpanStyle::new(a, b)
                                .letter_spacing(sc_track)
                                .feature(*b"onum", 0)
                                .feature(*b"lnum", 1),
                        );
                    }
                    at = rg.end;
                }
                if at < s.len() {
                    self.push(&s[at..], base);
                }
            }
        }
        // Compensate Latin Modern Roman's 500-unit U+00A0 advance so tied spaces match 333-unit U+0020.
        let nbsp_delta = -size * 0.167;
        for (rel, _) in s.match_indices('\u{00A0}') {
            let a = start_in_text + rel;
            let b = a + '\u{00A0}'.len_utf8();
            self.span_styles.push(rune::text::SpanStyle::new(a, b).letter_spacing(nbsp_delta));
        }
    }

    /// Inline code on a chip (PAGE-75, PAGE-76): mono, a quarter em of room each side, the chip
    /// 1.5 × its size tall.
    fn chip(&mut self, t: &str, size: f32, around: f32, look: &Look, color: Option<Color>) {
        let bg = look.c.code_bg;
        let pad_y = ((r(size * 1.5) - (look.mono_asc + look.mono_desc) * size) / 2.0).max(0.0);
        // Each side is a four-per-em space of the text around the chip, as omarky's U+2005 sits
        // outside the code: a mono space (`mono_w` em) at `side` is a quarter em of `around`.
        let side = 0.25 * around / look.mono_w;
        // No-break spaces: a plain one is a break opportunity, and a line broken there left the
        // chip's leading side behind as a dot of chip at the end of the line above.
        let a = self.text.len();
        self.text.push('\u{a0}');
        let b = self.text.len();
        self.text.push_str(t);
        let c = self.text.len();
        self.text.push('\u{a0}');
        let d = self.text.len();
        self.spans.push(Span { mono: true, size: Some(side), bg: Some(bg), bg_pad: pad_y, ..Span::new(a, b) });
        self.spans.push(Span { mono: true, size: Some(size), color, bg: Some(bg), bg_pad: pad_y, ..Span::new(b, c) });
        self.spans.push(Span { mono: true, size: Some(side), bg: Some(bg), bg_pad: pad_y, ..Span::new(c, d) });
        self.chips.push((a, d, look.c.chip_edge));
        self.uncopied.push(a..b);
        self.uncopied.push(c..d);
    }

    /// A `#tag` as a [`TagBadge`](super::components::TagBadge) set in the line (MAP-053): its
    /// fill, ink, size and weight, with no-break mono spaces for its side padding, as `chip`
    /// has. Returns the ink.
    fn tag_badge(&mut self, t: &str, badge: &super::components::TagBadge, look: &Look) -> Color {
        let tag = badge.inline();
        let side = tag.pad_x / look.mono_w;
        let a = self.text.len();
        self.text.push('\u{a0}');
        let b = self.text.len();
        self.text.push_str(t);
        let c = self.text.len();
        self.text.push('\u{a0}');
        let d = self.text.len();
        let edge = Span { mono: true, size: Some(side), bg: Some(tag.fill), bg_pad: tag.pad_y, ..Span::default() };
        self.spans.push(Span { start: a as u32, end: b as u32, ..edge });
        self.spans.push(Span { size: Some(tag.size), weight: Some(tag.weight), color: Some(tag.ink), bg: Some(tag.fill), bg_pad: tag.pad_y, ..Span::new(b, c) });
        self.spans.push(Span { start: c as u32, end: d as u32, ..edge });
        self.uncopied.push(a..b);
        self.uncopied.push(c..d);
        tag.ink
    }

    /// Inline `<kbd>` keycap badge (`P-MD-06`): raised surface fill, crisp 1 pt hairline border,
    /// medium-weight monospace ink readable at WCAG AA on every theme, uncopied side padding.
    fn kbd_chip(&mut self, t: &str, size: f32, around: f32, look: &Look) {
        let c = &look.c;
        let bg = c.on_page(c.raised);
        let edge = Roles::readable_on(c.on_page(c.hairline), c.bg, 3.0);
        let ink = Roles::readable_on(c.strong, bg, 4.8);
        let pad_y = ((r(size * 1.48) - (look.mono_asc + look.mono_desc) * size) / 2.0).max(0.5);
        let side = 0.28 * around / look.mono_w;
        let a = self.text.len();
        self.text.push('\u{a0}');
        let b = self.text.len();
        self.text.push_str(t);
        let c_idx = self.text.len();
        self.text.push('\u{a0}');
        let d = self.text.len();
        self.spans.push(Span { mono: true, size: Some(side), bg: Some(bg), bg_pad: pad_y, ..Span::new(a, b) });
        self.spans.push(Span { mono: true, weight: Some(super::styles::weight::MEDIUM), size: Some(size), color: Some(ink), bg: Some(bg), bg_pad: pad_y, ..Span::new(b, c_idx) });
        self.spans.push(Span { mono: true, size: Some(side), bg: Some(bg), bg_pad: pad_y, ..Span::new(c_idx, d) });
        self.chips.push((a, d, edge));
        self.uncopied.push(a..b);
        self.uncopied.push(c_idx..d);
    }

    pub(super) fn el(self, style: TextStyle, color: Color, sel: Option<Color>) -> El {
        let mut e = rich(if self.text.is_empty() { " ".to_string() } else { self.text }, self.spans).font(style).color(color).wrap().span_radius(4.0);
        for (a, b, c) in self.strikes {
            e = e.strike(a, b, c);
        }
        for r in self.uncopied {
            e = e.uncopied(r);
        }
        e = e.text_highlights(self.marks).span_rings(self.chips.into_iter().map(|(a, b, c)| (a, b, c, 1.0)));
        if !self.baselines.is_empty() {
            e = e.span_baseline_offsets(self.baselines);
        }
        if !self.span_styles.is_empty() {
            e = e.span_styles(self.span_styles);
        }
        let has_bloom_link = self.bloom
            && self.links.iter().any(|(_, id, _)| crate::reader::BloomTarget::from_link_id(id).is_some());
        for (range, id, color) in self.links {
            // Links underline only under the pointer (PAGE-73).
            e = e.link(rune::Link::new(range, id).hover(LinkPaint::new().underline(color)));
        }
        if let Some(bg) = sel {
            e = e.selectable(true).selection_color(bg);
        }
        let sc = self.scope;
        let mut e = e.on_link(move |s: &mut App, id: &str, tx: &mut Tx| {
            s.in_view(&sc, |s| on_link(s, id, tx));
            s.flush_pending_view_nav(tx);
        });
        if has_bloom_link {
            e = e
                .on_link_hover(|s: &mut App, id, rect, tx| s.bloom_link_hover(id, rect, tx))
                .on_key(|s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
                    let space = ev.key == rune::Key::Text(" ".into())
                        && ev.mods == rune::Mods::default()
                        && !tx.key_repeat();
                    if space
                        && s.mode == crate::app::Mode::Preview
                        && s.layer().is_none()
                        && !s.active_locked()
                        && tx.focused().and_then(crate::reader::BloomTarget::from_link_id).is_some()
                    {
                        s.reader.bloom.pending_space = true;
                    } else {
                        s.reader.bloom.pending_space = false;
                    }
                    false
                });
        }
        e
    }
}

fn on_link(s: &mut App, id: &str, tx: &mut Tx) {
    let by_space = std::mem::take(&mut s.reader.bloom.pending_space);
    if by_space
        && tx.by_keys()
        && s.mode == crate::app::Mode::Preview
        && s.layer().is_none()
        && !s.active_locked()
        && let Some(target) = crate::reader::BloomTarget::from_link_id(id)
        && let Some(rect) = tx.link_rect()
    {
        s.bloom_toggle_keyboard(target, rect);
        return;
    }
    s.close_bloom_instant();
    if let Some(t) = id.strip_prefix("wiki:") {
        s.open_link(t, tx);
    } else if let Some(l) = id.strip_prefix("line:").and_then(|l| l.parse().ok()) {
        s.jump(l, tx);
    } else if let Some(a) = id.strip_prefix("anchor:") {
        s.go_anchor(a, tx);
    } else if let Some(t) = id.strip_prefix("tag:") {
        if s.mode == crate::app::Mode::Board && s.layer().is_none() {
            s.board_toggle_tag_filter(t, tx);
        } else {
            s.search_tag(t, tx);
        }
    } else if let Some(u) = id.strip_prefix("url:") {
        s.follow(u, tx);
    }
}

/// The page's look at a map card's widest (MAP-049 to MAP-052).
pub(super) fn look_at(v: V, width: f32) -> Look {
    Look { width, ..look(v) }
}

/// The UI look (Inter Variable prose + Linear UI monospace) at `width`, used by Map, Board, and
/// the Card Mini Window while keeping Preview's `look` untouched.
pub(super) fn look_ui_at(v: V, width: f32) -> Look {
    let set = v.s.settings();
    let mono = super::styles::ui_mono_family();
    let b = v.view.and_then(|sp| sp.size_override).unwrap_or(set.size as f32);
    let (asc, desc) = theme::metrics(theme::SANS);
    let (mono_asc, mono_desc) = theme::metrics(mono);
    Look {
        b,
        lead: 1.6,
        family: theme::SANS,
        mono,
        mono_w: page::avg_char(mono),
        asc,
        desc,
        mono_asc,
        mono_desc,
        xh: page::x_height(theme::SANS),
        width,
        dark: v.p.dark,
        c: Roles::new(v.p),
        typeset: false,
    }
}

/// The page's look at `width` in `layout` (`Default` or `Typeset`).
pub(super) fn look_for(v: V, width: f32, layout: crate::front_matter::PreviewLayout) -> Look {
    let set = v.s.settings();
    let typeset = layout.is_typeset();
    let mut family = if typeset { theme::LATIN_MODERN } else { theme::resolve_prose_font(&set.preview_font).family };
    let mono = if typeset { theme::LATIN_MODERN_MONO } else { theme::pick(&theme::CODE_FONTS, &set.code_font).family };
    let mut b = if typeset { typeset_body_size(set.size as f32) } else { set.size as f32 };
    let lead = if typeset { typeset_lead(set.line_height) } else { set.line_height.preview_lead() };
    let mut c = Roles::new(v.p);
    if let Some(sp) = v.view {
        if let Some(f) = sp.font_override {
            family = match f {
                crate::canvas_app::CanvasFont::Hand => theme::EXCALIFONT,
                crate::canvas_app::CanvasFont::Sans => theme::SANS,
                crate::canvas_app::CanvasFont::Serif => theme::SERIF,
                crate::canvas_app::CanvasFont::Mono => super::styles::ui_mono_family(),
            };
        }
        if let Some(sz) = sp.size_override {
            b = sz;
        }
        if let Some(ink) = sp.ink_override {
            c.text = ink;
            c.strong = ink;
        }
        if let Some(bg) = sp.bg_override {
            c.bg = bg;
        }
    }
    let (asc, desc) = theme::metrics(family);
    let (mono_asc, mono_desc) = theme::metrics(mono);
    Look {
        b,
        lead,
        family,
        mono,
        mono_w: page::avg_char(mono),
        asc,
        desc,
        mono_asc,
        mono_desc,
        xh: page::x_height(family),
        width,
        dark: v.p.dark,
        c,
        typeset,
    }
}

/// The page's look at the reader's size and column.
pub(super) fn look(v: V) -> Look {
    let layout = if v.view.is_some() {
        v.s.preview_layout_of(v.view)
    } else if v.s.mode == crate::app::Mode::Preview {
        v.s.preview_layout()
    } else {
        crate::front_matter::PreviewLayout::Default
    };
    look_for(v, column(v).width, layout)
}

/// Top and bottom scroll-edge fades for Preview `doc-scroll` outside zen mode (`PREVFADE`),
/// deep enough (40 pt linear) to visibly soften the first scrolled prose line below the titlebar
/// without obstructing the reading progress line or Find backing.
pub(super) fn scroll_fade() -> rune::ScrollFade {
    rune::ScrollFade::strength(40.0).full_at(1.0).linear()
}

/// Renders a short standalone Markdown string (such as a canvas `text` card) using Quire's real
/// block renderer (`blocks::build` + `Cx::top_block`) with optional font, size, and ink overrides.
pub(super) fn render_markdown_styled(
    v: V,
    key: String,
    src: &str,
    width: f32,
    font: crate::canvas_app::CanvasFont,
    font_size: f32,
    ink_override: Option<Color>,
) -> El {
    let doc = crate::blocks::build(src);
    let mut look = look_for(v, width.max(80.0), crate::front_matter::PreviewLayout::Default);
    look.family = match font {
        crate::canvas_app::CanvasFont::Hand => theme::EXCALIFONT,
        crate::canvas_app::CanvasFont::Sans => theme::SANS,
        crate::canvas_app::CanvasFont::Serif => theme::SERIF,
        crate::canvas_app::CanvasFont::Mono => super::styles::ui_mono_family(),
    };
    let (asc, desc) = theme::metrics(look.family);
    look.asc = asc;
    look.desc = desc;
    look.xh = page::x_height(look.family);
    look.b = font_size;
    if font == crate::canvas_app::CanvasFont::Hand {
        look.lead = 1.25;
    }
    if let Some(ink) = ink_override {
        look.c.text = ink;
        look.c.strong = ink;
    }
    let gaps = page::gaps(look.b, &doc.blocks);
    let cx = Cx {
        v,
        look: &look,
        doc: Some(&doc),
        find: None,
        selectable: false,
        page_chrome: false,
        link_line: false,
        diagrams: true,
        tags: None,
        sidenotes_active: false,
        note_path: None,
    };
    let tone = Tone { color: look.c.text, size: look.b, lead: look.lead, contained: true, quote_depth: 0 };
    let mut col_el = col().key(key).w_full();
    for (i, bl) in doc.blocks.iter().enumerate() {
        let gap = if i == 0 { 0.0 } else { gaps.get(i).copied().unwrap_or(0.0) };
        col_el = col_el.child(el().w_full().pt(gap).child(cx.top_block(bl, tone).w_full()));
    }
    col_el
}

/// The page (VER-32): a virtual list of the note's top-level blocks, so only the rows near the
/// view exist. Each row is its block with the rhythm's gap above it (PAGE-54 to PAGE-67), keyed
/// by the block's content key, so the outline and links can scroll to it and the page holds its
/// place when lines above it change (RD-11).
pub fn preview(v: V) -> El {
    let s = v.s;
    let is_primary = v.is_primary();
    let sc = v.scope();
    let spec_owned = v.view.cloned();
    let doc = v.doc();
    let reader = v.reader();
    let card_find_q = (!is_primary && matches!(v.view.map(|sp| &sp.id), Some(crate::note_view::ViewId::Card(_))))
        .then(|| s.canvas_find_query())
        .flatten();
    let find = if is_primary {
        match s.find_matcher() {
            Ok(Some(matcher)) => {
                let cur = s.find_matches().get(s.reader.find.cur).map(|m| (m.pid, m.k));
                Some(Hl { matcher, cur, place: s.reader.reveal.place_n() })
            }
            _ => None,
        }
    } else if card_find_q.is_some() {
        s.canvas_find_matcher().map(|matcher| Hl { matcher, cur: None, place: None })
    } else {
        None
    };
    // A row is built again only when something it draws from changes.
    let set = s.settings();
    let col_geom = column(v);
    let doc_w = match v.view {
        Some(sp) => sp.size[0],
        None => super::editor::doc_width(v),
    };
    let layout = s.preview_layout_of(v.view);
    let folds = Rc::new(s.page_folds_of(v.view));
    let fm_expanded = s.front_matter_expanded_of(v.view);
    let table_copy_open = s.menu().and_then(|m| match m.of {
        crate::layer::MenuOf::TableCopy(l) => Some(l),
        _ => None,
    });
    let doc_hash = s.doc_hash_of(v.view);
    let note_rel = v.note();
    let version = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            doc_hash,
            note_rel,
            s.vault.as_ref().map(|v| &v.path),
            (set.size, set.line_height, &set.preview_font, &set.code_font, s.sys_fonts_ready, layout),
            v.p as *const crate::theme::Pal as usize,
            (col_geom.width.to_bits(), col_geom.gutter.to_bits(), doc_w.to_bits()),
            (find.as_ref().map(|f| (s.find_query(), s.find_opts(), f.cur, f.place)), card_find_q),
            s.names_gen,
            s.images.epoch.get(),
            reader.copied.map(|(l, _)| l),
            (folds.sig, s.note_mode(), crate::motion::reduced()),
            spec_owned.as_ref().map(|sp| (
                sp.interactive,
                sp.max_level,
                sp.only_lines.as_ref().map(|v| v.iter().map(|r| (r.start, r.end)).collect::<Vec<_>>()),
                sp.lifted_out.iter().map(|(r, ex, id)| (r.start, r.end, ex.as_str(), id.as_str())).collect::<Vec<_>>(),
                sp.font_override,
                sp.size_override.map(f32::to_bits),
                sp.ink_override.map(|c| (c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits())),
                sp.bg_override.map(|c| (c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits())),
            )),
        )
            .hash(&mut h);
        h.finish()
    };
    let look = Rc::new(look(v));
    let page_bg = look.c.bg;
    let find = Rc::new(find);
    let gaps = if look.typeset {
        Rc::new(page::typeset_gaps(look.b, look.lead, &doc.blocks))
    } else {
        let cached_gaps = reader.map.borrow().gaps();
        if cached_gaps.len() == doc.blocks.len() { cached_gaps } else { Rc::new(page::gaps(look.b, &doc.blocks)) }
    };
    let ts_plan = Rc::new(if look.typeset { TypesetPlan::build(&doc) } else { TypesetPlan::default() });
    let estimate = page::row_estimate_with_lead(look.b, look.lead);
    let (p, dark, vw, vh, trailing) = (v.p, v.dark, v.vw, v.vh, v.trailing);
    // The rows read the blocks this view parsed: `App::doc` hashes the whole note to find its
    // cache, and the list asks every row's key when it is made.
    let rows = doc.clone();
    let has_notes = look.typeset && doc_has_cited_footnotes(&doc);
    let right_free = (doc_w - col_geom.gutter - col_geom.width).max(0.0);
    let sidenote_gap = TYPESET_SN_GAP;
    let sidenotes_active = is_primary && has_notes && !v.s.wide() && right_free >= sidenote_gap + TYPESET_SN_MIN_W + TYPESET_SN_EDGE;
    let sidenote_w = if sidenotes_active {
        (right_free - sidenote_gap - TYPESET_SN_EDGE).clamp(TYPESET_SN_MIN_W, TYPESET_SN_TARGET_W)
    } else {
        0.0
    };
    let bar_w = super::components::mini_bar_w(1);
    let bridge = 10.0;
    let in_margin = is_primary && !sidenotes_active && right_free >= bar_w + 16.0;
    let gutter_l = if is_primary { col_geom.gutter.min(r(look.b * 4.0).max(48.0)) } else { col_geom.gutter };
    let gutter_r = if sidenotes_active {
        (sidenote_gap + sidenote_w).min(right_free)
    } else if in_margin {
        (bar_w + bridge).min(right_free)
    } else if !is_primary {
        right_free
    } else {
        0.0
    };
    let glide = if crate::motion::reduced() {
        rune::Spring::NONE
    } else {
        super::tokens::motion::layout_glide_spring()
    };
    // Precompute heading levels per block when a mounted card applies a max_level depth cap.
    let block_levels: Rc<Vec<usize>> = Rc::new(if spec_owned.as_ref().is_some_and(|sp| sp.max_level.is_some()) {
        let mut lv = 0usize;
        doc.blocks
            .iter()
            .map(|b| {
                if let Kind::Heading { level, .. } = b.kind {
                    lv = level as usize;
                }
                lv
            })
            .collect()
    } else {
        Vec::new()
    });
    let key_spec = spec_owned.clone();
    let row_spec = spec_owned.clone();
    let row_sc = sc.clone();
    let sel_sc = sc.clone();
    let list_col = col()
        .key(v.key("preview"))
        .w_full()
        .selection_group(true)
        .on_selection_change(move |s: &mut App, ch, tx| s.in_view(&sel_sc, |s| s.on_preview_selection_change(ch, tx)))
        .growth(rune::GrowthSpec { spring: glide, ..rune::GrowthSpec::default() })
        .virtual_rows(
            doc.blocks.len(),
            estimate,
            move |s: &App, i| {
                let raw = s.row_key_of(key_spec.as_ref(), &doc, i);
                match &key_spec {
                    Some(sp) => Cow::Owned(sp.id.key(&raw)),
                    None => Cow::Owned(raw),
                }
            },
            move |s: &App, i| {
                let v = V { s, p, dark, vw, vh, trailing, caret: None, caret_view: None, find_at: None, place_at: None, sel_bar: None, view: row_spec.as_ref() };
                let doc = rows.clone();
                let Some(bl) = doc.blocks.get(i) else { return el() };
                if folds.hidden.get(i) == Some(&true) {
                    return el();
                }
                if let Some(sp) = row_spec.as_ref() {
                    if let Some(only) = &sp.only_lines
                        && !only.iter().any(|r| bl.lines.start < r.end && r.start < bl.lines.end)
                    {
                        return el();
                    }
                    if let Some(max_lv) = sp.max_level {
                        match bl.kind {
                            Kind::Heading { level, .. } if (level as usize) > max_lv => return el(),
                            Kind::Heading { .. } => {}
                            _ if block_levels.get(i).copied().unwrap_or(0) > max_lv => return el(),
                            _ => {}
                        }
                    }
                    if let Some((r, excerpt, target_id)) = sp
                        .lifted_out
                        .iter()
                        .find(|(r, _, _)| {
                            let overlaps = bl.lines.start < r.end && r.start < bl.lines.end;
                            if !overlaps {
                                return false;
                            }
                            // For lists, item-level lifting is rendered per item inside `list::list`
                            // unless the lifted range covers the entire list (e.g. a lifted heading section).
                            !matches!(bl.kind, Kind::List(_)) || (r.start <= bl.lines.start && r.end >= bl.lines.end)
                        })
                    {
                        // Show the quiet placeholder once on the first block of a lifted section.
                        let is_first = i == 0
                            || !doc
                                .blocks
                                .get(i - 1)
                                .is_some_and(|prev| prev.lines.start < r.end && r.start < prev.lines.end);
                        if !is_first {
                            return el();
                        }
                        let gap = if i == 0 { 0.0 } else { gaps.get(i).copied().unwrap_or(0.0) };
                        let target_c = target_id.clone();
                        return el()
                            .key(v.key(&format!("lifted:{i}")))
                            .w_full()
                            .pt(gap)
                            .px(col_geom.gutter)
                            .child(
                                text(format!("↗ {excerpt} is out on the canvas"))
                                    .w(col_geom.width)
                                    .font(look.prose(page::r(look.b * 0.9), 1.45).italic())
                                    .color(look.c.faint)
                                    .wrap(),
                            )
                            .cursor(rune::Cursor::Pointer)
                            .on_press(move |s: &mut App| s.canvas_focus_card(&target_c));
                    }
                }
                let fold = folds.heads.get(&i).copied();
                let gap = if !is_primary && i == 0 { 12.0 } else { gaps.get(i).copied().unwrap_or(0.0) };
                let raw_key = s.row_key_of(v.view, &doc, i);
                let key = v.key(&raw_key);
                let mut row_ver = if matches!(bl.kind, Kind::FrontMatter { .. }) {
                    version ^ (fm_expanded as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
                } else if table_copy_open.is_some_and(|l| bl.lines.start <= l && l < bl.lines.end) {
                    version ^ (table_copy_open.unwrap() as u64 + 1).wrapping_mul(0x517c_c1b7_2722_0a95)
                } else {
                    version
                };
                let rdr = v.reader();
                if let Some(active) = v.note() {
                    for ((p_path, l), &open) in &rdr.details_open {
                        if p_path == active && bl.lines.start <= *l && *l < bl.lines.end {
                            row_ver ^= ((*l as u64) + 1)
                                .wrapping_mul(0x2545_f491_4f6c_dd1d)
                                .wrapping_add(u64::from(open));
                        }
                    }
                    for (p_path, l) in &rdr.mermaid_source {
                        if p_path == active && bl.lines.start <= *l && *l < bl.lines.end {
                            row_ver ^= ((*l as u64) + 1).wrapping_mul(0x94d0_49bb_1331_11eb);
                        }
                    }
                    for (p_path, l) in &rdr.code_expanded {
                        if p_path == active && bl.lines.start <= *l && *l < bl.lines.end {
                            row_ver ^= ((*l as u64) + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                        }
                    }
                    for (p_path, l) in &rdr.code_wrapped {
                        if p_path == active && bl.lines.start <= *l && *l < bl.lines.end {
                            row_ver ^= ((*l as u64) + 1).wrapping_mul(0x6c62_272e_07bb_0142);
                        }
                    }
                }
                let sc_row = row_sc.clone();
                rune::memo(key.clone(), row_ver, || {
                    let cx = Cx { v, look: &look, doc: Some(&doc), find: (*find).as_ref(), selectable: true, page_chrome: is_primary, link_line: false, diagrams: true, tags: None, sidenotes_active, note_path: v.view.map(|sp| sp.note.as_str()) };
                    let tone = Tone { color: look.c.text, size: look.b, lead: look.lead, contained: false, quote_depth: 0 };
                    // A right-click on the row, its gap above included, opens its block's menu (RD-68).
                    let line = bl.lines.start;
                    let hover = crate::ui::tokens::motion::hover_reveal();
                    // The hover_group encloses the reading column plus the left margin (`#`, `+N`)
                    // and right margin (`block-actions`), so moving the pointer from text onto a
                    // margin control never leaves the hover area.
                    let has_headings = doc.blocks.iter().any(|b| matches!(b.kind, Kind::Heading { .. }));
                    let is_section = is_primary && (matches!(bl.kind, Kind::Heading { .. }) || (!has_headings && i == 0));
                    let block_el = if is_section {
                        let sec_key = v.key(&format!("preview-sec:{line}"));
                        let sec_label = match &bl.kind {
                            Kind::Heading { text: t, .. } if !t.is_empty() => t.clone(),
                            _ => "Note".to_string(),
                        };
                        let fold_idx = fold.map(|(n, _, _)| n);
                        let sc_k = sc_row.clone();
                        super::components::Highlight::chrome(p, super::tokens::Zone::Page)
                            .hover_fill(Color::TRANSPARENT)
                            .apply(
                                super::focus::stop(el())
                                    .key(sec_key)
                                    .transition(rune::Transition::none())
                                    .ml(gutter_l - super::tokens::space::PX_6)
                                    .w(col_geom.width + 2.0 * super::tokens::space::PX_6)
                                    .px(super::tokens::space::PX_6)
                                    .py(2.0)
                                    .radius(super::tokens::radius::CONTROL)
                                    .focusable(true)
                                    .role("group")
                                    .label(sec_label)
                                    .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
                                        s.in_view(&sc_k, |s| {
                                            if crate::focus::chord(ev) {
                                                return false;
                                            }
                                            let shift = ev.mods.shift;
                                            match &ev.key {
                                                rune::Key::Tab => s.preview_tab_section(line, shift, tx),
                                                rune::Key::Down if !shift => {
                                                    s.scroll_lines(true, tx);
                                                    true
                                                }
                                                rune::Key::Up if !shift => {
                                                    s.scroll_lines(false, tx);
                                                    true
                                                }
                                                rune::Key::PageDown if !shift => {
                                                    s.scroll_page(true, tx);
                                                    true
                                                }
                                                rune::Key::PageUp if !shift => {
                                                    s.scroll_page(false, tx);
                                                    true
                                                }
                                                rune::Key::Home if !shift => {
                                                    s.scroll_top(tx);
                                                    true
                                                }
                                                rune::Key::End if !shift => {
                                                    s.scroll_bottom(tx);
                                                    true
                                                }
                                                rune::Key::Text(t) if t == " " => {
                                                    s.scroll_page(!shift, tx);
                                                    true
                                                }
                                                rune::Key::Enter if !shift && !s.active_locked() => {
                                                    s.open_sheet_at(Some(line), crate::sheet::Scope::Block, tx);
                                                    true
                                                }
                                                rune::Key::Left if !shift => {
                                                    if let Some(n) = fold_idx
                                                        && !s.page_folds().heads.get(&i).is_some_and(|&(_, folded, _)| folded)
                                                    {
                                                        s.toggle_page_fold(n);
                                                    }
                                                    true
                                                }
                                                rune::Key::Right if !shift => {
                                                    if let Some(n) = fold_idx
                                                        && s.page_folds().heads.get(&i).is_some_and(|&(_, folded, _)| folded)
                                                    {
                                                        s.toggle_page_fold(n);
                                                    }
                                                    true
                                                }
                                                rune::Key::Escape => {
                                                    if !s.esc_takes_notice() && !s.dismiss_bloom(tx) {
                                                        s.keys_to_note(tx);
                                                    }
                                                    true
                                                }
                                                _ => {
                                                    if s.layer().is_none()
                                                        && let Some(run) = s
                                                            .keymap
                                                            .lookup(crate::keymap::Ctx::Reader, ev)
                                                            .into_iter()
                                                            .filter(|a| matches!(a.id, "reader.mode-preview" | "reader.mode-map" | "reader.mode-board"))
                                                            .find_map(|a| crate::keys::handler(a.id))
                                                    {
                                                        run(s, tx);
                                                        true
                                                    } else {
                                                        false
                                                    }
                                                }
                                            }
                                        })
                                    })
                                    .child(cx.top_block_at(bl, i, &ts_plan, tone).w(col_geom.width)),
                            )
                    } else {
                        cx.top_block_at(bl, i, &ts_plan, tone).ml(gutter_l).w(col_geom.width)
                    };
                    // In Typeset mode with wide right margin, footnotes already placed beside citing
                    // paragraphs as Tufte margin sidenotes are omitted from the bottom block.
                    if sidenotes_active
                        && let Kind::Footnotes { items } = &bl.kind
                        && items.iter().all(|f| f.refs > 0)
                    {
                        return el();
                    }
                    let (sidenotes_el, sidenote_min_h) = if sidenotes_active {
                        match cx.typeset_sidenotes(bl, gutter_l + col_geom.width + sidenote_gap, sidenote_w) {
                            Some((el_sn, h)) => (Some(el_sn), h),
                            None => (None, 0.0),
                        }
                    } else {
                        (None, 0.0)
                    };
                    let lift_grip = if !is_primary
                        && v.interactive()
                        && let Some(sp) = v.view
                        && sp.only_lines.is_none()
                        && let crate::note_view::ViewId::Card(ref cid) = sp.id
                        && v.note().is_some_and(|rel| !v.s.is_note_locked_file(rel))
                    {
                        let cid_p = cid.clone();
                        let cid_d = cid.clone();
                        let grip_r = ((gutter_r - 24.0) * 0.5).max(2.0);
                        Some(
                            el().pin(None, Some(0.0), Some(grip_r), None)
                                .group_opacity(0.0, 1.0)
                                .keeps_text_selection()
                                .child(
                                    super::components::IconButton::new(
                                        v.p,
                                        format!("canvas-lift-grip:{cid}:{line}"),
                                        &super::icons::EXTERNAL,
                                        "Lift onto canvas",
                                    )
                                    .size(super::components::IconButtonSize::Sm)
                                    .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                                        s.canvas_lift_line(&cid_p, line, tx);
                                    }),
                                )
                                .on_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut rune::Tx| {
                                    if matches!(d.phase, rune::Phase::Up) {
                                        let dist = d.dx.hypot(d.dy);
                                        if dist >= 16.0 {
                                            s.canvas_lift_line(&cid_d, line, tx);
                                        }
                                    }
                                }),
                        )
                    } else {
                        None
                    };
                    let mut band = el()
                        .ml(col_geom.gutter - gutter_l)
                        .w(gutter_l + col_geom.width + gutter_r)
                        .hover_group()
                        .hover_motion(hover, hover)
                        .child(block_el)
                        .children(lift_grip)
                        .children(sidenotes_el)
                        .children(is_primary.then(|| cx.heading_anchor(bl, fold, gutter_l)).flatten())
                        .children(is_primary.then(|| fold.filter(|&(_, folded, _)| folded).map(|f| cx.fold_mark(bl, f, gutter_l))).flatten());
                    if sidenote_min_h > 0.0 {
                        band = band.min_h(sidenote_min_h);
                    }
                    if let crate::note_view::ViewScope::Mounted {
                        id: crate::note_view::ViewId::Card(ref cid),
                        ..
                    } = sc_row
                    {
                        let cid = cid.clone();
                        band = band.on_layout_tx(move |s: &mut App, rect, tx| {
                            s.canvas_record_block_rect(&cid, line, rect, tx);
                        });
                    }
                    let sc_lay = sc_row.clone();
                    let sc_sec = sc_row;
                    let raw_key_lay = raw_key;
                    el().w_full()
                        .pt(gap)
                        .pb(if !is_primary && i + 1 == doc.blocks.len() { 16.0 } else { 0.0 })
                        .fold_glide(glide)
                        .child(band)
                        .on_layout_tx(move |s: &mut App, rect, tx| {
                            s.in_view(&sc_lay, |s| {
                                s.row_laid_out(&raw_key_lay, [rect[0] + col_geom.gutter, rect[1], col_geom.width, rect[3]], tx)
                            })
                        })
                        .on_secondary_press(move |s: &mut App, at, tx| {
                            s.in_view(&sc_sec, |s| s.open_menu(crate::layer::MenuOf::Block(line), (at.x, at.y), tx))
                        })
                })
            },
        )
        .virtual_rows_version(doc_hash);

    if is_primary {
        list_col
    } else {
        let live_scroll = reader.scroll.clone();
        col()
            .key(v.key(crate::reader::SCROLL))
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .fill(page_bg)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .on_scroll_offset(move |at| {
                live_scroll.set([at.offset[1], at.max[1], at.viewport[1], at.viewport[0]]);
            })
            .child(list_col)
    }
}

/// Top-level block `i` of `doc` drawn by the page's renderer in the dim tier, for the edit
/// sheet's context (SHEET-022).
pub fn context(v: V, doc: &Doc, i: usize) -> El {
    let look = look(v);
    let Some(bl) = doc.blocks.get(i) else { return el() };
    let cx = Cx { v, look: &look, doc: Some(doc), find: None, selectable: false, page_chrome: false, link_line: false, diagrams: true, tags: None, sidenotes_active: false, note_path: None };
    let tone = Tone { color: look.c.dim, size: look.b, lead: look.lead, contained: false, quote_depth: 0 };
    cx.block(bl, tone).w_full()
}

/// Renders `blocks` at `width` using the exact reader renderer (interactive checkboxes, links,
/// syntax-highlighted code/diffs, tables, quotes, alerts, images), contained so top-level lists
/// indent cleanly.
#[allow(dead_code)]
pub fn render_blocks(v: V, doc: &Doc, blocks: &[Block], width: f32) -> El {
    let look = look_at(v, width);
    let cx = Cx { v, look: &look, doc: Some(doc), find: None, selectable: true, page_chrome: false, link_line: false, diagrams: true, tags: None, sidenotes_active: false, note_path: None };
    let tone = Tone { color: look.c.text, size: look.b, lead: look.lead, contained: true, quote_depth: 0 };
    cx.stack(blocks, tone, false).w_full()
}

/// Renders `blocks` at `width` in Inter Variable (`look_ui_at`) for Board header notes and the
/// Card Mini Window, keeping Preview's `render_blocks` untouched.
pub fn render_blocks_ui(v: V, doc: &Doc, blocks: &[Block], width: f32) -> El {
    let look = look_ui_at(v, width);
    let cx = Cx { v, look: &look, doc: Some(doc), find: None, selectable: true, page_chrome: false, link_line: false, diagrams: true, tags: None, sidenotes_active: false, note_path: None };
    let tone = Tone { color: look.c.text, size: look.b, lead: 1.6, contained: true, quote_depth: 0 };
    cx.stack(blocks, tone, false).w_full()
}

/// The compiled find matcher and the current match as (piece, match in the piece).
pub(super) struct Hl {
    matcher: Rc<crate::md::FindMatcher>,
    cur: Option<(usize, usize)>,
    /// The current match's `place` number while it waits to be placed above a band.
    place: Option<u32>,
}

/// What an image shows (BLK-72).
pub(in crate::ui) enum Pic {
    Ready(rune::Image),
    Loading,
    /// Not there, with the placeholder's message.
    Missing(String),
}

/// The placeholder's message while an image loads.
pub(in crate::ui) const LOADING: &str = "Loading image…";

/// What every block needs: the view, the page's look, the whole document (for anchors) and
/// the find query.
#[derive(Clone, Copy)]
pub(super) struct Cx<'a> {
    pub(super) v: V<'a>,
    pub(super) look: &'a Look,
    /// Links to anchors go to their block's line. Without it, as on the map, they name the
    /// anchor, so a footnote reference finds the footnote's own node (MAP-054).
    doc: Option<&'a Doc>,
    find: Option<&'a Hl>,
    selectable: bool,
    /// True only on the main Preview page (enables inline Preview block chrome such as table
    /// sticky scroll caps and hover/focus Copy/Expand mini-bars; false in modals/context/map).
    pub(super) page_chrome: bool,
    /// Links carry a quiet underline at rest, not only under the pointer: on map nodes and board
    /// cards, where a theme's link ink can sit close to the text's.
    link_line: bool,
    /// A Mermaid fence draws as its diagram (`P-MD-06`). Off only in `Cx::map`: the board's
    /// cards show a mark for it, and inside a map card (a quote, an alert) it stays source. A
    /// Mermaid node on the map draws its own diagram (`map::card`, MAP-049).
    diagrams: bool,
    /// `#tag`s draw as `TagBadge` chips in this tone, as on the board (`Cx::map`, MAP-053), else
    /// as inline-code chips (BLK-101).
    tags: Option<super::components::TagTone>,
    /// True on the main Typeset page when right-margin sidenotes are active (hides inline
    /// superscripts for `{-}` unnumbered margin notes).
    sidenotes_active: bool,
    /// Optional note path override for non-Primary views (canvas cards, peek, beside) so images
    /// and task toggles target that note rather than `App::active`.
    pub(super) note_path: Option<&'a str>,
}

impl Hl {
    /// Compiled `matcher`, with `cur` the current match as (piece, match in the piece).
    pub(super) fn with_matcher(matcher: Rc<crate::md::FindMatcher>, cur: Option<(usize, usize)>) -> Hl {
        Hl { matcher, cur, place: None }
    }
}

impl<'a> Cx<'a> {
    /// True when footnote `num` begins with Onyx's `{-}` unnumbered marginnote marker.
    fn is_marginnote(&self, num: usize) -> bool {
        let Some(doc) = self.doc else { return false };
        doc.blocks
            .iter()
            .filter_map(|b| match &b.kind {
                Kind::Footnotes { items } => Some(items.iter()),
                _ => None,
            })
            .flatten()
            .find(|f| f.number == num)
            .is_some_and(|f| strip_marginnote_marker(&f.blocks).1)
    }

    /// The reader's renderer for the map's labels and cards, marking `find`'s matches.
    pub(super) fn map(v: V<'a>, look: &'a Look, find: Option<&'a Hl>) -> Cx<'a> {
        Cx { v, look, doc: None, find, selectable: false, page_chrome: false, link_line: true, diagrams: false, tags: Some(super::components::TagTone::Accent), sidenotes_active: false, note_path: v.view.map(|sp| sp.note.as_str()) }
    }

    /// Associates this context with a specific note path for relative images and task toggles.
    pub(super) fn with_note(self, rel: &'a str) -> Cx<'a> {
        Cx { note_path: Some(rel), ..self }
    }

    /// The same, with `#tag` chips in `tone` where they draw as `TagBadge`s: a done task's are
    /// neutral, as on its board card.
    pub(super) fn tag_tone(self, tone: super::components::TagTone) -> Cx<'a> {
        Cx { tags: self.tags.map(|_| tone), ..self }
    }

    /// Standalone reader renderer for modal previews (such as the expanded table `MiniCard`).
    pub(super) fn modal(v: V<'a>, look: &'a Look, doc: &'a Doc) -> Cx<'a> {
        Cx { v, look, doc: Some(doc), find: None, selectable: true, page_chrome: false, link_line: false, diagrams: true, tags: None, sidenotes_active: false, note_path: None }
    }

    /// Live WYSIWYM renderer for non-active blocks in `Mode::Edit`: renders real headings,
    /// formatted inline text, clickable task checkboxes, tables, code blocks, callouts, images,
    /// and Mermaid diagrams while letting plain clicks activate inline editing.
    pub(super) fn wysiwym(v: V<'a>, look: &'a Look, doc: &'a Doc, find: Option<&'a Hl>) -> Cx<'a> {
        Cx { v, look, doc: Some(doc), find, selectable: false, page_chrome: false, link_line: false, diagrams: true, tags: None, sidenotes_active: false, note_path: v.view.map(|sp| sp.note.as_str()) }
    }
}

impl Cx<'_> {
    /// The first source line of the block an anchor names.
    fn anchor_line(&self, anchor: &str) -> Option<usize> {
        let doc = self.doc?;
        doc.anchors.get(anchor).and_then(|&i| doc.blocks.get(i)).map(|b| b.lines.start)
    }

    pub(super) fn sel(&self) -> Option<Color> {
        self.selectable.then_some(self.look.c.selection)
    }

    pub(super) fn selectable_text(&self, e: El) -> El {
        match self.sel() {
            Some(bg) => e.selectable(true).selection_color(bg),
            None => e,
        }
    }

    pub(super) fn rich(&self, runs: &[Run], tone: Tone) -> Rich {
        let mut r = Rich { bloom: self.page_chrome, scope: self.v.scope(), ..Rich::default() };
        r.runs(runs, self, tone);
        r
    }

    /// `rich`, with the find matches of piece `pid` marked.
    fn rich_at(&self, runs: &[Run], tone: Tone, pid: Option<usize>) -> Rich {
        let mut r = self.rich(runs, tone);
        r.marks = self.marks(pid, &r.text, 0).0;
        r
    }

    fn rich_at_opts(&self, runs: &[Run], tone: Tone, pid: Option<usize>, allow_small_caps: bool, opening_lead: bool) -> Rich {
        let mut r = Rich { bloom: self.page_chrome, scope: self.v.scope(), ..Rich::default() };
        r.runs_with(runs, self, tone, allow_small_caps, opening_lead);
        r.marks = self.marks(pid, &r.text, 0).0;
        r
    }

    /// Find highlights over `text`, piece `pid`, numbering matches from `k0` (RD-59): the find
    /// colour, and the current match solid accent with its key for scrolling. Returns the
    /// highlights and the number of matches.
    pub(super) fn marks(&self, pid: Option<usize>, text: &str, k0: usize) -> (Vec<TextHighlight>, usize) {
        let (Some(h), Some(pid)) = (self.find, pid) else { return (Vec::new(), 0) };
        let c = &self.look.c;
        let ranges = h.matcher.find_ranges(text);
        let n = ranges.len();
        let mut out = Vec::new();
        for (i, r) in ranges.into_iter().enumerate() {
            let k = k0 + i;
            let is_cur = h.cur == Some((pid, k));
            if r.is_empty() {
                if is_cur {
                    let anchor = if r.start < text.len() {
                        Some(r.start..r.start + text[r.start..].chars().next().map_or(1, char::len_utf8))
                    } else {
                        text[..r.start].chars().next_back().map(|ch| r.start - ch.len_utf8()..r.start)
                    };
                    if let Some(ar) = anchor {
                        if let Some(pn) = h.place {
                            out.push(TextHighlight::new(ar.clone(), Color::TRANSPARENT).key(crate::reader::place_key(pn)));
                        }
                        out.push(TextHighlight::new(ar, Color::TRANSPARENT).key(crate::reader::FIND_CUR));
                    }
                }
                continue;
            }
            if is_cur && let Some(pn) = h.place {
                out.push(TextHighlight::new(r.clone(), Color::TRANSPARENT).key(crate::reader::place_key(pn)));
            }
            out.push(if is_cur {
                TextHighlight::new(r, c.find_current).color(c.find_current_text).key(crate::reader::FIND_CUR)
            } else {
                TextHighlight::new(r, c.find)
            });
        }
        (out, n)
    }

    /// Find highlights over `text` (piece `pid`), partitioned across each `(lo, hi)` byte range so
    /// per-line wrapped code blocks keep exact document match indices and multi-line regex hits.
    pub(super) fn marks_for_lines(&self, pid: Option<usize>, text: &str, line_ranges: &[(usize, usize)]) -> Vec<Vec<TextHighlight>> {
        let mut per_line: Vec<Vec<TextHighlight>> = vec![Vec::new(); line_ranges.len()];
        let (Some(h), Some(pid)) = (self.find, pid) else { return per_line };
        let c = &self.look.c;
        for (k, r) in h.matcher.find_ranges(text).into_iter().enumerate() {
            let is_cur = h.cur == Some((pid, k));
            let mut cur_marked = false;
            for (idx, &(lo, hi)) in line_ranges.iter().enumerate() {
                if r.is_empty() {
                    if is_cur && r.start >= lo && r.start <= hi && !cur_marked {
                        let line_s = &text[lo..hi];
                        let rel = r.start - lo;
                        let anchor = if rel < line_s.len() {
                            Some(rel..rel + line_s[rel..].chars().next().map_or(1, char::len_utf8))
                        } else {
                            line_s[..rel].chars().next_back().map(|ch| rel - ch.len_utf8()..rel)
                        };
                        if let Some(ar) = anchor {
                            if let Some(pn) = h.place {
                                per_line[idx].push(TextHighlight::new(ar.clone(), Color::TRANSPARENT).key(crate::reader::place_key(pn)));
                            }
                            per_line[idx].push(TextHighlight::new(ar, Color::TRANSPARENT).key(crate::reader::FIND_CUR));
                            cur_marked = true;
                        }
                    }
                    continue;
                }
                let s = r.start.max(lo);
                let e = r.end.min(hi);
                if s >= e {
                    continue;
                }
                let local = (s - lo)..(e - lo);
                if is_cur && !cur_marked {
                    if let Some(pn) = h.place {
                        per_line[idx].push(TextHighlight::new(local.clone(), Color::TRANSPARENT).key(crate::reader::place_key(pn)));
                    }
                    per_line[idx].push(TextHighlight::new(local, c.find_current).color(c.find_current_text).key(crate::reader::FIND_CUR));
                    cur_marked = true;
                } else {
                    per_line[idx].push(TextHighlight::new(local, if is_cur { c.find_current } else { c.find }));
                }
            }
        }
        per_line
    }

    /// A top-level block of the page with optional Typeset document-role metadata (byline,
    /// epigraph, opening small-caps lead-in, and numbered figures).
    fn top_block_at(&self, bl: &Block, idx: usize, plan: &TypesetPlan, tone: Tone) -> El {
        let line = bl.lines.start;
        let (inner, wrap_key) = if self.look.typeset {
            if plan.byline_idx == Some(idx)
                && let Kind::Paragraph { runs } = &bl.kind
            {
                let sz = r(self.look.b * 0.94);
                let st = self.look.prose(sz, 1.4).italic();
                (
                    self.rich_at_opts(runs, Tone { size: sz, color: self.look.c.dim, ..tone }, bl.pid, false, false)
                        .el(st, self.look.c.dim, self.sel())
                        .key("typeset-byline")
                        .w_full()
                        .align(rune::Align::Center),
                    true,
                )
            } else if plan.epigraph_idx == Some(idx)
                && let Kind::Quote { blocks } = &bl.kind
            {
                (self.typeset_quote(blocks, tone, true), true)
            } else if plan.opening_idx == Some(idx)
                && let Kind::Paragraph { runs } = &bl.kind
                && !is_tag_line(runs)
                && !runs.iter().any(|r| r.img.is_some())
            {
                (
                    self.rich_at_opts(runs, tone, bl.pid, true, true)
                        .el(self.look.prose(tone.size, tone.lead), tone.color, self.sel())
                        .key("typeset-opening")
                        .w_full(),
                    true,
                )
            } else if let Kind::Image { img, .. } = &bl.kind {
                (self.image_with_fig(img, bl.lines.clone(), None, plan.figure_nums.get(&idx).copied()), false)
            } else {
                (self.block(bl, tone), false)
            }
        } else {
            (self.block(bl, tone), false)
        };
        let host = if wrap_key { el().w_full().child(inner) } else { inner };
        host.key("block")
            .on_hover_change(move |s: &mut App, on, tx| {
                if on {
                    s.reader.hover = Some(line);
                } else if s.reader.hover == Some(line) {
                    s.reader.hover = None;
                }
                tx.live_only();
            })
    }

    /// A top-level block of the page. The block under the pointer is the one Ctrl+Shift+C and e
    /// act on (RD-100).
    pub(super) fn top_block(&self, bl: &Block, tone: Tone) -> El {
        let line = bl.lines.start;
        self.block(bl, tone)
            .key("block")
            .on_hover_change(move |s: &mut App, on, tx| {
                if on {
                    s.reader.hover = Some(line);
                } else if s.reader.hover == Some(line) {
                    s.reader.hover = None;
                }
                // Nothing on the page draws the hover, so a scroll that moves blocks under the
                // pointer runs no view.
                tx.live_only();
            })
    }

    /// Blocks one under another inside a block (a quote, an alert, a list item), each with the
    /// gap the rhythm gives it (PAGE-66, PAGE-67).
    pub(super) fn stack(&self, blocks: &[Block], tone: Tone, tight: bool) -> El {
        let b = self.look.b;
        let mut out = col();
        let mut prev = None;
        for (i, bl) in blocks.iter().enumerate() {
            let k = page::rk(&bl.kind);
            out = out.child(self.block(bl, tone).mt(page::inner_gap(b, prev, k, tight)).key(format!("b-{i}")));
            prev = Some(k);
        }
        out
    }

    fn block(&self, bl: &Block, tone: Tone) -> El {
        match &bl.kind {
            Kind::FrontMatter { title, fields } => front::section(self, title, fields),
            Kind::Heading { level, runs, text: t, .. } => self.heading(*level, runs, t, bl.pid, tone),
            Kind::Paragraph { runs } if is_tag_line(runs) => tag_line(self, runs, tone),
            Kind::Paragraph { runs } if self.doc.is_some() && runs.iter().any(|r| r.img.is_some()) => {
                self.paragraph_with_images(runs, bl.lines.clone(), bl.pid, tone)
            }
            Kind::Paragraph { runs } => {
                let mut e = self.rich_at(runs, tone, bl.pid).el(self.look.prose(tone.size, tone.lead), tone.color, self.sel()).w_full();
                if self.doc.is_none() {
                    e = e.wrap_anywhere();
                }
                e
            }
            Kind::List(l) => list::list(self, l, tone),
            Kind::Quote { blocks } => self.quote(blocks, tone),
            Kind::Alert { kind, blocks } => self.alert(*kind, blocks, tone),
            Kind::Code { lang, text: t } => code::code(self, lang, t, bl.pid, bl.lines.start),
            Kind::Diff { lang, lines, added, removed, .. } => code::diff(
                self,
                code::DiffBlock { lang, lines, added: *added, removed: *removed, pid: bl.pid },
            ),
            Kind::Table(t) => table::table(self, t, tone, bl.lines.start),
            Kind::Rule => self.rule(),
            Kind::Image { img, .. } => self.image(img, bl.lines.clone()),
            Kind::Gallery { items } => self.gallery(items, bl.lines.clone()),
            Kind::Html { text: t } => self.html(t),
            Kind::Details { summary, open, blocks, summary_pid } => self.details(summary, *open, blocks, *summary_pid, tone, bl.lines.start),
            Kind::Footnotes { items } => self.footnotes(items),
        }
    }

    /// PAGE-03, PAGE-14, PAGE-15, BLK-11 to BLK-14. In Typeset layout, renders book-typeset
    /// headings: centered H1 with ornamental rule, classic serif H2, true small-caps H3, and
    /// italic serif H4–H6.
    fn heading(&self, level: usize, runs: &[Run], label: &str, pid: Option<usize>, tone: Tone) -> El {
        let look = self.look;
        let level = level.clamp(1, 6);
        let (size, lead) = page::heading_type(look.b, level);
        if look.typeset {
            // Authentic LaTeX article heading scale in Latin Modern Roman (lining figures, tight
            // title leading, bold H1–H4, italic H5–H6).
            let (ts_size, ts_lead, weight, color, italic) = match level {
                1 => (r(look.b * 1.56), 1.18, 700.0, look.c.strong, false),
                2 => (r(look.b * 1.25), 1.22, 700.0, look.c.strong, false),
                3 => (r(look.b * 1.08), 1.25, 700.0, look.c.strong, false),
                4 => (look.b, 1.30, 700.0, look.c.strong, false),
                _ => (look.b, 1.30, 400.0, look.c.strong, true),
            };
            let mut style = look.prose_weighted(ts_size, weight, ts_lead).features("'lnum' 1, 'kern' 1, 'liga' 1");
            if level == 1 {
                style = style.tracking(0.005 * ts_size);
            }
            if italic {
                style = style.italic();
            }
            let mut e = self
                .rich_at_opts(runs, Tone { size: ts_size, ..tone }, pid, false, false)
                .el(style, color, self.sel())
                .w_full()
                .role("heading")
                .level(level as u32)
                .label(label.to_string());
            if level == 1 {
                e = e.align(rune::Align::Center);
                return col()
                    .w_full()
                    .items_center()
                    .gap(r(look.b * 0.65))
                    .child(e)
                    .child(el().key("typeset-title-rule").w(56.0).h(0.85).fill(look.c.hairline));
            }
            return e;
        }
        let (weight, color) = if level <= 4 { (700.0, look.c.strong) } else { (400.0, look.c.dim) };
        let mut style = look.prose_weighted(size, weight, lead);
        if level == 6 {
            style = style.tracking(0.6);
        }
        let mut e = self.rich_at(runs, Tone { size, ..tone }, pid).el(style, color, self.sel()).w_full().role("heading").level(level as u32).label(label.to_string());
        if self.doc.is_none() {
            e = e.wrap_anywhere();
        }
        if level == 6 {
            e = e.text_case(TextCase::Uppercase);
        }
        e
    }

    /// Top-level heading `#` indicator in the left margin inside the row's `hover_group` (BLK-15,
    /// BLK-16, BLK-102): matched to the heading's font size, clicking folds when foldable else
    /// copies the heading link. Omitted while folded (`+{hidden}` occupies the slot).
    fn heading_anchor(&self, bl: &Block, fold: Option<(usize, bool, usize)>, gutter_l: f32) -> Option<El> {
        let Kind::Heading { level, slug, .. } = &bl.kind else { return None };
        if slug.is_empty() || fold.is_some_and(|(_, folded, _)| folded) {
            return None;
        }
        let look = self.look;
        let (size, lead) = page::heading_type(look.b, (*level).clamp(1, 6));
        let lh = line(size, lead);
        let hash_style = TextStyle::new(size, 400.0).family(look.mono).lh(lh);
        let w = rune::text::advance("#", hash_style).ceil();
        let gap = r(look.b * 0.6);
        let hover = crate::ui::tokens::motion::hover_reveal();
        let mut hash = el()
            .key("anchor")
            .pr(gap)
            .hover_group()
            .hover_motion(hover, hover)
            .group_opacity(0.0, 1.0)
            .cursor(rune::Cursor::Pointer)
            .role("button")
            .child(text("#").font(hash_style).color(look.c.faint).group_color(look.c.accent))
            .pin(Some(gutter_l - (w + gap)), Some(0.0), None, None);
        if let Some((n, _, _)) = fold {
            let tip = self.v.s.keymap.tip("Fold section", "reader.toggle-fold");
            hash = hash.label(tip.clone()).help(tip).on_press(move |s: &mut App| s.toggle_page_fold(n));
        } else {
            let slug = slug.clone();
            hash = hash.label("Copy a link to this heading").help("Copy link to heading").on_press(move |s: &mut App, tx: &mut Tx| s.copy_heading_link(&slug, tx));
        }
        Some(hash)
    }

    /// A folded heading's `+{hidden}` badge in the left margin (BLK-102, MAP-042), shown at rest
    /// in the heading indicator slot; clicking unfolds the section here and on the map.
    fn fold_mark(&self, bl: &Block, (n, _folded, hidden): (usize, bool, usize), gutter_l: f32) -> El {
        let look = self.look;
        let c = &look.c;
        let Kind::Heading { level, .. } = bl.kind else { return el() };
        let (size, lead) = page::heading_type(look.b, level.clamp(1, 6));
        let right = r(look.b * 0.6);
        let font = crate::map_app::chip_font(look.b, look.mono);
        let hit = 24.0f32.max(2.0 * crate::map_geom::FOLD_DOT_R);
        let h = (font.size + 6.0).max(hit);
        let tip = self.v.s.keymap.tip(&format!("Unfold, {hidden} hidden"), "reader.toggle-fold");
        let y = ((line(size, lead) - h) / 2.0).max(0.0);
        let room = r(look.b * 4.0).max(hit);
        let fold_key = format!("page-fold:{n}");
        row()
            .key("fold")
            .pin(Some(gutter_l - right - room), Some(y), None, None)
            .size(room, h)
            .justify_end()
            .center_y()
            .child(
                super::components::fold_pill(
                    self.v.p,
                    fold_key,
                    hidden,
                    format!("Unfold, {hidden} hidden"),
                    h,
                    crate::map_app::PILL_PAD,
                    1.5,
                    c.faint,
                    c.bg,
                    c.readable_dim(),
                    font,
                    move |s: &mut App, _| s.toggle_page_fold(n),
                )
                .help(tip),
            )
    }

    /// Three faint dots (BLK-17), or a centered typographic asterism (`∗   ∗   ∗`) in Typeset mode.
    fn rule(&self) -> El {
        let b = self.look.b;
        if self.look.typeset {
            let st = self.look.prose(r(b * 0.95), 1.2).tracking(r(b * 0.45));
            return row()
                .w_full()
                .h(r(b * 1.4))
                .justify_center()
                .center_y()
                .child(text("\u{2217} \u{2217} \u{2217}").key("typeset-asterism").font(st).color(self.look.c.faint));
        }
        let d = 3f32.max(r(b * 0.22));
        let dot = |i: usize| el().key(format!("dot-{i}")).size(d, d).radius(d / 2.0).fill(self.look.c.faint);
        row().w_full().h(r(b * 1.2)).justify_center().center_y().gap(r(b * 0.9)).child(dot(0)).child(dot(1)).child(dot(2))
    }

    /// A quote's bar width, the inset of its text and the tone its blocks take (BLK-33).
    pub(super) fn quote_parts(&self, tone: Tone) -> (f32, f32, Tone) {
        let b = self.look.b;
        let inset = if tone.quote_depth >= 8 {
            r(b * 0.5)
        } else if self.look.typeset {
            r(b * 1.5)
        } else {
            r(b * 1.2)
        };
        let inner = Tone { color: self.look.c.dim, size: page::quote_size(b), contained: true, quote_depth: tone.quote_depth + 1, ..tone };
        let bar = if self.look.typeset { 1.0 } else { 2f32.max(r(b / 6.0)) };
        (bar, inset, inner)
    }

    /// BLK-33 to BLK-36. In Typeset layout, renders a classic LaTeX indented quotation (no heavy
    /// vertical bar) with right-aligned attribution (`— Author`) and italic epigraph support.
    pub(super) fn quote(&self, blocks: &[Block], tone: Tone) -> El {
        if self.look.typeset {
            return self.typeset_quote(blocks, tone, false);
        }
        let look = self.look;
        let (bar, inset, inner) = self.quote_parts(tone);
        let bar_color = mix(look.c.accent, look.c.bg, 0.35);
        row()
            .w_full()
            .items_stretch()
            .child(el().key("bar").w(bar).radius(bar / 2.0).fill(bar_color))
            .child(self.stack(blocks, inner, false).key("body").grow(1.0).min_w(0.0).ml(inset - bar))
    }

    fn typeset_quote(&self, blocks: &[Block], tone: Tone, epigraph: bool) -> El {
        let look = self.look;
        let b = look.b;
        let q_size = r(b * 0.95);
        let q_lead = tone.lead;
        let inner_tone = Tone { color: look.c.text, size: q_size, lead: q_lead, contained: true, quote_depth: tone.quote_depth + 1 };

        // Detect an attribution line (`— Author`, `– Author`, `-- Author`) at the end of the last
        // paragraph across hard breaks (`br`), soft breaks (`> line 1\n> — Author`), or a dedicated
        // trailing quote paragraph (`> line 1\n>\n> — Author`).
        let mut attribution: Option<String> = None;
        let mut trimmed_blocks: Vec<Block> = blocks.to_vec();
        if let Some(last) = trimmed_blocks.last_mut()
            && let Kind::Paragraph { runs } = &mut last.kind
        {
            let mut joined = String::new();
            for run in runs.iter() {
                if run.br || run.soft {
                    joined.push('\n');
                } else {
                    joined.push_str(&run.t);
                }
            }
            if let Some((before, author)) = crate::front_matter::split_attribution(&joined) {
                attribution = Some(crate::front_matter::typeset_prose(author));
                if before.is_empty() {
                    trimmed_blocks.pop();
                } else {
                    *runs = vec![Run { t: before.replace('\n', " "), ..Run::default() }];
                }
            }
        }

        let mut body_col = col().w_full().gap(r(line(q_size, q_lead) * 0.45));
        for (idx, bl) in trimmed_blocks.iter().enumerate() {
            let child = if epigraph
                && let Kind::Paragraph { runs } = &bl.kind
            {
                self.rich_at_opts(runs, inner_tone, bl.pid, false, false)
                    .el(look.prose(q_size, q_lead).italic(), look.c.text, self.sel())
                    .w_full()
            } else {
                self.block(bl, inner_tone)
            };
            body_col = body_col.child(child.key(format!("qb-{idx}")));
        }

        if let Some(author) = attribution {
            let attr_sz = r(b * if epigraph { 0.88 } else { 0.92 });
            let attr_style = if epigraph {
                TextStyle::new(attr_sz, 400.0)
                    .family(theme::LATIN_MODERN_CAPS)
                    .lh(line(attr_sz, 1.35))
                    .tracking(attr_sz * 0.03)
                    .features("'lnum' 1, 'kern' 1")
            } else {
                look.prose(attr_sz, 1.35)
            };
            let attr_el = self
                .selectable_text(text(format!("\u{2014} {author}")).key("typeset-attribution").font(attr_style).color(look.c.dim).wrap())
                .w_full()
                .align(rune::Align::End)
                .mt(r(line(q_size, q_lead) * 0.2));
            body_col = body_col.child(attr_el);
        }

        let (pl, pr) = if epigraph { (r(b * 1.6), r(b * 0.5)) } else { (r(b * 2.1), r(b * 1.8)) };
        let mut wrap = el().w_full().pl(pl).pr(pr).child(body_col);
        if epigraph {
            wrap = wrap.key("typeset-epigraph");
        }
        wrap
    }

    /// Shared chrome for an alert card: title row, padding, gap, title height, fill, border,
    /// composited surface colour on the page, and inner text tone (BLK-37 to BLK-42).
    pub(super) fn alert_chrome(&self, kind: Alert, tone: Tone) -> (El, f32, f32, f32, Color, Color, Color, Tone) {
        let look = self.look;
        let c = &look.c;
        let b = look.b;
        let (tint, glyph) = match kind {
            Alert::Note => (c.blue, &icons::INFO),
            Alert::Tip => (c.green, &icons::LIGHT_BULB),
            Alert::Important => (c.magenta, &icons::IMPORTANT),
            Alert::Warning => (c.yellow, &icons::WARNING),
            Alert::Caution => (c.red, &icons::CAUTION),
        };
        let fill = look.ld(0.075, 0.09);
        let surf = mix(c.bg, tint, fill);
        let title_ink = if self.doc.is_none() { Roles::readable_on(tint, surf, 4.8) } else { tint };
        let (isz, title_style, title_h) = self.alert_title();
        let pad = r(b * 1.05);
        let gap = r(b * 0.5);
        let title = row()
            .key("title")
            .h(title_h)
            .gap(gap)
            .center_y()
            .child(icon(glyph, isz).color(title_ink))
            .child(text(kind.title()).font(title_style).color(title_ink).text_case(TextCase::Uppercase));
        let inner = Tone { color: c.text, size: b, contained: true, ..tone };
        let border = c.on_page(tint.alpha(look.ld(0.3, 0.24)));
        (title, pad, gap, title_h, tint.alpha(fill), border, surf, inner)
    }

    /// BLK-37 to BLK-42. In Typeset mode, renders an `amsthm`-style crisp hairline theorem box
    /// with a bold serif run-in label (`Note.`, `Tip.`, `Warning.`, ...) instead of a tinted card.
    pub(super) fn alert(&self, kind: Alert, blocks: &[Block], tone: Tone) -> El {
        if self.look.typeset {
            let look = self.look;
            let c = &look.c;
            let b = look.b;
            let pad_x = r(b * 1.0);
            let pad_y = r(b * 0.72);
            let title_style = look.prose_weighted(b, 700.0, 1.35).features("'lnum' 1, 'kern' 1");
            let title = text(format!("{}.", kind.title())).key("title").font(title_style).color(c.strong);
            let inner = Tone { color: c.text, size: b, contained: true, ..tone };
            return col()
                .w_full()
                .px(pad_x)
                .py(pad_y)
                .gap(r(b * 0.25))
                .border(0.85, c.strong.alpha(0.45))
                .child(title)
                .child(self.stack(blocks, inner, false).key("body").w_full());
        }
        let (title, pad, gap, _, fill, border, _, inner) = self.alert_chrome(kind, tone);
        col()
            .w_full()
            .padding(pad)
            .gap(gap)
            .radius(4.0)
            .fill(fill)
            .border(1.0, border)
            .child(title)
            .child(self.stack(blocks, inner, false).key("body").w_full())
    }

    /// An alert's icon size, title style and title row height (BLK-38).
    fn alert_title(&self) -> (f32, TextStyle, f32) {
        let look = self.look;
        let b = look.b;
        let ts = r(b * 0.76);
        let isz = r(b * 0.95);
        // omarky draws the icon as a Nerd Font glyph, so the row is as tall as that font's line:
        // JetBrains Mono's ascent and descent come to 1.32 em [18].
        (isz, TextStyle::new(ts, 700.0).family(look.mono).lh(line(ts, 1.3)).tracking(r(b * 0.08)), (isz * 1.32).ceil())
    }

    /// Safe `<details><summary>...</summary>...</details>` collapsible disclosure block (`P-MD-06`).
    /// Reuses canonical `IconButton::disclosure` and `tokens::motion::slide_reversible(Travel::Down)`
    /// with per-block open state in `Reader::details_open`.
    fn details(&self, summary: &[Run], default_open: bool, blocks: &[Block], summary_pid: Option<usize>, tone: Tone, at: usize) -> El {
        use super::components::{IconButton};
        use super::tokens::{Zone, motion, space};

        let look = self.look;
        let c = &look.c;
        let b = look.b;
        let interactive = self.selectable && self.doc.is_some();
        let is_open = if interactive { self.v.s.details_is_open_of(self.v.view, at, default_open) } else { default_open };
        let sc = self.v.scope();
        let pad_x = r(b * 0.85);
        let pad_y = r(b * 0.5);
        let summary_style = if look.typeset {
            look.prose_weighted(b, 700.0, 1.38).features("'lnum' 1, 'kern' 1")
        } else {
            look.prose_weighted(b, 510.0, 1.5)
        };
        let summary_rich = self.rich_at(summary, Tone { size: b, lead: 1.5, ..tone }, summary_pid);
        let summary_text = summary_rich.el(summary_style, c.strong, self.sel()).grow(1.0).min_w(0.0);

        let head = if interactive {
            let tip = if is_open { "Collapse details" } else { "Expand details" };
            let sc1 = sc.clone();
            let sc2 = sc;
            let chev = IconButton::disclosure(self.v.p, self.v.key(&format!("details-toggle:{at}")), is_open, tip)
                .zone(Zone::Page)
                .cursor_pointer(true)
                .focus_stop()
                .on_press(move |s: &mut App, _| s.in_view(&sc1, |s| s.toggle_details(at, default_open)));
            row()
                .key(self.v.key(&format!("details-head:{at}")))
                .w_full()
                .px(pad_x)
                .py(pad_y)
                .gap(space::PX_6)
                .center_y()
                .child(chev)
                .child(
                    el().key(self.v.key(&format!("details-summary:{at}")))
                        .grow(1.0)
                        .min_w(0.0)
                        .cursor(rune::Cursor::Pointer)
                        .on_press(move |s: &mut App| s.in_view(&sc2, |s| s.toggle_details(at, default_open)))
                        .child(summary_text),
                )
        } else {
            let chev_ic = if is_open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT };
            row()
                .w_full()
                .px(pad_x)
                .py(pad_y)
                .gap(space::PX_6)
                .center_y()
                .child(icon(chev_ic, 12.0).color(c.readable_dim()))
                .child(summary_text)
        };

        let inner_tone = Tone { color: c.text, size: b, contained: true, ..tone };
        let glide = if crate::motion::reduced() { rune::Spring::NONE } else { motion::layout_glide_spring() };
        let t = motion::slide_reversible(motion::Travel::Down, glide, true);
        let body_wrap = (is_open && !blocks.is_empty()).then(|| {
            el().key(format!("details-body:{at}"))
                .w_full()
                .px(r(b * 1.05))
                .py(r(b * 0.8))
                .border_sides([1.0, 0.0, 0.0, 0.0], c.hairline_soft)
                .transition(t)
                .child(self.stack(blocks, inner_tone, false).w_full())
        });
        let body_clip = if interactive {
            el().key(format!("details-clip:{at}"))
                .w_full()
                .clip_soft(0.0)
                .motion(glide)
                .child_exit(t)
                .children(body_wrap)
        } else {
            el().w_full().children(body_wrap)
        };

        let card = if look.typeset {
            col()
                .key(format!("details:{at}"))
                .w_full()
                .border(0.85, c.strong.alpha(0.35))
                .child(head)
                .child(body_clip)
        } else {
            col()
                .key(format!("details:{at}"))
                .w_full()
                .radius(4.0)
                .fill(c.card)
                .border(1.0, c.on_page(c.hairline))
                .child(head)
                .child(body_clip)
        };
        el().w_full().child(card)
    }

    /// Static (non-interactive) details rendering for Map cards (`ui/map/card.rs`).
    pub(super) fn details_static(&self, summary: &[Run], blocks: &[Block], tone: Tone) -> El {
        self.details(summary, true, blocks, None, tone, 0)
    }

    /// Natural size of a `<details>` card for Map mode (`ui/map/card.rs`), at most `max_w` wide.
    pub(super) fn details_size(&self, summary: &[Run], blocks: &[Block], tone: Tone, max_w: f32) -> [f32; 2] {
        let b = self.look.b;
        let pad_x = r(b * 0.85);
        let pad_y = r(b * 0.5);
        let body_px = r(b * 1.05);
        let body_py = r(b * 0.8);
        let summary_style = self.look.prose_weighted(b, 510.0, 1.5);
        let summary_rich = self.rich(summary, Tone { size: b, lead: 1.5, ..tone });
        let head_nat = 2.0 * pad_x + 18.0 + rune::text::measure(&summary_rich.text, &summary_rich.spans, summary_style, None).0;
        let inner = Tone { size: b, contained: true, ..tone };
        let w = self
            .stack_w(blocks, inner)
            .map_or(max_w, |bw| (2.0 * body_px + bw).max(head_nat).ceil().min(max_w));
        let head_h = 2.0 * pad_y + rune::text::measure(&summary_rich.text, &summary_rich.spans, summary_style, Some((w - 2.0 * pad_x - 18.0).max(40.0))).1;
        let body_h = if blocks.is_empty() {
            0.0
        } else {
            1.0 + 2.0 * body_py + self.stack_h(blocks, inner, (w - 2.0 * body_px).max(40.0))
        };
        [w, (head_h + body_h + 2.0).ceil()]
    }

    /// Raw HTML, shown literally (BLK-76).
    pub(super) fn html(&self, t: &str) -> El {
        let look = self.look;
        row()
            .w_full()
            .items_stretch()
            .child(el().key("rule").w(1.0).fill(look.c.hairline))
            .child(self.selectable_text(text(t.to_string()).key("text").font(self.html_style()).color(look.c.faint).wrap_anywhere()).grow(1.0).min_w(0.0).ml(r(look.b * 0.9)))
    }

    fn html_style(&self) -> TextStyle {
        self.look.mono_at(r(self.look.b * 0.8), 1.5)
    }

    // ---------- Sizes, for the map's cards, which the map lays out before Rune does ----------

    /// How wide `blocks` would set on one line each in `tone`, or None when one is more than a
    /// line of text.
    fn stack_w(&self, blocks: &[Block], tone: Tone) -> Option<f32> {
        blocks.iter().try_fold(0f32, |w, bl| {
            let (rich, style) = self.text_block(bl, tone)?;
            Some(w.max(rune::text::measure(&rich.text, &rich.spans, style, None).0))
        })
    }

    /// How tall `blocks` stack `w` wide in `tone`, as `stack` sets them. Paragraphs, headings,
    /// lists and nested quotes measure as they wrap; another block counts its source lines.
    fn stack_h(&self, blocks: &[Block], tone: Tone, w: f32) -> f32 {
        self.stack_h_in(blocks, tone, w, false)
    }

    fn stack_h_in(&self, blocks: &[Block], tone: Tone, w: f32, tight: bool) -> f32 {
        let b = self.look.b;
        let anywhere = rune::text::RichLayoutOptions::new().wrap_anywhere();
        let mut prev = None;
        let mut h = 0.0;
        for bl in blocks {
            let k = page::rk(&bl.kind);
            h += page::inner_gap(b, prev, k, tight);
            h += match &bl.kind {
                Kind::List(l) => {
                    let (_, _, indent, item_gap) = list::layout_metrics(self, l, tone);
                    let inner_w = (w - indent).max(1.0);
                    let items_h: f32 = l.items.iter().map(|it| self.stack_h_in(&it.blocks, tone, inner_w, l.tight)).sum();
                    items_h + item_gap * l.items.len().saturating_sub(1) as f32
                }
                Kind::Quote { blocks } => {
                    let (_, inset, inner) = self.quote_parts(tone);
                    self.stack_h_in(blocks, inner, (w - inset).max(1.0), false)
                }
                Kind::Details { summary, blocks, .. } => self.details_size(summary, blocks, tone, w)[1],
                _ => match self.text_block(bl, tone) {
                    Some((rich, style)) => rune::text::measure_with(if rich.text.is_empty() { " " } else { &rich.text }, &rich.spans, style, Some(w), anywhere).1,
                    None => bl.lines.len() as f32 * line(tone.size, tone.lead),
                },
            };
            prev = Some(k);
        }
        h
    }

    /// A paragraph's or heading's text and style, as `block` sets it.
    fn text_block(&self, bl: &Block, tone: Tone) -> Option<(Rich, TextStyle)> {
        match &bl.kind {
            Kind::Paragraph { runs } => Some((self.rich(runs, tone), self.look.prose(tone.size, tone.lead))),
            Kind::Heading { level, runs, .. } => {
                let (size, lead) = page::heading_type(self.look.b, *level);
                let weight = if *level <= 4 { 700.0 } else { 400.0 };
                Some((self.rich(runs, Tone { size, ..tone }), self.look.prose_weighted(size, weight, lead)))
            }
            _ => None,
        }
    }

    /// A quote's natural size, at most `max_w` wide: `[w, h]`.
    pub(super) fn quote_size(&self, blocks: &[Block], tone: Tone, max_w: f32) -> [f32; 2] {
        let (_, inset, inner) = self.quote_parts(tone);
        let w = self.stack_w(blocks, inner).map_or(max_w, |w| (inset + w).ceil().min(max_w));
        [w, self.stack_h(blocks, inner, w - inset)]
    }

    /// An alert's natural size, at most `max_w` wide: `[w, h]`.
    pub(super) fn alert_size(&self, kind: Alert, blocks: &[Block], tone: Tone, max_w: f32) -> [f32; 2] {
        let b = self.look.b;
        let (pad, gap) = (r(b * 1.05), r(b * 0.5));
        let (isz, style, title_h) = self.alert_title();
        let title = isz + gap + rune::text::advance(&kind.title().to_uppercase(), style);
        let inner = Tone { size: b, contained: true, ..tone };
        let w = self.stack_w(blocks, inner).map_or(max_w, |w| (2.0 * pad + w.max(title)).ceil().min(max_w));
        [w, 2.0 * pad + title_h + gap + self.stack_h(blocks, inner, w - 2.0 * pad)]
    }

    /// Raw HTML's natural size, at most `max_w` wide: `[w, h]`.
    pub(super) fn html_size(&self, t: &str, max_w: f32) -> [f32; 2] {
        let style = self.html_style();
        let ml = 1.0 + r(self.look.b * 0.9);
        let w = (ml + rune::text::measure(t, &[], style, None).0).ceil().min(max_w);
        let anywhere = rune::text::RichLayoutOptions::new().wrap_anywhere();
        [w, rune::text::measure_with(if t.is_empty() { " " } else { t }, &[], style, Some(w - ml), anywhere).1]
    }

    /// Where image `img` stands: its pixels, still on its way, or why it is not there.
    pub(in crate::ui) fn pic(&self, img: &Img) -> Pic {
        use crate::images::{Remote, Source};
        let s = self.v.s;
        if img.src.trim().is_empty() {
            return Pic::Missing("No image".into());
        }
        let i = match s.image_source_in(self.note_path.or(s.active.as_deref()), img) {
            Source::File(path) => match s.images.file(&path) {
                Some(i) => i,
                None => return Pic::Loading,
            },
            Source::Url(url) => match s.images.remote(&url) {
                Remote::Ready(i) => i,
                Remote::Loading => return Pic::Loading,
                Remote::Failed(e) => return Pic::Missing(format!("Image not found · {url} ({e})")),
            },
            Source::Missing(src) => return Pic::Missing(format!("Image not found · {src}")),
        };
        if i.error().is_some() { Pic::Missing(format!("Image not found · {}", img.src)) } else { Pic::Ready(i) }
    }

    /// An image's pixels, or the placeholder card (BLK-70, BLK-72). `size` is a gallery's shown
    /// size; without one the image keeps its natural size, capped at the column.
    pub(super) fn picture(&self, img: &Img, size: Option<(f32, f32)>) -> El {
        let look = self.look;
        let alt = if img.alt.is_empty() { "Image".to_string() } else { img.alt.clone() };
        match self.pic(img) {
            Pic::Ready(i) => {
                let rad = if look.typeset { 1.5 } else { 4.0 };
                let mut pic = el().pixels(i.pixels()).radius(rad).clip_rounded(rad).role("img").label(alt.clone()).help(alt);
                match (size, self.v.s.images.size(&i)) {
                    (Some((w, h)), _) => pic = pic.size(w, h),
                    (None, Some([w, h])) => {
                        let w_shown = (w as f32).min(look.width);
                        pic = pic.size(w_shown, w_shown * h as f32 / w as f32);
                    }
                    _ => pic = pic.w_full(),
                }
                pic
            }
            Pic::Loading => self.placeholder(LOADING.into(), size),
            Pic::Missing(msg) => self.placeholder(msg, size),
        }
    }

    /// Unified image placeholder height shared by Preview and Edit (WYSIWYM) mode so missing
    /// or loading images never cause layout shifts when activating or leaving a block.
    pub(super) fn image_placeholder_h(b: f32) -> f32 {
        r(b * 3.4)
    }

    pub(in crate::ui) fn placeholder(&self, msg: String, size: Option<(f32, f32)>) -> El {
        let look = self.look;
        let b = look.b;
        let ts = r(b * 0.76);
        let card = row()
            .h(Self::image_placeholder_h(b))
            .max_w(look.width)
            .px(r(b * 1.2))
            .gap(r(b * 0.5))
            .center_y()
            .radius(4.0)
            .fill(look.c.card)
            .border(1.0, look.c.on_page(look.c.hairline))
            .child(icon(&icons::IMAGE, r(b * 1.05)).color(look.c.faint));
        let msg = text(msg).font(look.mono_at(ts, 1.3)).color(look.c.faint).min_w(0.0);
        match size {
            // A gallery cell: the message wraps inside the cell and never spills out of it.
            Some((w, h)) => card.size(w, h).px(r(b * 0.6)).items_start().pt(r(b * 0.6)).clip_rounded(4.0).child(msg.wrap_anywhere().grow(1.0)),
            None => card.child(msg.shrink().truncate()),
        }
    }

    /// Exact rendered height of a single [`Kind::Image`] block (picture or unified placeholder,
    /// plus optional alt caption) matching [`Self::image_at`].
    pub(super) fn image_block_height(&self, img: &Img) -> f32 {
        let look = self.look;
        let b = look.b;
        let pic_h = match self.pic(img) {
            Pic::Ready(i) => match self.v.s.images.size(&i) {
                Some([w, h]) if w > 0 => {
                    let w_shown = (w as f32).min(look.width);
                    w_shown * h as f32 / w as f32
                }
                _ => Self::image_placeholder_h(b),
            },
            Pic::Loading | Pic::Missing(_) => Self::image_placeholder_h(b),
        };
        let cap_h = if !img.alt.is_empty() {
            let size = r(b * 0.84);
            let style = look.prose(size, 1.5).italic();
            r(b * 0.6) + rune::text::measure(&img.alt, &[], style, Some(look.width)).1
        } else {
            0.0
        };
        pic_h + cap_h
    }

    /// Exact rendered height of a [`Kind::Gallery`] block matching [`Self::gallery`].
    pub(super) fn gallery_block_height(&self, items: &[GalleryItem]) -> f32 {
        let b = self.look.b;
        let css = b / 16.0;
        let cap = r(b * 16.0);
        let gap = r(b * 0.5);
        let mut row_w = 0.0f32;
        let mut row_h = 0.0f32;
        let mut total_h = 0.0f32;
        for it in items {
            let nat = self.natural(&it.img);
            let aspect = nat.map_or(0.75, |[w, h]| w / h);
            let (mut w, mut h) = if it.h > 0.0 {
                (it.h * css * aspect, it.h * css)
            } else if it.w > 0.0 {
                (it.w * css, it.w * css / aspect)
            } else {
                let h = nat.map_or(r(b * 10.0), |[_, h]| h.min(cap));
                (h * aspect, h)
            };
            if w > self.look.width {
                h *= self.look.width / w;
                w = self.look.width;
            }
            let (w, h) = (r(w), r(h));
            if row_w > 0.0 && row_w + gap + w > self.look.width {
                total_h += row_h + gap;
                row_w = w;
                row_h = h;
            } else {
                if row_w > 0.0 {
                    row_w += gap;
                }
                row_w += w;
                row_h = row_h.max(h);
            }
        }
        total_h + row_h
    }

    /// Companion image preview / placeholder rendered under the live `text_input` when an image,
    /// gallery, or image-bearing paragraph is active in WYSIWYM `Mode::Edit`.
    ///
    /// Reserves the exact remaining height (`target_h - input_h`) so switching cursor into or out
    /// of an image block causes zero vertical layout shift on subsequent blocks.
    pub(super) fn wysiwym_image_companion(&self, bl: &Block, input_h: f32) -> Option<(Option<El>, f32)> {
        let b = self.look.b;
        let gap = 6.0f32;
        match &bl.kind {
            Kind::Image { img, .. } => {
                let target_h = self.image_block_height(img);
                let rem = target_h - input_h - gap;
                let preview = if rem >= 12.0 {
                    let body = match self.pic(img) {
                        Pic::Ready(i) => {
                            let w_shown = self.v.s.images.size(&i).map_or(self.look.width, |[w, h]| {
                                let nat_w = (w as f32).min(self.look.width);
                                let nat_h = if w > 0 { nat_w * h as f32 / w as f32 } else { rem };
                                if nat_h > rem && nat_h > 0.0 {
                                    (nat_w * (rem / nat_h)).min(self.look.width)
                                } else {
                                    nat_w
                                }
                            });
                            el().key("wysiwym-img-preview")
                                .size(w_shown, rem)
                                .pixels_fit(i.pixels(), rune::SurfaceFit::Fit)
                                .radius(4.0)
                                .clip_rounded(4.0)
                        }
                        Pic::Loading => self.wysiwym_placeholder_strip(LOADING.to_string(), rem),
                        Pic::Missing(msg) => self.wysiwym_placeholder_strip(msg, rem),
                    };
                    Some(el().key("wysiwym-img-companion").w_full().h(rem).mt(gap).center().child(body))
                } else {
                    None
                };
                Some((preview, target_h))
            }
            Kind::Gallery { items } => {
                let target_h = self.gallery_block_height(items);
                let rem = target_h - input_h - gap;
                let preview = if rem >= 12.0 {
                    let mut strip = row().key("wysiwym-gallery-companion").w_full().h(rem).mt(gap).justify_center().center_y().gap(r(b * 0.5));
                    for (i, it) in items.iter().enumerate() {
                        let aspect = self.natural(&it.img).map_or(0.75, |[w, h]| w / h);
                        let tile_w = (rem * aspect).min((self.look.width / items.len().max(1) as f32) - r(b * 0.5)).max(16.0);
                        strip = strip.child(self.picture(&it.img, Some((r(tile_w), rem))).key(format!("wgal-{i}")));
                    }
                    Some(strip)
                } else {
                    None
                };
                Some((preview, target_h))
            }
            Kind::Paragraph { runs } if runs.iter().any(|r| r.img.is_some()) => {
                let imgs: Vec<&Img> = runs.iter().filter_map(|r| r.img.as_ref()).collect();
                let mut target_h = 0.0f32;
                let chunk_gap = r(b * 0.6);
                let has_prose = runs.iter().any(|r| r.img.is_none() && !r.t.trim().is_empty());
                if has_prose {
                    target_h += input_h;
                }
                for img in &imgs {
                    if target_h > 0.0 {
                        target_h += chunk_gap;
                    }
                    target_h += self.image_block_height(img);
                }
                let rem = target_h - input_h - gap;
                let preview = if rem >= 12.0 {
                    let first = imgs[0];
                    let body = match self.pic(first) {
                        Pic::Ready(i) => el()
                            .key("wysiwym-img-preview")
                            .w_full()
                            .h(rem)
                            .pixels_fit(i.pixels(), rune::SurfaceFit::Fit)
                            .radius(4.0)
                            .clip_rounded(4.0),
                        Pic::Loading => self.wysiwym_placeholder_strip(LOADING.to_string(), rem),
                        Pic::Missing(msg) => self.wysiwym_placeholder_strip(msg, rem),
                    };
                    Some(el().key("wysiwym-img-companion").w_full().h(rem).mt(gap).center().child(body))
                } else {
                    None
                };
                Some((preview, target_h))
            }
            _ => None,
        }
    }

    fn wysiwym_placeholder_strip(&self, msg: String, h: f32) -> El {
        let look = self.look;
        let b = look.b;
        let ts = r(b * 0.72).min((h - 4.0).max(9.0));
        let ic_sz = r(b * 0.95).min((h - 4.0).max(10.0));
        row()
            .key("wysiwym-img-placeholder")
            .h(h)
            .max_w(look.width)
            .px(r(b * 0.9))
            .gap(r(b * 0.45))
            .center_y()
            .radius(4.0)
            .fill(look.c.card)
            .border(1.0, look.c.on_page(look.c.hairline))
            .child(icon(&icons::IMAGE, ic_sz).color(look.c.faint))
            .child(text(msg).font(look.mono_at(ts, 1.2)).color(look.c.faint).min_w(0.0).shrink().truncate())
    }

    /// The placeholder's natural width with `msg`, as `placeholder` lays it out without a size.
    pub(in crate::ui) fn placeholder_w(&self, msg: &str) -> f32 {
        let b = self.look.b;
        (2.0 * r(b * 1.2) + r(b * 1.05) + r(b * 0.5) + rune::text::advance(msg, self.look.mono_at(r(b * 0.76), 1.3))).ceil()
    }

    /// The natural size of an image, from its file's header while it decodes.
    pub(in crate::ui) fn natural(&self, img: &Img) -> Option<[f32; 2]> {
        match self.pic(img) {
            Pic::Ready(i) => self.v.s.images.size(&i).map(|[w, h]| [w as f32, h as f32]),
            _ => None,
        }
    }

    /// A paragraph containing inline images (including tight list items where an image sits on an
    /// indented line without a blank line before it): splits around image runs into prose chunks
    /// and real clickable image/gallery blocks so images render instead of italic alt text.
    fn paragraph_with_images(&self, runs: &[Run], lines: std::ops::Range<usize>, pid: Option<usize>, tone: Tone) -> El {
        let is_sep = |r: &Run| r.img.is_none() && (r.soft || r.br || (r.link.is_none() && r.t.trim().is_empty()));
        let trim_runs = |seg: &[Run]| -> Vec<Run> {
            let mut s = 0;
            let mut e = seg.len();
            while s < e && is_sep(&seg[s]) {
                s += 1;
            }
            while e > s && is_sep(&seg[e - 1]) {
                e -= 1;
            }
            let mut out = seg[s..e].to_vec();
            if let Some(first) = out.first_mut()
                && first.img.is_none()
                && first.link.is_none()
            {
                let trimmed = first.t.trim_start().to_string();
                first.t = trimmed;
            }
            if let Some(last) = out.last_mut()
                && last.img.is_none()
                && last.link.is_none()
            {
                let trimmed = last.t.trim_end().to_string();
                last.t = trimmed;
            }
            out.retain(|r| r.img.is_some() || r.br || !r.t.is_empty());
            out
        };

        let mut stack = col().w_full().gap(r(self.look.b * 0.6));
        let mut i = 0usize;
        let mut img_group = 0usize;
        while i < runs.len() {
            if runs[i].img.is_some() {
                let mut imgs = Vec::new();
                while i < runs.len() {
                    if let Some(img) = &runs[i].img {
                        imgs.push(img.clone());
                        i += 1;
                    } else if is_sep(&runs[i]) {
                        let next_img = runs[i + 1..].iter().find(|r| !is_sep(r)).is_some_and(|r| r.img.is_some());
                        if next_img {
                            i += 1;
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                let el = if imgs.len() == 1 {
                    self.image_at(&imgs[0], lines.clone(), (img_group > 0).then_some(img_group))
                } else {
                    let items: Vec<GalleryItem> = imgs
                        .into_iter()
                        .map(|img| GalleryItem { img, title: String::new(), w: 0.0, h: 0.0 })
                        .collect();
                    self.gallery(&items, lines.clone())
                };
                img_group += 1;
                stack = stack.child(el);
            } else {
                let start = i;
                while i < runs.len() && runs[i].img.is_none() {
                    i += 1;
                }
                let seg = trim_runs(&runs[start..i]);
                if !seg.is_empty() {
                    let e = self
                        .rich_at(&seg, tone, pid)
                        .el(self.look.prose(tone.size, tone.lead), tone.color, self.sel())
                        .w_full();
                    stack = stack.child(e);
                }
            }
        }
        stack
    }

    /// An image block: the picture centred, its alt text as the caption (BLK-70, BLK-73).
    /// In Preview (`self.doc.is_some()`), clicking expands the image in the lightbox.
    fn image(&self, img: &Img, lines: std::ops::Range<usize>) -> El {
        self.image_at(img, lines, None)
    }

    fn image_at(&self, img: &Img, lines: std::ops::Range<usize>, suffix: Option<usize>) -> El {
        self.image_with_fig(img, lines, suffix, None)
    }

    fn image_with_fig(&self, img: &Img, lines: std::ops::Range<usize>, suffix: Option<usize>, fig_num: Option<usize>) -> El {
        let look = self.look;
        let b = look.b;
        let mut pic = self.picture(img, None).key("pic");
        if self.doc.is_some() {
            let img_c = img.clone();
            let tip = if img.alt.is_empty() { "Click to expand".to_string() } else { format!("{} · Click to expand", img.alt) };
            let key = match suffix {
                Some(n) => format!("page-img:{}-{n}", lines.start),
                None => format!("page-img:{}", lines.start),
            };
            let sc = self.v.scope();
            pic = el()
                .key(self.v.key(&key))
                .cursor(rune::Cursor::Pointer)
                .role("button")
                .label(tip.clone())
                .help(tip)
                .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc, |s| s.open_image_lightbox(vec![img_c.clone()], 0, lines.clone(), tx)))
                .child(pic);
        }
        let mut c = col().w_full().items_center().child(pic);
        if !img.alt.is_empty() && (!look.typeset || !crate::front_matter::is_filename_alt(&img.alt)) {
            let size = r(b * 0.85);
            if look.typeset {
                let smart = crate::front_matter::typeset_prose(&img.alt);
                let (full, span_styles) = if let Some(n) = fig_num {
                    let prefix = format!("Figure {n}. ");
                    let end = prefix.len();
                    (
                        format!("{prefix}{smart}"),
                        vec![
                            rune::text::SpanStyle::new(0, end)
                                .family(theme::LATIN_MODERN_CAPS)
                                .letter_spacing(size * 0.03)
                                .feature(*b"onum", 0)
                                .feature(*b"lnum", 1),
                        ],
                    )
                } else {
                    (smart, Vec::new())
                };
                let mut cap_el = text(full)
                    .key("caption")
                    .font(look.prose(size, 1.38))
                    .color(look.c.dim)
                    .wrap();
                if !span_styles.is_empty() {
                    cap_el = cap_el.span_styles(span_styles);
                }
                c = c.child(self.selectable_text(cap_el).w_full().align(rune::Align::Center).mt(r(b * 0.55)));
            } else {
                c = c.child(self.selectable_text(text(img.alt.clone()).key("caption").font(look.prose(size, 1.5).italic()).color(look.c.dim).wrap()).w_full().align(rune::Align::Center).mt(r(b * 0.6)));
            }
        }
        c
    }

    /// Images in centred, bottom-aligned rows (BLK-77, BLK-78). In Typeset mode, 2–4 unsized
    /// images form an equal-height LaTeX `\subfigure` row spanning the book measure with `(a)`,
    /// `(b)`, `(c)` subcaptions beneath each plate. In Preview each tile opens the lightbox with
    /// the full gallery so Prev/Next steps across the group.
    fn gallery(&self, items: &[GalleryItem], lines: std::ops::Range<usize>) -> El {
        let look = self.look;
        let b = look.b;
        let css = b / 16.0;
        let cap = r(b * 16.0);
        let all_imgs: Vec<Img> = items.iter().map(|it| it.img.clone()).collect();

        let wrap_tile = |pic: El, i: usize, tip: &str| -> El {
            if self.doc.is_some() {
                let imgs_c = all_imgs.clone();
                let lines_c = lines.clone();
                let full_tip = if tip.is_empty() { "Click to expand".to_string() } else { format!("{tip} · Click to expand") };
                let sc = self.v.scope();
                el()
                    .key(self.v.key(&format!("page-img:{}-{i}", lines.start)))
                    .cursor(rune::Cursor::Pointer)
                    .role("button")
                    .label(full_tip.clone())
                    .help(full_tip)
                    .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc, |s| s.open_image_lightbox(imgs_c.clone(), i, lines_c.clone(), tx)))
                    .child(pic)
            } else if !tip.is_empty() {
                pic.help(tip.to_string())
            } else {
                pic
            }
        };

        let subfigure_row = look.typeset
            && (2..=4).contains(&items.len())
            && items.iter().all(|it| it.w <= 0.0 && it.h <= 0.0);
        if subfigure_row {
            let gap = r(b * 0.75);
            let aspects: Vec<f32> = items.iter().map(|it| self.natural(&it.img).map_or(1.25, |[w, h]| (w / h.max(1.0)).clamp(0.45, 2.6))).collect();
            let sum_a: f32 = aspects.iter().sum();
            let avail_w = (look.width - gap * (items.len().saturating_sub(1) as f32)).max(60.0);
            let row_h = (avail_w / sum_a.max(0.5)).min(r(b * 13.5)).max(r(b * 5.0));
            let cap_sz = r(b * 0.80);
            let mut out = row().w_full().justify_center().items_start().gap(gap);
            for (i, (it, aspect)) in items.iter().zip(aspects).enumerate() {
                let w = r(row_h * aspect).min(avail_w);
                let h = r(row_h);
                let raw_cap = if !it.title.is_empty() { it.title.as_str() } else { it.img.alt.as_str() };
                let pic = wrap_tile(self.picture(&it.img, Some((w, h))).key(format!("img-{i}")), i, raw_cap);
                let mut cell = col().w(w).items_center().child(pic);
                if !crate::front_matter::is_filename_alt(raw_cap) {
                    let letter = (b'a' + (i as u8)) as char;
                    let smart = crate::front_matter::typeset_prose(raw_cap);
                    let label = format!("({letter}) {smart}");
                    let cap_el = self
                        .selectable_text(text(label).key(format!("subcap-{i}")).font(look.prose(cap_sz, 1.35)).color(look.c.dim).wrap())
                        .w_full()
                        .align(rune::Align::Center)
                        .mt(r(b * 0.4));
                    cell = cell.child(cap_el);
                }
                out = out.child(cell.key(format!("subfig-{i}")));
            }
            return out;
        }

        let mut out = row().w_full().flex_wrap().justify_center().items_end().gap(r(b * 0.5));
        for (i, it) in items.iter().enumerate() {
            let nat = self.natural(&it.img);
            let aspect = nat.map_or(0.75, |[w, h]| w / h);
            let (mut w, mut h) = if it.h > 0.0 {
                (it.h * css * aspect, it.h * css)
            } else if it.w > 0.0 {
                (it.w * css, it.w * css / aspect)
            } else {
                let h = nat.map_or(r(b * 10.0), |[_, h]| h.min(cap));
                (h * aspect, h)
            };
            if w > self.look.width {
                h *= self.look.width / w;
                w = self.look.width;
            }
            let tip = if it.title.is_empty() { &it.img.alt } else { &it.title };
            let pic = wrap_tile(self.picture(&it.img, Some((r(w), r(h)))).key(format!("img-{i}")), i, tip);
            out = out.child(pic);
        }
        out
    }

    /// The notes under a short hairline, numbered, with back-links (BLK-80 to BLK-84).
    /// In Typeset mode, uses LaTeX `\footnoterule` (`8 em` crisp ink rule) and lining serif numbers.
    fn footnotes(&self, items: &[Footnote]) -> El {
        let look = self.look;
        let c = &look.c;
        let b = look.b;
        let size = r(b * if look.typeset { 0.84 } else { 0.88 });
        let lead = if look.typeset { 1.38 } else { look.lead };
        let lh = line(size, lead);
        let ns = r(size * 0.92);
        let tone = Tone { color: if look.typeset { c.text } else { c.dim }, size, lead, contained: true, quote_depth: 0 };
        let rule_el = if look.typeset {
            el().key("rule").w_full().h(r(b * 0.7)).child(el().w(r(b * 8.0)).h(0.85).fill(c.strong.alpha(0.7)))
        } else {
            el().key("rule").w_full().h(r(b * 0.6)).child(el().w_frac(0.3).h(1.0).fill(c.hairline))
        };
        let mut out = col().w_full().gap(r(b * 0.45)).child(rule_el);
        for f in items {
            let mut blocks = f.blocks.clone();
            backlinks(&mut blocks, f);
            let cite = self.anchor_line(&format!("fnref-{}-1", f.number));
            let num_font = if look.typeset {
                TextStyle::new(ns, 400.0).family(look.family).lh(lh).features("'lnum' 1, 'tnum' 1")
            } else {
                TextStyle::new(ns, 400.0).family(look.mono).lh(lh).features("'tnum' 1")
            };
            let mut num = text(format!("{}.", f.number))
                .key("num")
                .font(num_font)
                .color(if look.typeset { c.dim } else { c.readable_link() })
                .w(r(b * 1.8));
            if let Some(l) = cite.filter(|_| f.refs > 0) {
                let sc = self.v.scope();
                num = num.cursor(rune::Cursor::Pointer).on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc, |s| s.jump(l, tx)));
            }
            out = out.child(row().key(format!("fn-{}", f.number)).w_full().items_start().child(num).child(self.stack(&blocks, tone, false).key("body").grow(1.0).min_w(0.0)));
        }
        out
    }

    /// Collision-free Tufte right-margin sidenotes rendered beside any block that cites `[^n]`
    /// footnotes when `Typeset` layout has sufficient right-margin room. Supports Onyx's `{-}`
    /// unnumbered `\marginnote` syntax and returns `(element, min_row_height)` so adjacent blocks'
    /// sidenotes never overlap vertically.
    fn typeset_sidenotes(&self, bl: &Block, x: f32, width: f32) -> Option<(El, f32)> {
        let doc = self.doc?;
        if matches!(bl.kind, Kind::Footnotes { .. }) || width < 120.0 {
            return None;
        }
        let mut refs = Vec::new();
        collect_footnote_refs(bl, &mut refs);
        if refs.is_empty() {
            return None;
        }
        let all_fns: Vec<&Footnote> = doc
            .blocks
            .iter()
            .filter_map(|b| match &b.kind {
                Kind::Footnotes { items } => Some(items.iter()),
                _ => None,
            })
            .flatten()
            .collect();
        let look = self.look;
        let c = &look.c;
        let b = look.b;
        let size = r(b * 0.78);
        let sn_lead = 1.38;
        let sup_sz = r(size * 0.80);
        let gap = r(b * 0.55);
        let num_w = r(b * 1.0);
        let tone = Tone { color: c.text, size, lead: sn_lead, contained: true, quote_depth: 0 };
        let body_w = (width - num_w).max(80.0);
        let side_look = Look { width: body_w, ..*look };
        let side_cx = Cx { look: &side_look, page_chrome: false, ..*self };
        let mut stack = col().key("typeset-sidenotes").w(width).gap(gap).pin(Some(x), Some(2.0), None, None);
        let mut total_h = 2.0f32;
        let mut count = 0usize;
        for num in refs {
            let Some(f) = all_fns.iter().find(|f| f.number == num) else { continue };
            let (blocks, is_marginnote) = strip_marginnote_marker(&f.blocks);
            let item_w = if is_marginnote { width } else { body_w };
            let item_h = side_cx.stack_h_in(&blocks, tone, item_w, true);
            if count > 0 {
                total_h += gap;
            }
            total_h += item_h;
            count += 1;
            let body = side_cx.stack(&blocks, tone, true).key("sn-body").grow(1.0).min_w(0.0);
            let item = if is_marginnote {
                row().key(format!("sidenote:{num}")).w_full().items_start().child(body)
            } else {
                let num_el = text(format!("{num}"))
                    .key("sn-num")
                    .font(look.prose(sup_sz, 1.15).features("'lnum' 1, 'tnum' 1"))
                    .color(c.dim)
                    .w(num_w)
                    .pt(1.0);
                row().key(format!("sidenote:{num}")).w_full().items_start().child(num_el).child(body)
            };
            stack = stack.child(item);
        }
        (count > 0).then_some((stack, total_h.ceil()))
    }
}

/// Precomputed document-level typographic roles for Typeset layout: optional centered byline
/// under H1, opening epigraph blockquote, opening small-caps lead-in paragraph (`\newthought`),
/// and sequential figure numbers for standalone captioned images.
#[derive(Default)]
struct TypesetPlan {
    byline_idx: Option<usize>,
    epigraph_idx: Option<usize>,
    opening_idx: Option<usize>,
    figure_nums: std::collections::HashMap<usize, usize>,
}

impl TypesetPlan {
    fn build(doc: &Doc) -> Self {
        let mut plan = Self::default();
        let blocks = &doc.blocks;
        // Find the first H1 (after optional FrontMatter).
        let h1_idx = blocks.iter().position(|b| matches!(b.kind, Kind::Heading { level: 1, .. }));
        if let Some(h1) = h1_idx {
            let mut cur = h1 + 1;
            if cur < blocks.len() && page::is_typeset_byline(&blocks[cur].kind) {
                plan.byline_idx = Some(cur);
                cur += 1;
            }
            if cur < blocks.len() && matches!(blocks[cur].kind, Kind::Quote { .. }) {
                plan.epigraph_idx = Some(cur);
                cur += 1;
            }
            // Opening paragraph (Tufte `\newthought` lead-in): first >= 15-word prose paragraph
            // within 3 blocks after H1/byline/epigraph.
            for (offset, bl) in blocks.iter().enumerate().skip(cur).take(3) {
                if let Kind::Paragraph { runs } = &bl.kind {
                    if !is_tag_line(runs) && !runs.iter().any(|r| r.img.is_some()) {
                        let wc: usize = runs.iter().map(|r| r.t.split_whitespace().count()).sum();
                        if wc >= 15 {
                            plan.opening_idx = Some(offset);
                            break;
                        }
                    }
                } else {
                    break;
                }
            }
        }
        let mut fig_n = 0usize;
        for (i, bl) in blocks.iter().enumerate() {
            if let Kind::Image { img, .. } = &bl.kind
                && !crate::front_matter::is_filename_alt(&img.alt)
            {
                fig_n += 1;
                plan.figure_nums.insert(i, fig_n);
            }
        }
        plan
    }
}

/// Strips Onyx's leading `{-}` unnumbered marginnote marker from a footnote's first paragraph.
fn strip_marginnote_marker(blocks: &[Block]) -> (Vec<Block>, bool) {
    let mut out = blocks.to_vec();
    if let Some(first) = out.first_mut()
        && let Kind::Paragraph { runs } = &mut first.kind
        && let Some(r0) = runs.first_mut()
    {
        let trimmed = r0.t.trim_start();
        if let Some(rest) = trimmed.strip_prefix("{-}") {
            r0.t = rest.trim_start().to_string();
            return (out, true);
        }
    }
    (out, false)
}

/// Collects footnote numbers cited inside `bl` in reading order (deduplicated).
fn collect_footnote_refs(bl: &Block, out: &mut Vec<usize>) {
    fn from_runs(runs: &[Run], out: &mut Vec<usize>) {
        for r in runs {
            if r.note
                && let Some(Link::Anchor(an)) = &r.link
                && let Some(num) = an.strip_prefix("fn-").and_then(|s| s.parse::<usize>().ok())
                && !out.contains(&num)
            {
                out.push(num);
            }
        }
    }
    match &bl.kind {
        Kind::Paragraph { runs } | Kind::Heading { runs, .. } => from_runs(runs, out),
        Kind::List(l) => {
            for it in &l.items {
                for b in &it.blocks {
                    collect_footnote_refs(b, out);
                }
            }
        }
        Kind::Quote { blocks } | Kind::Alert { blocks, .. } => {
            for b in blocks {
                collect_footnote_refs(b, out);
            }
        }
        Kind::Details { summary, blocks, .. } => {
            from_runs(summary, out);
            for b in blocks {
                collect_footnote_refs(b, out);
            }
        }
        Kind::Table(t) => {
            for h in &t.header {
                from_runs(h, out);
            }
            for rw in &t.rows {
                for cell in rw {
                    from_runs(cell, out);
                }
            }
        }
        _ => {}
    }
}

/// Vector preview schematic for the Preview layout picker (`Layer::Layouts`).
pub(in crate::ui) fn layout_schematic(p: &'static crate::theme::Pal, l: crate::front_matter::PreviewLayout) -> El {
    use rune::{LineCap, Shape};
    let [pw, ph] = super::layouts::THUMB;
    let key = (l, std::ptr::from_ref(p) as usize);
    rune::memo(format!("preview-layout-thumb:{}", l.word()), key, move || {
        let c = Roles::new(p);
        let mut s = Shape::new();
        match l {
            crate::front_matter::PreviewLayout::Default => {
                // Clean left-aligned markdown reading column with heading, body lines, and card.
                s = s.line([18.0, 14.0], [56.0, 14.0], 3.5, LineCap::Round, c.strong);
                for y in [23.0, 29.0, 35.0] {
                    let end = if y == 35.0 { 68.0 } else { 82.0 };
                    s = s.line([18.0, y], [end, y], 2.0, LineCap::Round, c.dim);
                }
                s = s.rounded_rect([18.0, 42.0, 64.0, 14.0], 3.0, c.card);
                s = s.line([24.0, 47.0], [60.0, 47.0], 1.8, LineCap::Round, c.faint);
                s = s.line([24.0, 52.0], [48.0, 52.0], 1.8, LineCap::Round, c.faint);
            }
            crate::front_matter::PreviewLayout::Typeset => {
                // Onyx book page: centered title + ornamental rule, shifted book prose column,
                // Tufte right-margin sidenotes, and booktabs horizontal rules.
                s = s.line([28.0, 11.0], [72.0, 11.0], 3.2, LineCap::Round, c.strong);
                s = s.line([40.0, 16.5], [60.0, 16.5], 1.0, LineCap::Round, c.hairline);
                for y in [23.0, 28.5, 34.0] {
                    let end = if y == 34.0 { 54.0 } else { 62.0 };
                    s = s.line([12.0, y], [end, y], 1.9, LineCap::Round, c.dim);
                }
                // Right-margin Tufte sidenote beside paragraph
                s = s.line([70.0, 23.0], [72.0, 23.0], 2.0, LineCap::Round, c.accent);
                s = s.line([75.0, 23.0], [88.0, 23.0], 1.4, LineCap::Round, c.faint);
                s = s.line([75.0, 27.5], [85.0, 27.5], 1.4, LineCap::Round, c.faint);
                // Booktabs table rules (top, mid, bottom)
                s = s.line([12.0, 43.0], [62.0, 43.0], 1.4, LineCap::Butt, c.strong);
                s = s.line([12.0, 48.0], [62.0, 48.0], 0.8, LineCap::Butt, c.hairline);
                s = s.line([12.0, 57.0], [62.0, 57.0], 1.4, LineCap::Butt, c.strong);
                // Second margin sidenote
                s = s.line([70.0, 45.0], [72.0, 45.0], 2.0, LineCap::Round, c.accent);
                s = s.line([75.0, 45.0], [88.0, 45.0], 1.4, LineCap::Round, c.faint);
            }
        }
        rune::canvas(s).size(pw, ph).inert()
    })
}

/// " ↩" links back to each citation, on the note's last paragraph, numbered when the note is
/// cited more than once (BLK-84).
fn backlinks(blocks: &mut Vec<Block>, f: &Footnote) {
    let links: Vec<Run> = (1..=f.refs)
        .map(|k| {
            let t = if f.refs > 1 { format!(" ↩{k}") } else { " ↩".to_string() };
            Run { t, link: Some(Link::Anchor(format!("fnref-{}-{k}", f.number))), ..Run::default() }
        })
        .collect();
    if links.is_empty() {
        return;
    }
    match blocks.last_mut().map(|b| &mut b.kind) {
        Some(Kind::Paragraph { runs }) => runs.extend(links),
        _ => blocks.push(Block { kind: Kind::Paragraph { runs: links }, lines: 0..0, key: (0, 0), pid: None }),
    }
}

/// A paragraph of nothing but `#tags`.
fn is_tag_line(runs: &[Run]) -> bool {
    runs.iter().any(|r| matches!(r.link, Some(Link::Tag(_)))) && runs.iter().all(|r| matches!(r.link, Some(Link::Tag(_))) || (r.link.is_none() && r.t.trim().is_empty()))
}

/// Tags drawn as canonical [`super::components::TagBadge`] chips (BLK-101, PAGE-76), or as
/// borderless Latin Modern small-caps keywords separated by middots in `Typeset` layout.
fn tag_line(cx: &Cx, runs: &[Run], tone: Tone) -> El {
    let lh = line(tone.size, tone.lead);
    let typeset = cx.look.typeset;
    let ts = r(tone.size * 0.78);
    let mut out = row()
        .w_full()
        .min_h(lh)
        .flex_wrap()
        .gap(if typeset { super::tokens::space::PX_4 } else { r(tone.size * 0.35) })
        .center_y();
    let mut shown = 0usize;
    for (i, run) in runs.iter().enumerate() {
        let Some(Link::Tag(tag)) = &run.link else { continue };
        if typeset && shown > 0 {
            out = out.child(
                text("\u{00b7}")
                    .font(TextStyle::new(ts, 400.0).family(theme::LATIN_MODERN).lh(line(ts, 1.35)))
                    .color(cx.look.c.faint),
            );
        }
        let tag = tag.clone();
        let mut badge = super::components::TagBadge::new(cx.v.p, run.t.clone())
            .key(format!("tag-{i}"))
            .aria_label(run.t.clone());
        if typeset {
            badge = badge.typeset(ts);
        }
        out = out.child(badge.on_press("link", move |s: &mut App, tx| s.search_tag(&tag, tx)));
        shown += 1;
    }
    out
}

/// In-place hover / `Space` bloom card for Preview footnote citations `[^1]` and `[[wikilink]]`s
/// (`P-PRV-05`). Reuses canonical `popup_frame` (`12 pt` padding, `max_w = 360 pt`), `TagBadge`,
/// `Button`, `IconButton`, and `tokens::motion::bloom_transition`.
pub fn bloom_card(v: V) -> Option<El> {
    use super::components::{
        BLOOM_MAX_W, BLOOM_PAD, Button, IconButton, IconButtonSize, TagBadge, TagTone, bloom_pos, popup_frame,
    };
    use super::tokens::{Zone, motion, radius, size, space};
    use crate::reader::BloomContent;

    if !super::reading(v.s) || v.s.layer().is_some() {
        return None;
    }
    let open = v.s.reader.bloom.open.as_ref()?;
    let content = v.s.bloom_content(&open.target)?;
    let look = look(v);
    let c = &look.c;
    let p = v.p;

    let is_footnote = matches!(content, BloomContent::Footnote { .. });
    let excerpt_size = r(look.b * 0.92).clamp(12.0, 16.0);
    let base_prose = look.prose(excerpt_size, 1.55);

    let (title_text, action_tip, excerpt_text, excerpt_style, excerpt_color, rule_color, badge_num, lead_icon) = match &content {
        BloomContent::Footnote { number, label, excerpt, .. } => {
            let title = if !label.is_empty() && *label != number.to_string() {
                format!("Footnote {number} · {label}")
            } else {
                format!("Footnote {number}")
            };
            let body = if excerpt.is_empty() { "Empty footnote".to_string() } else { excerpt.clone() };
            let st = if excerpt.is_empty() { base_prose.italic() } else { base_prose };
            let ink = if excerpt.is_empty() { c.readable_dim() } else { c.text };
            (title, format!("Jump to footnote {number}"), body, st, ink, mix(c.accent, c.bg, 0.35), Some(*number), None)
        }
        BloomContent::Wiki { title, heading, excerpt, .. } => {
            let full_title = match heading {
                Some(h) if !h.is_empty() => format!("{title} · #{h}"),
                _ => title.clone(),
            };
            let empty = excerpt.is_empty();
            let body = if empty {
                if heading.is_some() { "Empty section".to_string() } else { "Empty note".to_string() }
            } else {
                excerpt.clone()
            };
            let st = if empty { base_prose.italic() } else { base_prose };
            let ink = if empty { c.readable_dim() } else { c.text };
            (full_title, format!("Open {title}"), body, st, ink, mix(c.accent, c.bg, 0.35), None, Some(&icons::WIKI))
        }
        BloomContent::Locked { title, .. } => (
            title.clone(),
            format!("Open locked note {title}"),
            "Locked note".to_string(),
            base_prose.italic(),
            c.readable_dim(),
            c.hairline,
            None,
            Some(&icons::LOCK),
        ),
        BloomContent::Missing { title, .. } => (
            title.clone(),
            format!("Create note {title}"),
            "Note not created yet — click to create".to_string(),
            base_prose.italic(),
            c.readable_dim(),
            c.hairline,
            None,
            Some(&icons::FILE_PLUS),
        ),
    };

    // Measure natural card dimensions (clamped to max_w = 360 pt) so `bloom_pos` flips leftward
    // near the right viewport edge and upward near the bottom viewport edge cleanly.
    let head_w = 2.0 * BLOOM_PAD
        + rune::text::measure(&title_text, &[], super::styles::control(), None).0.ceil()
        + size::CONTROL_BAR
        + 48.0;
    let body_w = 2.0 * BLOOM_PAD
        + 2.0
        + space::PX_8
        + rune::text::measure(&excerpt_text, &[], excerpt_style, None).0.ceil();
    let card_w = head_w.max(body_w).clamp(220.0, BLOOM_MAX_W);
    let inner_text_w = (card_w - 2.0 * BLOOM_PAD - 2.0 - space::PX_8).max(80.0);
    let body_h = rune::text::measure(&excerpt_text, &[], excerpt_style, Some(inner_text_w))
        .1
        .max(excerpt_style.line_px());
    let card_h = (2.0 * BLOOM_PAD + size::CONTROL_BAR + space::PX_8 + body_h + 2.0).ceil();

    let place = bloom_pos(open.rect, card_w, card_h, v.vw, v.vh, is_footnote);

    let mut head = row().key("bloom-head").w_full().center_y().gap(space::GAP_TIGHT);
    if let Some(n) = badge_num {
        let badge = super::focus::stop(
            TagBadge::new(p, n.to_string())
                .key("bloom-badge")
                .tone(TagTone::Accent)
                .aria_label(action_tip.clone())
                .help(action_tip.clone())
                .on_press("button", |s: &mut App, tx| s.bloom_activate(tx)),
        );
        head = head.child(badge);
    }
    let mut title_btn = Button::ghost(p, "bloom-title", title_text)
        .sm()
        .truncate()
        .zone(Zone::Page)
        .aria_label(action_tip.clone())
        .help(action_tip.clone())
        .focus_stop();
    if let Some(ic) = lead_icon {
        let ic_color = if matches!(content, BloomContent::Wiki { .. }) { c.readable_link() } else { c.readable_dim() };
        title_btn = title_btn.leading(icon(ic, 13.0).color(ic_color));
    }
    let open_btn = IconButton::new(p, "bloom-open", &icons::EXTERNAL, action_tip)
        .size(IconButtonSize::Sm)
        .zone(Zone::Page)
        .tint(c.faint, c.text)
        .focus_stop()
        .on_press(|s: &mut App, tx| s.bloom_activate(tx));
    head = head
        .child(title_btn.on_press(|s: &mut App, tx| s.bloom_activate(tx)).shrink().min_w(0.0))
        .child(el().grow(1.0).min_w(0.0))
        .child(open_btn);

    let excerpt_body = row()
        .key("bloom-body")
        .w_full()
        .items_stretch()
        .gap(space::PX_8)
        .child(el().key("bloom-rule").w(2.0).radius(1.0).fill(rule_color))
        .child(
            text(excerpt_text)
                .key("bloom-excerpt")
                .font(excerpt_style)
                .color(excerpt_color)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );

    let card = popup_frame(el(), p)
        .key("bloom-card")
        .pin(Some(place.x), Some(place.y), None, None)
        .w(place.w)
        .max_w(BLOOM_MAX_W)
        .padding(BLOOM_PAD)
        .radius(radius::FIELD)
        .paint_order(45)
        .role("region")
        .label("Preview card")
        .transition(motion::bloom_transition(open.source, place.flipped_left, place.flipped_up))
        .on_hover_change(|s: &mut App, inside, tx| s.bloom_card_hover(inside, tx))
        .child(col().w_full().gap(space::PX_8).child(head).child(excerpt_body));

    Some(card)
}

/// Selection-anchored floating mini-bar for Preview reading (`P-ZEN-03`).
/// Reuses canonical `components::mini_bar` (`28 pt` tall, `Elevation::Toolbar`) and `24 × 24`
/// `mini_button`s with `12 pt` icons, anchored `6 pt` above selection start (flipping below
/// near the top edge).
pub fn selection_mini_bar(v: V) -> Option<El> {
    use super::components::{Control, mini_bar, mini_bar_w, mini_button, selection_bar_pos};
    use super::tokens::motion;

    match v.s.selection_bar_mode() {
        Some(crate::reader::SelBarMode::CanvasCard(cid)) => {
            let anchor = v.sel_bar?;
            let bar_w = mini_bar_w(2);
            let place = selection_bar_pos(anchor.first, anchor.last, bar_w, anchor.viewport)?;
            let p = v.p;
            let cid_lift = cid.clone();
            let lift_btn = mini_button(p, "sel-bar-lift", &icons::EXTERNAL, "Lift selection onto canvas", None)
                .control(move |s: &mut App, tx| {
                    let _ = s.canvas_lift_selection(&cid_lift, tx);
                });
            let copy_md = mini_button(p, "sel-bar-copy-md", &icons::COPY, "Copy Markdown", None)
                .control(|s: &mut App, tx| s.sel_copy_markdown(tx));
            return Some(
                super::focus::stop(mini_bar(p, "sel-minibar"))
                    .pin(Some(place.x), Some(place.y), None, None)
                    .paint_order(46)
                    .keeps_text_selection()
                    .on_press(|_: &mut App| {})
                    .label("Selection actions")
                    .transition(motion::modal_fade(motion::InputSource::Pointer))
                    .child(lift_btn)
                    .child(copy_md),
            );
        }
        Some(crate::reader::SelBarMode::Preview) => {}
        _ => return None,
    }
    let anchor = v.sel_bar?;
    let bar_w = mini_bar_w(4);
    let place = selection_bar_pos(anchor.first, anchor.last, bar_w, anchor.viewport)?;
    let p = v.p;
    let copy_md = mini_button(p, "sel-bar-copy-md", &icons::COPY, "Copy Markdown", None)
        .control(|s: &mut App, tx| s.sel_copy_markdown(tx));
    let copy_quote = mini_button(p, "sel-bar-copy-quote", &icons::QUOTE, "Copy quote", None)
        .control(|s: &mut App, tx| s.sel_copy_quote(tx));
    let highlight = mini_button(p, "sel-bar-highlight", &icons::HIGHLIGHTER, "Highlight", None)
        .control(|s: &mut App, tx| s.sel_highlight(tx));
    let new_task = mini_button(p, "sel-bar-task", &icons::TASK, "New task", None)
        .control(|s: &mut App, tx| s.sel_new_task(tx));
    Some(
        super::focus::stop(mini_bar(p, "sel-minibar"))
            .pin(Some(place.x), Some(place.y), None, None)
            .paint_order(46)
            .keeps_text_selection()
            .on_press(|_: &mut App| {})
            .label("Selection actions")
            .transition(motion::modal_fade(motion::InputSource::Pointer))
            .child(copy_md)
            .child(copy_quote)
            .child(highlight)
            .child(new_task),
    )
}

#[cfg(test)]
mod tests {
    use rune::{Color, Cx, El, Env, Runtime, Span, TextStyle, rich};

    #[test]
    fn footnote_superscript_stays_raised_beside_code_chip() {
        const RED: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
        const BG: Color = Color { r: 0.2, g: 0.2, b: 0.2, a: 1.0 };
        const EDGE: Color = Color { r: 0.4, g: 0.4, b: 0.4, a: 1.0 };
        let red_y = |el_fn: fn(&(), &mut Cx<()>) -> El| {
            let mut rt = Runtime::new((), el_fn, (300.0, 60.0), Env { system_dark: true, scale: 1.0 });
            rt.frame(0.0);
            rt.instances
                .iter()
                .find(|q| q.fill[0] > 0.8 && q.fill[1] < 0.2 && q.fill[2] < 0.2)
                .expect("footnote glyph quad")
                .rect[1]
        };
        let baseline_y = red_y(|_, _| {
            let s = "Press code for footnote1.";
            let i = s.find('1').unwrap();
            rich(s, vec![Span { size: Some(10.0), color: Some(RED), ..Span::new(i, i + 1) }])
                .font(TextStyle::new(14.0, 400.0).lh(20.0))
                .color(Color::WHITE)
        });
        let chip_sup_y = red_y(|_, _| {
            let s = "Press \u{a0}code\u{a0} for footnote1.";
            let (a, b, c, d, i) = (6, 8, 12, 14, s.find('1').unwrap());
            rich(
                s,
                vec![
                    Span { mono: true, size: Some(5.8), bg: Some(BG), bg_pad: 2.0, ..Span::new(a, b) },
                    Span { mono: true, size: Some(12.0), bg: Some(BG), bg_pad: 2.0, ..Span::new(b, c) },
                    Span { mono: true, size: Some(5.8), bg: Some(BG), bg_pad: 2.0, ..Span::new(c, d) },
                    Span { size: Some(10.0), color: Some(RED), ..Span::new(i, i + 1) },
                ],
            )
            .font(TextStyle::new(14.0, 400.0).lh(20.0))
            .color(Color::WHITE)
            .span_baseline_offset(i..i + 1, 6.0)
            .span_rings([(a, d, EDGE, 1.0)])
            .uncopied(a..b)
            .uncopied(c..d)
        });
        assert!(
            baseline_y - chip_sup_y >= 3.0,
            "footnote superscript next to inline code chip must sit raised above baseline (baseline_y={baseline_y}, sup_y={chip_sup_y})"
        );
    }

    #[test]
    fn front_matter_collapses_to_24pt_line_and_toggles_with_click_and_enter() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-prv-01-{}", std::process::id()));
        let md = "\
---
tags: [design, preview]
status: active
date: 2026-12-01
author: Alice
kanban-plugin: board
markmap:
  layout: down
empty:
---

# Lead Title

Body paragraph.
";
        let (mut rt, _) = crate::bench::open(&dir, md, crate::app::Mode::Preview);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.set_full_keyboard_access(true);
        let dt = 1.0 / 60.0;
        for _ in 0..12 {
            rt.frame(dt);
        }

        let els = rt.elements();
        let bar = els.iter().find(|e| e.key.as_deref() == Some("fm-bar")).expect("collapsed fm-bar");
        assert!((bar.rect[3] - 24.0).abs() <= 0.5, "collapsed bar should be 24 pt tall, got {}", bar.rect[3]);
        assert!(els.iter().any(|e| e.key.as_deref() == Some("fm-tag:design")), "design tag chip visible");
        assert!(els.iter().any(|e| e.key.as_deref() == Some("fm-tag:preview")), "preview tag chip visible");
        assert!(els.iter().any(|e| e.key.as_deref() == Some("fm-status")), "status pill visible");
        let date_el = els.iter().find(|e| e.key.as_deref() == Some("fm-date")).expect("mono date visible");
        assert_eq!(date_el.text.as_deref(), Some("2026-12-01"));
        let toggle = els.iter().find(|e| e.key.as_deref() == Some("fm-toggle")).expect("more toggle button");
        assert_eq!(toggle.expanded, Some(false));
        assert!(els.iter().all(|e| e.key.as_deref() != Some("fm-card")), "tonal grid hidden while collapsed");

        let h1_before = els
            .iter()
            .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("preview-sec:")))
            .expect("H1 section")
            .rect[1];
        assert!(h1_before > bar.rect[1] + bar.rect[3], "metadata line sits above H1");

        // Click `· 4 more` to unfold downward into the tonal property grid.
        let r = toggle.rect;
        rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        for _ in 0..24 {
            rt.frame(dt);
        }

        let els_open = rt.elements();
        let card = els_open.iter().find(|e| !e.exiting && e.key.as_deref() == Some("fm-card")).expect("unfolded fm-card");
        assert!(card.rect[3] > 80.0, "unfolded property grid has full height, got {}", card.rect[3]);
        let toggle_open = els_open.iter().find(|e| e.key.as_deref() == Some("fm-toggle")).expect("toggle still mounted");
        assert_eq!(toggle_open.expanded, Some(true));
        // Middot separator must sit outside the `fm-toggle` button, never inside its label.
        let toggle_texts: Vec<String> = els_open
            .iter()
            .filter(|e| {
                let r = e.rect;
                let tr = toggle_open.rect;
                e.text.is_some()
                    && r[0] >= tr[0] - 1.0
                    && r[0] + r[2] <= tr[0] + tr[2] + 1.0
                    && r[1] >= tr[1] - 1.0
                    && r[1] + r[3] <= tr[1] + tr[3] + 1.0
            })
            .filter_map(|e| e.text.clone())
            .collect();
        assert!(
            toggle_texts.iter().all(|t| !t.contains('\u{00b7}')),
            "fm-toggle label must not contain middot separator: {toggle_texts:?}"
        );
        let h1_after = els_open
            .iter()
            .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("preview-sec:")))
            .expect("H1 section after expand")
            .rect[1];
        assert!(h1_after > h1_before + 80.0, "H1 shifts downward cleanly when grid unfolds: {h1_before} -> {h1_after}");

        // PageMap records the expanded height so block_top(1) tracks H1 accurately.
        let mut h1_map_top = 0.0f32;
        rt.update_if(|s, _| {
            h1_map_top = s.reader.map.borrow().block_top(1).unwrap_or(0.0);
            false
        });
        assert!(h1_map_top > 120.0, "PageMap updated H1 block_top after expand: {h1_map_top}");

        // Focus `fm-toggle` and press Enter to collapse, keeping focus on `fm-toggle`.
        rt.update(|_, tx| tx.focus("fm-toggle", true));
        for _ in 0..4 {
            rt.frame(dt);
        }
        rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
        for _ in 0..24 {
            rt.frame(dt);
        }

        let els_closed = rt.elements();
        assert!(els_closed.iter().all(|e| e.exiting || e.key.as_deref() != Some("fm-card")), "fm-card collapsed on Enter");
        let toggle_closed = els_closed.iter().find(|e| e.key.as_deref() == Some("fm-toggle")).expect("fm-toggle after Enter");
        assert_eq!(toggle_closed.expanded, Some(false));
        assert!(toggle_closed.focused, "Enter collapse keeps focus on fm-toggle");

        // Pressing Enter again unfolds once more without losing focus.
        rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
        for _ in 0..24 {
            rt.frame(dt);
        }
        let els_reopen = rt.elements();
        let toggle_reopen = els_reopen.iter().find(|e| e.key.as_deref() == Some("fm-toggle")).expect("fm-toggle after second Enter");
        assert_eq!(toggle_reopen.expanded, Some(true));
        assert!(toggle_reopen.focused, "Enter expand keeps focus on fm-toggle");
        assert!(els_reopen.iter().any(|e| !e.exiting && e.key.as_deref() == Some("fm-card")), "fm-card unfolded on second Enter");

        // Esc returns focus cleanly to note-keys (`focus::stop("fm-toggle") == Some(Pane::Note)`).
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        for _ in 0..4 {
            rt.frame(dt);
        }
        let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        assert_eq!(focused.as_deref(), Some(crate::focus::NOTE), "Esc from fm-toggle returns focus to note");

        // Per-tab state: switching to another note with front matter starts collapsed, and
        // returning to the first tab preserves its expanded state.
        rt.update(|s, tx| s.show_mode(crate::app::Mode::Preview, tx));
        let second_md = "---\nkanban-plugin: board\n---\n\n# Board Note\n";
        let _ = std::fs::write(dir.join("notes").join("Second.md"), second_md);
        rt.update(|s, tx| {
            if let Some(v) = s.vault.as_mut() {
                v.put("Second.md".into(), second_md.into());
            }
            s.open_file("Second.md", None, tx);
            s.show_mode(crate::app::Mode::Preview, tx);
        });
        for _ in 0..24 {
            rt.frame(dt);
        }
        let els_b = rt.elements();
        let b_toggle = els_b
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("fm-toggle"))
            .expect("machine-only note shows toggle");
        assert_eq!(b_toggle.expanded, Some(false), "second tab starts collapsed");
        assert!(els_b.iter().all(|e| e.exiting || e.key.as_deref() != Some("fm-card")), "second tab hides card");

        rt.update(|s, tx| {
            s.open_file("note.md", None, tx);
            s.show_mode(crate::app::Mode::Preview, tx);
        });
        for _ in 0..24 {
            rt.frame(dt);
        }
        let els_a_back = rt.elements();
        let a_toggle = els_a_back
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("fm-toggle"))
            .expect("first tab toggle");
        assert_eq!(a_toggle.expanded, Some(true), "returning to first tab preserves expanded state");
    }

    #[test]
    fn footnote_and_wikilink_bloom_cards_hover_space_escape_flip_and_navigate() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-prv-05-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut filler = String::new();
        for i in 1..=35 {
            filler.push_str(&format!("Paragraph {i} fills reading room so jumping to the footnote scrolls the page.\n\n"));
        }
        let main_md = format!(
            "# Research Note\n\n\
             Read the claim[^1] and check [[Reference#Details]], [[Secret]], and [[Missing]].\n\n\
             {filler}\
             [^1]: Primary source citation explaining the exact measurement.\n"
        );
        let ref_md = "# Reference\n\nGeneral intro.\n\n## Details\n\nExact typography rules live in this section.\n";
        let secret_md = "%QUIRE-LOCKED-NOTE v1 pbkdf2-sha256 600000 AAAAAAAAAAAAAAAAAAAAAA==\n\nThis note is locked with a password. Open it in Quire to read it.\n\nU1VQRVIgU0VDUkVUIENPTlRFTlQ=\n";

        let (mut rt, _) = crate::bench::open(&dir, &main_md, crate::app::Mode::Preview);
        let notes_dir = dir.join("notes");
        std::fs::write(notes_dir.join("Reference.md"), ref_md).unwrap();
        std::fs::write(notes_dir.join("Secret.md"), secret_md).unwrap();
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.set_full_keyboard_access(true);
        rt.update(|s, tx| {
            s.open_vault(notes_dir.clone(), tx);
            s.open_file("note.md", None, tx);
            s.mode = crate::app::Mode::Preview;
        });

        let dt = 1.0 / 60.0;
        let step = |rt: &mut Runtime<crate::app::App>, frames: usize| {
            for _ in 0..frames {
                rt.frame(dt);
            }
        };
        step(&mut rt, 12);

        // 1. Hover footnote [^1]: < 120 ms does not open; >= 120 ms blooms with anchored badge & 2 pt rule.
        let (fx, fy) = rt.find("anchor:fn-1").expect("footnote citation link");
        rt.pointer_move(fx, fy);
        step(&mut rt, 4); // ~67 ms < 120 ms
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("bloom-card")),
            "bloom must stay closed before 120 ms dwell"
        );
        step(&mut rt, 6); // ~167 ms >= 120 ms
        let els = rt.elements();
        let card = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("bloom-card")).expect("footnote bloom-card");
        assert!(card.rect[2] <= 360.5, "bloom card respects max_w = 360 pt: {:?}", card.rect);
        let badge = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("bloom-badge")).expect("anchored footnote badge");
        assert!((badge.rect[0] - (card.rect[0] + 12.0)).abs() <= 1.5, "badge sits at top-left inside 12 pt padding");
        let rule = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("bloom-rule")).expect("2 pt quote rule");
        assert!((rule.rect[2] - 2.0).abs() <= 0.2, "left quote rule must be 2 pt wide, got {}", rule.rect[2]);
        let excerpt = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("bloom-excerpt")).expect("bloom excerpt");
        assert_eq!(excerpt.text.as_deref(), Some("Primary source citation explaining the exact measurement."));

        // 2. Exit grace: moving off card keeps it open for 160 ms, then closes after 160 ms.
        rt.pointer_move(20.0, 20.0);
        step(&mut rt, 5); // ~83 ms < 160 ms
        assert!(
            rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("bloom-card")),
            "bloom stays open during 160 ms exit grace"
        );
        step(&mut rt, 12); // > 160 ms + settle
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("bloom-card")),
            "bloom closes after 160 ms exit grace"
        );

        // 3. Re-hover footnote and click external arrow to jump to footnote definition at bottom.
        rt.pointer_move(fx, fy);
        step(&mut rt, 10);
        let open_btn = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("bloom-open"))
            .expect("bloom external arrow");
        let r = open_btn.rect;
        rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        step(&mut rt, 24);
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("bloom-card")),
            "clicking external arrow closes bloom card"
        );
        let mut scroll_y = 0.0f32;
        rt.update_if(|s, _| {
            scroll_y = s.reader.scroll.get()[0];
            false
        });
        assert!(scroll_y > 100.0, "clicking footnote bloom external arrow jumps down to footnotes (scroll_y={scroll_y})");

        // Scroll back to top and test Space focus bloom + Esc preserving link focus on [[Reference#Details]].
        rt.update(|s, tx| s.scroll_top(tx));
        step(&mut rt, 24);
        let mut focused_wiki = false;
        for _ in 0..30 {
            rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods::default() });
            step(&mut rt, 2);
            let mut cur = None;
            rt.update_if(|_, tx| {
                cur = tx.focused().map(str::to_string);
                false
            });
            if cur.as_deref() == Some("wiki:Reference#Details") {
                focused_wiki = true;
                break;
            }
        }
        assert!(focused_wiki, "Tab in Preview must reach focused wikilink [[Reference#Details]]");

        // Press Space: instant bloom with #Details section excerpt, focus stays on link.
        rt.key(rune::KeyEvent { key: rune::Key::Text(" ".into()), mods: rune::Mods::default() });
        step(&mut rt, 2);
        let els_wiki = rt.elements();
        let wiki_excerpt = els_wiki
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("bloom-excerpt"))
            .expect("Space opens wikilink bloom immediately");
        assert_eq!(wiki_excerpt.text.as_deref(), Some("Exact typography rules live in this section."));

        // Press Esc: closes bloom instantaneously WITHOUT losing focus on the wikilink.
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        step(&mut rt, 2);
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("bloom-card")),
            "Esc closes Space bloom immediately"
        );
        let mut focused_after_esc = None;
        rt.update_if(|_, tx| {
            focused_after_esc = tx.focused().map(str::to_string);
            false
        });
        assert_eq!(
            focused_after_esc.as_deref(),
            Some("wiki:Reference#Details"),
            "Esc must close bloom without losing focus on the wikilink"
        );

        // 4. Locked target note [[Secret]] shows quiet "Locked note" and NEVER exposes plaintext.
        let (sx, sy) = rt.find("wiki:Secret").expect("locked wikilink");
        rt.pointer_move(sx, sy);
        step(&mut rt, 10);
        let secret_excerpt = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("bloom-excerpt"))
            .expect("locked note bloom");
        assert_eq!(secret_excerpt.text.as_deref(), Some("Locked note"));
        assert!(!secret_excerpt.text.as_deref().unwrap_or("").contains("SUPER SECRET"));

        // 5. Missing wikilink [[Missing]] shows creation placeholder.
        let (mx, my) = rt.find("wiki:Missing").expect("missing wikilink");
        rt.pointer_move(mx, my);
        step(&mut rt, 10);
        let missing_excerpt = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("bloom-excerpt"))
            .expect("missing note bloom");
        assert_eq!(missing_excerpt.text.as_deref(), Some("Note not created yet — click to create"));

        // 6. Clicking wikilink bloom title opens [[Reference#Details]].
        rt.pointer_move(20.0, 20.0);
        step(&mut rt, 14);
        let (rx, ry) = rt.find("wiki:Reference#Details").expect("reference wikilink");
        rt.pointer_move(rx, ry);
        step(&mut rt, 10);
        let title_btn = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("bloom-title"))
            .expect("bloom-title button");
        let tr = title_btn.rect;
        rt.pointer_move(tr[0] + tr[2] / 2.0, tr[1] + tr[3] / 2.0);
        rt.pointer_down(tr[0] + tr[2] / 2.0, tr[1] + tr[3] / 2.0);
        rt.pointer_up(tr[0] + tr[2] / 2.0, tr[1] + tr[3] / 2.0);
        step(&mut rt, 12);
        assert_eq!(rt.state.active.as_deref(), Some("Reference.md"), "clicking bloom title opens linked note");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn selection_anchored_minibar_preview_and_zen_source_p_zen_03() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-zen-03-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let initial_md = "# Focus Heading\n\nAlpha beta **quick brown** fox jumps over the lazy dog.\n";
        let (mut rt, _) = crate::bench::open(&dir, initial_md, crate::app::Mode::Preview);
        let clip = rune::clipboard::memory();
        rt.use_clipboard(&clip);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((1280.0, 800.0), 1.0);
        let dt = 1.0 / 60.0;
        let step = |rt: &mut Runtime<crate::app::App>, frames: usize| {
            for _ in 0..frames {
                rt.frame(dt);
            }
        };
        step(&mut rt, 12);

        let click_key = |rt: &mut Runtime<crate::app::App>, key: &str| {
            let el = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing element {key}"));
            let r = el.rect;
            let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            rt.pointer_move(cx, cy);
            rt.pointer_down(cx, cy);
            rt.pointer_up(cx, cy);
        };

        // Find the selectable paragraph element in Preview.
        let para_el = rt
            .elements()
            .into_iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.contains("quick brown")))
            .expect("preview paragraph");
        let para_path = para_el.path.clone();
        let para_rect = para_el.rect;

        // 1. Selection < 3 chars must NOT trigger the mini-bar.
        rt.update(|_, tx| tx.select_text(para_path.clone(), 0..2));
        step(&mut rt, 6);
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")),
            "selection < 3 chars must not open sel-minibar"
        );

        // 2. Selection >= 3 chars ("quick brown") opens 28 pt mini-bar 6 pt above selection start.
        let qb_start = para_el.text.as_deref().unwrap().find("quick brown").unwrap();
        let qb_end = qb_start + "quick brown".len();
        rt.update(|_, tx| tx.select_text(para_path.clone(), qb_start..qb_end));
        step(&mut rt, 8);
        let els = rt.elements();
        let bar = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("sel-minibar")).expect("Preview sel-minibar");
        assert!((bar.rect[3] - 28.0).abs() < 0.5, "mini-bar must be 28 pt tall: {:?}", bar.rect);
        for k in ["sel-bar-copy-md", "sel-bar-copy-quote", "sel-bar-highlight", "sel-bar-task"] {
            let b = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(k)).unwrap_or_else(|| panic!("missing {k}"));
            assert!((b.rect[2] - 24.0).abs() < 0.5 && (b.rect[3] - 24.0).abs() < 0.5, "{k} must be 24x24: {:?}", b.rect);
        }
        // Positioned 6 pt above selection start (paragraph is below heading, plenty of room above).
        assert!(
            bar.rect[1] + bar.rect[3] <= para_rect[1] - 5.5 && bar.rect[1] + bar.rect[3] >= para_rect[1] - 7.5,
            "mini-bar sits 6 pt above selection start: bar={:?}, para={:?}",
            bar.rect,
            para_rect
        );

        // 3. Copy Markdown copies `**quick brown**`!
        click_key(&mut rt, "sel-bar-copy-md");
        step(&mut rt, 6);
        assert_eq!(clip.text().as_deref().map(String::as_str), Some("**quick brown**"), "Copy Markdown preserves **bold**");
        assert!(rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")), "Copy dismisses mini-bar");

        // 4. Copy quote prefixes with `> `!
        rt.update(|_, tx| tx.select_text(para_path.clone(), qb_start..qb_end));
        step(&mut rt, 8);
        click_key(&mut rt, "sel-bar-copy-quote");
        step(&mut rt, 6);
        assert_eq!(clip.text().as_deref().map(String::as_str), Some("> **quick brown**"), "Copy quote prefixes with > ");

        // 5. Highlight == wraps matched text in ==...== as ONE undo step!
        rt.update(|_, tx| tx.select_text(para_path.clone(), qb_start..qb_end));
        step(&mut rt, 8);
        click_key(&mut rt, "sel-bar-highlight");
        step(&mut rt, 6);
        assert!(rt.state.active_text().contains("==**quick brown**=="), "Highlight wraps selection: {}", rt.state.active_text());
        rt.update(|s, tx| s.reader_undo(false, tx));
        step(&mut rt, 4);
        assert_eq!(rt.state.active_text(), initial_md, "Highlight == undoes cleanly in one step");

        // 6. New task appends `- [ ] <selected text>` cleanly as ONE undo step!
        let para_path2 = rt
            .elements()
            .into_iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.contains("quick brown")))
            .expect("paragraph after undo")
            .path;
        rt.update(|_, tx| tx.select_text(para_path2.clone(), qb_start..qb_end));
        step(&mut rt, 8);
        click_key(&mut rt, "sel-bar-task");
        step(&mut rt, 6);
        assert_eq!(
            rt.state.active_text(),
            "# Focus Heading\n\nAlpha beta **quick brown** fox jumps over the lazy dog.\n\n- [ ] quick brown\n",
            "New task appends clean task line"
        );
        rt.update(|s, tx| s.reader_undo(false, tx));
        step(&mut rt, 4);
        assert_eq!(rt.state.active_text(), initial_md, "New task undoes cleanly in one step");

        // 7. Automatically hides when modal layer or Zen edge panel is open, and dismisses on Esc or typing.
        let para_path3 = rt
            .elements()
            .into_iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.contains("quick brown")))
            .expect("paragraph")
            .path;
        rt.update(|_, tx| tx.select_text(para_path3.clone(), qb_start..qb_end));
        step(&mut rt, 8);
        assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("sel-minibar")));
        rt.update(|s, tx| s.open_palette(crate::app::PalMode::Commands, tx));
        step(&mut rt, 4);
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")),
            "modal layer hides sel-minibar"
        );
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        step(&mut rt, 6);
        // Typing in Preview dismisses sel-minibar.
        rt.update(|_, tx| tx.select_text(para_path3.clone(), qb_start..qb_end));
        step(&mut rt, 8);
        assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("sel-minibar")));
        rt.key(rune::KeyEvent { key: rune::Key::Text("j".into()), mods: rune::Mods::default() });
        step(&mut rt, 4);
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")),
            "typing in Preview dismisses sel-minibar"
        );

        // 8. Source outside Zen does NOT show sel-minibar; Source IN Zen DOES show Bold/Italic/Code/Link.
        rt.update(|s, tx| {
            s.mode = crate::app::Mode::Source;
            s.focus = false;
            s.focus_editor(tx);
            let e = s.cur_edit();
            let pos = e.text.find("jumps").unwrap();
            e.set_selection(pos, pos + 5);
        });
        step(&mut rt, 8);
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")),
            "Source outside Zen must not show sel-minibar"
        );

        // Enter Zen Source: sel-minibar appears with [Bold] [Italic] [Code] [Link].
        rt.update(|s, tx| {
            s.focus = true;
            s.focus_editor(tx);
        });
        step(&mut rt, 8);
        let zels = rt.elements();
        let zbar = zels.iter().find(|e| !e.exiting && e.key.as_deref() == Some("sel-minibar")).expect("Zen Source sel-minibar");
        assert!((zbar.rect[3] - 28.0).abs() < 0.5);
        for k in ["sel-bar-bold", "sel-bar-italic", "sel-bar-code", "sel-bar-link"] {
            assert!(zels.iter().any(|e| !e.exiting && e.key.as_deref() == Some(k)), "missing {k}");
        }

        // Opening Zen edge panel automatically hides sel-minibar; closing brings it back.
        rt.update(|s, _| {
            s.zen_hover.open = Some(crate::app::ZenEdge::Left);
        });
        step(&mut rt, 6);
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")),
            "open Zen edge panel hides sel-minibar"
        );
        rt.update(|s, _| {
            s.zen_hover.open = None;
        });
        step(&mut rt, 6);
        assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("sel-minibar")));

        // Clicking Bold wraps `jumps` in `**jumps**`, Italic makes `***jumps***`, Code wraps in backticks, Link wraps in `[...]()`.
        click_key(&mut rt, "sel-bar-bold");
        step(&mut rt, 6);
        assert!(rt.state.active_text().contains("**jumps**"), "Bold applied: {}", rt.state.active_text());
        click_key(&mut rt, "sel-bar-italic");
        step(&mut rt, 6);
        assert!(rt.state.active_text().contains("***jumps***"), "Italic applied: {}", rt.state.active_text());
        click_key(&mut rt, "sel-bar-code");
        step(&mut rt, 6);
        assert!(rt.state.active_text().contains("***`jumps`***"), "Code applied: {}", rt.state.active_text());
        click_key(&mut rt, "sel-bar-link");
        step(&mut rt, 6);
        assert!(rt.state.active_text().contains("[jumps]()"), "Link applied: {}", rt.state.active_text());
        // Link collapses selection to caret inside (), hiding sel-minibar!
        assert!(rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")));

        // 9. Esc dismisses Zen Source sel-minibar first (staying in Zen Source); next Esc exits to Preview.
        rt.update(|s, tx| {
            s.focus_editor(tx);
            let e = s.cur_edit();
            let pos = e.text.find("Alpha").unwrap();
            e.set_selection(pos, pos + 5);
        });
        step(&mut rt, 8);
        assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("sel-minibar")));
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        step(&mut rt, 4);
        assert_eq!(rt.state.mode, crate::app::Mode::Source, "first Esc dismisses sel-minibar and stays in Zen Source");
        assert!(rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")));
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        step(&mut rt, 4);
        assert_eq!(rt.state.mode, crate::app::Mode::Preview, "second Esc exits Source into Preview");

        // 10. Selecting >= 3 chars inside Find input NEVER triggers sel-minibar!
        rt.update(|s, tx| {
            s.show_mode(crate::app::Mode::Source, tx);
            s.focus = true;
        });
        step(&mut rt, 4);
        rt.key(rune::KeyEvent {
            key: rune::Key::Command('f'),
            mods: rune::Mods { ctrl: true, cmd: true, ..Default::default() },
        });
        step(&mut rt, 4);
        rt.update(|s, _| {
            s.reader.find.q.replace_text("Alpha");
            s.reader.find.q.set_selection(0, 5);
        });
        step(&mut rt, 6);
        let mut focused_now = None;
        rt.update_if(|_, tx| {
            focused_now = tx.focused().map(str::to_string);
            false
        });
        assert_eq!(focused_now.as_deref(), Some("find-input"), "Ctrl+F focuses find-input");
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")),
            "Find input selection must never trigger sel-minibar (focused={focused_now:?}, mode={:?}, sel_bar={:?})",
            rt.state.selection_bar_mode(),
            rt.state.reader.sel_bar,
        );

        // 11. Selecting near top edge flips sel-minibar below selection start.
        rt.update(|s, tx| {
            s.close_find(tx);
            s.focus = true;
            s.mode = crate::app::Mode::Source;
            s.focus_editor(tx);
            let e = s.cur_edit();
            e.set_selection(2, 7); // "Focus" on the very first line at top of viewport
        });
        step(&mut rt, 8);
        let top_els = rt.elements();
        let top_bar = top_els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("sel-minibar")).expect("top-edge sel-minibar");
        let scroll_r = top_els.iter().find(|e| e.key.as_deref() == Some("doc-scroll")).unwrap().rect;
        assert!(
            top_bar.rect[1] >= scroll_r[1] + 5.5,
            "top-edge sel-minibar stays clear of titlebar/top edge: bar={:?}, scroll={:?}",
            top_bar.rect,
            scroll_r
        );

        // 12. Click outside dismisses Zen Source sel-minibar.
        rt.pointer_move(20.0, 200.0);
        rt.pointer_down(20.0, 200.0);
        rt.pointer_up(20.0, 200.0);
        step(&mut rt, 6);
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("sel-minibar")),
            "clicking outside dismisses Zen Source sel-minibar"
        );

        // 13. Preview mutating actions (Highlight ==, New task) are strictly guarded on locked notes.
        let locked_md = "%QUIRE-LOCKED-NOTE v1 pbkdf2-sha256 600000 AAAAAAAAAAAAAAAAAAAAAA==\n\nThis note is locked with a password. Open it in Quire to read it.\n\nU1VQRVIgU0VDUkVUIENPTlRFTlQ=\n";
        let _ = std::fs::write(dir.join("notes").join("Locked.md"), locked_md);
        rt.update(|s, tx| {
            if let Some(v) = s.vault.as_mut() {
                v.put("Locked.md".into(), locked_md.into());
            }
            s.open_file("Locked.md", None, tx);
            s.mode = crate::app::Mode::Preview;
            s.sel_highlight(tx);
            s.sel_new_task(tx);
        });
        assert_eq!(rt.state.files().get("Locked.md").map(String::as_str), Some(locked_md), "locked note untouched by Highlight/New task");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn p_md_06_details_toggle_and_inline_highlight_contrast_across_themes() {
        use crate::roles::Roles;
        use crate::theme::{THEMES, contrast, theme_pal};

        // 1. Highlight wash and <kbd> keycap inks meet WCAG AA (>= 4.5:1) on every built-in theme.
        for t in THEMES {
            let p = theme_pal(t.id, t.dark);
            let c = Roles::new(p);
            let wash = c.accent.alpha(if p.dark { 0.28 } else { 0.22 });
            let mark_surf = c.on_page(wash);
            let mark_ink = Roles::readable_on(c.text, mark_surf, 4.8);
            assert!(
                contrast(mark_ink, mark_surf) >= 4.5,
                "{}: highlight ink contrast {:.2}:1 < 4.5",
                t.id,
                contrast(mark_ink, mark_surf)
            );
            let kbd_bg = c.on_page(c.raised);
            let kbd_ink = Roles::readable_on(c.strong, kbd_bg, 4.8);
            let kbd_edge = Roles::readable_on(c.on_page(c.hairline), c.bg, 3.0);
            assert!(contrast(kbd_ink, kbd_bg) >= 4.5, "{}: kbd ink contrast < 4.5", t.id);
            assert!(contrast(kbd_edge, c.bg) >= 3.0, "{}: kbd border contrast < 3.0", t.id);
        }

        // 2. Headless Preview: ==highlight==, <mark>, ~sub~, ^sup^, <kbd>, and <details> toggle.
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-pmd06-preview-{}", std::process::id()));
        let md = "\
# Syntax Showcase

Read ==highlighted== and <mark>marked</mark> with H~2~O, mc^2^, and <kbd>Ctrl</kbd>+<kbd>K</kbd>.

<details>
<summary>More details</summary>

Hidden body paragraph.

</details>

Trailing paragraph.
";
        let (mut rt, _) = crate::bench::open(&dir, md, crate::app::Mode::Preview);
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s, t, tx| s.poll(t, tx));
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.set_full_keyboard_access(true);
        let dt = 1.0 / 60.0;
        for _ in 0..12 {
            rt.frame(dt);
        }

        let els = rt.elements();
        let para_txt = els
            .iter()
            .filter_map(|e| e.text.as_deref())
            .find(|t| t.contains("highlighted"))
            .expect("inline syntax paragraph rendered");
        assert!(!para_txt.contains("=="), "raw == marks must not appear: {para_txt:?}");
        assert!(!para_txt.contains("<mark>"), "raw <mark> must not appear: {para_txt:?}");
        assert!(!para_txt.contains("<kbd>"), "raw <kbd> must not appear: {para_txt:?}");
        assert!(para_txt.contains("H2O") && para_txt.contains("mc2"), "sub/sup plain text rendered: {para_txt:?}");

        let toggle = els.iter().find(|e| e.key.as_deref() == Some("details-toggle:4")).expect("details disclosure toggle");
        assert_eq!(toggle.expanded, Some(false), "details starts collapsed");
        assert!(els.iter().all(|e| e.key.as_deref() != Some("details-body:4")), "details body hidden while collapsed");

        // Focus disclosure button and press Enter to expand.
        rt.update(|_, tx| tx.focus("details-toggle:4", true));
        for _ in 0..4 {
            rt.frame(dt);
        }
        rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
        for _ in 0..24 {
            rt.frame(dt);
        }
        let els_open = rt.elements();
        let toggle_open = els_open.iter().find(|e| e.key.as_deref() == Some("details-toggle:4")).expect("details toggle open");
        assert_eq!(toggle_open.expanded, Some(true), "Enter opens details");
        assert!(toggle_open.focused, "Enter preserves focus on disclosure button");
        let body = els_open.iter().find(|e| !e.exiting && e.key.as_deref() == Some("details-body:4")).expect("details body mounted");
        assert!(body.rect[3] > 20.0, "details body has non-zero height: {:?}", body.rect);

        // Esc returns focus cleanly to note-keys.
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        for _ in 0..4 {
            rt.frame(dt);
        }
        let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        assert_eq!(focused.as_deref(), Some(crate::focus::NOTE), "Esc returns focus from details-toggle to note");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
