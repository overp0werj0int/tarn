//! Typora-style WYSIWYM live editor view (`Mode::Edit`).
//!
//! Renders non-active Markdown blocks through `ui::preview` (hiding `#`, `**`, `*`, `` ` ``,
//! `[text](url)`, fences, and drawing real tables, syntax-highlighted code blocks, clickable
//! task checkboxes, callouts, images, horizontal rules, and Mermaid diagrams) while rendering
//! the single active block in-place as a prose-styled live `text_input` ("editor") with
//! hanging syntax marks and Preview-matched heading scale.

use std::ops::Range;
use std::rc::Rc;

use rune::{Color, El, Key, KeyEvent, LineFill, LineLayout, Span, TextEdit, TextHighlight, TextStyle, Tx, col, el, text_input};

use super::V;
use super::components::{Hint, TAG_PILL_SIDES, tag_hue_color};
use super::editor::{hang_gutter, with_edit_menu, writer_caret};
use super::preview::{self, Cx, EditFrame, EditLines, Hl, Look, Tone};
use super::styles;
use crate::app::App;
use crate::blocks::{Block, Kind, List, Task};
use crate::keymap::Ctx;
use crate::page;
use crate::roles::Roles;
use crate::sheet::line_bytes;
use crate::writer::{self, Block as LineBlock, Ink, State as LineState};
use crate::wysiwym::{CaretPos, caret_on_first_line, caret_on_last_line, editable_ranges};

/// Builds the full WYSIWYM live-editing page for `Mode::Edit` (Primary and mounted views).
pub fn wysiwym(v: V) -> El {
    let s = v.s;
    let is_primary = v.is_primary();
    let sc = v.scope();
    let doc = v.doc();
    let col_geom = preview::column(v);
    let in_sheet = in_sheet(v);
    // A card's window keeps the type it reads in.
    let look = if in_sheet && s.sheet().is_some_and(|sh| sh.card.is_some()) {
        preview::look_ui_at(v, col_geom.width)
    } else {
        preview::look(v)
    };
    let look = Rc::new(look.as_source());
    let gaps = page::gaps(look.b, &doc.blocks);
    let find = if is_primary {
        match s.find_matcher() {
            Ok(Some(matcher)) => {
                let cur = s.find_matches().get(s.reader.find.cur).map(|m| (m.pid, m.k));
                Some(Hl::with_matcher(matcher, cur))
            }
            _ => None,
        }
    } else if matches!(v.view.map(|sp| &sp.id), Some(crate::note_view::ViewId::Card(_))) {
        s.canvas_find_matcher().map(|matcher| Hl::with_matcher(matcher, None))
    } else {
        None
    };
    let active_lines = if !is_primary && !v.interactive() {
        None
    } else {
        s.wysiwym_active_lines_of(v.view)
    };
    let para_focus = is_primary && s.settings().paragraph_focus;
    let pad_top = if is_primary && s.settings().typewriter_scroll {
        v.vh * 0.5
    } else if in_sheet {
        0.0
    } else if !is_primary {
        if v.view.is_some_and(|sp| sp.only_lines.is_some()) {
            super::tokens::space::PX_12
        } else {
            preview::mounted_top_pad(col_geom)
        }
    } else {
        0.0
    };

    let mut page_col = col()
        .key(v.key("wysiwym"))
        .w_full()
        // The field and the drawn block it stands for swap as the caret moves; a fade would dim
        // both at every step (WR-230).
        .instant_changes()
        .pt(pad_top)
        .pb(if is_primary || in_sheet { 0.0 } else { 16.0 });

    let cx = Cx::wysiwym(v, &look, &doc, find.as_ref());
    // The sheet has no margin for a top-level list's marks to hang in.
    let tone = Tone::top(look.c.text, look.b, look.lead);
    let tone = if in_sheet { tone.in_box() } else { tone };

    if doc.blocks.is_empty() {
        let lines = active_lines.unwrap_or(0..1);
        page_col = page_col.child(active_block_row(v, &cx, &look, col_geom.width, col_geom.gutter, 0.0, lines, None, None));
        return wrap_wysiwym(v, &look, page_col);
    }

    let only_lines = v.view.and_then(|sp| sp.only_lines.as_ref());
    // The sheet's neighbours stand back until the caret is in them (SHEET-026).
    let sheet_focus = in_sheet.then(|| s.sheet()?.focus_lines()).flatten();
    let stands_back = |bl: &Block| {
        let apart = |r: &Range<usize>| bl.lines.end <= r.start || r.end <= bl.lines.start;
        sheet_focus.as_ref().is_some_and(apart) && active_lines.as_ref().is_none_or(apart)
    };
    let (mut focus_top, mut focus_end) = (sheet_focus.is_none(), sheet_focus.is_none());
    let mut active_rendered = false;
    let mut shown_idx = 0usize;
    for (i, bl) in doc.blocks.iter().enumerate() {
        if let Some(ranges) = only_lines
            && !ranges.iter().any(|r| bl.lines.start < r.end && r.start < bl.lines.end)
        {
            continue;
        }
        let gap = if !is_primary && shown_idx == 0 { 0.0 } else { gaps.get(i).copied().unwrap_or(0.0) };
        shown_idx += 1;
        if !focus_top && sheet_focus.as_ref().is_some_and(|f| bl.lines.end > f.start) {
            page_col = page_col.child(super::sheet::focus_top(gap));
            focus_top = true;
        }

        // If an empty/newly-split active block sits in the blank gap *before* this block, mount
        // it right here in source-line order so typing after Enter never jumps to the bottom.
        if !active_rendered
            && let Some(ref al) = active_lines
            && al.end <= bl.lines.start
        {
            let split_gap = if i == 0 { 0.0 } else { page::r(look.b * 0.9) };
            page_col = page_col.child(active_block_row(v, &cx, &look, col_geom.width, col_geom.gutter, split_gap, al.clone(), None, None));
            active_rendered = true;
        }
        if !focus_end && sheet_focus.as_ref().is_some_and(|f| bl.lines.start >= f.end) {
            page_col = page_col.child(super::sheet::focus_end());
            focus_end = true;
        }
        let back = stands_back(bl);

        if let Kind::List(ref l) = bl.kind {
            let line = bl.lines.start;
            let raw_row_key = s.row_key_of(v.view, &doc, i);
            let sc_l = sc.clone();
            let sc_s = sc.clone();
            let list_el = wysiwym_list(
                v,
                &cx,
                &look,
                l,
                tone,
                active_lines.as_ref(),
                &mut active_rendered,
                col_geom.width,
                col_geom.gutter,
                0.0,
                only_lines,
                para_focus,
            );
            let raw_lay = raw_row_key.clone();
            page_col = page_col.child(over_neighbours(
                el().key(v.key(&format!("wysiwym-row:{raw_row_key}")))
                    .w_full()
                    .pt(gap)
                    .child(if back { list_el.opacity(super::sheet::NEIGHBOUR) } else { list_el })
                    .on_layout_tx(move |s: &mut App, rect, tx| {
                        s.in_view(&sc_l, |s| {
                            s.row_laid_out(&raw_lay, [rect[0] + col_geom.gutter, rect[1], col_geom.width, rect[3]], tx)
                        })
                    })
                    .on_secondary_press(move |s: &mut App, at, tx| {
                        if !in_sheet {
                            s.in_view(&sc_s, |s| s.open_menu(crate::layer::MenuOf::Block(line), (at.x, at.y), tx));
                        }
                    }),
                std::slice::from_ref(bl),
            ));
            continue;
        }

        let overlaps_active = active_lines
            .as_ref()
            .is_some_and(|al| bl.lines.start < al.end && al.start < bl.lines.end);

        if overlaps_active {
            if !active_rendered {
                let al = active_lines.clone().unwrap_or_else(|| bl.lines.clone());
                page_col = page_col.child(active_block_row(v, &cx, &look, col_geom.width, col_geom.gutter, gap, al, Some(bl), None));
                active_rendered = true;
            }
            continue;
        }

        let line = bl.lines.start;
        let click_lines = if let Some(ranges) = only_lines
            && let Some(sub) = ranges.iter().find(|r| bl.lines.start < r.end && r.start < bl.lines.end)
        {
            sub.start.max(bl.lines.start)..sub.end.min(bl.lines.end)
        } else {
            bl.lines.clone()
        };
        let raw_row_key = s.row_key_of(v.view, &doc, i);
        let sc_p = sc.clone();
        let sc_l = sc.clone();
        let sc_s = sc.clone();
        let mut block_el = el()
            .key(v.key(&format!("wysiwym-block:{line}")))
            .ml(col_geom.gutter)
            .w(col_geom.width)
            .cursor(rune::Cursor::Text)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.touch_activity();
                s.in_view(&sc_p, |s| s.wysiwym_activate_block(click_lines.clone(), CaretPos::EndOfFirstLine, tx));
            })
            .child(cx.top_block(bl, tone).w(col_geom.width));
        if para_focus && active_lines.is_some() {
            block_el = block_el.opacity(0.32);
        }
        if back {
            block_el = block_el.opacity(super::sheet::NEIGHBOUR);
        }
        if let crate::note_view::ViewScope::Mounted {
            id: crate::note_view::ViewId::Card(ref cid),
            ..
        } = sc_l
        {
            let cid = cid.clone();
            block_el = block_el.on_layout_tx(move |s: &mut App, rect, tx| {
                s.canvas_record_block_rect(&cid, line, rect, tx);
            });
        }
        let raw_lay = raw_row_key.clone();
        page_col = page_col.child(over_neighbours(
            el().key(v.key(&format!("wysiwym-row:{raw_row_key}")))
                .w_full()
                .pt(gap)
                .child(block_el)
                .on_layout_tx(move |s: &mut App, rect, tx| {
                    s.in_view(&sc_l, |s| {
                        s.row_laid_out(&raw_lay, [rect[0] + col_geom.gutter, rect[1], col_geom.width, rect[3]], tx)
                    })
                })
                .on_secondary_press(move |s: &mut App, at, tx| {
                    if !in_sheet {
                        s.in_view(&sc_s, |s| s.open_menu(crate::layer::MenuOf::Block(line), (at.x, at.y), tx));
                    }
                }),
            std::slice::from_ref(bl),
        ));
    }

    // Trailing active block (e.g. brand-new empty paragraph after the last block).
    if !active_rendered
        && let Some(al) = active_lines
    {
        let split_gap = page::r(look.b * 0.9);
        page_col = page_col.child(active_block_row(v, &cx, &look, col_geom.width, col_geom.gutter, split_gap, al, None, None));
    }
    if !focus_top {
        page_col = page_col.child(super::sheet::focus_top(0.0));
    }
    if !focus_end {
        page_col = page_col.child(super::sheet::focus_end());
    }

    wrap_wysiwym(v, &look, page_col)
}

/// Renders a Markdown `List` in `Mode::Edit` item-by-item and sub-block-by-sub-block so only
/// the single active leaf block (one task line, one indented paragraph, one table, one callout,
/// etc.) switches to inline source editing while all sibling items and nested blocks stay
/// rendered through `ui::preview`.
#[allow(clippy::too_many_arguments)]
fn wysiwym_list(
    v: V,
    cx: &Cx,
    look: &Look,
    l: &List,
    tone: Tone,
    active_lines: Option<&Range<usize>>,
    active_rendered: &mut bool,
    col_width: f32,
    col_gutter: f32,
    indent_acc: f32,
    only_lines: Option<&Vec<Range<usize>>>,
    para_focus: bool,
) -> El {
    let sc = v.scope();
    let c = &look.c;
    let t = tone.size;
    let (_, _, indent, item_gap) = preview::list::layout_metrics(cx, l, tone);
    let inner_indent = indent_acc + indent;
    let inner_w = (col_width - inner_indent).max(40.0);
    let mut out = col().w_full().gap(item_gap).role("list");

    for it in &l.items {
        if let Some(only) = only_lines
            && !only.iter().any(|r| {
                let it_end = it.blocks.last().map_or(it.line + 1, |b| b.lines.end);
                it.line < r.end && r.start < it_end
            })
        {
            continue;
        }
        if let Some(sp) = v.view
            && let Some((_, excerpt, target_id)) = sp
                .lifted_out
                .iter()
                .find(|(r, _, _)| it.line >= r.start && it.line < r.end)
        {
            let target_c = target_id.clone();
            out = out.child(
                el().key(v.key(&format!("lifted-item:{}", it.line)))
                    .ml(col_gutter + inner_indent)
                    .w(inner_w)
                    .child(
                        rune::text(format!("↗ {excerpt} is out on the canvas"))
                            .w_full()
                            .font(look.prose(page::r(t * 0.92), tone.lead).italic())
                            .color(c.faint)
                            .wrap(),
                    )
                    .cursor(rune::Cursor::Pointer)
                    .on_press(move |s: &mut App| s.canvas_focus_card(&target_c)),
            );
            continue;
        }

        let done = it.task == Task::Done;
        let inner_tone = if done { tone.with_color(c.dim) } else { tone };
        let inner_look = look.with_width(inner_w);
        let inner_cx = cx.with_look(&inner_look);

        if it.blocks.is_empty() {
            let lines = it.line..(it.line + 1);
            let overlaps = active_lines.is_some_and(|al| lines.start < al.end && al.start < lines.end);
            if overlaps {
                if !*active_rendered {
                    let al = active_lines.cloned().unwrap_or(lines);
                    let lctx = ActiveListCtx {
                        indent_acc,
                        indent,
                        marker: Some(preview::list::item_marker(cx, l, it, tone, true).key("marker")),
                    };
                    out = out.child(active_block_row(v, cx, look, col_width, col_gutter, 0.0, al, None, Some(lctx)));
                    *active_rendered = true;
                }
            } else {
                let marker = preview::list::item_marker(cx, l, it, tone, true).key("marker");
                let sc_p = sc.clone();
                let mut item_el = el()
                    .key(v.key(&format!("wysiwym-block:{}", it.line)))
                    .ml(col_gutter + indent_acc)
                    .w((col_width - indent_acc).max(40.0))
                    .min_h(page::line(t, tone.lead))
                    .cursor(rune::Cursor::Text)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        s.touch_activity();
                        s.in_view(&sc_p, |s| s.wysiwym_activate_block(lines.clone(), CaretPos::EndOfFirstLine, tx));
                    })
                    .child(marker);
                if para_focus && active_lines.is_some() {
                    item_el = item_el.opacity(0.32);
                }
                out = out.child(item_el);
            }
            continue;
        }

        let mut item_col = col().key(format!("li-{}", it.line)).w_full();
        let mut prev_kind = None;
        for (ci, child) in it.blocks.iter().enumerate() {
            let k = page::rk(&child.kind);
            let child_gap = page::inner_gap(look.b, prev_kind, k, l.tight);
            prev_kind = Some(k);

            if let Kind::List(ref sub) = child.kind {
                if ci == 0 && child.lines.start > it.line {
                    let head_lines = it.line..child.lines.start;
                    let overlaps = active_lines.is_some_and(|al| head_lines.start < al.end && al.start < head_lines.end);
                    if overlaps {
                        if !*active_rendered {
                            let al = active_lines.cloned().unwrap_or(head_lines);
                            let lctx = ActiveListCtx {
                                indent_acc,
                                indent,
                                marker: Some(preview::list::item_marker(cx, l, it, tone, true).key("marker")),
                            };
                            item_col = item_col.child(active_block_row(v, cx, look, col_width, col_gutter, 0.0, al, None, Some(lctx)));
                            *active_rendered = true;
                        }
                    } else {
                        let marker = preview::list::item_marker(cx, l, it, tone, true).key("marker");
                        let sc_p = sc.clone();
                        let mut head_el = el()
                            .key(v.key(&format!("wysiwym-block:{}", it.line)))
                            .ml(col_gutter + indent_acc)
                            .w((col_width - indent_acc).max(40.0))
                            .min_h(page::line(t, tone.lead))
                            .cursor(rune::Cursor::Text)
                            .on_press(move |s: &mut App, tx: &mut Tx| {
                                s.touch_activity();
                                s.in_view(&sc_p, |s| s.wysiwym_activate_block(head_lines.clone(), CaretPos::EndOfFirstLine, tx));
                            })
                            .child(marker);
                        if para_focus && active_lines.is_some() {
                            head_el = head_el.opacity(0.32);
                        }
                        item_col = item_col.child(head_el);
                    }
                }
                let sub_el = wysiwym_list(
                    v,
                    &inner_cx,
                    &inner_look,
                    sub,
                    inner_tone,
                    active_lines,
                    active_rendered,
                    col_width,
                    col_gutter,
                    inner_indent,
                    only_lines,
                    para_focus,
                );
                item_col = item_col.child(over_neighbours(el().w_full().pt(child_gap).child(sub_el), std::slice::from_ref(child)));
                continue;
            }

            let child_lines = if ci == 0 && child.lines.start > it.line {
                it.line..child.lines.end
            } else {
                child.lines.clone()
            };
            if let Some(only) = only_lines
                && !only.iter().any(|r| child_lines.start < r.end && r.start < child_lines.end)
            {
                continue;
            }
            let click_lines = if let Some(only) = only_lines
                && let Some(sub) = only.iter().find(|r| child_lines.start < r.end && r.start < child_lines.end)
            {
                sub.start.max(child_lines.start)..sub.end.min(child_lines.end)
            } else {
                child_lines.clone()
            };

            if !*active_rendered
                && let Some(al) = active_lines
                && al.end <= child_lines.start
                && al.start >= it.line
            {
                let lctx = ActiveListCtx { indent_acc: inner_indent, indent: 0.0, marker: None };
                item_col = item_col.child(active_block_row(v, cx, look, col_width, col_gutter, child_gap, al.clone(), None, Some(lctx)));
                *active_rendered = true;
            }

            let overlaps = active_lines.is_some_and(|al| child_lines.start < al.end && al.start < child_lines.end);
            if overlaps {
                if !*active_rendered {
                    let al = active_lines.cloned().unwrap_or(child_lines);
                    let lctx = if ci == 0 {
                        ActiveListCtx {
                            indent_acc,
                            indent,
                            marker: Some(preview::list::item_marker(cx, l, it, tone, true).key("marker")),
                        }
                    } else {
                        ActiveListCtx { indent_acc: inner_indent, indent: 0.0, marker: None }
                    };
                    item_col = item_col.child(active_block_row(v, cx, look, col_width, col_gutter, child_gap, al, Some(child), Some(lctx)));
                    *active_rendered = true;
                }
                continue;
            }

            let line = child_lines.start;
            let sc_p = sc.clone();
            let rendered_child = inner_cx.block(child, inner_tone).w(inner_w);
            let mut block_el = if ci == 0 {
                let marker = preview::list::item_marker(cx, l, it, tone, true).key("marker");
                let click_body = el()
                    .key(v.key(&format!("wysiwym-block:{line}")))
                    .w_full()
                    .pl(indent)
                    .cursor(rune::Cursor::Text)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        s.touch_activity();
                        s.in_view(&sc_p, |s| s.wysiwym_activate_block(click_lines.clone(), CaretPos::EndOfFirstLine, tx));
                    })
                    .child(rendered_child);
                el().ml(col_gutter + indent_acc)
                    .w((col_width - indent_acc).max(40.0))
                    .pt(child_gap)
                    .child(click_body)
                    .child(marker)
            } else {
                el().key(v.key(&format!("wysiwym-block:{line}")))
                    .ml(col_gutter + inner_indent)
                    .w(inner_w)
                    .pt(child_gap)
                    .cursor(rune::Cursor::Text)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        s.touch_activity();
                        s.in_view(&sc_p, |s| s.wysiwym_activate_block(click_lines.clone(), CaretPos::EndOfFirstLine, tx));
                    })
                    .child(rendered_child)
            };
            if para_focus && active_lines.is_some() {
                block_el = block_el.opacity(0.32);
            }
            if ci == 0
                && let crate::note_view::ViewScope::Mounted {
                    id: crate::note_view::ViewId::Card(ref cid),
                    ..
                } = sc
            {
                let cid = cid.clone();
                let iline = it.line;
                block_el = block_el.on_layout_tx(move |s: &mut App, rect, tx| {
                    s.canvas_record_block_rect(&cid, iline, rect, tx);
                });
            }
            item_col = item_col.child(over_neighbours(block_el, std::slice::from_ref(child)));
        }
        out = out.child(over_neighbours(item_col, &it.blocks));
    }
    out
}

/// `row` over the ones beside it where `blocks` has a table, whose handles stand half over them
/// (WR-232).
fn over_neighbours(row: El, blocks: &[Block]) -> El {
    fn has_table(blocks: &[Block]) -> bool {
        blocks.iter().any(|bl| match &bl.kind {
            Kind::Table(_) => true,
            Kind::List(l) => l.items.iter().any(|it| has_table(&it.blocks)),
            _ => false,
        })
    }
    if has_table(blocks) { row.paint_order(1) } else { row }
}

/// Whether this is the edit sheet's Edit view, which the sheet scrolls and frames.
fn in_sheet(v: V) -> bool {
    v.view.is_some_and(|sp| sp.id == crate::note_view::ViewId::Sheet)
}

fn wrap_wysiwym(v: V, look: &Look, page_col: El) -> El {
    if v.is_primary() || in_sheet(v) {
        page_col
    } else {
        let sc = v.scope();
        let live_scroll = v.reader().scroll.clone();
        col()
            .key(v.key(crate::reader::SCROLL))
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .fill(look.c.bg)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .on_scroll_offset(move |at| {
                live_scroll.set([at.offset[1], at.max[1], at.viewport[1], at.viewport[0]]);
            })
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.touch_activity();
                s.in_view(&sc, |s| s.wysiwym_activate_trailing(tx));
            })
            .child(page_col)
    }
}

/// Tiny logical font size (`1e-4 pt`) that stays strictly inside Rune's `HIDDEN_SIZE` (`<= 2e-3 px`)
/// at every display scale (`1x`–`4x`), concealing inactive inline Markdown syntax marks in `Mode::Edit`
/// with zero visual advance while keeping the underlying source bytes intact for copy, undo, and editing.
pub(super) const CONCEAL_PT: f32 = 1e-4;

/// Layout context when an active WYSIWYM block sits inside a list item (`ci == 0` with live bullet/
/// checkbox marker, or `ci > 0` indented continuation sub-block), ensuring 0.0 pt horizontal shift.
struct ActiveListCtx {
    indent_acc: f32,
    indent: f32,
    marker: Option<El>,
}

type BlockStyling = (
    Vec<Span>,
    Vec<(usize, usize, Option<Color>)>,
    Vec<LineFill>,
    Vec<LineLayout>,
    Vec<rune::SpanCorner>,
    Vec<rune::SpanStyle>,
    bool,
);

/// Applies sorted non-overlapping concealed byte ranges onto `spans`, keeping output strictly sorted
/// and disjoint with zero-width `CONCEAL_PT` spans. Paired with Rune's default `LineHeightMode::Relative`
/// on `text_input`, each `1e-4 pt` concealed span scales its line height to `~0 pt` so it adds zero
/// vertical height to the line box.
fn apply_conceal_ranges(spans: Vec<Span>, mut conceal: Vec<(usize, usize)>) -> Vec<Span> {
    conceal.retain(|&(a, b)| a < b);
    if conceal.is_empty() {
        return spans;
    }
    conceal.sort_unstable();
    // Merge adjacent/overlapping conceal ranges.
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(conceal.len());
    for (a, b) in conceal {
        if let Some(last) = merged.last_mut()
            && a <= last.1
        {
            last.1 = last.1.max(b);
        } else {
            merged.push((a, b));
        }
    }
    let mut out = Vec::with_capacity(spans.len() + merged.len() * 2);
    let mut ci = 0usize;
    for sp in spans {
        let mut s0 = sp.start as usize;
        let s1 = sp.end as usize;
        if s0 >= s1 {
            continue;
        }
        while ci < merged.len() && merged[ci].1 <= s0 {
            let (ca, cb) = merged[ci];
            out.push(Span { size: Some(CONCEAL_PT), color: Some(Color::TRANSPARENT), ..Span::new(ca, cb) });
            ci += 1;
        }
        let mut k = ci;
        while k < merged.len() && merged[k].0 < s1 {
            let (ca, cb) = merged[k];
            if ca > s0 {
                out.push(Span { start: s0 as u32, end: ca as u32, ..sp.clone() });
            }
            if cb <= s1 {
                out.push(Span { size: Some(CONCEAL_PT), color: Some(Color::TRANSPARENT), ..Span::new(ca, cb) });
                s0 = cb;
                ci = k + 1;
                k += 1;
            } else {
                s0 = s1;
                break;
            }
        }
        if s0 < s1 {
            out.push(Span { start: s0 as u32, end: s1 as u32, ..sp });
        }
    }
    while ci < merged.len() {
        let (ca, cb) = merged[ci];
        out.push(Span { size: Some(CONCEAL_PT), color: Some(Color::TRANSPARENT), ..Span::new(ca, cb) });
        ci += 1;
    }
    out
}

/// `spans` with every other byte of `text`'s worded lines at `size`; a bare `>` keeps the field's.
fn sized(spans: Vec<Span>, text: &str, size: f32) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len() * 2);
    let mut spans = spans.into_iter().peekable();
    let mut at = 0usize;
    for ln in text.split('\n') {
        let end = at + ln.len();
        let bare = writer::quote(ln) == Some(ln.len());
        let mut from = at as u32;
        while let Some(sp) = spans.next_if(|sp| (sp.start as usize) < end) {
            if from < sp.start && !bare {
                out.push(Span { size: Some(size), ..Span::new(from as usize, sp.start as usize) });
            }
            from = sp.end;
            out.push(Span { size: sp.size.or((!bare).then_some(size)), ..sp });
        }
        if (from as usize) < end && !bare {
            out.push(Span { size: Some(size), ..Span::new(from as usize, end) });
        }
        at = end + 1;
    }
    out
}

/// Unified styling, Typora-level inline syntax concealment, and hanging-mark layout for active
/// WYSIWYM blocks, matching Preview (`page.rs` + `ui/preview.rs`) across headings, paragraphs,
/// lists, quotes, code fences, and horizontal rules so flipping between rendered and live-editing
/// causes minimal layout shift.
#[allow(clippy::too_many_arguments)]
fn wysiwym_block_styling(
    text: &str,
    sel: (usize, usize),
    has_list_marker: bool,
    is_list_subblock: bool,
    cell: bool,
    look: &Look,
    ink: &Ink,
    c: &Roles,
    gutter: f32,
    base_style: TextStyle,
    resolves: &dyn Fn(&str) -> bool,
    frame: Option<&EditFrame>,
) -> BlockStyling {
    let b = look.b;
    let q_size = page::quote_size(b);
    let c_size = page::code_size(b);
    let heading_weight = |level: usize| -> f32 { look.heading_weight(level) };

    let mut spans = Vec::new();
    let mut strikes = Vec::new();
    let mut line_fills = Vec::new();
    let mut line_layouts = Vec::new();
    let mut code_corners = Vec::new();
    let mut code_room: Vec<(usize, usize, f32)> = Vec::new();
    let mut tag_room = Vec::new();
    let mut conceal = Vec::new();
    let mut show_preview_marker = false;

    // A framed quote's or alert's words are upright in the drawn block's ink.
    let framed_ink = frame.map(|f| Ink { dim: f.color, ..ink.clone() });
    let mut st = LineState::default();
    let mut at = 0usize;
    let lines: Vec<&str> = text.split('\n').collect();
    let kind = frame.map_or(EditLines::Prose, |f| f.lines);
    // The indent that is no part of the code: a list item's, which the fence has too, or the
    // four spaces that make it code.
    let first_indent = lines[0].len() - lines[0].trim_start().len();
    let code_indent = if kind == EditLines::Indented { first_indent.min(4) } else { first_indent };
    for (i, &ln) in lines.iter().enumerate() {
        let line_end = at + ln.len();
        let in_fence_before = matches!(st.block, LineBlock::Fence(_, _));
        let quote = writer::quote(ln).filter(|_| !in_fence_before && !cell);
        let line_ink = framed_ink.as_ref().filter(|_| quote.is_some()).unwrap_or(ink);
        let (styled, next_st) =
            if cell { (writer::cell(ln, b, line_ink, resolves), st) } else { writer::line(ln, i == 0, st, b, line_ink, resolves) };
        let is_fence_line = in_fence_before || matches!(next_st.block, LineBlock::Fence(_, _));
        let heading = writer::atx(ln).filter(|_| !cell);
        let is_quote = quote.is_some();

        // Match Preview's exact prose heading scale, weight, and line box (PAGE-14).
        let heading_override = heading.map(|(level, _, _)| {
            let (h_size, h_lead) = page::heading_type(b, level);
            (h_size, page::line(h_size, h_lead), heading_weight(level))
        });

        // Conceal inline syntax marks (`**`, `*`, `` ` ``, `[...](url)`, `[[...]]`, `~~`, `==`)
        // on tokens the caret/selection is NOT touching (Typora-level inline granularity).
        let mut concealed_code: Vec<(usize, usize)> = Vec::new();
        if !is_fence_line {
            for tok in &styled.inline_tokens {
                let tok_start = at + tok.full.0;
                let tok_end = at + tok.full.1;
                let touched = sel.0 <= tok_end && sel.1 >= tok_start;
                if !touched {
                    if tok.open.0 < tok.open.1 {
                        conceal.push((at + tok.open.0, at + tok.open.1));
                    }
                    if tok.close.0 < tok.close.1 {
                        conceal.push((at + tok.close.0, at + tok.close.1));
                    }
                    if tok.is_code {
                        concealed_code.push((tok.full.0, tok.full.1));
                    }
                }
            }
        }

        // In list items, keep the Preview bullet/checkbox marker in place and conceal the raw
        // `- ` / `- [ ] ` / `1. ` prefix while the caret is inside the text body; reveal the raw
        // prefix in the gutter only when the caret moves into the prefix itself.
        let mut line_hang = styled.hang;
        if i == 0 && has_list_marker && styled.hang.1 > 0 && !is_fence_line {
            let task_end = crate::md::list_line(ln).and_then(|l| l.task).map_or(0, |t| t.end);
            let pref_end = at + styled.hang.1.max(task_end).min(ln.len());
            if sel.0 >= pref_end {
                conceal.push((at, pref_end));
                line_hang = (0, 0);
                show_preview_marker = true;
            }
        } else if let (Some(q), Some(_)) = (quote, frame) {
            // Likewise a quote's `> `, which hangs beside the bar while a caret stands in it.
            let marks = at..at + q;
            if !marks.contains(&sel.0) && !marks.contains(&sel.1) {
                conceal.push((at, at + q));
                line_hang = (0, 0);
            }
        } else if (is_fence_line || kind == EditLines::Indented) && code_indent > 0 {
            let lead = ln.bytes().take(code_indent).take_while(|&ch| ch == b' ').count();
            let indent = at..at + lead;
            if !indent.contains(&sel.0) && !indent.contains(&sel.1) {
                conceal.push((at, at + lead));
            }
        } else if (is_list_subblock || (has_list_marker && crate::md::list_line(ln).is_none())) && !is_fence_line {
            let lead_ws = ln.bytes().take_while(|&ch| ch == b' ' || ch == b'\t').count();
            // Shown again only while a caret stands in the indent itself.
            let indent = at..at + lead_ws;
            if lead_ws > 0 && !indent.contains(&sel.0) && !indent.contains(&sel.1) {
                conceal.push((at, at + lead_ws));
                if line_hang.1 > 0 {
                    line_hang = (line_hang.0.saturating_sub(lead_ws), line_hang.1.saturating_sub(lead_ws));
                }
            }
        }

        let code_ranges = &styled.code_spans;
        let line_span_start = spans.len();
        for mut sp in styled.spans {
            let local_start = sp.start as usize;
            let local_end = sp.end as usize;
            sp.start += at as u32;
            sp.end += at as u32;
            let in_code = code_ranges.iter().any(|&(cs, ce)| local_start >= cs && local_end <= ce);
            if !is_fence_line && sp.mono && in_code {
                sp.bg = None;
                sp.bg_pad = 0.0;
            }
            if !is_fence_line {
                // A note link that leads nowhere has a faint line under it, as drawn.
                let astray = styled.inline_tokens.iter().any(|t| {
                    let inside = t.open.1 <= local_start && local_end <= t.close.0 && ln[t.open.0..].starts_with("[[");
                    inside && {
                        let (name, _) = crate::md::wiki_parts(&ln[t.open.0 + 2..t.close.0]);
                        !name.is_empty() && !resolves(&name)
                    }
                });
                if astray {
                    sp.underline = Some(c.faint);
                }
            }
            if let Some((h_size, _, h_w)) = heading_override {
                // Inline code keeps the body's code size in a heading (PAGE-75).
                sp.size = Some(if in_code { writer::code_size(b) } else { h_size });
                if sp.weight.is_some() {
                    sp.weight = Some(h_w);
                }
            } else if is_fence_line {
                sp.size = Some(c_size);
                sp.mono = true;
            } else if is_quote && sp.size.is_none() {
                sp.size = Some(frame.map_or(q_size, |f| f.size));
            }
            if is_quote && frame.is_some() {
                sp.italic = styled.inline_tokens.iter().any(|t| {
                    let mark = &ln[t.open.0..t.open.1];
                    t.full.0 <= local_start && local_end <= t.full.1 && matches!(mark, "*" | "_" | "***" | "___")
                });
            }
            spans.push(sp);
        }
        if !is_fence_line {
            let line_px = heading_override.map_or(frame.map_or(base_style.line_height, |f| f.line), |(_, lh, _)| lh);
            for &(a, z) in styled.tags.iter().filter(|t| sel.1 < at + t.0 || at + t.1 < sel.0) {
                spans.retain(|sp| (sp.start as usize, sp.end as usize) != (at + a, at + z));
                seat_tag(at + a, &ln[a..z], look.tag_scale(false, line_px), c, &mut spans, &mut tag_room);
            }
            spans[line_span_start..].sort_by_key(|sp| sp.start);
        }
        if let Some(f) = frame {
            let fence = kind == EditLines::Fenced && (i == 0 || (in_fence_before && matches!(next_st.block, LineBlock::None)));
            if kind != EditLines::Prose && !fence {
                spans.truncate(line_span_start);
                let (a, z) = (at as u32, line_end as u32);
                spans.extend(f.code.iter().filter(|sp| sp.start < z && a < sp.end).map(|sp| Span {
                    start: sp.start.max(a),
                    end: sp.end.min(z),
                    ..*sp
                }));
            }
            // An alert's first line is drawn as its title, and a fence as a rule, unless the
            // caret is there.
            if (fence || (i == 0 && is_quote && ln.contains("[!"))) && !(sel.0 <= line_end && at <= sel.1) {
                for sp in &mut spans[line_span_start..] {
                    sp.color = Some(Color::TRANSPARENT);
                }
            }
            // A bare `>` between two paragraphs is the gap between them.
            if f.gap && quote == Some(ln.len()) {
                conceal.push((at, line_end));
                line_hang = (0, 0);
            }
        }
        if !is_fence_line && look.inline_code_marks {
            let around = heading_override.map_or(frame.map_or(b, |f| f.size), |(h_size, _, _)| h_size);
            let corner_sz = writer::code_size(b);
            for &(cs, ce) in code_ranges {
                let tok = styled.inline_tokens.iter().find(|t| t.is_code && t.full == (cs, ce));
                let tok = tok.filter(|_| concealed_code.contains(&(cs, ce)));
                if let Some(tok) = tok {
                    code_room.extend([tok.open, tok.close].map(|(a, z)| (at + a, at + z, look.code_side(around))));
                }
                // As `Rich::code_corners` insets them over the room at each side.
                let pad = if tok.is_some() { -0.5 } else { 0.0 };
                code_corners.push(preview::inline_code_corner(c, at + cs, at + ce, corner_sz, pad));
            }
        }
        for (sa, sb, col) in styled.strikes {
            strikes.push((sa + at, sb + at, Some(col)));
        }

        if is_quote && frame.is_none() && line_end > at {
            line_fills.push(LineFill::new(at, line_end).left_bar(2.5, crate::roles::mix(c.accent, c.bg, 0.35)));
        }

        let local_spans: Vec<Span> = if line_hang.1 > 0 {
            spans[line_span_start..]
                .iter()
                .map(|s| Span { start: s.start - at as u32, end: s.end - at as u32, ..s.clone() })
                .collect()
        } else {
            Vec::new()
        };
        line_layouts.push(writer::line_layout(ln, line_hang, gutter, base_style, &local_spans));

        st = next_st;
        at = line_end + 1;
    }

    let mut spans = apply_conceal_ranges(spans, conceal);
    // Hidden backticks keep the room the drawn code has at its sides.
    for sp in &mut spans {
        if let Some((a, z, size)) = code_room.iter().find(|r| (r.0, r.1) == (sp.start as usize, sp.end as usize)) {
            sp.mono = true;
            sp.size = Some(size / (z - a) as f32);
        }
    }
    if let Some(f) = frame.filter(|f| f.gap) {
        spans = sized(spans, text, f.size);
    }
    (spans, strikes, line_fills, line_layouts, code_corners, tag_room, show_preview_marker)
}

/// Sets the `#tag` at byte `at` where its badge puts it in the drawn block: the name's letters in
/// the badge's type and place, the `#` in the dot's, so none of them move when the caret leaves
/// the block. A field holds no elements, so the pill itself is only drawn there.
fn seat_tag(at: usize, tag: &str, k: f32, c: &Roles, spans: &mut Vec<Span>, room: &mut Vec<rune::SpanStyle>) {
    let Some((last, _)) = tag.char_indices().next_back() else { return };
    let style = styles::sans(styles::scale::SMALL * k, styles::weight::REGULAR);
    let width = |t: &str| rune::text::measure(t, &[], style, None).0;
    let (before, after) = TAG_PILL_SIDES;
    let span = |a: usize, z: usize, color: Color| Span {
        size: Some(style.size),
        weight: Some(style.weight),
        color: Some(color),
        ..Span::new(at + a, at + z)
    };
    spans.push(span(0, 1, tag_hue_color(c, tag, c.bg)));
    spans.push(span(1, tag.len(), c.readable_dim()));
    let name = width(&tag[1..]);
    let mut set = |a: usize, z: usize, spacing: f32| {
        if a < z {
            room.push(rune::SpanStyle::new(at + a, at + z).family(style.family).letter_spacing(spacing));
        }
    };
    set(0, 1, before * k - width("#") + style.tracking);
    set(1, last, style.tracking);
    set(last, tag.len(), after * k + name.ceil() - name + style.tracking);
}

/// The characters the drawn block has in place of `text`'s own, for the field to draw too: curly
/// quotes, dashes and the like. One that stands for several shows the source while the caret or
/// the selection `sel` touches it, as every other mark does.
fn field_drawn_marks(text: &str, sel: (usize, usize)) -> Vec<(Range<usize>, String)> {
    let mut marks = crate::blocks::drawn_marks(text);
    marks.retain(|(r, _)| r.len() == 1 || sel.1 < r.start || r.end < sel.0);
    marks
}

/// `text` as a field with `drawn` marks draws it, and `spans` over that.
fn as_drawn(text: &str, spans: &[Span], drawn: &[(Range<usize>, String)]) -> (String, Vec<Span>) {
    let mut out = String::with_capacity(text.len() + drawn.len() * 2);
    // Each mark's end in `text`, and in `out`.
    let mut ends = vec![(0usize, 0usize)];
    let mut at = 0;
    for (r, to) in drawn {
        out.push_str(&text[at..r.start]);
        out.push_str(to);
        at = r.end;
        ends.push((at, out.len()));
    }
    out.push_str(&text[at..]);
    let place = |byte: u32| {
        let byte = byte as usize;
        let k = ends.partition_point(|e| e.0 <= byte) - 1;
        let start = drawn.get(k).map_or(text.len(), |(r, _)| r.start);
        (ends[k].1 + byte.min(start) - ends[k].0) as u32
    };
    let spans = spans.iter().map(|sp| Span { start: place(sp.start), end: place(sp.end), ..*sp }).collect();
    (out, spans)
}

/// Estimates the height of the active `text_input` at `width` using the same unified `style`
/// passed to Rune, so image companion frames reserve the exact remaining height.
fn measure_active_input_height(
    text: &str,
    style: TextStyle,
    spans: &[Span],
    width: f32,
) -> f32 {
    let default_lh = style.line_height;
    let mut total = 0.0f32;
    let mut at = 0usize;
    for ln in text.split('\n') {
        let end = at + ln.len();
        let lh = {
            let line_spans: Vec<Span> = spans
                .iter()
                .filter_map(|s| {
                    let s0 = (s.start as usize).max(at);
                    let s1 = (s.end as usize).min(end);
                    (s0 < s1).then(|| Span { start: (s0 - at) as u32, end: (s1 - at) as u32, ..*s })
                })
                .collect();
            let sample = if ln.is_empty() { " " } else { ln };
            let m = rune::text::measure(sample, &line_spans, style, Some(width));
            m.1.max(default_lh)
        };
        total += lh;
        at = end + 1;
    }
    total.max(default_lh)
}

/// Unified base `TextStyle` for the active WYSIWYM block, matching Preview (`ui/preview.rs`) so
/// Rune's text input starts with the exact font size, weight, tracking, OpenType features, and
/// line height of the rendered block it replaces.
fn wysiwym_base_style(look: &Look, block_text: &str, active_block: Option<&Block>, frame: Option<&EditFrame>) -> TextStyle {
    let b = look.b;
    let first_line = block_text.split('\n').next().unwrap_or("");
    if !block_text.contains('\n')
        && let Some((level, _, _)) = writer::atx(first_line)
    {
        let (h_size, h_lead) = page::heading_type(b, level);
        return look.prose_weighted(h_size, look.heading_weight(level), h_lead);
    }
    match active_block.map(|bl| &bl.kind) {
        Some(Kind::Rule) if !block_text.contains('\n') => look.prose(b, look.lead).lh(page::r(b * 1.2)),
        Some(Kind::Code { .. }) => preview::code::type_style(look),
        Some(Kind::Diff { .. }) => look.mono_at(page::code_size(b), 1.5),
        _ => match frame {
            // No line is shorter than the field's own, so the field takes the gap's height and
            // the text its size from its spans.
            Some(f) if f.gap => {
                let style = look.prose(f.size, look.lead);
                let k = f.gap_h / style.line_height;
                // A hair over, so a full line does not come out a hair short and round down.
                TextStyle { size: style.size * k, line_height: f.gap_h + 0.002, ..style }
            }
            Some(f) => look.prose(f.size, look.lead).lh(f.line),
            None => look.prose(b, look.lead),
        },
    }
}

/// The caret's place and the Find matches in a field whose text is at `block_bytes` of the note, so
/// Find works alike across drawn and live text.
fn field_marks(v: V, edit: &TextEdit, block_bytes: Range<usize>, c: &Roles) -> Vec<TextHighlight> {
    let (s, block_text) = (v.s, edit.text.as_str());
    let mut marks = Vec::new();
    let caret = edit.focus.min(block_text.len());
    let at = if caret < block_text.len() {
        Some(caret..caret + block_text[caret..].chars().next().map_or(1, char::len_utf8))
    } else {
        block_text[..caret].chars().next_back().map(|ch| caret - ch.len_utf8()..caret)
    };
    if let Some(r) = at {
        marks.push(TextHighlight::new(r, Color::TRANSPARENT).key(v.key(crate::writer_app::CARET)));
    }

    if v.is_primary() && s.find_query().is_some() {
        let cur = s.reader.find.cur;
        for (k, r) in s.source_matches().into_iter().enumerate() {
            if r.start < block_bytes.start || r.end > block_bytes.end {
                continue;
            }
            let local = (r.start - block_bytes.start)..(r.end - block_bytes.start);
            if local.is_empty() || local.end > block_text.len() {
                continue;
            }
            if k == cur
                && let Some(n) = s.reader.reveal.place_n()
            {
                marks.push(TextHighlight::new(local.clone(), Color::TRANSPARENT).key(crate::reader::place_key(n)));
            }
            marks.push(if k == cur {
                TextHighlight::new(local, c.find_current).color(c.find_current_text).key(crate::reader::FIND_CUR)
            } else {
                TextHighlight::new(local, c.find)
            });
        }
    }
    marks
}

/// The live field ("editor") on the active block's text, or on a table cell's.
#[allow(clippy::too_many_arguments)]
fn live_field(
    v: V,
    edit: &TextEdit,
    style: TextStyle,
    color: Color,
    c: &Roles,
    styling: BlockStyling,
    drawn: Vec<(Range<usize>, String)>,
    marks: Vec<TextHighlight>,
) -> El {
    let (spans, strikes, line_fills, line_layouts, code_corners, tag_room, _) = styling;
    let sc = v.scope();
    let sc_e = sc.clone();
    let sc_c = sc.clone();
    let sc_p = sc.clone();
    let sc_k = sc.clone();
    let sc_l = sc;
    let s = v.s;
    let in_sheet = in_sheet(v);
    // A mark with no width takes no letter spacing either: the prose's would pull the words
    // after a long hidden address back over the space.
    let unspaced: Vec<_> = spans
        .iter()
        .filter(|sp| sp.size == Some(CONCEAL_PT))
        .map(|sp| rune::text::SpanStyle::new(sp.start as usize, sp.end as usize).letter_spacing(0.0))
        .chain(tag_room)
        .collect();
    let input = text_input(edit, style)
        .key(v.key("editor"))
        .w_full()
        .color(color);
    let input = writer_caret(input, c)
        .spellcheck(s.settings().spellcheck)
        .label(if in_sheet { "Edit the block" } else { "Note" })
        .replace_ranges(drawn)
        .spans(spans)
        .span_styles(unspaced)
        .strikes(strikes)
        .span_corners(code_corners)
        .line_fills(line_fills)
        .text_highlights(marks)
        .on_edit(move |s: &mut App| {
            s.editor_accessed = true;
            s.wysiwym_cur_edit_of(&sc_e)
        })
        .on_input_change(move |s: &mut App, tx: &mut Tx| {
            s.in_view(&sc_c, |s| s.wysiwym_sync_from_edit(tx));
        })
        .on_focus_change(|s: &mut App, focused, _| {
            if !focused {
                s.wake_quiet_typing(false);
            }
        })
        .on_window_focus(|s: &mut App, focused, _| {
            if !focused {
                s.wake_quiet_typing(false);
            }
        })
        .on_input_paste(move |s: &mut App, content, tx| {
            if in_sheet { s.sheet_paste(content, tx) } else { s.in_view(&sc_p, |s| s.paste_content(content, tx)) }
        })
        .on_input_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            (in_sheet && super::sheet::on_sheet_key(s, ev, tx)) || s.in_view(&sc_k, |s| on_wysiwym_key(s, ev, tx))
        });
    let input = if in_sheet {
        with_edit_menu(input, crate::sheet::EDITOR)
    } else if v.is_primary() {
        with_edit_menu(input, "editor")
    } else {
        input
    };
    input
        .line_layouts(line_layouts)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.field_laid_out(r, tx)))
}

/// A table with the caret in it: one cell is the field, and the rest stays drawn (WR-231).
fn active_table(v: V, cx: &Cx, look: &Look, t: &crate::blocks::Table, line: usize, edit: &TextEdit, cell: &crate::wysiwym::Cell) -> El {
    let c = &look.c;
    let text = edit.text.as_str();
    let sel = (edit.anchor.min(edit.focus).min(text.len()), edit.anchor.max(edit.focus).min(text.len()));
    let resolves = |t: &str| v.s.names.resolve(t).is_some();
    let field = |(style, align, color): (TextStyle, rune::Align, Color)| {
        let ink = Ink { text: color, ..Ink::new(c) };
        let styling = wysiwym_block_styling(text, sel, false, false, true, look, &ink, c, 0.0, style, &resolves, None);
        let drawn = field_drawn_marks(text, sel);
        let (sample, spans) = as_drawn(text, &styling.0, &drawn);
        let width = rune::text::measure(&sample, &spans, style, None).0;
        let marks = field_marks(v, edit, cell.at.clone(), c);
        Some(preview::table::Field {
            cell: (cell.row, cell.col),
            input: live_field(v, edit, style, color, c, styling, drawn, marks).align(align),
            width,
            height: Box::new(move |w| measure_active_input_height(&sample, style, &spans, w)),
        })
    };
    let tone = Tone::top(c.text, look.b, look.lead);
    preview::table::editable(cx, t, tone, line, field, Some((cell.row, cell.col)))
}

/// Renders the active block's live prose `text_input` ("editor") in-place inside the reading column.
#[allow(clippy::too_many_arguments)]
fn active_block_row(
    v: V,
    cx: &Cx,
    look: &Look,
    width: f32,
    room: f32,
    gap: f32,
    lines: Range<usize>,
    active_block: Option<&Block>,
    list_ctx: Option<ActiveListCtx>,
) -> El {
    let s = v.s;
    let p = v.p;
    let is_primary = v.is_primary();
    let c = &look.c;
    let ink = Ink::new(c);
    let doc_text = v.text();
    let fallback = TextEdit::new("");
    let edit = s.wysiwym_active_edit_of(v.view).unwrap_or(&fallback);
    let block_text = edit.text.as_str();
    let sel = (
        edit.anchor.min(edit.focus).min(block_text.len()),
        edit.anchor.max(edit.focus).min(block_text.len()),
    );
    let head = sel.0 > block_text.find('\n').unwrap_or(block_text.len());
    let (mut text_room, mut text_w, has_list_marker, is_list_subblock, marker_x, marker_el) = match list_ctx {
        Some(lctx) => {
            let total_indent = lctx.indent_acc + lctx.indent;
            let has_m = lctx.marker.is_some();
            (
                room + total_indent,
                (width - total_indent).max(40.0),
                has_m,
                !has_m,
                room + lctx.indent_acc,
                lctx.marker,
            )
        }
        None => (room, width, false, false, room, None),
    };
    let table = active_block.and_then(|bl| match &bl.kind {
        Kind::Table(t) => {
            let cell = s.wysiwym_of(v.view).active.as_ref()?.cell.as_ref()?;
            let look = look.with_width(text_w);
            Some(active_table(v, &cx.with_look(&look), &look, t, bl.lines.start, edit, cell))
        }
        _ => None,
    });
    // The drawn block's own frame stands behind the text, and the text where it was drawn.
    let frame = active_block.filter(|_| table.is_none()).and_then(|bl| {
        let look = look.with_width(text_w);
        cx.with_look(&look).edit_frame(bl, Tone::top(look.c.text, look.b, look.lead), block_text, head)
    });
    let block_w = text_w;
    if let Some(f) = &frame {
        text_room += f.left;
        text_w = (text_w - f.left - f.right).max(40.0);
    }
    let style = wysiwym_base_style(look, block_text, active_block, frame.as_ref());
    let gutter = if block_text.is_empty() { 0.0 } else { hang_gutter(look.b).min(text_room) };
    let resolves = |t: &str| s.names.resolve(t).is_some();
    let (spans, strikes, line_fills, line_layouts, code_corners, tag_room, show_preview_marker) =
        wysiwym_block_styling(
            block_text,
            sel,
            has_list_marker,
            is_list_subblock,
            false,
            look,
            &ink,
            c,
            gutter,
            style,
            &resolves,
            frame.as_ref(),
        );
    let words = active_block.is_none_or(|bl| {
        matches!(bl.kind, Kind::Heading { .. } | Kind::Paragraph { .. } | Kind::List(_) | Kind::Quote { .. } | Kind::Alert { .. })
    });
    let drawn = if words { field_drawn_marks(block_text, sel) } else { Vec::new() };
    let (sample, sample_spans) = as_drawn(block_text, &spans, &drawn);
    let input_h = measure_active_input_height(&sample, style, &sample_spans, text_w);
    let image_companion = active_block.and_then(|bl| cx.wysiwym_image_companion(bl, input_h));

    let marks = field_marks(v, edit, line_bytes(doc_text, &lines), c);
    let styling = (spans, strikes, line_fills, line_layouts, code_corners, tag_room, show_preview_marker);
    let input = live_field(v, edit, style, ink.text, c, styling, drawn, marks).hint("Start writing…", c.ghost);
    let in_sheet = in_sheet(v);

    // Whisper-quiet 2 pt accent rail placed outside the full hanging gutter so it always sits
    // behind (left of) hanging heading marks, list dashes, checkboxes, and quote prefixes without
    // jumping horizontally between blocks.
    let rail_gutter = hang_gutter(look.b).min(room);
    let rail_x = (room - rail_gutter - 10.0).max(4.0);
    let rail = el()
        .key(v.key("wysiwym-active-rail"))
        .pin(Some(rail_x), Some(gap + 2.0), None, Some(2.0))
        .w(2.0)
        .radius(1.0)
        .fill(p.acc.alpha(0.35))
        .inert();

    if let Some(table) = table {
        let host = el().key(v.key("wysiwym-active")).ml(text_room).w(text_w);
        return el()
            .key(v.key(&format!("wysiwym-active-row:{}", lines.start)))
            .w_full()
            .pt(gap)
            .paint_order(1)
            .children((!in_sheet).then_some(rail))
            .child(if is_primary { super::focus::note_box(host) } else { host }.child(table));
    }

    // Less than none where a fence is taller than the room the drawn block has for it.
    let (top, bottom) = frame.as_ref().map_or((0.0, 0.0), |f| (f.top, f.bottom));
    let mut host = col()
        .key(v.key("wysiwym-active"))
        .ml(text_room - gutter)
        .w(text_w + gutter)
        .min_h(frame.as_ref().map_or(0.0, |f| f.min_h))
        .on_press(|_: &mut App| {})
        .children(frame.map(|f| f.back.key("frame").pin(Some(gutter - f.left), Some(0.0), None, Some(0.0)).w(block_w).inert()))
        .child(if is_primary {
            super::focus::note_box(el().w_full().mt(top).mb(bottom)).child(input)
        } else {
            el().w_full().mt(top).mb(bottom).child(input)
        });

    if let Some((companion, target_h)) = image_companion {
        let mut stack = col().w_full().min_h(target_h).child(host);
        if let Some(comp) = companion {
            stack = stack.child(el().ml(text_room).w(text_w).child(comp));
        }
        host = stack;
    }

    let mut row_el = el()
        .key(v.key(&format!("wysiwym-active-row:{}", lines.start)))
        .w_full()
        .pt(gap)
        .children((!in_sheet).then_some(rail))
        .child(host);
    if show_preview_marker
        && let Some(m) = marker_el
    {
        row_el = row_el.child(
            el().pin(Some(marker_x), Some(gap), None, None)
                .child(m),
        );
    }
    row_el
}

fn is_typing_key(ev: &KeyEvent) -> bool {
    if crate::focus::chord(ev) {
        return false;
    }
    matches!(ev.key, Key::Text(_) | Key::Enter | Key::Backspace | Key::Delete | Key::Tab)
}

fn is_motion_or_edit_key(ev: &KeyEvent) -> bool {
    let m = ev.mods;
    match ev.key {
        Key::Text(_) => !m.ctrl && !m.cmd && !m.alt && !m.logo,
        Key::Enter
        | Key::Backspace
        | Key::Delete
        | Key::Tab
        | Key::Left
        | Key::Right
        | Key::Up
        | Key::Down
        | Key::Home
        | Key::End
        | Key::PageUp
        | Key::PageDown => true,
        _ => false,
    }
}

/// Key handler for the live active block `text_input` ("editor") in `Mode::Edit`.
fn on_wysiwym_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.key_moved = true;
    s.wstate.follow = true;
    if is_typing_key(ev) {
        s.quiet_record_typing(tx);
    }
    if matches!(ev.key, Key::Escape) {
        if s.ac_dismiss() {
            return true;
        }
        if s.active_view != crate::note_view::ViewId::Primary {
            s.canvas_escape_from_mounted_editor(tx);
            return true;
        }
        return s.writer_escape(tx);
    }

    // Inline autocomplete popover navigation (`[[`, `#tag`, URLs).
    if s.ac_key(ev, tx) {
        return true;
    }

    // Up and Down keep to the column they started in; any other key starts a new one.
    if !matches!(ev.key, Key::Up | Key::Down) {
        s.wysiwym.goal_x = None;
    }

    if s.table_key(ev, tx) {
        return true;
    }

    // Cross-block and cross-mode Undo / Redo (`Ctrl+Z`, `Ctrl+Shift+Z`, `Ctrl+Y`).
    let primary_mod = (ev.mods.cmd || ev.mods.ctrl) && !ev.mods.alt && !ev.mods.logo;
    if primary_mod {
        let is_z = matches!(&ev.key, Key::Command('z')) || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("z"));
        let is_y = matches!(&ev.key, Key::Command('y')) || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("y"));
        if is_z {
            return s.wysiwym_undo(ev.mods.shift, tx);
        }
        if is_y && !ev.mods.shift {
            return s.wysiwym_undo(true, tx);
        }
    }

    // Plain-text paste (`Ctrl+Shift+V`).
    if (ev.mods.cmd || ev.mods.ctrl)
        && ev.mods.shift
        && !ev.mods.alt
        && !ev.mods.logo
        && (matches!(&ev.key, Key::Command('v')) || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("v")))
    {
        s.paste_plain(tx);
        return true;
    }

    // Ctrl+Home / Ctrl+End jump to the first / last block of the note (or lifted card span, `N3`).
    if (ev.mods.cmd || ev.mods.ctrl) && !ev.mods.alt && !ev.mods.shift && !ev.mods.logo && matches!(ev.key, Key::Home | Key::End) {
        let end = matches!(ev.key, Key::End);
        let doc = s.doc();
        let ranges = editable_ranges(&doc.blocks);
        let target_lines = if let Some(lim) = s.canvas_lifted_edit_range() {
            let allowed: Vec<std::ops::Range<usize>> = ranges
                .iter()
                .filter(|r| r.start < lim.end && lim.start < r.end)
                .map(|r| r.start.max(lim.start)..r.end.min(lim.end))
                .filter(|r| r.start < r.end)
                .collect();
            if end {
                allowed.last().cloned()
            } else {
                allowed.first().cloned()
            }
        } else {
            (if end { ranges.last() } else { ranges.first() }).cloned()
        };
        if let Some(lines) = target_lines {
            let caret = if end { CaretPos::End } else { CaretPos::Start };
            s.wysiwym_activate_block(lines.clone(), caret, tx);
            if let Some(ab) = s.wysiwym.active.as_mut()
                && ab.lines == lines
            {
                let pos = if end { ab.edit.text.len() } else { 0 };
                ab.edit.set_selection(pos, pos);
            }
            let to = if end { s.reader.scroll.get()[1] } else { 0.0 };
            s.travel_commit(to, tx);
        }
        return true;
    }

    // Seamless cross-block navigation on unmodified Up/Down/Left/Right and Backspace at byte 0.
    if ev.mods == rune::Mods::default() {
        match ev.key {
            Key::PageUp | Key::PageDown => {
                s.scroll_page(matches!(ev.key, Key::PageDown), tx);
                return true;
            }
            Key::Up => {
                let editor_key = s.vk("editor");
                if let Some(ed) = s.wysiwym_active_edit()
                    && ed.anchor == ed.focus
                    && tx
                        .input_at_visual_edge(&editor_key, true)
                        .unwrap_or_else(|| caret_on_first_line(&ed.text, ed.focus))
                    && s.wysiwym_step_block(false, true, tx)
                {
                    return true;
                }
            }
            Key::Down => {
                let editor_key = s.vk("editor");
                if let Some(ed) = s.wysiwym_active_edit()
                    && ed.anchor == ed.focus
                    && tx
                        .input_at_visual_edge(&editor_key, false)
                        .unwrap_or_else(|| caret_on_last_line(&ed.text, ed.focus))
                    && s.wysiwym_step_block(true, true, tx)
                {
                    return true;
                }
            }
            Key::Left => {
                if let Some(ed) = s.wysiwym_active_edit()
                    && ed.anchor == 0
                    && ed.focus == 0
                    && s.wysiwym_step_block(false, false, tx)
                {
                    return true;
                }
            }
            Key::Right => {
                if let Some(ed) = s.wysiwym_active_edit()
                    && ed.anchor == ed.text.len()
                    && ed.focus == ed.text.len()
                    && s.wysiwym_step_block(true, false, tx)
                {
                    return true;
                }
            }
            Key::Backspace => {
                if let Some(ed) = s.wysiwym_active_edit()
                    && ed.anchor == 0
                    && ed.focus == 0
                    && s.wysiwym_backspace_at_start(tx)
                {
                    return true;
                }
            }
            Key::Enter => {
                if s.wysiwym_enter(tx) {
                    return true;
                }
            }
            _ => {}
        }
    }

    if is_motion_or_edit_key(ev) {
        s.note_editor_key(tx);
    }
    if ev.key == Key::Enter && ev.mods == (rune::Mods { shift: true, ..Default::default() }) {
        s.writer_shift_enter(tx);
        return true;
    }
    if s.writer_auto_pair_key(ev, tx) {
        return true;
    }

    // Standard writer formatting shortcuts (`Ctrl+B`, `Ctrl+I`, `Ctrl+L`, `Ctrl+Alt+1..6`, etc.).
    let ctx = if s.active_view == crate::note_view::ViewId::Sheet { Ctx::Sheet } else { Ctx::Writer };
    match s.keymap.lookup(ctx, ev).iter().find_map(|a| crate::keys::handler(a.id)) {
        Some(run) => {
            run(s, tx);
            true
        }
        None => false,
    }
}
