//! Lists (BLK-18 to BLK-32): markers hang in the margin at the top level and step in when
//! nested, each centred on the x-height of its item's first line.

use rune::{El, TextStyle, col, el, text};

use super::{Cx, Tone};
use crate::app::App;
use crate::blocks::{Block, Item, Kind, List, Task};
use crate::page::{line, r};
use crate::ui::components::Control;

/// The indent left of each item's body and the vertical gap between items for list `l` in `tone`.
pub(in crate::ui) fn layout_metrics(cx: &Cx, l: &List, tone: Tone) -> (f32, f32, f32, f32) {
    let look = cx.look;
    let t = tone.size;
    let lh = line(t, tone.lead);
    let gap = r(t * 0.55);
    let bx = if look.typeset { r(t * 0.65) } else { crate::page::task_box(t) };
    let numbers = TextStyle::new(t, 400.0).family(look.family).lh(lh).features("'tnum' 1");
    let mut mw = t * 0.9;
    if l.ordered {
        let last = l.items.iter().map(|i| i.number).max().unwrap_or(l.start);
        mw = rune::text::advance(&format!("{last}."), numbers);
    }
    if l.tasks {
        mw = mw.max(bx);
    }
    let mw = mw.ceil();
    let indent = if (l.depth > 0 && l.depth <= 10) || (tone.contained && l.depth == 0) { (mw + gap).max(r(t * 1.5)) } else { 0.0 };
    let item_gap = if l.tight { r(t * 0.3) } else { r(t * 0.75) };
    (mw, gap, indent, item_gap)
}

/// Builds the positioned marker element (bullet, ordered numeral, or clickable task checkbox)
/// for list item `it` inside list `l`. Shared by Preview (`list`) and WYSIWYM (`ui::wysiwym`).
/// With `ticks` a click on the checkbox ticks it.
pub(in crate::ui) fn item_marker(cx: &Cx, l: &List, it: &Item, tone: Tone, ticks: bool) -> El {
    let look = cx.look;
    let c = &look.c;
    let t = tone.size;
    let lh = line(t, tone.lead);
    let bx = if look.typeset { r(t * 0.65) } else { crate::page::task_box(t) };
    let numbers = if look.typeset {
        TextStyle::new(t, 400.0).family(look.family).lh(lh).features("'lnum' 1, 'tnum' 1")
    } else {
        TextStyle::new(t, 400.0).family(look.family).lh(lh).features("'tnum' 1")
    };
    let (mw, gap, indent, item_gap) = layout_metrics(cx, l, tone);
    // The marker box's left edge, from the item's text edge (negative: in the margin).
    let mx = indent - gap - mw;
    let base = look.baseline(t, lh);
    let yc = look.bullet_mid(t, lh);
    let done = it.task == Task::Done;
    match it.task {
        Task::None if l.ordered => text(format!("{}.", it.number)).font(numbers).color(c.readable_dim()).align(rune::Align::End).w(mw).pin(Some(mx), Some(0.0), None, None),
        Task::None => match l.depth % 3 {
            0 => {
                let d = if look.typeset { r(t * 0.28) } else { r(t * 0.34) };
                let fill = if look.typeset { c.strong.alpha(0.78) } else { c.dim };
                el().size(d, d)
                    .radius(d / 2.0)
                    .fill(fill)
                    .pin(Some(mx + mw - r(t * 0.12) - d), Some(crate::theme::px(yc - d / 2.0)), None, None)
            }
            1 => {
                let d = if look.typeset { r(t * 0.30) } else { r(t * 0.36) };
                let stroke = if look.typeset { 1f32.max(r(t / 16.0)) } else { 1f32.max(r(t / 14.0)) };
                let edge = if look.typeset { c.dim } else { c.faint };
                el().size(d, d)
                    .radius(d / 2.0)
                    .border(stroke, edge)
                    .pin(Some(mx + mw - r(t * 0.12) - d), Some(crate::theme::px(yc - d / 2.0)), None, None)
            }
            _ => {
                let (w, h) = if look.typeset {
                    (r(t * 0.42), 1f32.max(r(t / 16.0)))
                } else {
                    (r(t * 0.42), 1.5f32.max(r(t / 10.0)))
                };
                let fill = if look.typeset { c.dim } else { c.faint };
                el().size(w, h)
                    .radius(h / 2.0)
                    .fill(fill)
                    .pin(Some(mx + mw - r(t * 0.1) - w), Some(crate::theme::px(yc - h / 2.0)), None, None)
            }
        },
        _ => {
            // The drawn box sits flush on the first line's baseline (matching LaTeX `\square`
            // in Typeset and cap-height proportion in regular mode) inside a >= 24 pt wide
            // hit target clamped vertically to the row stride (BLK-32).
            let (hit_w, hit_h) = task_hit(t, lh, item_gap);
            let pad_x = (hit_w - bx) / 2.0;
            let pad_y = (hit_h - bx) / 2.0;
            let b = if look.typeset {
                crate::ui::components::checkbox_box_typeset(cx.v.p, done, bx)
            } else {
                let scale = bx / crate::ui::components::CheckboxSize::Sm.box_px();
                crate::ui::components::checkbox_box_sized(
                    cx.v.p,
                    done,
                    crate::ui::components::CheckboxSize::Sm,
                    scale,
                )
            };
            let line_no = it.line;
            let lbl = task_label(it);
            let mut hit = el()
                .size(hit_w, hit_h)
                .radius(if look.typeset { 2.0 } else { 4.0 })
                .center()
                .hover_group()
                .hover_motion(rune::Anim::INSTANT, rune::Anim::INSTANT)
                .role("checkbox")
                .checked(done)
                .label(lbl);
            if ticks {
                let sc = cx.v.scope();
                hit = crate::ui::components::Highlight::chrome(cx.v.p, crate::ui::tokens::Zone::Page).apply(
                    crate::ui::focus::stop(hit)
                        .cursor(rune::Cursor::Pointer)
                        .keeps_text_selection()
                        .preserve_focus_on_press(true)
                        .control(move |s: &mut App, _| {
                            s.in_view(&sc, |s| s.toggle_task(line_no, !done));
                        }),
                );
            }
            let box_y = crate::theme::px(base - bx);
            let top_y = box_y - pad_y;
            hit.child(b).pin(Some(mx + mw - bx - pad_x), Some(top_y), None, None)
        }
    }
}

pub(super) fn list(cx: &Cx, l: &List, tone: Tone) -> El {
    let look = cx.look;
    let c = &look.c;
    let t = tone.size;
    let (_, _, indent, item_gap) = layout_metrics(cx, l, tone);
    let mut out = col().w_full().gap(item_gap).role("list");
    for it in &l.items {
        if let Some(sp) = cx.v.view {
            if let Some(only) = &sp.only_lines
                && !only.iter().any(|r| it.line >= r.start && it.line < r.end)
            {
                continue;
            }
            if let Some((_, excerpt, target_id)) = sp
                .lifted_out
                .iter()
                .find(|(r, _, _)| it.line >= r.start && it.line < r.end)
            {
                let target_c = target_id.clone();
                out = out.child(
                    el().key(cx.v.key(&format!("lifted-item:{}", it.line)))
                        .w_full()
                        .pl(indent)
                        .child(
                            text(format!("↗ {excerpt} is out on the canvas"))
                                .w_full()
                                .font(look.prose(r(t * 0.92), tone.lead).italic())
                                .color(c.faint)
                                .wrap(),
                        )
                        .cursor(rune::Cursor::Pointer)
                        .on_press(move |s: &mut App| s.canvas_focus_card(&target_c)),
                );
                continue;
            }
        }
        let done = it.task == Task::Done;
        let marker = item_marker(cx, l, it, tone, cx.selectable);
        // A done item's text is dim (BLK-31).
        let inner = if done { Tone { color: c.dim, ..tone } } else { tone };
        let inner_look = super::Look { width: (look.width - indent).max(40.0), ..*look };
        let inner_cx = Cx { look: &inner_look, ..*cx };
        let body = inner_cx.stack(&it.blocks, inner, l.tight).key("body").w_full().pl(indent);
        let mut item_el = el().key(format!("li-{}", it.line)).w_full().child(body).child(marker.key("marker"));
        if let Some(sp) = cx.v.view
            && let crate::note_view::ViewId::Card(ref cid) = sp.id
        {
            let cid = cid.clone();
            let iline = it.line;
            item_el = item_el.on_layout_tx(move |s: &mut App, rect, tx| {
                s.canvas_record_block_rect(&cid, iline, rect, tx);
            });
        }
        out = out.child(item_el);
    }
    out
}

/// Descriptive accessible label for a task checkbox from its item text (`WORDSEL`).
fn task_label(it: &Item) -> String {
    fn collect(blocks: &[Block], out: &mut String) {
        for b in blocks {
            match &b.kind {
                Kind::Paragraph { runs } => {
                    for run in runs {
                        if run.br {
                            out.push(' ');
                        } else {
                            out.push_str(&run.t);
                        }
                    }
                }
                Kind::Heading { text, .. } => out.push_str(text),
                _ => continue,
            }
            if !out.trim().is_empty() {
                break;
            }
        }
    }
    let mut out = String::new();
    collect(&it.blocks, &mut out);
    let t = out.trim();
    if t.is_empty() { "Task".to_string() } else { t.to_string() }
}

/// Hit target dimensions `(width, height)` for a task checkbox at text size `t`, line box `lh`,
/// and inter-item `item_gap` (BLK-32). Width stays `>= 24 pt`; height clamps to the row stride
/// `floor(lh + item_gap)` so adjacent zoomed-out task targets never overlap vertically.
pub(super) fn task_hit(t: f32, lh: f32, item_gap: f32) -> (f32, f32) {
    let bx = r(t * 0.9);
    let w = (bx + r(t * 0.5)).max(24.0);
    let h = w.min((lh + item_gap).floor()).max(bx);
    (w, h)
}
