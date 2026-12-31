//! Code blocks (BLK-43 to BLK-50) and diff blocks (BLK-53 to BLK-58).

use rune::{El, Span, TextStyle, col, el, icon, row, text};

use super::{Cx, EditFrame, EditLines};
use crate::blocks::{DiffKind, DiffLine};
use crate::page::{line, r};
use crate::reader::CODE_COLLAPSE_LINES;
use crate::ui::icons;

/// Tabs to spaces at stops of 4 characters (BLK-49).
pub(in crate::ui) fn expand_tabs(s: &str) -> String {
    if !s.contains('\t') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    let mut col = 0;
    for ch in s.chars() {
        match ch {
            '\t' => {
                let n = 4 - col % 4;
                out.extend(std::iter::repeat_n(' ', n));
                col += n;
            }
            '\n' => {
                out.push(ch);
                col = 0;
            }
            _ => {
                out.push(ch);
                col += 1;
            }
        }
    }
    out
}

/// Scaled font size for the Copy chip (12 pt at default 14 pt body -> 24 pt chip height),
/// scaling proportionally with preview body size `b / 14.0`, clamped for extreme zoom levels.
pub(in crate::ui) fn chip_size(b: f32) -> f32 {
    r((12.0 * (b / 14.0)).clamp(10.0, 20.0))
}

/// Scaled font size for code/diff metadata labels (language badge, diff counts), proportional
/// to preview body size `b / 14.0` (11 pt at default 14 pt body), clamped to >= 10 pt so thin
/// zoomed-out mono glyphs stay crisp and readable (`CONTRAST4`).
pub(in crate::ui) fn badge_size(b: f32) -> f32 {
    r((11.0 * (b / 14.0)).clamp(10.0, 18.0))
}

/// Top inset for the badge / floating bar and top padding for the code body (BLK-44, BLK-51).
/// Keeps at least 4 pt of vertical clearance between the floating mini-bar and line 1 at every zoom.
pub(in crate::ui) fn top_clearance(b: f32) -> (f32, f32) {
    let bar_h = crate::ui::components::MINI_BAR_H;
    let top = 4f32.max(r(b * 0.3));
    let pad_top = r(b * 1.25).max(top + bar_h + 4.0);
    (top, pad_top)
}

/// The language badge: lower case, mono scaled with preview body size at medium-bold weight
/// so 10 pt zoomed-out 1× glyphs stay crisp and match diff count legibility on the code panel
/// across every theme (BLK-50, `RASTERCR`).
pub(in crate::ui) fn badge(cx: &Cx, lang: &str) -> El {
    let b = cx.look.b;
    let sz = badge_size(b);
    let lh = r(chip_size(b) * 2.0);
    let mut style = TextStyle::new(sz, 600.0).family(cx.look.mono).lh(lh).tracking(0.4);
    if cx.look.mono == crate::ui::styles::ui_mono_family() {
        style = style.features(crate::ui::styles::MONO_FEATURES);
    }
    text(lang.to_lowercase()).key("badge").font(style).color(cx.look.c.readable_dim())
}

/// Inline-code-matched monospace style (same family, regular weight, and `round(B × 0.86)` size)
/// for regular code block language designators and diff `+N −M` counts.
fn header_label_style(cx: &Cx) -> TextStyle {
    cx.look.mono_at(r(cx.look.b * 0.86), 1.3)
}

/// Compact inline language label for regular ruled code blocks: lowercase monospace matching
/// inline code's family, regular weight, and size.
fn header_badge(cx: &Cx, lang: &str) -> El {
    text(lang.to_lowercase()).key("badge").font(header_label_style(cx)).color(cx.look.c.readable_dim())
}

/// Syntax colours for `src` in `lang` (PAGE-49 to PAGE-53).
pub(in crate::ui) fn highlight(cx: &Cx, lang: &str, src: &str) -> Vec<Span> {
    let c = &cx.look.c;
    crate::highlight::highlight(lang, src)
        .iter()
        .map(|(range, st)| {
            let ink = c.code(*st);
            Span {
                color: Some(ink.color),
                italic: ink.italic,
                weight: ink.bold.then_some(700.0),
                underline: ink.underline.then_some(ink.color),
                ..Span::new(range.start, range.end)
            }
        })
        .collect()
}

/// The block at line `at` was copied a moment ago (BLK-51).
pub(in crate::ui) fn copied(cx: &Cx, at: usize) -> bool {
    cx.v.reader().copied.is_some_and(|(l, _)| l == at)
}

pub(super) fn code(cx: &Cx, lang: &str, src: &str, pid: Option<usize>, at: usize) -> El {
    if cx.diagrams && super::mermaid::is_mermaid(lang) {
        return super::mermaid::block(cx, src, pid, at);
    }
    code_raw(cx, lang, src, pid, at)
}

/// Returns the byte slice of the first `max_lines` newline-separated lines of `s` (without a
/// trailing newline).
pub(in crate::ui) fn prefix_lines(s: &str, max_lines: usize) -> &str {
    if max_lines == 0 {
        return "";
    }
    let mut seen = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        if b == b'\n' {
            seen += 1;
            if seen == max_lines {
                return &s[..idx];
            }
        }
    }
    s
}

/// Restricts syntax `spans` to byte range `[lo, hi)`, shifted to start at `0`.
pub(in crate::ui) fn slice_spans(spans: &[Span], lo: usize, hi: usize) -> Vec<Span> {
    let (lo32, hi32) = (lo as u32, hi as u32);
    spans
        .iter()
        .filter_map(|sp| {
            let s = sp.start.max(lo32);
            let e = sp.end.min(hi32);
            (s < e).then(|| Span { start: s - lo32, end: e - lo32, ..*sp })
        })
        .collect()
}

/// The type of a code block's text.
pub(in crate::ui) fn type_style(look: &crate::ui::preview::Look) -> TextStyle {
    let b = look.b;
    if look.typeset { look.mono_at(r(b * 0.88), 1.38) } else { look.mono_at(crate::page::code_size(b), 1.5) }
}

fn num_features(look: &crate::ui::preview::Look) -> &'static str {
    if look.mono == crate::ui::styles::ui_mono_family() { crate::ui::styles::MONO_CODE_TNUM } else { "'tnum' 1" }
}

/// The side padding of a code block's text, the inset of its floating label, and the room above
/// and below the text.
fn pads(cx: &Cx, lang: &str) -> (f32, f32, f32, f32) {
    let b = cx.look.b;
    let pad_v = r(b * 0.85);
    if cx.look.typeset {
        let (top, pad_top) = top_clearance(b);
        return (r(b * 1.1), top, pad_top, pad_v);
    }
    // Keep exact vertical symmetry (`pad_v`) from the top hairline to line 1 and from the
    // last line to the bottom hairline whether or not a language label sits on the top rule.
    let pad_top = if lang.is_empty() { pad_v } else { (pad_v - header_label_style(cx).line_height * 0.5).max(crate::ui::tokens::space::PX_4) };
    (0.0, 0.0, pad_top, pad_v)
}

/// The hairline above the text, with the language at its end.
fn top_rule(cx: &Cx, lang: &str) -> El {
    let c = &cx.look.c;
    if lang.is_empty() {
        return el().w_full().h(1.0).fill(c.hairline);
    }
    row()
        .w_full()
        .center_y()
        .gap(crate::ui::tokens::space::PX_12)
        .child(el().grow(1.0).min_w(0.0).h(1.0).fill(c.hairline))
        .child(header_badge(cx, lang))
}

/// The frame of the drawn block for its source `text` (`Cx::edit_frame`): the text stands on the
/// lines it is drawn on, and the fences in the room above and below it.
pub(super) fn edit_frame(cx: &Cx, lang: &str, text_src: &str, head: bool, base: EditFrame) -> EditFrame {
    let look = cx.look;
    let c = &look.c;
    let style = type_style(look);
    let lh = style.line_height;
    let (_, _, pad_top, pad_b) = pads(cx, lang);
    let label_h = if lang.is_empty() { 1.0 } else { header_label_style(cx).line_height };
    let (above, below) = (label_h + pad_top, pad_b + 1.0);

    let fenced = crate::wysiwym::is_fenced_block(text_src);
    let (from, to) = if fenced {
        let from = text_src.find('\n').map_or(text_src.len(), |i| i + 1);
        // A fence still being written has no closing line.
        let last = text_src.rfind('\n').map_or(0, |i| i + 1);
        let closed = last >= from && text_src[last..].trim_start().starts_with(['`', '~']);
        (from, if closed { last } else { text_src.len() })
    } else {
        (0, text_src.len())
    };
    let body = text_src[from..to].strip_suffix('\n').unwrap_or(&text_src[from..to]);
    let n = body.split('\n').count();

    // An indented block has no line of its own that says what the rule above does.
    let head = head || !fenced;
    let mut left = 0.0;
    let mut back = el()
        .children(head.then(|| top_rule(cx, lang).key("top-rule").pin(Some(0.0), Some(0.0), Some(0.0), None)))
        .child(el().key("rule").h(1.0).fill(c.hairline).pin(Some(0.0), None, Some(0.0), Some(0.0)));
    if n > 8 {
        let numw = rune::text::advance(&n.to_string(), style).ceil();
        let gap = r(style.size * 1.4);
        left = numw + gap;
        // The field wraps a long line, so its number stands over as many empty ones.
        let w = (look.width - left).max(1.0);
        let mut nums = String::new();
        for (i, ln) in body.split('\n').enumerate() {
            let rows = (rune::text::measure(if ln.is_empty() { " " } else { ln }, &[], style, Some(w)).1 / lh).round().max(1.0);
            nums.push_str(&(i + 1).to_string());
            nums.extend(std::iter::repeat_n('\n', rows as usize));
        }
        back = back.child(
            text(nums.trim_end().to_string())
                .key("nums")
                .font(style.features(num_features(look)))
                .color(c.ghost)
                .align(rune::Align::End)
                .w(numw)
                .pin(Some(0.0), Some(above), None, None),
        );
    }
    let fence = if fenced { lh } else { 0.0 };
    EditFrame {
        back,
        left,
        top: above - fence,
        bottom: below - fence,
        size: style.size,
        line: lh,
        lines: if fenced { EditLines::Fenced } else { EditLines::Indented },
        code: highlight(cx, lang, body)
            .into_iter()
            .map(|sp| Span { start: sp.start + from as u32, end: sp.end + from as u32, ..sp })
            .collect(),
        ..base
    }
}

pub(super) fn code_raw(cx: &Cx, lang: &str, src: &str, pid: Option<usize>, at: usize) -> El {
    use crate::ui::components::Button;
    use crate::ui::tokens::{Zone, space};

    let look = cx.look;
    let c = &look.c;
    let b = look.b;
    let style = type_style(look);
    let size = style.size;
    let full_src = expand_tabs(src);
    let full_spans = highlight(cx, lang, &full_src);
    let n = full_src.split('\n').count();
    let collapsible = cx.page_chrome && n > CODE_COLLAPSE_LINES;
    let expanded = !collapsible || cx.v.s.code_is_expanded_of(cx.v.view, at);
    let collapsed = collapsible && !expanded;
    let wrapped = cx.page_chrome && cx.v.s.code_is_wrapped_of(cx.v.view, at);

    let shown_str = if collapsed { prefix_lines(&full_src, CODE_COLLAPSE_LINES) } else { full_src.as_str() };
    let shown_n = if collapsed { CODE_COLLAPSE_LINES } else { n };
    let shown_spans = if collapsed { slice_spans(&full_spans, 0, shown_str.len()) } else { full_spans };

    let (pad_x, top, pad_top, pad_v) = pads(cx, lang);
    let pad_b = if collapsed { r(b * 0.5) } else { pad_v };
    let num_feats = num_features(look);

    // Default: code never wraps — long lines run on and the area scrolls sideways with a right-edge
    // fade (BLK-46 to BLK-48). When Wrap is enabled (`P-PRV-07`), lines soft-wrap inside the panel
    // while keeping line numbers aligned to each source line.
    let body = if wrapped {
        if n > 8 {
            let numw = rune::text::advance(&n.to_string(), style).ceil();
            let num_gap = r(size * 1.4);
            let num_style = style.features(num_feats);
            let mut line_ranges = Vec::with_capacity(shown_n);
            let mut off = 0usize;
            for line_s in shown_str.split('\n') {
                let hi = off + line_s.len();
                line_ranges.push((off, hi));
                off = hi + 1;
            }
            let per_line_marks = cx.marks_for_lines(pid, shown_str, &line_ranges);
            let mut rows = col().key("code").w_full();
            for ((idx, &(lo, hi)), line_marks) in line_ranges.iter().enumerate().zip(per_line_marks) {
                let line_s = &shown_str[lo..hi];
                let line_spans = slice_spans(&shown_spans, lo, hi);
                let line_el = cx.selectable_text(
                    text(if line_s.is_empty() { " ".to_string() } else { line_s.to_string() })
                        .spans(line_spans)
                        .key(format!("l-{idx}"))
                        .font(style)
                        .color(c.text)
                        .wrap_anywhere()
                        .grow(1.0)
                        .min_w(0.0)
                        .text_highlights(line_marks),
                );
                let num_el = text((idx + 1).to_string())
                    .font(num_style)
                    .color(c.ghost)
                    .align(rune::Align::End)
                    .w(numw)
                    .mr(num_gap);
                rows = rows.child(row().key(format!("r-{idx}")).w_full().items_start().child(num_el).child(line_el));
            }
            el().key("lines").w_full().pt(pad_top).pb(pad_b).px(pad_x).child(rows)
        } else {
            let marks = cx.marks(pid, shown_str, 0).0;
            let code_el = cx.selectable_text(
                text(if shown_str.is_empty() { " ".to_string() } else { shown_str.to_string() })
                    .spans(shown_spans)
                    .key("code")
                    .font(style)
                    .color(c.text)
                    .wrap_anywhere()
                    .w_full()
                    .text_highlights(marks),
            );
            row().key("lines").w_full().pt(pad_top).pb(pad_b).px(pad_x).items_start().child(el().key("wrap").grow(1.0).min_w(0.0).child(code_el))
        }
    } else {
        let mut row_body = row().key("lines").w_full().pt(pad_top).pb(pad_b).px(pad_x).items_start();
        if n > 8 {
            let nums = (1..=shown_n).map(|i| i.to_string()).collect::<Vec<_>>().join("\n");
            let numw = rune::text::advance(&n.to_string(), style);
            row_body = row_body.child(text(nums).key("nums").font(style.features(num_feats)).color(c.ghost).align(rune::Align::End).w(numw.ceil()).mr(r(size * 1.4)));
        }
        let marks = cx.marks(pid, shown_str, 0).0;
        let code_el = cx.selectable_text(
            text(if shown_str.is_empty() { " ".to_string() } else { shown_str.to_string() })
                .spans(shown_spans)
                .key("code")
                .font(style)
                .color(c.text)
                .text_highlights(marks),
        );
        let fade = rune::ScrollFade::strength(r(b * 2.4)).full_at(1.0).linear().end_only();
        row_body.child(el().key("scroll").grow(1.0).min_w(0.0).scroll_x().scroll_fade(fade).child(code_el))
    };

    let mut code_area = el().key(format!("code-body:{at}")).w_full().child(body);
    if collapsed {
        let fade_bg = if look.typeset { c.on_page(c.panel) } else { c.bg };
        let fade_h = r(b * 2.8);
        let fade_el = el()
            .key(format!("code-fade:{at}"))
            .pin(Some(0.0), None, Some(0.0), Some(0.0))
            .h(fade_h)
            .linear_gradient(std::f32::consts::PI, [(0.0, fade_bg.alpha(0.0)), (1.0, fade_bg)])
            .inert();
        code_area = code_area.child(fade_el);
    }

    let mut content = col().w_full();
    if !look.typeset {
        content = content.child(top_rule(cx, lang));
    }
    content = content.child(code_area);
    if collapsible {
        let hidden = n - CODE_COLLAPSE_LINES;
        let toggle_label = if collapsed {
            format!("Show {hidden} more {}", if hidden == 1 { "line" } else { "lines" })
        } else {
            "Show fewer lines".to_string()
        };
        let aria = if collapsed {
            format!("Show {hidden} more {} of code", if hidden == 1 { "line" } else { "lines" })
        } else {
            "Collapse code block".to_string()
        };
        let chev = if collapsed { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_UP };
        let sc = cx.v.scope();
        let expand_btn = Button::ghost(cx.v.p, cx.v.key(&format!("code-expand:{at}")), toggle_label)
            .sm()
            .zone(Zone::Page)
            .focus_stop()
            .expanded(!collapsed)
            .leading(icon(chev, 11.0).color(c.readable_dim()))
            .aria_label(aria.clone())
            .help(aria)
            .on_press(move |s: &mut crate::app::App, _| s.in_view(&sc, |s| s.toggle_code_expand(at)));
        let toggle_bar = row()
            .key(cx.v.key(&format!("code-collapse-bar:{at}")))
            .w_full()
            .py(space::PX_4)
            .justify_center()
            .center_y()
            .border_sides([1.0, 0.0, 0.0, 0.0], if look.typeset { c.hairline_soft } else { c.hairline })
            .child(expand_btn);
        content = content.child(toggle_bar);
    } else if !look.typeset {
        content = content.child(el().w_full().h(1.0).fill(c.hairline));
    }

    let pad_r = r(pad_x * 0.4) + r(pad_x * 0.5);
    let mut card = if look.typeset {
        el()
            .w_full()
            .fill(c.panel.alpha(0.35))
            .border_sides([0.85, 0.0, 0.85, 0.0], c.hairline)
            .child(content)
    } else {
        el().w_full().child(content)
    };
    if cx.page_chrome {
        card = card.key(format!("code-block:{at}"));
    }
    if look.typeset && !lang.is_empty() {
        card = card.child(badge(cx, lang).pin(None, Some(top), Some(pad_r), None));
    }
    if cx.page_chrome { el().w_full().child(card) } else { card }
}

/// A diff's `+N` and `−M` counts (BLK-54).
pub(in crate::ui) fn count_style(cx: &Cx) -> TextStyle {
    let bs = badge_size(cx.look.b);
    let mut style = TextStyle::new(bs, 700.0).family(cx.look.mono).lh(line(bs, 1.3));
    if cx.look.mono == crate::ui::styles::ui_mono_family() {
        style = style.tracking(crate::ui::styles::mono_tracking(bs)).features(crate::ui::styles::MONO_FEATURES);
    }
    style
}

pub(super) struct DiffBlock<'a> {
    pub(super) lang: &'a str,
    pub(super) lines: &'a [DiffLine],
    pub(super) added: usize,
    pub(super) removed: usize,
    pub(super) pid: Option<usize>,
}

pub(super) fn diff(cx: &Cx, d: DiffBlock<'_>) -> El {
    use crate::ui::components::{DiffLineKind, DiffRow, DiffView, diff_line_colors};
    let DiffBlock { lang, lines, added, removed, pid } = d;
    let look = cx.look;
    let c = &look.c;
    let b = look.b;
    let size = if look.typeset { r(b * 0.88) } else { crate::page::code_size(b) };
    let style = look.mono_at(size, if look.typeset { 1.38 } else { 1.5 });
    let pad_x = r(b * 1.1);
    let count = if look.typeset { count_style(cx) } else { header_label_style(cx) };
    let head_h = r(b * 2.1).max(crate::ui::components::MINI_BAR_H + 8.0);
    let mut k = 0;
    let rows: Vec<DiffRow> = lines
        .iter()
        .map(|l| {
            let kind = match l.kind {
                DiffKind::Add => DiffLineKind::Add,
                DiffKind::Del => DiffLineKind::Del,
                DiffKind::Hunk => DiffLineKind::Hunk,
                DiffKind::Meta => DiffLineKind::Meta,
                DiffKind::Ctx => DiffLineKind::Ctx,
            };
            let (_, ink) = diff_line_colors(c, kind);
            let t = expand_tabs(&l.text);
            let (marks, n) = cx.marks(pid, &t, k);
            k += n;
            let content = cx.selectable_text(
                text(if t.is_empty() { " ".to_string() } else { t })
                    .key("text")
                    .font(style)
                    .color(ink)
                    .text_highlights(marks),
            );
            DiffRow { kind, sign: l.sign, content }
        })
        .collect();
    let mut dv = DiffView::new(cx.v.p, added, removed, rows)
        .head_h(head_h)
        .pad_x(if look.typeset { pad_x } else { 0.0 })
        .sign_w(r(size * 1.6))
        .min_body_w(if look.typeset { look.width - 2.0 } else { look.width })
        .body_py(if look.typeset { r(b * 0.7) } else { r(b * 0.85) })
        .styles(count, style);
    if !look.typeset {
        dv = dv.ruled();
    }
    if !lang.is_empty() {
        dv = dv.head_trailing(if look.typeset { badge(cx, lang) } else { header_badge(cx, lang) });
    }
    el().w_full().child(dv.el())
}
