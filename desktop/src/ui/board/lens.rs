//! B4 Lens Kanban layout (`board::Layout::Lens`): a fisheye lens over the workflow — one stage
//! open and rich (`grow(1.0)`, `min_w(380)`), its immediate neighbours as `204 pt` compact title
//! lists, and distant stages as `52 pt` tally rails with vertical task ticks. Supports both
//! Columns and Swimlanes modes across Paper & Ink themes using Tarn's design tokens.

use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;

use rune::{Color, Cursor, Drag, El, ScrollSpec, Transition, Tx, col, el, icon, row, text};

use super::column::{ROW_H, ROW_PX, board_undo_row_el, composer_el, held_card_host, new_column_el, new_column_header_box};
use super::drag::{col_slot_el, col_slot_space_el, slot_el, slot_space_el};
use super::{
    CARD_PX, COL_FADE, RenderCtx, SwimlaneDrag, SwimlaneMetrics, bind_col_scroll, empty_board, find_marks,
    find_marks_from, held_col_host,
};
use super::super::components::{
    Button, CheckboxSize, IconButton, IconButtonSize, ProgressCircleSize, RailTick, RailTicksSize, TagBadge,
    card_hairline_border, checkbox_box_sized, checkbox_control, column_progress_color, compact_progress_bar_with_key,
    drop_zone, progress_circle, progress_circle_labeled, progress_pct_label, rail_ticks, selection_overlay,
    task_progress_color,
};
use super::super::icons;
use super::super::map as ui_map;
use super::super::preview::Tone;
use super::super::styles;
use super::super::tokens::{Zone, border, radius, size, space};
use crate::app::App;
use crate::blocks::Task;
use crate::board::{self, Card, Column, SlotParent, Swimlane};
use crate::board_app::{LANES_SCROLL_ID, card_key, col_key, head_key};
use crate::map::NodeId;
use crate::page;

const LENS_MIN_FOCUS_W: f32 = 380.0;
const LENS_MAX_FOCUS_W: f32 = 680.0;
const LENS_TWO_COL_W: f32 = 540.0;
const LENS_NEIGHBOR_W: f32 = 204.0;
const LENS_RAIL_W: f32 = 52.0;
const LENS_GAP: f32 = space::PX_8;
const LENS_HEAD_H: f32 = 44.0;
const LENS_RAIL_NAME_MAX: f32 = 180.0;
const LENS_SUB_INDENT: f32 = CheckboxSize::Sm.box_px() + space::PX_8;

pub(super) fn lens_header_max_w(rc: &RenderCtx, model: &board::Board, outer_pad: f32) -> f32 {
    let focus_ci = rc.v.s.board_lens_focus_col_of(rc.v.view, rc.t, model);
    let board = rc.v.board();
    let held_col = board.hold.held_column();
    let col_w = page::r(rc.cx.look.b * 20.0);
    let new_col_w = board.new_column.as_ref().map(|_| col_w);
    let col_slot_w = board.hold.col_slot().map(|_| match board.hold {
        crate::board_drag::Hold::Held { size, .. } => size[0],
        _ => col_w,
    });
    lens_viewport_metrics(rc, model, focus_ci, held_col, col_slot_w, new_col_w, outer_pad).row_inner_w
}

struct LensMetrics {
    view_w: f32,
    view_h: f32,
    row_inner_w: f32,
    focal_w: f32,
}

fn lens_viewport_metrics(
    rc: &RenderCtx,
    model: &board::Board,
    focus_ci: usize,
    held_col: Option<NodeId>,
    col_slot_w: Option<f32>,
    new_col_w: Option<f32>,
    outer_pad: f32,
) -> LensMetrics {
    let (view_w, view_h) = {
        let l = rc.v.board().layout.borrow();
        let vw = if l.scroll_view[2] > 0.0 {
            l.scroll_view[2]
        } else if l.view[2] > 0.0 {
            l.view[2]
        } else {
            rc.v.vw
        };
        let vh = if l.scroll_view[3] > 0.0 {
            l.scroll_view[3]
        } else if l.view[3] > 0.0 {
            l.view[3]
        } else {
            rc.v.vh
        };
        (vw.max(320.0), vh.max(160.0))
    };

    let t = rc.t;
    let mut track_count = 0usize;
    let mut focal_count = 0usize;
    let mut non_focal_w = 0.0f32;
    for (ci, col_data) in model.columns.iter().enumerate() {
        let hid = col_data.key_id(t);
        if held_col == Some(hid) || rc.v.board().hold.stacked_column(hid) {
            continue;
        }
        track_count += 1;
        match ci.abs_diff(focus_ci) {
            0 => focal_count += 1,
            1 => non_focal_w += LENS_NEIGHBOR_W,
            _ => non_focal_w += LENS_RAIL_W,
        }
    }
    if let Some(sw) = col_slot_w {
        track_count += 1;
        non_focal_w += sw;
    }
    if let Some(nw) = new_col_w {
        track_count += 1;
        non_focal_w += nw;
    }

    let gaps_w = track_count.saturating_sub(1) as f32 * LENS_GAP;
    let min_inner_w = if track_count == 0 {
        (view_w - 2.0 * outer_pad).max(LENS_MIN_FOCUS_W)
    } else {
        non_focal_w + focal_count as f32 * LENS_MIN_FOCUS_W + gaps_w
    };
    let avail_inner_w = (view_w - 2.0 * outer_pad).max(min_inner_w);
    let focal_w = if focal_count > 0 {
        ((avail_inner_w - non_focal_w - gaps_w) / focal_count as f32)
            .clamp(LENS_MIN_FOCUS_W, LENS_MAX_FOCUS_W)
    } else {
        LENS_MIN_FOCUS_W
    };
    let row_inner_w = if track_count == 0 {
        avail_inner_w.min(LENS_MAX_FOCUS_W)
    } else {
        (non_focal_w + focal_count as f32 * focal_w + gaps_w).max(min_inner_w)
    };

    LensMetrics { view_w, view_h, row_inner_w, focal_w }
}

pub(super) fn lens_board_row(
    rc: &RenderCtx,
    model: &board::Board,
    lanes: Option<&[Swimlane]>,
    _folded_cols: &HashSet<NodeId>,
    folded_lanes: &HashSet<String>,
    drag: SwimlaneDrag,
    metrics: SwimlaneMetrics,
) -> El {
    let focus_ci = rc.v.s.board_lens_focus_col_of(rc.v.view, rc.t, model);
    if !model.has_headings() && rc.v.board().new_column.is_none() {
        let sc_row = rc.scope();
        return row()
            .key(rc.key("board-row"))
            .w_full()
            .h_full()
            .items_stretch()
            .gap(LENS_GAP)
            .pt(metrics.top_pad)
            .pb(metrics.outer_pad)
            .px(metrics.outer_pad)
            .motion(rc.glide_spring())
            .child_exit(Transition::none())
            .on_layout_tx(move |s: &mut App, rect, tx| s.in_view(&sc_row, |s| s.board_row_laid_out(rect, tx)))
            .child(empty_board(rc));
    }

    if let Some(lanes) = lanes {
        lens_swimlanes_row(rc, model, lanes, focus_ci, folded_lanes, drag, metrics)
    } else {
        lens_columns_row(rc, model, focus_ci, drag, metrics)
    }
}

fn lens_stage_status(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    surface: Color,
) -> (f32, Color) {
    let t = rc.t;
    let c = &rc.cx.look.c;
    let n = &t.nodes[col_data.heading];
    let hid = col_data.key_id(t);
    let is_done_col = rc.done_col_heading == Some(hid);
    let stage_frac = board::column_stage_fraction(ci, model.columns.len(), is_done_col);
    let status_col = column_progress_color(c, &n.label, is_done_col, surface);
    (stage_frac, status_col)
}

// ---------------------------------------------------------------------------
// 1. Columns mode (`lanes.is_none()`)
// ---------------------------------------------------------------------------

fn lens_columns_row(
    rc: &RenderCtx,
    model: &board::Board,
    focus_ci: usize,
    drag: SwimlaneDrag,
    metrics: SwimlaneMetrics,
) -> El {
    let SwimlaneDrag { held_col, settling_col, col_drag_slot, slot_w } = drag;
    let SwimlaneMetrics { col_w, outer_pad, top_pad, .. } = metrics;
    let t = rc.t;
    let board = rc.v.board();
    let new_col_w = board.new_column.as_ref().map(|_| col_w);
    let lm = lens_viewport_metrics(rc, model, focus_ci, held_col, col_drag_slot.map(|_| slot_w), new_col_w, outer_pad);
    let stage_h = (lm.view_h - top_pad - outer_pad).max(160.0);

    let sc_row = rc.scope();
    let mut r = row()
        .key(rc.key("board-row"))
        .w((lm.row_inner_w + 2.0 * outer_pad).max(lm.view_w))
        .h_full()
        .items_stretch()
        .justify_center()
        .gap(LENS_GAP)
        .pt(top_pad)
        .pb(outer_pad)
        .px(outer_pad)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, rect, tx| s.in_view(&sc_row, |s| s.board_row_laid_out(rect, tx)));

    let mut col_slot_placed = false;
    let mut heading_k = 0usize;
    for (ci, col_data) in model.columns.iter().enumerate() {
        let hid = col_data.key_id(t);
        if held_col == Some(hid) {
            r = r.child(held_col_host(rc, hid));
            continue;
        }
        if board.hold.stacked_column(hid) {
            continue;
        }
        if col_drag_slot == Some(heading_k) {
            r = r.child(col_slot_space_el(rc, slot_w, stage_h));
            col_slot_placed = true;
        }
        heading_k += 1;
        let col_settling = settling_col == Some(hid);
        let dist = ci.abs_diff(focus_ci);
        let stage = match dist {
            0 => lens_focus_stage(rc, model, ci, col_data, lm.focal_w, col_settling),
            1 => lens_neighbor_stage(rc, model, ci, col_data, col_settling),
            _ => lens_distant_rail(rc, model, ci, col_data, col_settling),
        };
        r = r.child(stage);
    }

    if col_drag_slot.is_some() && !col_slot_placed {
        r = r.child(col_slot_space_el(rc, slot_w, stage_h));
    }
    if let Some(nc) = &board.new_column {
        r = r.child(new_column_el(rc, model.columns.len(), col_w, &nc.edit));
    }

    if rc.slot.is_some()
        && let Some(sr) = board.layout.borrow().card_slot_rel
    {
        r = r.child(slot_el(rc, sr));
    }
    if col_drag_slot.is_some()
        && let Some(sr) = board.layout.borrow().col_slot_rel
    {
        r = r.child(col_slot_el(rc, sr));
    }
    r
}

fn lens_focus_header(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    focal_w: f32,
    visible_count: usize,
    col_settling: bool,
) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let hid = col_data.key_id(t);
    let panel_surf = c.on_page(c.panel);
    let (stage_frac, status_col) = lens_stage_status(rc, model, ci, col_data, panel_surf);
    let head_selected = rc.sel == Some(hid) && !col_settling;
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, hid) && !rc.holding && !col_settling;

    let title_st = styles::ui(styles::scale::TITLE, styles::weight::SEMIBOLD, page::line(styles::scale::TITLE, 1.25));
    let mut rich = ui_map::label(rc.cx, n, title_st, c.strong);
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, col_data.heading);
    }
    let title = rich.el(title_st, c.strong, None).focusable(false).truncate().shrink().min_w(0.0);
    let _ = visible_count;

    let sc_hl = rc.scope();
    let sc_p = rc.scope();
    let sc_dp = rc.scope();
    let sc_sp = rc.scope();
    let sc_dr = rc.scope();

    let mut head = row()
        .key(rc.key(&head_key(hid)))
        .w_full()
        .h(LENS_HEAD_H)
        .px(CARD_PX)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::FIELD)
        .role("group")
        .label(n.label.clone())
        .focus_selected(head_selected || multi_selected)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx)))
        .child(progress_circle_labeled(
            rc.key(&format!("board-col-circle:{hid}")),
            progress_pct_label(stage_frac),
            stage_frac,
            status_col,
            ProgressCircleSize::Md,
        ))
        .child(title)
        .child(el().grow(1.0).min_w(space::PX_4));

    let _ = focal_w;

    if rc.editable && !rc.holding {
        let sc_add = rc.scope();
        let add_btn = IconButton::new(
            rc.v.p,
            rc.key(&format!("board-add:{hid}")),
            &icons::PLUS,
            format!("New task in {}", n.label),
        )
        .size(IconButtonSize::Sm)
        .zone(Zone::Page)
        .cursor_pointer(true)
        .on_press_pointer(move |s: &mut App, tx| s.in_view(&sc_add, |s| s.board_new_card(hid, tx)));
        head = head.child(add_btn);
    }

    if multi_selected {
        let (bw, ba) = if !head_selected { (1.5, 0.75) } else { (1.0, 0.45) };
        head = head.child(selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{hid}")),
            radius::FIELD,
            bw,
            ba,
        ));
    }

    el().key(rc.key(&format!("board-head-host:{hid}")))
        .w_full()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(hid, true, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(hid, true, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_sp, |s| s.board_column_menu(hid, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_col_drag(hid, d, tx)))
        .child(head)
}

fn lens_focus_stage(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    focal_w: f32,
    col_settling: bool,
) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let hid = col_data.key_id(t);
    let panel_surf = c.on_page(c.panel);
    let visible_cards = col_data.filtered_cards(t, rc.filters);

    let header = lens_focus_header(rc, model, ci, col_data, focal_w, visible_cards.len(), col_settling);

    let grid_w = (focal_w - 2.0 * space::PX_12).max(200.0);
    let use_two_cols = focal_w >= LENS_TWO_COL_W;
    let card_inner_w = if use_two_cols {
        ((grid_w - space::PX_10) * 0.5 - 2.0 * space::PX_12).max(120.0)
    } else {
        (grid_w - 2.0 * space::PX_12).max(120.0)
    };

    let col_slot = rc.slot.filter(|sl| sl.parent == SlotParent::Column(ci)).map(|sl| sl.index);
    let col_undo = rc.v.s.board_inline_undo_of(rc.v.view).filter(|u| {
        if u.col_id != hid {
            return false;
        }
        if let Some((pid, _)) = u.parent_sub
            && col_data
                .cards
                .iter()
                .any(|card| card.find_by_id(t, pid).is_some_and(|p| !p.subtasks.is_empty()))
        {
            return false;
        }
        true
    });

    let mut items: Vec<El> = Vec::new();
    let mut slot_placed = false;
    let mut undo_placed = false;
    let mut rest_k = 0usize;
    let mut rendered_cards = 0usize;

    for (card_idx, card) in col_data.cards.iter().enumerate() {
        if let Some(u) = col_undo
            && !undo_placed
            && card_idx == u.slot_idx.min(col_data.cards.len())
        {
            items.push(board_undo_row_el(rc, u, false));
            undo_placed = true;
        }
        let cid = t.nodes[card.node].id;
        if rc.held_card == Some(cid) {
            items.push(held_card_host(rc, cid));
            continue;
        }
        if rc.v.board().hold.stacked_card(cid) {
            continue;
        }
        if col_slot == Some(rest_k) {
            items.push(slot_space_el(rc, false));
            slot_placed = true;
        }
        if card.matches_filters(t, rc.filters) {
            items.push(lens_rich_card(rc, card, hid, card_inner_w, None));
            rendered_cards += 1;
        }
        rest_k += 1;
    }
    if let Some(u) = col_undo
        && !undo_placed
    {
        items.push(board_undo_row_el(rc, u, false));
        undo_placed = true;
    }
    if col_slot.is_some() && !slot_placed {
        items.push(slot_space_el(rc, false));
    }

    let sc_content = rc.scope();
    let mut cards_stack = col()
        .key(rc.key(&format!("board-cards:{hid}")))
        .w_full()
        .gap(space::PX_10)
        .pt(space::PX_8)
        .pb(space::PX_8)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_content, |s| s.board_col_content_laid_out(hid, r[3], tx)));

    if !items.is_empty() {
        if use_two_cols {
            let mut left = col().grow(1.0).min_w(0.0).gap(space::PX_10);
            let mut right = col().grow(1.0).min_w(0.0).gap(space::PX_10);
            for (idx, item) in items.into_iter().enumerate() {
                if idx % 2 == 0 {
                    left = left.child(item);
                } else {
                    right = right.child(item);
                }
            }
            cards_stack = cards_stack.child(
                row()
                    .w_full()
                    .gap(space::PX_10)
                    .items_start()
                    .child(left)
                    .child(right),
            );
        } else {
            for item in items {
                cards_stack = cards_stack.child(item);
            }
        }
    }

    let composing = rc.v.s.board_composer_col_of(rc.v.view) == Some(hid) && !rc.holding;
    if composing && let Some(cm) = &rc.v.board().composer {
        cards_stack = cards_stack.child(composer_el(rc, &cm.edit));
    }

    if rendered_cards == 0 && col_slot.is_none() && !undo_placed && !composing {
        let can_add = rc.editable && !rc.holding;
        let empty = if col_data.cards.is_empty() {
            let sc_add = rc.scope();
            let btn = Button::ghost(rc.v.p, rc.key(&format!("board-col-empty-add:{hid}")), "New task")
                .sm()
                .zone(Zone::Page)
                .leading(icon(&icons::PLUS, 12.0).color(if can_add { c.dim } else { c.faint }))
                .disabled(!can_add)
                .on_press(move |s: &mut App, tx| s.in_view(&sc_add, |s| s.board_new_card(hid, tx)))
                .focusable(false);
            row()
                .key(rc.key(&format!("board-col-empty:{hid}")))
                .w_full()
                .py(space::PX_20)
                .px(space::PX_4)
                .gap(space::PX_12)
                .center_y()
                .child(text(format!("Nothing in {}", n.label)).font(styles::control()).color(c.faint))
                .child(btn)
        } else {
            let empty_msg = if rc.filters.hide_done && !rc.filters.has_tag_filtering() {
                "All done"
            } else {
                "No matching tasks"
            };
            row()
                .key(rc.key(&format!("board-col-empty:{hid}")))
                .w_full()
                .py(space::PX_20)
                .px(space::PX_4)
                .center_y()
                .inert()
                .child(text(empty_msg).font(styles::control()).color(c.faint))
        };
        cards_stack = cards_stack.child(empty);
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

    let sc_cl = rc.scope();
    let c_key = rc.key(&if col_settling { format!("board-col-seat:{hid}") } else { col_key(hid) });
    let bounds_marker = el()
        .key(c_key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_col_laid_out(hid, r, tx)));

    let host_key = rc.key(&if col_settling {
        format!("board-col-seat-host:{hid}")
    } else {
        format!("board-col-host:{hid}")
    });
    let focus_marker = el()
        .key(rc.key(&format!("board-lens-focus:{hid}")))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert();
    let mut stage = col()
        .key(host_key)
        .w(focal_w)
        .h_full()
        .min_h(0.0)
        .fill(panel_surf)
        .border(border::HAIRLINE, c.hairline)
        .border_layout()
        .radius(radius::COLUMN)
        .pt(space::PX_8)
        .px(space::PX_12)
        .pb(space::PX_12)
        .role("region")
        .label(n.label.clone())
        .child_exit(Transition::none())
        .child(bounds_marker)
        .child(focus_marker)
        .child(header)
        .child(cards_scroll);

    if col_settling {
        stage = stage.opacity(0.0);
    }
    stage
}

fn lens_neighbor_stage(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    col_settling: bool,
) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let hid = col_data.key_id(t);
    let hover_anim = rc.hover_anim();
    let (stage_frac, status_col) = lens_stage_status(rc, model, ci, col_data, c.bg);
    let visible_cards = col_data.filtered_cards(t, rc.filters);
    let head_selected = rc.sel == Some(hid) && !col_settling;
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, hid) && !rc.holding && !col_settling;
    let is_drop = rc.slot.is_some_and(|sl| sl.parent == SlotParent::Column(ci));

    let title_st = styles::ui(styles::scale::BODY, styles::weight::SEMIBOLD, page::line(styles::scale::BODY, 1.35));
    let mut rich = ui_map::label(rc.cx, n, title_st, c.strong);
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, col_data.heading);
    }
    let title = rich.el(title_st, c.strong, None).focusable(false).truncate().shrink().min_w(0.0);

    let sc_hl = rc.scope();
    let sc_hf = rc.scope();
    let sc_hm = rc.scope();
    let sc_hd = rc.scope();
    let header = row()
        .key(rc.key(&head_key(hid)))
        .w_full()
        .h(32.0)
        .px(space::PX_8)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::FIELD)
        .role("group")
        .label(n.label.clone())
        .focus_selected(head_selected || multi_selected)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx)))
        .child(progress_circle_labeled(
            rc.key(&format!("board-col-circle:{hid}")),
            progress_pct_label(stage_frac),
            stage_frac,
            status_col,
            ProgressCircleSize::Md,
        ))
        .child(title);

    let sc_content = rc.scope();
    let mut list = col()
        .key(rc.key(&format!("board-cards:{hid}")))
        .w_full()
        .gap(space::PX_2)
        .pt(space::PX_6)
        .pb(space::PX_8)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_content, |s| s.board_col_content_laid_out(hid, r[3], tx)));

    for card in &col_data.cards {
        let cid = t.nodes[card.node].id;
        if rc.held_card == Some(cid) {
            list = list.child(held_card_host(rc, cid));
            continue;
        }
        if rc.v.board().hold.stacked_card(cid) {
            continue;
        }
        if card.matches_filters(t, rc.filters) {
            list = list.child(lens_neighbor_card(rc, card, hid, hid));
        }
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
    .child(list);

    let sc_cl = rc.scope();
    let c_key = rc.key(&if col_settling { format!("board-col-seat:{hid}") } else { col_key(hid) });
    let bounds_marker = el()
        .key(c_key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_col_laid_out(hid, r, tx)));

    let sc_focus = rc.scope();
    let sc_menu = rc.scope();
    let host_key = rc.key(&if col_settling {
        format!("board-col-seat-host:{hid}")
    } else {
        format!("board-col-host:{hid}")
    });
    let mut stage = col()
        .key(host_key)
        .w(LENS_NEIGHBOR_W)
        .h_full()
        .min_h(0.0)
        .py(space::PX_8)
        .px(space::PX_10)
        .radius(radius::COLUMN)
        .cursor(Cursor::Pointer)
        .role("region")
        .label(format!("{}, {} tasks, click to focus", n.label, visible_cards.len()))
        .help(format!("Focus {}", n.label))
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_focus, |s| s.board_set_lens_focus(hid, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_menu, |s| s.board_column_menu(hid, Some((at.x, at.y)), tx)))
        .child_exit(Transition::none())
        .child(bounds_marker)
        .child(
            el().key(rc.key(&format!("board-head-host:{hid}")))
                .w_full()
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_hf, |s| s.board_set_lens_focus(hid, tx)))
                .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_hm, |s| s.board_column_menu(hid, Some((at.x, at.y)), tx)))
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_hd, |s| s.board_col_drag(hid, d, tx)))
                .child(header),
        )
        .child(cards_scroll);

    if !rc.holding && !is_drop {
        stage = stage.hover(c.hover).hover_motion(hover_anim, hover_anim);
    }
    if is_drop {
        stage = stage.child(
            drop_zone(rc.v.p, rc.key(&format!("board-lens-drop:{hid}")), radius::COLUMN, 0.06, 0.75)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        );
    }
    if col_settling {
        stage = stage.opacity(0.0);
    }
    stage
}

fn lens_distant_rail(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    col_settling: bool,
) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let hid = col_data.key_id(t);
    let hover_anim = rc.hover_anim();
    let (stage_frac, status_col) = lens_stage_status(rc, model, ci, col_data, c.bg);
    let visible_cards = col_data.filtered_cards(t, rc.filters);
    let head_selected = rc.sel == Some(hid) && !col_settling;
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, hid) && !rc.holding && !col_settling;
    let is_drop = rc.slot.is_some_and(|sl| sl.parent == SlotParent::Column(ci));

    let count_st = styles::tabular(styles::ui(
        styles::scale::ROW_TITLE,
        styles::weight::SEMIBOLD,
        page::line(styles::scale::ROW_TITLE, 1.25),
    ));
    let count_el = text(visible_cards.len().to_string())
        .key(rc.key(&format!("board-count:{hid}")))
        .font(count_st)
        .color(c.strong);

    let ticks_data: Vec<RailTick> = visible_cards
        .iter()
        .map(|card| {
            let cid = t.nodes[card.node].id;
            RailTick {
                key: rc.key(&format!("board-lens-tick:{cid}")),
                done: board::task_state(t, card.node) == Some(Task::Done),
                selected: rc.sel == Some(cid) || rc.v.s.board_is_multi_selected_of(rc.v.view, cid),
            }
        })
        .collect();
    let ticks = rail_ticks(
        c,
        rc.key(&format!("board-lens-ticks:{hid}")),
        &ticks_data,
        RailTicksSize::Md,
    );

    let name_st = styles::ui(styles::scale::CONTROL, styles::weight::SEMIBOLD, page::line(styles::scale::CONTROL, 1.3));
    let mut rich = ui_map::label(rc.cx, n, name_st, c.dim);
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, col_data.heading);
    }
    let lh = if name_st.line_height > 0.0 { name_st.line_height } else { name_st.size * 1.3 };
    let len = (rune::text::measure(&rich.text, &rich.spans, name_st, None).0.ceil() + 2.0).min(LENS_RAIL_NAME_MAX);
    let rotated_name = rich
        .el(name_st, c.dim, None)
        .focusable(false)
        .truncate()
        .size(len, lh)
        .pin(Some((lh - len) * 0.5), Some((len - lh) * 0.5), None, None)
        .rotate(FRAC_PI_2);
    let name_box = el()
        .key(rc.key(&format!("board-lens-rail-name:{hid}")))
        .size(lh, len)
        .child(rotated_name);

    let sc_cl = rc.scope();
    let sc_hl = rc.scope();
    let sc_focus = rc.scope();
    let sc_menu = rc.scope();
    let sc_drag = rc.scope();

    let c_key = rc.key(&if col_settling { format!("board-col-seat:{hid}") } else { col_key(hid) });
    let bounds_marker = el()
        .key(c_key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_col_laid_out(hid, r, tx)));
    let head_marker = el()
        .key(rc.key(&head_key(hid)))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx)));

    let mut rail = col()
        .key(rc.key(&format!("board-head-host:{hid}")))
        .w(LENS_RAIL_W)
        .h_full()
        .min_h(0.0)
        .py(space::PX_12)
        .gap(space::PX_8)
        .items_center()
        .radius(radius::COLUMN)
        .cursor(Cursor::Pointer)
        .role("region")
        .label(format!("{}, {} tasks, click to focus", n.label, visible_cards.len()))
        .help(format!("Focus {}", n.label))
        .focus_selected(head_selected || multi_selected)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_focus, |s| s.board_set_lens_focus(hid, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_menu, |s| s.board_column_menu(hid, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_drag, |s| s.board_col_drag(hid, d, tx)))
        .child(bounds_marker)
        .child(head_marker)
        .child(progress_circle_labeled(
            rc.key(&format!("board-col-circle:{hid}")),
            progress_pct_label(stage_frac),
            stage_frac,
            status_col,
            ProgressCircleSize::Md,
        ))
        .child(count_el)
        .children(ticks)
        .child(name_box);

    if !rc.holding && !head_selected && !is_drop {
        rail = rail.hover(c.hover).hover_motion(hover_anim, hover_anim);
    }
    if is_drop {
        rail = rail.child(
            drop_zone(rc.v.p, rc.key(&format!("board-lens-drop:{hid}")), radius::COLUMN, 0.06, 0.75)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
        );
    }
    if multi_selected {
        let (bw, ba) = if head_selected { (1.0, 0.45) } else { (1.5, 0.75) };
        rail = rail.child(selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{hid}")),
            radius::COLUMN,
            bw,
            ba,
        ));
    }
    let host_key = rc.key(&if col_settling {
        format!("board-col-seat-host:{hid}")
    } else {
        format!("board-col-host:{hid}")
    });
    let mut host = el().key(host_key).w(LENS_RAIL_W).h_full().min_h(0.0).child_exit(Transition::none()).child(rail);
    if col_settling {
        host = host.opacity(0.0);
    }
    host
}

// ---------------------------------------------------------------------------
// Rich Card & Compact Neighbor Card
// ---------------------------------------------------------------------------

fn lens_rich_card(
    rc: &RenderCtx,
    card_data: &Card,
    scroll_id: u64,
    card_inner_w: f32,
    lane: Option<&str>,
) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let i = card_data.node;
    let n = &t.nodes[i];
    let cid = n.id;
    let selected = rc.sel == Some(cid);
    let settling = rc.settling_card == Some(cid);
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, cid) && !rc.holding && !settling;
    let hover_anim = rc.hover_anim();
    let checked = board::task_state(t, i) == Some(Task::Done);

    let mut face = board::card_face(t, card_data);
    if let Some(lane_tag) = lane {
        face.tags.retain(|tg| !tg.eq_ignore_ascii_case(lane_tag));
    }

    let title_st = styles::ui(
        styles::scale::ROW_TITLE,
        if checked { styles::weight::REGULAR } else { styles::weight::SEMIBOLD },
        page::line(styles::scale::ROW_TITLE, 1.4),
    );
    let title_ink = if checked { c.dim } else { c.strong };
    let mut title_rich = rc.cx.rich(&face.title, Tone::top(title_ink, title_st.size, 1.45));
    if let Some(f) = rc.find {
        title_rich.marks = find_marks(c, &title_rich.text, f, i);
    }
    let title_hits = rc.find.map_or(0, |f| f.matcher.find_ranges(&title_rich.text).len());
    let title_el = title_rich
        .el(title_st, title_ink, None)
        .key(rc.key(&format!("board-card-title:{cid}")))
        .focusable(false)
        .wrap_anywhere()
        .w_full()
        .min_w(0.0);

    let title_box = if checked {
        let done_col = task_progress_color(c, 1.0, c.bg);
        row()
            .w_full()
            .gap(space::PX_6)
            .items_start()
            .child(
                row()
                    .key(rc.key(&format!("board-card-done:{cid}")))
                    .h(title_st.line_height)
                    .center_y()
                    .label("Done")
                    .child(progress_circle(1.0, done_col, ProgressCircleSize::Md)),
            )
            .child(title_el.grow(1.0).min_w(0.0))
    } else {
        title_el
    };

    let mut body_col = col().w_full().gap(space::PX_6).child(title_box);

    if !face.body.is_empty() {
        let body_st = styles::ui(styles::scale::BODY, styles::weight::REGULAR, page::line(styles::scale::BODY, 1.45));
        let mut body_rich = rc.cx.rich(&face.body, Tone::top(c.dim, body_st.size, 1.45));
        if let Some(f) = rc.find {
            body_rich.marks = find_marks_from(c, &body_rich.text, f, i, title_hits);
        }
        let body_el = body_rich
            .el(body_st, c.dim, None)
            .key(rc.key(&format!("board-card-body:{cid}")))
            .focusable(false)
            .wrap_anywhere()
            .w_full()
            .min_w(0.0);
        if face.quote {
            body_col = body_col.child(
                row()
                    .key(rc.key(&format!("board-card-quote:{cid}")))
                    .w_full()
                    .gap(space::PX_8)
                    .items_stretch()
                    .child(el().w(space::PX_2).radius(1.0).fill(c.faint).inert())
                    .child(body_el.grow(1.0).min_w(0.0)),
            );
        } else {
            body_col = body_col.child(body_el);
        }
    }

    let strip = face.image.as_ref().and_then(|img| {
        let pixels = match rc.cx.pic(img) {
            super::super::preview::Pic::Ready(img_ready) => Some(img_ready.pixels().clone()),
            super::super::preview::Pic::Loading => None,
            super::super::preview::Pic::Missing(_) => return None,
        };
        let strip_h = (card_inner_w / 3.0).round().max(56.0);
        let strip = el()
            .key(rc.key(&format!("board-card-image:{cid}")))
            .w_full()
            .h(strip_h)
            .radius(radius::INNER)
            .fill(c.on_page(c.panel))
            .border(border::HAIRLINE, c.hairline)
            .border_layout()
            .role("img")
            .label(if img.alt.is_empty() { "Image".to_string() } else { img.alt.clone() });
        Some(match &pixels {
            Some(px) => strip.child(
                el().w_full()
                    .h_full()
                    .pixels_fit(px, rune::SurfaceFit::Fill)
                    .radius(radius::INNER - 1.0)
                    .clip_rounded(radius::INNER - 1.0),
            ),
            None => strip,
        })
    });
    if let Some(strip) = strip {
        face.marks.retain(|&m| m != board::CardMark::Image);
        body_col = body_col.child(strip);
    }

    if !face.marks.is_empty() {
        let mut marks_row = row().w_full().flex_wrap().gap(space::PX_10).center_y();
        for &mark in &face.marks {
            let ic = match mark {
                board::CardMark::Table => &icons::TABLE,
                board::CardMark::Code => &icons::CODE,
                board::CardMark::Diagram => &icons::DIAGRAM,
                board::CardMark::Image => &icons::IMAGE,
                board::CardMark::Quote => &icons::QUOTE,
            };
            marks_row = marks_row.child(
                row()
                    .key(rc.key(&format!("board-mark:{cid}:{}", mark.key())))
                    .gap(space::PX_6)
                    .center_y()
                    .label(mark.name())
                    .help(format!("{} · click card to preview", mark.name()))
                    .child(icon(ic, 12.0).color(c.dim))
                    .child(text(mark.name()).font(styles::control()).color(c.dim)),
            );
        }
        body_col = body_col.child(marks_row);
    }

    if !card_data.subtasks.is_empty() {
        let dots = card_data.subtask_dots(t);
        let done_n = dots.iter().filter(|&&d| d).count();
        let total_n = dots.len();
        let summary_row = row()
            .key(rc.key(&format!("board-fold:{cid}")))
            .w_full()
            .pt(space::PX_2)
            .justify_end()
            .center_y()
            .child(compact_progress_bar_with_key(
                rc.v.p,
                rc.key(&format!("board-lens-subrail:{cid}")),
                Some(rc.key(&format!("board-dots:{cid}"))),
                done_n,
                total_n,
                c.faint,
                format!("{done_n} of {total_n} subtasks done"),
            ));
        body_col = body_col
            .child(summary_row)
            .child(lens_subtask_list(rc, card_data, scroll_id, 0));
    }

    if !face.tags.is_empty() {
        let mut tags_row = row()
            .key(rc.key(&format!("board-card-tags:{cid}")))
            .w_full()
            .flex_wrap()
            .gap(space::PX_6)
            .center_y()
            .pt(space::PX_2);
        for (ti, tg) in face.tags.iter().enumerate() {
            let matched = rc.find.is_some_and(|f| f.matcher.is_match(tg) || f.matcher.is_match(&format!("#{tg}")));
            let badge = TagBadge::tag(rc.v.p, tg)
                .key(rc.key(&format!("board-card-tag:{cid}:{ti}")))
                .on_surface(c.bg)
                .dimmed(checked)
                .find_match(matched)
                .focusable(false);
            let chip = if !rc.holding {
                let tag_click = tg.clone();
                let sc = rc.scope();
                badge.on_press("link", move |s: &mut App, tx: &mut Tx| {
                    s.in_view(&sc, |s| s.board_toggle_tag_filter(&tag_click, tx));
                })
            } else {
                badge.el()
            };
            tags_row = tags_row.child(chip);
        }
        body_col = body_col.child(tags_row);
    }

    let key = rc.key(&if settling { format!("board-card-seat:{cid}") } else { card_key(cid) });
    let sc_cl = rc.scope();
    let mut card = col()
        .key(key)
        .w_full()
        .py(space::PX_12)
        .px(CARD_PX)
        .gap(space::PX_6)
        .radius(radius::FIELD)
        .fill(c.bg)
        .border(border::HAIRLINE, card_hairline_border(rc.v.p))
        .border_layout()
        .role("listitem")
        .label(n.label.clone())
        .focus_selected((selected || multi_selected) && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_card_laid_out(cid, scroll_id, r, tx)))
        .child(body_col);

    if multi_selected {
        let (bw, ba) = if !selected { (1.5, 0.75) } else { (1.0, 0.45) };
        card = card.child(selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{cid}")),
            radius::FIELD,
            bw,
            ba,
        ));
    }

    if settling {
        card = card.opacity(0.0);
    } else {
        let sc_hv = rc.scope();
        card = card.on_hover_change(move |s: &mut App, inside, tx| s.in_view(&sc_hv, |s| s.board_hover_card(cid, inside, tx)));
        if !rc.holding {
            card = card.hover_group().hover_motion(hover_anim, hover_anim);
            if !selected {
                card = card.hover(c.hover);
            }
        }
        if selected && !rc.holding {
            card = card.paint_order(10);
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
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_sp, |s| s.board_card_menu(cid, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(cid, d, tx)))
        .child(card)
}

fn lens_subtask_list(rc: &RenderCtx, parent: &Card, scroll_id: u64, depth: usize) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let pid = t.nodes[parent.node].id;
    let sub_slot = rc.slot.filter(|sl| sl.parent == SlotParent::Card(parent.node)).map(|sl| sl.index);
    let sub_undo = rc
        .v
        .s
        .board_inline_undo_of(rc.v.view)
        .filter(|u| u.parent_sub.is_some_and(|(id, _)| id == pid));

    let sc_sl = rc.scope();
    let mut rows = col()
        .key(rc.key(&format!("board-subs:{pid}")))
        .w_full()
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_sl, |s| s.board_sub_list_laid_out(pid, r, tx)));

    if depth == 0 {
        rows = rows
            .pt(space::PX_4)
            .child(el().h(border::HAIRLINE).mx(ROW_PX).mb(space::PX_4).fill(c.hairline).inert());
    } else {
        rows = rows.pl(LENS_SUB_INDENT);
    }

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
        rows = rows.child(lens_subtask_row(rc, sub, scroll_id, depth + 1));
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
    if depth == 0 { el().mx(-ROW_PX).child(rows) } else { rows }
}

fn lens_subtask_row(rc: &RenderCtx, sub: &Card, scroll_id: u64, depth: usize) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let i = sub.node;
    let sid = t.nodes[i].id;
    let checked = board::task_state(t, i) == Some(Task::Done);
    let selected = rc.sel == Some(sid);
    let settling = rc.settling_card == Some(sid);
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, sid) && !rc.holding && !settling;
    let editable = rc.editable && !rc.holding;
    let sm = CheckboxSize::Sm;
    let face = board::card_face(t, sub);
    let st = styles::ui(styles::scale::CONTROL, styles::weight::REGULAR, page::line(styles::scale::CONTROL, 1.35));
    let bx = page::task_box(st.size);
    let scale = bx / sm.box_px();
    let row_h = if editable { ROW_H } else { st.line_height };
    let label_top = (row_h - st.line_height) * 0.5;
    let box_y = crate::theme::px(label_top + crate::ui::baseline(st) - bx);

    let check = if editable {
        let tip = if checked { "Mark not done" } else { "Mark done" };
        let target = size::CONTROL_BAR.max(size::CONTROL_BAR * scale).max(bx);
        let pad = (target - bx) * 0.5;
        let sc_t = rc.scope();
        let ctrl = checkbox_control(
            rc.v.p,
            rc.key(&format!("board-subtask-check:{sid}")),
            t.nodes[i].label.clone(),
            checked,
            sm,
            scale,
            Zone::Page,
            move |s: &mut App, tx| s.in_view(&sc_t, |s| s.board_toggle_task(sid, tx)),
        )
        .focusable(false)
        .help(tip);
        el().size(bx, row_h).child(ctrl.pin(Some(-pad), Some(box_y - pad), None, None))
    } else {
        el().size(bx, row_h).child(checkbox_box_sized(rc.v.p, checked, sm, scale).pin(Some(0.0), Some(box_y), None, None))
    };

    let ink = if checked { c.dim } else { c.text };
    let mut rich = rc.cx.rich(&face.title, Tone::top(ink, st.size, 1.45));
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

    let sc_l = rc.scope();
    let key = rc.key(&if settling { format!("board-subtask-seat:{sid}") } else { format!("board-subtask:{sid}") });
    let mut row_el = row()
        .key(key)
        .w_full()
        .h(ROW_H)
        .px(ROW_PX)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::CONTROL)
        .role("listitem")
        .label(t.nodes[i].label.clone())
        .focus_selected((selected || multi_selected) && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.board_card_laid_out(sid, scroll_id, r, tx)))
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
        row_el = row_el.on_hover_change(move |s: &mut App, inside, tx| s.in_view(&sc_hv, |s| s.board_hover_subtask(sid, inside, tx)));
        if !rc.holding {
            let hover_anim = rc.hover_anim();
            row_el = row_el.hover_group().hover_motion(hover_anim, hover_anim);
            if !selected {
                row_el = row_el.hover(c.hover);
            }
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
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_sp, |s| s.board_card_menu(sid, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(sid, d, tx)))
        .child(row_el.paint_order(if selected { 10 } else { 5 }));

    if sub.subtasks.is_empty() {
        host
    } else {
        col()
            .key(rc.key(&format!("board-subtask-group:{sid}")))
            .w_full()
            .child(host)
            .child(lens_subtask_list(rc, sub, scroll_id, depth))
    }
}

fn lens_neighbor_card(
    rc: &RenderCtx,
    card_data: &Card,
    col_hid: NodeId,
    scroll_id: u64,
) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let i = card_data.node;
    let n = &t.nodes[i];
    let cid = n.id;
    let selected = rc.sel == Some(cid);
    let settling = rc.settling_card == Some(cid);
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, cid) && !rc.holding && !settling;
    let checked = board::task_state(t, i) == Some(Task::Done);
    let hover_anim = rc.hover_anim();

    let face = board::card_face(t, card_data);
    let st = styles::ui(styles::scale::CONTROL, styles::weight::REGULAR, 17.0);
    let ink = if selected {
        c.strong
    } else if checked {
        c.faint
    } else {
        c.dim
    };
    let mut rich = rc.cx.rich(&face.title, Tone::top(ink, st.size, 1.45));
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, i);
    }

    let title_w = (LENS_NEIGHBOR_W - 2.0 * space::PX_10 - 2.0 * space::PX_8 - 12.0 - space::PX_6).max(60.0);
    let anywhere = rune::text::RichLayoutOptions::new().wrap_anywhere();
    let full_h = if rich.text.is_empty() {
        st.line_height
    } else {
        rune::text::measure_with(&rich.text, &rich.spans, st, Some(title_w), anywhere).1.max(st.line_height)
    };
    let max_h = (st.line_height * 2.0).ceil();
    let has_marks = !rich.marks.is_empty();
    let title_el = rich
        .el(st, ink, None)
        .key(rc.key(&format!("board-card-title:{cid}")))
        .focusable(false)
        .wrap_anywhere()
        .w_full()
        .min_w(0.0);
    let title_box = if full_h > max_h + 1.0 && !has_marks {
        col()
            .w_full()
            .child(el().w_full().h(max_h).clip_rounded(0.0).child(title_el))
            .child(super::super::components::overflow_dots_row(rc.key(&format!("board-card-more:{cid}")), c.faint))
    } else {
        title_el
    };

    let (sub_done, sub_total) = if card_data.subtasks.is_empty() {
        (0, 0)
    } else {
        let dots = card_data.subtask_dots(t);
        (dots.iter().filter(|&&d| d).count(), dots.len())
    };
    let card_frac = board::card_progress_fraction(checked, sub_done, sub_total);
    let glyph_col = task_progress_color(c, card_frac, c.bg);

    let key = rc.key(&if settling { format!("board-card-seat:{cid}") } else { card_key(cid) });
    let sc_cl = rc.scope();
    let mut item = row()
        .key(key)
        .w_full()
        .py(space::PX_6)
        .px(space::PX_8)
        .radius(radius::CONTROL)
        .gap(space::PX_6)
        .items_start()
        .role("listitem")
        .label(n.label.clone())
        .focus_selected((selected || multi_selected) && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_card_laid_out(cid, scroll_id, r, tx)))
        .child(el().mt(2.5).child(progress_circle(card_frac, glyph_col, ProgressCircleSize::Sm)))
        .child(title_box.grow(1.0).min_w(0.0));

    if multi_selected {
        let (bw, ba) = if !selected { (1.5, 0.75) } else { (1.0, 0.45) };
        item = item.child(selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{cid}")),
            radius::CONTROL,
            bw,
            ba,
        ));
    }

    if settling {
        item = item.opacity(0.0);
    } else {
        let sc_hv = rc.scope();
        item = item.on_hover_change(move |s: &mut App, inside, tx| s.in_view(&sc_hv, |s| s.board_hover_card(cid, inside, tx)));
        if !rc.holding {
            item = item.hover_group().hover_motion(hover_anim, hover_anim);
            if !selected {
                item = item.hover(c.hover);
            }
        }
        if selected && !rc.holding {
            item = item.paint_order(10);
        }
    }

    let sc_p = rc.scope();
    let sc_dp = rc.scope();
    let sc_sp = rc.scope();
    let sc_dr = rc.scope();
    let host_key = rc.key(&if settling {
        format!("board-card-seat-host:{cid}")
    } else {
        format!("board-card-host:{cid}")
    });
    el().key(host_key)
        .w_full()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            s.in_view(&sc_p, |s| {
                s.board_set_lens_focus(col_hid, tx);
                s.board_click(cid, false, false, tx);
            });
        })
        .on_double_press(move |s: &mut App, tx: &mut Tx| {
            s.in_view(&sc_dp, |s| {
                s.board_set_lens_focus(col_hid, tx);
                s.board_click(cid, false, true, tx);
            });
        })
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_sp, |s| s.board_card_menu(cid, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(cid, d, tx)))
        .child(item)
}

// ---------------------------------------------------------------------------
// 2. Swimlanes mode (`lanes.is_some()`)
// ---------------------------------------------------------------------------

fn lens_swimlanes_row(
    rc: &RenderCtx,
    model: &board::Board,
    lanes: &[Swimlane],
    focus_ci: usize,
    folded_lanes: &HashSet<String>,
    drag: SwimlaneDrag,
    metrics: SwimlaneMetrics,
) -> El {
    let SwimlaneDrag { held_col, settling_col, col_drag_slot, slot_w } = drag;
    let SwimlaneMetrics { col_w, outer_pad, top_pad, .. } = metrics;
    let c = &rc.cx.look.c;
    let t = rc.t;
    let panel_surf = c.on_page(c.panel);
    let hover_anim = rc.hover_anim();
    let sub_t = rc.sub_transition();
    let new_col_w = rc.v.board().new_column.as_ref().map(|_| col_w);
    let lm = lens_viewport_metrics(rc, model, focus_ci, held_col, col_drag_slot.map(|_| slot_w), new_col_w, outer_pad);

    // Exact x-offset of the focused stage inside `lm.row_inner_w` so one continuous card backdrop
    // spans both header and body with zero seam.
    let mut focal_x = 0.0f32;
    let mut found_focal = false;
    let mut seen = 0usize;
    for (ci, col_data) in model.columns.iter().enumerate() {
        let hid = col_data.key_id(t);
        if held_col == Some(hid) || rc.v.board().hold.stacked_column(hid) {
            continue;
        }
        if seen > 0 {
            focal_x += LENS_GAP;
        }
        if ci == focus_ci {
            found_focal = true;
            break;
        }
        focal_x += match ci.abs_diff(focus_ci) {
            1 => LENS_NEIGHBOR_W,
            _ => LENS_RAIL_W,
        };
        seen += 1;
    }

    // 1. Sticky top stage headers matching the exact 3 zoom widths.
    let mut headers_row = row()
        .key(rc.key("board-lane-headers"))
        .w(lm.row_inner_w)
        .gap(LENS_GAP)
        .items_stretch()
        .paint_order(1)
        .motion(rc.glide_spring())
        .child_exit(Transition::none());

    let mut col_slot_placed = false;
    let mut heading_k = 0usize;
    for (ci, col_data) in model.columns.iter().enumerate() {
        let hid = col_data.key_id(t);
        if held_col == Some(hid) {
            headers_row = headers_row.child(held_col_host(rc, hid));
            continue;
        }
        if rc.v.board().hold.stacked_column(hid) {
            continue;
        }
        if col_drag_slot == Some(heading_k) {
            headers_row = headers_row.child(col_slot_space_el(rc, slot_w, LENS_HEAD_H));
            col_slot_placed = true;
        }
        heading_k += 1;
        let col_settling = settling_col == Some(hid);
        let dist = ci.abs_diff(focus_ci);
        let n = &t.nodes[col_data.heading];
        let visible_count = col_data.filtered_cards(t, rc.filters).len();

        let sc_cl = rc.scope();
        let bounds_marker = el()
            .key(rc.key(&if col_settling { format!("board-col-seat:{hid}") } else { col_key(hid) }))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_col_laid_out(hid, r, tx)));

        let host_key = rc.key(&if col_settling {
            format!("board-col-seat-host:{hid}")
        } else {
            format!("board-col-host:{hid}")
        });
        let mut head_cell = match dist {
            0 => {
                let header = lens_focus_header(rc, model, ci, col_data, lm.focal_w, visible_count, col_settling);
                let mut cell = col()
                    .key(host_key)
                    .w(lm.focal_w)
                    .pt(space::PX_8)
                    .px(space::PX_12)
                    .child(bounds_marker)
                    .child(header);
                if rc.v.s.board_composer_col_of(rc.v.view) == Some(hid)
                    && rc.v.s.board_composer_cell_of(rc.v.view).is_none()
                    && !rc.holding
                    && let Some(cm) = &rc.v.board().composer
                {
                    cell = cell.child(el().w_full().pb(space::PX_8).child(composer_el(rc, &cm.edit)));
                }
                cell
            }
            1 => {
                let (stage_frac, status_col) = lens_stage_status(rc, model, ci, col_data, c.bg);
                let title_st = styles::ui(styles::scale::BODY, styles::weight::SEMIBOLD, page::line(styles::scale::BODY, 1.35));
                let mut rich = ui_map::label(rc.cx, n, title_st, c.strong);
                if let Some(f) = rc.find {
                    rich.marks = find_marks(c, &rich.text, f, col_data.heading);
                }
                let title = rich.el(title_st, c.strong, None).focusable(false).truncate().shrink().min_w(0.0);
                let head_selected = rc.sel == Some(hid) && !col_settling;
                let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, hid) && !rc.holding && !col_settling;
                let sc_hl = rc.scope();
                let sc_f = rc.scope();
                let sc_m = rc.scope();
                let sc_d = rc.scope();
                let mut cell = row()
                    .key(rc.key(&format!("board-head-host:{hid}")))
                    .w(LENS_NEIGHBOR_W)
                    .h(LENS_HEAD_H + space::PX_8)
                    .pt(space::PX_8)
                    .px(space::PX_10)
                    .gap(space::PX_8)
                    .center_y()
                    .radius(radius::COLUMN)
                    .cursor(Cursor::Pointer)
                    .role("group")
                    .label(format!("{}, {} tasks, click to focus", n.label, visible_count))
                    .help(format!("Focus {}", n.label))
                    .focus_selected(head_selected || multi_selected)
                    .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_f, |s| s.board_set_lens_focus(hid, tx)))
                    .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_m, |s| s.board_column_menu(hid, Some((at.x, at.y)), tx)))
                    .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_d, |s| s.board_col_drag(hid, d, tx)))
                    .child(bounds_marker)
                    .child(
                        el().key(rc.key(&head_key(hid)))
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .inert()
                            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx))),
                    )
                    .child(progress_circle_labeled(
                        rc.key(&format!("board-col-circle:{hid}")),
                        progress_pct_label(stage_frac),
                        stage_frac,
                        status_col,
                        ProgressCircleSize::Md,
                    ))
                    .child(title);
                if !rc.holding {
                    cell = cell.hover(c.hover).hover_motion(hover_anim, hover_anim);
                }
                el().key(host_key).w(LENS_NEIGHBOR_W).child(cell)
            }
            _ => {
                let (stage_frac, status_col) = lens_stage_status(rc, model, ci, col_data, c.bg);
                let count_st = styles::tabular(styles::ui(
                    styles::scale::CONTROL,
                    styles::weight::SEMIBOLD,
                    page::line(styles::scale::CONTROL, 1.3),
                ));
                let count_el = text(visible_count.to_string())
                    .key(rc.key(&format!("board-count:{hid}")))
                    .font(count_st)
                    .color(c.strong);
                let head_selected = rc.sel == Some(hid) && !col_settling;
                let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, hid) && !rc.holding && !col_settling;
                let sc_hl = rc.scope();
                let sc_f = rc.scope();
                let sc_m = rc.scope();
                let sc_d = rc.scope();
                let mut cell = row()
                    .key(rc.key(&format!("board-head-host:{hid}")))
                    .w(LENS_RAIL_W)
                    .h(LENS_HEAD_H + space::PX_8)
                    .pt(space::PX_8)
                    .gap(space::PX_4)
                    .center()
                    .radius(radius::COLUMN)
                    .cursor(Cursor::Pointer)
                    .role("region")
                    .label(format!("{}, {} tasks, click to focus", n.label, visible_count))
                    .help(format!("Focus {}", n.label))
                    .focus_selected(head_selected || multi_selected)
                    .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_f, |s| s.board_set_lens_focus(hid, tx)))
                    .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_m, |s| s.board_column_menu(hid, Some((at.x, at.y)), tx)))
                    .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_d, |s| s.board_col_drag(hid, d, tx)))
                    .child(bounds_marker)
                    .child(
                        el().key(rc.key(&head_key(hid)))
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .inert()
                            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx))),
                    )
                    .child(progress_circle_labeled(
                        rc.key(&format!("board-col-circle:{hid}")),
                        progress_pct_label(stage_frac),
                        stage_frac,
                        status_col,
                        ProgressCircleSize::Md,
                    ))
                    .child(count_el);
                if !rc.holding {
                    cell = cell.hover(c.hover).hover_motion(hover_anim, hover_anim);
                }
                el().key(host_key).w(LENS_RAIL_W).child(cell)
            }
        };

        if col_settling {
            head_cell = head_cell.opacity(0.0);
        }
        headers_row = headers_row.child(head_cell);
    }

    if col_drag_slot.is_some() && !col_slot_placed {
        headers_row = headers_row.child(col_slot_space_el(rc, slot_w, LENS_HEAD_H));
    }
    if let Some(nc) = &rc.v.board().new_column {
        headers_row = headers_row.child(new_column_header_box(rc, model.columns.len(), col_w, &nc.edit));
    }

    // 2. Vertically scrollable swimlanes stack sharing the exact 3 zoom widths.
    let grid_w = (lm.focal_w - 2.0 * space::PX_12).max(200.0);
    let use_two_cols = lm.focal_w >= LENS_TWO_COL_W;
    let card_inner_w = if use_two_cols {
        ((grid_w - space::PX_10) * 0.5 - 2.0 * space::PX_12).max(120.0)
    } else {
        (grid_w - 2.0 * space::PX_12).max(120.0)
    };
    let lane_title_st = styles::ui(styles::scale::CONTROL, styles::weight::SEMIBOLD, page::line(styles::scale::CONTROL, 1.3));
    let lane_count_st = styles::tabular(styles::small());

    let sc_lanes_h = rc.scope();
    let mut lanes_stack = col()
        .key(rc.key("board-lanes-stack"))
        .w(lm.row_inner_w)
        .pt(space::PX_4)
        .pb(space::PX_12)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_lanes_h, |s| s.board_col_content_laid_out(LANES_SCROLL_ID, r[3], tx)));

    for lane in lanes {
        let lane_key = lane.key();
        let lane_title = lane.title();
        let is_expanded = !folded_lanes.contains(&lane_key);
        let lane_total: usize = model
            .columns
            .iter()
            .map(|col_data| {
                col_data
                    .cards
                    .iter()
                    .filter(|card| lane.matches_card(t, card) && card.matches_filters(t, rc.filters))
                    .count()
            })
            .sum();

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
                    rune::Key::Right | rune::Key::Text(_)
                        if matches!(&ev.key, rune::Key::Right) || matches!(&ev.key, rune::Key::Text(k) if k == "]") =>
                    {
                        s.board_set_lane_folded(&lk_key, false, tx);
                        true
                    }
                    rune::Key::Left | rune::Key::Text(_)
                        if matches!(&ev.key, rune::Key::Left) || matches!(&ev.key, rune::Key::Text(k) if k == "[") =>
                    {
                        s.board_set_lane_folded(&lk_key, true, tx);
                        true
                    }
                    rune::Key::Up | rune::Key::Down | rune::Key::Enter => {
                        s.board_toggle_lane_fold(&lk_key, tx);
                        true
                    }
                    rune::Key::Text(k) if k == "f" => {
                        s.board_toggle_lane_fold(&lk_key, tx);
                        true
                    }
                    _ => false,
                })
            });

        let label_bg = if focus_ci == 0 { panel_surf } else { c.bg };
        let lane_title_el = if let Some(tg) = lane.tag.as_deref() {
            TagBadge::tag(rc.v.p, tg)
                .key(rc.key(&format!("board-lane-title:{lane_key}")))
                .on_surface(label_bg)
                .el()
        } else {
            text("Untagged")
                .key(rc.key(&format!("board-lane-title:{lane_key}")))
                .font(lane_title_st)
                .color(c.strong)
        };
        let label_pill = row()
            .key(rc.key(&format!("board-lane-label:{lane_key}")))
            .h(size::CONTROL_PANEL)
            .pl(space::PX_2)
            .pr(space::PX_8)
            .gap(space::PX_6)
            .center_y()
            .radius(radius::CONTROL)
            .cursor(Cursor::Pointer)
            .hover(c.hover)
            .hover_motion(hover_anim, hover_anim)
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_lr, |s| s.board_toggle_lane_fold(&lk_row, tx)))
            .child(fold_btn)
            .child(lane_title_el)
            .child(
                text(lane_total.to_string())
                    .key(rc.key(&format!("board-lane-count:{lane_key}")))
                    .font(lane_count_st)
                    .color(c.faint),
            );

        let left_inset = if focus_ci == 0 { space::PX_10 } else { 0.0 };
        let lane_head = el()
            .key(rc.key(&format!("board-lane-head:{lane_key}")))
            .w_full()
            .h(32.0)
            .child(
                row()
                    .pin(Some(left_inset), Some(0.0), None, None)
                    .h(32.0)
                    .center_y()
                    .paint_order(2)
                    .child(label_pill),
            );

        let lane_body = is_expanded.then(|| {
            let mut lane_row = row()
                .key(rc.key(&format!("board-lane-row:{lane_key}")))
                .w_full()
                .gap(LENS_GAP)
                .items_stretch()
                .transition(sub_t);

            for (ci, col_data) in model.columns.iter().enumerate() {
                let hid = col_data.key_id(t);
                if held_col == Some(hid) || rc.v.board().hold.stacked_column(hid) {
                    continue;
                }
                let dist = ci.abs_diff(focus_ci);
                let is_drop = rc.slot.is_some_and(|sl| sl.parent == SlotParent::Column(ci))
                    && rc.target_lane.as_ref().is_some_and(|tl| tl == &lane.tag);

                let cell = match dist {
                    0 => {
                        let lane_undo = rc.v.s.board_inline_undo_of(rc.v.view).filter(|u| {
                            u.col_id == hid
                                && u.lane_tag.as_deref().map(str::to_ascii_lowercase)
                                    == lane.tag.as_deref().map(str::to_ascii_lowercase)
                        });
                        let mut lane_items: Vec<El> = Vec::new();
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
                                lane_items.push(board_undo_row_el(rc, u, false));
                                lane_undo_placed = true;
                                drawn = true;
                            }
                            let cid = t.nodes[card.node].id;
                            if rc.held_card == Some(cid) {
                                lane_items.push(held_card_host(rc, cid));
                                drawn = true;
                                continue;
                            }
                            if card.matches_filters(t, rc.filters) {
                                lane_items.push(lens_rich_card(
                                    rc,
                                    card,
                                    LANES_SCROLL_ID,
                                    card_inner_w,
                                    lane.tag.as_deref(),
                                ));
                                drawn = true;
                            }
                            lane_idx += 1;
                        }
                        if let Some(u) = lane_undo
                            && !lane_undo_placed
                        {
                            lane_items.push(board_undo_row_el(rc, u, false));
                            drawn = true;
                        }

                        let sc_cell = rc.scope();
                        let lt_layout = lane.tag.clone();
                        let mut cell = col()
                            .key(rc.key(&format!("board-lane-cell:{hid}:{lane_key}")))
                            .w(lm.focal_w)
                            .min_h(32.0)
                            .px(space::PX_12)
                            .pt(space::PX_4)
                            .pb(space::PX_8)
                            .gap(space::PX_10)
                            .motion(rc.glide_spring())
                            .child_exit(Transition::none())
                            .on_layout_tx(move |s: &mut App, r, tx| {
                                s.in_view(&sc_cell, |s| s.board_lane_cell_laid_out(ci, lt_layout.clone(), r, tx))
                            });

                        if !lane_items.is_empty() {
                            if use_two_cols {
                                let mut left = col().grow(1.0).min_w(0.0).gap(space::PX_10);
                                let mut right = col().grow(1.0).min_w(0.0).gap(space::PX_10);
                                for (idx, item) in lane_items.into_iter().enumerate() {
                                    if idx % 2 == 0 {
                                        left = left.child(item);
                                    } else {
                                        right = right.child(item);
                                    }
                                }
                                cell = cell.child(
                                    row()
                                        .w_full()
                                        .gap(space::PX_10)
                                        .items_start()
                                        .child(left)
                                        .child(right),
                                );
                            } else {
                                for item in lane_items {
                                    cell = cell.child(item);
                                }
                            }
                        }

                        if rc.v.s.board_composer_cell_of(rc.v.view) == Some((hid, lane.tag.as_deref()))
                            && !rc.holding
                            && let Some(cm) = &rc.v.board().composer
                        {
                            cell = cell.child(composer_el(rc, &cm.edit));
                            drawn = true;
                        }

                        if !drawn && !rc.holding && rc.editable {
                            let lt_add = lane.tag.clone();
                            let sc_add = rc.scope();
                            let add_btn = Button::ghost(
                                rc.v.p,
                                rc.key(&format!("board-lane-add:{hid}:{lane_key}")),
                                "New task",
                            )
                            .sm()
                            .zone(Zone::Page)
                            .leading(icon(&icons::PLUS, 12.0).color(c.dim))
                            .aria_label(format!("New task in {lane_title}"))
                            .on_press(move |s: &mut App, tx| s.in_view(&sc_add, |s| s.board_new_card_in_lane(hid, lt_add.clone(), tx)))
                            .focusable(false)
                            .group_opacity(0.0, 1.0);
                            cell = cell
                                .hover_group()
                                .hover_motion(hover_anim, hover_anim)
                                .child(row().w_full().h(36.0).center().child(add_btn));
                        }

                        if is_drop {
                            cell = cell.child(
                                drop_zone(
                                    rc.v.p,
                                    rc.key(&format!("board-lane-drop:{hid}:{lane_key}")),
                                    radius::FIELD,
                                    0.06,
                                    0.75,
                                )
                                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
                            );
                        }
                        cell
                    }
                    1 => {
                        let sc_cell = rc.scope();
                        let sc_focus = rc.scope();
                        let lt_layout = lane.tag.clone();
                        let mut cell = col()
                            .key(rc.key(&format!("board-lane-cell:{hid}:{lane_key}")))
                            .w(LENS_NEIGHBOR_W)
                            .px(space::PX_10)
                            .pb(space::PX_10)
                            .gap(space::PX_2)
                            .cursor(Cursor::Pointer)
                            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_focus, |s| s.board_set_lens_focus(hid, tx)))
                            .on_layout_tx(move |s: &mut App, r, tx| {
                                s.in_view(&sc_cell, |s| s.board_lane_cell_laid_out(ci, lt_layout.clone(), r, tx))
                            });

                        for card in &col_data.cards {
                            if !lane.matches_card(t, card) {
                                continue;
                            }
                            let cid = t.nodes[card.node].id;
                            if rc.held_card == Some(cid) {
                                cell = cell.child(held_card_host(rc, cid));
                                continue;
                            }
                            if card.matches_filters(t, rc.filters) {
                                cell = cell.child(lens_neighbor_card(rc, card, hid, LANES_SCROLL_ID));
                            }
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
                        cell
                    }
                    _ => {
                        let sc_cell = rc.scope();
                        let sc_focus = rc.scope();
                        let lt_layout = lane.tag.clone();
                        let mut cell = row()
                            .key(rc.key(&format!("board-lane-cell:{hid}:{lane_key}")))
                            .w(LENS_RAIL_W)
                            .flex_wrap()
                            .justify_center()
                            .items_start()
                            .gap(space::PX_4)
                            .py(space::PX_6)
                            .px(space::PX_8)
                            .cursor(Cursor::Pointer)
                            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_focus, |s| s.board_set_lens_focus(hid, tx)))
                            .on_layout_tx(move |s: &mut App, r, tx| {
                                s.in_view(&sc_cell, |s| s.board_lane_cell_laid_out(ci, lt_layout.clone(), r, tx))
                            });

                        for card in &col_data.cards {
                            if !lane.matches_card(t, card) || !card.matches_filters(t, rc.filters) {
                                continue;
                            }
                            let cid = t.nodes[card.node].id;
                            let done = board::task_state(t, card.node) == Some(Task::Done);
                            let is_sel = rc.sel == Some(cid) || rc.v.s.board_is_multi_selected_of(rc.v.view, cid);
                            let tick_col = if is_sel {
                                c.accent
                            } else if done {
                                c.faint
                            } else {
                                c.dim
                            };
                            cell = cell.child(
                                el().key(rc.key(&format!("board-lens-tick:{cid}")))
                                    .size(14.0, 3.0)
                                    .radius(2.0)
                                    .fill(tick_col),
                            );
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
                        cell
                    }
                };

                lane_row = lane_row.child(cell);
            }
            if new_col_w.is_some() {
                lane_row = lane_row.child(el().w(col_w));
            }
            lane_row
        });

        let lane_clip = el()
            .key(rc.key(&format!("board-lane-clip:{lane_key}")))
            .w_full()
            .clip_soft(0.0)
            .motion(rc.glide_spring())
            .child_exit(sub_t)
            .children(lane_body);

        lanes_stack = lanes_stack.child(
            col()
                .key(rc.key(&format!("board-lane:{lane_key}")))
                .w_full()
                .motion(rc.glide_spring())
                .child_exit(Transition::none())
                .child(lane_head)
                .child(lane_clip),
        );
    }

    let row_h = lm.view_h.max(160.0);
    let stage_h = (row_h - top_pad).max(120.0);
    let lanes_max_h = (stage_h - outer_pad - (LENS_HEAD_H + space::PX_8)).max(100.0);
    let sc_lv = rc.scope();
    let sc_br = rc.scope();
    let lanes_scroll = bind_col_scroll(
        col()
            .key(rc.key("board-lanes-scroll"))
            .w(lm.row_inner_w)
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
    .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_lv, |s| s.board_col_view_laid_out(LANES_SCROLL_ID, r, tx)))
    .child(lanes_stack);

    let focal_backdrop = found_focal.then(|| {
        el().key(rc.key("board-lens-focal-backdrop"))
            .pin(Some(focal_x), Some(0.0), None, Some(outer_pad))
            .w(lm.focal_w)
            .fill(panel_surf)
            .border(border::HAIRLINE, c.hairline)
            .border_layout()
            .radius(radius::COLUMN)
            .inert()
    });

    let stage_wrap = col()
        .w(lm.row_inner_w)
        .h(stage_h)
        .pb(outer_pad)
        .children(focal_backdrop)
        .child(headers_row)
        .child(lanes_scroll);

    col()
        .key(rc.key("board-row"))
        .w((lm.row_inner_w + 2.0 * outer_pad).max(lm.view_w))
        .items_center()
        .pt(top_pad)
        .px(outer_pad)
        .h(row_h)
        .max_h(row_h)
        .clip_soft(0.0)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_br, |s| s.board_row_laid_out(r, tx)))
        .child(stage_wrap)
}
