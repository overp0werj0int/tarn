use super::*;
use super::column::{board_undo_row_el, card_tree_el, column_header, composer_el, held_card_host, new_column_header_box, rail_el};
use super::drag::col_slot_space_el;

pub(super) struct SwimlaneDrag {
    pub(super) held_col: Option<NodeId>,
    pub(super) settling_col: Option<NodeId>,
    pub(super) col_drag_slot: Option<usize>,
    /// Width of the held column (or rail), for its slot.
    pub(super) slot_w: f32,
}

pub(super) struct SwimlaneMetrics {
    pub(super) col_w: f32,
    pub(super) col_gap: f32,
    pub(super) outer_pad: f32,
    /// From the board's sides to its columns.
    pub(super) side_pad: f32,
    pub(super) top_pad: f32,
}

/// Cross-board horizontal swimlanes layout: sticky top column headers aligned above a vertically
/// scrollable stack of H2-headed horizontal tag swimlanes splitting every open column.
pub(super) fn swimlanes_board_row(
    rc: &RenderCtx,
    model: &board::Board,
    lanes: &[Swimlane],
    folded_cols: &HashSet<NodeId>,
    folded_lanes: &HashSet<String>,
    drag: SwimlaneDrag,
    metrics: SwimlaneMetrics,
) -> El {
    let SwimlaneDrag { held_col, settling_col, col_drag_slot, slot_w } = drag;
    let SwimlaneMetrics { col_w, col_gap, outer_pad, side_pad, top_pad } = metrics;
    let c = &rc.cx.look.c;
    let t = rc.t;
    let col_count = model.columns.len();

    let open_cols: Vec<(usize, &Column)> = model
        .columns
        .iter()
        .enumerate()
        .filter(|(_, col_data)| !folded_cols.contains(&col_data.key_id(t)))
        .collect();
    // Every column keeps its place: open ones `col_w` wide, folded ones as `BOARD_RAIL_W` rails.
    let widths: Vec<f32> = model
        .columns
        .iter()
        .map(|c| if folded_cols.contains(&c.key_id(t)) { crate::page::BOARD_RAIL_W } else { col_w })
        .chain(rc.v.board().new_column.as_ref().map(|_| col_w))
        .collect();
    let row_inner_w = if widths.is_empty() {
        col_w
    } else {
        widths.iter().sum::<f32>() + (widths.len() - 1) as f32 * col_gap
    };
    // The lanes' rules and labels start past the rails left of the first open column.
    let lead = if open_cols.is_empty() {
        0.0
    } else {
        let shown = model.columns.iter().map(|c| c.key_id(t)).filter(|&id| held_col != Some(id));
        shown.take_while(|id| folded_cols.contains(id)).count() as f32 * (crate::page::BOARD_RAIL_W + col_gap)
    };
    let head_h = crate::page::BOARD_HEAD_H;

    // 1. Sticky top column headers row directly on `c.bg` (A1 Hairline, zero panel slabs). A rail
    // keeps the headers' height and hangs down over the lanes, so this row paints over them.
    let mut headers_row = row()
        .key(rc.key("board-lane-headers"))
            .transition(super::super::swap())
        .w(row_inner_w)
        .gap(col_gap)
        .pb(space::PX_8)
        .fill(c.bg)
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
        if col_drag_slot == Some(heading_k) {
            headers_row = headers_row.child(col_slot_space_el(rc, slot_w, head_h));
            col_slot_placed = true;
        }
        heading_k += 1;
        let col_settling = settling_col == Some(hid);
        if folded_cols.contains(&hid) {
            headers_row = headers_row.child(rail_el(rc, ci, col_data, col_settling, Some(head_h)));
            continue;
        }
        let h_key = rc.key(&head_key(hid));
        let head_selected = rc.sel == Some(hid) && !col_settling;
        let visible_cards = col_data.filtered_cards(t, rc.filters);
        let header = column_header(rc, ci, col_count, col_data, &h_key, head_selected, hid, visible_cards.len());
        let sc_col = rc.scope();
        let bounds_marker = el()
            .key(rc.key(&if col_settling { format!("board-col-seat:{hid}") } else { col_key(hid) }))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_col, |s| s.board_col_laid_out(hid, r, tx)));
        let mut head_box = col()
            .key(rc.key(&if col_settling { format!("board-col-seat-host:{hid}") } else { format!("board-col-host:{hid}") }))
            .w(col_w)
            .fill(c.bg)
            .child_exit(Transition::none())
            .child(bounds_marker)
            .child(header);
        // Swimlanes split a column's cards across lanes, so its composer sits under its header,
        // unless it was opened in one lane's cell.
        if rc.v.s.board_composer_col_of(rc.v.view) == Some(hid)
            && rc.v.s.board_composer_cell_of(rc.v.view).is_none()
            && !rc.holding
            && let Some(cm) = &rc.v.board().composer
        {
            head_box = head_box.child(el().w_full().pt(space::PX_6).child(composer_el(rc, &cm.edit)));
        }
        if col_settling {
            head_box = head_box.opacity(0.0);
        }
        if rc.fold_gliding(hid) {
            head_box = head_box.clip_rounded(radius::CONTROL);
        }
        headers_row = headers_row.child(head_box);
    }
    if col_drag_slot.is_some() && !col_slot_placed {
        headers_row = headers_row.child(col_slot_space_el(rc, slot_w, head_h));
    }
    if let Some(nc) = &rc.v.board().new_column {
        headers_row = headers_row.child(new_column_header_box(rc, model.columns.len(), col_w, &nc.edit));
    }

    // 2. Vertically scrollable cross-board swimlanes stack (A1 Hairline): 36 pt lane rules with
    // left-sticky unified tag pill and right-pinned per-lane compact progress bar;
    // cells sit directly on `c.bg` with zero panel slabs.
    let title_sz = page::r(rc.cx.look.b * 0.86);
    let lane_h = 36.0;
    let pill_h = size::CONTROL_PANEL;
    let lane_untagged_font = styles::ui(title_sz, styles::weight::MEDIUM, page::line(title_sz, 1.3));
    let lane_count_font = styles::tabular(styles::ui(title_sz, styles::weight::REGULAR, page::line(title_sz, 1.3)));
    let hover_anim = rc.hover_anim();
    let sub_t = rc.sub_transition();

    let sc_lanes_h = rc.scope();
    let mut lanes_stack = col()
        .key(rc.key("board-lanes-stack"))
        // Its lanes come in with the view that swaps in, not each unfolding on its own.
        .mount_whole()
        .w(row_inner_w)
        .gap(space::PX_4)
        .pt(space::PX_4)
        .pb(outer_pad)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_lanes_h, |s| s.board_col_content_laid_out(LANES_SCROLL_ID, r[3], tx)));

    for lane in lanes {
        let lane_key = lane.key();
        let lane_title = lane.title();
        let is_expanded = !folded_lanes.contains(&lane_key);
        let (lane_done, lane_total) = open_cols.iter().fold((0usize, 0usize), |(done, tot), (_, col_data)| {
            col_data
                .cards
                .iter()
                .filter(|card| lane.matches_card(t, card) && card.matches_filters(t, rc.filters))
                .fold((done, tot), |(d, n), card| {
                    let is_done = usize::from(board::task_state(t, card.node) == Some(Task::Done));
                    (d + is_done, n + 1)
                })
        });

        let lane_tag_el = if let Some(ref tag) = lane.tag {
            TagBadge::tag(rc.v.p, tag)
                .key(rc.key(&format!("board-lane-title:{lane_key}")))
                .on_surface(c.bg)
                .el()
        } else {
            row().center_y().child(
                text(lane_title.clone())
                    .key(rc.key(&format!("board-lane-title:{lane_key}")))
                    .font(lane_untagged_font)
                    .color(c.dim),
            )
        };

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
        let fold_btn = super::super::components::IconButton::disclosure(rc.v.p, fold_key, is_expanded, fold_lbl)
            .zone(crate::ui::tokens::Zone::Page)
            .tint(c.readable_dim(), c.text)
            .cursor_pointer(true)
            .focus_stop()
            .on_press(move |s: &mut App, tx| s.in_view(&sc_lp, |s| s.board_toggle_lane_fold(&lk_ctrl, tx)))
            .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
                if ev.mods != rune::Mods::default() {
                    return false;
                }
                s.in_view(&sc_lk, |s| match &ev.key {
                    rune::Key::Right | rune::Key::Text(_) if matches!(&ev.key, rune::Key::Right) || matches!(&ev.key, rune::Key::Text(t) if t == "]") => {
                        s.board_set_lane_folded(&lk_key, false, tx);
                        true
                    }
                    rune::Key::Left | rune::Key::Text(_) if matches!(&ev.key, rune::Key::Left) || matches!(&ev.key, rune::Key::Text(t) if t == "[") => {
                        s.board_set_lane_folded(&lk_key, true, tx);
                        true
                    }
                    rune::Key::Up | rune::Key::Down | rune::Key::Enter => {
                        s.board_toggle_lane_fold(&lk_key, tx);
                        true
                    }
                    rune::Key::Text(t) if t == "f" => {
                        s.board_toggle_lane_fold(&lk_key, tx);
                        true
                    }
                    _ => false,
                })
            });

        let lane_prog = row()
            .pin(None, Some(0.0), Some(0.0), None)
            .h(lane_h)
            .pl(space::PX_8)
            .center_y()
            .fill(c.bg)
            .paint_order(2)
            .child(super::super::components::compact_progress_bar(
                rc.v.p,
                rc.key(&format!("board-lane-progress:{lane_key}")),
                lane_done,
                lane_total,
                c.dim,
                format!("{lane_done} of {lane_total} done"),
            ));

        // Full-width 1.0 pt horizontal hairline with left-sticky quiet hue dot + semibold `#tag`
        // + tabular count on the left and a compact segmented progress rail on the right.
        let lane_head = el()
            .key(rc.key(&format!("board-lane-head:{lane_key}")))
            .w_full()
            .h(lane_h)
            .child(
                row()
                    .w_full()
                    .h(lane_h)
                    .pl(lead)
                    .center_y()
                    .child(el().w_full().h(1.0).fill(c.hairline)),
            )
            .child(
                row()
                    .pin(Some(lead), Some(0.0), None, None)
                    .h(lane_h)
                    .pr(space::PX_8)
                    .center_y()
                    .fill(c.bg)
                    .sticky_left(0.0)
                    .paint_order(2)
                    .child(
                        row()
                            .key(rc.key(&format!("board-lane-label:{lane_key}")))
                            .h(pill_h)
                            .pr(space::PX_8)
                            .gap(space::PX_2)
                            .center_y()
                            .radius(radius::CONTROL)
                            .cursor(rune::Cursor::Pointer)
                            .hover(c.hover)
                            .hover_motion(hover_anim, hover_anim)
                            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_lr, |s| s.board_toggle_lane_fold(&lk_row, tx)))
                            .child(fold_btn)
                            .child(
                                row()
                                    .gap(space::PX_8)
                                    .center_y()
                                    .child(lane_tag_el)
                                    .child(
                                        text(lane_total.to_string())
                                            .key(rc.key(&format!("board-lane-count:{lane_key}")))
                                            .font(lane_count_font)
                                            .color(c.dim),
                                    ),
                            ),
                    ),
            )
            .child(lane_prog);

        let lane_body = is_expanded.then(|| {
            let mut lane_row = row()
                .key(rc.key(&format!("board-lane-row:{lane_key}")))
                .w_full()
                .gap(col_gap)
                .items_stretch()
                .transition(sub_t);

            for (ci, col_data) in model.columns.iter().enumerate() {
                let hid = col_data.key_id(t);
                if held_col == Some(hid) {
                    continue;
                }
                // A rail's slice of the lane stays empty under the rail hanging over it.
                if folded_cols.contains(&hid) {
                    lane_row = lane_row.child(el().key(rc.key(&format!("board-lane-rail:{hid}:{lane_key}"))).w(crate::page::BOARD_RAIL_W));
                    continue;
                }
                let col_branch = t.nodes[col_data.heading].branch;
                let is_drop = rc.slot.is_some_and(|sl| sl.parent == SlotParent::Column(ci))
                    && rc.target_lane.as_ref().is_some_and(|tl| tl == &lane.tag);

                let sc_cell = rc.scope();
                let mut cell = col()
                    .key(rc.key(&format!("board-lane-cell:{hid}:{lane_key}")))
                    .w(col_w)
                    .min_h(56.0)
                    .pt(space::PX_2)
                    .pb(space::PX_12)
                    .gap(CARD_GAP)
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
                        cell = cell.child(card_tree_el(rc, card, LANES_SCROLL_ID, col_branch, lane.tag.as_deref()));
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
                    cell = cell.child(composer_el(rc, &cm.edit));
                    drawn = true;
                }

                // Cells paint nothing at rest (A1 Hairline, BRD-009): hovering an empty cell
                // reveals New task in this lane, and dragging a card over any cell shows drop_zone.
                if !drawn && !rc.holding && rc.editable {
                    let lt = lane.tag.clone();
                    let sc_add = rc.scope();
                    let add = super::super::components::Button::outline(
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
                        .child(row().w_full().h(52.0).center().child(add));
                }

                if is_drop {
                    cell = cell.child(
                        super::super::components::drop_zone(
                            rc.v.p,
                            rc.key(&format!("board-lane-drop:{hid}:{lane_key}")),
                            radius::FIELD,
                            0.06,
                            0.75,
                        )
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
                    );
                }

                lane_row = lane_row.child(cell);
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

        let lane_section = col()
            .key(rc.key(&format!("board-lane:{lane_key}")))
            .w_full()
            .motion(rc.glide_spring())
            .child_exit(Transition::none())
            .child(lane_head)
            .child(lane_clip);
        lanes_stack = lanes_stack.child(lane_section);
    }

    // Cap swimlane viewport height to `board-scroll`, matching `column_el`, so swimlanes scroll
    // vertically inside the board.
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
    let head_row_h = head_h + space::PX_8;
    let lanes_max_h = (row_h - top_pad - head_row_h).max(100.0);

    let sc_lv = rc.scope();
    let sc_br = rc.scope();
    let lanes_scroll = bind_col_scroll(
        col()
            .key(rc.key("board-lanes-scroll"))
            .transition(super::super::swap())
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
    .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_lv, |s| s.board_col_view_laid_out(LANES_SCROLL_ID, r, tx)))
    .child(lanes_stack);

    col()
        .key(rc.key("board-row"))
        .items_start()
        .pt(top_pad)
        .px(side_pad)
        .h(row_h)
        .max_h(row_h)
        .clip_soft(0.0)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_br, |s| s.board_row_laid_out(r, tx)))
        .child(headers_row)
        .child(lanes_scroll)
}

