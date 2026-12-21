use super::*;
use super::drag::slot_space_el;
use crate::ui::components::Hint;

/// Renders the `4 s` inline draining-Undo row in a deleted Kanban card's slot (`P-MOT-05`).
pub(super) fn board_undo_row_el(rc: &RenderCtx, undo: &crate::board_app::BoardInlineUndo, top_level: bool) -> El {
    let rem = super::super::components::drain_remaining(undo.started_at, rc.v.s.now.get());
    let sc = rc.scope();
    let row_el = super::super::components::UndoRow::new(
        rc.v.p,
        rc.key("board-undo-row"),
        rc.key("board-undo-btn"),
        undo.message.clone(),
        rem,
    )
    .zone(super::super::tokens::Zone::Page)
    .focus_stop()
    .aria_label(format!("Undo: {}", undo.message))
    .help("Undo delete")
    .on_undo(move |s: &mut App, tx| s.in_view(&sc, |s| s.board_undo_inline(tx)));
    if top_level {
        el().key(rc.key("board-undo-host")).w_full().px(space::PX_4).child(row_el)
    } else {
        el().key(rc.key("board-undo-host")).w_full().child(row_el)
    }
}

/// One heading column: header row + scrollable task card stack capped to the board height.
pub(super) fn column_el(rc: &RenderCtx, ci: usize, col_data: &Column, col_w: f32, top_pad: f32, col_settling: bool) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let key_id = col_data.key_id(t);
    let col_branch = t.nodes[col_data.heading].branch;
    let c_key = rc.key(&if col_settling { format!("board-col-seat:{key_id}") } else { col_key(key_id) });
    let h_key = rc.key(&head_key(key_id));
    let head_selected = rc.sel == Some(key_id) && !col_settling;

    let visible_cards = col_data.filtered_cards(t, rc.filters);
    let header = column_header(rc, col_data, &h_key, head_selected, key_id, visible_cards.len());

    let sc_content = rc.scope();
    let mut cards_stack = col()
        .key(rc.key(&format!("board-cards:{key_id}")))
        .w_full()
        .px(space::PX_4)
        .gap(CARD_GAP)
        .pt(space::PX_8)
        .pb(space::PX_8)
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_content, |s| s.board_col_content_laid_out(key_id, r[3], tx)));

    let col_slot = rc.slot.filter(|sl| sl.parent == SlotParent::Column(ci)).map(|sl| sl.index);
    let col_undo = rc.v.s.board_inline_undo_of(rc.v.view).filter(|u| {
        if u.col_id != key_id {
            return false;
        }
        // If this delete was a subtask whose parent still has visible expanded subtasks,
        // the parent's checklist renders it among its rows instead of top level.
        if let Some((pid, _)) = u.parent_sub
            && rc.expanded.contains(&pid)
            && col_data
                .cards
                .iter()
                .any(|c| c.find_by_id(t, pid).is_some_and(|p| !p.subtasks.is_empty()))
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
            cards_stack = cards_stack.child(board_undo_row_el(rc, u, true));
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
            cards_stack = cards_stack.child(slot_space_el(rc, true));
            slot_placed = true;
        }
        if card.matches_filters(t, rc.filters) {
            cards_stack = cards_stack.child(card_tree_el(rc, card, key_id, col_branch, None));
            rendered_cards += 1;
        }
        rest_k += 1;
    }
    if let Some(u) = col_undo
        && !undo_placed
    {
        cards_stack = cards_stack.child(board_undo_row_el(rc, u, true));
        undo_placed = true;
    }
    if col_slot.is_some() && !slot_placed {
        cards_stack = cards_stack.child(slot_space_el(rc, true));
    }
    let composing = rc.v.s.board_composer_col_of(rc.v.view) == Some(key_id) && !rc.holding;
    if composing && let Some(cm) = &rc.v.board().composer {
        cards_stack = cards_stack.child(el().w_full().px(space::PX_4).child(composer_el(rc, &cm.edit)));
    }
    if rendered_cards == 0 && col_slot.is_none() && !undo_placed && !composing {
        let can_add = rc.editable && !rc.holding;
        let inner = if col_data.cards.is_empty() {
            let ic = icon(&icons::PLUS, 12.0).color(if can_add { c.dim } else { c.faint });
            let sc_add = rc.scope();
            let btn = super::super::components::Button::outline(
                rc.v.p,
                rc.key(&format!("board-col-empty-add:{key_id}")),
                "New task",
            )
            .sm()
            .leading(ic)
            .disabled(!can_add)
            .on_press(move |s: &mut App, tx| s.in_view(&sc_add, |s| s.board_new_card(key_id, tx)))
            .focusable(false);
            row()
                .w_full()
                .h(52.0)
                .center()
                .radius(radius::FIELD)
                .border(1.0, c.hairline.alpha(0.65))
                .border_dash(4.0, 4.0)
                .child(btn)
        } else {
            let empty_msg = if rc.filters.hide_done && !rc.filters.has_tag_filtering() {
                "All done"
            } else {
                "No matching tasks"
            };
            row()
                .w_full()
                .h(52.0)
                .center()
                .radius(radius::FIELD)
                .border(1.0, c.hairline.alpha(0.65))
                .border_dash(4.0, 4.0)
                .inert()
                .child(text(empty_msg).font(styles::small()).color(c.faint))
        };
        cards_stack = cards_stack.child(
            el().key(rc.key(&format!("board-col-empty:{key_id}")))
                .w_full()
                .px(space::PX_4)
                .child(inner),
        );
    }

    let sc_cv = rc.scope();
    let cards_scroll = bind_col_scroll(
        col()
            .key(rc.key(&format!("board-col-scroll:{key_id}")))
            .w_full()
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_fade(rune::ScrollFade::strength(COL_FADE).full_at(0.5).linear())
            .scroll_margin(COL_FADE),
        rc,
        key_id,
    )
    .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cv, |s| s.board_col_view_laid_out(key_id, r, tx)))
    .child(cards_stack);

    // Column is as tall as its cards and never taller than the scroll viewport area (BRD-008).
    let outer_pad = page::r(b * 16.0 / 14.0);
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
        .key(c_key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_col_laid_out(key_id, r, tx)));

    let host_key = rc.key(&if col_settling {
        format!("board-col-seat-host:{key_id}")
    } else {
        format!("board-col-host:{key_id}")
    });
    let mut column = col()
        .key(host_key)
        .w(col_w)
        .max_h(avail_h)
        .py(COL_PAD)
        .radius(radius::COLUMN)
        .fill(c.panel)
        .child_exit(Transition::none())
        .child(bounds_marker)
        .child(el().w_full().px(space::PX_8).child(header))
        .child(cards_scroll);

    if col_settling {
        column = column.opacity(0.0);
    }
    if rc.fold_gliding(key_id) {
        column = column.clip_rounded(radius::COLUMN);
    }
    column
}

/// Inline header row (`32 pt` tall) hosting an auto-focused `26 pt` title field for creating a new
/// Kanban column (`P-BRD-03`).
fn new_column_header(rc: &RenderCtx, next_branch: usize, edit: &rune::TextEdit) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let st = map_app::style(Tier::Head, b, rc.cx.look.family, rc.cx.look.mono);
    let bar_col = Roles::readable_on(ui_map::branch_color(c, next_branch), c.on_page(c.panel), 4.5);
    let count_el = head_count(rc, "0".into()).key(rc.key("board-new-col-count"));
    let bar = el().key(rc.key("board-new-col-bar")).size(BAR_W, BAR_H).radius(1.5).fill(bar_col);
    let sc_ed = rc.scope();
    let sc_k = rc.scope();
    let field = super::super::components::input_focus_ring(
        row()
            .key(rc.key("board-new-col-box"))
            .grow(1.0)
            .min_w(0.0)
            .h(26.0)
            .px(space::PX_6)
            .center_y()
            .radius(radius::CONTROL)
            .fill(rc.v.p.bg)
            .border(1.0, c.hairline)
            .border_layout()
            .clip_rounded(radius::CONTROL),
        rc.v.p,
    )
    .child(
        super::super::focus::stop(rune::text_input(edit, st))
            .key(rc.key(crate::board_app::NEW_COL_FIELD))
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .color(c.strong)
            .hint("Column title", styles::placeholder_ink(rc.v.p))
            .caret(rc.v.p.ink, rc.v.p.sel)
            .label("New column title")
            .on_edit(move |s: &mut App| s.board_new_column_edit_of(&sc_ed))
            .on_input_key(move |s: &mut App, ev: &rune::KeyEvent, tx| s.in_view(&sc_k, |s| s.board_new_column_key(ev, tx))),
    );

    row()
        .key(rc.key("board-new-col-head"))
        .w_full()
        .h(32.0)
        .px(CARD_PX)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::FIELD)
        .child(bar)
        .child(field)
        .child(count_el)
}

/// Inline new-column draft appended to the right end of `board-row` (`P-BRD-03`).
pub(super) fn new_column_el(rc: &RenderCtx, next_branch: usize, col_w: f32, edit: &rune::TextEdit) -> El {
    let c = &rc.cx.look.c;
    let header = new_column_header(rc, next_branch, edit);
    let hint_box = el()
        .key(rc.key("board-new-col-hint"))
        .w_full()
        .px(space::PX_8)
        .pt(space::PX_8)
        .pb(space::PX_8)
        .child(
            row()
                .w_full()
                .h(52.0)
                .center()
                .radius(radius::FIELD)
                .border(1.0, c.hairline.alpha(0.65))
                .border_dash(4.0, 4.0)
                .inert()
                .child(text("Enter to add · Esc to cancel").font(styles::small()).color(c.faint)),
        );
    let sc_l = rc.scope();
    col()
        .key(rc.key("board-new-col"))
        .w(col_w)
        .py(COL_PAD)
        .radius(radius::COLUMN)
        .fill(c.panel)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.board_new_col_laid_out(r, tx)))
        .child(el().w_full().px(space::PX_8).child(header))
        .child(hint_box)
}

/// Header-only inline new-column box appended to the sticky header row in swimlanes mode (`P-BRD-03`).
pub(super) fn new_column_header_box(rc: &RenderCtx, next_branch: usize, col_w: f32, edit: &rune::TextEdit) -> El {
    let c = &rc.cx.look.c;
    let panel_surf = c.on_page(c.panel);
    let header = new_column_header(rc, next_branch, edit);
    let sc_l = rc.scope();
    col()
        .key(rc.key("board-new-col"))
        .w(col_w)
        .py(COL_PAD)
        .radius(radius::COLUMN)
        .fill(panel_surf)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.board_new_col_laid_out(r, tx)))
        .child(el().w_full().px(space::PX_8).child(header))
}

/// The new-card composer (`BRD-032`): a card at the end of its column holding a title field in
/// the card title's style and, under it, its keys. It wears the input ring while it has the
/// keyboard, as the new-column field does.
pub(super) fn composer_el(rc: &RenderCtx, edit: &rune::TextEdit) -> El {
    use super::super::components::{input_focus_ring, key_hint};
    let c = &rc.cx.look.c;
    let p = rc.v.p;
    let km = &rc.v.s.keymap;
    let sc_ed = rc.scope();
    let sc_ch = rc.scope();
    let sc_k = rc.scope();
    let field = super::super::focus::stop(rune::text_input(edit, card_title_style(rc.cx.look.b)))
        .key(rc.key(crate::board_app::COMPOSER_FIELD))
        .w_full()
        .wrap_anywhere()
        .color(c.text)
        .hint("Task title", styles::placeholder_ink(p))
        .caret(p.ink, p.sel)
        .label("New task title")
        .spellcheck(rc.v.s.settings().spellcheck)
        .reveal_caret_on_focus(true)
        .on_edit(move |s: &mut App| s.board_composer_edit_of(&sc_ed))
        .on_input_change(move |s: &mut App, _| s.in_view(&sc_ch, |s| s.ac_after_edit()))
        .on_input_key(move |s: &mut App, ev: &rune::KeyEvent, tx| s.in_view(&sc_k, |s| s.board_composer_key(ev, tx)));
    let keys = row()
        .key(rc.key("board-composer-keys"))
        .w_full()
        .gap(space::PX_10)
        .center_y()
        .child(key_hint(p, km.label("field.submit"), "Add", c.faint))
        .child(key_hint(p, km.label("field.submit-open"), "Add and open", c.faint))
        .child(key_hint(p, km.label("field.cancel"), "Done", c.faint));
    input_focus_ring(
        col()
            .key(rc.key(crate::board_app::COMPOSER))
            .w_full()
            .py(CARD_PY)
            .px(CARD_PX)
            .gap(space::PX_8)
            .radius(radius::FIELD)
            .fill(c.on_page(c.card))
            .border(1.0, c.hairline)
            .border_layout(),
        p,
    )
    .child(field)
    .child(keys)
}

/// Longest a rail's name runs down it before it ends in an ellipsis.
const RAIL_NAME_MAX: f32 = 200.0;
/// A rail's padding above its bar and below its name.
const RAIL_PY: f32 = space::PX_12;

/// The rail's colour bar, count and name, top to bottom, as the column header reads them turned
/// a quarter clockwise (BRD-033). Shared by the rail in the row and its lifted copy in a drag.
pub(super) fn rail_face(rc: &RenderCtx, col_data: &Column) -> El {
    let c = &rc.cx.look.c;
    let look = &rc.cx.look;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let id = n.id;
    let st = map_app::style(Tier::Head, look.b, look.family, look.mono);
    let bar_col = Roles::readable_on(ui_map::branch_color(c, n.branch), c.on_page(c.panel), 4.5);
    // The header's `3 × 14` branch bar, laid across the rail as the name turns down it.
    let bar = el().size(BAR_H, BAR_W).child(
        super::super::components::branch_bar(bar_col, BAR_H)
            .key(rc.key(&format!("board-folded-bar:{id}")))
            .pin(Some((BAR_H - BAR_W) * 0.5), Some((BAR_W - BAR_H) * 0.5), None, None)
            .rotate(std::f32::consts::FRAC_PI_2),
    );
    let visible_n = col_data.filtered_cards(t, rc.filters).len();
    let total = col_data.cards.len();
    let count_text = if visible_n == total { total.to_string() } else { format!("{visible_n}/{total}") };
    let count = head_count(rc, count_text).key(rc.key(&format!("board-folded-count:{id}")));
    let mut rich = ui_map::label(rc.cx, n, st, c.strong);
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, col_data.heading);
    }
    let lh = if st.line_height > 0.0 { st.line_height } else { st.size * 1.25 };
    let len = (rune::text::measure(&rich.text, &rich.spans, st, None).0.ceil() + 2.0).min(RAIL_NAME_MAX);
    // Laid out upright as a `len × lh` line, then turned about its middle into the `lh × len`
    // box that holds its place in the rail.
    let name = rich
        .el(st, c.strong, None)
        .focusable(false)
        .truncate()
        .size(len, lh)
        .pin(Some((lh - len) * 0.5), Some((len - lh) * 0.5), None, None)
        .rotate(std::f32::consts::FRAC_PI_2);
    col()
        .w_full()
        .py(RAIL_PY)
        .gap(space::PX_8)
        .items_center()
        .child(bar)
        .child(count)
        .child(el().key(rc.key(&format!("board-folded-name:{id}"))).size(lh, len).child(name))
}

/// A folded column as a rail in its own place in the row (BRD-033): `BOARD_RAIL_W` wide, on the
/// column's own `panel` surface and corners, as tall as its face. A press opens the column (with
/// `Ctrl` or `Shift` it joins the column selection), dragging it moves the column, and a card
/// held over it lands at the end of the column. In the row the rail's host is the column's host,
/// so folding and unfolding glide one frame between the two widths. Under Swimlanes the host
/// keeps the open headers' height `hang_h` and the rail hangs from it over the lanes.
pub(super) fn rail_el(rc: &RenderCtx, ci: usize, col_data: &Column, settling: bool, hang_h: Option<f32>) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let id = n.id;
    let hover_anim = rc.hover_anim();
    let selected = rc.sel == Some(id) && !settling;
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, id) && !rc.holding;
    let is_drop = rc.slot.is_some_and(|sl| sl.parent == SlotParent::Column(ci));
    let cards = match col_data.cards.len() {
        1 => "1 card".to_string(),
        k => format!("{k} cards"),
    };

    let sc_hl = rc.scope();
    let sc_cl = rc.scope();
    let sc_pr = rc.scope();
    let sc_mn = rc.scope();
    let sc_dr = rc.scope();
    let mut rail = rail_face(rc, col_data)
        .key(rc.key(&format!("board-folded-col:{id}")))
        .radius(radius::COLUMN)
        .focus_selected(selected || multi_selected)
        .role("button")
        .label(format!("{}, {cards}, folded", n.label))
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(id, r, tx)));
    if !rc.holding && !selected && !is_drop {
        rail = rail.hover(c.hover).hover_motion(hover_anim, hover_anim);
    }
    let bounds_marker = el()
        .key(rc.key(&if settling { format!("board-col-seat:{id}") } else { col_key(id) }))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_col_laid_out(id, r, tx)));
    let drop_ring = is_drop.then(|| {
        super::super::components::drop_zone(rc.v.p, rc.key(&format!("board-folded-drop:{id}")), radius::COLUMN, 0.06, 0.75)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
    });
    let multi_ring = multi_selected.then(|| {
        let (bw, ba) = if selected { (1.0, 0.45) } else { (1.5, 0.75) };
        super::super::components::selection_overlay(rc.v.p, rc.key(&format!("board-multi-sel:{id}")), radius::COLUMN, bw, ba)
    });
    let mut face = el()
        .key(rc.key(&format!("board-head-host:{id}")))
        .w(crate::page::BOARD_RAIL_W)
        .cursor(rune::Cursor::Pointer)
        .help(format!("Unfold {}", n.label))
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_pr, |s| s.board_click_rail(id, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_mn, |s| s.board_column_menu(id, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_col_drag(id, d, tx)))
        .child(bounds_marker)
        .child(rail)
        .children(drop_ring)
        .children(multi_ring);
    let host_key = rc.key(&if settling { format!("board-col-seat-host:{id}") } else { format!("board-col-host:{id}") });
    let mut host = match hang_h {
        None => col().key(host_key).w(crate::page::BOARD_RAIL_W).radius(radius::COLUMN).fill(c.panel).child_exit(Transition::none()).child(face),
        Some(h) => {
            face = face.pin(Some(0.0), Some(0.0), None, None).radius(radius::COLUMN).fill(c.on_page(c.panel));
            el().key(host_key).size(crate::page::BOARD_RAIL_W, h).child_exit(Transition::none()).child(face)
        }
    };
    if settling {
        host = host.opacity(0.0);
    }
    // In the row, the host clips to its frame while it glides from the column's width to the
    // rail's; under Swimlanes the rail hangs outside its host, which clipping would cut off.
    if hang_h.is_none() && rc.fold_gliding(id) {
        host = host.clip_rounded(radius::COLUMN);
    }
    host
}

/// Out-of-flow drag host keeping Rune's drag capture alive while a card is lifted: an empty
/// element on the lifted card's own keyed path.
pub(super) fn held_card_host(rc: &RenderCtx, cid: NodeId) -> El {
    let sc = rc.scope();
    el().key(rc.key(&format!("board-card-host:{cid}")))
        .pin(Some(0.0), Some(0.0), None, None)
        .size(0.0, 0.0)
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc, |s| s.board_card_drag(cid, d, tx)))
}

/// [`held_card_host`] for a lifted subtask row, inside its `board-subtask-group:{sid}` wrapper when
/// the row has subtasks of its own, as the row sits when it is not held.
fn held_row_host(rc: &RenderCtx, sid: NodeId, has_subs: bool) -> El {
    let sc = rc.scope();
    let host = el()
        .key(rc.key(&format!("board-subtask-host:{sid}")))
        .pin(Some(0.0), Some(0.0), None, None)
        .size(0.0, 0.0)
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc, |s| s.board_card_drag(sid, d, tx)));
    if has_subs {
        el().key(rc.key(&format!("board-subtask-group:{sid}")))
            .pin(Some(0.0), Some(0.0), None, None)
            .size(0.0, 0.0)
            .child(host)
    } else {
        host
    }
}

/// Renders a top-level task card; when it has subtasks, its checklist sits inside the card under
/// the footer (BRD-004), in a container that is always there so unfolding never remounts the card.
/// `lane` is the tag of the swimlane the card sits in, which its footer leaves out (`BRD-009`).
pub(super) fn card_tree_el(rc: &RenderCtx, card: &Card, col_id: u64, col_branch: usize, lane: Option<&str>) -> El {
    let id = rc.t.nodes[card.node].id;
    let selected = rc.sel == Some(id);
    let settling = rc.settling_card == Some(id);
    let is_expanded = !card.subtasks.is_empty() && rc.expanded.contains(&id);
    let checklist = (!card.subtasks.is_empty()).then(|| subtask_list_el(rc, card, col_id, col_branch, 0, settling));
    card_el(rc, card, CardView { col_id, col_branch, selected, settling, is_expanded, lane }, checklist)
}

/// The clipped container for `card`'s subtask checklist: one row per subtask while `card` is
/// unfolded, sliding open under the footer and closed again (`depth` 0 is a card's own list).
fn subtask_list_el(rc: &RenderCtx, card: &Card, col_id: u64, col_branch: usize, depth: usize, settling: bool) -> El {
    let t = rc.t;
    let id = t.nodes[card.node].id;
    let sub_t = rc.sub_transition();
    let open = rc.expanded.contains(&id) && !settling;
    let list = open.then(|| {
        let sub_slot = rc.slot.filter(|sl| sl.parent == SlotParent::Card(card.node)).map(|sl| sl.index);
        let sub_undo = rc
            .v
            .s
            .board_inline_undo_of(rc.v.view)
            .filter(|u| u.parent_sub.is_some_and(|(pid, _)| pid == id));
        let sc_sl = rc.scope();
        let mut rows = checklist_frame(rc, depth)
            .key(rc.key(&format!("board-subs:{id}")))
            .motion(rc.glide_spring())
            .child_exit(Transition::none())
            .transition(sub_t)
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_sl, |s| s.board_sub_list_laid_out(id, r, tx)));
        let mut slot_placed = false;
        let mut sub_undo_placed = false;
        let mut rest_k = 0usize;
        for (sub_idx, sub) in card.subtasks.iter().enumerate() {
            if let Some(u) = sub_undo
                && !sub_undo_placed
                && let Some((_, target_sub_idx)) = u.parent_sub
                && sub_idx == target_sub_idx.min(card.subtasks.len())
            {
                rows = rows.child(board_undo_row_el(rc, u, false));
                sub_undo_placed = true;
            }
            let sid = t.nodes[sub.node].id;
            if rc.held_card == Some(sid) {
                rows = rows.child(held_row_host(rc, sid, !sub.subtasks.is_empty()));
                continue;
            }
            if sub_slot == Some(rest_k) {
                rows = rows.child(slot_space_el(rc, false));
                slot_placed = true;
            }
            rows = rows.child(subtask_row_el(rc, sub, col_id, col_branch, depth + 1));
            rest_k += 1;
        }
        if let Some(u) = sub_undo
            && !sub_undo_placed
        {
            rows = rows.child(board_undo_row_el(rc, u, false));
        }
        if sub_slot.is_some() && !slot_placed {
            rows = rows.child(slot_space_el(rc, false));
        }
        rows
    });
    let clip = el()
        .key(rc.key(&format!("board-subs-clip:{id}")))
        .clip_soft(0.0)
        .motion(rc.glide_spring())
        .child_exit(sub_t)
        .children(list);
    // A card's own list reaches into the card's side padding so a row's hover and selection
    // frame the checkbox and the text with room to spare, while both line up with the title.
    if depth == 0 { clip.mx(-ROW_PX) } else { clip.w_full() }
}

/// The column a checklist's rows stack in: a card's own list (`depth` 0) opens with a hairline
/// under the footer; a row's list sits in by [`ROW_INDENT`].
fn checklist_frame(rc: &RenderCtx, depth: usize) -> El {
    let rows = col().w_full();
    if depth == 0 {
        let c = &rc.cx.look.c;
        rows.pt(space::PX_6).child(el().h(1.0).mx(ROW_PX).mb(space::PX_4).fill(c.hairline).inert())
    } else {
        rows.pl(ROW_INDENT)
    }
}

/// `card`'s unfolded checklist as the lifted copy of the card draws it: the same rows, inert.
pub(super) fn held_checklist(rc: &RenderCtx, card: &Card, col_branch: usize, depth: usize) -> Option<El> {
    if card.subtasks.is_empty() || !rc.expanded.contains(&rc.t.nodes[card.node].id) {
        return None;
    }
    let mut rows = checklist_frame(rc, depth);
    for sub in &card.subtasks {
        rows = rows
            .child(subtask_face(rc, sub, col_branch, false).w_full().h(ROW_H).px(ROW_PX))
            .children(held_checklist(rc, sub, col_branch, depth + 1));
    }
    Some(if depth == 0 { el().mx(-ROW_PX).child(rows) } else { rows })
}

/// One subtask as a checklist row (BRD-004, BRD-011): a checkbox that toggles it, its first line
/// cut to one line, and a folding handle when it has subtasks of its own, which unfold indented
/// under it. The row takes the board selection and every card action, keyed by `NodeId`.
fn subtask_row_el(rc: &RenderCtx, sub: &Card, col_id: u64, col_branch: usize, depth: usize) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let id = t.nodes[sub.node].id;
    let selected = rc.sel == Some(id);
    let settling = rc.settling_card == Some(id);
    let has_subs = !sub.subtasks.is_empty();
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, id) && !rc.holding && !settling;
    let key = rc.key(&if settling { format!("board-subtask-seat:{id}") } else { format!("board-subtask:{id}") });
    let sc_l = rc.scope();
    let mut row_el = subtask_face(rc, sub, col_branch, true)
        .key(key)
        .w_full()
        .h(ROW_H)
        .px(ROW_PX)
        .radius(radius::CONTROL)
        .role("listitem")
        .label(t.nodes[sub.node].label.clone())
        .focus_selected((selected || multi_selected) && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.board_card_laid_out(id, col_id, r, tx)));
    if multi_selected {
        let (bw, ba) = if !selected { (1.5, 0.75) } else { (1.0, 0.45) };
        row_el = row_el.child(super::super::components::selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{id}")),
            radius::CONTROL,
            bw,
            ba,
        ));
    }
    if settling {
        row_el = row_el.opacity(0.0);
    } else {
        let sc_hv = rc.scope();
        row_el = row_el.on_hover_change(move |s: &mut App, inside, tx| s.in_view(&sc_hv, |s| s.board_hover_subtask(id, inside, tx)));
        if !rc.holding {
            let hover_anim = rc.hover_anim();
            row_el = row_el.hover_group().hover_motion(hover_anim, hover_anim);
            if selected {
                let sz = rc.v.board().layout.borrow().cards.get(&id).map(|r| [r[2], r[3]]);
                let grow = sz.map_or(1.0, |[w, h]| Highlight::scale_for(w, h, rc.reduced));
                row_el = Highlight::lift(row_el.scale(grow), rc.v.p, true);
            } else {
                row_el = row_el.hover(c.hover);
            }
        }
    }
    let sc_p = rc.scope();
    let sc_dp = rc.scope();
    let sc_sp = rc.scope();
    let sc_dr = rc.scope();
    let host = el()
        .key(rc.key(&format!("board-subtask-host:{id}")))
        .w_full()
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(id, false, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(id, false, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_sp, |s| s.board_card_menu(id, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(id, d, tx)))
        .child(row_el.paint_order(if selected { 10 } else { 5 }));
    if !has_subs {
        return host;
    }
    col()
        .key(rc.key(&format!("board-subtask-group:{id}")))
        .w_full()
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .child(host)
        .child(subtask_list_el(rc, sub, col_id, col_branch, depth, settling))
}

/// A subtask row's content: the checkbox, the first line in the card's text style (`dim` when
/// done, never struck through) with Find marks, and the folding handle when it has subtasks.
/// `interactive` is false for the lifted copy that follows the pointer.
pub(super) fn subtask_face(rc: &RenderCtx, sub: &Card, col_branch: usize, interactive: bool) -> El {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let i = sub.node;
    let id = t.nodes[i].id;
    let checked = board::task_state(t, i) == Some(Task::Done);
    let editable = interactive && rc.editable && !rc.holding;
    let sm = super::super::components::CheckboxSize::Sm;
    let face = board::card_face(t, sub);
    let st = card_text_style(rc.cx.look.b, rc.cx.look.family);
    let bx = page::task_box(st.size);
    let scale = bx / sm.box_px();
    let row_h = if editable { size::CONTROL_BAR } else { st.line_height };
    let label_top = (row_h - st.line_height) / 2.0;
    let box_y = crate::theme::px(label_top + crate::ui::baseline(st) - bx);
    // Pin the checkbox inside a `bx × row_h` slot so its bottom sits flush on the text baseline
    // while keeping its `24 × 24 pt` pointer target symmetric around the box (and off Tab order).
    let check = if editable {
        let tip = if checked { "Mark not done" } else { "Mark done" };
        let target = size::CONTROL_BAR.max(size::CONTROL_BAR * scale).max(bx);
        let pad = (target - bx) * 0.5;
        let sc_t = rc.scope();
        let ctrl = super::super::components::checkbox_control(
            rc.v.p,
            rc.key(&format!("board-subtask-check:{id}")),
            t.nodes[i].label.clone(),
            checked,
            sm,
            scale,
            crate::ui::tokens::Zone::Page,
            move |s: &mut App, tx| s.in_view(&sc_t, |s| s.board_toggle_task(id, tx)),
        )
        .focusable(false)
        .help(tip);
        el().size(bx, row_h).child(ctrl.pin(Some(-pad), Some(box_y - pad), None, None))
    } else {
        el().size(bx, row_h).child(
            super::super::components::checkbox_box_sized(rc.v.p, checked, sm, scale)
                .pin(Some(0.0), Some(box_y), None, None),
        )
    };
    let ink = if checked { c.dim } else { c.text };
    let mut rich = rc.cx.rich(&face.title, super::super::preview::Tone::top(ink, st.size, 1.45));
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, i);
    }
    let label = rich
        .el(st, ink, None)
        .key(rc.key(&format!("board-subtask-title:{id}")))
        .focusable(false)
        .truncate()
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let mut face_row = row().gap(space::PX_8).center_y().child(check).child(label);
    if !sub.subtasks.is_empty() {
        let open = rc.expanded.contains(&id);
        let tip = if open { "Fold subtasks" } else { "Unfold subtasks" };
        let dot_col = Roles::readable_on(ui_map::branch_color(c, col_branch), c.on_page(c.card), 3.1);
        let handle = super::super::components::IconButton::disclosure(rc.v.p, rc.key(&format!("board-fold:{id}")), open, tip)
            .zone(crate::ui::tokens::Zone::Page)
            .tint(dot_col, dot_col)
            .cursor_pointer(interactive);
        face_row = face_row.child(if interactive {
            let sc_f = rc.scope();
            handle.on_press(move |s: &mut App, tx| s.in_view(&sc_f, |s| s.board_toggle_fold(id, tx))).focusable(false).no_focus_ring()
        } else {
            handle.disabled(true).el()
        });
    }
    face_row
}


/// A column header's card count, set after its title (BRD-009): tabular, regular weight, in `dim`.
pub(super) fn head_count(rc: &RenderCtx, count: String) -> El {
    let look = &rc.cx.look;
    let st = map_app::style(Tier::Body, look.b, look.family, look.mono);
    text(count).font(st.features(styles::INTER_FEATURES_TNUM)).color(look.c.dim)
}

/// Column header row (BRD-009, BRD-021): 3 × 14 px branch colour bar, bold `B` title truncated
/// with ellipsis, the quieter card count after it, and hover-revealed right-corner `+` add button
/// at full `Zone::Page` rest contrast.
pub(super) fn column_header(rc: &RenderCtx, col_data: &Column, h_key: &str, selected: bool, key_id: u64, visible_count: usize) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let id = n.id;
    let st = map_app::style(Tier::Head, b, rc.cx.look.family, rc.cx.look.mono);
    let bar_col = Roles::readable_on(ui_map::branch_color(c, n.branch), c.on_page(c.panel), 4.5);
    let count_text = if visible_count == col_data.cards.len() {
        visible_count.to_string()
    } else {
        format!("{visible_count}/{}", col_data.cards.len())
    };
    let count_el = head_count(rc, count_text).key(rc.key(&format!("board-count:{id}")));
    let bar = el().key(rc.key(&format!("board-bar:{id}"))).size(BAR_W, BAR_H).radius(1.5).fill(bar_col);
    let mut rich = ui_map::label(rc.cx, n, st, c.strong);
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, col_data.heading);
    }
    let title = rich.el(st, c.strong, None).focusable(false).truncate().shrink().min_w(0.0);
    let hover_anim = rc.hover_anim();

    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, id) && !rc.holding;
    let sc_hl = rc.scope();
    let mut head_row = row()
        .key(h_key)
        .w_full()
        .h(crate::page::BOARD_HEAD_H)
        .px(CARD_PX)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::FIELD)
        .focus_selected(selected || multi_selected)
        .role("button")
        .label(n.label.clone())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(key_id, r, tx)))
        .child(bar)
        .child(title)
        .child(count_el);

    if !rc.holding {
        head_row = head_row.hover_group().hover_motion(hover_anim, hover_anim);
        if !selected {
            head_row = head_row.hover(c.hover);
        }
    }
    if selected && !rc.holding {
        let sz = rc.v.board().layout.borrow().heads.get(&key_id).map(|r| [r[2], r[3]]);
        let grow = sz.map_or(1.0, |[w, h]| Highlight::scale_for(w, h, rc.reduced));
        head_row = Highlight::lift(
            head_row.fill(c.on_page(c.panel)).scale(grow).paint_order(10),
            rc.v.p,
            true,
        );
    }
    if multi_selected {
        let (bw, ba) = if !selected { (1.5, 0.75) } else { (1.0, 0.45) };
        head_row = head_row.child(super::super::components::selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{id}")),
            radius::FIELD,
            bw,
            ba,
        ));
    }
    let sc_p = rc.scope();
    let sc_dp = rc.scope();
    let sc_sp = rc.scope();
    let sc_dr = rc.scope();
    el().key(rc.key(&format!("board-head-host:{id}")))
        .w_full()
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(id, true, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(id, true, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_sp, |s| s.board_column_menu(id, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_col_drag(id, d, tx)))
        .child(head_row)
}

struct CardView<'a> {
    col_id: u64,
    col_branch: usize,
    selected: bool,
    settling: bool,
    is_expanded: bool,
    lane: Option<&'a str>,
}

/// One top-level task card on the board, with its subtask `checklist` under the footer. Keyed by
/// `NodeId`.
fn card_el(rc: &RenderCtx, card_data: &Card, view: CardView, checklist: Option<El>) -> El {
    let CardView { col_id, col_branch, selected, settling, is_expanded, lane } = view;
    let c = &rc.cx.look.c;
    let n = &rc.t.nodes[card_data.node];
    let id = n.id;
    let key = rc.key(&if settling { format!("board-card-seat:{id}") } else { card_key(id) });
    let hover_anim = rc.hover_anim();

    let face = card_body(rc, card_data, col_branch, is_expanded, true, lane);
    let body = match checklist {
        Some(list) => col().w_full().child(face).child(list),
        None => face,
    };
    let glass_selected = selected && !rc.holding && !settling;
    let multi_selected = rc.v.s.board_is_multi_selected_of(rc.v.view, id) && !rc.holding && !settling;
    let sc_cl = rc.scope();
    let mut card = el()
        .key(key)
        .w_full()
        .py(CARD_PY)
        .px(CARD_PX)
        .radius(radius::FIELD)
        .fill(c.on_page(c.card))
        .border(
            1.0,
            if glass_selected || multi_selected {
                rune::Color::TRANSPARENT
            } else {
                c.hairline
            },
        )
        .border_layout()
        .role("listitem")
        .label(n.label.clone())
        .focus_selected((selected || multi_selected) && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_card_laid_out(id, col_id, r, tx)))
        .child(body);
    if multi_selected {
        let (bw, ba) = if !glass_selected { (1.5, 0.75) } else { (1.0, 0.45) };
        card = card.child(super::super::components::selection_overlay(
            rc.v.p,
            rc.key(&format!("board-multi-sel:{id}")),
            radius::FIELD,
            bw,
            ba,
        ));
    }

    if settling {
        card = card.opacity(0.0);
    } else {
        let sc_hv = rc.scope();
        card = card.on_hover_change(move |s: &mut App, inside, tx| s.in_view(&sc_hv, |s| s.board_hover_card(id, inside, tx)));
        if !rc.holding {
            card = card.hover_group().hover_motion(hover_anim, hover_anim);
            if !selected {
                card = card.hover(c.hover);
            }
        }
        if selected && !rc.holding {
            let sz = rc.v.board().layout.borrow().cards.get(&id).map(|r| [r[2], r[3]]);
            let grow = sz.map_or(1.0, |[w, h]| Highlight::scale_for(w, h, rc.reduced));
            card = Highlight::lift(
                card.scale(grow).paint_order(10),
                rc.v.p,
                true,
            );
        }
    }

    let host_key = rc.key(&if settling {
        format!("board-card-seat-host:{id}")
    } else {
        format!("board-card-host:{id}")
    });
    let sc_p = rc.scope();
    let sc_dp = rc.scope();
    let sc_sp = rc.scope();
    let sc_dr = rc.scope();
    el().key(host_key)
        .w_full()
        .px(space::PX_4)
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(id, false, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(id, false, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_sp, |s| s.board_card_menu(id, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(id, d, tx)))
        .child(card)
}

/// Renders a task card's inner content (BRD-010): the title (the task's first source line) at
/// regular weight, capped to 3 lines with a triple-dots overflow indicator (a temporary in-card
/// scroll viewport when Find matches text in an overflowing title), led by a tick when the task
/// is done; the body in `dim`, capped to 2 lines with triple dots on overflow; then one footer
/// row of tags on the left and, on the right, the folding handle, the subtask progress and one
/// mark per kind of block under the task.
/// The card's face: title, body and footer. Its footer leaves out `lane`, the tag of the swimlane
/// it sits in, since the lane's header already names it.
pub(super) fn card_body(rc: &RenderCtx, card_data: &Card, col_branch: usize, is_expanded: bool, interactive: bool, lane: Option<&str>) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let i = card_data.node;
    let id = t.nodes[i].id;
    let card_surf = c.on_page(c.card);
    let mut face = board::card_face(t, card_data);
    if let Some(lane) = lane {
        face.tags.retain(|tg| !tg.eq_ignore_ascii_case(lane));
    }

    let st = card_title_style(b);
    let checked = board::task_state(t, i) == Some(Task::Done);
    let ink = if checked { c.dim } else { c.text };
    let tick_w = if checked { TICK + space::PX_6 } else { 0.0 };
    let inner_w = rc.card_inner_w;
    let title_w = (inner_w - tick_w).max(40.0);

    let mut rich = rc.cx.rich(&face.title, super::super::preview::Tone::top(ink, st.size, 1.45));
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, i);
    }
    let title_hits = rc.find.map_or(0, |f| f.matcher.find_ranges(&rich.text).len());
    let anywhere = rune::text::RichLayoutOptions::new().wrap_anywhere();
    let full_h = if rich.text.is_empty() {
        st.line_height
    } else {
        rune::text::measure_with(&rich.text, &rich.spans, st, Some(title_w), anywhere).1.max(st.line_height)
    };
    let max_label_h = (st.line_height * CARD_MAX_LINES).ceil();
    let overflows = full_h > max_label_h + 1.0;
    let has_find_hit = !rich.marks.is_empty();

    // When this overflowing card holds the current Find match, precompute the exact y-offset so
    // the temporary 3-line search viewport scrolls right to the matched line.
    let cur_scroll_target = if overflows && has_find_hit && interactive
        && let Some(f) = rc.find
        && let Some(cur) = f.cur.filter(|h| h.node == i && h.pid.is_none())
        && let Some(r) = f.matcher.find_ranges(&rich.text).get(cur.k).cloned()
    {
        let end = r.end.min(rich.text.len());
        let pre_spans: Vec<rune::Span> = rich
            .spans
            .iter()
            .filter_map(|sp| {
                let s = sp.start as usize;
                let e = (sp.end as usize).min(end);
                (s < e).then_some(rune::Span { start: s as u32, end: e as u32, ..*sp })
            })
            .collect();
        let pre_h = if end == 0 {
            st.line_height
        } else {
            rune::text::measure_with(&rich.text[..end], &pre_spans, st, Some(title_w), anywhere).1.max(st.line_height)
        };
        let target_y = (pre_h - st.line_height * 2.0).clamp(0.0, (full_h - max_label_h).max(0.0));
        Some((cur.k, f.q.to_string(), target_y))
    } else {
        None
    };

    let label_el = rich
        .el(st, ink, None)
        .key(rc.key(&format!("board-card-title:{id}")))
        .focusable(false)
        .wrap_anywhere()
        .w_full()
        .min_w(0.0);

    let label_box = if !overflows {
        label_el
    } else if has_find_hit && interactive {
        let mut sc = col()
            .key(rc.key(&format!("board-card-scroll:{id}")))
            .w_full()
            .h(max_label_h)
            .scroll(ScrollSpec { stick_bottom: false })
            .scroll_fade(rune::ScrollFade::strength(st.line_height * 0.9).full_at(0.15).linear())
            .child(label_el);
        if let Some((mk, mq, ty)) = cur_scroll_target {
            let sc_f = rc.scope();
            sc = sc.on_layout_tx(move |s: &mut App, _, tx| s.in_view(&sc_f, |s| s.board_card_find_scroll_laid_out(id, mk, &mq, ty, tx)));
        }
        sc
    } else {
        col()
            .key(rc.key(&format!("board-card-clip:{id}")))
            .w_full()
            .child(el().w_full().h(max_label_h).clip_rounded(0.0).child(label_el))
            .child(super::super::components::overflow_dots_row(rc.key(&format!("board-card-more:{id}")), c.faint))
    };

    // A done card is dimmed and led by a tick, never struck through (BRD-011).
    let title_box = if checked {
        let tick = row()
            .key(rc.key(&format!("board-card-done:{id}")))
            .h(st.line_height)
            .center_y()
            .label("Done")
            .child(icon(&icons::CHECK, TICK).color(c.dim));
        row().w_full().gap(space::PX_6).child(tick).child(label_box.grow(1.0).min_w(0.0))
    } else {
        label_box
    };

    let mut head = col().w_full().gap(space::PX_2).child(title_box);
    if !face.body.is_empty() {
        let bst = card_text_style(b, rc.cx.look.family);
        let mut body = rc.cx.rich(&face.body, super::super::preview::Tone::top(c.dim, bst.size, 1.45));
        if let Some(f) = rc.find {
            body.marks = find_marks_from(c, &body.text, f, i, title_hits);
        }
        let rule_w = if face.quote { space::PX_2 + space::PX_8 } else { 0.0 };
        let body_h = rune::text::measure_with(&body.text, &body.spans, bst, Some(inner_w - rule_w), anywhere)
            .1
            .max(bst.line_height);
        let max_body_h = (bst.line_height * CARD_BODY_LINES).ceil();
        // A Find match in the body shows the whole body, so the match is never under the fade.
        let clamp = body_h > max_body_h + 1.0 && body.marks.is_empty();
        let body_el = body
            .el(bst, c.dim, None)
            .key(rc.key(&format!("board-card-body:{id}")))
            .focusable(false)
            .wrap_anywhere()
            .w_full()
            .min_w(0.0);
        let body_box = if clamp {
            col()
                .key(rc.key(&format!("board-card-body-clip:{id}")))
                .w_full()
                .child(el().w_full().h(max_body_h).clip_rounded(0.0).child(body_el))
                .child(super::super::components::overflow_dots_row(rc.key(&format!("board-card-body-more:{id}")), c.faint))
        } else {
            body_el
        };
        head = head.child(if face.quote {
            let rule_h = if clamp { max_body_h + super::super::components::OVERFLOW_DOTS_H } else { body_h };
            let rule = el().w(space::PX_2).h(rule_h).radius(1.0).fill(c.hairline);
            row().key(rc.key(&format!("board-card-quote:{id}"))).w_full().gap(space::PX_8).child(rule).child(body_box.grow(1.0).min_w(0.0))
        } else {
            body_box
        });
    }

    // The first image as a 3:1 strip, cropped to fill, in place of the image mark. Its height
    // never waits on the decode. An image that cannot load keeps the mark instead.
    let strip = face.image.as_ref().and_then(|img| {
        let pixels = match rc.cx.pic(img) {
            super::super::preview::Pic::Ready(i) => Some(i.pixels().clone()),
            super::super::preview::Pic::Loading => None,
            super::super::preview::Pic::Missing(_) => return None,
        };
        let strip = el()
            .key(rc.key(&format!("board-card-image:{id}")))
            .w_full()
            .h((inner_w / 3.0).round())
            .radius(radius::INNER)
            .fill(c.on_page(c.panel))
            .border(1.0, c.hairline)
            .border_layout()
            .role("img")
            .label(if img.alt.is_empty() { "Image".to_string() } else { img.alt.clone() });
        Some(match &pixels {
            // Inside the hairline, which the picture would otherwise cover.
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
        head = col().w_full().gap(space::PX_8).child(head).child(strip);
    }

    let has_subs = !card_data.subtasks.is_empty();
    let has_tags = !face.tags.is_empty();
    if !has_subs && !has_tags && face.marks.is_empty() {
        return head;
    }

    // The footer's right side: folding handle, subtask progress, block marks.
    let dot_col = Roles::readable_on(ui_map::branch_color(c, col_branch), card_surf, 3.1);
    let mut meta_row = row().key(rc.key(&format!("board-meta:{id}"))).gap(space::PX_6).center_y();
    let mut meta_parts: Vec<f32> = Vec::new();
    if has_subs {
        let fold_tip = if is_expanded { "Fold subtasks" } else { "Unfold subtasks" };
        let mut handle_b = super::super::components::IconButton::disclosure(rc.v.p, rc.key(&format!("board-fold:{id}")), is_expanded, fold_tip)
            .zone(crate::ui::tokens::Zone::Page)
            .tint(dot_col, dot_col)
            .cursor_pointer(interactive);
        let handle = if interactive {
            let sc_f = rc.scope();
            handle_b
                .on_press(move |s: &mut App, tx| s.in_view(&sc_f, |s| s.board_toggle_fold(id, tx)))
                .focusable(false)
                .no_focus_ring()
        } else {
            handle_b = handle_b.disabled(true);
            handle_b.el()
        };
        let dots_states = card_data.subtask_dots(t);
        meta_parts.push(super::super::components::IconButtonSize::Sm.target());
        meta_parts.push(super::super::components::subtask_progress_measure_w(&dots_states));
        meta_row = meta_row
            .child(handle)
            .child(subtask_progress(rc.v.p, &dots_states, dot_col, c.faint, rc.key(&format!("board-dots:{id}"))));
    }
    for &mark in &face.marks {
        let ic = match mark {
            board::CardMark::Table => &icons::TABLE,
            board::CardMark::Code => &icons::CODE,
            board::CardMark::Diagram => &icons::DIAGRAM,
            board::CardMark::Image => &icons::IMAGE,
            board::CardMark::Quote => &icons::QUOTE,
        };
        let key = rc.key(&format!("board-mark:{id}:{}", mark.key()));
        meta_parts.push(MARK);
        meta_row = meta_row.child(
            el().key(key)
                .label(mark.name())
                .help(format!("{} · click card to preview", mark.name()))
                .child(icon(ic, MARK).color(c.dim)),
        );
    }
    let meta_w = meta_parts.iter().sum::<f32>() + meta_parts.len().saturating_sub(1) as f32 * space::PX_6;

    // One footer row: tags on the left with a `+N` pill for those that do not fit beside the
    // right side, which keeps its place.
    let mut foot = row().key(rc.key(&format!("board-card-foot:{id}"))).w_full().gap(space::PX_8).center_y();
    if has_tags {
        let footer_tags = &face.tags;
        let tags_w = if meta_parts.is_empty() { inner_w } else { inner_w - meta_w - space::PX_8 };
        let gap = space::PX_4;
        let tag_widths: Vec<f32> = footer_tags
            .iter()
            .map(|tg| {
                let lbl = format!("#{tg}");
                let matched = rc.find.is_some_and(|f| f.matcher.is_match(&lbl));
                super::super::components::tag_badge_measure_w(&lbl) + if matched { 2.0 } else { 0.0 }
            })
            .collect();
        let total_w: f32 = tag_widths.iter().sum::<f32>() + (tag_widths.len().saturating_sub(1) as f32) * gap;
        let visible_count = if total_w <= tags_w || footer_tags.len() <= 1 {
            footer_tags.len()
        } else {
            let mut used = 0.0f32;
            let mut fit = 0usize;
            for (ti, &w) in tag_widths.iter().enumerate() {
                let next_used = if ti == 0 { w } else { used + gap + w };
                let rem = tag_widths.len() - (ti + 1);
                let need = if rem > 0 {
                    let plus_w = super::super::components::tag_badge_measure_w(&format!("+{rem}"));
                    next_used + gap + plus_w
                } else {
                    next_used
                };
                if need <= tags_w {
                    used = next_used;
                    fit = ti + 1;
                } else {
                    break;
                }
            }
            fit
        };
        let hidden_tags = &footer_tags[visible_count..];
        let hidden_count = hidden_tags.len();

        let mut tags_row = row()
            .key(rc.key(&format!("board-card-tags:{id}")))
            .grow(1.0)
            .min_w(0.0)
            .gap(gap)
            .center_y();
        for (ti, tg) in footer_tags[..visible_count].iter().enumerate() {
            let tag_lbl = format!("#{tg}");
            let matched = rc.find.is_some_and(|f| f.matcher.is_match(&tag_lbl));
            let tone = if checked && !matched {
                super::super::components::TagTone::Neutral
            } else {
                super::super::components::TagTone::Accent
            };
            let badge = super::super::components::TagBadge::new(rc.v.p, tg.clone())
                .hash()
                .tone(tone)
                .key(rc.key(&format!("board-card-tag:{id}:{ti}")))
                .aria_label(tag_lbl);
            let mut chip = if interactive {
                let tag_click = tg.clone();
                let sc_tg = rc.scope();
                badge
                    .on_press("link", move |s: &mut App, tx| s.in_view(&sc_tg, |s| s.board_toggle_tag_filter(&tag_click, tx)))
                    .focusable(false)
            } else {
                badge.el()
            };
            if matched {
                chip = chip.fill(c.find).border(1.0, c.accent);
            }
            tags_row = tags_row.child(chip);
        }
        if hidden_count > 0 {
            let hidden_list = hidden_tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(", ");
            let hidden_matched = rc
                .find
                .is_some_and(|f| hidden_tags.iter().any(|t| f.matcher.is_match(&format!("#{t}"))));
            let mut more = super::super::components::TagBadge::new(rc.v.p, format!("+{hidden_count}"))
                .tone(super::super::components::TagTone::Neutral)
                .key(rc.key(&format!("board-card-tags-more:{id}")))
                .aria_label(format!("{hidden_count} more tags: {hidden_list}"))
                .help(hidden_list)
                .el();
            if hidden_matched {
                more = more.fill(c.find).border(1.0, c.accent);
            }
            tags_row = tags_row.child(more);
        }
        foot = foot.child(tags_row);
    } else {
        foot = foot.child(el().grow(1.0));
    }
    if !meta_parts.is_empty() {
        foot = foot.child(meta_row);
    }

    col().w_full().gap(space::PX_6).child(head).child(foot)
}

/// The done tick before a done card's title.
const TICK: f32 = 10.0;
/// A subtask row's height: 24 pt, one bar control tall (BRD-004).
pub(super) const ROW_H: f32 = size::CONTROL_BAR;
/// A subtask row's side padding, which a card's checklist takes from the card's own padding.
pub(super) const ROW_PX: f32 = space::PX_6;
/// How far nested subtasks sit in: the checkbox and the gap after it, so they line up under the
/// parent row's text.
const ROW_INDENT: f32 = super::super::components::CheckboxSize::Sm.box_px() + space::PX_8;
/// A block mark's icon in a card's footer.
const MARK: f32 = 11.0;

#[cfg(test)]
mod tests {
    use crate::app::Mode;

    #[test]
    fn empty_kanban_column_shows_new_task_button_with_icon_and_creates_task() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-board-empty-btn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(
            vault.join("Board.md"),
            "---\nkanban-plugin: list\n---\n\n# Board\n\n## Todo\n\n## Done\n\n- [x] Shipped\n",
        )
        .unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_file("Board.md", None, tx);
            s.mode = Mode::Board;
        });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        assert!(!els.iter().any(|e| !e.exiting && e.text.as_deref() == Some("No tasks")), "empty column no longer shows passive No tasks text");
        let add_btn = els
            .iter()
            .find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("board-col-empty-add:")))
            .expect("empty column shows New task button");
        let btn_path = add_btn.path.clone();
        assert!(els.iter().any(|e| !e.exiting && e.path.starts_with(&btn_path) && e.role == "icon"), "New task button has mini icon");
        assert!(els.iter().any(|e| !e.exiting && e.path.starts_with(&btn_path) && e.text.as_deref() == Some("New task")), "New task button label");

        let (bx, by) = (add_btn.rect[0] + add_btn.rect[2] / 2.0, add_btn.rect[1] + add_btn.rect[3] / 2.0);
        rt.pointer_move(bx, by);
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.state.layer_is(crate::layer::Kind::Sheet), "New task opens no sheet over the board (BRD-032)");
        assert!(rt.state.board_composer_col().is_some(), "clicking New task in an empty column opens the composer there");
        assert!(
            rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(crate::board_app::COMPOSER)),
            "the composer takes the empty slot's place"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_column_topbar_inline_commit_undo_cancel_and_palette() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-board-add-col-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let initial = "---\nkanban-plugin: board\n---\n\n# Sprint\n\n## Todo\n\n- [ ] Task one\n\n## Doing\n\n- [ ] Task two\n";
        std::fs::write(vault.join("Board.md"), initial).unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_file("Board.md", None, tx);
            s.mode = Mode::Board;
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }

        let focused_key = |rt: &rune::Runtime<crate::app::App>| {
            rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
        };
        let send_key = |rt: &mut rune::Runtime<crate::app::App>, key: rune::Key| {
            rt.key(rune::KeyEvent { key, mods: rune::Mods::default() });
        };

        // 1. Top-bar `+ Column` IconButton is 24 × 24 and there is no permanent ghost column.
        let els = rt.elements();
        assert!(!els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-new-col")));
        let add_btn = els
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("board-add-column"))
            .expect("board-add-column button in top bar");
        assert_eq!((add_btn.rect[2], add_btn.rect[3]), (24.0, 24.0));

        // 2. Clicking `+ Column` mounts the inline 26 pt field in a 32 pt header and auto-focuses it.
        let (bx, by) = (add_btn.rect[0] + add_btn.rect[2] / 2.0, add_btn.rect[1] + add_btn.rect[3] / 2.0);
        rt.pointer_move(bx, by);
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(focused_key(&rt).as_deref(), Some(crate::board_app::NEW_COL_FIELD));
        let els = rt.elements();
        let head = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("board-new-col-head")).expect("new col header");
        let box_el = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("board-new-col-box")).expect("new col box");
        assert_eq!(head.rect[3], 32.0);
        assert_eq!(box_el.rect[3], 26.0);

        // 3. Esc cancels without modifying the note.
        send_key(&mut rt, rune::Key::Text("X".into()));
        send_key(&mut rt, rune::Key::Escape);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.board.new_column.is_none());
        assert_eq!(rt.state.active_text(), initial);

        // 4. Empty Enter cancels without modifying the note.
        rt.update(|s, tx| s.board_start_add_column(tx));
        rt.frame(1.0 / 60.0);
        send_key(&mut rt, rune::Key::Enter);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.board.new_column.is_none());
        assert_eq!(rt.state.active_text(), initial);

        // 5. Command palette lists "Add board column" in Board mode and running it opens the inline field.
        let cmds = crate::commands::commands(&rt.state, false);
        let add_cmd = cmds.iter().find(|c| c.label == "Add board column").expect("Add board column palette command");
        let run = add_cmd.run;
        rt.update(|s, tx| run(s, tx));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(focused_key(&rt).as_deref(), Some(crate::board_app::NEW_COL_FIELD));

        // 6. Typing "Review" + Enter writes `## Review` at the end, selects the new column, and Ctrl+Z undoes in one step.
        for ch in "Review".chars() {
            send_key(&mut rt, rune::Key::Text(ch.to_string()));
        }
        send_key(&mut rt, rune::Key::Enter);
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.board.new_column.is_none());
        let expected = format!("{initial}\n## Review\n");
        assert_eq!(rt.state.active_text(), expected);
        let (t, model) = rt.state.board_model();
        let review_id = model.columns.last().expect("Review column").key_id(&t);
        assert_eq!(rt.state.board_selected(), Some(review_id), "newly added column is selected");

        // Undo in one step restores the exact original board text.
        rt.update(|s, tx| s.board_undo(false, tx));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.active_text(), initial);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn segmented_progress_rail_header_collapse_subtasks_footer_and_folded_rail() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-board-seg-rail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();

        let small_board = concat!(
            "---\nkanban-plugin: board\n---\n\n",
            "# Sprint\n\n",
            "## Todo\n\n",
            "- [ ] Small subtasks\n",
            "  - [x] One\n",
            "  - [ ] Two\n",
            "- [ ] Big subtasks\n",
            "  - [x] S1\n",
            "  - [x] S2\n",
            "  - [x] S3\n",
            "  - [ ] S4\n",
            "  - [ ] S5\n",
            "  - [ ] S6\n",
            "  - [ ] S7\n\n",
            "## Done\n\n",
            "- [x] Shipped A\n",
            "- [x] Shipped B\n",
        );
        let mut large_board = String::from("---\nkanban-plugin: board\n---\n\n# Large\n\n## Todo\n\n");
        for i in 1..=19 {
            large_board.push_str(&format!("- [ ] Pending {i}\n"));
        }
        large_board.push_str("\n## Done\n\n");
        for i in 1..=12 {
            large_board.push_str(&format!("- [x] Done {i}\n"));
        }
        std::fs::write(vault.join("Small.md"), small_board).unwrap();
        std::fs::write(vault.join("Large.md"), &large_board).unwrap();

        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_file("Small.md", None, tx);
            s.mode = Mode::Board;
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }

        // 1. Header shows `2 of 4 done` + 96 x 2 pt segmented rail with 4 discrete segments (2 done, 2 pending).
        let els = rt.elements();
        let prog = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("board-progress")).expect("board-progress");
        let prog_path = prog.path.clone();
        assert!(els.iter().any(|e| !e.exiting && e.path.starts_with(&prog_path) && e.text.as_deref() == Some("2 of 4 done")));
        let rail = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("board-progress-rail")).expect("rail");
        assert_eq!((rail.rect[2], rail.rect[3]), (96.0, 2.0));
        assert_eq!(
            els.iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("board-progress-rail-seg:"))).count(),
            4
        );
        // No per-open-column progress rails.
        assert!(!els.iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("board-folded-rail:"))));

        // 2. Fold Done column -> a 40 pt rail in its place after Todo, counting its 2 cards.
        let (t, model) = rt.state.board_model();
        let todo_col_id = model.columns[0].key_id(&t);
        let done_col_id = model.columns[1].key_id(&t);
        let small_card_id = t.nodes[model.columns[0].cards[0].node].id;
        let big_card_id = t.nodes[model.columns[0].cards[1].node].id;
        rt.update(|s, tx| s.board_toggle_fold_column(done_col_id, tx));
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        let at = |key: String| els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str())).map(|e| e.rect);
        let rail = at(format!("board-folded-col:{done_col_id}")).expect("rail");
        let todo = at(format!("board-col-host:{todo_col_id}")).expect("todo column");
        assert_eq!(rail[2], crate::page::BOARD_RAIL_W, "a rail is 40 pt wide");
        assert!(rail[0] > todo[0] + todo[2], "the rail keeps Done's place after Todo: {rail:?} {todo:?}");
        assert!(els.iter().any(|e| !e.exiting && e.text.as_deref() == Some("2")
            && e.key.as_deref() == Some(format!("board-folded-count:{done_col_id}").as_str())));
        assert!(!els.iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("board-folded-rail:"))));

        // 3. Card Mini-Editor for <= 5 subtasks keeps dots in header and omits footer rail.
        rt.update(|s, tx| s.board_open_card(small_card_id, false, tx));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        assert!(els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-dots")));
        assert!(!els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-subtask-progress")));

        // 4. Card Mini-Editor for > 5 subtasks (3 of 7) shows compact rail in footer (Preview & Edit).
        rt.update(|s, tx| {
            s.close_layer(tx);
            s.board_open_card(big_card_id, false, tx);
        });
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        assert!(!els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-dots")));
        let fprog = els
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-subtask-progress"))
            .expect("footer subtask progress in preview");
        let fprog_path = fprog.path.clone();
        assert!(els.iter().any(|e| !e.exiting && e.path.starts_with(&fprog_path) && e.text.as_deref() == Some("3 of 7")));
        let srail = els
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-subtask-progress-rail"))
            .expect("footer subtask rail");
        assert_eq!((srail.rect[2], srail.rect[3]), (72.0, 2.0));
        assert_eq!(
            els.iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("card-sheet-subtask-progress-rail-seg:"))).count(),
            7
        );

        rt.update(|s, tx| s.sheet_enter_edit(tx));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        assert!(
            els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-subtask-progress-rail")),
            "footer subtask rail remains visible in Card Mini-Editor edit mode"
        );

        // 5. Large board (12 of 31 cards > 24): collapses gracefully to continuous 96 x 2 pt hairline.
        rt.update(|s, tx| {
            s.close_layer(tx);
            s.open_file("Large.md", None, tx);
            s.mode = Mode::Board;
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        let prog = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("board-progress")).expect("large progress");
        let prog_path = prog.path.clone();
        assert!(els.iter().any(|e| !e.exiting && e.path.starts_with(&prog_path) && e.text.as_deref() == Some("12 of 31 done")));
        assert!(!els.iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("board-progress-rail-seg:"))));
        let fill = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("board-progress-rail-fill")).expect("continuous fill");
        assert_eq!((fill.rect[2], fill.rect[3]), (37.0, 2.0));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
