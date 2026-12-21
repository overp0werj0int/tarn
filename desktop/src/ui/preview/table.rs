//! Tables (BLK-59 to BLK-69, `P-PRV-04`): columns sized from their content, auto-numeric tabular
//! alignment, a raised mono header, a hairline frame and zebra rows; tall Preview tables cap height
//! with a sticky `thead`, wide tables scroll sideways with native right-edge `El::scroll_fade`,
//! and hovering or focusing reveals a top-right `mini_bar` with `Copy ⌄` (`Markdown`, `CSV`,
//! `TSV`) and `Expand` (full-width scrollable table inside `MiniCard`).

use rune::text::RichLayoutOptions;
use rune::{Align as RAlign, El, Live, ScrollFade, ScrollSpec, Shadow, TextCase, TextStyle, col, el, row, text};

use super::code::copied;
use super::{Cx, Look, Rich, Tone};
use crate::app::App;
use crate::blocks::{Align, Table};
use crate::keymap;
use crate::layer::{ExpandedTable, MenuOf};
use crate::page::{self, line, r};
use crate::roles::Roles;
use crate::ui::V;
use crate::ui::components::{Control, MiniCard, key_hint, mini_button};
use crate::ui::icons;
use crate::ui::layer::Card;
use crate::ui::styles::{self, sans};
use crate::ui::tokens::space;

/// Maximum vertical height of an inline Preview table before it becomes internally scrollable with
/// a sticky `thead` (`P-PRV-04`). Short/medium tables (≤ ~10 body rows) keep natural height.
pub(super) fn inline_max_h(b: f32, vh: f32) -> f32 {
    let by_body = r(b * 28.0);
    let by_view = r(vh * 0.55);
    by_body.min(by_view).max(r(b * 14.0))
}

/// A table set for a column: its cells, styles and column widths.
pub(in crate::ui) struct Grid<'t> {
    t: &'t Table,
    tone: Tone,
    cell_style: TextStyle,
    head_style: TextStyle,
    px: f32,
    py: f32,
    /// The header's labels, upper case, as they measure.
    heads: Vec<String>,
    body: Vec<Vec<Rich>>,
    pub(in crate::ui) widths: Vec<f32>,
    /// The columns are wider than the room at their narrowest.
    pub(in crate::ui) scrolls: bool,
}

impl<'t> Grid<'t> {
    /// Table `t` in a column `avail` points wide.
    pub(in crate::ui) fn new(cx: &Cx, t: &'t Table, tone: Tone, avail: f32) -> Grid<'t> {
        let look = cx.look;
        let b = look.b;
        let cs = r(b * 0.94);
        let hs = r(b * 0.72);
        let cell_style = if look.typeset {
            look.prose(cs, 1.42).features("'lnum' 1, 'tnum' 1, 'kern' 1")
        } else {
            look.prose(cs, 1.45)
        };
        let mut head_style = if look.typeset {
            look.prose_weighted(cs, 700.0, 1.35).features("'lnum' 1, 'tnum' 1, 'kern' 1")
        } else {
            TextStyle::new(hs, 700.0).family(look.mono).lh(line(hs, 1.35)).tracking(0.8)
        };
        if !look.typeset && look.mono == crate::ui::styles::ui_mono_family() {
            head_style = head_style.features(crate::ui::styles::MONO_FEATURES);
        }
        let (px, py) = if look.typeset { (r(b * 0.85), r(b * 0.38)) } else { (r(b * 0.85), r(b * 0.55)) };
        let avg = page::avg_char(look.family) * cs;
        let n = t.header.len().max(t.aligns.len());
        let cell_tone = Tone { size: cs, lead: if look.typeset { 1.42 } else { 1.45 }, ..tone };
        let heads: Vec<String> = (0..n)
            .map(|i| {
                t.header.get(i).map_or(String::new(), |h| {
                    let p = crate::blocks::plain(h);
                    if look.typeset { crate::front_matter::typeset_prose(&p) } else { p.to_uppercase() }
                })
            })
            .collect();
        let body: Vec<Vec<Rich>> = t
            .rows
            .iter()
            .enumerate()
            .map(|(ri, rw)| (0..n).map(|i| rw.get(i).map_or_else(Rich::default, |runs| cx.rich_at(runs, cell_tone, t.row_pids.get(ri).and_then(|p| p.get(i)).copied()))).collect())
            .collect();
        let mut g = Grid { t, tone, cell_style, head_style, px, py, heads, body, widths: Vec::new(), scrolls: false };
        // Each column's natural width and minimum (BLK-63, BLK-64), padding included.
        let mut natural = vec![0f32; n];
        let mut min = vec![0f32; n];
        for i in 0..n {
            let head = rune::text::advance(&g.heads[i], head_style);
            let word = g.heads[i].split_whitespace().map(|w| rune::text::advance(w, head_style)).fold(0.0, f32::max);
            // omarky pads each cell's measure by 2 % and a point, and each column by 2 points.
            let widest = g.body.iter().map(|rw| rune::text::content_widths(&rw[i].text, &rw[i].spans, g.style_of(i)).1 * 1.02 + 1.0).fold(head, f32::max);
            natural[i] = (widest.min(r(34.0 * avg)) + 2.0 * px + 2.0).ceil();
            min[i] = natural[i].min((word + 2.0 * px + 2.0).max(10.0 * avg + 2.0 * px)).ceil();
        }
        (g.widths, g.scrolls) = page::table_widths(&natural, &min, avail, 24.0 * avg + 2.0 * px);
        g
    }

    fn numeric(&self, i: usize) -> bool {
        self.t.numeric.get(i).copied().unwrap_or(false) && matches!(self.t.aligns.get(i), None | Some(Align::None))
    }

    fn style_of(&self, i: usize) -> TextStyle {
        if self.numeric(i) { self.cell_style.features("'tnum' 1") } else { self.cell_style }
    }

    fn align(&self, i: usize) -> RAlign {
        match self.t.aligns.get(i) {
            Some(Align::Right) => RAlign::End,
            Some(Align::Center) => RAlign::Center,
            Some(Align::Left) => RAlign::Start,
            _ if self.numeric(i) => RAlign::End,
            _ => RAlign::Start,
        }
    }

    /// The header's height, then each body row's, as the frame lays them out.
    pub(in crate::ui) fn heights(&self) -> Vec<f32> {
        let anywhere = || RichLayoutOptions::new().wrap_anywhere();
        let cell_h = |text: &str, spans: &[rune::Span], style: TextStyle, w: f32| {
            let t = if text.is_empty() { " " } else { text };
            rune::text::measure_with(t, spans, style, Some((w - 2.0 * self.px).max(0.0)), anywhere()).1
        };
        let head = self.widths.iter().enumerate().map(|(i, &w)| cell_h(&self.heads[i], &[], self.head_style, w)).fold(0.0, f32::max);
        let rows = self.body.iter().map(|rw| rw.iter().enumerate().map(|(i, c)| cell_h(&c.text, &c.spans, self.style_of(i), self.widths[i])).fold(0.0, f32::max));
        std::iter::once(head).chain(rows).map(|h| h + 2.0 * self.py).collect()
    }

    /// The unframed table grid (header + first `rows` body rows), so map cards can place a
    /// `"+N more rows"` footer inside the same outer hairline frame.
    pub(in crate::ui) fn inner(self, cx: &Cx, rows: usize) -> El {
        self.inner_styled(cx, rows, "head".to_string(), false)
    }

    /// The unframed table grid with configurable header key and optional sticky `thead`.
    /// When `sticky_head` is true, composites `c.raised` and `c.hairline` onto `c.bg` so scrolling
    /// body rows stay cleanly occluded behind the stuck header band.
    fn inner_styled(self, cx: &Cx, rows: usize, head_key: String, sticky_head: bool) -> El {
        let look = cx.look;
        let c = &look.c;
        let booktabs = look.typeset;
        let head_bg = if booktabs {
            if sticky_head { c.bg } else { rune::Color::TRANSPARENT }
        } else if sticky_head {
            c.on_page(c.raised)
        } else {
            c.raised
        };
        let head_edge = if booktabs {
            c.strong.alpha(0.65)
        } else if sticky_head {
            c.on_page(c.hairline)
        } else {
            c.hairline
        };
        let midrule = if booktabs { 0.85 } else { 1.0 };
        let mut head = row().key(head_key).fill(head_bg).border_sides([0.0, 0.0, midrule, 0.0], head_edge);
        if sticky_head {
            head = head
                .sticky_top(0.0)
                .stuck_shadow(Shadow { x: 0.0, y: 1.0, blur: 0.0, spread: 0.0, color: c.hairline, inset: false });
        }
        let head_pt = if booktabs { r(look.b * 0.48) } else { self.py };
        let head_pb = if booktabs { r(look.b * 0.36) } else { self.py };
        for (i, w) in self.widths.iter().enumerate() {
            let label = self.t.header.get(i).map_or(String::new(), |h| {
                let p = crate::blocks::plain(h);
                if booktabs { crate::front_matter::typeset_prose(&p) } else { p }
            });
            let marks = cx.marks(self.t.header_pids.get(i).copied(), &label, 0).0;
            let mut h_el = text(label).font(self.head_style).color(if booktabs { c.strong } else { c.dim });
            if !booktabs {
                h_el = h_el.text_case(TextCase::Uppercase);
            }
            let cell = cx.selectable_text(h_el.wrap_anywhere().align(self.align(i)).w_full().text_highlights(marks));
            head = head.child(el().key(format!("c-{i}")).w(*w).px(self.px).pt(head_pt).pb(head_pb).child(cell));
        }
        let zebra = c.text.alpha(look.ld(0.022, 0.018));
        let mut body = col().key("grid").child(head);
        let styles: Vec<(TextStyle, RAlign)> = (0..self.widths.len()).map(|i| (self.style_of(i), self.align(i))).collect();
        let shown_rows = self.body.len().min(rows);
        for (ri, cells) in self.body.into_iter().take(rows).enumerate() {
            let mut rw = row().key(format!("r-{ri}"));
            if ri > 0 && !booktabs {
                rw = rw.border_sides([1.0, 0.0, 0.0, 0.0], c.hairline_soft);
            }
            if ri % 2 == 1 && !booktabs {
                rw = rw.fill(zebra);
            }
            let row_pt = if booktabs && ri == 0 { r(look.b * 0.42) } else { self.py };
            let row_pb = if booktabs && ri + 1 == shown_rows { r(look.b * 0.48) } else { self.py };
            for (i, cell) in cells.into_iter().enumerate() {
                // A word wider than its column (a URL, a long name) breaks inside, as Qt's wrap does
                // in omarky, instead of running into the next column.
                let e = cell.el(styles[i].0, self.tone.color, cx.sel()).wrap_anywhere().align(styles[i].1).w_full();
                rw = rw.child(el().key(format!("c-{i}")).w(self.widths[i]).px(self.px).pt(row_pt).pb(row_pb).child(e));
            }
            body = body.child(rw);
        }
        body
    }

    /// The framed table with its first `rows` body rows.
    #[allow(dead_code)]
    pub(in crate::ui) fn frame(self, cx: &Cx, rows: usize) -> El {
        let c = &cx.look.c;
        // The grid sits inside the 1 px frame, as in omarky, not under it (BLK-62).
        col().key("frame").border(1.0, c.hairline).padding(1.0).radius(4.0).clip_rounded(4.0).child(self.inner(cx, rows))
    }
}

/// Framed table with optional vertical scroll cap (activating sticky `thead`) and horizontal
/// scroll with native `El::scroll_fade` strictly when horizontal columns overflow.
struct FramedTable {
    el: El,
    width: f32,
}

fn framed_grid(
    cx: &Cx,
    g: Grid<'_>,
    max_h: Option<f32>,
    frame_key: String,
    scroll_key: String,
    head_key: String,
) -> FramedTable {
    let b = cx.look.b;
    let c = &cx.look.c;
    let total_w: f32 = g.widths.iter().sum();
    let heights = g.heights();
    let content_h: f32 = heights.iter().sum();
    let scrolls_x = g.scrolls;
    let cap_h = max_h.filter(|&cap| content_h > cap + 1.0);
    let scrolls_y = cap_h.is_some();

    let grid = g.inner_styled(cx, usize::MAX, head_key, scrolls_y);
    let fade = |w: f32| ScrollFade::strength(w).full_at(1.0).linear();

    let inner = match (scrolls_x, cap_h) {
        (true, Some(cap)) => col()
            .key(scroll_key)
            .w_full()
            .min_h(0.0)
            .max_h(cap)
            .scroll_xy()
            .scroll_fade(fade(r(b * 2.2)).below_sticky().with_end(fade(r(b * 2.8))))
            .child(grid),
        (true, None) => el()
            .key(scroll_key)
            .w_full()
            .scroll_x()
            .scroll_fade(fade(r(b * 2.2)).with_end(fade(r(b * 2.8))))
            .child(grid),
        (false, Some(cap)) => col()
            .key(scroll_key)
            .min_h(0.0)
            .max_h(cap)
            .scroll(ScrollSpec { stick_bottom: false })
            .scroll_fade(fade(r(b * 1.4)).below_sticky().with_end(fade(r(b * 1.8))))
            .child(grid),
        (false, None) => grid,
    };

    // Booktabs tables in Typeset layout use crisp 1.5 pt top & bottom rules with no side borders
    // or outer card rounding; default layout keeps the 1 px hairline rounded frame (BLK-62).
    let mut frame = if cx.look.typeset {
        col()
            .key(frame_key)
            .border_sides([1.5, 0.0, 1.5, 0.0], c.strong)
            .child(inner)
    } else {
        col()
            .key(frame_key)
            .border(1.0, c.hairline)
            .padding(1.0)
            .radius(4.0)
            .clip_rounded(4.0)
            .child(inner)
    };
    let width = if scrolls_x {
        frame = frame.w_full();
        cx.look.width
    } else {
        (total_w + 2.0).min(cx.look.width)
    };
    FramedTable { el: frame, width }
}

pub(super) fn table(cx: &Cx, t: &Table, tone: Tone, at: usize) -> El {
    let b = cx.look.b;
    let g = Grid::new(cx, t, tone, cx.look.width - 2.0);
    if !cx.page_chrome {
        // Non-page contexts (Edit Sheet neighbour context, Kanban/Map Card Mini Window): preserve
        // clean un-capped table layout with horizontal scroll fade only when columns overflow.
        let framed = framed_grid(cx, g, None, "frame".to_string(), "scroll".to_string(), "head".to_string());
        return row().w_full().child(framed.el);
    }

    let max_h = Some(inline_max_h(b, cx.v.vh));
    let framed = framed_grid(
        cx,
        g,
        max_h,
        format!("table-frame:{at}"),
        format!("table-scroll:{at}"),
        format!("table-head:{at}"),
    );

    let wrap_w = framed.width.min(cx.look.width);
    let wrap = el()
        .key(format!("table-wrap:{at}"))
        .w(wrap_w)
        .child(framed.el);
    let mut r_out = row().w_full();
    if cx.look.typeset {
        r_out = r_out.justify_center();
    }
    r_out.child(wrap)
}

/// Full-width scrollable expanded table modal inside the shared `MiniCard` (`Layer::Table`, `P-PRV-04`).
pub(in crate::ui) fn expanded_card(v: V, et: &ExpandedTable) -> Card {
    const PAD_X: f32 = space::PAD_DIALOG;
    const HEADER_H: f32 = 48.0;
    const FOOTER_H: f32 = 44.0;

    let sc = v.scope();
    let doc = v.doc();
    let Some((_, tbl, _)) = crate::blocks::find_table_at(&doc.blocks, et.line) else {
        return Card { el: el(), plane: None };
    };
    let line_at = et.line;
    let c = Roles::new(v.p);

    let max_card_w = MiniCard::max_width_in(v.vw);
    let inner_max = (max_card_w - 2.0 * PAD_X).max(160.0);
    let look = Look { width: inner_max, ..super::look(v) };
    let cx = Cx::modal(v, &look, &doc);
    let tone = Tone::top(look.c.text, look.b, 1.6);

    let g = Grid::new(&cx, tbl, tone, inner_max - 2.0);
    let natural_w = g.widths.iter().sum::<f32>() + 2.0;
    let card_w = (natural_w + 2.0 * PAD_X).max(480.0).min(max_card_w);
    let chrome = HEADER_H + FOOTER_H + space::PX_16;
    let body_max_h = (r(v.vh * 0.78) - chrome).max(160.0);

    let framed = framed_grid(
        &cx,
        g,
        Some(body_max_h),
        "table-modal-frame".to_string(),
        "table-modal-scroll".to_string(),
        "table-modal-head".to_string(),
    );

    let cols = tbl.col_count();
    let rows_n = tbl.rows.len();
    let dims = format!(
        "{cols} {} · {rows_n} {}",
        if cols == 1 { "column" } else { "columns" },
        if rows_n == 1 { "row" } else { "rows" },
    );

    let is_copied = copied(&cx, line_at);
    let menu_open = v.s.menu().is_some_and(|m| matches!(m.of, MenuOf::TableCopy(l) if l == line_at));
    let can_edit = !v.note().is_some_and(|n| v.s.is_locked(n));
    let total_btns = if can_edit { 3 } else { 2 };

    let header = row()
        .key("table-modal-header")
        .w_full()
        .h(HEADER_H)
        .pl(PAD_X)
        .pr(PAD_X + MiniCard::actions_reserve(total_btns))
        .gap(space::PX_8)
        .center_y()
        .child(text("Table").font(sans(styles::scale::CONTROL, styles::weight::SEMIBOLD)).color(c.text))
        .child(
            text(dims)
                .key("table-modal-dims")
                .font(sans(styles::scale::SMALL, styles::weight::MEDIUM).features(styles::INTER_FEATURES_TNUM))
                .color(c.dim),
        );

    let body = el()
        .key("table-modal-body")
        .w_full()
        .px(PAD_X)
        .py(space::PX_8)
        .child(framed.el);

    let esc_lbl = keymap::label_of("Esc");
    let footer = row()
        .key("table-modal-footer")
        .w_full()
        .min_h(FOOTER_H)
        .px(PAD_X)
        .py(space::PX_12)
        .center_y()
        .child(key_hint(v.p, esc_lbl, "Closes", c.faint));

    let focus_anchor = el()
        .key("table-modal-focus")
        .pin(Some(0.0), Some(0.0), None, None)
        .size(1.0, 1.0)
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring();

    let (copy_glyph, copy_tip, copy_tint) = if is_copied {
        (&icons::CHECK, "Copied", Some((c.readable_green(), c.readable_green())))
    } else {
        (&icons::COPY, "Copy table", None)
    };
    let copy_rect = Live::new([0.0; 4]);
    let anchor = copy_rect.clone();
    let sc_copy = sc.clone();
    let copy_btn = mini_button(v.p, "table-modal-copy", copy_glyph, copy_tip, copy_tint)
        .expanded(menu_open)
        .control(move |s: &mut App, tx| {
            let r = anchor.get();
            let pos = if r[2] > 0.0 && r[3] > 0.0 {
                (r[0], r[1] + r[3] + space::PX_4)
            } else {
                (s.view_w.get() * 0.5, s.view_h.get() * 0.2)
            };
            s.in_view(&sc_copy, |s| s.open_table_copy_menu(line_at, pos, tx));
        })
        .drawn_rect_into(&copy_rect);

    let close_btn = mini_button(v.p, "table-modal-close", &icons::CLOSE, "Close", None)
        .control(|s: &mut App, tx| s.close_layer(tx));

    let mut card = MiniCard::new(v.p, "table-modal", "table-modal-chrome", "Expanded table")
        .card_key("table-modal-card")
        .actions_keys("table-modal-actions", "table-modal-actions-zone")
        .width(card_w)
        .pin_actions(menu_open || is_copied)
        .anchor(focus_anchor)
        .action(copy_btn);
    if can_edit {
        let edit_btn = mini_button(v.p, "table-modal-edit", &icons::PENCIL, "Edit block", None)
            .control(move |s: &mut App, tx| s.in_view(&sc, |s| s.open_sheet_at(Some(line_at), crate::sheet::Scope::Block, tx)));
        card = card.action(edit_btn);
    }
    let card = card.close(close_btn).build(header, body, footer);
    Card { el: card, plane: Some(col().center()) }
}
