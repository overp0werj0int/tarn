use super::*;
use super::column::{ROW_H, ROW_PX, card_body, held_checklist, rail_face, subtask_face};

/// Transparent in-flow spacer opening room in the target column or checklist (one row tall) and
/// reporting its laid-out rect so the visible `board-slot` overlay slides smoothly into place.
pub(super) fn slot_space_el(rc: &RenderCtx, top_level: bool) -> El {
    let h = if top_level { rc.slot_h.max(size::CONTROL_BAR) } else { ROW_H };
    let sc = rc.scope();
    el().key(rc.key("board-slot-space"))
        .w_full()
        .h(h)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc, |s| s.board_card_slot_laid_out(r, tx)))
        .inert()
}

/// Transparent in-flow spacer opening room between columns during a column drag and reporting its
/// laid-out rect so the visible `board-col-slot` overlay slides smoothly into place.
pub(super) fn col_slot_space_el(rc: &RenderCtx, w: f32, h: f32) -> El {
    let sc = rc.scope();
    el().key(rc.key("board-col-slot-space"))
        .size(w, h.max(80.0))
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc, |s| s.board_col_slot_laid_out(r, tx)))
        .inert()
}

/// The dashed accent drop slot pinned inside `board-row` with a smoothed `Live` rect so it
/// glides smoothly across rows and columns on `layout_glide_spring` (BRD-016).
pub(super) fn slot_el(rc: &RenderCtx, sr: [f32; 4]) -> El {
    super::super::components::drop_zone(rc.v.p, rc.key("board-slot"), radius::FIELD, 0.10, 0.55)
        .pin(Some(sr[0]), Some(sr[1]), None, None)
        .size(sr[2], sr[3].max(size::CONTROL_BAR))
        .live_rect(rc.v.board().card_slot_live.smooth(rc.glide_spring()))
        .transition(rc.slot_transition())
        .paint_order(6)
}

/// The dashed accent column-wide slot pinned inside `board-row` with a smoothed `Live` rect so it
/// glides smoothly between column positions on `layout_glide_spring` (BRD-021).
pub(super) fn col_slot_el(rc: &RenderCtx, sr: [f32; 4]) -> El {
    super::super::components::drop_zone(rc.v.p, rc.key("board-col-slot"), radius::FIELD, 0.10, 0.55)
        .pin(Some(sr[0]), Some(sr[1]), None, None)
        .size(sr[2], sr[3].max(80.0))
        .live_rect(rc.v.board().col_slot_live.smooth(rc.glide_spring()))
        .transition(rc.slot_transition())
        .paint_order(6)
}

/// Pins a held card or column at `pos`, applying the dim refusal wash and `"board-refusal"` cue
/// when a drop target is refused.
fn pin_held(rc: &RenderCtx, mut item: El, pos: [f32; 2], rad: f32, refused: Option<&'static str>) -> El {
    let c = &rc.cx.look.c;
    if let Some(reason) = refused {
        let wash = el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(rad)
            .fill(c.dim.alpha(0.22))
            .inert();
        item = item.child(wash);
        let cue = text(reason)
            .key(rc.key("board-refusal"))
            .font(styles::small())
            .color(styles::caption_ink(rc.v.p))
            .mt(space::PX_4);
        return col()
            .key(rc.key("board-held-wrap"))
            .pin(Some(pos[0]), Some(pos[1]), None, None)
            .paint_order(40)
            .inert()
            .mount_whole().transition(Transition::none())
            .child(item)
            .child(cue);
    }
    item.pin(Some(pos[0]), Some(pos[1]), None, None).paint_order(40).inert().mount_whole().transition(Transition::none())
}

/// The lifted copy of a card or a subtask row, padded and rounded as it sits on the board. A
/// row is lifted as a row: what was pressed is only one row tall, so `size` tells which it was,
/// even once a drop has made the subtask a card (or the card a subtask) while it settles.
fn held_face(rc: &RenderCtx, card_data: &Card, col_branch: usize, size: [f32; 2]) -> El {
    if size[1] <= ROW_H + 1.0 {
        subtask_face(rc, card_data, col_branch, false).px(ROW_PX).radius(radius::CONTROL)
    } else {
        let body = card_body(rc, card_data, col_branch, rc.expanded.contains(&rc.t.nodes[card_data.node].id), false, None);
        el().py(CARD_PY)
            .px(CARD_PX)
            .radius(radius::FIELD)
            .child(col().w_full().child(body).children(held_checklist(rc, card_data, col_branch, 0)))
    }
}

/// Overlay for the lifted/settling card or column (BRD-014, BRD-015, BRD-017, BRD-019, BRD-021, BRD-022).
pub(super) fn hold_overlay(rc: &RenderCtx, model: &board::Board, hold: &Hold) -> Option<El> {
    let c = &rc.cx.look.c;
    let t = rc.t;
    let v = rc.v;
    match *hold {
        Hold::Held { what: Held::Card(id), grab, at, size: sz, refused, lean, .. } => {
            let stack_n = hold.stack_len();
            let i = t.find(id)?;
            let card_data = model.card(i)?;
            let col_branch = model.find_card_column(i).map_or(0, |ci| t.nodes[model.columns[ci].heading].branch);
            let pos = [at[0] - grab[0], at[1] - grab[1]];
            let ox = (grab[0] / sz[0].max(1.0)).clamp(0.0, 1.0);
            let oy = (grab[1] / sz[1].max(1.0)).clamp(0.0, 1.0);
            let mut card = held_face(rc, card_data, col_branch, sz)
                .key(rc.key(&card_key(id)))
                .size(sz[0], sz[1])
                .fill(c.bg)
                .border(1.5, c.accent)
                .border_layout()
                .origin(ox, oy)
                .scale(if rc.reduced { 1.0 } else { LIFT_SCALE })
                .rotate(lean)
                .rotate_motion(if rc.reduced { Spring::NONE } else { motion::tilt_spring() })
                .role("listitem")
                .label(t.nodes[i].label.clone())
                .focus_selected(true);
            if stack_n > 1 {
                card = card.child(super::super::components::drag_stack_badge(
                    v.p,
                    rc.key("board-drag-stack-badge"),
                    stack_n,
                ));
            }
            card = Elevation::Dialog.apply(card, v.p, 1.0);
            if stack_n > 1 {
                // Fast stacked-deck backing cards fanned behind the lead card (decision 0016).
                let layers = (stack_n - 1).min(2);
                let mut deck = el().size(sz[0], sz[1]);
                for k in (1..=layers).rev() {
                    let off = (k as f32) * 5.0;
                    let back_lean = lean + (k as f32) * 0.025;
                    let back = el()
                        .key(rc.key(&format!("board-drag-stack-back:{k}")))
                        .pin(Some(off), Some(off), None, None)
                        .size(sz[0], sz[1])
                        .radius(radius::FIELD)
                        .fill(c.bg)
                        .border(1.0, c.accent.alpha(0.55))
                        .border_layout()
                        .origin(ox, oy)
                        .rotate(back_lean)
                        .rotate_motion(if rc.reduced { Spring::NONE } else { motion::tilt_spring() })
                        .opacity(if k == 1 { 0.92 } else { 0.78 });
                    deck = deck.child(Elevation::Toolbar.apply(back, v.p, 0.8));
                }
                deck = deck.child(card.pin(Some(0.0), Some(0.0), None, None));
                return Some(pin_held(rc, deck, pos, radius::FIELD, refused));
            }
            Some(pin_held(rc, card, pos, radius::FIELD, refused))
        }
        Hold::Settling { what: Held::Card(id), from, to, size: sz, grab, from_lean, start, awaiting_target, from_drag, .. } => {
            let i = t.find(id)?;
            let card_data = model.card(i)?;
            let col_branch = model.find_card_column(i).map_or(0, |ci| t.nodes[model.columns[ci].heading].branch);
            let frac = if awaiting_target {
                0.0
            } else {
                ((v.s.now.get() - start) / SETTLE_SECS).clamp(0.0, 1.0) as f32
            };
            let k = ease_out(frac);
            let pos = [from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k];
            let lean = from_lean * (1.0 - k);
            let scale = if rc.reduced || !from_drag { 1.0 } else { 1.0 + (LIFT_SCALE - 1.0) * (1.0 - k) };
            let ox = (grab[0] / sz[0].max(1.0)).clamp(0.0, 1.0);
            let oy = (grab[1] / sz[1].max(1.0)).clamp(0.0, 1.0);
            let mut card = held_face(rc, card_data, col_branch, sz)
                .key(rc.key(&card_key(id)))
                .pin(Some(pos[0]), Some(pos[1]), None, None)
                .size(sz[0], sz[1])
                .fill(c.bg)
                .border(1.0, super::super::components::card_hairline_border(v.p))
                .border_layout()
                .origin(ox, oy)
                .scale(scale)
                .rotate(lean)
                .rotate_motion(Spring::NONE)
                .role("listitem")
                .label(t.nodes[i].label.clone())
                .focus_selected(rc.sel == Some(id))
                .paint_order(40)
                .inert();
            card = if from_drag {
                Elevation::Dialog.apply(card, v.p, 1.0 - k)
            } else {
                Elevation::Toolbar.apply(card, v.p, 1.0 - k)
            };
            // The card itself, on its way to its place: shown whole from the first frame, over the
            // seat that waits for it. A fade would dim it against its own old copy.
            Some(card.mount_whole().transition(Transition::none()))
        }
        Hold::Held { what: Held::Column(id), grab, at, size: sz, refused, lean, .. } => {
            let h = t.find(id)?;
            let ci = model.find_column(h)?;
            let col_data = &model.columns[ci];
            let bw = 1.5;
            let pos = [at[0] - grab[0] - bw, at[1] - grab[1] - bw];
            let ox = ((grab[0] + bw) / (sz[0] + 2.0 * bw).max(1.0)).clamp(0.0, 1.0);
            let oy = ((grab[1] + bw) / (sz[1] + 2.0 * bw).max(1.0)).clamp(0.0, 1.0);
            let mut lifted = lifted_column_el(rc, ci, model.columns.len(), col_data, sz, true)
                .origin(ox, oy)
                .rotate(lean)
                .rotate_motion(if rc.reduced { Spring::NONE } else { motion::tilt_spring() });
            lifted = Elevation::Dialog.apply(lifted, v.p, 1.0);
            Some(pin_held(rc, lifted, pos, radius::FIELD, refused))
        }
        Hold::Settling { what: Held::Column(id), from, to, size: sz, grab, from_lean, start, .. } => {
            let h = t.find(id)?;
            let ci = model.find_column(h)?;
            let col_data = &model.columns[ci];
            let bw = 0.0;
            let frac = ((v.s.now.get() - start) / SETTLE_SECS).clamp(0.0, 1.0) as f32;
            let k = ease_out(frac);
            let pos = [from[0] + (to[0] - from[0]) * k - bw, from[1] + (to[1] - from[1]) * k - bw];
            let lean = from_lean * (1.0 - k);
            let ox = ((grab[0] + bw) / (sz[0] + 2.0 * bw).max(1.0)).clamp(0.0, 1.0);
            let oy = ((grab[1] + bw) / (sz[1] + 2.0 * bw).max(1.0)).clamp(0.0, 1.0);
            let mut lifted = lifted_column_el(rc, ci, model.columns.len(), col_data, sz, false)
                .pin(Some(pos[0]), Some(pos[1]), None, None)
                .origin(ox, oy)
                .rotate(lean)
                .rotate_motion(Spring::NONE)
                .paint_order(40)
                .inert();
            lifted = Elevation::Dialog.apply(lifted, v.p, 1.0 - k);
            Some(lifted.mount_whole().transition(Transition::none()))
        }
        _ => None,
    }
}

/// Visual representation of a lifted or settling column in the drag overlay (A1 Hairline,
/// BRD-021): a folded column lifts as its borderless rail on `c.bg`, and an open column lifts
/// with its status-glyph header and hairline cards directly on `c.bg`.
fn lifted_column_el(
    rc: &RenderCtx,
    ci: usize,
    col_count: usize,
    col_data: &Column,
    sz: [f32; 2],
    accent_border: bool,
) -> El {
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let t = rc.t;
    let n = &t.nodes[col_data.heading];
    let id = n.id;
    let bw = if accent_border { 1.5 } else { 0.0 };
    if rc.v.s.board_is_col_folded_of(rc.v.view, id) {
        let mut frame = el()
            .key(rc.key(&col_key(id)))
            .size(sz[0] + 2.0 * bw, sz[1] + 2.0 * bw)
            .radius(radius::CONTROL)
            .fill(c.bg)
            .role("region")
            .label(n.label.clone())
            .focus_selected(true)
            .child(rail_face(rc, ci, col_count, col_data));
        if accent_border {
            frame = frame.border(bw, c.accent).border_layout();
        }
        return frame;
    }
    let col_branch = n.branch;
    let is_done_col = rc.done_col_heading == Some(id);
    let stage_frac = board::column_stage_fraction(ci, col_count, is_done_col);
    let status_col = super::super::components::column_progress_color(c, &n.label, is_done_col, c.bg);
    let title_sz = page::r(b * 0.94);
    let st = styles::ui(title_sz, styles::weight::SEMIBOLD, page::line(title_sz, 1.35));
    let bar = el().center().child(super::super::components::progress_circle(
        stage_frac,
        status_col,
        super::super::components::ProgressCircleSize::Md,
    ));
    let rich = ui_map::label(rc.cx, n, st, c.strong);
    let title = rich.el(st, c.strong, None).truncate().shrink().min_w(0.0);
    let header = row()
        .w_full()
        .h(crate::page::BOARD_HEAD_H)
        .px(CARD_PX)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::CONTROL)
        .child(bar)
        .child(title);

    let mut stack = col().w_full().gap(CARD_GAP).pt(space::PX_8);
    for card_data in &col_data.cards {
        if !card_data.matches_filters(t, rc.filters) {
            continue;
        }
        let body = card_body(rc, card_data, col_branch, false, false, None);
        let card = el()
            .w_full()
            .py(CARD_PY)
            .px(CARD_PX)
            .radius(radius::FIELD)
            .fill(c.bg)
            .border(1.0, super::super::components::card_hairline_border(rc.v.p))
            .border_layout()
            .child(body);
        stack = stack.child(card);
    }

    let scroll_y = rc.v.board().col_scroll.borrow().get(&id).copied().unwrap_or(0.0);
    let mut frame = col()
        .key(rc.key(&col_key(id)))
        .size(sz[0] + 2.0 * bw, sz[1] + 2.0 * bw)
        .radius(radius::FIELD)
        .fill(c.bg)
        .clip_soft(0.0)
        .role("region")
        .label(n.label.clone())
        .focus_selected(true)
        .child(header)
        .child(el().w_full().grow(1.0).min_h(0.0).clip_soft(0.0).child(stack.pin(Some(0.0), Some(-scroll_y), Some(0.0), None)));

    if accent_border {
        frame = frame.border(bw, c.accent).border_layout();
    }
    frame
}

