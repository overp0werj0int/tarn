//! Moving a map node by dragging it (MAP-026): the drag's state, the drop zone under the
//! pointer, and the pan at the canvas's edges. The move itself is `map::move_to`, the same one
//! the keys run.

use std::time::Duration;

use rune::{Drag, Phase, Tx};

use crate::app::App;
use crate::map::{self, Add, NodeId, NodeKind};
use crate::map_layout::Part;

/// How far the pointer travels before a press on a node becomes a drag, in points.
const THRESHOLD: f32 = 6.0;
/// The band along the canvas's edges that pans while a drag holds the pointer there.
const EDGE: f32 = 36.0;
/// The fastest that band pans, in points a second.
const EDGE_SPEED: f32 = 480.0;
/// The least a Before or After drop band takes across the target's branches, in screen
/// points: its height where they grow sideways, its width where they grow down or up.
const BAND: f32 = 8.0;

/// Active canvas area-selection marquee (`Shift+Drag` replaces, `Ctrl+Shift+Drag` adds, decision 0016).
pub struct MarqueeDrag {
    /// Canvas-local start and current pointer coordinates.
    pub start: [f32; 2],
    pub at: [f32; 2],
    /// Pre-existing selection retained when dragging with `Ctrl+Shift`.
    pub base: std::collections::HashSet<NodeId>,
}

impl MarqueeDrag {
    /// Normalized canvas-local `[x, y, w, h]` rectangle.
    pub fn rect(&self) -> [f32; 4] {
        let x0 = self.start[0].min(self.at[0]);
        let y0 = self.start[1].min(self.at[1]);
        let x1 = self.start[0].max(self.at[0]);
        let y1 = self.start[1].max(self.at[1]);
        [x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)]
    }
}

/// A press on a node, which turns into a move once the pointer travels.
pub struct NodeDrag {
    pub node: NodeId,
    /// All top-level selected node IDs carried together when dragging a multi-selection.
    pub nodes: Vec<NodeId>,
    /// The pointer at the press and now, in the canvas's points.
    start: [f32; 2],
    pub at: [f32; 2],
    /// Past the threshold: a move, not a click.
    pub active: bool,
    /// Where a drop now would put the node(s).
    pub drop: Option<Add>,
    /// Why a drop on the currently hovered node is disallowed, if any.
    pub refused: Option<&'static str>,
    /// When the edge pan last stepped.
    tick: f64,
}

impl App {
    /// The canvas point under a drag's pointer.
    fn map_point(&self, d: &Drag) -> [f32; 2] {
        let [x, y] = d.window_point();
        let [ox, oy] = self.map.origin.get();
        let cz = self.effective_view_zoom();
        [(x - ox) / cz, (y - oy) / cz]
    }

    /// The world point under canvas point `c`.
    fn map_world(&self, c: [f32; 2]) -> [f32; 2] {
        let ([px, py], z) = self.map_camera();
        [(c[0] - px) / z, (c[1] - py) / z]
    }

    /// A drag on the empty canvas: pans the map normally, or starts a marquee area selection when
    /// `Shift` (replace) or `Ctrl+Shift` (additive) is held (MAP-033, decision 0016).
    pub fn map_pan_drag(&mut self, d: &Drag, tx: &mut Tx) {
        let (pan, z) = self.map_camera();
        let here = self.map_point(d);
        match d.phase {
            Phase::Down => {
                let m = tx.mods();
                if m.shift && self.map_editable() {
                    let base = if m.cmd || m.ctrl {
                        let t = self.map_tree();
                        self.map_selected_group(&t).into_iter().map(|i| t.nodes[i].id).collect()
                    } else {
                        std::collections::HashSet::new()
                    };
                    self.map.drag_from = None;
                    self.map.marquee = Some(MarqueeDrag { start: here, at: here, base });
                    return;
                }
                self.map.marquee = None;
                self.map.drag_from = Some(pan);
                tx.live_only();
            }
            Phase::Move => {
                let mq_state = if let Some(mq) = &mut self.map.marquee {
                    mq.at = here;
                    Some((mq.rect(), mq.base.clone()))
                } else {
                    None
                };
                if let Some((r, base)) = mq_state {
                    let w0 = self.map_world([r[0], r[1]]);
                    let w1 = self.map_world([r[0] + r[2], r[1] + r[3]]);
                    let t = self.map_tree();
                    let l = self.map_laid();
                    let mut picked: Vec<NodeId> = Vec::new();
                    for &i in &l.shown {
                        if i == map::ROOT || matches!(t.nodes[i].kind, NodeKind::Footnotes | NodeKind::Footnote { .. }) {
                            continue;
                        }
                        if let Some(p) = l.at[i] {
                            let [x0, y0, x1, y1] = p.rect();
                            if x0 <= w1[0] && x1 >= w0[0] && y0 <= w1[1] && y1 >= w0[1] {
                                picked.push(t.nodes[i].id);
                            }
                        }
                    }
                    if let Some(v) = self.map_view_mut() {
                        v.multi_sel = base;
                        for id in &picked {
                            v.multi_sel.insert(*id);
                        }
                        if let Some(&first) = picked.first() {
                            v.selected = first;
                            v.multi_anchor = Some(first);
                        } else if !v.multi_sel.is_empty() && v.selected == t.root().id
                            && let Some(&any_id) = v.multi_sel.iter().next()
                        {
                            v.selected = any_id;
                        }
                    }
                    return;
                }
                if let Some([x, y]) = self.map.drag_from {
                    let cz = self.effective_view_zoom();
                    if self.active_view != crate::note_view::ViewId::Primary
                        && (d.dx != 0.0 || d.dy != 0.0)
                        && let Some(v) = self.map_view_mut()
                    {
                        v.user_zoomed = true;
                    }
                    self.map_move([x + d.dx / cz, y + d.dy / cz], z, tx);
                }
            }
            Phase::Up => {
                if self.map.marquee.take().is_some() {
                    if d.cancelled() {
                        self.map_clear_multi();
                    }
                    return;
                }
                if let Some(from) = self.map.drag_from.take()
                    && d.cancelled()
                {
                    self.map_move(from, z, tx);
                }
            }
        }
    }

    /// A drag that starts on node `i` (MAP-026, decision 0016): past 6 points it moves the node
    /// (or the entire multi-selected group when `i` is part of it), and the drop zone under the
    /// pointer says where to. Esc, or a drop on no zone, puts nothing anywhere.
    pub fn map_node_drag(&mut self, i: usize, d: &Drag, tx: &mut Tx) {
        let here = self.map_point(d);
        match d.phase {
            Phase::Down => {
                self.map.dropped = false;
                self.map.node_drag = None;
                let t = self.map_tree();
                let fixed = i == map::ROOT || matches!(t.nodes[i].kind, NodeKind::Footnotes | NodeKind::Footnote { .. });
                if fixed || !self.map_editable() {
                    return self.map_pan_drag(d, tx);
                }
                let id = t.nodes[i].id;
                let in_multi = self.map_view().is_some_and(|v| v.multi_sel.contains(&id));
                let nodes = if in_multi {
                    let group_ids: Vec<NodeId> = self.map_selected_group(&t).into_iter().map(|n| t.nodes[n].id).collect();
                    if group_ids.contains(&id) { group_ids } else { vec![id] }
                } else {
                    vec![id]
                };
                self.map.node_drag = Some(NodeDrag { node: id, nodes, start: here, at: here, active: false, drop: None, refused: None, tick: 0.0 });
                tx.live_only();
            }
            Phase::Move => {
                let Some(g) = &mut self.map.node_drag else { return self.map_pan_drag(d, tx) };
                g.at = here;
                if !g.active {
                    if (here[0] - g.start[0]).hypot(here[1] - g.start[1]) <= THRESHOLD {
                        tx.live_only();
                        return;
                    }
                    let Some(i) = self.map_press_node(i, tx) else {
                        self.map.node_drag = None;
                        return;
                    };
                    let id = self.map_tree().nodes[i].id;
                    if !self.map_view().is_some_and(|v| v.multi_sel.contains(&id)) {
                        self.map_clear_multi();
                    }
                    if let Some(g) = &mut self.map.node_drag {
                        g.node = id;
                        if g.nodes.len() <= 1 {
                            g.nodes = vec![id];
                        }
                        g.active = true;
                    }
                }
                self.map_aim();
                if self.map_edge_pan() != [0.0, 0.0] {
                    if let Some(g) = &mut self.map.node_drag {
                        g.tick = self.now.get();
                    }
                    tx.wake_after(Duration::from_millis(16));
                }
            }
            Phase::Up => {
                let Some(g) = self.map.node_drag.take() else { return self.map_pan_drag(d, tx) };
                if !g.active {
                    return;
                }
                self.map.dropped = true;
                if d.cancelled() {
                    return;
                }
                let t = self.map_tree();
                let Some(s) = t.find(g.node) else { return };
                // Dragging a non-root branch out past a Canvas Map card's bounds pulls it onto the
                // canvas as a live branch-only Map card.
                if let crate::note_view::ViewId::Card(card_id) = self.active_view.clone()
                    && s != crate::map::ROOT
                    && !matches!(t.nodes[s].kind, NodeKind::Footnotes | NodeKind::Footnote { .. })
                {
                    let [mw, mh] = self.map_size();
                    let outside = mw > 0.0
                        && mh > 0.0
                        && (here[0] < -16.0 || here[0] > mw + 16.0 || here[1] < -44.0 || here[1] > mh + 16.0);
                    if outside {
                        let drop_world = self.canvas_win_to_world(d.window_point());
                        let line = t.nodes[s].own.start;
                        let _ = self.canvas_lift_map_branch(&card_id, line, Some(drop_world), tx);
                        return;
                    }
                }
                let (drop, refused) = self.map_drop_check(s, self.map_world(here));
                if let Some(at) = drop {
                    if g.nodes.len() > 1 {
                        let indices: Vec<usize> = g.nodes.iter().filter_map(|&nid| t.find(nid)).collect();
                        if indices.len() > 1 {
                            match map::move_many_to(self.active_text(), &t, &indices, at) {
                                Ok(sp) => self.map_apply(&t, &sp, tx),
                                Err(Some(reason)) => self.toast(reason, tx),
                                Err(None) => {}
                            }
                            return;
                        }
                    }
                    self.map_move_node(s, at, tx);
                } else if let Some(reason) = refused {
                    self.toast(reason, tx);
                }
            }
        }
    }

    /// The drop zone under the drag's pointer, again.
    fn map_aim(&mut self) {
        let Some(g) = &self.map.node_drag else { return };
        let t = self.map_tree();
        let (drop, refused) = t.find(g.node).map_or((None, None), |s| self.map_drop_check(s, self.map_world(g.at)));
        if let Some(g) = &mut self.map.node_drag {
            g.drop = drop;
            g.refused = refused;
        }
    }

    /// Where a drop at world point `w` puts node `s` (MAP-026), returning both any allowed zone
    /// and the refusal reason when every zone on the hovered target is disallowed by `map::zone`.
    pub fn map_drop_check(&self, s: usize, w: [f32; 2]) -> (Option<Add>, Option<&'static str>) {
        let t = self.map_tree();
        let l = self.map_laid();
        let band = BAND / self.map_camera().1;
        let moved = s..t.nodes[s].end;
        for &j in l.shown.iter().filter(|j| !moved.contains(j)) {
            let Some(part) = l.part_at(&t, j, w, band) else { continue };
            let z_before = map::zone(&t, s, Add::Before(j));
            let z_child = map::zone(&t, s, Add::Child(j));
            let z_after = map::zone(&t, s, Add::After(j));
            let (before, child, after) = (z_before.is_ok(), z_child.is_ok(), z_after.is_ok());
            let at = match part {
                Part::Lead if child && before => Some(Add::Before(j)),
                Part::Trail if child && after => Some(Add::After(j)),
                _ if child => Some(Add::Child(j)),
                _ if before && (!part.late() || !after) => Some(Add::Before(j)),
                _ if after => Some(Add::After(j)),
                _ => None,
            };
            if at.is_some() {
                return (at, None);
            }
            let primary = match part {
                Part::Lead => z_before.err().flatten(),
                Part::Trail => z_after.err().flatten(),
                _ => z_child.err().flatten(),
            };
            let reason = primary
                .or_else(|| z_child.err().flatten())
                .or_else(|| z_before.err().flatten())
                .or_else(|| z_after.err().flatten());
            return (None, reason);
        }
        (None, None)
    }

    /// The edge pan's velocity for the drag's pointer, in points a second.
    fn map_edge_pan(&self) -> [f32; 2] {
        let Some(g) = self.map.node_drag.as_ref().filter(|g| g.active) else { return [0.0, 0.0] };
        let [w, h] = self.map_size();
        let speed = |d: f32| EDGE_SPEED * ((EDGE - d) / EDGE).clamp(0.0, 1.0);
        [speed(g.at[0]) - speed(w - g.at[0]), speed(g.at[1]) - speed(h - g.at[1])]
    }

    /// Before each frame: while a drag holds the pointer near the canvas's edge, the map pans
    /// that way and the drop zone follows (MAP-026).
    pub(crate) fn poll_drag(&mut self, now: f64, tx: &mut Tx) -> bool {
        let [vx, vy] = self.map_edge_pan();
        let Some(g) = &mut self.map.node_drag else { return false };
        if vx == 0.0 && vy == 0.0 {
            return false;
        }
        let dt = (now - g.tick).clamp(0.0, 0.05) as f32;
        g.tick = now;
        let ([px, py], z) = self.map_camera();
        self.map.viewport.stop();
        self.set_camera([px + vx * dt, py + vy * dt], z);
        self.map_aim();
        tx.wake_after(Duration::from_millis(16));
        true
    }
}
