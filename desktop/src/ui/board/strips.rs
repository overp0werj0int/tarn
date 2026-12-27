//! B3 Strips Kanban layout (`board::Layout::Strips`):
//! "An issue tracker in one column of text. Every task is a 30 pt strip addressed by its line in Board.md."
//!
//! Single full-width vertically scrolling list (zero horizontal scroll) with collapsible stage or
//! swimlane groups, `30 pt` task strips showing 1-based line number, interactive checkbox, title +
//! inline media/block glyphs + running excerpt, fixed-width right-aligned unified tag pills (or
//! workflow stage pips and stage column name in Swimlanes mode), fixed-width right-aligned subtask
//! progress bar, and expandable `26 pt` indented subtask rows with a `1 pt` vertical guide line.

use std::collections::HashSet;

use rune::{Cursor, Drag, El, ScrollSpec, Transition, Tx, col, el, icon, row, text};

use super::column::{board_undo_row_el, composer_el, head_count, held_card_host, new_column_header_box};
use super::drag::{hold_overlay, slot_el, slot_space_el};
use super::{
    RenderCtx, bind_col_scroll, board_header_el, board_multi_bar, board_selection_layer, card_body_style,
    card_text_style, card_title_style, empty_board, find_marks, find_marks_from, strips_max_w,
};
use super::super::components::{
    COMPACT_PROGRESS_W, CheckboxSize, IconButton, IconButtonSize, ProgressCircleSize, TagBadge, checkbox_box_sized,
    checkbox_control, column_progress_color, compact_progress_bar, compact_progress_inline, progress_circle_labeled,
    progress_circle_toggle, progress_pct_label, selection_overlay, stage_pips, tag_pill_measure_w, task_progress_color,
};
use super::super::icons;
use super::super::map as ui_map;
use super::super::preview::Tone;
use super::super::styles;
use super::super::tokens::{Zone, border, radius, size, space};
use crate::app::App;
use crate::blocks::{Doc, Task};
use crate::board::{self, Card, CardMark, Column, SlotParent, Swimlane};
use crate::board_app::{LANES_SCROLL_ID, card_key, col_key, head_key};
use crate::map::NodeId;
use crate::page;

/// Strip row height (`30 pt`).
const STRIP_H: f32 = 30.0;
/// Indented subtask row height (`26 pt`).
const SUBTASK_STRIP_H: f32 = 26.0;
/// Shared right padding for group headers, lane headers, and task strips so columns align vertically.
const STRIP_PR: f32 = space::PX_12;
/// Fixed line-number column width (`30 pt`, right-aligned, paired with `6 pt` row left padding).
const STRIP_LINE_W: f32 = 30.0;
/// Fixed tags column width in Columns mode (`184 pt`).
const STRIP_TAGS_W: f32 = 184.0;
/// Fixed column-status column width in Swimlanes mode (`168 pt`: `stage_pips` + `88 pt` stage name).
const STRIP_STATUS_W: f32 = 168.0;

fn mark_icon(mark: CardMark) -> &'static rune::Icon {
    match mark {
        CardMark::Table => &icons::TABLE,
        CardMark::Code => &icons::CODE,
        CardMark::Diagram => &icons::DIAGRAM,
        CardMark::Image => &icons::IMAGE,
        CardMark::Quote => &icons::QUOTE,
    }
}

fn col_stage_circle(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    surface: rune::Color,
) -> (f32, rune::Color) {
    let hid = col_data.key_id(rc.t);
    let is_done = rc.done_col_heading == Some(hid);
    let label = &rc.t.nodes[col_data.heading].label;
    let frac = board::column_stage_fraction(ci, model.columns.len(), is_done);
    let col = column_progress_color(&rc.cx.look.c, label, is_done, surface);
    (frac, col)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn strips_board(
    rc: &RenderCtx,
    doc: &Doc,
    model: &board::Board,
    lanes: Option<&[Swimlane]>,
    folded_cols: &HashSet<NodeId>,
    folded_lanes: &HashSet<String>,
    col_w: f32,
    col_gap: f32,
    outer_pad: f32,
) -> El {
    let c = &rc.cx.look.c;
    let board = rc.v.board();
    let max_w = strips_max_w(rc.cx.look.b);
    let header_el = board_header_el(rc, doc, model, col_w, col_gap, outer_pad);
    let top_pad = if header_el.is_some() {
        space::MAIN_EDGE_FADE
    } else if rc.v.is_primary() && rc.v.focus() {
        super::super::titlebar::BAR_H + space::MAIN_EDGE_FADE
    } else {
        space::MAIN_EDGE_FADE
    };

    let body = if !model.has_headings() && board.new_column.is_none() {
        empty_board(rc)
    } else {
        let sc_content = rc.scope();
        let mut stack = col()
            .key(rc.key("board-strips-stack"))
            .w_full()
            .max_w(max_w)
            .gap(space::PX_8)
            .motion(rc.glide_spring())
            .child_exit(Transition::none())
            .on_layout_tx(move |s: &mut App, r, tx| {
                s.in_view(&sc_content, |s| s.board_col_content_laid_out(LANES_SCROLL_ID, r[3], tx))
            });

        if let Some(lanes) = lanes {
            stack = populate_lane_groups(rc, model, lanes, folded_cols, folded_lanes, stack);
        } else {
            stack = populate_column_groups(rc, model, folded_cols, stack);
        }

        if let Some(nc) = &board.new_column {
            stack = stack.child(new_column_header_box(rc, model.columns.len(), max_w, &nc.edit));
        }

        let sc_row = rc.scope();
        let mut row_wrap = col()
            .key(rc.key("board-row"))
            .w_full()
            .items_center()
            .px(outer_pad)
            .pt(top_pad)
            .pb(space::PX_24)
            .motion(rc.glide_spring())
            .child_exit(Transition::none())
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_row, |s| s.board_row_laid_out(r, tx)))
            .child(stack);

        let slot_in_folded = rc.slot.is_some_and(|sl| match sl.parent {
            SlotParent::Column(ci) => model
                .columns
                .get(ci)
                .is_some_and(|col_data| folded_cols.contains(&col_data.key_id(rc.t))),
            SlotParent::Card(_) => false,
        });
        if rc.slot.is_some()
            && !slot_in_folded
            && let Some(sr) = board.layout.borrow().card_slot_rel
        {
            row_wrap = row_wrap.child(slot_el(rc, sr));
        }

        let sc_sv = rc.scope();
        bind_col_scroll(
            col()
                .key(rc.key("board-scroll"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .min_h(0.0)
                .w_full()
                .h_full()
                .scroll(ScrollSpec::default())
                .scroll_fade(super::super::main_edge_scroll_fade())
                .scroll_margin(space::MAIN_EDGE_FADE),
            rc,
            LANES_SCROLL_ID,
        )
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_sv, |s| s.board_scroll_view_laid_out(r, tx)))
        .child(row_wrap)
    };

    let sc_fc = rc.scope();
    let sc_k = rc.scope();
    let sc_cv = rc.scope();
    let columns_stop = super::super::focus::stop(el())
        .key(rc.key("board-columns"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .clip_soft(0.0)
        .focusable(true)
        .no_focus_ring()
        .role("group")
        .label("Kanban strips")
        .on_layout_tx(move |s: &mut App, r, tx| {
            s.in_view(&sc_cv, |s| s.board_col_view_laid_out(LANES_SCROLL_ID, r, tx))
        })
        .on_focus_change(move |s: &mut App, focused, tx| {
            if focused {
                s.in_view(&sc_fc, |s| s.board_focus_columns(tx));
            } else {
                tx.live_only();
            }
        })
        .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx| s.in_view(&sc_k, |s| s.board_columns_key(ev, tx)))
        .child(body);

    let sel_layer = board_selection_layer(rc, folded_cols);
    let overlay = hold_overlay(rc, model, &board.hold);

    let sc_vl = rc.scope();
    let sc_vd = rc.scope();
    let mut canvas = col()
        .key(rc.key("board-canvas"))
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .h_full()
        .fill(c.bg)
        .clip_soft(0.0)
        .transition(if rc.v.is_primary() && rc.v.s.mode_swapped {
            super::super::swap()
        } else {
            Transition::none()
        })
        .role("region")
        .label("Board")
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_vl, |s| s.board_view_laid_out(r, tx)))
        .on_drawn_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_vd, |s| s.board_view_drawn_laid_out(r, tx)))
        .children(header_el)
        .child(columns_stop)
        .child(sel_layer);

    if let Some(bar) = board_multi_bar(rc, model) {
        canvas = canvas.child(bar);
    }
    canvas
        .children(overlay)
        .children(super::super::editor::ac_popover_for(
            rc.v,
            crate::writer::AcTarget::BoardComposer,
            None,
        ))
}

/// Columns mode (`lanes.is_none()`): stacks every column vertically as a collapsible group.
fn populate_column_groups(
    rc: &RenderCtx,
    model: &board::Board,
    folded_cols: &HashSet<NodeId>,
    mut stack: El,
) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let panel_surf = c.on_page(c.panel);
    let hover_anim = rc.hover_anim();
    let title_sz = page::r(b * 0.86);
    let title_st = styles::ui(title_sz, styles::weight::SEMIBOLD, page::line(title_sz, 1.35));

    for (ci, col_data) in model.columns.iter().enumerate() {
        let n = &t.nodes[col_data.heading];
        let hid = n.id;
        let is_folded = folded_cols.contains(&hid);
        let (stage_frac, status_hue) = col_stage_circle(rc, model, ci, col_data, panel_surf);
        let visible_cards = col_data.filtered_cards(t, rc.filters);
        let done_n = visible_cards
            .iter()
            .filter(|card| board::task_state(t, card.node) == Some(Task::Done))
            .count();
        let total_n = visible_cards.len();

        let head_selected = rc.sel == Some(hid) && !rc.holding;
        let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, hid) && !rc.holding;

        let fold_tip = if is_folded {
            format!("Unfold {}", n.label)
        } else {
            format!("Fold {}", n.label)
        };
        let sc_fold = rc.scope();
        let chevron = IconButton::disclosure(rc.v.p, rc.key(&format!("board-strip-fold:{hid}")), !is_folded, fold_tip)
            .zone(Zone::Page)
            .tint(c.dim, c.text)
            .cursor_pointer(true)
            .on_press_pointer(move |s: &mut App, tx| s.in_view(&sc_fold, |s| s.board_toggle_fold_column(hid, tx)));

        let mut rich = ui_map::label(rc.cx, n, title_st, c.strong);
        if let Some(f) = rc.find {
            rich.marks = find_marks(c, &rich.text, f, col_data.heading);
        }
        let title_el = rich.el(title_st, c.strong, None).focusable(false).truncate().shrink().min_w(0.0);

        let count_el = is_folded.then(|| {
            let count_text = if total_n == col_data.cards.len() {
                total_n.to_string()
            } else {
                format!("{total_n}/{}", col_data.cards.len())
            };
            head_count(rc, count_text).key(rc.key(&format!("board-count:{hid}")))
        });

        let progress_slot = if total_n > 0 {
            compact_progress_bar(
                rc.v.p,
                rc.key(&format!("board-strip-rail:{hid}")),
                done_n,
                total_n,
                c.dim,
                format!("{done_n} of {total_n} done"),
            )
        } else {
            el().w(COMPACT_PROGRESS_W)
        };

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
        let mut group_head = row()
            .key(rc.key(&head_key(hid)))
            .w_full()
            .h(32.0)
            .pl(space::PX_10)
            .pr(STRIP_PR)
            .gap(space::PX_8)
            .center_y()
            .radius(radius::CONTROL)
            .fill(panel_surf)
            .border(border::HAIRLINE, c.hairline)
            .border_layout()
            .paint_order(if head_selected { 10 } else { 5 })
            .focus_selected(head_selected || multi_selected)
            .role("group")
            .label(n.label.clone())
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx)))
            .child(chevron)
            .child(progress_circle_labeled(
                rc.key(&format!("board-col-circle:{hid}")),
                progress_pct_label(stage_frac),
                stage_frac,
                status_hue,
                ProgressCircleSize::Md,
            ))
            .child(title_el)
            .children(count_el)
            .children(add_btn)
            .child(el().grow(1.0))
            .child(progress_slot);

        if !rc.holding {
            group_head = group_head.hover_group().hover_motion(hover_anim, hover_anim);
            if !head_selected {
                group_head = group_head.hover(c.hover);
            }
        }
        if multi_selected {
            let (bw, ba) = if !head_selected { (1.5, 0.75) } else { (1.0, 0.45) };
            group_head = group_head.child(selection_overlay(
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
        let head_host = el()
            .key(rc.key(&format!("board-head-host:{hid}")))
            .w_full()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(hid, true, false, tx)))
            .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(hid, true, true, tx)))
            .on_secondary_press(move |s: &mut App, at, tx| {
                s.in_view(&sc_sp, |s| s.board_column_menu(hid, Some((at.x, at.y)), tx))
            })
            .child(group_head);

        let sc_cl = rc.scope();
        let bounds_marker = el()
            .key(rc.key(&col_key(hid)))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_col_laid_out(hid, r, tx)));

        let mut group = col()
            .key(rc.key(&format!("board-col-host:{hid}")))
            .w_full()
            .gap(space::PX_1)
            .child(bounds_marker)
            .child(head_host);

        if !is_folded {
            let col_slot = rc.slot.filter(|sl| sl.parent == SlotParent::Column(ci)).map(|sl| sl.index);
            let col_undo = rc.v.s.board_inline_undo_of(rc.v.view).filter(|u| {
                if u.col_id != hid {
                    return false;
                }
                if let Some((pid, _)) = u.parent_sub
                    && rc.expanded.contains(&pid)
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
            let mut drawn = 0usize;

            for (card_idx, card) in col_data.cards.iter().enumerate() {
                if let Some(u) = col_undo
                    && !undo_placed
                    && card_idx == u.slot_idx.min(col_data.cards.len())
                {
                    group = group.child(board_undo_row_el(rc, u, false));
                    undo_placed = true;
                }
                let cid = t.nodes[card.node].id;
                if rc.held_card == Some(cid) {
                    group = group.child(held_card_host(rc, cid));
                    continue;
                }
                if rc.v.board().hold.stacked_card(cid) {
                    continue;
                }
                if col_slot == Some(rest_k) {
                    group = group.child(slot_space_el(rc, false));
                    slot_placed = true;
                }
                if card.matches_filters(t, rc.filters) {
                    group = group.child(strip_row_with_subtasks(rc, model, ci, col_data, card, None));
                    drawn += 1;
                }
                rest_k += 1;
            }
            if let Some(u) = col_undo
                && !undo_placed
            {
                group = group.child(board_undo_row_el(rc, u, false));
                undo_placed = true;
            }
            if col_slot.is_some() && !slot_placed {
                group = group.child(slot_space_el(rc, false));
            }

            let composing = rc.v.s.board_composer_col_of(rc.v.view) == Some(hid) && !rc.holding;
            if composing && let Some(cm) = &rc.v.board().composer {
                group = group.child(el().w_full().pt(space::PX_4).pl(42.0).child(composer_el(rc, &cm.edit)));
            } else if drawn == 0 && col_slot.is_none() && !undo_placed {
                let msg = if col_data.cards.is_empty() {
                    "No tasks"
                } else if rc.filters.hide_done && !rc.filters.has_tag_filtering() {
                    "All done"
                } else {
                    "No matching tasks"
                };
                group = group.child(
                    row()
                        .key(rc.key(&format!("board-col-empty:{hid}")))
                        .w_full()
                        .h(STRIP_H)
                        .pl(74.0)
                        .center_y()
                        .inert()
                        .child(text(msg).font(styles::control()).color(c.faint)),
                );
            }
        }

        stack = stack.child(group);
    }

    stack
}

/// Swimlanes mode (`lanes.is_some()`): stacks each swimlane as a collapsible group, showing stage
/// pips and stage column name on every strip.
fn populate_lane_groups(
    rc: &RenderCtx,
    model: &board::Board,
    lanes: &[Swimlane],
    folded_cols: &HashSet<NodeId>,
    folded_lanes: &HashSet<String>,
    mut stack: El,
) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let panel_surf = c.on_page(c.panel);
    let hover_anim = rc.hover_anim();
    let title_sz = page::r(b * 0.86);
    let title_st = styles::ui(title_sz, styles::weight::SEMIBOLD, page::line(title_sz, 1.35));

    for lane in lanes {
        let lane_key = lane.key();
        let lane_title = lane.title();
        let is_expanded = !folded_lanes.contains(&lane_key);

        let mut lane_items: Vec<(usize, &Column, &Card)> = Vec::new();
        for (ci, col_data) in model.columns.iter().enumerate() {
            if folded_cols.contains(&col_data.key_id(t)) {
                continue;
            }
            for card in &col_data.cards {
                if lane.matches_card(t, card) && card.matches_filters(t, rc.filters) {
                    lane_items.push((ci, col_data, card));
                }
            }
        }

        let total_n = lane_items.len();
        let done_n = lane_items
            .iter()
            .filter(|(_, _, card)| board::task_state(t, card.node) == Some(Task::Done))
            .count();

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
        let chevron = IconButton::disclosure(rc.v.p, fold_key, is_expanded, fold_lbl)
            .zone(Zone::Page)
            .tint(c.dim, c.text)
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

        let lane_title_el = if let Some(tg) = lane.tag.as_deref() {
            TagBadge::tag(rc.v.p, tg)
                .key(rc.key(&format!("board-lane-title:{lane_key}")))
                .on_surface(panel_surf)
                .el()
        } else {
            text("Untagged")
                .key(rc.key(&format!("board-lane-title:{lane_key}")))
                .font(title_st)
                .color(c.strong)
                .truncate()
                .shrink()
                .min_w(0.0)
        };

        let lane_head = row()
            .key(rc.key(&format!("board-lane-label:{lane_key}")))
            .w_full()
            .h(32.0)
            .pl(space::PX_10)
            .pr(STRIP_PR)
            .gap(space::PX_8)
            .center_y()
            .radius(radius::CONTROL)
            .fill(panel_surf)
            .border(border::HAIRLINE, c.hairline)
            .border_layout()
            .cursor(Cursor::Pointer)
            .role("group")
            .label(format!("{lane_title} swimlane, {total_n} tasks"))
            .hover(c.hover)
            .hover_motion(hover_anim, hover_anim)
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_lr, |s| s.board_toggle_lane_fold(&lk_row, tx)))
            .child(chevron)
            .child(lane_title_el)
            .child(
                text(total_n.to_string())
                    .key(rc.key(&format!("board-lane-count:{lane_key}")))
                    .font(styles::tabular(styles::small()))
                    .color(c.dim),
            )
            .child(el().grow(1.0))
            .child(compact_progress_bar(
                rc.v.p,
                rc.key(&format!("board-lane-rail:{lane_key}")),
                done_n,
                total_n,
                c.dim,
                format!("{done_n} of {total_n} done"),
            ));

        let mut lane_group = col()
            .key(rc.key(&format!("board-lane:{lane_key}")))
            .w_full()
            .gap(space::PX_1)
            .child(lane_head);

        if is_expanded {
            for (ci, col_data, card) in lane_items {
                let cid = t.nodes[card.node].id;
                if rc.held_card == Some(cid) {
                    lane_group = lane_group.child(held_card_host(rc, cid));
                    continue;
                }
                if rc.v.board().hold.stacked_card(cid) {
                    continue;
                }
                lane_group = lane_group.child(strip_row_with_subtasks(
                    rc,
                    model,
                    ci,
                    col_data,
                    card,
                    Some(lane.tag.as_deref()),
                ));
            }
        }

        stack = stack.child(lane_group);
    }

    stack
}

/// Renders a single `30 pt` full-width task strip plus its expanded indented `26 pt` subtask rows.
/// `in_lane` is `None` in Columns mode and `Some(lane_tag)` in Swimlanes mode.
fn strip_row_with_subtasks(
    rc: &RenderCtx,
    model: &board::Board,
    ci: usize,
    col_data: &Column,
    card: &Card,
    in_lane: Option<Option<&str>>,
) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let i = card.node;
    let n = &t.nodes[i];
    let cid = n.id;
    let checked = board::task_state(t, i) == Some(Task::Done);
    let selected = rc.sel == Some(cid);
    let settling = rc.settling_card == Some(cid);
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, cid) && !rc.holding && !settling;
    let hover_anim = rc.hover_anim();

    let mut face = board::card_face(t, card);
    if let Some(Some(lane_tag)) = in_lane {
        face.tags.retain(|tg| !tg.eq_ignore_ascii_case(lane_tag));
    }

    // 1. Real 1-based line number in the Markdown file (`w(STRIP_LINE_W)`, right-aligned).
    let line_no = row()
        .w(STRIP_LINE_W)
        .justify_end()
        .center_y()
        .child(
            text((n.own.start + 1).to_string())
                .font(styles::literal(styles::scale::SMALL))
                .color(c.faint),
        );

    // 2. Interactive `ProgressCircle` toggle (`Sm`), reflecting both card completion and subtasks.
    let (sub_done, sub_total) = if card.subtasks.is_empty() {
        (0, 0)
    } else {
        let dots = card.subtask_dots(t);
        (dots.iter().filter(|&&d| d).count(), dots.len())
    };
    let card_frac = board::card_progress_fraction(checked, sub_done, sub_total);
    let card_col = task_progress_color(c, card_frac, c.bg);
    let card_aria = if checked {
        "Done".to_string()
    } else if sub_total > 0 {
        format!("{sub_done} of {sub_total} subtasks done")
    } else {
        "Open".to_string()
    };
    let tip = if checked { "Mark not done" } else { "Mark done" };
    let sc_t = rc.scope();
    let check = row().size(size::CONTROL_BAR, size::CONTROL_BAR).center().child(
        progress_circle_toggle(
            c,
            rc.key(&format!("board-strip-check:{cid}")),
            card_frac,
            card_col,
            ProgressCircleSize::Sm,
            card_aria,
            tip,
            rc.editable && !rc.holding,
            rc.hover_anim(),
            move |s: &mut App, tx| s.in_view(&sc_t, |s| s.board_toggle_task(cid, tx)),
        ),
    );

    // 3. Title + inline glyphs + running excerpt (`grow(1.0)`, `min_w(0.0)`).
    let title_st = if checked {
        card_text_style(b, rc.cx.look.family)
    } else {
        card_title_style(b)
    };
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
        .truncate()
        .shrink()
        .min_w(0.0);

    let mut content = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(space::PX_8)
        .center_y()
        .child(title_el);

    if face.image.is_some() {
        content = content.child(
            el().key(rc.key(&format!("board-mark:{cid}:image")))
                .label("Image")
                .child(icon(&icons::IMAGE, 12.0).color(c.faint)),
        );
    }
    for &mark in &face.marks {
        if mark == CardMark::Image && face.image.is_some() {
            continue;
        }
        content = content.child(
            el().key(rc.key(&format!("board-mark:{cid}:{}", mark.key())))
                .label(mark.name())
                .child(icon(mark_icon(mark), 12.0).color(c.faint)),
        );
    }

    if !face.body.is_empty() {
        let bst = card_body_style(b);
        let mut brich = rc.cx.rich(&face.body, Tone::top(c.faint, bst.size, 1.4));
        if let Some(f) = rc.find {
            brich.marks = find_marks_from(c, &brich.text, f, i, title_hits);
        }
        content = content.child(
            brich
                .el(bst, c.faint, None)
                .key(rc.key(&format!("board-card-body:{cid}")))
                .focusable(false)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    }

    // 4. Middle fixed-width slot: unified tags in Columns mode, or column status in Swimlanes mode.
    let middle_slot = if in_lane.is_none() {
        let mut tags_slot = row()
            .key(rc.key(&format!("board-card-tags:{cid}")))
            .w(STRIP_TAGS_W)
            .justify_end()
            .gap(space::PX_4)
            .center_y()
            .clip_soft(0.0);
        let mut used_w = 0.0f32;
        let mut shown = 0usize;
        for (ti, tg) in face.tags.iter().enumerate() {
            let pill_w = tag_pill_measure_w(tg);
            let gap_w = if shown > 0 { space::PX_4 } else { 0.0 };
            let rem_after = face.tags.len() - (ti + 1);
            let overflow_reserve = if rem_after > 0 {
                let more_lbl = format!("+{rem_after}");
                let more_w = rune::text::measure(&more_lbl, &[], styles::tabular(styles::small()), None).0.ceil();
                space::PX_4 + more_w + 2.0 * space::PX_4
            } else {
                0.0
            };
            if used_w + gap_w + pill_w + overflow_reserve > STRIP_TAGS_W && (shown > 0 || rem_after > 0) {
                break;
            }
            let matched = rc.find.is_some_and(|f| f.matcher.is_match(tg) || f.matcher.is_match(&format!("#{tg}")));
            let badge = TagBadge::tag(rc.v.p, tg)
                .key(rc.key(&format!("board-card-tag:{cid}:{ti}")))
                .on_surface(c.bg)
                .dimmed(checked)
                .find_match(matched)
                .focusable(false);
            let pill = if !rc.holding {
                let tag_click = tg.clone();
                let sc = rc.scope();
                badge.on_press("link", move |s: &mut App, tx: &mut Tx| {
                    s.in_view(&sc, |s| s.board_toggle_tag_filter(&tag_click, tx));
                })
            } else {
                badge.el()
            };
            tags_slot = tags_slot.child(pill);
            used_w += gap_w + pill_w;
            shown += 1;
        }
        if shown < face.tags.len() {
            let rem = face.tags.len() - shown;
            tags_slot = tags_slot.child(
                row()
                    .key(rc.key(&format!("board-card-tags-more:{cid}")))
                    .h(super::super::components::TAG_PILL_H)
                    .px(space::PX_4)
                    .center()
                    .radius(radius::PILL)
                    .child(text(format!("+{rem}")).font(styles::tabular(styles::small())).color(c.faint)),
            );
        }
        tags_slot
    } else {
        let (_, stage_hue) = col_stage_circle(rc, model, ci, col_data, c.bg);
        let col_node = &t.nodes[col_data.heading];
        row()
            .w(STRIP_STATUS_W)
            .justify_end()
            .gap(space::PX_8)
            .center_y()
            .child(stage_pips(c, ci, model.columns.len(), stage_hue))
            .child(
                row()
                    .w(88.0)
                    .justify_end()
                    .center_y()
                    .child(text(col_node.label.clone()).font(styles::small()).color(c.dim).truncate()),
            )
    };

    // 5. Fixed-width subtask progress slot (ALWAYS LAST, ALWAYS `COMPACT_PROGRESS_W`):
    // the hover pill hugs the visible `{done}/{total}` + `72 pt` rail with symmetric `6 pt`
    // horizontal padding (`mr(-PX_6)` keeps the rail right-aligned pixel-for-pixel with group
    // and lane headers while leaving `6 pt` inside the strip selection outline).
    let progress_slot = if !card.subtasks.is_empty() {
        let dots = card.subtask_dots(t);
        let done_n = dots.iter().filter(|&&d| d).count();
        let total_n = dots.len();
        let sc_fold = rc.scope();
        row()
            .w(COMPACT_PROGRESS_W)
            .justify_end()
            .center_y()
            .child(
                row()
                    .key(rc.key(&format!("board-fold:{cid}")))
                    .h(22.0)
                    .px(space::PX_6)
                    .mr(-space::PX_6)
                    .center_y()
                    .radius(radius::INNER)
                    .cursor(Cursor::Pointer)
                    .role("group")
                    .label(format!("{done_n} of {total_n} subtasks done"))
                    .hover(c.hover)
                    .hover_motion(hover_anim, hover_anim)
                    .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_fold, |s| s.board_toggle_fold(cid, tx)))
                    .child(compact_progress_inline(
                        rc.v.p,
                        rc.key(&format!("board-strip-subrail:{cid}")),
                        Some(rc.key(&format!("board-dots:{cid}"))),
                        done_n,
                        total_n,
                        c.dim,
                        format!("{done_n} of {total_n} subtasks done"),
                    )),
            )
    } else {
        el().w(COMPACT_PROGRESS_W)
    };

    let key = rc.key(&if settling {
        format!("board-card-seat:{cid}")
    } else {
        card_key(cid)
    });
    let sc_l = rc.scope();
    let mut strip = row()
        .key(key)
        .w_full()
        .h(STRIP_H)
        .pl(space::PX_6)
        .pr(STRIP_PR)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::CONTROL)
        .role("listitem")
        .label(n.label.clone())
        .focus_selected((selected || multi_selected) && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| {
            s.in_view(&sc_l, |s| s.board_card_laid_out(cid, LANES_SCROLL_ID, r, tx))
        })
        .child(line_no)
        .child(check)
        .child(content)
        .child(middle_slot)
        .child(progress_slot);

    if multi_selected {
        let (bw, ba) = if !selected { (1.5, 0.75) } else { (1.0, 0.45) };
        strip = strip.child(selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{cid}")),
            radius::CONTROL,
            bw,
            ba,
        ));
    }

    if settling {
        strip = strip.opacity(0.0);
    } else {
        let sc_hv = rc.scope();
        strip = strip.on_hover_change(move |s: &mut App, inside, tx| {
            s.in_view(&sc_hv, |s| s.board_hover_card(cid, inside, tx))
        });
        if !rc.holding && !selected {
            strip = strip.hover(c.hover).hover_motion(hover_anim, hover_anim);
        }
        if selected && !rc.holding {
            strip = strip.paint_order(10);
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
    let strip_host = el()
        .key(host_key)
        .w_full()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(cid, false, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(cid, false, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| {
            s.in_view(&sc_sp, |s| s.board_card_menu(cid, Some((at.x, at.y)), tx))
        })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(cid, d, tx)))
        .child(strip);

    if card.subtasks.is_empty() || !rc.expanded.contains(&cid) || settling {
        return strip_host;
    }

    col()
        .key(rc.key(&format!("board-strip-group:{cid}")))
        .w_full()
        .child(strip_host)
        .child(strip_subtask_list(rc, card, 0))
}

/// Indented `26 pt` subtask rows below an expanded strip with a `1 pt` vertical guide line.
fn strip_subtask_list(rc: &RenderCtx, parent: &Card, depth: usize) -> El {
    let c = &rc.cx.look.c;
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
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_sl, |s| s.board_sub_list_laid_out(pid, r, tx)));

    if depth == 0 {
        rows = rows.child(
            el().pin(Some(54.0), Some(0.0), None, Some(0.0))
                .w(1.0)
                .fill(c.hairline)
                .inert(),
        );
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
            rows = rows.child(el().w_full().pl(64.0).child(board_undo_row_el(rc, u, false)));
            undo_placed = true;
        }
        let sid = t.nodes[sub.node].id;
        if rc.held_card == Some(sid) {
            rows = rows.child(held_card_host(rc, sid));
            continue;
        }
        if sub_slot == Some(rest_k) {
            rows = rows.child(el().w_full().pl(64.0).child(slot_space_el(rc, false)));
            slot_placed = true;
        }
        rows = rows.child(strip_subtask_row(rc, sub, depth));
        rest_k += 1;
    }
    if let Some(u) = sub_undo
        && !undo_placed
    {
        rows = rows.child(el().w_full().pl(64.0).child(board_undo_row_el(rc, u, false)));
    }
    if sub_slot.is_some() && !slot_placed {
        rows = rows.child(el().w_full().pl(64.0).child(slot_space_el(rc, false)));
    }
    rows
}

/// One indented `26 pt` subtask row (`board-subtask:{sid}`) inside an expanded strip.
fn strip_subtask_row(rc: &RenderCtx, sub: &Card, depth: usize) -> El {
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
    let indent = 64.0 + (depth as f32) * 24.0;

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

    let key = rc.key(&if settling {
        format!("board-subtask-seat:{sid}")
    } else {
        format!("board-subtask:{sid}")
    });
    let sc_l = rc.scope();
    let mut row_el = row()
        .key(key)
        .w_full()
        .h(SUBTASK_STRIP_H)
        .pl(indent)
        .pr(STRIP_PR)
        .gap(space::PX_6)
        .center_y()
        .radius(radius::CONTROL)
        .role("listitem")
        .label(n.label.clone())
        .focus_selected((selected || multi_selected) && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| {
            s.in_view(&sc_l, |s| s.board_card_laid_out(sid, LANES_SCROLL_ID, r, tx))
        })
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

    if sub.subtasks.is_empty() || !rc.expanded.contains(&sid) || settling {
        return host;
    }

    col()
        .key(rc.key(&format!("board-subtask-group:{sid}")))
        .w_full()
        .child(host)
        .child(strip_subtask_list(rc, sub, depth + 1))
}
