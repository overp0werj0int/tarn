//! A4 Dense Kanban layout (`board::Layout::Dense`):
//! "Twice the board per screen. Every task is one 28 pt line; the selected one opens in place."
//!
//! Supports both Columns mode (adjacent `236 pt` hairline-separated columns, no column panel or
//! resting card boxes, per-column `2 pt` full-width WIP rail, `28 pt` single-line rows that open
//! in place on selection) and Swimlanes mode (true hairline matrix with sticky `144 pt` left tag
//! gutter and compact count rows when collapsed).

use std::collections::HashSet;

use rune::{Cursor, Drag, El, ScrollSpec, SurfaceFit, Transition, Tx, col, el, icon, row, text};

use super::column::{
    board_undo_row_el, composer_el, head_count, held_card_host, new_column_el, new_column_header_box,
};
use super::drag::{col_slot_el, col_slot_space_el, slot_el, slot_space_el};
use super::swimlanes::{SwimlaneDrag, SwimlaneMetrics};
use super::{
    CARD_GAP, COL_FADE, RenderCtx, bind_col_scroll, card_body_style, card_text_style, empty_board, find_marks,
    find_marks_from, held_col_host,
};
use super::super::components::{
    Button, CheckboxSize, IconButton, IconButtonSize, ProgressCircleSize, RailTick, RailTicksSize, TagBadge,
    checkbox_box_sized, checkbox_control, column_progress_color, compact_progress_bar, compact_progress_bar_with_key,
    drop_zone, progress_circle, progress_circle_labeled, progress_circle_toggle, progress_pct_label, rail_ticks,
    segmented_progress_rail_full, selection_overlay, status_dot, tag_hue_color, task_progress_color,
};
use super::super::icons;
use super::super::map as ui_map;
use super::super::preview::{Pic, Tone};
use super::super::styles;
use super::super::tokens::{Zone, border, radius, size, space};
use crate::app::App;
use crate::blocks::Task;
use crate::board::{self, Card, CardMark, Column, SlotParent, Swimlane};
use crate::board_app::{LANES_SCROLL_ID, card_key, col_key, head_key};
use crate::map::NodeId;
use crate::page;

/// Width of a folded column rail in A4 Dense (`32 pt`).
const DENSE_RAIL_W: f32 = 32.0;
/// Width of the sticky left tag gutter in A4 Dense Swimlanes (`144 pt` — fits `114 pt` compact
/// progress bar + gutter padding with zero clipping).
const LANE_GUTTER_W: f32 = 144.0;
/// Shared horizontal inner padding for dense column headers, WIP bars, cards, empty rows, and
/// collapsed swimlane count cells (`10 pt`), keeping all content aligned on one vertical grid.
const DENSE_ROW_PX: f32 = space::PX_10;
/// Maximum vertical name length on a folded rail before ellipsis.
const RAIL_NAME_MAX: f32 = 200.0;

pub(super) fn dense_board_row(
    rc: &RenderCtx,
    model: &board::Board,
    lanes: Option<&[Swimlane]>,
    folded_cols: &HashSet<NodeId>,
    folded_lanes: &HashSet<String>,
    drag: SwimlaneDrag,
    metrics: SwimlaneMetrics,
) -> El {
    if let Some(lanes) = lanes {
        dense_swimlanes_row(rc, model, lanes, folded_cols, folded_lanes, drag, metrics)
    } else {
        dense_columns_row(rc, model, folded_cols, drag, metrics)
    }
}

fn mark_icon(mark: CardMark) -> &'static rune::Icon {
    match mark {
        CardMark::Table => &icons::TABLE,
        CardMark::Code => &icons::CODE,
        CardMark::Diagram => &icons::DIAGRAM,
        CardMark::Image => &icons::IMAGE,
        CardMark::Quote => &icons::QUOTE,
    }
}

fn col_stage_circle(rc: &RenderCtx, model: &board::Board, ci: usize, col_data: &Column) -> (f32, rune::Color) {
    let hid = col_data.key_id(rc.t);
    let is_done = rc.done_col_heading == Some(hid);
    let label = &rc.t.nodes[col_data.heading].label;
    let frac = board::column_stage_fraction(ci, model.columns.len(), is_done);
    let col = column_progress_color(&rc.cx.look.c, label, is_done, rc.cx.look.c.bg);
    (frac, col)
}

/// Dense column header (`32 pt`, `key: head_key(hid)`): deterministic-color stage `ProgressCircle`,
/// bold `12 pt` title, and hover-revealed `+` add button.
fn dense_column_header(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    selected: bool,
    _visible_count: usize,
) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let hid = n.id;
    let h_key = rc.key(&head_key(hid));
    let (stage_frac, stage_col) = col_stage_circle(rc, model, ci, col_data);
    let hover_anim = rc.hover_anim();
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, hid) && !rc.holding;

    let sz = page::r(b * 0.86);
    let title_st = styles::ui(sz, styles::weight::SEMIBOLD, page::line(sz, 1.35));
    let mut rich = ui_map::label(rc.cx, n, title_st, c.strong);
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, col_data.heading);
    }
    let title = rich.el(title_st, c.strong, None).focusable(false).truncate().shrink().min_w(0.0);

    let add_btn = (rc.editable && !rc.holding).then(|| {
        let sc_add = rc.scope();
        IconButton::new(
            rc.v.p,
            rc.key(&format!("board-add:{hid}")),
            &icons::PLUS,
            format!("Add task to {}", n.label),
        )
        .size(IconButtonSize::Sm)
        .zone(Zone::Page)
        .cursor_pointer(true)
        .group_opacity(0.0, 1.0)
        .on_press_pointer(move |s: &mut App, tx| s.in_view(&sc_add, |s| s.board_new_card(hid, tx)))
    });

    let sc_hl = rc.scope();
    let mut head_row = row()
        .key(h_key)
        .w_full()
        .h(32.0)
        .px(DENSE_ROW_PX)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::CONTROL)
        .focus_selected(selected || multi_selected)
        .role("group")
        .label(n.label.clone())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx)))
        .child(progress_circle_labeled(
            rc.key(&format!("board-col-circle:{hid}")),
            progress_pct_label(stage_frac),
            stage_frac,
            stage_col,
            ProgressCircleSize::Md,
        ))
        .child(title)
        .child(el().grow(1.0))
        .children(add_btn);

    if !rc.holding {
        head_row = head_row.hover_group().hover_motion(hover_anim, hover_anim);
        if !selected {
            head_row = head_row.hover(c.hover);
        }
    }
    if selected && !rc.holding {
        head_row = head_row.paint_order(10);
    }
    if multi_selected {
        let (bw, ba) = if !selected { (1.5, 0.75) } else { (1.0, 0.45) };
        head_row = head_row.child(selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{hid}")),
            radius::CONTROL,
            bw,
            ba,
        ));
    }

    let sc_p = rc.scope();
    let sc_dp = rc.scope();
    let sc_sp = rc.scope();
    let sc_dr = rc.scope();
    el().key(rc.key(&format!("board-head-host:{hid}")))
        .w_full()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(hid, true, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(hid, true, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| {
            s.in_view(&sc_sp, |s| s.board_column_menu(hid, Some((at.x, at.y)), tx))
        })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_col_drag(hid, d, tx)))
        .child(head_row)
}

/// Per-column WIP rail beneath the column header (`board-dense-wip:{hid}`), with `6 pt` clear
/// air above so the header focus outline never steps on the rail.
fn dense_wip_bar(rc: &RenderCtx, col_data: &Column, col_w: f32) -> El {
    let hid = col_data.key_id(rc.t);
    let visible = col_data.filtered_cards(rc.t, rc.filters);
    let done = visible
        .iter()
        .filter(|card| board::task_state(rc.t, card.node) == Some(Task::Done))
        .count();
    let total = visible.len();
    let track_w = (col_w - 2.0 * space::PX_6 - 2.0 * DENSE_ROW_PX).max(32.0);
    el().key(rc.key(&format!("board-dense-wip:{hid}")))
        .w_full()
        .px(DENSE_ROW_PX)
        .pt(space::PX_6)
        .pb(space::PX_8)
        .child(segmented_progress_rail_full(
            rc.v.p,
            rc.key(&format!("board-dense-wip-rail:{hid}")),
            done,
            total,
            track_w,
        ))
}

/// Folded column hairline rail (`w(32.0)`) for A4 Dense.
fn dense_rail_el(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    settling: bool,
    compact_header: bool,
) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let hid = n.id;
    let (stage_frac, status_col) = col_stage_circle(rc, model, ci, col_data);
    let hover_anim = rc.hover_anim();
    let selected = rc.sel == Some(hid) && !settling;
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, hid) && !rc.holding;
    let is_drop = rc.slot.is_some_and(|sl| sl.parent == SlotParent::Column(ci));
    let cards_lbl = match col_data.cards.len() {
        1 => "1 card".to_string(),
        k => format!("{k} cards"),
    };

    let visible_cards = col_data.filtered_cards(t, rc.filters);
    let visible_n = visible_cards.len();
    let total = col_data.cards.len();
    let count_text = if visible_n == total {
        total.to_string()
    } else {
        format!("{visible_n}/{total}")
    };

    let sc_hl = rc.scope();
    let sc_cl = rc.scope();
    let mut face = if compact_header {
        row()
            .key(rc.key(&format!("board-folded-col:{hid}")))
            .w_full()
            .h(48.0)
            .center()
            .radius(radius::CONTROL)
            .focus_selected(selected || multi_selected)
            .role("group")
            .label(format!("{}, {cards_lbl}, folded", n.label))
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx)))
            .child(progress_circle_labeled(
                rc.key(&format!("board-col-circle:{hid}")),
                progress_pct_label(stage_frac),
                stage_frac,
                status_col,
                ProgressCircleSize::Md,
            ))
    } else {
        let ticks_data: Vec<RailTick> = visible_cards
            .iter()
            .map(|card| {
                let cid = t.nodes[card.node].id;
                RailTick {
                    key: rc.key(&format!("board-folded-tick:{cid}")),
                    done: board::task_state(t, card.node) == Some(Task::Done),
                    selected: rc.sel == Some(cid) || rc.v.s.board_is_multi_selected_of(rc.v.view, cid),
                }
            })
            .collect();
        let ticks = rail_ticks(
            c,
            rc.key(&format!("board-folded-ticks:{hid}")),
            &ticks_data,
            RailTicksSize::Sm,
        );
        let sz = page::r(b * 0.86);
        let st = styles::ui(sz, styles::weight::SEMIBOLD, page::line(sz, 1.3));
        let mut rich = ui_map::label(rc.cx, n, st, c.strong);
        if let Some(f) = rc.find {
            rich.marks = find_marks(c, &rich.text, f, col_data.heading);
        }
        let lh = st.line_height.max(st.size * 1.25);
        let len = (rune::text::measure(&rich.text, &rich.spans, st, None).0.ceil() + 2.0).min(RAIL_NAME_MAX);
        let vname = rich
            .el(st, c.strong, None)
            .focusable(false)
            .truncate()
            .size(len, lh)
            .pin(Some((lh - len) * 0.5), Some((len - lh) * 0.5), None, None)
            .rotate(std::f32::consts::FRAC_PI_2);
        col()
            .key(rc.key(&format!("board-folded-col:{hid}")))
            .w_full()
            .py(space::PX_8)
            .gap(space::PX_8)
            .items_center()
            .radius(radius::CONTROL)
            .focus_selected(selected || multi_selected)
            .role("group")
            .label(format!("{}, {cards_lbl}, folded", n.label))
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx)))
            .child(progress_circle_labeled(
                rc.key(&format!("board-col-circle:{hid}")),
                progress_pct_label(stage_frac),
                stage_frac,
                status_col,
                ProgressCircleSize::Md,
            ))
            .child(head_count(rc, count_text).key(rc.key(&format!("board-folded-count:{hid}"))))
            .children(ticks)
            .child(el().key(rc.key(&format!("board-folded-name:{hid}"))).size(lh, len).child(vname))
    };

    if !rc.holding && !selected && !is_drop {
        face = face.hover(c.hover).hover_motion(hover_anim, hover_anim);
    }

    let bounds_marker = el()
        .key(rc.key(&if settling {
            format!("board-col-seat:{hid}")
        } else {
            col_key(hid)
        }))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_col_laid_out(hid, r, tx)));

    let drop_ring = is_drop.then(|| {
        drop_zone(rc.v.p, rc.key(&format!("board-folded-drop:{hid}")), radius::CONTROL, 0.06, 0.75)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
    });
    let multi_ring = multi_selected.then(|| {
        let (bw, ba) = if selected { (1.0, 0.45) } else { (1.5, 0.75) };
        selection_overlay(rc.v.p, rc.key(&format!("board-multi-sel:{hid}")), radius::CONTROL, bw, ba)
    });

    let sc_pr = rc.scope();
    let sc_mn = rc.scope();
    let sc_dr = rc.scope();
    let host_key = rc.key(&if settling {
        format!("board-col-seat-host:{hid}")
    } else {
        format!("board-col-host:{hid}")
    });
    let mut host = el()
        .key(host_key)
        .w(DENSE_RAIL_W)
        .child_exit(Transition::none())
        .child(
            el().key(rc.key(&format!("board-head-host:{hid}")))
                .w(DENSE_RAIL_W)
                .cursor(Cursor::Pointer)
                .help(format!("Unfold {}", n.label))
                .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_pr, |s| s.board_click_rail(hid, tx)))
                .on_secondary_press(move |s: &mut App, at, tx| {
                    s.in_view(&sc_mn, |s| s.board_column_menu(hid, Some((at.x, at.y)), tx))
                })
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                    s.in_view(&sc_dr, |s| s.board_col_drag(hid, d, tx))
                })
                .child(bounds_marker)
                .child(face)
                .children(drop_ring)
                .children(multi_ring),
        );
    if settling {
        host = host.opacity(0.0);
    }
    if !compact_header && rc.fold_gliding(hid) {
        host = host.clip_rounded(radius::CONTROL);
    }
    host
}

/// Clickable `ProgressCircle` toggle inside a dense task row, reflecting both direct task
/// completion (`- [x]`) and subtask progress (`done / total`) independently of column stage.
fn dense_card_circle(rc: &RenderCtx, card: &Card, checked: bool, sz: ProgressCircleSize) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let cid = t.nodes[card.node].id;
    let (sub_done, sub_total) = if card.subtasks.is_empty() {
        (0, 0)
    } else {
        let dots = card.subtask_dots(t);
        (dots.iter().filter(|&&d| d).count(), dots.len())
    };
    let frac = board::card_progress_fraction(checked, sub_done, sub_total);
    let col = task_progress_color(c, frac, c.bg);
    let aria = if checked {
        "Done".to_string()
    } else if sub_total > 0 {
        format!("{sub_done} of {sub_total} subtasks done")
    } else {
        "Open".to_string()
    };
    let tip = if checked { "Mark not done" } else { "Mark done" };
    let sc = rc.scope();
    progress_circle_toggle(
        c,
        rc.key(&format!("board-dense-toggle:{cid}")),
        frac,
        col,
        sz,
        aria,
        tip,
        rc.editable && !rc.holding,
        rc.hover_anim(),
        move |s: &mut App, tx: &mut Tx| s.in_view(&sc, |s| s.board_toggle_task(cid, tx)),
    )
}

/// One task in A4 Dense: a `28 pt` single-line row at rest, expanding in place when selected (or
/// when one of its subtasks is selected).
fn dense_card_el(
    rc: &RenderCtx,
    card: &Card,
    col_id: u64,
    lane: Option<&str>,
    col_w: f32,
) -> El {
    let t = rc.t;
    let cid = t.nodes[card.node].id;
    let settling = rc.settling_card == Some(cid);
    let open_in_place =
        !settling && rc.sel.is_some_and(|sid| sid == cid || card.find_by_id(t, sid).is_some());

    if open_in_place {
        dense_card_open(rc, card, col_id, lane, col_w)
    } else {
        dense_card_compact(rc, card, col_id, lane, settling)
    }
}

/// Compact `28 pt` single-line unselected task row (`board-card:{cid}`).
fn dense_card_compact(
    rc: &RenderCtx,
    card: &Card,
    col_id: u64,
    lane: Option<&str>,
    settling: bool,
) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let i = card.node;
    let n = &t.nodes[i];
    let cid = n.id;
    let checked = board::task_state(t, i) == Some(Task::Done);
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, cid) && !rc.holding && !settling;
    let hover_anim = rc.hover_anim();

    let mut face = board::card_face(t, card);
    if let Some(lane) = lane {
        face.tags.retain(|tg| !tg.eq_ignore_ascii_case(lane));
    }

    let st = card_text_style(b, rc.cx.look.family);
    let ink = if checked { c.dim } else { c.text };
    let mut rich = rc.cx.rich(&face.title, Tone::top(ink, st.size, 1.35));
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, i);
    }
    let title_el = rich
        .el(st, ink, None)
        .key(rc.key(&format!("board-card-title:{cid}")))
        .focusable(false)
        .truncate()
        .grow(1.0)
        .shrink()
        .min_w(0.0);

    let mut indicators = row().gap(space::PX_6).center_y();
    let mut has_ind = false;

    if !card.subtasks.is_empty() {
        let dots = card.subtask_dots(t);
        let done_n = dots.iter().filter(|&&d| d).count();
        let total_n = dots.len();
        indicators = indicators.child(
            row()
                .key(rc.key(&format!("board-dots:{cid}")))
                .center_y()
                .label(format!("{done_n} of {total_n} subtasks done"))
                .child(text(format!("{done_n}/{total_n}")).font(styles::tabular(styles::small())).color(c.faint)),
        );
        has_ind = true;
    }

    if face.image.is_some() {
        indicators = indicators.child(
            el().key(rc.key(&format!("board-mark:{cid}:image")))
                .label("Image")
                .child(icon(&icons::IMAGE, 11.0).color(c.faint)),
        );
        has_ind = true;
    }
    for &mark in &face.marks {
        if mark == CardMark::Image && face.image.is_some() {
            continue;
        }
        indicators = indicators.child(
            el().key(rc.key(&format!("board-mark:{cid}:{}", mark.key())))
                .label(mark.name())
                .child(icon(mark_icon(mark), 11.0).color(c.faint)),
        );
        has_ind = true;
    }

    if !face.tags.is_empty() {
        let mut dots_row = row().key(rc.key(&format!("board-card-tags:{cid}"))).gap(space::PX_4).center_y();
        for tg in face.tags.iter().take(3) {
            dots_row = dots_row.child(status_dot(tag_hue_color(c, tg, c.bg)));
        }
        indicators = indicators.child(dots_row);
        has_ind = true;
    }

    let key = rc.key(&if settling {
        format!("board-card-seat:{cid}")
    } else {
        card_key(cid)
    });
    let sc_l = rc.scope();
    let mut row_el = row()
        .key(key)
        .w_full()
        .h(size::CONTROL_PANEL)
        .px(DENSE_ROW_PX)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::CONTROL)
        .role("listitem")
        .label(n.label.clone())
        .focus_selected(multi_selected && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.board_card_laid_out(cid, col_id, r, tx)))
        .child(dense_card_circle(rc, card, checked, ProgressCircleSize::Sm))
        .child(title_el);
    if has_ind {
        row_el = row_el.child(indicators);
    }
    if multi_selected {
        row_el = row_el.child(selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{cid}")),
            radius::CONTROL,
            1.5,
            0.75,
        ));
    }
    if settling {
        row_el = row_el.opacity(0.0);
    } else {
        let sc_hv = rc.scope();
        row_el = row_el.on_hover_change(move |s: &mut App, inside, tx| {
            s.in_view(&sc_hv, |s| s.board_hover_card(cid, inside, tx))
        });
        if !rc.holding {
            row_el = row_el.hover(c.hover).hover_motion(hover_anim, hover_anim);
        }
    }

    let host_key = rc.key(&if settling {
        format!("board-card-seat-host:{cid}")
    } else {
        format!("board-card-host:{cid}")
    });
    let sc_p = rc.scope();
    let sc_dp = rc.scope();
    let sc_sp = rc.scope();
    let sc_dr = rc.scope();
    el().key(host_key)
        .w_full()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(cid, false, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(cid, false, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| {
            s.in_view(&sc_sp, |s| s.board_card_menu(cid, Some((at.x, at.y)), tx))
        })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(cid, d, tx)))
        .child(row_el)
}

/// Selected task opened in place inside `board-card:{cid}` (framed cleanly by `board-selection`
/// `Highlight::spatial`): full wrapping bold title + indented excerpt, image strip, unified tag
/// pills, and directly visible interactive subtask rows.
fn dense_card_open(
    rc: &RenderCtx,
    card: &Card,
    col_id: u64,
    lane: Option<&str>,
    col_w: f32,
) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let i = card.node;
    let n = &t.nodes[i];
    let cid = n.id;
    let checked = board::task_state(t, i) == Some(Task::Done);
    let selected = rc.sel == Some(cid);
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, cid) && !rc.holding;

    let mut face = board::card_face(t, card);
    if let Some(lane) = lane {
        face.tags.retain(|tg| !tg.eq_ignore_ascii_case(lane));
    }

    let title_sz = page::r(b * 0.94);
    let title_st = styles::ui(title_sz, styles::weight::SEMIBOLD, page::line(title_sz, 1.38));
    let ink = if checked { c.dim } else { c.text };
    let mut rich = rc.cx.rich(&face.title, Tone::top(ink, title_st.size, 1.38));
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, i);
    }
    let title_hits = rc.find.map_or(0, |f| f.matcher.find_ranges(&rich.text).len());
    let title_el = rich
        .el(title_st, ink, None)
        .key(rc.key(&format!("board-card-title:{cid}")))
        .focusable(false)
        .wrap_anywhere()
        .grow(1.0)
        .shrink()
        .min_w(0.0);

    let top_row = row()
        .w_full()
        .gap(space::PX_8)
        .items_start()
        .child(el().pt(1.0).child(dense_card_circle(rc, card, checked, ProgressCircleSize::Sm)))
        .child(title_el);

    let body_w = (col_w - 2.0 * space::PX_6 - 2.0 * DENSE_ROW_PX - 26.0).max(80.0);
    let mut body = col().w_full().pl(26.0).gap(space::PX_6).mt(space::PX_4);
    let mut has_body = false;

    if !face.body.is_empty() {
        let bst = card_body_style(b);
        let mut brich = rc.cx.rich(&face.body, Tone::top(c.dim, bst.size, 1.4));
        if let Some(f) = rc.find {
            brich.marks = find_marks_from(c, &brich.text, f, i, title_hits);
        }
        let body_el = brich
            .el(bst, c.dim, None)
            .key(rc.key(&format!("board-card-body:{cid}")))
            .focusable(false)
            .wrap_anywhere()
            .w_full()
            .min_w(0.0);
        let entry = if face.quote {
            row()
                .key(rc.key(&format!("board-card-quote:{cid}")))
                .w_full()
                .items_stretch()
                .gap(space::PX_8)
                .child(el().w(space::PX_2).radius(1.0).fill(c.hairline))
                .child(body_el.grow(1.0).min_w(0.0))
        } else {
            body_el
        };
        body = body.child(entry);
        has_body = true;
    }

    if let Some(img) = face.image.as_ref() {
        let pic = match rc.cx.pic(img) {
            Pic::Ready(pic) => Some(Some(pic.pixels().clone())),
            Pic::Loading => Some(None),
            Pic::Missing(_) => None,
        };
        if let Some(pixels) = pic {
            let strip = el()
                .key(rc.key(&format!("board-card-image:{cid}")))
                .w_full()
                .h((body_w / 3.0).round().max(32.0))
                .radius(radius::INNER)
                .fill(c.on_page(c.panel))
                .border(border::HAIRLINE, c.hairline)
                .border_layout()
                .role("img")
                .label(if img.alt.is_empty() { "Image".to_string() } else { img.alt.clone() });
            let strip = match &pixels {
                Some(px) => strip.child(
                    el().w_full()
                        .h_full()
                        .pixels_fit(px, SurfaceFit::Fill)
                        .radius(radius::INNER - 1.0)
                        .clip_rounded(radius::INNER - 1.0),
                ),
                None => strip,
            };
            body = body.child(strip);
            has_body = true;
        }
    }

    if !face.tags.is_empty() {
        let mut tags_row = row()
            .key(rc.key(&format!("board-card-tags:{cid}")))
            .w_full()
            .flex_wrap()
            .gap(space::PX_6)
            .center_y();
        for (ti, tg) in face.tags.iter().enumerate() {
            let matched = rc
                .find
                .is_some_and(|f| f.matcher.is_match(tg) || f.matcher.is_match(&format!("#{tg}")));
            let tag_click = tg.clone();
            let sc = rc.scope();
            tags_row = tags_row.child(
                TagBadge::tag(rc.v.p, tg)
                    .key(rc.key(&format!("board-card-tag:{cid}:{ti}")))
                    .on_surface(c.bg)
                    .dimmed(checked)
                    .find_match(matched)
                    .focusable(false)
                    .on_press("link", move |s: &mut App, tx: &mut Tx| {
                        s.in_view(&sc, |s| s.board_toggle_tag_filter(&tag_click, tx))
                    }),
            );
        }
        body = body.child(tags_row);
        has_body = true;
    }

    if !card.subtasks.is_empty() {
        let dots = card.subtask_dots(t);
        let done_n = dots.iter().filter(|&&d| d).count();
        let total_n = dots.len();
        let sc_fold = rc.scope();
        let hover_anim = rc.hover_anim();
        let summary_row = row()
            .key(rc.key(&format!("board-fold:{cid}")))
            .h(size::CONTROL_BAR)
            .px(space::PX_6)
            .mx(-space::PX_6)
            .gap(space::PX_6)
            .center_y()
            .radius(radius::INNER)
            .cursor(Cursor::Pointer)
            .role("group")
            .label(format!("{done_n} of {total_n} subtasks done"))
            .hover(c.hover)
            .hover_motion(hover_anim, hover_anim)
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_fold, |s| s.board_toggle_fold(cid, tx)))
            .child(progress_circle(
                board::card_progress_fraction(checked, done_n, total_n),
                task_progress_color(c, board::card_progress_fraction(checked, done_n, total_n), c.bg),
                ProgressCircleSize::Sm,
            ))
            .child(el().grow(1.0))
            .child(compact_progress_bar_with_key(
                rc.v.p,
                rc.key(&format!("board-dense-subrail:{cid}")),
                Some(rc.key(&format!("board-dots:{cid}"))),
                done_n,
                total_n,
                c.dim,
                format!("{done_n} of {total_n} subtasks done"),
            ));

        body = body.child(summary_row).child(dense_subtask_list(rc, card, col_id, 0));
        has_body = true;
    }

    let sc_l = rc.scope();
    let sc_hv = rc.scope();
    let mut open_card = col()
        .key(rc.key(&card_key(cid)))
        .w_full()
        .py(space::PX_8)
        .px(DENSE_ROW_PX)
        .my(space::PX_2)
        .radius(radius::CONTROL)
        .role("listitem")
        .label(n.label.clone())
        .focus_selected(selected || multi_selected)
        .paint_order(if selected && !rc.holding { 10 } else { 5 })
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.board_card_laid_out(cid, col_id, r, tx)))
        .on_hover_change(move |s: &mut App, inside, tx| {
            s.in_view(&sc_hv, |s| s.board_hover_card(cid, inside, tx))
        })
        .child(top_row);
    if has_body {
        open_card = open_card.child(body);
    }
    if multi_selected {
        let (bw, ba) = if selected { (1.0, 0.45) } else { (1.5, 0.75) };
        open_card = open_card.child(selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{cid}")),
            radius::CONTROL,
            bw,
            ba,
        ));
    }

    let sc_p = rc.scope();
    let sc_dp = rc.scope();
    let sc_sp = rc.scope();
    let sc_dr = rc.scope();
    el().key(rc.key(&format!("board-card-host:{cid}")))
        .w_full()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(cid, false, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(cid, false, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| {
            s.in_view(&sc_sp, |s| s.board_card_menu(cid, Some((at.x, at.y)), tx))
        })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(cid, d, tx)))
        .child(open_card)
}

/// Interactive subtask checklist rendered directly inside an open dense card.
fn dense_subtask_list(rc: &RenderCtx, parent: &Card, col_id: u64, depth: usize) -> El {
    let t = rc.t;
    let pid = t.nodes[parent.node].id;
    let sub_slot = rc.slot.filter(|sl| sl.parent == SlotParent::Card(parent.node)).map(|sl| sl.index);
    let sub_undo = rc
        .v
        .s
        .board_inline_undo_of(rc.v.view)
        .filter(|u| u.parent_sub.is_some_and(|(up, _)| up == pid));
    let sc_sl = rc.scope();
    let mut rows = col()
        .key(rc.key(&format!("board-subs:{pid}")))
        .w_full()
        .pl(if depth == 0 { 0.0 } else { 18.0 })
        .gap(space::PX_1)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_sl, |s| s.board_sub_list_laid_out(pid, r, tx)));

    let mut slot_placed = false;
    let mut undo_placed = false;
    let mut rest_k = 0usize;
    for (sub_idx, sub) in parent.subtasks.iter().enumerate() {
        if let Some(u) = sub_undo
            && !undo_placed
            && let Some((_, target_idx)) = u.parent_sub
            && sub_idx == target_idx.min(parent.subtasks.len())
        {
            rows = rows.child(board_undo_row_el(rc, u, false));
            undo_placed = true;
        }
        let sid = t.nodes[sub.node].id;
        if rc.held_card == Some(sid) {
            rows = rows.child(held_card_host(rc, sid));
            continue;
        }
        if sub_slot == Some(rest_k) {
            rows = rows.child(slot_space_el(rc, false));
            slot_placed = true;
        }
        rows = rows.child(dense_subtask_row(rc, sub, col_id, depth));
        rest_k += 1;
    }
    if let Some(u) = sub_undo
        && !undo_placed
    {
        rows = rows.child(board_undo_row_el(rc, u, false));
    }
    if sub_slot.is_some() && !slot_placed {
        rows = rows.child(slot_space_el(rc, false));
    }
    rows
}

/// One subtask row inside an open dense card, using canonical `checkbox_control(Sm)`.
fn dense_subtask_row(rc: &RenderCtx, sub: &Card, col_id: u64, depth: usize) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let i = sub.node;
    let n = &t.nodes[i];
    let sid = n.id;
    let checked = board::task_state(t, i) == Some(Task::Done);
    let selected = rc.sel == Some(sid);
    let settling = rc.settling_card == Some(sid);
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, sid) && !rc.holding && !settling;
    let hover_anim = rc.hover_anim();

    let face = board::card_face(t, sub);
    let st = card_body_style(rc.cx.look.b);
    let ink = if checked { c.dim } else { c.text };
    let mut rich = rc.cx.rich(&face.title, Tone::top(ink, st.size, 1.35));
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, i);
    }
    let label_el = rich
        .el(st, ink, None)
        .key(rc.key(&format!("board-subtask-title:{sid}")))
        .focusable(false)
        .truncate()
        .grow(1.0)
        .shrink()
        .min_w(0.0);

    let check = if rc.editable && !rc.holding {
        let sc_t = rc.scope();
        let tip = if checked { "Mark not done" } else { "Mark done" };
        checkbox_control(
            rc.v.p,
            rc.key(&format!("board-subtask-check:{sid}")),
            n.label.clone(),
            checked,
            CheckboxSize::Sm,
            1.0,
            Zone::Page,
            move |s: &mut App, tx| s.in_view(&sc_t, |s| s.board_toggle_task(sid, tx)),
        )
        .focusable(false)
        .help(tip)
    } else {
        row()
            .size(size::CONTROL_BAR, size::CONTROL_BAR)
            .center()
            .child(checkbox_box_sized(rc.v.p, checked, CheckboxSize::Sm, 1.0))
    };

    let key = rc.key(&if settling {
        format!("board-subtask-seat:{sid}")
    } else {
        format!("board-subtask:{sid}")
    });
    let sc_l = rc.scope();
    let mut row_el = row()
        .key(key)
        .w_full()
        .h(size::CONTROL_BAR)
        .px(space::PX_4)
        .gap(space::PX_4)
        .center_y()
        .radius(radius::CONTROL)
        .role("listitem")
        .label(n.label.clone())
        .focus_selected((selected || multi_selected) && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.board_card_laid_out(sid, col_id, r, tx)))
        .child(check)
        .child(label_el);

    if multi_selected {
        let (bw, ba) = if !selected { (1.5, 0.75) } else { (1.0, 0.45) };
        row_el = row_el.child(selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{sid}")),
            radius::CONTROL,
            bw,
            ba,
        ));
    }
    if settling {
        row_el = row_el.opacity(0.0);
    } else {
        let sc_hv = rc.scope();
        row_el = row_el.on_hover_change(move |s: &mut App, inside, tx| {
            s.in_view(&sc_hv, |s| s.board_hover_subtask(sid, inside, tx))
        });
        if !rc.holding && !selected {
            row_el = row_el.hover(c.hover).hover_motion(hover_anim, hover_anim);
        }
    }

    let sc_p = rc.scope();
    let sc_dp = rc.scope();
    let sc_sp = rc.scope();
    let sc_dr = rc.scope();
    let host = el()
        .key(rc.key(&format!("board-subtask-host:{sid}")))
        .w_full()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(sid, false, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(sid, false, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| {
            s.in_view(&sc_sp, |s| s.board_card_menu(sid, Some((at.x, at.y)), tx))
        })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(sid, d, tx)))
        .child(row_el.paint_order(if selected { 10 } else { 5 }));

    let show_nested = !sub.subtasks.is_empty()
        && (rc.expanded.contains(&sid) || rc.sel.is_some_and(|s| sub.find_by_id(t, s).is_some()));
    if !show_nested {
        return host;
    }
    col()
        .key(rc.key(&format!("board-subtask-group:{sid}")))
        .w_full()
        .child(host)
        .child(dense_subtask_list(rc, sub, col_id, depth + 1))
}

/// One open column in A4 Dense Columns mode: header + WIP rail + scrollable task rows, zero box fill.
fn dense_column_el(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    col_w: f32,
    top_pad: f32,
    outer_pad: f32,
    col_settling: bool,
) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let hid = col_data.key_id(t);
    let head_selected = rc.sel == Some(hid) && !col_settling;
    let visible_cards = col_data.filtered_cards(t, rc.filters);

    let header = dense_column_header(rc, model, ci, col_data, head_selected, visible_cards.len());
    let wip = dense_wip_bar(rc, col_data, col_w);

    let sc_content = rc.scope();
    let mut cards_stack = col()
        .key(rc.key(&format!("board-cards:{hid}")))
        .w_full()
        .gap(space::PX_1)
        .pt(space::PX_6)
        .pb(space::PX_8)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_content, |s| s.board_col_content_laid_out(hid, r[3], tx)));

    let col_slot = rc.slot.filter(|sl| sl.parent == SlotParent::Column(ci)).map(|sl| sl.index);
    let col_undo = rc.v.s.board_inline_undo_of(rc.v.view).filter(|u| {
        if u.col_id != hid {
            return false;
        }
        if let Some((pid, _)) = u.parent_sub
            && rc.sel.is_some_and(|sid| sid == pid)
            && col_data
                .cards
                .iter()
                .any(|card| card.find_by_id(t, pid).is_some_and(|p| !p.subtasks.is_empty()))
        {
            return false;
        }
        true
    });

    let mut slot_placed = false;
    let mut undo_placed = false;
    let mut rest_k = 0usize;
    let mut rendered_cards = 0usize;
    for (card_idx, card) in col_data.cards.iter().enumerate() {
        if let Some(u) = col_undo
            && !undo_placed
            && card_idx == u.slot_idx.min(col_data.cards.len())
        {
            cards_stack = cards_stack.child(board_undo_row_el(rc, u, false));
            undo_placed = true;
        }
        let cid = t.nodes[card.node].id;
        if rc.held_card == Some(cid) {
            cards_stack = cards_stack.child(held_card_host(rc, cid));
            continue;
        }
        if rc.v.board().hold.stacked_card(cid) {
            continue;
        }
        if col_slot == Some(rest_k) {
            cards_stack = cards_stack.child(slot_space_el(rc, false));
            slot_placed = true;
        }
        if card.matches_filters(t, rc.filters) {
            cards_stack = cards_stack.child(dense_card_el(rc, card, hid, None, col_w));
            rendered_cards += 1;
        }
        rest_k += 1;
    }
    if let Some(u) = col_undo
        && !undo_placed
    {
        cards_stack = cards_stack.child(board_undo_row_el(rc, u, false));
        undo_placed = true;
    }
    if col_slot.is_some() && !slot_placed {
        cards_stack = cards_stack.child(slot_space_el(rc, false));
    }

    let composing = rc.v.s.board_composer_col_of(rc.v.view) == Some(hid) && !rc.holding;
    if composing && let Some(cm) = &rc.v.board().composer {
        cards_stack = cards_stack.child(el().w_full().pt(space::PX_4).child(composer_el(rc, &cm.edit)));
    }

    if rendered_cards == 0 && col_slot.is_none() && !undo_placed && !composing {
        let empty_inner = if col_data.cards.is_empty() && rc.editable && !rc.holding {
            let sc_add = rc.scope();
            row()
                .w_full()
                .h(size::CONTROL_PANEL)
                .px(DENSE_ROW_PX)
                .center_y()
                .child(
                    Button::outline(rc.v.p, rc.key(&format!("board-col-empty-add:{hid}")), "New task")
                        .sm()
                        .leading(icon(&icons::PLUS, 12.0).color(c.dim))
                        .on_press(move |s: &mut App, tx| s.in_view(&sc_add, |s| s.board_new_card(hid, tx)))
                        .focusable(false),
                )
        } else {
            let msg = if col_data.cards.is_empty() {
                "No tasks"
            } else if rc.filters.hide_done && !rc.filters.has_tag_filtering() {
                "All done"
            } else {
                "No matching tasks"
            };
            row()
                .w_full()
                .h(size::CONTROL_PANEL)
                .px(DENSE_ROW_PX)
                .center_y()
                .inert()
                .child(text(msg).font(styles::control()).color(c.faint))
        };
        cards_stack = cards_stack.child(el().key(rc.key(&format!("board-col-empty:{hid}"))).w_full().child(empty_inner));
    }

    let sc_cv = rc.scope();
    let cards_scroll = bind_col_scroll(
        col()
            .key(rc.key(&format!("board-col-scroll:{hid}")))
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_fade(super::super::main_edge_scroll_fade())
            .scroll_margin(COL_FADE),
        rc,
        hid,
    )
    .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cv, |s| s.board_col_view_laid_out(hid, r, tx)))
    .child(cards_stack);

    let view_h = {
        let l = rc.v.board().layout.borrow();
        if l.scroll_view[3] > 0.0 {
            l.scroll_view[3]
        } else if l.view[3] > 0.0 {
            l.view[3]
        } else {
            rc.v.vh
        }
    };
    let avail_h = (view_h - top_pad - outer_pad).max(160.0);

    let sc_cl = rc.scope();
    let bounds_marker = el()
        .key(rc.key(&if col_settling {
            format!("board-col-seat:{hid}")
        } else {
            col_key(hid)
        }))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_col_laid_out(hid, r, tx)));

    let host_key = rc.key(&if col_settling {
        format!("board-col-seat-host:{hid}")
    } else {
        format!("board-col-host:{hid}")
    });
    let mut column = col()
        .key(host_key)
        .w(col_w)
        .max_h(avail_h)
        .px(space::PX_6)
        .pb(space::PX_16)
        .child_exit(Transition::none())
        .child(bounds_marker)
        .child(header)
        .child(wip)
        .child(cards_scroll);

    if col_settling {
        column = column.opacity(0.0);
    }
    if rc.fold_gliding(hid) {
        column = column.clip_soft(0.0);
    }
    column
}

/// A4 Dense Columns mode (`lanes.is_none()`): adjacent columns separated by `1 pt` vertical
/// hairlines, zero card boxes at rest.
fn dense_columns_row(
    rc: &RenderCtx,
    model: &board::Board,
    folded_cols: &HashSet<NodeId>,
    drag: SwimlaneDrag,
    metrics: SwimlaneMetrics,
) -> El {
    let SwimlaneDrag { held_col, settling_col, col_drag_slot, slot_w } = drag;
    let SwimlaneMetrics { col_w, outer_pad, top_pad, .. } = metrics;
    let c = &rc.cx.look.c;
    let t = rc.t;
    let board = rc.v.board();
    let slot_h = rc.slot_h;

    let sc_row = rc.scope();
    let mut cols_row = row()
        .key(rc.key("board-row"))
        .items_stretch()
        .gap(0.0)
        .pt(top_pad)
        .pb(outer_pad)
        .px(outer_pad)
        .h_full()
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_row, |s| s.board_row_laid_out(r, tx)));

    let mut col_slot_placed = false;
    let mut heading_k = 0usize;
    let mut visible_col_idx = 0usize;
    for (ci, col_data) in model.columns.iter().enumerate() {
        let hid = col_data.key_id(t);
        if held_col == Some(hid) {
            cols_row = cols_row.child(held_col_host(rc, hid));
            continue;
        }
        if board.hold.stacked_column(hid) {
            continue;
        }
        if col_drag_slot == Some(heading_k) {
            cols_row = cols_row.child(col_slot_space_el(rc, slot_w, slot_h));
            col_slot_placed = true;
        }
        heading_k += 1;

        if visible_col_idx > 0 {
            cols_row = cols_row.child(el().w(1.0).fill(c.hairline).inert());
        }
        visible_col_idx += 1;

        let col_settling = settling_col == Some(hid);
        cols_row = cols_row.child(if folded_cols.contains(&hid) {
            dense_rail_el(rc, model, ci, col_data, col_settling, false)
        } else {
            dense_column_el(rc, model, ci, col_data, col_w, top_pad, outer_pad, col_settling)
        });
    }
    if col_drag_slot.is_some() && !col_slot_placed {
        cols_row = cols_row.child(col_slot_space_el(rc, slot_w, slot_h));
    }

    if let Some(nc) = &board.new_column {
        if visible_col_idx > 0 {
            cols_row = cols_row.child(el().w(1.0).fill(c.hairline).inert());
        }
        cols_row = cols_row.child(new_column_el(rc, model.columns.len(), col_w, &nc.edit));
    } else if !model.has_headings() {
        cols_row = cols_row.child(empty_board(rc));
    }

    let slot_in_folded = rc.slot.is_some_and(|sl| match sl.parent {
        SlotParent::Column(ci) => model
            .columns
            .get(ci)
            .is_some_and(|col_data| folded_cols.contains(&col_data.key_id(t))),
        SlotParent::Card(_) => false,
    });
    if rc.slot.is_some()
        && !slot_in_folded
        && let Some(sr) = board.layout.borrow().card_slot_rel
    {
        cols_row = cols_row.child(slot_el(rc, sr));
    }
    if col_drag_slot.is_some()
        && let Some(sr) = board.layout.borrow().col_slot_rel
    {
        cols_row = cols_row.child(col_slot_el(rc, sr));
    }

    cols_row
}

/// A4 Dense Swimlanes mode (`lanes.is_some()`): true hairline matrix with sticky `144 pt` left
/// tag gutter, sticky top column headers with WIP rails, and compact per-column count rows when a
/// lane is collapsed.
fn dense_swimlanes_row(
    rc: &RenderCtx,
    model: &board::Board,
    lanes: &[Swimlane],
    folded_cols: &HashSet<NodeId>,
    folded_lanes: &HashSet<String>,
    drag: SwimlaneDrag,
    metrics: SwimlaneMetrics,
) -> El {
    let SwimlaneDrag { held_col, settling_col, col_drag_slot, slot_w } = drag;
    let SwimlaneMetrics { col_w, outer_pad, top_pad, .. } = metrics;
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let hover_anim = rc.hover_anim();

    let open_cols: Vec<(usize, &Column)> = model
        .columns
        .iter()
        .enumerate()
        .filter(|(_, col_data)| !folded_cols.contains(&col_data.key_id(t)))
        .collect();

    let mut row_inner_w = LANE_GUTTER_W;
    for col_data in &model.columns {
        let hid = col_data.key_id(t);
        if held_col == Some(hid) {
            continue;
        }
        row_inner_w += 1.0 + if folded_cols.contains(&hid) { DENSE_RAIL_W } else { col_w };
    }
    if rc.v.board().new_column.is_some() {
        row_inner_w += 1.0 + col_w;
    }

    let head_h = 48.0;

    // 1. Sticky top header row (`board-lane-headers`): 144 pt blank corner cell + column headers.
    let mut headers_row = row()
        .key(rc.key("board-lane-headers"))
        .w(row_inner_w)
        .items_stretch()
        .gap(0.0)
        .paint_order(2)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .child(
            el().key(rc.key("board-dense-corner"))
                .w(LANE_GUTTER_W)
                .fill(c.bg)
                .sticky_left(0.0)
                .paint_order(4),
        );

    let mut col_slot_placed = false;
    let mut heading_k = 0usize;
    for (ci, col_data) in model.columns.iter().enumerate() {
        let hid = col_data.key_id(t);
        if held_col == Some(hid) {
            headers_row = headers_row.child(held_col_host(rc, hid));
            continue;
        }
        if col_drag_slot == Some(heading_k) {
            headers_row = headers_row.child(col_slot_space_el(rc, slot_w, head_h));
            col_slot_placed = true;
        }
        heading_k += 1;

        headers_row = headers_row.child(el().w(1.0).fill(c.hairline).inert());

        let col_settling = settling_col == Some(hid);
        if folded_cols.contains(&hid) {
            headers_row = headers_row.child(dense_rail_el(rc, model, ci, col_data, col_settling, true));
            continue;
        }

        let head_selected = rc.sel == Some(hid) && !col_settling;
        let visible_cards = col_data.filtered_cards(t, rc.filters);
        let header = dense_column_header(rc, model, ci, col_data, head_selected, visible_cards.len());
        let wip = dense_wip_bar(rc, col_data, col_w);

        let sc_col = rc.scope();
        let bounds_marker = el()
            .key(rc.key(&if col_settling {
                format!("board-col-seat:{hid}")
            } else {
                col_key(hid)
            }))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_col, |s| s.board_col_laid_out(hid, r, tx)));

        let mut head_box = col()
            .key(rc.key(&if col_settling {
                format!("board-col-seat-host:{hid}")
            } else {
                format!("board-col-host:{hid}")
            }))
            .w(col_w)
            .px(space::PX_6)
            .fill(c.bg)
            .child_exit(Transition::none())
            .child(bounds_marker)
            .child(header)
            .child(wip);

        if rc.v.s.board_composer_col_of(rc.v.view) == Some(hid)
            && rc.v.s.board_composer_cell_of(rc.v.view).is_none()
            && !rc.holding
            && let Some(cm) = &rc.v.board().composer
        {
            head_box = head_box.child(el().w_full().pb(space::PX_6).child(composer_el(rc, &cm.edit)));
        }
        if col_settling {
            head_box = head_box.opacity(0.0);
        }
        headers_row = headers_row.child(head_box);
    }
    if col_drag_slot.is_some() && !col_slot_placed {
        headers_row = headers_row.child(col_slot_space_el(rc, slot_w, head_h));
    }
    if let Some(nc) = &rc.v.board().new_column {
        headers_row = headers_row
            .child(el().w(1.0).fill(c.hairline).inert())
            .child(new_column_header_box(rc, model.columns.len(), col_w, &nc.edit));
    }

    // 2. Vertically scrollable hairline matrix rows.
    let lane_sz = page::r(b * 0.86);
    let lane_title_font = styles::ui(lane_sz, styles::weight::SEMIBOLD, page::line(lane_sz, 1.3));
    let lane_count_font = styles::tabular(styles::small());

    let sc_lanes_h = rc.scope();
    let mut lanes_stack = col()
        .key(rc.key("board-lanes-stack"))
        .w(row_inner_w)
        .pt(space::PX_2)
        .pb(outer_pad)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| {
            s.in_view(&sc_lanes_h, |s| s.board_col_content_laid_out(LANES_SCROLL_ID, r[3], tx))
        });

    for lane in lanes {
        let lane_key = lane.key();
        let lane_title = lane.title();
        let is_expanded = !folded_lanes.contains(&lane_key);

        let mut lane_total = 0usize;
        let mut lane_done = 0usize;
        for (_, col_data) in &open_cols {
            for card in &col_data.cards {
                if lane.matches_card(t, card) && card.matches_filters(t, rc.filters) {
                    lane_total += 1;
                    if board::task_state(t, card.node) == Some(Task::Done) {
                        lane_done += 1;
                    }
                }
            }
        }

        let fold_key = rc.key(&format!("board-lane-fold:{lane_key}"));
        let fold_lbl = if is_expanded {
            format!("Fold {lane_title} swimlane")
        } else {
            format!("Unfold {lane_title} swimlane")
        };
        let lk_ctrl = lane_key.clone();
        let lk_key = lane_key.clone();
        let lk_row = lane_key.clone();
        let sc_lp = rc.scope();
        let sc_lk = rc.scope();
        let sc_lr = rc.scope();
        let fold_btn = IconButton::disclosure(rc.v.p, fold_key, is_expanded, fold_lbl)
            .zone(Zone::Page)
            .tint(c.readable_dim(), c.text)
            .cursor_pointer(true)
            .focus_stop()
            .on_press(move |s: &mut App, tx| s.in_view(&sc_lp, |s| s.board_toggle_lane_fold(&lk_ctrl, tx)))
            .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
                if ev.mods != rune::Mods::default() {
                    return false;
                }
                s.in_view(&sc_lk, |s| match &ev.key {
                    rune::Key::Right => {
                        s.board_set_lane_folded(&lk_key, false, tx);
                        true
                    }
                    rune::Key::Text(txt) if txt == "]" => {
                        s.board_set_lane_folded(&lk_key, false, tx);
                        true
                    }
                    rune::Key::Left => {
                        s.board_set_lane_folded(&lk_key, true, tx);
                        true
                    }
                    rune::Key::Text(txt) if txt == "[" => {
                        s.board_set_lane_folded(&lk_key, true, tx);
                        true
                    }
                    rune::Key::Up | rune::Key::Down | rune::Key::Enter => {
                        s.board_toggle_lane_fold(&lk_key, tx);
                        true
                    }
                    rune::Key::Text(txt) if txt == "f" => {
                        s.board_toggle_lane_fold(&lk_key, tx);
                        true
                    }
                    _ => false,
                })
            });

        let title_el = if let Some(tg) = lane.tag.as_deref() {
            TagBadge::tag(rc.v.p, tg)
                .key(rc.key(&format!("board-lane-title:{lane_key}")))
                .on_surface(c.bg)
                .el()
        } else {
            text("Untagged")
                .key(rc.key(&format!("board-lane-title:{lane_key}")))
                .font(lane_title_font)
                .color(c.strong)
                .truncate()
                .shrink()
                .min_w(0.0)
        };

        let top_line = row()
            .w_full()
            .h(size::CONTROL_BAR)
            .gap(space::PX_6)
            .center_y()
            .child(title_el)
            .child(
                text(lane_total.to_string())
                    .key(rc.key(&format!("board-lane-count:{lane_key}")))
                    .font(lane_count_font)
                    .color(c.dim),
            )
            .child(el().grow(1.0))
            .child(fold_btn);

        let mut gutter = col()
            .key(rc.key(&format!("board-lane-label:{lane_key}")))
            .w(LANE_GUTTER_W)
            .py(space::PX_8)
            .px(DENSE_ROW_PX)
            .gap(space::PX_6)
            .fill(c.bg)
            .sticky_left(0.0)
            .paint_order(2)
            .cursor(Cursor::Pointer)
            .role("group")
            .label(format!("{lane_title} swimlane, {lane_total} tasks"))
            .hover(c.hover)
            .hover_motion(hover_anim, hover_anim)
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_lr, |s| s.board_toggle_lane_fold(&lk_row, tx)))
            .child(top_line);

        if is_expanded {
            gutter = gutter.child(compact_progress_bar(
                rc.v.p,
                rc.key(&format!("board-lane-rail:{lane_key}")),
                lane_done,
                lane_total,
                c.dim,
                format!("{lane_done} of {lane_total} done"),
            ));
        }

        let mut lane_row = row()
            .key(rc.key(&format!("board-lane-row:{lane_key}")))
            .w_full()
            .items_stretch()
            .gap(0.0)
            .child(gutter);

        for (ci, col_data) in model.columns.iter().enumerate() {
            let hid = col_data.key_id(t);
            if held_col == Some(hid) {
                continue;
            }
            lane_row = lane_row.child(el().w(1.0).fill(c.hairline).inert());

            if folded_cols.contains(&hid) {
                let lane_ticks: Vec<RailTick> = if is_expanded {
                    col_data
                        .cards
                        .iter()
                        .filter(|card| lane.matches_card(t, card) && card.matches_filters(t, rc.filters))
                        .map(|card| {
                            let cid = t.nodes[card.node].id;
                            RailTick {
                                key: rc.key(&format!("board-folded-tick:{cid}")),
                                done: board::task_state(t, card.node) == Some(Task::Done),
                                selected: rc.sel == Some(cid) || rc.v.s.board_is_multi_selected_of(rc.v.view, cid),
                            }
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let ticks = rail_ticks(
                    c,
                    rc.key(&format!("board-folded-ticks:{hid}:{lane_key}")),
                    &lane_ticks,
                    RailTicksSize::Sm,
                );
                lane_row = lane_row.child(
                    col()
                        .key(rc.key(&format!("board-lane-rail:{hid}:{lane_key}")))
                        .w(DENSE_RAIL_W)
                        .py(space::PX_6)
                        .items_center()
                        .children(ticks),
                );
                continue;
            }

            if !is_expanded {
                let count = col_data
                    .cards
                    .iter()
                    .filter(|card| lane.matches_card(t, card) && card.matches_filters(t, rc.filters))
                    .count();
                let count_str = if count > 0 { count.to_string() } else { "·".to_string() };
                lane_row = lane_row.child(
                    row()
                        .key(rc.key(&format!("board-lane-cell:{hid}:{lane_key}")))
                        .w(col_w)
                        .px(DENSE_ROW_PX)
                        .py(space::PX_8)
                        .center_y()
                        .child(text(count_str).font(lane_count_font).color(c.faint)),
                );
                continue;
            }

            let is_drop = rc.slot.is_some_and(|sl| sl.parent == SlotParent::Column(ci))
                && rc.target_lane.as_ref().is_some_and(|tl| tl == &lane.tag);

            let sc_cell = rc.scope();
            let mut cell = col()
                .key(rc.key(&format!("board-lane-cell:{hid}:{lane_key}")))
                .w(col_w)
                .min_h(36.0)
                .py(space::PX_4)
                .px(space::PX_6)
                .gap(space::PX_1)
                .motion(rc.glide_spring())
                .child_exit(Transition::none())
                .on_layout_tx({
                    let lt = lane.tag.clone();
                    move |s: &mut App, r, tx| s.in_view(&sc_cell, |s| s.board_lane_cell_laid_out(ci, lt.clone(), r, tx))
                });

            let lane_undo = rc.v.s.board_inline_undo_of(rc.v.view).filter(|u| {
                u.col_id == hid
                    && u.lane_tag.as_deref().map(str::to_ascii_lowercase)
                        == lane.tag.as_deref().map(str::to_ascii_lowercase)
            });
            let mut lane_undo_placed = false;
            let mut lane_idx = 0usize;
            let mut drawn = false;
            for card in &col_data.cards {
                if !lane.matches_card(t, card) {
                    continue;
                }
                if let Some(u) = lane_undo
                    && !lane_undo_placed
                    && lane_idx == u.slot_idx
                {
                    cell = cell.child(board_undo_row_el(rc, u, false));
                    lane_undo_placed = true;
                    drawn = true;
                }
                let cid = t.nodes[card.node].id;
                if rc.held_card == Some(cid) {
                    cell = cell.child(held_card_host(rc, cid));
                    drawn = true;
                    continue;
                }
                if card.matches_filters(t, rc.filters) {
                    cell = cell.child(dense_card_el(
                        rc,
                        card,
                        LANES_SCROLL_ID,
                        lane.tag.as_deref(),
                        col_w,
                    ));
                    drawn = true;
                }
                lane_idx += 1;
            }
            if let Some(u) = lane_undo
                && !lane_undo_placed
            {
                cell = cell.child(board_undo_row_el(rc, u, false));
                drawn = true;
            }
            if rc.v.s.board_composer_cell_of(rc.v.view) == Some((hid, lane.tag.as_deref()))
                && !rc.holding
                && let Some(cm) = &rc.v.board().composer
            {
                cell = cell.child(el().w_full().pt(space::PX_4).child(composer_el(rc, &cm.edit)));
                drawn = true;
            }

            if !drawn && !rc.holding && rc.editable {
                let lt = lane.tag.clone();
                let sc_add = rc.scope();
                let add = Button::outline(
                    rc.v.p,
                    rc.key(&format!("board-lane-add:{hid}:{lane_key}")),
                    "New task",
                )
                .sm()
                .leading(icon(&icons::PLUS, 12.0).color(c.dim))
                .aria_label(format!("New task in {lane_title}"))
                .on_press(move |s: &mut App, tx| s.in_view(&sc_add, |s| s.board_new_card_in_lane(hid, lt.clone(), tx)))
                .focusable(false)
                .group_opacity(0.0, 1.0);
                cell = cell
                    .hover_group()
                    .hover_motion(hover_anim, hover_anim)
                    .child(row().w_full().h(size::CONTROL_PANEL).center().child(add));
            }

            if is_drop {
                cell = cell.child(
                    drop_zone(
                        rc.v.p,
                        rc.key(&format!("board-lane-drop:{hid}:{lane_key}")),
                        radius::CONTROL,
                        0.06,
                        0.75,
                    )
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
                );
            }

            lane_row = lane_row.child(cell);
        }

        let lane_section = col()
            .key(rc.key(&format!("board-lane:{lane_key}")))
            .w_full()
            .child(el().w_full().h(1.0).fill(c.hairline).inert())
            .child(lane_row);

        lanes_stack = lanes_stack.child(lane_section);
    }

    let view_h = {
        let l = rc.v.board().layout.borrow();
        if l.scroll_view[3] > 0.0 {
            l.scroll_view[3]
        } else if l.view[3] > 0.0 {
            l.view[3]
        } else {
            rc.v.vh
        }
    };
    let row_h = view_h.max(160.0);
    let lanes_max_h = (row_h - top_pad - head_h - CARD_GAP).max(100.0);

    let sc_lv = rc.scope();
    let sc_br = rc.scope();
    let lanes_scroll = bind_col_scroll(
        col()
            .key(rc.key("board-lanes-scroll"))
            .w(row_inner_w)
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .max_h(lanes_max_h)
            .scroll(ScrollSpec::default())
            .scroll_fade(super::super::main_edge_scroll_fade())
            .scroll_margin(COL_FADE),
        rc,
        LANES_SCROLL_ID,
    )
    .on_layout_tx(move |s: &mut App, r, tx| {
        s.in_view(&sc_lv, |s| s.board_col_view_laid_out(LANES_SCROLL_ID, r, tx))
    })
    .child(lanes_stack);

    col()
        .key(rc.key("board-row"))
        .items_start()
        .pt(top_pad)
        .px(outer_pad)
        .h(row_h)
        .max_h(row_h)
        .clip_soft(0.0)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_br, |s| s.board_row_laid_out(r, tx)))
        .child(headers_row)
        .child(lanes_scroll)
}
