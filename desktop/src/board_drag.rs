//! Board mode drag state machine and tilt physics (`docs/reader-writer/behavior/board.md`,
//! BRD-014 to BRD-023).
//!
//! One state machine (`Hold`) owns the lifecycle of pressing, lifting, carrying with tilt, and
//! settling a card (or a subtask row) or a column. The tilt rule is a pure function so tests
//! and probes read the exact angle in radians.

use std::time::Duration;

use rune::{Drag, Phase, Tx};

use crate::app::{App, Mode};
use crate::board::{self, Board, Slot, SlotParent};
use crate::board_app::card_key;
use crate::map::{self, NodeId};

/// Pointer travel in points before a press lifts a card or column (BRD-014, BRD-021).
pub const THRESHOLD: f32 = 6.0;
/// Base tilt angle on lift and at rest, in degrees (BRD-015).
pub const BASE_DEG: f32 = 3.0;
/// Maximum tilt angle at full sideways speed, in degrees (BRD-015).
pub const MAX_DEG: f32 = 6.0;
/// Horizontal pointer speed in px/s at which tilt reaches `MAX_DEG` (BRD-015).
pub const MAX_SPEED: f32 = 1200.0;
/// Horizontal travel under this many points between frames keeps the last sign (BRD-015).
pub const SIGN_EPS: f32 = 4.0;
/// Settle glide duration in seconds (180 ms, BRD-019, from `ui::tokens::motion`).
pub const SETTLE_SECS: f64 = crate::motion::LAYOUT_GLIDE_SPRING_SECS as f64;
/// Edge auto-scroll band width in points (BRD-018).
pub const EDGE: f32 = 36.0;
/// Maximum edge auto-scroll speed in points per second (BRD-018).
pub const EDGE_SPEED: f32 = 480.0;

/// What a board hold carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Card(NodeId),
    Column(NodeId),
}

impl Held {
    pub fn is_column(self) -> bool {
        matches!(self, Held::Column(_))
    }
}

/// The single state machine for dragging a card or column on the board.
#[derive(Clone, Debug, Default)]
pub enum Hold {
    #[default]
    None,
    /// Pointer is down on a card or column header, not yet past `THRESHOLD`.
    Pressed {
        what: Held,
        /// Note identity and text revision when the press began (A2, A3).
        origin: crate::app::TextKey,
        start: [f32; 2],
        grab: [f32; 2],
        size: [f32; 2],
        /// Original card/column top-left in board-viewport coordinates, for cancel settle.
        origin_pos: [f32; 2],
    },
    /// Lifted and following the pointer with a tilt and live drop slot.
    Held {
        what: Held,
        /// All selected card or column IDs carried together when dragging a multi-selection
        /// (empty or 1 element for a single-item drag, decision 0016).
        stack: Vec<NodeId>,
        /// Note identity and text revision when the hold began (A2, A3).
        origin: crate::app::TextKey,
        /// Offset from the held card/column's top-left corner to the pressed point.
        grab: [f32; 2],
        /// Pointer position in board-viewport coordinates.
        at: [f32; 2],
        /// Held element's laid-out `[w, h]`.
        size: [f32; 2],
        /// Original top-left before lift, in board-viewport coordinates.
        origin_pos: [f32; 2],
        /// Target slot for a card drag.
        slot: Option<Slot>,
        /// Target swimlane tag (`Some(Some("ui"))` / `Some(None)` for Untagged) when dragging in
        /// swimlane mode, or `None` outside swimlanes.
        target_lane: Option<Option<String>>,
        /// Target column index among remaining heading columns for a column drag.
        col_slot: Option<usize>,
        /// Refusal reason when the hovered target allows no slot.
        refused: Option<&'static str>,
        /// Signed tilt in radians (clockwise positive).
        lean: f32,
        /// Last non-zero horizontal travel sign (`+1.0` clockwise, `-1.0` counter-clockwise).
        sign: f32,
        /// Horizontal anchor where `sign` was last confirmed; reversal flips once travel passes `SIGN_EPS` (B1).
        sign_x: f32,
        /// Pointer `x` at the previous `poll_board` tick, for poll-interval velocity (B2).
        poll_x: f32,
        /// Smoothed horizontal pointer velocity in px/s (B2).
        vx: f32,
        /// Clock time of the previous `poll_board` tick.
        tick: f64,
        /// Deferred re-aim after an edge auto-scroll step, applied on the next frame's fresh layout (C6).
        reaim: bool,
        /// Previous pointer position in radial reference coordinates.
        radial_prev: [f32; 2],
        /// Smoothed radial pointer velocity in `ref_units / ms`.
        radial_v: [f32; 2],
        /// Frame-clock timestamp (seconds) of the last radial pointer move.
        radial_t: f64,
        radial_cell: Option<(usize, usize)>,
    },
    /// Gliding from release position to target slot while turning upright over `SETTLE_SECS`.
    Settling {
        what: Held,
        /// Note identity and text revision this settle belongs to (A2).
        origin: crate::app::TextKey,
        from: [f32; 2],
        to: [f32; 2],
        size: [f32; 2],
        grab: [f32; 2],
        from_lean: f32,
        start: f64,
        /// True while waiting one layout pass for a keyboard-moved card's target rect in its new column.
        awaiting_target: bool,
        /// True when settling after a pointer drag; false for keyboard cross-column glides.
        from_drag: bool,
    },
}

struct SettleSpec {
    what: Held,
    from: [f32; 2],
    to: [f32; 2],
    size: [f32; 2],
    grab: [f32; 2],
    from_lean: f32,
}

impl Hold {
    pub fn active(&self) -> bool {
        matches!(self, Hold::Held { .. })
    }

    pub fn held_card(&self) -> Option<NodeId> {
        match self {
            Hold::Held { what: Held::Card(id), .. } => Some(*id),
            _ => None,
        }
    }

    /// True when `cid` is a non-lead card carried in a multi-card drag stack (so its column hides
    /// it while lifted without replacing the lead card's drag capture host).
    pub fn stacked_card(&self, cid: NodeId) -> bool {
        match self {
            Hold::Held { what: Held::Card(lead), stack, .. } => *lead != cid && stack.contains(&cid),
            _ => false,
        }
    }

    /// True when `cid` is a non-lead column carried in a multi-column drag stack.
    pub fn stacked_column(&self, cid: NodeId) -> bool {
        match self {
            Hold::Held { what: Held::Column(lead), stack, .. } => *lead != cid && stack.contains(&cid),
            _ => false,
        }
    }

    /// Number of items carried in the active hold (`>= 1` while held, `0` otherwise).
    pub fn stack_len(&self) -> usize {
        match self {
            Hold::Held { stack, .. } => stack.len().max(1),
            _ => 0,
        }
    }

    pub fn settling_card(&self) -> Option<NodeId> {
        match self {
            Hold::Settling { what: Held::Card(id), .. } => Some(*id),
            _ => None,
        }
    }

    pub fn held_column(&self) -> Option<NodeId> {
        match self {
            Hold::Held { what: Held::Column(id), .. } => Some(*id),
            _ => None,
        }
    }

    pub fn settling_column(&self) -> Option<NodeId> {
        match self {
            Hold::Settling { what: Held::Column(id), .. } => Some(*id),
            _ => None,
        }
    }

    pub fn slot(&self) -> Option<Slot> {
        match self {
            Hold::Held { slot, .. } => *slot,
            _ => None,
        }
    }

    pub fn target_lane(&self) -> Option<&Option<String>> {
        match self {
            Hold::Held { target_lane, .. } => target_lane.as_ref(),
            _ => None,
        }
    }

    pub fn col_slot(&self) -> Option<usize> {
        match self {
            Hold::Held { col_slot, .. } => *col_slot,
            _ => None,
        }
    }

    pub fn radial_cell(&self) -> Option<(usize, usize)> {
        match self {
            Hold::Held { radial_cell, .. } => *radial_cell,
            _ => None,
        }
    }

    /// Key and current tilt (in radians) of the held or settling board element, for headless probes (B3).
    pub fn tilt(&self, now: f64) -> Option<(String, f32)> {
        match *self {
            Hold::Held { what: Held::Card(id), lean, .. } => Some((card_key(id), lean)),
            Hold::Held { what: Held::Column(id), lean, .. } => Some((format!("board-col:{id}"), lean)),
            Hold::Settling { what: Held::Card(id), from_lean, start, .. } => {
                let k = ease_out(((now - start) / SETTLE_SECS).clamp(0.0, 1.0) as f32);
                Some((card_key(id), from_lean * (1.0 - k)))
            }
            Hold::Settling { what: Held::Column(id), from_lean, start, .. } => {
                let k = ease_out(((now - start) / SETTLE_SECS).clamp(0.0, 1.0) as f32);
                Some((format!("board-col:{id}"), from_lean * (1.0 - k)))
            }
            _ => None,
        }
    }
}

/// Updates the horizontal lean sign with `SIGN_EPS` hysteresis: moving further in `sign`'s
/// direction advances the anchor `sign_x`, while reversing accumulates travel until
/// `|x - sign_x| >= SIGN_EPS`, then flips and anchors at `x` (BRD-015, B1).
pub fn advance_sign(sign: f32, sign_x: f32, x: f32) -> (f32, f32) {
    let sign = if sign == 0.0 { 1.0 } else { sign };
    if (sign > 0.0 && x > sign_x) || (sign < 0.0 && x < sign_x) {
        return (sign, x);
    }
    let travel = x - sign_x;
    if travel.abs() >= SIGN_EPS { (travel.signum(), x) } else { (sign, sign_x) }
}

/// Pure tilt rule (BRD-015, BRD-021, BRD-022):
/// Given the previous sign (`+1.0` or `-1.0`), frame horizontal displacement `dx` in px,
/// horizontal speed `vx` in px/s, `reduced` motion flag, and `half` (true for columns, BRD-021),
/// returns `(signed_radians, next_sign)`.
pub fn tilt_radians(last_sign: f32, dx: f32, vx: f32, reduced: bool, half: bool) -> (f32, f32) {
    let scale = if half { 0.5 } else { 1.0 };
    if reduced {
        return ((BASE_DEG * scale).to_radians(), 1.0);
    }
    let sign = if dx.abs() >= SIGN_EPS {
        dx.signum()
    } else if last_sign == 0.0 {
        1.0
    } else {
        last_sign
    };
    let frac = (vx.abs() / MAX_SPEED).clamp(0.0, 1.0);
    let deg = (BASE_DEG + (MAX_DEG - BASE_DEG) * frac) * scale;
    (sign * deg.to_radians(), sign)
}

/// Ease-out cubic curve for settle glide (0..=1 -> 0..=1).
pub fn ease_out(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

impl App {
    /// Pointer position relative to `board-canvas`'s top-left corner in unscaled board-local
    /// coordinates. When mounted inside a Canvas card (`ViewId::Card`), converts window coordinates
    /// through the live canvas camera (`canvas_win_to_world`) so card and column drags stay exact
    /// under any canvas pan or zoom.
    pub(crate) fn board_point(&self, d: &Drag) -> [f32; 2] {
        let [wx, wy] = d.window_point();
        let v = self.board.layout.borrow().view;
        if let crate::note_view::ViewId::Card(ref cid) = self.active_view
            && let Some(doc) = &self.canvas.doc
            && let Some(node) = doc.nodes.iter().find(|n| n.id == *cid)
        {
            let world = self.canvas_win_to_world([wx, wy]);
            let body_off = self
                .canvas
                .card_body_origins
                .borrow()
                .get(cid)
                .map(|b| [v[0] - b[0], v[1] - b[1]])
                .unwrap_or([0.0, 0.0]);
            return [
                world[0] - (node.x as f32 + body_off[0]),
                world[1] - (node.y as f32 + 28.0 + body_off[1]),
            ];
        }
        [wx - v[0], wy - v[1]]
    }

    /// True when the active hold's page context has changed (note, text revision, vault, lock
    /// state, mode, screen, or an open layer) and the hold must end with nothing written (A2, A3).
    pub(crate) fn board_hold_stale(&self) -> bool {
        match &self.board.hold {
            Hold::None => false,
            Hold::Pressed { origin, .. } | Hold::Held { origin, .. } => {
                !self.board_editable() || !self.layers.is_empty() || !origin.matches(self.active_text_key())
            }
            Hold::Settling { origin, .. } => {
                !self.board_editable() || !origin.matches(self.active_text_key())
            }
        }
    }

    /// Drag handler on a board card or subtask row (BRD-014 to BRD-020, BRD-022, BRD-023).
    pub fn board_card_drag(&mut self, id: NodeId, d: &Drag, tx: &mut Tx) {
        let pt = self.board_point(d);
        let now = self.now.get();
        match d.phase {
            Phase::Down => {
                if !self.board_editable() || !self.layers.is_empty() {
                    return;
                }
                let origin = self.active_text_key().to_owned();
                let mut layout = self.board.layout.borrow_mut();
                layout.card_slot = None;
                layout.card_slot_rel = None;
                layout.col_slot = None;
                layout.col_slot_rel = None;
                let view = layout.view;
                let rect = layout.cards.get(&id).copied().unwrap_or([view[0] + pt[0], view[1] + pt[1], 264.0, 40.0]);
                let local = [rect[0] - view[0], rect[1] - view[1]];
                let grab = [(pt[0] - local[0]).clamp(0.0, rect[2]), (pt[1] - local[1]).clamp(0.0, rect[3])];
                let size = [rect[2], rect[3]];
                drop(layout);
                self.board.hold = Hold::Pressed { what: Held::Card(id), origin, start: pt, grab, size, origin_pos: local };
                tx.live_only();
            }
            Phase::Move => {
                if self.board_hold_stale() {
                    self.board_cancel_hold();
                    return;
                }
                let reduced = crate::motion::reduced();
                let is_radial = self.board_layout().is_radial();
                let radial_win_pt = if is_radial {
                    let l = self.board.layout.borrow();
                    Some(crate::board_radial::view_to_ref(
                        [l.view[0] + pt[0], l.view[1] + pt[1]],
                        l.radial_origin,
                        l.radial_scale,
                    ))
                } else {
                    None
                };
                match &mut self.board.hold {
                    Hold::Pressed { what: Held::Card(cid), origin, start, grab, size, origin_pos } if *cid == id => {
                        if (pt[0] - start[0]).hypot(pt[1] - start[1]) <= THRESHOLD {
                            tx.live_only();
                            return;
                        }
                        let (origin, grab, size, origin_pos) = (origin.clone(), *grab, *size, *origin_pos);
                        let seed_rel = {
                            let mut l = self.board.layout.borrow_mut();
                            let r = [l.view[0] + origin_pos[0], l.view[1] + origin_pos[1], size[0], size[1]];
                            let rel = [r[0] - l.row_origin[0], r[1] - l.row_origin[1], r[2], r[3]];
                            l.card_slot = Some(r);
                            l.card_slot_rel = Some(rel);
                            rel
                        };
                        self.board.card_slot_live.set(seed_rel);
                        let stack: Vec<NodeId> = {
                            let (t, model) = self.board_model();
                            if self.board.multi_sel.contains(&id) {
                                let sel_cards = self.board_selected_cards(&t, &model);
                                let ids: Vec<NodeId> = sel_cards.into_iter().map(|i| t.nodes[i].id).collect();
                                if ids.contains(&id) { ids } else { vec![id] }
                            } else {
                                self.board_clear_multi();
                                vec![id]
                            }
                        };
                        let radial_kind = crate::board_radial::RadialKind::from_layout(self.board_layout());
                        let (lean, sign, radial_prev) = if let Some(kind) = radial_kind {
                            let l = self.board.layout.borrow();
                            let win_pt = [l.view[0] + pt[0], l.view[1] + pt[1]];
                            let rp = crate::board_radial::view_to_ref(win_pt, l.radial_origin, l.radial_scale);
                            let angle = match kind {
                                crate::board_radial::RadialKind::Dither => (-3.0_f32).to_radians(),
                                crate::board_radial::RadialKind::Amoeba => 4.0_f32.to_radians(),
                            };
                            (angle, if angle >= 0.0 { 1.0 } else { -1.0 }, rp)
                        } else {
                            (BASE_DEG.to_radians(), 1.0, [0.0, 0.0])
                        };
                        self.board_clear_hover();
                        self.board.hovered_radial_card = None;
                        self.board.hold = Hold::Held {
                            what: Held::Card(id),
                            stack,
                            origin,
                            grab,
                            at: pt,
                            size,
                            origin_pos,
                            slot: None,
                            target_lane: None,
                            col_slot: None,
                            refused: None,
                            lean,
                            sign,
                            sign_x: pt[0],
                            poll_x: pt[0],
                            vx: 0.0,
                            tick: now,
                            reaim: false,
                            radial_prev,
                            radial_v: [0.0, 0.0],
                            radial_t: now,
                            radial_cell: None,
                        };
                        if let Some(v) = self.map_view_mut() {
                            v.selected = id;
                        }
                        self.board_aim_card();
                        tx.wake_after(Duration::from_millis(16));
                    }
                    Hold::Held { what: Held::Card(cid), at, lean, sign, sign_x, vx, radial_prev, radial_v, radial_t, .. } if *cid == id => {
                        if let Some(rp) = radial_win_pt {
                            let dt_ms = ((now - *radial_t) * 1000.0).max(1.0) as f32;
                            radial_v[0] = 0.6 * radial_v[0] + 0.4 * (rp[0] - radial_prev[0]) / dt_ms;
                            radial_v[1] = 0.6 * radial_v[1] + 0.4 * (rp[1] - radial_prev[1]) / dt_ms;
                            *radial_prev = rp;
                            *radial_t = now;
                        } else if !reduced {
                            let (new_sign, new_sign_x) = advance_sign(*sign, *sign_x, pt[0]);
                            if new_sign != *sign {
                                *sign = new_sign;
                                *lean = tilt_radians(new_sign, 0.0, *vx, false, false).0;
                            }
                            *sign_x = new_sign_x;
                        }
                        *at = pt;
                        self.board_aim_card();
                        tx.wake_after(Duration::from_millis(16));
                    }
                    _ => {}
                }
            }
            Phase::Up => {
                match &self.board.hold {
                    Hold::Pressed { what: Held::Card(cid), .. } if *cid == id => {
                        self.board.hold = Hold::None;
                        return;
                    }
                    Hold::Held { what: Held::Card(cid), .. } if *cid == id => {}
                    _ => return,
                }
                let Hold::Held { what: Held::Card(cid), stack, origin, grab, at, size, origin_pos, mut slot, mut target_lane, mut refused, lean, radial_v, radial_t, .. } = std::mem::take(&mut self.board.hold) else {
                    return;
                };
                if !self.board_editable() || !self.layers.is_empty() || !origin.matches(self.active_text_key()) {
                    return;
                }
                let release_pt = if d.cancelled() { at } else { pt };
                let from = [release_pt[0] - grab[0], release_pt[1] - grab[1]];
                if d.cancelled() {
                    self.start_settle(SettleSpec { what: Held::Card(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                    return;
                }
                let t = self.map_tree();
                let Some(held_idx) = t.find(cid) else { return };
                // Dragging a card out past the Board canvas card's bounds lifts it onto the canvas
                // as a live lifted note block card.
                if let crate::note_view::ViewId::Card(card_id) = self.active_view.clone() {
                    let v = self.board.layout.borrow().view;
                    let outside = v[2] > 0.0
                        && v[3] > 0.0
                        && (release_pt[0] < -16.0
                            || release_pt[0] > v[2] + 16.0
                            || release_pt[1] < -44.0
                            || release_pt[1] > v[3] + 16.0);
                    if outside {
                        let lines: Vec<usize> = if stack.len() > 1 {
                            stack
                                .iter()
                                .filter_map(|&sid| t.find(sid))
                                .map(|idx| t.nodes[idx].own.start)
                                .collect()
                        } else {
                            vec![t.nodes[held_idx].own.start]
                        };
                        let drop_world = self.canvas_win_to_world(d.window_point());
                        let _ = self.canvas_lift_lines_at(&card_id, &lines, Some(drop_world), tx);
                        return;
                    }
                }
                let model = board::build(&t);
                let is_radial = self.board_layout().is_radial();
                if let Some(kind) = crate::board_radial::RadialKind::from_layout(self.board_layout())
                    && !model.columns.is_empty()
                {
                    let (view, r_origin, r_scale, sectors) = {
                        let l = self.board.layout.borrow();
                        (l.view, l.radial_origin, l.radial_scale, l.radial_sectors.clone())
                    };
                    let spec = crate::board_radial::RadialSpec::new(kind, model.columns.len(), sectors.len().max(1));
                    let win_pt = [view[0] + release_pt[0], view[1] + release_pt[1]];
                    let rp = crate::board_radial::view_to_ref(win_pt, r_origin, r_scale);
                    let idle_ms = ((now - radial_t) * 1000.0).max(0.0);
                    let (ring, sector) = spec.throw_target(rp[0], rp[1], radial_v[0], radial_v[1], idle_ms);
                    let resolved = resolve_radial_cell(&model, &t, held_idx, ring, sector, &sectors);
                    slot = resolved.0;
                    refused = resolved.1;
                    target_lane = resolved.2;
                }
                if let Some(slot) = slot {
                    let dropped_into_folded = !is_radial
                        && matches!(slot.parent, SlotParent::Column(ci) if model.columns.get(ci).is_some_and(|c| self.board_is_col_folded(c.key_id(&t))));
                    let target_to = self.slot_local_pos(&model, &t, held_idx, slot).unwrap_or(origin_pos);
                    let mut final_id = cid;
                    let mut radial_mutated = false;
                    if stack.len() > 1 {
                        let stack_indices: Vec<usize> = stack.iter().filter_map(|&sid| t.find(sid)).collect();
                        if stack_indices.len() > 1 {
                            match board::move_cards_to_slot_in_lane(self.active_text(), &t, &model, &stack_indices, slot, target_lane.as_ref()) {
                                Ok(splice) => {
                                    self.board_apply(&t, &splice, tx);
                                    if dropped_into_folded {
                                        let mut l = self.board.layout.borrow_mut();
                                        for &sid in &stack {
                                            l.cards.remove(&sid);
                                            l.card_scroll.remove(&sid);
                                        }
                                        l.card_slot = None;
                                        l.card_slot_rel = None;
                                        drop(l);
                                        self.board.hold = Hold::None;
                                        self.board_clear_multi();
                                        self.board_ensure_selection();
                                        return;
                                    }
                                    if let Some(sel) = self.board_selected() {
                                        final_id = sel;
                                    }
                                    if is_radial {
                                        let mut l = self.board.layout.borrow_mut();
                                        for &sid in &stack {
                                            l.cards.remove(&sid);
                                            l.card_scroll.remove(&sid);
                                        }
                                        l.cards.remove(&final_id);
                                        l.card_scroll.remove(&final_id);
                                        drop(l);
                                        self.start_settle_awaiting(
                                            SettleSpec { what: Held::Card(final_id), from, to: origin_pos, size, grab, from_lean: lean },
                                            tx,
                                        );
                                    } else {
                                        self.start_settle(SettleSpec { what: Held::Card(final_id), from, to: target_to, size, grab, from_lean: lean }, tx);
                                    }
                                    return;
                                }
                                Err(Some(why)) => {
                                    self.toast(why, tx);
                                    self.start_settle(SettleSpec { what: Held::Card(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                                    return;
                                }
                                Err(None) => {
                                    self.start_settle(SettleSpec { what: Held::Card(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                                    return;
                                }
                            }
                        }
                    }
                    let old_primary_tag = model.card(held_idx).and_then(|c| c.primary_tag(&t));
                    let lane_changed = target_lane.as_ref().is_some_and(|want| match (old_primary_tag.as_deref(), want.as_deref()) {
                        (Some(a), Some(b)) => !a.eq_ignore_ascii_case(b),
                        (None, None) => false,
                        _ => true,
                    });
                    if !board::is_same_slot(&model, held_idx, slot)
                        && let Ok(add) = board::slot_add(&model, &t, held_idx, slot)
                    {
                        match map::move_to(self.active_text(), &t, held_idx, add) {
                            Ok(mut splice) => {
                                if lane_changed
                                    && let Some(ref want_tag) = target_lane
                                    && let Some(focus_line) = splice.focus
                                    && let Some(rel_idx) = focus_line.checked_sub(splice.lines.start)
                                    && let Some(moved_line) = splice.with.get_mut(rel_idx)
                                {
                                    *moved_line = board::retag_line(moved_line, old_primary_tag.as_deref(), want_tag.as_deref());
                                }
                                self.board_apply(&t, &splice, tx);
                                radial_mutated = is_radial;
                                if dropped_into_folded {
                                    {
                                        let mut l = self.board.layout.borrow_mut();
                                        l.cards.remove(&cid);
                                        l.card_scroll.remove(&cid);
                                        l.card_slot = None;
                                        l.card_slot_rel = None;
                                    }
                                    self.board.hold = Hold::None;
                                    self.board_ensure_selection();
                                    return;
                                }
                                if let Some(sel) = self.board_selected() {
                                    final_id = sel;
                                    {
                                        let mut l = self.board.layout.borrow_mut();
                                        l.cards.remove(&cid);
                                        l.card_scroll.remove(&cid);
                                        l.cards.remove(&sel);
                                        l.card_scroll.remove(&sel);
                                    }
                                    self.board.pending_reveal = Some(sel);
                                }
                            }
                            Err(Some(why)) => {
                                self.toast(why, tx);
                                self.start_settle(SettleSpec { what: Held::Card(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                                return;
                            }
                            Err(None) => {}
                        }
                    } else if lane_changed
                        && let Some(ref want_tag) = target_lane
                    {
                        let line_idx = t.nodes[held_idx].own.start;
                        if let Some(orig_line) = self.active_text().lines().nth(line_idx) {
                            let next_line = board::retag_line(orig_line, old_primary_tag.as_deref(), want_tag.as_deref());
                            if next_line != orig_line {
                                let splice = map::Splice {
                                    lines: line_idx..line_idx + 1,
                                    with: vec![next_line],
                                    focus: Some(line_idx),
                                    moved: None,
                                };
                                self.board_apply(&t, &splice, tx);
                                radial_mutated = is_radial;
                                if let Some(sel) = self.board_selected() {
                                    final_id = sel;
                                    let mut l = self.board.layout.borrow_mut();
                                    l.cards.remove(&cid);
                                    l.card_scroll.remove(&cid);
                                    l.cards.remove(&sel);
                                    l.card_scroll.remove(&sel);
                                    self.board.pending_reveal = Some(sel);
                                }
                            }
                        }
                    }
                    if radial_mutated {
                        self.start_settle_awaiting(
                            SettleSpec { what: Held::Card(final_id), from, to: origin_pos, size, grab, from_lean: lean },
                            tx,
                        );
                    } else {
                        self.start_settle(SettleSpec { what: Held::Card(final_id), from, to: target_to, size, grab, from_lean: lean }, tx);
                    }
                } else {
                    if let Some(reason) = refused {
                        self.toast(reason, tx);
                    }
                    self.start_settle(SettleSpec { what: Held::Card(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                }
            }
        }
    }

    fn start_settle(&mut self, spec: SettleSpec, tx: &mut Tx) {
        self.start_settle_inner(spec, false, tx);
    }

    fn start_settle_awaiting(&mut self, spec: SettleSpec, tx: &mut Tx) {
        self.start_settle_inner(spec, true, tx);
    }

    fn start_settle_inner(&mut self, spec: SettleSpec, awaiting_target: bool, tx: &mut Tx) {
        {
            let mut l = self.board.layout.borrow_mut();
            l.card_slot = None;
            l.card_slot_rel = None;
            l.col_slot = None;
            l.col_slot_rel = None;
        }
        if crate::motion::reduced() {
            self.board.hold = Hold::None;
            if self.board.pending_reveal.is_some() {
                tx.wake_after(Duration::ZERO);
            }
            return;
        }
        let origin = self.active_text_key().to_owned();
        let SettleSpec { what, from, to, size, grab, from_lean } = spec;
        self.board.hold = Hold::Settling {
            what,
            origin,
            from,
            to,
            size,
            grab,
            from_lean,
            start: self.now.get(),
            awaiting_target,
            from_drag: true,
        };
        tx.wake_after(Duration::from_millis(16));
    }

    /// Starts a smooth cross-column slide for a keyboard-moved card (or `Move to <Column>`),
    /// waiting one layout frame for the destination slot's real rect and column scroll.
    pub(crate) fn start_key_slide(&mut self, id: NodeId, from: [f32; 2], size: [f32; 2], tx: &mut Tx) {
        {
            let mut l = self.board.layout.borrow_mut();
            l.card_slot = None;
            l.card_slot_rel = None;
            l.col_slot = None;
            l.col_slot_rel = None;
        }
        let origin = self.active_text_key().to_owned();
        self.board.hold = Hold::Settling {
            what: Held::Card(id),
            origin,
            from,
            to: from,
            size,
            grab: [size[0] * 0.5, size[1] * 0.5],
            from_lean: 0.0,
            start: self.now.get(),
            awaiting_target: true,
            from_drag: false,
        };
        tx.wake_after(Duration::ZERO);
    }

    /// Cancels any active hold on Esc, settling back with nothing written (BRD-019).
    pub fn board_escape_hold(&mut self, tx: &mut Tx) -> bool {
        let hold = std::mem::take(&mut self.board.hold);
        match hold {
            Hold::Held { what, grab, at, size, origin_pos, lean, .. } => {
                let from = [at[0] - grab[0], at[1] - grab[1]];
                self.start_settle(SettleSpec { what, from, to: origin_pos, size, grab, from_lean: lean }, tx);
                true
            }
            Hold::Pressed { .. } => true,
            other => {
                self.board.hold = other;
                false
            }
        }
    }

    /// Updates `slot` and `refused` for the currently held card (supports both top-level columns
    /// and expanded parent cards' subtask lists).
    pub(crate) fn board_aim_card(&mut self) {
        let &Hold::Held { what: Held::Card(id), grab, at, size, .. } = &self.board.hold else { return };
        let t = self.map_tree();
        let Some(held_idx) = t.find(id) else { return };
        let model = board::build(&t);
        if model.columns.is_empty() {
            return;
        }
        let expanded = self.board_expanded();
        let folded = self.board_folded_cols();
        let layout = self.board.layout.borrow();
        let view = layout.view;
        let px = view[0] + at[0];
        let py = view[1] + at[1];
        let mid_y = view[1] + (at[1] - grab[1]) + size[1] * 0.5;

        if let Some(kind) = crate::board_radial::RadialKind::from_layout(self.board_layout()) {
            let r_origin = layout.radial_origin;
            let r_scale = layout.radial_scale;
            let sectors = layout.radial_sectors.clone();
            drop(layout);
            let spec = crate::board_radial::RadialSpec::new(kind, model.columns.len(), sectors.len().max(1));
            let rp = crate::board_radial::view_to_ref([px, py], r_origin, r_scale);
            let (ring, sector) = spec.cell_at(rp[0], rp[1]);
            let ring = ring.min(model.columns.len() - 1);
            let (allowed, refused, lane) = resolve_radial_cell(&model, &t, held_idx, ring, sector, &sectors);
            if let Hold::Held { slot, target_lane, refused: r, radial_cell, .. } = &mut self.board.hold {
                *slot = allowed;
                *target_lane = lane;
                *r = refused;
                *radial_cell = Some((ring, sector));
            }
            return;
        }

        // 0. A rail takes a card held anywhere over its own slice of the row, at any height, and
        // half the gap either side of it: it is narrow, and its column sits there whole.
        let half_gap = crate::page::r(self.settings().size as f32 * 12.0 / 14.0) * 0.5;
        for (ci, col) in model.columns.iter().enumerate() {
            let cid = col.key_id(&t);
            if !folded.contains(&cid) {
                continue;
            }
            if let Some(&fr) = layout.cols.get(&cid)
                && px >= fr[0] - half_gap
                && px <= fr[0] + fr[2] + half_gap
            {
                drop(layout);
                let want = Slot { parent: SlotParent::Column(ci), index: col.cards.len() };
                let allowed = board::nearest_allowed(&model, &t, held_idx, want);
                let refused = if allowed.is_none() { board::slot_refusal(&model, &t, held_idx, want) } else { None };
                if let Hold::Held { slot, target_lane, refused: r, .. } = &mut self.board.hold {
                    *slot = allowed;
                    *target_lane = None;
                    *r = refused;
                }
                return;
            }
        }

        // 0b. In swimlane mode, aim directly at the hovered `(column, swimlane)` cell.
        if self.board_swimlanes() && !layout.lane_cells.is_empty() {
            let mut hit: Option<(usize, Option<String>, f32)> = None;
            for (ci, lane_tag, cr) in &layout.lane_cells {
                let dx = if px < cr[0] { cr[0] - px } else if px > cr[0] + cr[2] { px - (cr[0] + cr[2]) } else { 0.0 };
                let dy = if py < cr[1] { cr[1] - py } else if py > cr[1] + cr[3] { py - (cr[1] + cr[3]) } else { 0.0 };
                let dist = dx.hypot(dy);
                if hit.as_ref().is_none_or(|(_, _, best)| dist < *best) {
                    hit = Some((*ci, lane_tag.clone(), dist));
                }
            }
            if let Some((ci, lane_tag, _)) = hit
                && let Some(col) = model.columns.get(ci)
            {
                let remaining: Vec<usize> = col.cards.iter().map(|c| c.node).filter(|&n| n != held_idx).collect();
                let want = Slot { parent: SlotParent::Column(ci), index: remaining.len() };
                drop(layout);
                let allowed = board::nearest_allowed(&model, &t, held_idx, want);
                let refused = if allowed.is_none() { board::slot_refusal(&model, &t, held_idx, want) } else { None };
                if let Hold::Held { slot, target_lane, refused: r, .. } = &mut self.board.hold {
                    *slot = allowed;
                    *target_lane = Some(lane_tag);
                    *r = refused;
                }
                return;
            }
        }

        // 1. Pick open column under pointer's x, or nearest when between or past columns.
        let b = self.settings().size as f32;
        let col_w = crate::page::r(b * 20.0);
        let col_gap = crate::page::r(b * 12.0 / 14.0);
        let outer_pad = crate::page::r(b * 16.0 / 14.0);
        let col_rect = |ci: usize, col: &board::Column| -> [f32; 4] {
            if let Some(&r) = layout.cols.get(&col.key_id(&t)) {
                return r;
            }
            let x = view[0] + outer_pad - self.board.scroll_x.get() + ci as f32 * (col_w + col_gap);
            [x, view[1] + outer_pad, col_w, 80.0]
        };

        let mut best_col: Option<usize> = None;
        let mut best_dist = f32::MAX;
        for (ci, col) in model.columns.iter().enumerate() {
            if folded.contains(&col.key_id(&t)) {
                continue;
            }
            let r = col_rect(ci, col);
            let d = if px < r[0] {
                r[0] - px
            } else if px > r[0] + r[2] {
                px - (r[0] + r[2])
            } else {
                0.0
            };
            if d < best_dist {
                best_dist = d;
                best_col = Some(ci);
            }
        }
        let Some(best_col) = best_col else {
            drop(layout);
            if let Hold::Held { slot, refused: r, .. } = &mut self.board.hold {
                *slot = None;
                *r = None;
            }
            return;
        };

        // 2. Check if pointer sits inside an expanded parent card's subtask container in `best_col`
        // (excluding `held_idx` and its own subtree). Pick deepest matching container so recursive
        // subtasks can be targeted cleanly.
        let held_end = t.nodes[held_idx].end;
        let mut target_parent = SlotParent::Column(best_col);
        let mut best_depth = 0usize;
        for &(node, depth) in &model.columns[best_col].visible_cards(&t, &expanded, Some(held_idx)) {
            if node >= held_idx && node < held_end {
                continue;
            }
            let nid = t.nodes[node].id;
            if expanded.contains(&nid)
                && let Some(&sr) = layout.sub_lists.get(&nid)
                && mid_y >= sr[1] - 4.0
                && mid_y <= sr[1] + sr[3] + 4.0
                && depth + 1 >= best_depth
            {
                best_depth = depth + 1;
                target_parent = SlotParent::Card(node);
            }
        }

        // 3. Inside `target_parent`, pick the first remaining card whose middle is below `mid_y`.
        let rest = model.rest(target_parent, Some(held_idx));
        let mut idx = rest.len();
        for (k, &ci) in rest.iter().enumerate() {
            if let Some(&cr) = layout.cards.get(&t.nodes[ci].id) {
                let cy = cr[1] + cr[3] * 0.5;
                if cy > mid_y {
                    idx = k;
                    break;
                }
            }
        }
        drop(layout);

        let want = Slot { parent: target_parent, index: idx };
        let allowed = board::nearest_allowed(&model, &t, held_idx, want);
        let refused = if allowed.is_none() { board::slot_refusal(&model, &t, held_idx, want) } else { None };
        if let Hold::Held { slot, refused: r, .. } = &mut self.board.hold {
            *slot = allowed;
            *r = refused;
        }
    }

    /// Board-local `[x, y]` of `slot` for the settle glide target: uses the actual laid-out
    /// `board-slot` rect when present so the card glides directly into the open dashed slot
    /// rather than into the shifted card below it.
    fn slot_local_pos(&self, model: &Board, t: &map::Tree, held_idx: usize, slot: Slot) -> Option<[f32; 2]> {
        let layout = self.board.layout.borrow();
        let view = layout.view;
        if let SlotParent::Column(ci) = slot.parent
            && let Some(col) = model.columns.get(ci)
            && self.board_is_col_folded(col.key_id(t))
            && let Some(&fr) = layout.cols.get(&col.key_id(t))
        {
            return Some([fr[0] - view[0], fr[1] - view[1]]);
        }
        if let Some(sr) = layout.card_slot {
            return Some([sr[0] - view[0], sr[1] - view[1]]);
        }
        let rest = model.rest(slot.parent, Some(held_idx));
        if let Some(&after_idx) = rest.get(slot.index)
            && let Some(&r) = layout.cards.get(&t.nodes[after_idx].id)
        {
            return Some([r[0] - view[0], r[1] - view[1]]);
        }
        if let Some(&before_idx) = slot.index.checked_sub(1).and_then(|k| rest.get(k))
            && let Some(&r) = layout.cards.get(&t.nodes[before_idx].id)
        {
            return Some([r[0] - view[0], r[1] + r[3] + 6.0 - view[1]]);
        }
        match slot.parent {
            SlotParent::Column(ci) => {
                let col = model.columns.get(ci)?;
                let key_id = col.key_id(t);
                if let Some(&cv) = layout.col_views.get(&key_id) {
                    return Some([cv[0] - view[0], cv[1] + 6.0 - view[1]]);
                }
                if let Some(&cr) = layout.cols.get(&key_id) {
                    return Some([cr[0] + 8.0 - view[0], cr[1] + 40.0 - view[1]]);
                }
            }
            SlotParent::Card(parent_node) => {
                let pid = t.nodes[parent_node].id;
                if let Some(&sr) = layout.sub_lists.get(&pid) {
                    return Some([sr[0] - view[0], sr[1] - view[1]]);
                }
                if let Some(&pr) = layout.cards.get(&pid) {
                    return Some([pr[0] + 12.0 - view[0], pr[1] + pr[3] + 6.0 - view[1]]);
                }
            }
        }
        None
    }

    /// Drag handler on a heading column's header (BRD-021, BRD-022, BRD-023).
    pub fn board_col_drag(&mut self, id: NodeId, d: &Drag, tx: &mut Tx) {
        let pt = self.board_point(d);
        let now = self.now.get();
        match d.phase {
            Phase::Down => {
                if !self.board_editable() || !self.layers.is_empty() {
                    return;
                }
                let origin = self.active_text_key().to_owned();
                let mut layout = self.board.layout.borrow_mut();
                layout.card_slot = None;
                layout.card_slot_rel = None;
                layout.col_slot = None;
                layout.col_slot_rel = None;
                let view = layout.view;
                let rect = layout.cols.get(&id).copied().unwrap_or([view[0] + pt[0], view[1] + pt[1], 280.0, 200.0]);
                let local = [rect[0] - view[0], rect[1] - view[1]];
                let grab = [(pt[0] - local[0]).clamp(0.0, rect[2]), (pt[1] - local[1]).clamp(0.0, rect[3])];
                let size = [rect[2], rect[3]];
                drop(layout);
                self.board.hold = Hold::Pressed { what: Held::Column(id), origin, start: pt, grab, size, origin_pos: local };
                tx.live_only();
            }
            Phase::Move => {
                if self.board_hold_stale() {
                    self.board_cancel_hold();
                    return;
                }
                let reduced = crate::motion::reduced();
                match &mut self.board.hold {
                    Hold::Pressed { what: Held::Column(cid), origin, start, grab, size, origin_pos } if *cid == id => {
                        if (pt[0] - start[0]).hypot(pt[1] - start[1]) <= THRESHOLD {
                            tx.live_only();
                            return;
                        }
                        let (origin, grab, size, origin_pos) = (origin.clone(), *grab, *size, *origin_pos);
                        let seed_rel = {
                            let mut l = self.board.layout.borrow_mut();
                            let r = [l.view[0] + origin_pos[0] - 1.0, l.view[1] + origin_pos[1] - 1.0, size[0] + 2.0, size[1] + 2.0];
                            let rel = [r[0] - l.row_origin[0], r[1] - l.row_origin[1], r[2], r[3]];
                            l.col_slot = Some(r);
                            l.col_slot_rel = Some(rel);
                            rel
                        };
                        self.board.col_slot_live.set(seed_rel);
                        let stack: Vec<NodeId> = {
                            let (t, model) = self.board_model();
                            if self.board.multi_sel.contains(&id) {
                                let sel_cols = self.board_selected_columns(&t, &model);
                                let ids: Vec<NodeId> = sel_cols.into_iter().map(|i| t.nodes[i].id).collect();
                                if ids.contains(&id) { ids } else { vec![id] }
                            } else {
                                self.board_clear_multi();
                                vec![id]
                            }
                        };
                        let (lean, sign) = ((BASE_DEG * 0.5).to_radians(), 1.0);
                        self.board_clear_hover();
                        self.board.hold = Hold::Held {
                            what: Held::Column(id),
                            stack,
                            origin,
                            grab,
                            at: pt,
                            size,
                            origin_pos,
                            slot: None,
                            target_lane: None,
                            col_slot: None,
                            refused: None,
                            lean,
                            sign,
                            sign_x: pt[0],
                            poll_x: pt[0],
                            vx: 0.0,
                            tick: now,
                            reaim: false,
                            radial_prev: [0.0, 0.0],
                            radial_v: [0.0, 0.0],
                            radial_t: now,
                            radial_cell: None,
                        };
                        if let Some(v) = self.map_view_mut() {
                            v.selected = id;
                        }
                        self.board_aim_column();
                        tx.wake_after(Duration::from_millis(16));
                    }
                    Hold::Held { what: Held::Column(cid), at, lean, sign, sign_x, vx, .. } if *cid == id => {
                        if !reduced {
                            let (new_sign, new_sign_x) = advance_sign(*sign, *sign_x, pt[0]);
                            if new_sign != *sign {
                                *sign = new_sign;
                                *lean = tilt_radians(new_sign, 0.0, *vx, false, true).0;
                            }
                            *sign_x = new_sign_x;
                        }
                        *at = pt;
                        self.board_aim_column();
                        tx.wake_after(Duration::from_millis(16));
                    }
                    _ => {}
                }
            }
            Phase::Up => {
                match &self.board.hold {
                    Hold::Pressed { what: Held::Column(cid), .. } if *cid == id => {
                        self.board.hold = Hold::None;
                        return;
                    }
                    Hold::Held { what: Held::Column(cid), .. } if *cid == id => {}
                    _ => return,
                }
                let Hold::Held { what: Held::Column(cid), stack, origin, grab, at, size, origin_pos, col_slot, refused, lean, .. } = std::mem::take(&mut self.board.hold) else {
                    return;
                };
                if !self.board_editable() || !self.layers.is_empty() || !origin.matches(self.active_text_key()) {
                    return;
                }
                let release_pt = if d.cancelled() { at } else { pt };
                let from = [release_pt[0] - grab[0], release_pt[1] - grab[1]];
                if d.cancelled() {
                    self.start_settle(SettleSpec { what: Held::Column(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                    return;
                }
                let t = self.map_tree();
                let Some(held_idx) = t.find(cid) else { return };
                // Dragging a card out past the Board canvas card's bounds lifts it onto the canvas
                // as a live lifted note block card.
                if let crate::note_view::ViewId::Card(card_id) = self.active_view.clone() {
                    let v = self.board.layout.borrow().view;
                    let outside = v[2] > 0.0
                        && v[3] > 0.0
                        && (release_pt[0] < -16.0
                            || release_pt[0] > v[2] + 16.0
                            || release_pt[1] < -44.0
                            || release_pt[1] > v[3] + 16.0);
                    if outside {
                        let lines: Vec<usize> = if stack.len() > 1 {
                            stack
                                .iter()
                                .filter_map(|&sid| t.find(sid))
                                .map(|idx| t.nodes[idx].own.start)
                                .collect()
                        } else {
                            vec![t.nodes[held_idx].own.start]
                        };
                        let drop_world = self.canvas_win_to_world(d.window_point());
                        let _ = self.canvas_lift_lines_at(&card_id, &lines, Some(drop_world), tx);
                        return;
                    }
                }
                let model = board::build(&t);
                if let Some(target_col) = col_slot {
                    let target_to = self.col_slot_local_pos(&model, &t, held_idx, target_col).unwrap_or(origin_pos);
                    let mut final_id = cid;
                    if stack.len() > 1 {
                        let col_indices: Vec<usize> = stack.iter().filter_map(|&sid| t.find(sid)).collect();
                        if col_indices.len() > 1 {
                            match board::move_columns_to_slot(self.active_text(), &t, &model, &col_indices, target_col) {
                                Ok(splice) => {
                                    self.board_apply(&t, &splice, tx);
                                    if let Some(sel) = self.board_selected() {
                                        final_id = sel;
                                        self.board.pending_reveal = Some(sel);
                                    }
                                    self.start_settle(SettleSpec { what: Held::Column(final_id), from, to: target_to, size, grab, from_lean: lean }, tx);
                                    return;
                                }
                                Err(Some(why)) => {
                                    self.toast(why, tx);
                                    self.start_settle(SettleSpec { what: Held::Column(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                                    return;
                                }
                                Err(None) => {
                                    self.start_settle(SettleSpec { what: Held::Column(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                                    return;
                                }
                            }
                        }
                    }
                    if !board::is_same_column_slot(&model, held_idx, target_col)
                        && let Ok(add) = board::column_add(&model, &t, held_idx, target_col)
                    {
                        match map::move_to(self.active_text(), &t, held_idx, add) {
                            Ok(splice) => {
                                self.board_apply(&t, &splice, tx);
                                if let Some(sel) = self.board_selected() {
                                    final_id = sel;
                                    self.board.pending_reveal = Some(sel);
                                }
                            }
                            Err(Some(why)) => {
                                self.toast(why, tx);
                                self.start_settle(SettleSpec { what: Held::Column(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                                return;
                            }
                            Err(None) => {}
                        }
                    }
                    self.start_settle(SettleSpec { what: Held::Column(final_id), from, to: target_to, size, grab, from_lean: lean }, tx);
                } else {
                    if let Some(reason) = refused {
                        self.toast(reason, tx);
                    }
                    self.start_settle(SettleSpec { what: Held::Column(cid), from, to: origin_pos, size, grab, from_lean: lean }, tx);
                }
            }
        }
    }

    /// Updates `col_slot` and `refused` for the currently held column (BRD-021).
    pub(crate) fn board_aim_column(&mut self) {
        let &Hold::Held { what: Held::Column(id), grab, at, size, .. } = &self.board.hold else { return };
        let t = self.map_tree();
        let Some(held_idx) = t.find(id) else { return };
        let model = board::build(&t);
        let heads: Vec<usize> = model.columns.iter().map(|c| c.heading).filter(|&h| h != held_idx).collect();
        if heads.is_empty() {
            if let Hold::Held { col_slot, refused, .. } = &mut self.board.hold {
                *col_slot = Some(0);
                *refused = None;
            }
            return;
        }
        let layout = self.board.layout.borrow();
        let view = layout.view;
        let mid_x = view[0] + (at[0] - grab[0]) + size[0] * 0.5;
        let mut target = heads.len();
        for (k, &h) in heads.iter().enumerate() {
            if let Some(&cr) = layout.cols.get(&t.nodes[h].id) {
                let cx = cr[0] + cr[2] * 0.5;
                if cx > mid_x {
                    target = k;
                    break;
                }
            }
        }
        drop(layout);

        let (allowed, why) = if board::is_same_column_slot(&model, held_idx, target)
            || board::column_add(&model, &t, held_idx, target).is_ok()
        {
            (Some(target), None)
        } else {
            let reason = board::column_add(&model, &t, held_idx, target).err().flatten();
            (None, reason)
        };
        if let Hold::Held { col_slot, refused, .. } = &mut self.board.hold {
            *col_slot = allowed;
            *refused = why;
        }
    }

    /// Board-local `[x, y]` of column slot `target_col` for the settle glide target: uses the
    /// actual laid-out `board-col-slot` rect (+1 px border inset matching `bounds_marker`) so the
    /// column glides straight into the open slot instead of overshooting onto the shifted neighbour.
    fn col_slot_local_pos(&self, model: &Board, t: &map::Tree, held_idx: usize, target_col: usize) -> Option<[f32; 2]> {
        let layout = self.board.layout.borrow();
        let view = layout.view;
        if let Some(sr) = layout.col_slot {
            return Some([sr[0] + 1.0 - view[0], sr[1] + 1.0 - view[1]]);
        }
        let b = self.settings().size as f32;
        let col_gap = crate::page::r(b * 12.0 / 14.0);
        let outer_pad = crate::page::r(b * 16.0 / 14.0);
        let heads: Vec<usize> = model.columns.iter().map(|c| c.heading).filter(|&h| h != held_idx).collect();
        if let Some(&after_h) = heads.get(target_col)
            && let Some(&r) = layout.cols.get(&t.nodes[after_h].id)
        {
            return Some([r[0] - view[0], r[1] - view[1]]);
        }
        if let Some(&before_h) = target_col.checked_sub(1).and_then(|k| heads.get(k))
            && let Some(&r) = layout.cols.get(&t.nodes[before_h].id)
        {
            return Some([r[0] + r[2] + col_gap - view[0], r[1] - view[1]]);
        }
        Some([outer_pad, outer_pad])
    }

    /// Per-frame board animation step: settle glide, edge auto-scroll (BRD-018), and velocity
    /// tilt relaxation when the hand pauses (BRD-015).
    pub(crate) fn poll_board(&mut self, now: f64, tx: &mut Tx) -> bool {
        let glide_done = self.board.fold_glide.as_ref().is_some_and(|&(_, until)| now >= until || self.mode != Mode::Board);
        if glide_done {
            self.board.fold_glide = None;
        }
        if self
            .board
            .new_column
            .as_ref()
            .is_some_and(|nc| !self.board_editable() || !nc.origin.matches(self.active_text_key()))
        {
            self.board_clear_drafts();
            return true;
        }
        if self.board_hold_stale() {
            self.board_cancel_hold();
            return true;
        }
        let row_released = self.board_release_row_hold(now, tx) || glide_done;
        let mut undo_changed = false;
        if let Some(u) = &self.board.inline_undo {
            let stale = !self.board_editable() || !u.origin.matches(self.active_text_key());
            let left = u.started_at + crate::motion::INLINE_UNDO_SECS - now;
            if stale || left <= 0.0 {
                self.board.inline_undo = None;
                undo_changed = true;
            } else if crate::motion::reduced() {
                tx.wake_after(Duration::from_secs_f64(left.max(0.01)));
            } else {
                tx.wake_after(Duration::from_millis(33));
                undo_changed = true;
            }
        }
        if self.mode != Mode::Board {
            return undo_changed || row_released;
        }
        let mut do_reaim: Option<Held> = None;
        let mut changed = undo_changed || row_released;
        let mut keep_waking = false;
        let in_swimlanes = self.board_swimlanes();
        let board_lay = self.board_layout();

        if board_lay.is_radial() && self.board_editable() && self.board.layout.borrow().radial_scale > 0.0 {
            if let Some(([dx, dy], running)) = self.board.radial_throw.step(now) {
                let mut cam = self.board_radial_camera();
                cam.pan[0] += dx;
                cam.pan[1] += dy;
                self.board_radial_set_camera(cam);
                if running {
                    tx.wake_after(Duration::from_millis(16));
                }
            }
            let pause_bg = self.layer().is_some()
                || self.board.composer.is_some()
                || self.board.new_column.is_some();
            if crate::motion::reduced() {
                if self.board.radial_scan_rot.get() != 0.0 {
                    self.board.radial_scan_rot.set(0.0);
                }
                if (self.board.radial_breathe_scale.get() - 1.0).abs() > 1e-6 {
                    self.board.radial_breathe_scale.set(1.0);
                }
                if self.board.radial_breathe_rot.get() != 0.0 {
                    self.board.radial_breathe_rot.set(0.0);
                }
            } else if !pause_bg {
                match board_lay {
                    board::Layout::Dither => {
                        const SCAN_PERIOD: f64 = 30.0 / 150.0;
                        let scan_step = ((now % 30.0) / SCAN_PERIOD).floor();
                        let next_scan_rot = (scan_step / 150.0) as f32 * std::f32::consts::TAU;
                        if (self.board.radial_scan_rot.get() - next_scan_rot).abs() > 1e-6 {
                            self.board.radial_scan_rot.set(next_scan_rot);
                        }
                        let wait = (SCAN_PERIOD - (now % SCAN_PERIOD)).clamp(0.05, SCAN_PERIOD);
                        tx.wake_after(Duration::from_secs_f64(wait));
                    }
                    board::Layout::Amoeba => {
                        let breath = (0.5 - 0.5 * (now * std::f64::consts::TAU / 7.0).cos()) as f32;
                        let next_scale = 1.0 + 0.012 * breath;
                        let next_rot = (0.6 * breath).to_radians();
                        if (self.board.radial_breathe_scale.get() - next_scale).abs() > 1e-4 {
                            self.board.radial_breathe_scale.set(next_scale);
                        }
                        if (self.board.radial_breathe_rot.get() - next_rot).abs() > 1e-4 {
                            self.board.radial_breathe_rot.set(next_rot);
                        }
                        tx.wake_after(Duration::from_millis(66));
                    }
                    board::Layout::Columns => {}
                }
            }
        }

        match &mut self.board.hold {
            Hold::Settling { what, to, start, awaiting_target, .. } => {
                if crate::motion::reduced() {
                    self.board.hold = Hold::None;
                    if self.board.pending_reveal.is_some() {
                        tx.wake_after(Duration::ZERO);
                    }
                    return true;
                }
                if *awaiting_target {
                    let Held::Card(id) = *what else {
                        self.board.hold = Hold::None;
                        return true;
                    };
                    let t = self.map_tree();
                    let Some(sel) = t.find(id) else {
                        self.board.hold = Hold::None;
                        return true;
                    };
                    let model = board::build(&t);
                    let Some(ci) = model.find_card_column(sel) else {
                        self.board.hold = Hold::None;
                        return true;
                    };
                    let cid = model.columns[ci].key_id(&t);
                    if !board_lay.is_radial() && self.board_is_col_folded(cid) {
                        self.board.hold = Hold::None;
                        if self.board.pending_reveal.is_some() {
                            tx.wake_after(Duration::ZERO);
                        }
                        return true;
                    }
                    let scroll_cid = if in_swimlanes && !board_lay.is_radial() {
                        crate::board_app::LANES_SCROLL_ID
                    } else {
                        cid
                    };
                    let ready = {
                        let l = self.board.layout.borrow();
                        l.card_scroll
                            .get(&id)
                            .filter(|&&(c, _)| c == scroll_cid)
                            .and_then(|_| l.cards.get(&id).copied())
                            .map(|r| {
                                let in_col = l.col_views.get(&scroll_cid).is_none_or(|cv| {
                                    r[1] >= cv[1] - 1.0 && r[1] + r[3] <= cv[1] + cv[3] + 1.0
                                });
                                let in_view = l.view[2] <= 0.0
                                    || (r[0] >= l.view[0] - 1.0 && r[0] + r[2] <= l.view[0] + l.view[2] + 1.0);
                                (r, l.view, in_col && in_view)
                            })
                    };
                    let Some((r, view, visible)) = ready else {
                        tx.wake_after(Duration::from_millis(16));
                        return false;
                    };
                    if !visible {
                        self.board.hold = Hold::None;
                        if self.board.pending_reveal.is_some() {
                            tx.wake_after(Duration::ZERO);
                        }
                        return true;
                    }
                    let dest = [r[0] - view[0], r[1] - view[1]];
                    if let Hold::Settling { to, start, awaiting_target, .. } = &mut self.board.hold {
                        *to = dest;
                        *start = now;
                        *awaiting_target = false;
                    }
                    tx.wake_after(Duration::from_millis(16));
                    return true;
                }
                let _ = to;
                if now - *start >= SETTLE_SECS {
                    self.board.hold = Hold::None;
                    if self.board.pending_reveal.is_some() {
                        tx.wake_after(Duration::ZERO);
                    }
                    return true;
                }
                tx.wake_after(Duration::from_millis(16));
                return true;
            }
            Hold::Held { what, at, lean, sign, poll_x, vx, tick, reaim, .. } => {
                let what = *what;
                let at = *at;
                if std::mem::take(reaim) {
                    do_reaim = Some(what);
                }
                let raw_dt = (now - *tick).max(0.0);
                let dt = raw_dt.min(0.05) as f32;
                *tick = now;

                // 1. Poll-interval smoothed velocity and still-hand relaxation to 3 deg (BRD-015, B2).
                let reduced = crate::motion::reduced();
                if !board_lay.is_radial() && raw_dt > 1e-4 {
                    let dx = at[0] - *poll_x;
                    *poll_x = at[0];
                    let inst_vx = dx / raw_dt as f32;
                    let alpha = 1.0 - (-(raw_dt as f32) / 0.05).exp();
                    *vx += (inst_vx - *vx) * alpha;
                    if dx.abs() < 0.01 && vx.abs() < 1.0 {
                        *vx = 0.0;
                    }
                    let (target_lean, _) = tilt_radians(*sign, 0.0, *vx, reduced, what.is_column());
                    if (target_lean - *lean).abs() > 1e-4 {
                        *lean = target_lean;
                        changed = true;
                    }
                    if !reduced && vx.abs() > 0.0 {
                        keep_waking = true;
                    }
                } else if !board_lay.is_radial() && reduced {
                    let (target_lean, _) = tilt_radians(1.0, 0.0, 0.0, true, what.is_column());
                    if (target_lean - *lean).abs() > 1e-4 {
                        *lean = target_lean;
                        changed = true;
                    }
                }

                // 2. Edge auto-scroll (BRD-018): within 36 px of board left/right or column top/bottom.
                if !board_lay.is_radial() {
                let layout = self.board.layout.borrow();
                let view = layout.view;
                let max_x = (layout.row_w - view[2]).max(0.0);
                let vx = if view[2] > 0.0 && at[0] < EDGE {
                    -EDGE_SPEED * ((EDGE - at[0]) / EDGE).clamp(0.0, 1.0)
                } else if view[2] > 0.0 && at[0] > view[2] - EDGE {
                    EDGE_SPEED * ((at[0] - (view[2] - EDGE)) / EDGE).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let mut h_scroll: Option<f32> = None;
                if vx != 0.0 && max_x > 0.0 {
                    let cur = self.board.scroll_x.get();
                    let can_move = (vx < 0.0 && cur > 0.01) || (vx > 0.0 && cur < max_x - 0.01);
                    if can_move {
                        keep_waking = true;
                        if dt > 0.0 {
                            let next = (cur + vx * dt).clamp(0.0, max_x);
                            if (next - cur).abs() > 0.01 {
                                h_scroll = Some(next);
                            }
                        }
                    }
                }

                let mut v_scroll: Option<(u64, f32)> = None;
                if !what.is_column() {
                    let px = view[0] + at[0];
                    let py = view[1] + at[1];
                    let hovered_col = if in_swimlanes {
                        Some(crate::board_app::LANES_SCROLL_ID)
                    } else {
                        layout
                            .cols
                            .iter()
                            .find(|&(_, cr)| px >= cr[0] && px <= cr[0] + cr[2])
                            .map(|(&k, _)| k)
                    };
                    if let Some(key_id) = hovered_col
                        && let Some(&cv) = layout.col_views.get(&key_id)
                        && let Some(&content_h) = layout.col_content_h.get(&key_id)
                    {
                        let max_y = (content_h - cv[3]).max(0.0);
                        if max_y > 0.0 && py >= cv[1] - 48.0 && py <= cv[1] + cv[3] + 48.0 {
                            let vy = if py < cv[1] + EDGE {
                                -EDGE_SPEED * ((cv[1] + EDGE - py) / EDGE).clamp(0.0, 1.0)
                            } else if py > cv[1] + cv[3] - EDGE {
                                EDGE_SPEED * ((py - (cv[1] + cv[3] - EDGE)) / EDGE).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            if vy != 0.0 {
                                let cur = self.board.col_scroll.borrow().get(&key_id).copied().unwrap_or(0.0);
                                let can_move = (vy < 0.0 && cur > 0.01) || (vy > 0.0 && cur < max_y - 0.01);
                                if can_move {
                                    keep_waking = true;
                                    if dt > 0.0 {
                                        let next = (cur + vy * dt).clamp(0.0, max_y);
                                        if (next - cur).abs() > 0.01 {
                                            v_scroll = Some((key_id, next));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                drop(layout);

                if let Some(next_x) = h_scroll {
                    self.board.scroll_x.set(next_x);
                    let key = self.active_view.key("board-scroll");
                    tx.scroll_to_instant(key, next_x, 0.0);
                    changed = true;
                    *reaim = true;
                    keep_waking = true;
                }
                if let Some((key_id, next_y)) = v_scroll {
                    self.board.col_scroll.borrow_mut().insert(key_id, next_y);
                    let key = if key_id == crate::board_app::LANES_SCROLL_ID {
                        "board-lanes-scroll".to_string()
                    } else {
                        format!("board-col-scroll:{key_id}")
                    };
                    let key = self.active_view.key(&key);
                    tx.scroll_to_instant(key, 0.0, next_y);
                    changed = true;
                    *reaim = true;
                    keep_waking = true;
                }
                }
            }
            Hold::None => {
                if self.board.new_column.as_ref().is_some_and(|nc| nc.scroll_pending)
                    && !self.board_scroll_to_new_column(tx)
                {
                    tx.wake_after(Duration::from_millis(16));
                }
                if let Some(reveal_id) = self.board.pending_reveal.take() {
                    let t = self.map_tree();
                    if let Some(sel) = t.find(reveal_id) {
                        let model = board::build(&t);
                        let is_head = t.nodes[sel].parent == Some(map::ROOT) && board::is_heading(&t, sel);
                        let ready = if is_head {
                            self.board.layout.borrow().cols.contains_key(&reveal_id)
                        } else if let Some(ci) = model.find_card_column(sel) {
                            let cid = model.columns[ci].key_id(&t);
                            let scroll_cid = if in_swimlanes { crate::board_app::LANES_SCROLL_ID } else { cid };
                            let l = self.board.layout.borrow();
                            l.card_scroll.get(&reveal_id).is_some_and(|&(c, _)| c == scroll_cid) && l.cards.contains_key(&reveal_id)
                        } else {
                            true
                        };
                        if ready {
                            self.board_scroll_to_item(sel, &t, tx);
                        } else {
                            self.board.pending_reveal = Some(reveal_id);
                            tx.wake_after(Duration::from_millis(16));
                        }
                    }
                }
                return changed;
            }
            Hold::Pressed { .. } => return changed,
        }

        if let Some(what) = do_reaim {
            let before = (self.board.hold.slot(), self.board.hold.col_slot());
            match what {
                Held::Card(_) => self.board_aim_card(),
                Held::Column(_) => self.board_aim_column(),
            }
            if (self.board.hold.slot(), self.board.hold.col_slot()) != before {
                changed = true;
            }
        }
        if keep_waking {
            tx.wake_after(Duration::from_millis(16));
        }
        changed
    }
}

fn resolve_radial_cell(
    model: &board::Board,
    t: &map::Tree,
    held_idx: usize,
    ring: usize,
    sector: usize,
    sectors: &[Option<String>],
) -> (Option<Slot>, Option<&'static str>, Option<Option<String>>) {
    let ring = ring.min(model.columns.len() - 1);
    let col = &model.columns[ring];
    let cur_idx = col.cards.iter().position(|c| c.node == held_idx);
    let idx = cur_idx.unwrap_or_else(|| col.cards.iter().filter(|c| c.node != held_idx).count());
    let want = Slot { parent: SlotParent::Column(ring), index: idx };
    let allowed = board::nearest_allowed(model, t, held_idx, want);
    let refused = if allowed.is_none() { board::slot_refusal(model, t, held_idx, want) } else { None };
    let lane = if sectors.len() >= 2 { sectors.get(sector).cloned() } else { None };
    (allowed, refused, lane)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilt_rule_matches_brd_015_021_022() {
        let (rad, sign) = tilt_radians(1.0, 0.0, 0.0, false, false);
        assert!((rad - 3.0f32.to_radians()).abs() < 1e-5);
        assert_eq!(sign, 1.0);
        let (rad, sign) = tilt_radians(1.0, 20.0, 1500.0, false, false);
        assert!((rad - 6.0f32.to_radians()).abs() < 1e-5);
        assert_eq!(sign, 1.0);
        let (rad, sign) = tilt_radians(1.0, -20.0, -1500.0, false, false);
        assert!((rad + 6.0f32.to_radians()).abs() < 1e-5);
        assert_eq!(sign, -1.0);
        let (rad, sign) = tilt_radians(-1.0, 2.0, 0.0, false, false);
        assert!((rad + 3.0f32.to_radians()).abs() < 1e-5);
        assert_eq!(sign, -1.0);
        let (rad, _) = tilt_radians(1.0, 20.0, 1500.0, false, true);
        assert!((rad - 3.0f32.to_radians()).abs() < 1e-5);
        let (card_red, _) = tilt_radians(-1.0, -20.0, -1500.0, true, false);
        assert!((card_red - 3.0f32.to_radians()).abs() < 1e-5);
        let (col_red, _) = tilt_radians(-1.0, -20.0, -1500.0, true, true);
        assert!((col_red - 1.5f32.to_radians()).abs() < 1e-5);
    }

    #[test]
    fn slow_leftward_travel_accumulates_past_sign_eps() {
        let mut sign = 1.0;
        let mut anchor = 200.0;
        (sign, anchor) = advance_sign(sign, anchor, 198.0);
        assert_eq!((sign, anchor), (1.0, 200.0));
        (sign, anchor) = advance_sign(sign, anchor, 196.0);
        assert_eq!((sign, anchor), (-1.0, 196.0));
        (sign, anchor) = advance_sign(sign, anchor, 194.0);
        assert_eq!((sign, anchor), (-1.0, 194.0));
        (sign, anchor) = advance_sign(sign, anchor, 196.0);
        assert_eq!((sign, anchor), (-1.0, 194.0));
        (sign, anchor) = advance_sign(sign, anchor, 198.0);
        assert_eq!((sign, anchor), (1.0, 198.0));
    }
}
