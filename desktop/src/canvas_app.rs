//! Canvas controller and state on `App` (Stages 1 & 3: file CRUD, camera pan/zoom/fit, live
//! note cards in every view & layout, text cards & images, select/marquee/move/resize/snap,
//! step-in/out, layout picker, insert palette, sidebar drop, unified undo/redo).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use rune::{Drag, Key, KeyEvent, Live, MagnifyEvent, Mods, Phase, TextEdit, Tx, WheelEvent};

use crate::app::{App, Mode, PalMode, Palette, Screen, TabKind};
use crate::canvas::{self, CANVASES_DIR, CanvasDoc, CanvasEdge, CanvasNode, CanvasParseError};
use crate::layer::{Layer, MenuOf};
use crate::md;
use crate::note_view::{ViewId, ViewLayout};
use crate::vault::Op;

/// World half-extent matching Map worlds so negative world coordinates sit
/// comfortably inside a positive Rune container.
pub const WORLD_HALF: f32 = 16_384.0;
/// Effective on-screen text size below which stepping into a canvas card auto-zooms in so text
/// reaches normal readable size, restoring the prior camera on exit.
const STEP_IN_LEGIBLE_PX: f32 = 10.5;
pub const MIN_ZOOM: f32 = 0.12;
pub const MAX_ZOOM: f32 = 3.0;
const SNAP_THRESH: f32 = 7.0;
const UNDO_MAX: usize = 100;

/// Active tool on the canvas toolbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CanvasTool {
    #[default]
    Select,
    Hand,
    Connect,
    Pen,
    Shape(&'static str),
    /// Excalidraw multi-point Line / Polygon tool (`L` / `6`): drag for a 2-point straight line,
    /// or click sequentially to place vertices; click start vertex to close into a polygon, or
    /// double-click / Enter / Esc to finish.
    Line,
    /// Excalidraw Draw-to-Shape (`autoshape`, `Alt+V` / `Shift+X`): freehand sketch automatically
    /// recognized into Rectangle, Ellipse, Diamond, Triangle/Polygon, Straight Line, Arrow, or
    /// Polyline (falling back to freehand ink for arbitrary doodles).
    AutoShape,
}

/// Active multi-point line / polygon being placed with `CanvasTool::Line`.
#[derive(Clone, Debug)]
pub struct CanvasLineDraft {
    pub points: Vec<[f32; 2]>,
    pub cursor: [f32; 2],
    pub snap_close: bool,
    pub last_click_world: [f32; 2],
    pub last_click_at: f64,
}

/// Active Excalidraw-style Line Editor (`Ctrl+Enter` or double-click on a line/polygon):
/// exposes vertex handles and midpoint insertion handles.
#[derive(Clone, Debug)]
pub struct LineEditSession {
    pub node_id: String,
    pub active_point: Option<usize>,
    pub before: CanvasDoc,
}

/// Geometric classification produced by `recognize_drawn_shape` for `CanvasTool::AutoShape`.
#[derive(Clone, Debug, PartialEq)]
pub enum RecognizedShape {
    Rect { x: f32, y: f32, w: f32, h: f32 },
    Ellipse { x: f32, y: f32, w: f32, h: f32 },
    Diamond { x: f32, y: f32, w: f32, h: f32 },
    Line { points: Vec<[f32; 2]>, closed: bool, arrow: bool },
    Ink,
}

/// Snaps `raw` relative to `anchor` to the nearest 45° increment when `shift` is held.
pub fn snapped_line_point(anchor: [f32; 2], raw: [f32; 2], shift: bool) -> [f32; 2] {
    if !shift {
        return raw;
    }
    let dx = raw[0] - anchor[0];
    let dy = raw[1] - anchor[1];
    let len = dx.hypot(dy);
    if len < 1e-3 {
        return raw;
    }
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (dy.atan2(dx) / step).round() * step;
    [anchor[0] + len * angle.cos(), anchor[1] + len * angle.sin()]
}

/// Extracts local points `[x, y]` of a `"line"` shape node, synthesizing the legacy 2-point
/// endpoints when `props["points"]` is absent.
pub fn line_node_points(node: &CanvasNode) -> Vec<[f32; 2]> {
    if let Some(arr) = node.props.get("points").and_then(|v| v.as_array()) {
        let pts: Vec<[f32; 2]> = arr
            .iter()
            .filter_map(|item| {
                let pair = item.as_array()?;
                Some([pair.first()?.as_f64()? as f32, pair.get(1)?.as_f64()? as f32])
            })
            .collect();
        if pts.len() >= 2 {
            return pts;
        }
    }
    let nw = (node.width as f32).max(24.0);
    let nh = (node.height as f32).max(24.0);
    let pad = 6.0f32.min(nw * 0.2).min(nh * 0.2);
    let x0 = pad;
    let y0 = pad;
    let x1 = nw - pad;
    let y1 = nh - pad;
    let cy = nh * 0.5;
    if node.prop_bool("flip") == Some(true) {
        vec![[x0, y1], [x1, y0]]
    } else if (y1 - y0).abs() <= 44.0 {
        vec![[x0, cy], [x1, cy]]
    } else {
        vec![[x0, y0], [x1, y1]]
    }
}

fn pt_dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn pt_to_seg_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        return pt_dist(p, a);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
    pt_dist(p, [a[0] + t * dx, a[1] + t * dy])
}

fn path_length(pts: &[[f32; 2]]) -> f32 {
    pts.windows(2).map(|w| pt_dist(w[0], w[1])).sum()
}

fn resample_polyline(pts: &[[f32; 2]], n: usize) -> Vec<[f32; 2]> {
    if pts.len() < 2 || n < 2 {
        return pts.to_vec();
    }
    let total = path_length(pts);
    if total < 1e-4 {
        return vec![pts[0]; n];
    }
    let step = total / (n - 1) as f32;
    let mut out = Vec::with_capacity(n);
    out.push(pts[0]);
    let mut acc = 0.0f32;
    let mut prev = pts[0];
    let mut i = 1usize;
    while i < pts.len() && out.len() < n {
        let cur = pts[i];
        let d = pt_dist(prev, cur);
        if acc + d >= step && d > 1e-5 {
            let t = (step - acc) / d;
            let q = [prev[0] + t * (cur[0] - prev[0]), prev[1] + t * (cur[1] - prev[1])];
            out.push(q);
            prev = q;
            acc = 0.0;
        } else {
            acc += d;
            prev = cur;
            i += 1;
        }
    }
    while out.len() < n {
        out.push(*pts.last().unwrap());
    }
    out
}

fn rdp_simplify(pts: &[[f32; 2]], eps: f32) -> Vec<[f32; 2]> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let a = pts[0];
    let b = *pts.last().unwrap();
    let mut best_d = 0.0f32;
    let mut best_i = 0usize;
    for (i, &p) in pts.iter().enumerate().take(pts.len() - 1).skip(1) {
        let d = pt_to_seg_dist(p, a, b);
        if d > best_d {
            best_d = d;
            best_i = i;
        }
    }
    if best_d > eps {
        let mut left = rdp_simplify(&pts[..=best_i], eps);
        let right = rdp_simplify(&pts[best_i..], eps);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![a, b]
    }
}

fn polygon_area_abs(pts: &[[f32; 2]]) -> f32 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0f32;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    (sum * 0.5).abs()
}

fn mean_dist_to_poly_edges(pts: &[[f32; 2]], poly: &[[f32; 2]], closed: bool) -> f32 {
    if pts.is_empty() || poly.len() < 2 {
        return f32::INFINITY;
    }
    let seg_count = if closed { poly.len() } else { poly.len() - 1 };
    let mut sum = 0.0f32;
    for &p in pts {
        let mut best = f32::INFINITY;
        for i in 0..seg_count {
            let a = poly[i];
            let b = poly[(i + 1) % poly.len()];
            best = best.min(pt_to_seg_dist(p, a, b));
        }
        sum += best;
    }
    sum / pts.len() as f32
}

/// Deterministic geometric recognizer for Excalidraw's Draw-to-Shape (`autoshape`) tool.
/// Classifies a single freehand stroke into Rectangle/Square, Ellipse/Circle, Diamond,
/// Triangle/Polygon, Straight Line, Arrow, Open Polyline, or falls back to freehand `Ink`.
pub fn recognize_drawn_shape(raw: &[[f32; 2]]) -> RecognizedShape {
    if raw.len() < 2 {
        return RecognizedShape::Ink;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in raw {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    let diag = w.hypot(h);
    let total_len = path_length(raw);
    if diag < 18.0 || total_len < 16.0 {
        return RecognizedShape::Ink;
    }

    let first = raw[0];
    let last = *raw.last().unwrap();
    let chord = pt_dist(first, last);

    // 1. Single-stroke Arrow detection: straight shaft followed by a sharp turnaround hook near the tip.
    if raw.len() >= 6 && chord >= 24.0 {
        let sample = resample_polyline(raw, 48);
        // Find the sharpest turnaround in the final 42% of the stroke.
        let search_start = (sample.len() * 58) / 100;
        let mut best_tip: Option<(usize, f32)> = None;
        for i in search_start.max(4)..sample.len().saturating_sub(2) {
            let v1 = [sample[i][0] - sample[i - 3][0], sample[i][1] - sample[i - 3][1]];
            let v2 = [sample[i + 2][0] - sample[i][0], sample[i + 2][1] - sample[i][1]];
            let l1 = v1[0].hypot(v1[1]);
            let l2 = v2[0].hypot(v2[1]);
            if l1 > 4.0 && l2 > 4.0 {
                let cos_a = ((v1[0] * v2[0] + v1[1] * v2[1]) / (l1 * l2)).clamp(-1.0, 1.0);
                // Reversing direction (angle > ~115° -> cos < -0.42).
                if cos_a < -0.42 && best_tip.is_none_or(|(_, best_cos)| cos_a < best_cos) {
                    best_tip = Some((i, cos_a));
                }
            }
        }
        if let Some((tip_i, _)) = best_tip {
            let shaft = &sample[..=tip_i];
            let tail = &sample[tip_i..];
            let tip = sample[tip_i];
            let shaft_chord = pt_dist(first, tip);
            let shaft_len = path_length(shaft);
            let tail_len = path_length(tail);
            if shaft_chord >= 28.0
                && shaft_len / shaft_chord <= 1.24
                && tail_len >= shaft_chord * 0.08
                && tail_len <= shaft_chord * 0.55
            {
                let max_dev = shaft
                    .iter()
                    .map(|&p| pt_to_seg_dist(p, first, tip))
                    .fold(0.0f32, f32::max);
                if max_dev <= (shaft_chord * 0.11).max(7.0) {
                    return RecognizedShape::Line {
                        points: vec![first, tip],
                        closed: false,
                        arrow: true,
                    };
                }
            }
        }
    }

    // 2. Straight Line detection.
    if chord >= 20.0 && total_len / chord <= 1.18 {
        let max_dev = raw
            .iter()
            .map(|&p| pt_to_seg_dist(p, first, last))
            .fold(0.0f32, f32::max);
        if max_dev <= (chord * 0.085).max(6.0) {
            return RecognizedShape::Line {
                points: vec![first, last],
                closed: false,
                arrow: false,
            };
        }
    }

    // 3. Closed shape detection (handles slight overshoot past start vertex).
    let resampled = resample_polyline(raw, 64);
    let n = resampled.len();
    let mut close_i = 0usize;
    let mut close_j = n - 1;
    let mut min_gap = pt_dist(resampled[0], resampled[n - 1]);
    let head_lim = (n / 5).max(2);
    let tail_start = n.saturating_sub((n / 5).max(2));
    for i in 0..head_lim {
        for j in tail_start..n {
            if j > i + n / 2 {
                let g = pt_dist(resampled[i], resampled[j]);
                if g < min_gap {
                    min_gap = g;
                    close_i = i;
                    close_j = j;
                }
            }
        }
    }
    let is_closed = min_gap <= (diag * 0.30).max(20.0) && total_len >= diag * 1.70 && w >= 18.0 && h >= 18.0;
    if is_closed {
        let loop_pts = &resampled[close_i..=close_j];
        if loop_pts.len() >= 8 && polygon_area_abs(loop_pts) / (w * h) >= 0.18 {
            let mut lx0 = f32::INFINITY;
            let mut ly0 = f32::INFINITY;
            let mut lx1 = f32::NEG_INFINITY;
            let mut ly1 = f32::NEG_INFINITY;
            for p in loop_pts {
                lx0 = lx0.min(p[0]);
                ly0 = ly0.min(p[1]);
                lx1 = lx1.max(p[0]);
                ly1 = ly1.max(p[1]);
            }
            let lw = (lx1 - lx0).max(18.0);
            let lh = (ly1 - ly0).max(18.0);
            let ldiag = lw.hypot(lh);
            let cx = (lx0 + lx1) * 0.5;
            let cy = (ly0 + ly1) * 0.5;
            let rx = lw * 0.5;
            let ry = lh * 0.5;
            let fill_ratio = polygon_area_abs(loop_pts) / (lw * lh);

            // Normalized perimeter fit errors (0 = exact match).
            let rect_poly = [[lx0, ly0], [lx1, ly0], [lx1, ly1], [lx0, ly1]];
            let diam_poly = [[cx, ly0], [lx1, cy], [cx, ly1], [lx0, cy]];
            let err_rect = mean_dist_to_poly_edges(loop_pts, &rect_poly, true) / ldiag;
            let err_diam = mean_dist_to_poly_edges(loop_pts, &diam_poly, true) / ldiag;
            let err_ellipse = {
                let mut sum = 0.0f32;
                for &p in loop_pts {
                    let nx = (p[0] - cx) / rx.max(1.0);
                    let ny = (p[1] - cy) / ry.max(1.0);
                    let r = nx.hypot(ny);
                    let d = if r > 1e-4 {
                        let ex = cx + (p[0] - cx) / r;
                        let ey = cy + (p[1] - cy) / r;
                        pt_dist(p, [ex, ey])
                    } else {
                        rx.min(ry)
                    };
                    sum += d;
                }
                (sum / loop_pts.len() as f32) / ldiag
            };

            // RDP simplify the closed loop for triangle / custom polygon detection.
            let mut closed_loop = loop_pts.to_vec();
            closed_loop.push(loop_pts[0]);
            let mut rdp = rdp_simplify(&closed_loop, ldiag * 0.068);
            if rdp.len() >= 2 && pt_dist(rdp[0], *rdp.last().unwrap()) < ldiag * 0.14 {
                rdp.pop();
            }
            // Collapse nearly-collinear vertices (exterior angle < 22°).
            let mut changed = true;
            while changed && rdp.len() > 3 {
                changed = false;
                for i in 0..rdp.len() {
                    let prev = rdp[(i + rdp.len() - 1) % rdp.len()];
                    let cur = rdp[i];
                    let next = rdp[(i + 1) % rdp.len()];
                    let v1 = [cur[0] - prev[0], cur[1] - prev[1]];
                    let v2 = [next[0] - cur[0], next[1] - cur[1]];
                    let l1 = v1[0].hypot(v1[1]);
                    let l2 = v2[0].hypot(v2[1]);
                    if l1 < ldiag * 0.08 || l2 < ldiag * 0.08 {
                        rdp.remove(i);
                        changed = true;
                        break;
                    }
                    let cos_a = ((v1[0] * v2[0] + v1[1] * v2[1]) / (l1 * l2)).clamp(-1.0, 1.0);
                    if cos_a > 0.927 {
                        rdp.remove(i);
                        changed = true;
                        break;
                    }
                }
            }

            // Triangle check: 3 sharp vertices with low edge error and triangle-like area ratio.
            if rdp.len() == 3 {
                let err_tri = mean_dist_to_poly_edges(loop_pts, &rdp, true) / ldiag;
                if err_tri < 0.065 && err_tri <= err_ellipse * 0.92 && (0.25..=0.68).contains(&fill_ratio) {
                    return RecognizedShape::Line {
                        points: rdp,
                        closed: true,
                        arrow: false,
                    };
                }
            }

            // Compare Diamond, Rectangle/Square, and Ellipse/Circle.
            let best_prim = err_diam.min(err_rect).min(err_ellipse);
            if best_prim < 0.088 {
                if err_diam <= err_rect * 0.96 && err_diam <= err_ellipse * 0.96 && fill_ratio < 0.68 {
                    return RecognizedShape::Diamond { x: lx0, y: ly0, w: lw, h: lh };
                }
                let aspect = lw / lh;
                if err_rect <= err_ellipse * 1.02 && fill_ratio >= 0.78 {
                    let (rw, rh) = if (0.86..=1.16).contains(&aspect) {
                        let s = (lw + lh) * 0.5;
                        (s, s)
                    } else {
                        (lw, lh)
                    };
                    return RecognizedShape::Rect {
                        x: cx - rw * 0.5,
                        y: cy - rh * 0.5,
                        w: rw,
                        h: rh,
                    };
                }
                if err_ellipse < 0.088 {
                    let (ew, eh) = if (0.86..=1.16).contains(&aspect) {
                        let s = (lw + lh) * 0.5;
                        (s, s)
                    } else {
                        (lw, lh)
                    };
                    return RecognizedShape::Ellipse {
                        x: cx - ew * 0.5,
                        y: cy - eh * 0.5,
                        w: ew,
                        h: eh,
                    };
                }
            }

            // Custom closed polygon (pentagon, hexagon, star/L-shape, etc. 3..=8 vertices).
            if (3..=8).contains(&rdp.len()) {
                let err_poly = mean_dist_to_poly_edges(loop_pts, &rdp, true) / ldiag;
                if err_poly < 0.052 {
                    return RecognizedShape::Line {
                        points: rdp,
                        closed: true,
                        arrow: false,
                    };
                }
            }
        }
    }

    // 4. Open multi-segment polyline (crisp angular corners, 3..=7 vertices).
    let rdp_open = rdp_simplify(&resampled, diag * 0.055);
    if (3..=7).contains(&rdp_open.len()) {
        let all_long = rdp_open.windows(2).all(|seg| pt_dist(seg[0], seg[1]) >= 18.0);
        let err_open = mean_dist_to_poly_edges(&resampled, &rdp_open, false) / diag;
        // Require at least one distinct corner (< 145°) so smooth curves fall back to ink.
        let has_corner = rdp_open.windows(3).any(|tri| {
            let v1 = [tri[1][0] - tri[0][0], tri[1][1] - tri[0][1]];
            let v2 = [tri[2][0] - tri[1][0], tri[2][1] - tri[1][1]];
            let l1 = v1[0].hypot(v1[1]);
            let l2 = v2[0].hypot(v2[1]);
            l1 > 1.0 && l2 > 1.0 && ((v1[0] * v2[0] + v1[1] * v2[1]) / (l1 * l2)) < 0.82
        });
        if all_long && has_corner && err_open < 0.036 {
            return RecognizedShape::Line {
                points: rdp_open,
                closed: false,
                arrow: false,
            };
        }
    }

    RecognizedShape::Ink
}

/// Cached miniature rectangle for a nested `type: "canvas"` card (`S18`).
#[derive(Clone, Debug)]
pub struct NestedMiniRect {
    pub rect: [f32; 4],
    pub is_group: bool,
    pub sticky_color: Option<String>,
}

/// Which connection port side a line drag originates from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortSide {
    N,
    E,
    S,
    W,
}

/// Layer visibility toggles in the right-panel `Show` list (`Threads.dc.html`).
#[derive(Clone, Copy, Debug)]
pub struct CanvasShow {
    pub drawn_lines: bool,
    pub lifted_blocks: bool,
    pub shapes_stickies: bool,
}

impl Default for CanvasShow {
    fn default() -> Self {
        Self {
            drawn_lines: true,
            lifted_blocks: true,
            shapes_stickies: true,
        }
    }
}

/// Per-canvas viewport camera (`pan` in screen px of world origin `(0, 0)`, `zoom` scale factor).
#[derive(Clone, Copy, Debug)]
pub struct CanvasCamera {
    pub pan: [f32; 2],
    pub zoom: f32,
    pub fitted: bool,
}

impl Default for CanvasCamera {
    fn default() -> Self {
        Self { pan: [80.0, 60.0], zoom: 1.0, fitted: false }
    }
}

impl CanvasCamera {
    pub fn as_2d(self) -> crate::viewport::Camera2D {
        crate::viewport::Camera2D::new(self.pan, self.zoom)
    }

    pub fn from_2d(c: crate::viewport::Camera2D, fitted: bool) -> Self {
        Self { pan: c.pan, zoom: c.zoom, fitted }
    }
}

/// Excalidraw-style font family option stored in `props["font"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CanvasFont {
    Hand,
    Sans,
    Serif,
    Mono,
}

impl CanvasFont {
    pub fn default_for_node(node: &CanvasNode) -> Self {
        match node.kind.as_str() {
            "text" | "shape" => Self::Hand,
            _ => Self::Sans,
        }
    }

    pub fn from_node(node: &CanvasNode) -> Self {
        match node.prop_str("font") {
            Some("hand") | Some("excalifont") => Self::Hand,
            Some("sans") => Self::Sans,
            Some("serif") => Self::Serif,
            Some("mono") => Self::Mono,
            _ => Self::default_for_node(node),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Hand => "hand",
            Self::Sans => "sans",
            Self::Serif => "serif",
            Self::Mono => "mono",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hand => "Excalifont",
            Self::Sans => "Sans",
            Self::Serif => "Serif",
            Self::Mono => "Mono",
        }
    }

    pub fn fmt_key(self) -> &'static str {
        match self {
            Self::Hand => "canvas-fmt-font-hand",
            Self::Sans => "canvas-fmt-font-sans",
            Self::Serif => "canvas-fmt-font-serif",
            Self::Mono => "canvas-fmt-font-mono",
        }
    }
}

macro_rules! canvas_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($var:ident => ($id:literal, $label:literal)),+ $(,)?
        }
        default = $def:ident;
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($var,)+ }

        impl $name {
            pub fn from_id(id: Option<&str>) -> Self {
                match id {
                    $(Some($id) => Self::$var,)+
                    _ => Self::$def,
                }
            }
            pub fn id(self) -> &'static str {
                match self { $(Self::$var => $id,)+ }
            }
            pub fn label(self) -> &'static str {
                match self { $(Self::$var => $label,)+ }
            }
        }
    };
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($var:ident => ($id:literal, $label:literal, $key:literal)),+ $(,)?
        }
        default = $def:ident;
    ) => {
        canvas_enum! {
            $(#[$meta])*
            pub enum $name {
                $($var => ($id, $label),)+
            }
            default = $def;
        }

        impl $name {
            pub fn fmt_key(self) -> &'static str {
                match self { $(Self::$var => $key,)+ }
            }
        }
    };
}

canvas_enum! {
    /// Excalidraw-style font size step stored in `props["fontSize"]` (`S=16, M=20, L=28, XL=36`).
    pub enum CanvasFontSize {
        Sm => ("sm", "S", "canvas-fmt-size-sm"),
        Md => ("md", "M", "canvas-fmt-size-md"),
        Lg => ("lg", "L", "canvas-fmt-size-lg"),
        Xl => ("xl", "XL", "canvas-fmt-size-xl"),
    }
    default = Md;
}

impl CanvasFontSize {
    pub const ALL: [Self; 4] = [Self::Sm, Self::Md, Self::Lg, Self::Xl];

    pub fn nearest(px: f32) -> Self {
        if px < 18.0 { Self::Sm } else if px < 24.0 { Self::Md } else if px < 32.0 { Self::Lg } else { Self::Xl }
    }

    pub fn px(self) -> f32 {
        match self { Self::Sm => 16.0, Self::Md => 20.0, Self::Lg => 28.0, Self::Xl => 36.0 }
    }
}

canvas_enum! {
    /// Excalidraw-style text / stroke color stored in `props["textColor"]`.
    pub enum CanvasInkColor {
        Default => ("default", "Default"),
        Accent => ("accent", "Accent"),
        Red => ("red", "Red"),
        Orange => ("orange", "Orange"),
        Green => ("green", "Green"),
        Blue => ("blue", "Blue"),
        Purple => ("purple", "Purple"),
        Muted => ("muted", "Muted"),
    }
    default = Default;
}

impl CanvasInkColor {
    pub const ALL: [Self; 8] = [
        Self::Default, Self::Accent, Self::Red, Self::Orange,
        Self::Green, Self::Blue, Self::Purple, Self::Muted,
    ];

    pub fn name(self) -> &'static str { self.label() }
}

/// Excalidraw-style background fill stored in `props["color"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CanvasFillColor {
    Transparent,
    Surface,
    Sand,
    Sage,
    Sky,
    Blush,
    Lavender,
}

impl CanvasFillColor {
    pub const ALL: [Self; 7] = [
        Self::Transparent, Self::Surface, Self::Sand, Self::Sage,
        Self::Sky, Self::Blush, Self::Lavender,
    ];

    pub fn from_node(node: &CanvasNode) -> Self {
        match node.prop_str("color") {
            Some("transparent") | Some("none") => Self::Transparent,
            Some("surface") => Self::Surface,
            Some("sand") => Self::Sand,
            Some("sage") => Self::Sage,
            Some("sky") => Self::Sky,
            Some("blush") => Self::Blush,
            Some("lavender") => Self::Lavender,
            _ if node.kind == "text" && node.prop_bool("sticky") == Some(true) => Self::Sand,
            _ if node.kind == "text" => Self::Transparent,
            _ => Self::Surface,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Transparent => "transparent",
            Self::Surface => "surface",
            Self::Sand => "sand",
            Self::Sage => "sage",
            Self::Sky => "sky",
            Self::Blush => "blush",
            Self::Lavender => "lavender",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Transparent => "Transparent",
            Self::Surface => "Card surface",
            Self::Sand => "Sand",
            Self::Sage => "Sage",
            Self::Sky => "Sky",
            Self::Blush => "Blush",
            Self::Lavender => "Lavender",
        }
    }
}

canvas_enum! {
    /// Excalidraw-style stroke width step stored in `props["strokeWidth"]`.
    pub enum CanvasStrokeWidth {
        Thin => ("thin", "Thin", "canvas-fmt-stroke-thin"),
        Bold => ("bold", "Bold", "canvas-fmt-stroke-bold"),
        Extra => ("extra", "Extra", "canvas-fmt-stroke-extra"),
    }
    default = Thin;
}

impl CanvasStrokeWidth {
    pub fn px(self) -> f32 {
        match self { Self::Thin => 1.5, Self::Bold => 2.5, Self::Extra => 4.0 }
    }
    pub fn ink_px(self) -> f32 {
        match self { Self::Thin => 2.2, Self::Bold => 3.6, Self::Extra => 5.5 }
    }
}

/// Excalidraw-style shape fill pattern stored in `props["fillStyle"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CanvasFillStyle {
    Hachure,
    CrossHatch,
    Solid,
}

impl CanvasFillStyle {
    pub fn from_id(id: Option<&str>, default_hachure: bool) -> Self {
        match id {
            Some("hachure") => Self::Hachure,
            Some("cross-hatch") => Self::CrossHatch,
            Some("solid") => Self::Solid,
            _ if default_hachure => Self::Hachure,
            _ => Self::Solid,
        }
    }

    pub fn id(self) -> &'static str {
        match self { Self::Hachure => "hachure", Self::CrossHatch => "cross-hatch", Self::Solid => "solid" }
    }

    pub fn label(self) -> &'static str {
        match self { Self::Hachure => "Hachure", Self::CrossHatch => "Cross-hatch", Self::Solid => "Solid" }
    }

    pub fn fmt_key(self) -> &'static str {
        match self {
            Self::Hachure => "canvas-fmt-fillstyle-hachure",
            Self::CrossHatch => "canvas-fmt-fillstyle-cross",
            Self::Solid => "canvas-fmt-fillstyle-solid",
        }
    }
}

canvas_enum! {
    /// Excalidraw-style stroke dash pattern stored in `props["strokeStyle"]`.
    pub enum CanvasStrokeStyle {
        Solid => ("solid", "Solid", "canvas-fmt-strokestyle-solid"),
        Dashed => ("dashed", "Dashed", "canvas-fmt-strokestyle-dashed"),
        Dotted => ("dotted", "Dotted", "canvas-fmt-strokestyle-dotted"),
    }
    default = Solid;
}

/// Excalidraw-style sloppiness / hand-drawn roughness stored in `props["roughness"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CanvasRoughness {
    Architect,
    Artist,
    Cartoonist,
}

impl CanvasRoughness {
    pub fn from_id(id: Option<&str>, default_sketchy: bool) -> Self {
        match id {
            Some("architect" | "0") => Self::Architect,
            Some("artist" | "1") => Self::Artist,
            Some("cartoonist" | "2") => Self::Cartoonist,
            _ if default_sketchy => Self::Artist,
            _ => Self::Architect,
        }
    }

    pub fn id(self) -> &'static str {
        match self { Self::Architect => "architect", Self::Artist => "artist", Self::Cartoonist => "cartoonist" }
    }

    pub fn label(self) -> &'static str {
        match self { Self::Architect => "Architect", Self::Artist => "Artist", Self::Cartoonist => "Cartoonist" }
    }

    pub fn factor(self) -> f32 {
        match self { Self::Architect => 0.0, Self::Artist => 1.0, Self::Cartoonist => 2.1 }
    }

    pub fn fmt_key(self) -> &'static str {
        match self {
            Self::Architect => "canvas-fmt-rough-architect",
            Self::Artist => "canvas-fmt-rough-artist",
            Self::Cartoonist => "canvas-fmt-rough-cartoonist",
        }
    }
}

canvas_enum! {
    /// Excalidraw-style corner edges stored in `props["edges"]`.
    pub enum CanvasEdges {
        Sharp => ("sharp", "Sharp", "canvas-fmt-edges-sharp"),
        Round => ("round", "Round", "canvas-fmt-edges-round"),
    }
    default = Round;
}

/// Excalidraw-style horizontal text alignment stored in `props["textAlign"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CanvasTextAlign {
    Left,
    Center,
    Right,
}

impl CanvasTextAlign {
    pub fn from_node(node: &CanvasNode) -> Self {
        match node.prop_str("textAlign") {
            Some("left") => Self::Left,
            Some("center") => Self::Center,
            Some("right") => Self::Right,
            _ if node.kind == "shape" => Self::Center,
            _ => Self::Left,
        }
    }

    pub fn id(self) -> &'static str {
        match self { Self::Left => "left", Self::Center => "center", Self::Right => "right" }
    }

    pub fn label(self) -> &'static str {
        match self { Self::Left => "Left", Self::Center => "Center", Self::Right => "Right" }
    }

    pub fn fmt_key(self) -> &'static str {
        match self {
            Self::Left => "canvas-fmt-align-left",
            Self::Center => "canvas-fmt-align-center",
            Self::Right => "canvas-fmt-align-right",
        }
    }
}

canvas_enum! {
    /// Excalidraw-style connector routing type stored in `edge.props["arrowType"]`.
    pub enum CanvasArrowType {
        Sharp => ("sharp", "Sharp arrow", "canvas-fmt-arrow-sharp"),
        Curved => ("curved", "Curved arrow", "canvas-fmt-arrow-curved"),
        Elbow => ("elbow", "Elbow arrow", "canvas-fmt-arrow-elbow"),
    }
    default = Curved;
}

/// Excalidraw-style arrowhead shape stored in `edge.props["startHead"]` / `edge.props["endHead"]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CanvasArrowhead {
    None,
    Arrow,
    Dot,
    Bar,
}

impl CanvasArrowhead {
    pub fn from_id(id: Option<&str>, default_arrow: bool) -> Self {
        match id {
            Some("none") => Self::None,
            Some("arrow") => Self::Arrow,
            Some("dot") => Self::Dot,
            Some("bar") => Self::Bar,
            _ if default_arrow => Self::Arrow,
            _ => Self::None,
        }
    }

    pub fn id(self) -> &'static str {
        match self { Self::None => "none", Self::Arrow => "arrow", Self::Dot => "dot", Self::Bar => "bar" }
    }

    pub fn label(self) -> &'static str {
        match self { Self::None => "None", Self::Arrow => "Arrow", Self::Dot => "Dot", Self::Bar => "Bar" }
    }

    pub fn next(self) -> Self {
        match self { Self::None => Self::Arrow, Self::Arrow => Self::Dot, Self::Dot => Self::Bar, Self::Bar => Self::None }
    }
}

/// Resolved formatting properties for a canvas edge / connector arrow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasEdgeStyle {
    pub color: CanvasInkColor,
    pub stroke_width: CanvasStrokeWidth,
    pub stroke_style: CanvasStrokeStyle,
    pub roughness: CanvasRoughness,
    pub arrow_type: CanvasArrowType,
    pub start_head: CanvasArrowhead,
    pub end_head: CanvasArrowhead,
    pub opacity: u8,
}

impl CanvasEdgeStyle {
    pub fn from_edge(edge: &CanvasEdge, default_sketchy: bool) -> Self {
        let opacity = edge
            .props
            .get("opacity")
            .and_then(|v| v.as_u64())
            .map(|v| v.min(100) as u8)
            .unwrap_or(100);
        Self {
            color: CanvasInkColor::from_id(edge.props.get("color").and_then(|v| v.as_str())),
            stroke_width: CanvasStrokeWidth::from_id(edge.props.get("strokeWidth").and_then(|v| v.as_str())),
            stroke_style: CanvasStrokeStyle::from_id(edge.props.get("strokeStyle").and_then(|v| v.as_str())),
            roughness: CanvasRoughness::from_id(edge.props.get("roughness").and_then(|v| v.as_str()), default_sketchy),
            arrow_type: CanvasArrowType::from_id(edge.props.get("arrowType").and_then(|v| v.as_str())),
            start_head: CanvasArrowhead::from_id(edge.props.get("startHead").and_then(|v| v.as_str()), false),
            end_head: CanvasArrowhead::from_id(edge.props.get("endHead").and_then(|v| v.as_str()), true),
            opacity,
        }
    }
}

/// Resolved formatting properties for any canvas node (text, sticky, note/lifted, shape, ink, group).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasNodeStyle {
    pub font: CanvasFont,
    pub font_explicit: bool,
    pub font_size: CanvasFontSize,
    pub font_size_px: f32,
    pub size_explicit: bool,
    pub text_color: CanvasInkColor,
    pub fill_color: CanvasFillColor,
    pub fill_style: CanvasFillStyle,
    pub stroke_width: CanvasStrokeWidth,
    pub stroke_style: CanvasStrokeStyle,
    pub roughness: CanvasRoughness,
    pub roughness_explicit: bool,
    pub edges: CanvasEdges,
    pub text_align: CanvasTextAlign,
    pub opacity: u8,
    pub framed: bool,
}

impl CanvasNodeStyle {
    pub fn from_node(node: &CanvasNode) -> Self {
        Self::from_node_with_sketchy(node, true)
    }

    pub fn from_node_with_sketchy(node: &CanvasNode, default_sketchy: bool) -> Self {
        let is_sticky = node.kind == "text" && node.prop_bool("sticky") == Some(true);
        let framed = match node.kind.as_str() {
            "shape" | "ink" => false,
            "text" if !is_sticky => node.prop_bool("frame") == Some(true),
            _ => node.prop_bool("frame") != Some(false),
        };
        let custom_px = node
            .prop_f64("fontSizePx")
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v as f32).clamp(8.0, 144.0));
        let preset_size = CanvasFontSize::from_id(node.prop_str("fontSize"));
        let font_size_px = custom_px.unwrap_or_else(|| preset_size.px());
        let font_size = custom_px.map(CanvasFontSize::nearest).unwrap_or(preset_size);
        let opacity = node
            .props
            .get("opacity")
            .and_then(|v| v.as_u64())
            .map(|v| v.min(100) as u8)
            .unwrap_or(100);
        let default_hachure = node.kind == "shape" && default_sketchy;
        Self {
            font: CanvasFont::from_node(node),
            font_explicit: node.prop_str("font").is_some(),
            font_size,
            font_size_px,
            size_explicit: node.prop_str("fontSize").is_some() || custom_px.is_some(),
            text_color: CanvasInkColor::from_id(node.prop_str("textColor")),
            fill_color: CanvasFillColor::from_node(node),
            fill_style: CanvasFillStyle::from_id(node.prop_str("fillStyle"), default_hachure),
            stroke_width: CanvasStrokeWidth::from_id(node.prop_str("strokeWidth")),
            stroke_style: CanvasStrokeStyle::from_id(node.prop_str("strokeStyle")),
            roughness: CanvasRoughness::from_id(node.prop_str("roughness"), default_sketchy),
            roughness_explicit: node.prop_str("roughness").is_some(),
            edges: CanvasEdges::from_id(node.prop_str("edges")),
            text_align: CanvasTextAlign::from_node(node),
            opacity,
            framed,
        }
    }

    /// True when `node` supports formatting controls in the Excalidraw-style right sidebar.
    pub fn is_formattable(node: &CanvasNode) -> bool {
        matches!(node.kind.as_str(), "text" | "file" | "shape" | "ink" | "scene" | "link")
    }
}

/// Which resize handle is being dragged on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeHandle {
    Nw,
    Ne,
    Se,
    Sw,
}

/// Alignment snap guide drawn in world coordinates while dragging/resizing a card.
#[derive(Clone, Copy, Debug)]
pub struct SnapGuide {
    pub vertical: bool,
    pub at: f32,
    pub lo: f32,
    pub hi: f32,
}

/// Active pointer drag gesture on the canvas.
/// Which endpoint of a connecting line (`CanvasEdge`) is being dragged to reconnect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeEnd {
    From,
    To,
}

#[derive(Clone, Debug)]
pub enum CanvasDrag {
    Pan {
        last: [f32; 2],
    },
    Marquee {
        start: [f32; 2],
        cur: [f32; 2],
        base: Vec<String>,
    },
    Move {
        start_world: [f32; 2],
        origins: Vec<(String, [f32; 2])>,
        before: CanvasDoc,
        moved: bool,
    },
    Resize {
        id: String,
        handle: ResizeHandle,
        start_world: [f32; 2],
        orig: [f32; 4],
        orig_font_px: Option<f32>,
        orig_points: Option<Vec<[f32; 2]>>,
        before: CanvasDoc,
        moved: bool,
    },
    Connect {
        from: String,
        from_world: [f32; 2],
        cur_world: [f32; 2],
        hover_target: Option<String>,
    },
    /// Dragging either endpoint (`From` or `To`) of a selected connecting line to reconnect it.
    ReconnectEdge {
        edge_id: String,
        end: EdgeEnd,
        fixed_node: String,
        anchor_world: [f32; 2],
        cur_world: [f32; 2],
        hover_target: Option<String>,
        before: CanvasDoc,
    },
    Pen {
        points: Vec<[f32; 2]>,
    },
    AutoShape {
        points: Vec<[f32; 2]>,
    },
    Shape {
        kind: &'static str,
        start_world: [f32; 2],
        cur_world: [f32; 2],
    },
    /// Press-vs-drag detector for `CanvasTool::Line`: dragging > 6 pt creates a 2-point line,
    /// while clicking without dragging starts multi-point polyline placement (`line_draft`).
    LineDrag {
        start_world: [f32; 2],
        cur_world: [f32; 2],
        dragging: bool,
    },
    /// Dragging a vertex handle inside `editing_line` (Excalidraw Line Editor).
    LinePoint {
        node_id: String,
        index: usize,
        before: CanvasDoc,
        moved: bool,
    },
}

/// One atomic entry in a canvas's unified undo/redo history: may restore the canvas document,
/// one or more modified notes (`(rel, previous_text)`), or both together in one step (M5–M7).
#[derive(Clone, Debug)]
pub struct UndoStep {
    pub canvas: Option<CanvasDoc>,
    pub notes: Vec<(String, String)>,
}

#[derive(Default)]
struct CanvasHistory {
    undo: Vec<UndoStep>,
    redo: Vec<UndoStep>,
    /// Timestamp & note path of the last typing-coalesced note-only step.
    last_typing: Option<(String, f64)>,
}

/// Active Peek (`Space`) or Open-beside (`Ctrl+Enter`) view mounted over/beside a canvas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasSideView {
    pub node_id: String,
    pub file: String,
    pub mode: Mode,
    pub layout: Option<ViewLayout>,
}

/// Active WYSIWYM editing session for a lifted block/section card (`M8`, `N2`, `N3`):
/// confines caret/navigation/deletion strictly to `range` and never rebinds to a different kind.
#[derive(Clone, Debug)]
pub struct LiftedEditSession {
    pub card_id: String,
    pub before_canvas: CanvasDoc,
    pub rel: String,
    pub before_note: String,
    pub range: std::ops::Range<usize>,
    pub orig_kind: String,
    pub multi: bool,
}

/// Which formatting option sub-minibar is open on the floating canvas format `mini_bar`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasFormatSub {
    Color,
    Fill,
    Font,
    Style,
    More,
}

/// Link extracted from a note block, map node, or board card for `"Open on canvas"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanvasLinkTarget {
    Wiki(String),
    Url(String),
}

/// Extracts unique wikilinks (`[[Target]]`) and Markdown links (`[label](target)`) from Markdown
/// text in source order, returning `(display_label, CanvasLinkTarget)` pairs.
pub fn extract_markdown_links(markdown: &str) -> Vec<(String, CanvasLinkTarget)> {
    let mut out: Vec<(String, CanvasLinkTarget)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for line in markdown.lines() {
        for (tok, range) in md::inline_tokens(line) {
            let raw = &line[range];
            match tok {
                md::Tok::Wiki => {
                    let inner = raw.trim_start_matches("[[").trim_end_matches("]]");
                    let (target, _) = md::wiki_parts(inner);
                    let t = target.trim();
                    if t.is_empty() {
                        continue;
                    }
                    let key = format!("wiki:{}", t.to_ascii_lowercase());
                    if seen.insert(key) {
                        out.push((t.to_string(), CanvasLinkTarget::Wiki(inner.to_string())));
                    }
                }
                md::Tok::Link => {
                    if let Some(mid) = raw.find("](")
                        && raw.ends_with(')')
                    {
                        let label = raw[1..mid].trim();
                        let dest = raw[mid + 2..raw.len() - 1].trim();
                        let dest = dest.trim_start_matches('<').trim_end_matches('>');
                        if dest.is_empty() || dest.starts_with('#') {
                            continue;
                        }
                        if dest.starts_with("http://") || dest.starts_with("https://") {
                            let key = format!("url:{dest}");
                            if seen.insert(key) {
                                let shown = if label.is_empty() { dest } else { label };
                                out.push((shown.to_string(), CanvasLinkTarget::Url(dest.to_string())));
                            }
                        } else if is_note_path(dest) {
                            let stem = md::base(dest);
                            let key = format!("wiki:{}", stem.to_ascii_lowercase());
                            if seen.insert(key) {
                                let shown = if label.is_empty() { stem } else { label };
                                out.push((shown.to_string(), CanvasLinkTarget::Wiki(dest.to_string())));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Z-order layer operations on selected canvas cards or groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasLayerOp {
    ToBack,
    Backward,
    Forward,
    ToFront,
}

/// Active path playback session (`Ctrl+Shift+P`, Stage 8).
#[derive(Clone, Debug)]
pub struct CanvasPlay {
    pub steps: Vec<String>,
    pub idx: usize,
    pub saved_cam: CanvasCamera,
}

type NestedMiniCache = HashMap<(u64, u64, String), Option<Vec<NestedMiniRect>>>;
type BlocksCache = HashMap<(u64, u64, String), Rc<Vec<canvas::IndexedBlock>>>;

/// Runtime state for canvas mode on `App`.
pub struct CanvasState {
    /// Vault-relative path of the canvas currently loaded in `doc` / `parse_error`.
    pub loaded_path: Option<String>,
    /// Raw text snapshot last parsed so external edits re-parse cleanly.
    pub loaded_raw: String,
    /// Parsed document for the active canvas, or `None` if unparseable or none open.
    pub doc: Option<CanvasDoc>,
    /// Parse error for an unreadable `.canvas` file: opens read-only and is NEVER overwritten.
    pub parse_error: Option<CanvasParseError>,
    /// Whether the right panel (`Show` / `Nearby` / `Path reads as`) is open on a canvas tab.
    pub panel_open: bool,

    /// Per-canvas camera (`canvas_rel -> CanvasCamera`).
    pub cameras: HashMap<String, CanvasCamera>,
    /// GPU live pan & zoom for the active canvas world plane, overview frame, and zoom HUD (`N1`).
    pub live_pan: Live<[f32; 2]>,
    pub live_zoom: Live<f32>,
    pub live_ov_rect: Live<[f32; 4]>,
    pub live_zoom_pct: rune::LiveText,
    /// GPU live position `[x, y]` of the floating selection formatting `mini_bar`, updated in
    /// lockstep with `live_pan` and `live_zoom` in `sync_canvas_live`.
    pub live_fmt_pos: Live<[f32; 2]>,
    /// Whether `canvas-zoom-reset` was built disabled (`pct == 100`) on the last view pass.
    pub built_zoom_is_100: Cell<bool>,
    /// Cached overview projection `[x0, y0, ox, oy, scale, w, h]` used to update `live_ov_rect` during pan/zoom.
    pub ov_xform: Cell<Option<[f32; 7]>>,
    /// Cached world bounds & size `[min_x, min_y, max_x, max_y, stack_w, total_h, flip_top]` for
    /// `live_fmt_pos` updates during GPU pan/zoom.
    pub fmt_anchor: Cell<Option<[f32; 7]>>,
    /// World bounds `[x0, y0, x1, y1]` for which the current card list was built (when `nodes.len() > 48`).
    pub cull_bounds: Cell<Option<[f32; 4]>>,
    /// Last laid-out window rect `[x, y, w, h]` of `"canvas-stage"`.
    pub stage_rect: Cell<[f32; 4]>,
    /// True once `"canvas-stage"` has reported a real layout rect (distinguishes estimated from measured).
    pub stage_measured: Cell<bool>,

    /// Active toolbar tool (`V` Select, `H` Hand, `C` Connect).
    pub tool: CanvasTool,
    /// Right-panel `Show` layer toggles.
    pub show: CanvasShow,
    /// When enabled, arrow/Tab navigation automatically fits and centers the focused object(s).
    pub autofit: bool,
    /// Selected node IDs (in selection order; last is primary).
    pub selected: Vec<String>,
    /// Selected drawn edge ID (when clicking anywhere along a connecting line or its label).
    pub selected_edge: Option<String>,
    /// Drawn edge currently under the pointer (for cursor and hover feedback).
    pub hovered_edge: Option<String>,
    /// Last pointer window coordinates on the canvas stage (used by stage double-click hit-test).
    pub last_pointer: Option<[f32; 2]>,
    /// First picked card when using `CanvasTool::Connect` (`C`).
    pub connect_from: Option<String>,
    /// Pending source node ID when dragging a line into empty space and picking "Insert existing note…".
    pub pending_connect_from: Option<String>,
    /// Target world point for the next palette insert (used by connect-drop `"Existing note…"`).
    pub pending_insert_world: Option<[f32; 2]>,
    /// Stack of entered group IDs (`Enter` / double-click on a group steps inside; `Esc` pops one level).
    pub group_scope: Vec<String>,
    /// Node ID currently stepped into (`Enter` / double-click): wheel & clicks go to its live view.
    pub stepped_in: Option<String>,
    /// Modal Peek overlay (`Space` on a selected note card).
    pub peek: Option<CanvasSideView>,
    /// Docked Open-beside split pane (`Ctrl+Enter` on a selected note card).
    pub beside: Option<CanvasSideView>,
    /// Active path playback session (`Ctrl+Shift+P`).
    pub play: Option<CanvasPlay>,
    /// Parent canvas breadcrumb stack when zoomed/stepped inside a nested `type: "canvas"` card.
    pub canvas_stack: Vec<(String, CanvasCamera)>,
    /// Active inline text editor for a `type: "text"` card `(node_id, edit, before_doc)`.
    pub editing_text: Option<(String, TextEdit, CanvasDoc)>,
    /// Active inline edge label editor `(edge_id, edit, before_doc)`.
    pub editing_edge: Option<(String, TextEdit, CanvasDoc)>,
    /// Active multi-point line / polygon being placed with `CanvasTool::Line`.
    pub line_draft: Option<CanvasLineDraft>,
    /// Active Excalidraw-style Line Editor (`Ctrl+Enter` or double-click on a line/polygon).
    pub editing_line: Option<LineEditSession>,
    /// Active WYSIWYM editing session for a lifted block/section card (`M8`, `N2`, `N3`).
    pub lifted_edit_session: Option<LiftedEditSession>,
    /// Card id added via Shift+mouse-down during `canvas_card_drag` so the matching `on_press`
    /// does not immediately toggle it back off.
    pub shift_added_on_down: Option<String>,
    /// Active pointer drag gesture on the canvas.
    pub drag: Option<CanvasDrag>,
    /// Alignment snap guides visible during move/resize drags.
    pub snap_guides: Vec<SnapGuide>,
    /// Window cursor coordinates while dragging a note from the sidebar over `canvas-stage`.
    pub drop_hover: Option<[f32; 2]>,

    /// Remembered last view & layout for newly placed notes (`SPEC.md` decision 2).
    pub last_view: Mode,
    pub last_layout: Option<ViewLayout>,
    /// Card ID currently being configured in `Layer::Layouts`.
    pub picker_node: Option<String>,
    /// Window-space anchor for the canvas layout picker.
    pub picker_anchor: Option<CanvasPickerAnchor>,

    /// Per-canvas unified undo/redo history.
    history: HashMap<String, CanvasHistory>,
    /// Nesting guard preventing `in_view` auto-undo capture while applying undo/redo or compound
    /// atomic canvas+note mutations.
    pub(crate) suppress_auto_undo: usize,
    /// Set by `canvas_source_undo_in_view` when a mounted Source editor handled `Ctrl+Z`/`Ctrl+Y`
    /// inside `in_view`, telling `in_view` not to record the undone text as a new forward edit.
    pub(crate) undo_handled_in_view: bool,

    /// S4: Floating canvas-wide find bar state (`Ctrl+F`).
    pub find_open: bool,
    pub find_query: TextEdit,
    pub find_hits: Vec<String>,
    pub find_cur: usize,

    /// Shared 2D viewport pan/throw/glide controller (`viewport.rs`).
    pub viewport: crate::viewport::ViewportMotion,
    /// `fitted` flag carried across an active canvas camera glide.
    pub glide_fitted: bool,
    /// Camera saved when auto-zooming in to step into an illegible card, restored on exit.
    pub step_in_return_cam: Option<CanvasCamera>,

    /// S12: Internal canvas clipboard for copying/pasting cards and groups as a unit (`Ctrl+C`/`V`).
    pub clipboard: Option<(Vec<CanvasNode>, Vec<CanvasEdge>)>,
    /// Open formatting option sub-minibar on the floating canvas format `mini_bar`.
    pub format_sub: Option<CanvasFormatSub>,

    /// S20: Hold Space + drag to pan (`on_key_up_capture` clears).
    pub space_held: bool,
    pub space_opened_peek: bool,

    /// S18: Per-frame caches invalidated by `(vault_id, vault_writes, doc_gen)` so builders never
    /// read PDF files, parse nested canvases, index blocks, or scan the vault on every frame.
    pub doc_gen: u64,
    pdf_pages_cache: RefCell<HashMap<(u64, u64, String), Option<usize>>>,
    nested_mini_cache: RefCell<NestedMiniCache>,
    pile_matches_cache: RefCell<HashMap<(u64, u64, String), Vec<String>>>,
    blocks_cache: RefCell<BlocksCache>,
    /// Real laid-out block rects per canvas card in unscaled layout coords (`S3`, `m5`, `MF4`):
    /// `card_id -> (0-based line -> [x, y, w, h])`.
    pub card_block_rects: RefCell<HashMap<String, BTreeMap<usize, [f32; 4]>>>,
    /// Unscaled layout-space origins of each card's `canvas-body:{id}` container (`MF4`).
    pub card_body_origins: RefCell<HashMap<String, [f32; 2]>>,
}

/// Window-space anchor for the canvas card mode & layout picker (`Layer::Layouts`).
#[derive(Clone, Copy, Debug)]
pub enum CanvasPickerAnchor {
    /// Anchor left edge at `[x, y]` (opened beside the card via `L` or card context menu).
    LeftEdge([f32; 2]),
    /// Right-align to `[right_x, y]` (opened from the right-edge `canvas-format-bar`).
    RightEdge([f32; 2]),
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            loaded_path: None,
            loaded_raw: String::new(),
            doc: None,
            parse_error: None,
            panel_open: false,
            cameras: HashMap::new(),
            live_pan: Live::new([80.0, 60.0]),
            live_zoom: Live::new(1.0),
            live_ov_rect: Live::new([0.0, 0.0, 20.0, 14.0]),
            live_zoom_pct: rune::LiveText::new("100%"),
            live_fmt_pos: Live::new([-10000.0, -10000.0]),
            built_zoom_is_100: Cell::new(true),
            ov_xform: Cell::new(None),
            fmt_anchor: Cell::new(None),
            cull_bounds: Cell::new(None),
            stage_rect: Cell::new([0.0, 48.0, 1024.0, 720.0]),
            stage_measured: Cell::new(false),
            tool: CanvasTool::Select,
            show: CanvasShow::default(),
            autofit: false,
            selected: Vec::new(),
            selected_edge: None,
            hovered_edge: None,
            last_pointer: None,
            connect_from: None,
            pending_connect_from: None,
            pending_insert_world: None,
            group_scope: Vec::new(),
            stepped_in: None,
            peek: None,
            beside: None,
            play: None,
            canvas_stack: Vec::new(),
            editing_text: None,
            editing_edge: None,
            line_draft: None,
            editing_line: None,
            lifted_edit_session: None,
            shift_added_on_down: None,
            drag: None,
            snap_guides: Vec::new(),
            drop_hover: None,
            last_view: Mode::Preview,
            last_layout: None,
            picker_node: None,
            picker_anchor: None,
            history: HashMap::new(),
            suppress_auto_undo: 0,
            undo_handled_in_view: false,
            find_open: false,
            find_query: TextEdit::new(""),
            find_hits: Vec::new(),
            find_cur: 0,
            viewport: crate::viewport::ViewportMotion::default(),
            glide_fitted: true,
            step_in_return_cam: None,
            clipboard: None,
            format_sub: None,
            space_held: false,
            space_opened_peek: false,
            doc_gen: 0,
            pdf_pages_cache: RefCell::new(HashMap::new()),
            nested_mini_cache: RefCell::new(HashMap::new()),
            pile_matches_cache: RefCell::new(HashMap::new()),
            blocks_cache: RefCell::new(HashMap::new()),
            card_block_rects: RefCell::new(HashMap::new()),
            card_body_origins: RefCell::new(HashMap::new()),
        }
    }
}

impl CanvasState {
    pub fn clear(&mut self) {
        self.loaded_path = None;
        self.loaded_raw.clear();
        self.doc = None;
        self.parse_error = None;
        self.selected.clear();
        self.selected_edge = None;
        self.hovered_edge = None;
        self.last_pointer = None;
        self.format_sub = None;
        self.fmt_anchor.set(None);
        self.live_fmt_pos.set([-10000.0, -10000.0]);
        self.connect_from = None;
        self.pending_connect_from = None;
        self.pending_insert_world = None;
        self.group_scope.clear();
        self.stepped_in = None;
        self.peek = None;
        self.beside = None;
        self.play = None;
        self.editing_text = None;
        self.editing_edge = None;
        self.line_draft = None;
        self.editing_line = None;
        self.lifted_edit_session = None;
        self.drag = None;
        self.snap_guides.clear();
        self.drop_hover = None;
        self.picker_node = None;
        self.picker_anchor = None;
        self.find_open = false;
        self.find_hits.clear();
        self.find_cur = 0;
        self.viewport.stop();
        self.step_in_return_cam = None;
        self.space_held = false;
        self.space_opened_peek = false;
        self.ov_xform.set(None);
        self.cull_bounds.set(None);
        self.card_block_rects.borrow_mut().clear();
        self.card_body_origins.borrow_mut().clear();
        self.doc_gen = self.doc_gen.wrapping_add(1);
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|s| s == id)
    }
}

/// Default initial size for a newly placed note card in a given view.
pub fn default_card_size(mode: Mode) -> [f32; 2] {
    match mode {
        Mode::Board => [560.0, 380.0],
        Mode::Map => [480.0, 360.0],
        Mode::Preview | Mode::Edit | Mode::Source => [360.0, 440.0],
    }
}

/// Reads `(Mode, Option<ViewLayout>)` stored in a `file` node's `props`.
pub fn node_view_and_layout(node: &CanvasNode) -> (Mode, Option<ViewLayout>) {
    let view_str = node.props.get("view").and_then(|v| v.as_str()).unwrap_or("preview");
    let mode = Mode::from_id(view_str);
    let lay_str = node.props.get("layout").and_then(|v| v.as_str());
    let layout = ViewLayout::from_mode_str(mode, lay_str);
    (mode, layout)
}

/// Writes `props.view` and `props.layout` on a `file` node (never touches note front matter).
pub fn set_node_view_and_layout(node: &mut CanvasNode, mode: Mode, layout: Option<ViewLayout>) {
    node.props.insert("view".into(), serde_json::Value::String(mode.id().into()));
    match layout {
        Some(l) => {
            node.props.insert("layout".into(), serde_json::Value::String(l.id().into()));
        }
        None => {
            node.props.remove("layout");
        }
    }
}

/// Consistent symmetric padding `(pad_x, pad_y)` enclosing canvas `type: "text"` boxes,
/// shared identically by measurement, auto-grow, resize, and rendering.
pub fn canvas_text_padding(font_px: f32) -> (f32, f32) {
    let pad = (font_px * 0.5).clamp(8.0, 24.0).round();
    (pad, pad)
}

/// Shared `TextStyle` for canvas text nodes (`Hand` / Excalifont, `Sans`, `Serif`, `Mono`),
/// keeping `canvas_app` independent of `ui::` while guaranteeing 1:1 measurement/render parity.
pub fn canvas_text_style(font: CanvasFont, size: f32, wt: f32) -> rune::TextStyle {
    let inter_em = if size >= 48.0 {
        -0.022
    } else if size >= 20.0 {
        -0.012
    } else if (size - 15.0).abs() < 0.5 {
        -0.011
    } else if size >= 13.0 {
        -0.010
    } else {
        0.0
    };
    match font {
        CanvasFont::Hand => rune::TextStyle::new(size, wt)
            .family(crate::theme::EXCALIFONT)
            .lh((size * 1.25).round()),
        CanvasFont::Sans => rune::TextStyle::new(size, wt)
            .family(crate::theme::SANS)
            .lh(crate::theme::normal_lh(crate::theme::SANS, size))
            .tracking(inter_em * size)
            .features("'cv01' 1, 'ss03' 1, 'zero' 1"),
        CanvasFont::Serif => rune::TextStyle::new(size, wt)
            .family(crate::theme::SERIF)
            .lh(crate::theme::normal_lh(crate::theme::SERIF, size)),
        CanvasFont::Mono => rune::TextStyle::new(size, wt)
            .family(crate::theme::ui_mono_family())
            .lh(crate::theme::px(size * 1.45))
            .tracking(-0.013 * size)
            .features("'cv01' 1, 'ss03' 1"),
    }
}

/// Measures the exact enclosing `(width, height)` for a canvas `type: "text"` card given its
/// Markdown text, font family, and font size so the box encloses single-line and multiline text
/// with symmetric paddings (`canvas_text_padding`) and grows cleanly as text changes or scales.
pub fn canvas_measure_text_box(raw: &str, font: CanvasFont, font_px: f32, max_content_w: Option<f32>) -> (f32, f32) {
    let ts = canvas_text_style(font, font_px, 400.0);
    let lh = ts.line_px().max(font_px);
    let (pad_x, pad_y) = canvas_text_padding(font_px);
    let wrap_cap = max_content_w.unwrap_or_else(|| (font_px * 32.0).max(480.0));
    if raw.is_empty() {
        let ph_w = rune::text::measure("Write something…", &[], ts, None).0.ceil();
        let w = (ph_w + 6.0 + 2.0 * pad_x).ceil().max((font_px * 8.0 + 2.0 * pad_x).ceil());
        let h = (lh + 2.0 * pad_y).ceil();
        return (w, h);
    }
    let mut content_w: f32 = 0.0;
    let mut content_h: f32 = 0.0;
    for line in raw.split('\n') {
        if line.is_empty() {
            content_h += lh;
            continue;
        }
        // Account for ATX heading size boost so Markdown headings in canvas text cards never clip.
        let line_ts = {
            let trimmed = line.trim_start();
            let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
                let h_px = crate::page::heading_type(font_px, hashes).0;
                canvas_text_style(font, h_px, 590.0)
            } else {
                ts
            }
        };
        let line_lh = line_ts.line_px().max(line_ts.size);
        let (lw, lh_m) = rune::text::measure(line, &[], line_ts, Some(wrap_cap));
        content_w = content_w.max(lw.ceil());
        content_h += lh_m.max(line_lh).ceil();
    }
    let min_w = (font_px * 3.0 + 2.0 * pad_x).ceil();
    let w = (content_w + 6.0 + 2.0 * pad_x).ceil().max(min_w);
    let h = (content_h.max(lh) + 2.0 * pad_y).ceil();
    (w, h)
}

/// Refits a `type: "text"` node's `(width, height)` around its text with consistent paddings.
/// Plain text cards fit tightly in both axes (respecting `textAlign` horizontal anchor); sticky
/// notes preserve their manual size while growing vertically if multiline text overflows.
pub fn canvas_fit_text_node(node: &mut CanvasNode) {
    if node.kind != "text" {
        return;
    }
    let style = CanvasNodeStyle::from_node(node);
    let raw = node_text(node).to_string();
    let is_sticky = node.prop_bool("sticky") == Some(true);
    if is_sticky {
        let (pad_x, _) = canvas_text_padding(style.font_size_px);
        let avail_w = (node.width as f32 - 2.0 * pad_x).max(48.0);
        let (_, need_h) = canvas_measure_text_box(&raw, style.font, style.font_size_px, Some(avail_w));
        if (need_h as f64) > node.height {
            node.height = need_h as f64;
        }
        return;
    }
    let (new_w, new_h) = canvas_measure_text_box(&raw, style.font, style.font_size_px, None);
    let old_w = node.width as f32;
    match style.text_align {
        CanvasTextAlign::Left => {}
        CanvasTextAlign::Center => {
            node.x = (node.x + ((old_w - new_w) * 0.5) as f64).round();
        }
        CanvasTextAlign::Right => {
            node.x = (node.x + (old_w - new_w) as f64).round();
        }
    }
    node.width = new_w as f64;
    node.height = new_h as f64;
}

/// Reads the Markdown body text of a `type: "text"` (or sticky) node from `props["text"]`.
pub fn node_text(node: &CanvasNode) -> &str {
    node.props.get("text").and_then(|v| v.as_str()).unwrap_or("")
}

/// Writes the Markdown body text of a `type: "text"` node under `props["text"]`.
pub fn set_node_text(node: &mut CanvasNode, text: String) {
    node.props.insert("text".into(), serde_json::Value::String(text));
}

/// Human-readable short name for a live view mode (`Source`, `Edit`, `Preview`, `Map`, `Board`).
pub fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Source => "Source",
        Mode::Edit => "Edit",
        Mode::Preview => "Preview",
        Mode::Map => "Map",
        Mode::Board => "Board",
    }
}

/// Returns `true` if `rel` is a Markdown note (not an image/attachment/canvas).
pub fn is_note_path(rel: &str) -> bool {
    rel.to_ascii_lowercase().ends_with(".md")
}

/// Generates a short unique edge id (`l1`, `l2`, ...) not present in `doc`.
pub fn next_edge_id(doc: &CanvasDoc) -> String {
    let mut k = 1usize;
    loop {
        let cand = format!("l{k}");
        if !doc.edges.iter().any(|e| e.id == cand) {
            return cand;
        }
        k += 1;
    }
}

/// Visual height of `n`.
pub fn effective_node_height(n: &CanvasNode) -> f32 {
    n.height as f32
}

/// Computes nearest port anchors `(from_pt, to_pt, ctrl1, ctrl2)` between two boxes in world space,
/// shared verbatim by edge rendering (`ui/canvas.rs`) and full-curve edge hit-testing.
pub fn route_edge_bezier(a: &CanvasNode, b: &CanvasNode) -> ([f32; 2], [f32; 2], [f32; 2], [f32; 2]) {
    let ah = effective_node_height(a);
    let bh = effective_node_height(b);
    let ac = [(a.x + a.width * 0.5) as f32, a.y as f32 + ah * 0.5];
    let bc = [(b.x + b.width * 0.5) as f32, b.y as f32 + bh * 0.5];
    let dx = bc[0] - ac[0];
    let dy = bc[1] - ac[1];
    let (p0, dir0, p1, dir1) = if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            ([(a.x + a.width) as f32, ac[1]], [1.0, 0.0], [b.x as f32, bc[1]], [-1.0, 0.0])
        } else {
            ([a.x as f32, ac[1]], [-1.0, 0.0], [(b.x + b.width) as f32, bc[1]], [1.0, 0.0])
        }
    } else if dy >= 0.0 {
        ([ac[0], a.y as f32 + ah], [0.0, 1.0], [bc[0], b.y as f32], [0.0, -1.0])
    } else {
        ([ac[0], a.y as f32], [0.0, -1.0], [bc[0], b.y as f32 + bh], [0.0, 1.0])
    };
    let dist = (p1[0] - p0[0]).hypot(p1[1] - p0[1]);
    let pull = (dist * 0.35).clamp(28.0, 120.0);
    let c0 = [p0[0] + dir0[0] * pull, p0[1] + dir0[1] * pull];
    let c1 = [p1[0] + dir1[0] * pull, p1[1] + dir1[1] * pull];
    (p0, p1, c0, c1)
}

/// Samples a connecting edge's world-space polyline according to its [`CanvasArrowType`].
pub fn sample_edge_polyline(a: &CanvasNode, b: &CanvasNode, arrow_type: CanvasArrowType) -> Vec<[f32; 2]> {
    let (p0, p1, c0, c1) = route_edge_bezier(a, b);
    match arrow_type {
        CanvasArrowType::Sharp => vec![p0, p1],
        CanvasArrowType::Elbow => {
            let mx = (p0[0] + p1[0]) * 0.5;
            let my = (p0[1] + p1[1]) * 0.5;
            if (p1[0] - p0[0]).abs() >= (p1[1] - p0[1]).abs() {
                vec![p0, [mx, p0[1]], [mx, p1[1]], p1]
            } else {
                vec![p0, [p0[0], my], [p1[0], my], p1]
            }
        }
        CanvasArrowType::Curved => {
            const STEPS: usize = 24;
            let mut out = Vec::with_capacity(STEPS + 1);
            for i in 0..=STEPS {
                let t = i as f32 / STEPS as f32;
                let u = 1.0 - t;
                let x = u * u * u * p0[0] + 3.0 * u * u * t * c0[0] + 3.0 * u * t * t * c1[0] + t * t * t * p1[0];
                let y = u * u * u * p0[1] + 3.0 * u * u * t * c0[1] + 3.0 * u * t * t * c1[1] + t * t * t * p1[1];
                out.push([x, y]);
            }
            out
        }
    }
}

/// Returns all recursive descendant node IDs of `group_id` (excluding `group_id` itself).
pub fn group_descendants(doc: &CanvasDoc, group_id: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![group_id.to_string()];
    while let Some(gid) = stack.pop() {
        if let Some(g) = doc.nodes.iter().find(|n| n.id == gid && n.kind == "group") {
            for m in g.members() {
                if out.insert(m.clone()) {
                    stack.push(m);
                }
            }
        }
    }
    out
}

/// Returns all recursive descendant node IDs of any group currently in `selected`.
pub fn selected_member_ids(doc: &CanvasDoc, selected: &[String]) -> HashSet<String> {
    let mut out = HashSet::new();
    for sid in selected {
        out.extend(group_descendants(doc, sid));
    }
    out
}

/// If `node_id` belongs to any group NOT currently entered in `scope`, returns the outermost
/// un-entered enclosing group ID so clicking/dragging selects & moves the group as one unit.
pub fn enclosing_group_outside_scope(doc: &CanvasDoc, node_id: &str, scope: &[String]) -> Option<String> {
    let mut cur = node_id.to_string();
    let mut hit: Option<String> = None;
    for _ in 0..16 {
        let parent = doc
            .nodes
            .iter()
            .find(|n| n.kind == "group" && n.members().iter().any(|m| m == &cur));
        let Some(p) = parent else { break };
        if !scope.iter().any(|s| s == &p.id) {
            hit = Some(p.id.clone());
        }
        cur = p.id.clone();
    }
    hit
}

/// True if `node_id` is inside the currently active group scope (or `scope` is empty).
pub fn in_group_scope(doc: &CanvasDoc, node_id: &str, scope: &[String]) -> bool {
    let Some(active_g) = scope.last() else { return true };
    if node_id == active_g {
        return true;
    }
    group_descendants(doc, active_g).contains(node_id)
}

/// Recomputes every `type: "group"` bounding box bottom-up as the tight union of its members.
pub fn refit_groups(doc: &mut CanvasDoc) {
    for _ in 0..8 {
        let snap = doc.nodes.clone();
        let mut changed = false;
        for g in doc.nodes.iter_mut().filter(|n| n.kind == "group") {
            let members = g.members();
            let mut x0 = f64::MAX;
            let mut y0 = f64::MAX;
            let mut x1 = f64::MIN;
            let mut y1 = f64::MIN;
            let mut found = 0usize;
            for mid in &members {
                if let Some(m) = snap.iter().find(|n| &n.id == mid) {
                    x0 = x0.min(m.x);
                    y0 = y0.min(m.y);
                    x1 = x1.max(m.x + m.width);
                    y1 = y1.max(m.y + m.height);
                    found += 1;
                }
            }
            if found > 0 {
                let nx = x0.round();
                let ny = y0.round();
                let nw = (x1 - x0).round().max(1.0);
                let nh = (y1 - y0).round().max(1.0);
                if (g.x - nx).abs() > 0.5 || (g.y - ny).abs() > 0.5 || (g.width - nw).abs() > 0.5 || (g.height - nh).abs() > 0.5 {
                    g.x = nx;
                    g.y = ny;
                    g.width = nw;
                    g.height = nh;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

/// World-space coordinates of port `side` on `node`.
pub fn node_port_world(node: &CanvasNode, side: PortSide) -> [f32; 2] {
    let x = node.x as f32;
    let y = node.y as f32;
    let w = node.width as f32;
    let h = node.height as f32;
    match side {
        PortSide::N => [x + w * 0.5, y],
        PortSide::E => [x + w, y + h * 0.5],
        PortSide::S => [x + w * 0.5, y + h],
        PortSide::W => [x, y + h * 0.5],
    }
}

/// Generates a short unique node id (`n1`, `n2`, ...) not present in `doc`.
pub fn next_node_id(doc: &CanvasDoc, prefix: &str) -> String {
    let mut k = 1usize;
    loop {
        let cand = format!("{prefix}{k}");
        if !doc.nodes.iter().any(|n| n.id == cand) {
            return cand;
        }
        k += 1;
    }
}

impl App {
    /// All `.canvas` files in the open vault (`path -> raw JSON`).
    pub fn canvases(&self) -> &BTreeMap<String, String> {
        static EMPTY: BTreeMap<String, String> = BTreeMap::new();
        self.vault.as_ref().map_or(&EMPTY, |v| v.canvases())
    }

    /// Sorted list of canvas paths for the `Canvases` folder in the sidebar tree.
    pub fn sorted_canvases(&self) -> Vec<String> {
        let mut paths: Vec<String> = self.canvases().keys().cloned().collect();
        paths.sort_by(|a, b| {
            let na = canvas::canvas_name(a);
            let nb = canvas::canvas_name(b);
            na.to_lowercase().cmp(&nb.to_lowercase()).then_with(|| a.cmp(b))
        });
        paths
    }

    /// True when the open Folder-mode vault has a `Canvases/` folder or any `.canvas` files.
    pub fn has_canvases_folder(&self) -> bool {
        let Some(v) = &self.vault else { return false };
        v.scope == crate::vault::Scope::Folder
            && (!v.canvases().is_empty() || v.folders.iter().any(|f| f == CANVASES_DIR))
    }

    /// True when the active workspace tab is a `.canvas` file.
    pub fn is_canvas_tab(&self) -> bool {
        matches!(self.active_tab_kind(), Some(TabKind::Canvas(_)))
    }

    /// Relative path of the active `.canvas` tab, if one is open.
    pub fn active_canvas(&self) -> Option<&str> {
        let a = self.active.as_deref()?;
        (canvas::is_canvas(a) && self.canvases().contains_key(a)).then_some(a)
    }

    /// Parsed document of the active canvas tab, if loaded cleanly.
    pub fn active_canvas_doc(&self) -> Option<&CanvasDoc> {
        self.canvas.doc.as_ref()
    }

    /// Current zoom scale of the active canvas camera (1.0 if none).
    pub fn active_canvas_zoom(&self) -> f32 {
        self.canvas_camera().zoom.max(0.05)
    }

    /// Active canvas camera (creates default if missing).
    pub fn canvas_camera(&self) -> CanvasCamera {
        self.active_canvas()
            .or(self.canvas.loaded_path.as_deref())
            .and_then(|rel| self.canvas.cameras.get(rel).copied())
            .unwrap_or_default()
    }

    /// Computes the stage-local `[x, y]` origin and `flip_top` state for the floating canvas
    /// formatting `mini_bar` anchored to world bounds `[min_x, min_y, max_x, max_y]`. Returns
    /// `None` when the selected element is completely outside the visible stage viewport.
    pub fn canvas_fmt_bar_place(
        bounds_world: [f32; 4],
        stack_w: f32,
        total_h: f32,
        cam: CanvasCamera,
        stage_w: f32,
        stage_h: f32,
    ) -> Option<([f32; 2], bool)> {
        let [min_x, min_y, max_x, max_y] = bounds_world;
        let tl = [cam.pan[0] + min_x * cam.zoom, cam.pan[1] + min_y * cam.zoom];
        let br = [cam.pan[0] + max_x * cam.zoom, cam.pan[1] + max_y * cam.zoom];
        if br[0] < 0.0 || tl[0] > stage_w || br[1] < 0.0 || tl[1] > stage_h {
            return None;
        }
        let pad = 6.0;
        // Flip above the element only when the element's bottom reaches/passes the bottom edge
        // clearance (28 pt minibar + bottom toolbar margin), never jumping mid-screen when a
        // sub-minibar opens.
        let flip_top = br[1] + pad + 28.0 > (stage_h - 48.0).max(44.0);
        let y = if flip_top {
            (tl[1] - pad - total_h).clamp(pad, (stage_h - total_h - pad).max(pad))
        } else {
            (br[1] + pad).clamp(pad, (stage_h - total_h - pad).max(pad))
        };
        let cx = ((tl[0] + br[0]) * 0.5).clamp(
            stack_w * 0.5 + pad,
            (stage_w - stack_w * 0.5 - pad).max(stack_w * 0.5 + pad),
        );
        let x = (cx - stack_w * 0.5).max(pad);
        Some(([x, y], flip_top))
    }

    /// Updates all GPU `Live` transforms (`live_pan`, `live_zoom`, `live_ov_rect`,
    /// `live_zoom_pct`, `live_fmt_pos`) for `cam` so panning, zooming, and camera glides move
    /// world, overview frame, zoom readout, and floating selection minibar in lockstep with zero
    /// rebuilds (`N1`).
    pub fn sync_canvas_live(&self, cam: CanvasCamera) {
        self.canvas.live_pan.set(cam.pan);
        self.canvas.live_zoom.set(cam.zoom);
        let pct_num = (cam.zoom * 100.0).round() as i32;
        self.canvas.live_zoom_pct.set_instant(format!("{pct_num}%"));
        let sr = self.canvas.stage_rect.get();
        let sw = sr[2].max(320.0);
        let sh = sr[3].max(240.0);
        if let Some([x0, y0, ox, oy, scale, w, h]) = self.canvas.ov_xform.get() {
            let wx = -cam.pan[0] / cam.zoom;
            let wy = -cam.pan[1] / cam.zoom;
            let vw = ((sw / cam.zoom) * scale).clamp(6.0, w - 4.0);
            let vh = ((sh / cam.zoom) * scale).clamp(6.0, h - 4.0);
            self.canvas.live_ov_rect.set([ox + (wx - x0) * scale, oy + (wy - y0) * scale, vw, vh]);
        }
        if let Some([min_x, min_y, max_x, max_y, stack_w, total_h, _]) = self.canvas.fmt_anchor.get() {
            match Self::canvas_fmt_bar_place([min_x, min_y, max_x, max_y], stack_w, total_h, cam, sw, sh) {
                Some((pos, _)) => self.canvas.live_fmt_pos.set(pos),
                None => self.canvas.live_fmt_pos.set([-10000.0, -10000.0]),
            };
        }
    }

    /// True when the active camera's visible world lies inside the currently-built card cull
    /// window and GPU live transforms stay within bounds, so a pan, zoom, or glide tick may safely
    /// stay live-only without leaving newly entering cards missing (`N1`).
    pub fn canvas_pan_can_live_only(&self) -> bool {
        let cam = self.canvas_camera();
        if !self.canvas.viewport.is_gliding() {
            let is_100 = (cam.zoom * 100.0).round() as i32 == 100;
            if is_100 != self.canvas.built_zoom_is_100.get() {
                return false;
            }
        }
        if self.canvas.format_sub.is_some()
            && let Some([min_x, min_y, max_x, max_y, stack_w, total_h, was_flip]) = self.canvas.fmt_anchor.get()
        {
            let sr = self.canvas.stage_rect.get();
            let sw = sr[2].max(320.0);
            let sh = sr[3].max(240.0);
            if let Some((_, flip)) =
                Self::canvas_fmt_bar_place([min_x, min_y, max_x, max_y], stack_w, total_h, cam, sw, sh)
                && flip != (was_flip > 0.5)
            {
                return false;
            }
        }
        let Some(doc) = &self.canvas.doc else {
            return false;
        };
        let Some(cull) = self.canvas.cull_bounds.get().map(crate::viewport::CullWindow::from_xyxy) else {
            return false;
        };
        let vis = self.canvas_visible_cull();
        if cull.contains(vis) {
            return true;
        }
        // Only trigger a cull-window rebuild when a node outside the built set actually enters
        // the visible viewport (zero wasted rebuilds while panning/zooming, 100% N1-safe).
        doc.nodes.iter().all(|n| {
            let nx = n.x as f32;
            let ny = n.y as f32;
            let nw = (n.width as f32).max(28.0);
            let nh = (n.height as f32).max(28.0);
            cull.intersects_xywh(nx, ny, nw, nh) || !vis.intersects_xywh(nx, ny, nw, nh)
        })
    }

    pub(crate) fn set_canvas_camera(&mut self, cam: CanvasCamera) {
        if let Some(rel) = self.active_canvas().map(str::to_string) {
            self.canvas.cameras.insert(rel, cam);
        }
        self.sync_canvas_live(cam);
    }

    /// Converts a window-space point `[wx, wy]` to canvas world coordinates.
    pub fn canvas_win_to_world(&self, win: [f32; 2]) -> [f32; 2] {
        let sr = self.canvas.stage_rect.get();
        self.canvas_camera().as_2d().local_to_world([win[0] - sr[0], win[1] - sr[1]])
    }

    /// Converts a canvas world point to window coordinates.
    pub fn canvas_world_to_win(&self, world: [f32; 2]) -> [f32; 2] {
        let sr = self.canvas.stage_rect.get();
        let local = self.canvas_camera().as_2d().world_to_local(world);
        [sr[0] + local[0], sr[1] + local[1]]
    }

    /// Visible viewport as a shared world-space `CullWindow`.
    pub fn canvas_visible_cull(&self) -> crate::viewport::CullWindow {
        let sr = self.canvas.stage_rect.get();
        crate::viewport::CullWindow::visible_world(
            self.canvas_camera().as_2d(),
            [sr[2].max(320.0), sr[3].max(240.0)],
        )
    }

    /// Visible viewport in canvas world coordinates `[x, y, w, h]`.
    pub fn canvas_visible_world(&self) -> [f32; 4] {
        self.canvas_visible_cull().xywh()
    }

    /// Center of the active canvas viewport in world coordinates.
    pub fn canvas_view_center_world(&self) -> [f32; 2] {
        self.canvas_visible_cull().center()
    }

    /// Called when `"canvas-stage"` lays out: records rect and auto-fits a newly opened non-empty canvas once.
    pub fn canvas_stage_laid_out(&mut self, rect: [f32; 4], tx: &mut Tx) {
        let prev = self.canvas.stage_rect.get();
        let was_measured = self.canvas.stage_measured.replace(true);
        self.canvas.stage_rect.set(rect);
        let cam = self.canvas_camera();
        self.sync_canvas_live(cam);
        let same_size = (prev[2] - rect[2]).abs() <= 0.5 && (prev[3] - rect[3]).abs() <= 0.5;
        if !cam.fitted && rect[2] > 64.0 && rect[3] > 64.0 {
            let has_nodes = self.canvas.doc.as_ref().is_some_and(|d| !d.nodes.is_empty());
            if has_nodes && !same_size {
                self.canvas_fit_all(false);
            } else {
                let mut c = cam;
                c.fitted = true;
                self.set_canvas_camera(c);
                if same_size {
                    tx.live_only();
                }
            }
        } else if prev == rect || (!was_measured && same_size) {
            tx.live_only();
        } else {
            self.canvas.cull_bounds.set(None);
        }
    }

    /// Ensures `self.canvas.doc` / `self.canvas.parse_error` matches the active canvas's raw text.
    pub(crate) fn sync_active_canvas_parse(&mut self) {
        let Some(rel) = self.active_canvas().map(str::to_string) else {
            return;
        };
        let raw = self.canvases().get(&rel).cloned().unwrap_or_default();
        if self.canvas.loaded_path.as_deref() == Some(rel.as_str()) && self.canvas.loaded_raw == raw {
            let cam = self.canvas_camera();
            self.sync_canvas_live(cam);
            return;
        }
        let switched = self.canvas.loaded_path.as_deref() != Some(rel.as_str());
        if switched {
            self.canvas.selected.clear();
            self.canvas.selected_edge = None;
            self.canvas.connect_from = None;
            self.canvas.group_scope.clear();
            self.canvas.stepped_in = None;
            self.canvas.editing_text = None;
            self.canvas.editing_edge = None;
            self.canvas.drag = None;
            self.canvas.snap_guides.clear();
            self.canvas.picker_node = None;
        }
        self.canvas.loaded_path = Some(rel.clone());
        self.canvas.loaded_raw = raw.clone();
        match canvas::parse(&raw) {
            Ok(doc) => {
                self.canvas.doc = Some(doc);
                self.canvas.parse_error = None;
                self.canvas.doc_gen = self.canvas.doc_gen.wrapping_add(1);
                self.canvas_ensure_view_slots();
            }
            Err(err) => {
                self.canvas.doc = None;
                self.canvas.parse_error = Some(err);
                self.canvas.doc_gen = self.canvas.doc_gen.wrapping_add(1);
            }
        }
        let cam = self.canvas_camera();
        self.canvas.cull_bounds.set(None);
        self.sync_canvas_live(cam);
    }

    /// Pre-fits a newly opened canvas before Frame 1 so the first build mounts cards at the
    /// target camera instead of building at pan=[0,0],zoom=1.0 and immediately rebuilding on
    /// `canvas_stage_laid_out`.
    fn canvas_prefit_if_unfitted(&mut self) {
        let cam = self.canvas_camera();
        if cam.fitted {
            return;
        }
        if !self.canvas.stage_measured.get() {
            let vw = self.view_w.get();
            let vh = self.view_h.get();
            if vw > 64.0 && vh > 64.0 {
                let left_dock = !self.focus && self.persist.left_open && vw >= crate::app::SIDEBAR_DOCK_W;
                let right_dock = !self.focus && self.canvas.panel_open && vw >= crate::app::OUTLINE_DOCK_W;
                let left_w = if left_dock { crate::page::SIDEBAR_W } else { 0.0 };
                let right_w = if right_dock { crate::page::OUTLINE_W } else { 0.0 };
                let framed = !self.focus && (left_dock || right_dock);
                let edge = if framed { 6.0 } else { 0.0 };
                let bw = if framed { 1.0 } else { 0.0 };
                let frame_l = if framed && !left_dock { edge } else { 0.0 };
                let frame_r = if framed && !right_dock { edge } else { 0.0 };
                let top_chrome = edge + bw + 40.0;
                let sw = (vw - left_w - right_w - frame_l - frame_r - bw * 2.0).max(320.0);
                let sh = (vh - top_chrome - edge - bw).max(240.0);
                self.canvas.stage_rect.set([left_w + frame_l + bw, top_chrome, sw, sh]);
            }
        }
        if self.canvas.doc.as_ref().is_some_and(|d| !d.nodes.is_empty()) {
            self.canvas_fit_all(false);
            if !self.canvas.stage_measured.get() {
                // Keep `fitted = false` until layout confirms the estimated rect matches.
                let mut c = self.canvas_camera();
                c.fitted = false;
                self.set_canvas_camera(c);
            }
        } else {
            let mut c = cam;
            c.fitted = true;
            self.set_canvas_camera(c);
        }
    }

    /// Opens an existing `.canvas` file in a workspace tab.
    pub fn open_canvas(&mut self, rel: &str, tx: &mut Tx) {
        crate::motion::land_if_keyed(tx);
        if self.refuse_in_note_mode() || !self.canvases().contains_key(rel) {
            return;
        }
        self.canvas_commit_text_edit();
        let prev = self.active.clone();
        self.screen = Screen::Vault;
        if !self.tabs.iter().any(|t| t == rel) {
            self.tabs.push(rel.to_string());
        }
        self.active = Some(rel.to_string());
        self.expand_ancestors(rel);
        self.tree_reveal = Some(rel.to_string());
        self.canvas.canvas_stack.clear();
        self.renaming = None;
        self.recent.retain(|r| r != rel);
        self.recent.insert(0, rel.to_string());
        if self.recent.len() > 24 {
            self.recent.truncate(24);
        }
        if prev.as_deref() != Some(rel) {
            self.tab_gen = self.tab_gen.wrapping_add(1);
            let old_idx = prev.as_deref().and_then(|p| self.tabs.iter().position(|t| t == p));
            let new_idx = self.tabs.iter().position(|t| t == rel);
            self.tab_slide = match (old_idx, new_idx) {
                (Some(o), Some(n)) if n > o => 1,
                (Some(o), Some(n)) if n < o => -1,
                _ => 0,
            };
        }
        self.sync_active_canvas_parse();
        self.reconcile_tab_bar();
        self.canvas_prefit_if_unfitted();
        // m3: hydrate remembered last view/layout from persisted state.
        if let Some(ref v_str) = self.persist.canvas_last_view {
            let m = match v_str.to_ascii_lowercase().as_str() {
                "source" => Mode::Source,
                "edit" => Mode::Edit,
                "map" => Mode::Map,
                "board" => Mode::Board,
                _ => Mode::Preview,
            };
            self.canvas.last_view = m;
            self.canvas.last_layout = ViewLayout::from_mode_str(m, self.persist.canvas_last_layout.as_deref());
        }
        // m7: restore remembered per-card scroll positions when returning to a canvas tab.
        if let Some(doc) = &self.canvas.doc {
            for n in &doc.nodes {
                if n.kind == "file"
                    && let Some(sl) = self.view_slots.get(&ViewId::Card(n.id.clone()))
                {
                    let y = sl.reader.scroll.get()[0];
                    if y > 0.5 {
                        tx.scroll_to_instant(ViewId::Card(n.id.clone()).key(crate::reader::SCROLL), 0.0, y);
                    }
                }
            }
        }
        self.close_drawer(tx);
        self.keys_to_note(tx);
        self.persist_later();
    }

    /// Picks a unique path inside `Canvases/` for a new canvas named `base`.
    fn unique_canvas_path(&self, base: &str) -> String {
        let mut p = format!("{CANVASES_DIR}/{base}.canvas");
        let mut n = 2usize;
        while self.canvases().contains_key(&p) || self.vault.as_ref().is_some_and(|v| v.path.join(&p).exists()) {
            p = format!("{CANVASES_DIR}/{base} {n}.canvas");
            n += 1;
        }
        p
    }

    /// Creates a new empty canvas in `Canvases/<name>.canvas`, writes it via `Writer`, opens it,
    /// and enters inline titlebar rename when `name` is `None`.
    pub fn new_canvas(&mut self, name: Option<&str>, tx: &mut Tx) {
        if self.refuse_in_note_mode() || self.vault.is_none() {
            return;
        }
        let bn = name
            .map(md::clean_name)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Untitled".to_string());
        let rel = self.unique_canvas_path(&bn);
        let raw = canvas::serialize(&CanvasDoc::empty());
        let root = {
            let Some(v) = &mut self.vault else { return };
            v.put_canvas(rel.clone(), raw.clone());
            let now = crate::app::now_ns();
            v.set_born(rel.clone(), now);
            v.set_modified(rel.clone(), now);
            if !v.folders.iter().any(|f| f == CANVASES_DIR) {
                v.folders.push(CANVASES_DIR.to_string());
                v.folders.sort();
            }
            v.path.clone()
        };
        self.writer.send(Op::Write {
            root,
            rel: rel.clone(),
            text: raw,
            expect_rev: None,
        });
        self.sync_after_save();
        self.open_canvas(&rel, tx);
        if name.is_none() {
            self.focus = false;
            self.start_rename(tx);
        }
    }

    /// Starts renaming `path` (a `.canvas` file) from the sidebar or menu.
    pub fn rename_canvas_path(&mut self, path: &str, tx: &mut Tx) {
        if self.refuse_in_note_mode() || !self.canvases().contains_key(path) {
            return;
        }
        if self.active.as_deref() != Some(path) {
            self.open_canvas(path, tx);
        }
        self.start_rename(tx);
    }

    fn push_undo_step(&mut self, step: UndoStep) {
        let Some(rel) = self
            .active_canvas()
            .map(str::to_string)
            .or_else(|| self.canvas.loaded_path.clone().filter(|p| self.canvases().contains_key(p)))
        else {
            return;
        };
        let hist = self.canvas.history.entry(rel).or_default();
        hist.undo.push(step);
        if hist.undo.len() > UNDO_MAX {
            hist.undo.remove(0);
        }
        hist.redo.clear();
        hist.last_typing = None;
    }

    fn push_canvas_undo(&mut self, before: CanvasDoc) {
        self.push_undo_step(UndoStep {
            canvas: Some(before),
            notes: Vec::new(),
        });
    }

    /// Records a note edit made inside a stepped-in card, Peek, or Open-beside view onto the
    /// active canvas's unified undo stack in exact chronological order (`M5`).
    pub(crate) fn push_canvas_note_undo(&mut self, note_rel: String, before_text: String, coalesce_typing: bool) {
        if self.canvas.suppress_auto_undo > 0 {
            return;
        }
        let Some(rel) = self
            .active_canvas()
            .map(str::to_string)
            .or_else(|| self.canvas.loaded_path.clone().filter(|p| self.canvases().contains_key(p)))
        else {
            return;
        };
        let now = self.now.get();
        let hist = self.canvas.history.entry(rel).or_default();
        if coalesce_typing
            && let Some((ref prev_note, prev_at)) = hist.last_typing
            && prev_note == &note_rel
            && now - prev_at < 0.6
            && hist.undo.last().is_some_and(|s| s.canvas.is_none() && s.notes.len() == 1 && s.notes[0].0 == note_rel)
        {
            hist.last_typing = Some((note_rel, now));
            hist.redo.clear();
            return;
        }
        hist.undo.push(UndoStep {
            canvas: None,
            notes: vec![(note_rel.clone(), before_text)],
        });
        if hist.undo.len() > UNDO_MAX {
            hist.undo.remove(0);
        }
        hist.redo.clear();
        hist.last_typing = if coalesce_typing { Some((note_rel, now)) } else { None };
    }

    fn apply_undo_step(&mut self, step: UndoStep) -> UndoStep {
        let mut inverse_notes = Vec::with_capacity(step.notes.len());
        self.canvas.suppress_auto_undo += 1;
        for (note_rel, restore_text) in step.notes {
            let cur_text = self.note_text_for(&note_rel).to_string();
            inverse_notes.push((note_rel.clone(), cur_text));
            self.canvas_write_note_text(&note_rel, restore_text);
        }
        let inverse_canvas = if let Some(restore_doc) = step.canvas {
            let cur_doc = self.canvas.doc.clone();
            self.canvas.doc = Some(restore_doc);
            self.canvas.selected.retain(|id| {
                self.canvas.doc.as_ref().is_some_and(|d| d.nodes.iter().any(|n| &n.id == id))
            });
            if let Some(ref st) = self.canvas.stepped_in
                && !self.canvas.doc.as_ref().is_some_and(|d| d.nodes.iter().any(|n| &n.id == st))
            {
                self.canvas.stepped_in = None;
            }
            self.save_active_canvas();
            cur_doc
        } else {
            None
        };
        self.canvas.suppress_auto_undo -= 1;
        UndoStep {
            canvas: inverse_canvas,
            notes: inverse_notes,
        }
    }

    /// Steps one action back on the active canvas (canvas structure, note edit, or both atomically).
    pub fn canvas_undo(&mut self, tx: &mut Tx) -> bool {
        self.canvas_commit_text_edit();
        self.canvas_commit_edge_edit();
        self.canvas_commit_line_edit();
        self.canvas_commit_lifted_edit();
        let Some(rel) = self.active_canvas().map(str::to_string) else { return false };
        let Some(step) = self.canvas.history.get_mut(&rel).and_then(|h| {
            h.last_typing = None;
            h.undo.pop()
        }) else {
            return false;
        };
        let inverse = self.apply_undo_step(step);
        self.canvas.history.entry(rel).or_default().redo.push(inverse);
        let _ = tx;
        true
    }

    /// Redoes one undone action on the active canvas.
    pub fn canvas_redo(&mut self, tx: &mut Tx) -> bool {
        self.canvas_commit_text_edit();
        self.canvas_commit_edge_edit();
        self.canvas_commit_line_edit();
        self.canvas_commit_lifted_edit();
        let Some(rel) = self.active_canvas().map(str::to_string) else { return false };
        let Some(step) = self.canvas.history.get_mut(&rel).and_then(|h| {
            h.last_typing = None;
            h.redo.pop()
        }) else {
            return false;
        };
        let inverse = self.apply_undo_step(step);
        self.canvas.history.entry(rel).or_default().undo.push(inverse);
        let _ = tx;
        true
    }

    /// Handles `Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y` inside a mounted Source editor (stepped-in
    /// card, Peek, or Open beside) (`F3`): uses the editor's own local coalesced history first
    /// (keeping `canvas.history` in lockstep), then seamlessly falls through to `canvas.history`
    /// when another view edited the note or Peek was freshly opened.
    pub(crate) fn canvas_source_undo_in_view(&mut self, redo: bool) -> bool {
        let Some(note_rel) = self.active.clone() else { return false };
        let canvas_rel = self
            .canvas
            .loaded_path
            .clone()
            .filter(|p| self.canvases().contains_key(p));

        let (u, r) = self.cur_edit().history_len();
        let has_local = if redo { r > 0 } else { u > 0 };
        if has_local {
            let before = self.active_text().to_string();
            let e = self.cur_edit();
            if redo {
                e.redo();
            } else {
                e.undo();
            }
            let after = e.text.clone();
            if after != before {
                if let Some(ref crel) = canvas_rel
                    && let Some(hist) = self.canvas.history.get_mut(crel)
                {
                    hist.last_typing = None;
                    let (src, dst) = if redo { (&mut hist.redo, &mut hist.undo) } else { (&mut hist.undo, &mut hist.redo) };
                    if src.last().is_some_and(|st| {
                        st.canvas.is_none() && st.notes.len() == 1 && st.notes[0].0 == note_rel && st.notes[0].1 == after
                    }) {
                        src.pop();
                        dst.push(UndoStep { canvas: None, notes: vec![(note_rel.clone(), before)] });
                    }
                }
                self.canvas.undo_handled_in_view = true;
                self.after_edit();
                return true;
            }
        }

        let Some(crel) = canvas_rel else { return true };
        let can_pop = self.canvas.history.get(&crel).is_some_and(|h| {
            let stack = if redo { &h.redo } else { &h.undo };
            stack.last().is_some_and(|st| st.notes.iter().any(|(p, _)| p == &note_rel))
        });
        if !can_pop {
            return true;
        }
        let Some(step) = self.canvas.history.get_mut(&crel).and_then(|h| {
            h.last_typing = None;
            if redo { h.redo.pop() } else { h.undo.pop() }
        }) else {
            return true;
        };

        let mut inverse_notes = Vec::with_capacity(step.notes.len());
        self.canvas.suppress_auto_undo += 1;
        for (rel, restore_text) in step.notes {
            let cur_text = self.note_text_for(&rel).to_string();
            inverse_notes.push((rel.clone(), cur_text));
            if rel == note_rel {
                let ed = self.cur_edit();
                let (start, old_end, new_end) = crate::wysiwym::utf8_diff(&ed.text, &restore_text);
                let focused = ed.focused;
                let mut pos = new_end.min(restore_text.len());
                while pos > 0 && !restore_text.is_char_boundary(pos) {
                    pos -= 1;
                }
                let _ = (start, old_end);
                ed.replace_text(restore_text);
                ed.set_selection(pos, pos);
                ed.focused = focused;
                self.after_edit();
            } else {
                self.canvas_write_note_text(&rel, restore_text);
            }
        }
        let inverse_canvas = if let Some(restore_doc) = step.canvas {
            let cur_doc = self.canvas.doc.clone();
            self.canvas.doc = Some(restore_doc);
            self.save_active_canvas();
            cur_doc
        } else {
            None
        };
        self.canvas.suppress_auto_undo -= 1;
        let inverse = UndoStep { canvas: inverse_canvas, notes: inverse_notes };
        let hist = self.canvas.history.entry(crel).or_default();
        if redo {
            hist.undo.push(inverse);
        } else {
            hist.redo.push(inverse);
        }
        self.canvas.undo_handled_in_view = true;
        true
    }

    /// Unified `Esc` handler from inside any mounted editor (`Source`, `Edit`, or lifted card)
    /// following the Behaviour board's one-step-per-press ladder (`N3`):
    /// - In `Peek` / `Open beside`: 1st `Esc` leaves the editor only (committing Edit if active
    ///   and moving focus to `peek:note-keys` / `beside:note-keys` so the pane stays open with a
    ///   live keyboard); 2nd `Esc` closes the pane through `ui/note_view.rs`.
    /// - In a stepped-in `Card`: runs the `canvas_esc` priority order (committing Edit / lifted
    ///   session and stepping out to `"canvas-stage"`).
    pub(crate) fn canvas_escape_from_mounted_editor(&mut self, tx: &mut Tx) {
        if self.reader.find.open {
            self.close_find(tx);
            return;
        }
        if self.mode == Mode::Edit {
            self.wysiwym_commit_active();
            self.wysiwym.active = None;
        }
        match self.active_view {
            ViewId::Peek | ViewId::Beside => {
                tx.focus(self.vk(crate::focus::NOTE), false);
            }
            ViewId::Card(_) => {
                // Inside `in_view`, `self.active` is temporarily the note path rather than the
                // canvas path, so step out of the card directly and focus `"canvas-stage"`.
                if self.canvas.peek.is_some() {
                    self.canvas_close_peek(tx);
                } else if self.canvas.lifted_edit_session.is_some() {
                    self.canvas_commit_lifted_edit();
                    self.canvas.stepped_in = None;
                } else {
                    self.canvas.stepped_in = None;
                }
                tx.focus("canvas-stage", false);
            }
            ViewId::Primary | ViewId::Sheet => {}
        }
    }

    /// Saves the active parsed canvas to disk via `Writer`. Never overwrites an unparseable file,
    /// and never writes locked note body text into the canvas file.
    pub fn save_active_canvas(&mut self) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(rel) = self
            .active_canvas()
            .map(str::to_string)
            .or_else(|| self.canvas.loaded_path.clone().filter(|p| self.canvases().contains_key(p)))
        else {
            return;
        };
        let Some(mut doc) = self.canvas.doc.clone() else { return };
        doc.strip_locked_note_text(|p| self.note_locked(p) || self.note_unlocked(p));
        let raw = canvas::serialize(&doc);
        self.canvas.doc = Some(doc);
        self.canvas.doc_gen = self.canvas.doc_gen.wrapping_add(1);
        self.canvas_ensure_view_slots();
        self.canvas.loaded_path = Some(rel.clone());
        self.canvas.loaded_raw = raw.clone();
        let Some(v) = &mut self.vault else { return };
        let root = v.path.clone();
        v.put_canvas(rel.clone(), raw.clone());
        v.set_modified(rel.clone(), crate::app::now_ns());
        self.writer.send(Op::Write {
            root,
            rel,
            text: raw,
            expect_rev: None,
        });
        self.sync_after_save();
    }

    // -------------------------------------------------------------------------
    // Camera: Pan, Zoom, Fit, Overview
    // -------------------------------------------------------------------------

    /// S8: Glides the canvas camera smoothly to `to` over 240 ms ease-out cubic, or jumps
    /// immediately under reduced motion, using the shared `viewport::ViewportMotion` base.
    pub fn canvas_glide_to(&mut self, to: CanvasCamera, tx: Option<&mut Tx>) {
        let from = self.canvas_camera().as_2d();
        self.canvas.glide_fitted = to.fitted;
        if let Some(snapped) = self.canvas.viewport.start_glide(from, to.as_2d(), self.now.get(), 0.24, 1.0, 0.003, tx) {
            self.set_canvas_camera(CanvasCamera::from_2d(snapped, to.fitted));
        }
    }

    /// Steps any active canvas fling coast or camera glide (called from `App::poll`), keeping
    /// both fling coasting and camera glides zero-rebuild (`false`) whenever the visible world
    /// stays inside `cull_bounds` and GPU transforms stay within bounds (`N1`).
    pub(crate) fn poll_canvas(&mut self, t: f64, tx: &mut Tx) -> bool {
        let cur = self.canvas_camera();
        let Some(step) = self.canvas.viewport.step(cur.as_2d(), t, tx) else {
            return false;
        };
        let fitted = if step.from_glide { self.canvas.glide_fitted } else { true };
        self.set_canvas_camera(CanvasCamera::from_2d(step.camera, fitted));
        let glide_finished = step.from_glide && !self.canvas.viewport.is_gliding();
        if glide_finished {
            let need_sync = !self.canvas_pan_can_live_only()
                || (self.canvas.selected.len() == 1 && (step.camera.zoom - cur.zoom).abs() > 1e-4);
            if need_sync {
                self.canvas.cull_bounds.set(None);
                return true;
            }
            return false;
        }
        if self.canvas_pan_can_live_only() {
            false
        } else {
            self.canvas.cull_bounds.set(None);
            true
        }
    }

    pub fn canvas_wheel(&mut self, ev: &WheelEvent, tx: &mut Tx) -> bool {
        // When Peek is open, never pan/zoom the canvas behind it; let Peek scroll itself.
        if self.canvas.peek.is_some() {
            return false;
        }
        let mut cam = self.canvas_camera();
        // When stepped into a card and the wheel is over that card, let the card's own scroll
        // viewport (Preview, Edit, Source, Board, Map) consume the wheel instead of panning canvas.
        if let Some(nid) = &self.canvas.stepped_in
            && let Some(doc) = &self.canvas.doc
            && let Some(n) = doc.nodes.iter().find(|n| &n.id == nid)
        {
            let cx = cam.pan[0] + n.x as f32 * cam.zoom;
            let cy = cam.pan[1] + n.y as f32 * cam.zoom;
            let cw = n.width as f32 * cam.zoom;
            let ch = n.height as f32 * cam.zoom;
            if ev.x >= cx && ev.x <= cx + cw && ev.y >= cy && ev.y <= cy + ch {
                return false;
            }
        }
        let sr = self.canvas.stage_rect.get();
        let extent = [sr[2].max(320.0), sr[3].max(240.0)];
        match self.canvas.viewport.handle_wheel(ev, tx.clock(), extent, 1.0, tx) {
            crate::viewport::WheelOutcome::Zoom { x, y, factor } => {
                self.canvas_zoom_about_local(x, y, factor, tx);
            }
            crate::viewport::WheelOutcome::Pan([dx, dy]) => {
                cam.pan[0] += dx;
                cam.pan[1] += dy;
                cam.fitted = true;
                self.set_canvas_camera(cam);
                if self.canvas_pan_can_live_only() {
                    tx.live_only();
                } else {
                    self.canvas.cull_bounds.set(None);
                }
            }
            crate::viewport::WheelOutcome::Ended => {
                tx.live_only();
            }
        }
        true
    }

    pub fn canvas_magnify(&mut self, ev: &MagnifyEvent, tx: &mut Tx) {
        if self.canvas.peek.is_some() || self.canvas.stepped_in.is_some() {
            return;
        }
        self.canvas_zoom_about_local(ev.x, ev.y, 1.0 + ev.delta, tx);
    }

    pub fn canvas_zoom_about_local(&mut self, lx: f32, ly: f32, factor: f32, tx: &mut Tx) {
        self.canvas.viewport.stop();
        self.canvas.step_in_return_cam = None;
        let cur = self.canvas_camera();
        let next2d = cur.as_2d().zoom_about([lx, ly], factor, (MIN_ZOOM, MAX_ZOOM));
        let new_z = next2d.zoom;
        let cam = CanvasCamera::from_2d(next2d, true);
        self.set_canvas_camera(cam);
        // Stage 8: zooming far into a nested canvas enters it; zooming far out leaves back to parent.
        let mut switched_canvas = false;
        if factor > 1.0 && new_z >= 2.2 {
            let world_pt = [(lx - cam.pan[0]) / cam.zoom, (ly - cam.pan[1]) / cam.zoom];
            let target_rel = self.canvas.doc.as_ref().and_then(|doc| {
                doc.nodes
                    .iter()
                    .rev()
                    .find(|n| {
                        n.kind == "canvas"
                            && world_pt[0] >= n.x as f32
                            && world_pt[0] <= (n.x + n.width) as f32
                            && world_pt[1] >= n.y as f32
                            && world_pt[1] <= (n.y + n.height) as f32
                    })
                    .and_then(|n| n.file.clone())
            });
            if let Some(rel) = target_rel
                && !self.canvas_is_cycle(&rel)
                && self.canvases().contains_key(&rel)
            {
                self.canvas_enter_nested(&rel, tx);
                switched_canvas = true;
            }
        } else if factor < 1.0 && new_z <= 0.32 && !self.canvas.canvas_stack.is_empty() {
            self.canvas_leave_nested(None, tx);
            switched_canvas = true;
        }
        if !switched_canvas {
            if self.canvas_pan_can_live_only() {
                tx.live_only();
            } else {
                self.canvas.cull_bounds.set(None);
            }
        }
    }

    pub fn canvas_zoom_step(&mut self, factor: f32, tx: &mut Tx) {
        let sr = self.canvas.stage_rect.get();
        self.canvas_zoom_about_local(sr[2] * 0.5, sr[3] * 0.5, factor, tx);
    }

    pub fn canvas_zoom_reset(&mut self, tx: &mut Tx) {
        let sr = self.canvas.stage_rect.get();
        let cam = self.canvas_camera();
        self.canvas_zoom_about_local(sr[2] * 0.5, sr[3] * 0.5, 1.0 / cam.zoom, tx);
    }

    /// Reads any persisted per-element `(viewZoom, viewPan)` stored on `card_id` in the active canvas.
    pub(crate) fn canvas_card_saved_view_camera(&self, card_id: &str) -> Option<(f32, Option<[f32; 2]>)> {
        let doc = self.canvas.doc.as_ref()?;
        let node = doc.nodes.iter().find(|n| n.id == card_id)?;
        let z = node.prop_f64("viewZoom").filter(|v| v.is_finite() && *v > 0.0)? as f32;
        let pan = node
            .props
            .get("viewPan")
            .and_then(|v| v.as_array())
            .filter(|a| a.len() == 2)
            .and_then(|a| Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32]))
            .filter(|p| p[0].is_finite() && p[1].is_finite());
        Some((z, pan))
    }

    /// Persists or clears per-element `viewZoom` / `viewPan` on `card_id` in `.canvas` without
    /// polluting the canvas undo stack.
    pub(crate) fn canvas_save_card_view_zoom(&mut self, card_id: &str, zoom: Option<f32>, pan: Option<[f32; 2]>) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(doc) = &mut self.canvas.doc else { return };
        let Some(node) = doc.nodes.iter_mut().find(|n| n.id == card_id) else { return };
        let round2 = |v: f32| ((v as f64) * 100.0).round() / 100.0;
        let next_z = zoom.filter(|v| v.is_finite() && *v > 0.0).map(round2);
        let next_p = pan
            .filter(|p| p[0].is_finite() && p[1].is_finite())
            .map(|p| [round2(p[0]), round2(p[1])]);
        let prev_z = node.prop_f64("viewZoom");
        let prev_p = node
            .props
            .get("viewPan")
            .and_then(|v| v.as_array())
            .filter(|a| a.len() == 2)
            .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]));
        if prev_z == next_z && prev_p == next_p {
            return;
        }
        match next_z {
            Some(z) => {
                node.props.insert("viewZoom".into(), serde_json::json!(z));
            }
            None => {
                node.props.remove("viewZoom");
            }
        }
        match next_p {
            Some(p) if next_z.is_some() => {
                node.props.insert("viewPan".into(), serde_json::json!([p[0], p[1]]));
            }
            _ => {
                node.props.remove("viewPan");
            }
        }
        self.save_active_canvas();
    }

    /// Zooms the currently mounted text-based view (`Preview`, `Source`, `Edit`, `Board` columns)
    /// independently of global app text size and persists the level onto its canvas card.
    pub(crate) fn canvas_zoom_mounted_text(&mut self, factor: Option<f32>, _tx: &mut Tx) {
        let next = match factor {
            None => None,
            Some(f) if f.is_finite() && f > 0.0 => {
                let cur = self.reader.text_zoom.unwrap_or(1.0);
                let z = (cur * f).clamp(0.5, 2.5);
                if (z - 1.0).abs() < 0.02 {
                    None
                } else {
                    Some((z * 100.0).round() / 100.0)
                }
            }
            Some(_) => return,
        };
        self.reader.text_zoom = next;
        if let ViewId::Card(cid) = self.active_view.clone() {
            self.canvas_save_card_view_zoom(&cid, next, None);
        }
    }

    /// Fits either the selected cards (if `prefer_selection` and non-empty) or every node on the canvas.
    pub fn canvas_fit_all(&mut self, prefer_selection: bool) {
        let Some(doc) = &self.canvas.doc else { return };
        let sr = self.canvas.stage_rect.get();
        let vw = sr[2].max(320.0);
        let vh = sr[3].max(240.0);
        let targets: Vec<&CanvasNode> = if prefer_selection && !self.canvas.selected.is_empty() {
            let group_members = selected_member_ids(doc, &self.canvas.selected);
            doc.nodes
                .iter()
                .filter(|n| n.kind != "group" && (self.canvas.is_selected(&n.id) || group_members.contains(&n.id)))
                .collect()
        } else {
            doc.nodes.iter().filter(|n| n.kind != "group").collect()
        };
        if targets.is_empty() {
            let cam = CanvasCamera { pan: [vw * 0.12, vh * 0.12], zoom: 1.0, fitted: true };
            self.set_canvas_camera(cam);
            return;
        }
        let mut x0 = f32::MAX;
        let mut y0 = f32::MAX;
        let mut x1 = f32::MIN;
        let mut y1 = f32::MIN;
        for n in targets {
            x0 = x0.min(n.x as f32);
            y0 = y0.min(n.y as f32);
            x1 = x1.max((n.x + n.width) as f32);
            y1 = y1.max((n.y + n.height) as f32);
        }
        let pad = 64.0f32.min(vw * 0.12).min(vh * 0.12);
        // Reserve bottom clearance so cards never land behind the overview or floating toolbar.
        let bottom_clear = if !prefer_selection && vh >= 420.0 { 132.0f32 } else { pad };
        let usable_h = (vh - pad - bottom_clear).max(120.0);
        let bw = (x1 - x0).max(1.0);
        let bh = (y1 - y0).max(1.0);
        let zoom = ((vw - 2.0 * pad) / bw).min(usable_h / bh).clamp(MIN_ZOOM, 1.25);
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        let view_cy = pad + usable_h * 0.5;
        let cam = CanvasCamera {
            pan: [vw * 0.5 - cx * zoom, view_cy - cy * zoom],
            zoom,
            fitted: true,
        };
        if prefer_selection {
            self.canvas_glide_to(cam, None);
        } else {
            self.set_canvas_camera(cam);
        }
    }

    /// Fits with an animated glide (used by the `F` key and toolbar Fit button).
    pub fn canvas_fit_glide(&mut self, prefer_selection: bool, tx: &mut Tx) {
        let before = self.canvas_camera();
        let was_fitted = before.fitted;
        self.canvas_fit_all(prefer_selection);
        if was_fitted && self.canvas.viewport.is_gliding() {
            tx.wake_after(Duration::from_millis(16));
        }
    }

    /// Pans the canvas so world coordinate `[wx, wy]` sits at the center of the viewport (from Overview).
    pub fn canvas_center_on_world(&mut self, world: [f32; 2], tx: &mut Tx) {
        self.canvas.viewport.stop();
        let sr = self.canvas.stage_rect.get();
        let mut cam = self.canvas_camera();
        cam.pan[0] = sr[2] * 0.5 - world[0] * cam.zoom;
        cam.pan[1] = sr[3] * 0.5 - world[1] * cam.zoom;
        cam.fitted = true;
        self.set_canvas_camera(cam);
        if self.canvas_pan_can_live_only() {
            tx.live_only();
        } else {
            self.canvas.cull_bounds.set(None);
        }
    }

    /// Focuses and selects a specific card by ID (used by lifted-block placeholders & Find).
    pub fn canvas_focus_card_impl(&mut self, card_id: &str) {
        let Some(doc) = &self.canvas.doc else { return };
        let Some(n) = doc.nodes.iter().find(|n| n.id == card_id) else { return };
        let center = [(n.x + n.width * 0.5) as f32, (n.y + n.height * 0.5) as f32];
        self.canvas.selected = vec![card_id.to_string()];
        let sr = self.canvas.stage_rect.get();
        let mut cam = self.canvas_camera();
        cam.pan[0] = sr[2] * 0.5 - center[0] * cam.zoom;
        cam.pan[1] = sr[3] * 0.5 - center[1] * cam.zoom;
        cam.fitted = true;
        self.canvas_glide_to(cam, None);
    }

    // -------------------------------------------------------------------------
    // Stage & Card Pointer Interaction (Pan, Marquee, Select, Move, Snap, Resize)
    // -------------------------------------------------------------------------

    pub fn canvas_stage_drag(&mut self, d: &Drag, middle: bool, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        self.canvas.viewport.stop();
        let wp = d.window_point();
        match d.phase {
            Phase::Down => {
                self.canvas.last_pointer = Some(wp);
                let was_in_element = self.canvas.stepped_in.is_some()
                    || self.canvas.editing_text.is_some()
                    || self.canvas.lifted_edit_session.is_some();
                self.canvas_commit_text_edit();
                self.canvas_commit_edge_edit();
                self.canvas_commit_line_edit();
                self.canvas_commit_lifted_edit();
                self.canvas.format_sub = None;
                self.canvas.connect_from = None;
                self.canvas.stepped_in = None;
                let pan_mode = middle || self.canvas.space_held || self.canvas.tool == CanvasTool::Hand;
                if !pan_mode && self.canvas.tool == CanvasTool::Select {
                    let world = self.canvas_win_to_world(wp);
                    if let Some(eid) = self.canvas_hit_edge_at_world(world) {
                        self.canvas_select_edge(&eid, tx);
                        if was_in_element {
                            self.canvas_restore_step_in_camera(tx);
                        }
                        return;
                    }
                }
                self.canvas.selected_edge = None;
                if pan_mode {
                    self.canvas.step_in_return_cam = None;
                    self.canvas.drag = Some(CanvasDrag::Pan { last: wp });
                } else if self.canvas.tool == CanvasTool::Pen {
                    self.canvas.step_in_return_cam = None;
                    let world = self.canvas_win_to_world(wp);
                    self.canvas.selected.clear();
                    self.canvas.drag = Some(CanvasDrag::Pen { points: vec![world] });
                } else if self.canvas.tool == CanvasTool::AutoShape {
                    self.canvas.step_in_return_cam = None;
                    let world = self.canvas_win_to_world(wp);
                    self.canvas.selected.clear();
                    self.canvas.drag = Some(CanvasDrag::AutoShape { points: vec![world] });
                } else if self.canvas.tool == CanvasTool::Line {
                    self.canvas.step_in_return_cam = None;
                    let world = self.canvas_win_to_world(wp);
                    let zoom = self.canvas_camera().zoom.max(0.1);
                    let now = crate::app::now_ns() as f64 / 1e9;
                    if let Some(mut draft) = self.canvas.line_draft.take() {
                        let last_pt = *draft.points.last().unwrap_or(&world);
                        let close_dist_px = pt_dist(world, draft.points[0]) * zoom;
                        let double_dist_px = pt_dist(world, draft.last_click_world) * zoom;
                        let same_last_px = pt_dist(world, last_pt) * zoom;
                        if draft.points.len() >= 3 && close_dist_px <= 14.0 {
                            self.canvas_finish_polyline(draft.points, true, false, true, tx);
                        } else if draft.points.len() >= 2
                            && (((now - draft.last_click_at) <= 0.42 && double_dist_px <= 14.0)
                                || same_last_px <= 6.0)
                        {
                            self.canvas_finish_polyline(draft.points, false, false, true, tx);
                        } else {
                            let pt = snapped_line_point(last_pt, world, tx.mods().shift);
                            draft.points.push(pt);
                            draft.cursor = pt;
                            draft.snap_close = false;
                            draft.last_click_world = pt;
                            draft.last_click_at = now;
                            self.canvas.line_draft = Some(draft);
                        }
                    } else {
                        self.canvas.selected.clear();
                        self.canvas.drag = Some(CanvasDrag::LineDrag {
                            start_world: world,
                            cur_world: world,
                            dragging: false,
                        });
                    }
                } else if let CanvasTool::Shape(kind) = self.canvas.tool {
                    self.canvas.step_in_return_cam = None;
                    let world = self.canvas_win_to_world(wp);
                    self.canvas.selected.clear();
                    self.canvas.drag = Some(CanvasDrag::Shape {
                        kind,
                        start_world: world,
                        cur_world: world,
                    });
                } else if was_in_element {
                    self.canvas_restore_step_in_camera(tx);
                } else {
                    let additive = tx.mods().shift;
                    let base = if additive { self.canvas.selected.clone() } else { Vec::new() };
                    if !additive {
                        self.canvas.selected.clear();
                    }
                    self.canvas.drag = Some(CanvasDrag::Marquee { start: wp, cur: wp, base });
                }
            }
            Phase::Move => match self.canvas.drag.clone() {
                Some(CanvasDrag::Pan { last }) => {
                    let mut cam = self.canvas_camera();
                    cam.pan[0] += wp[0] - last[0];
                    cam.pan[1] += wp[1] - last[1];
                    cam.fitted = true;
                    self.set_canvas_camera(cam);
                    self.canvas.drag = Some(CanvasDrag::Pan { last: wp });
                    if self.canvas_pan_can_live_only() {
                        tx.live_only();
                    } else {
                        self.canvas.cull_bounds.set(None);
                    }
                }
                Some(CanvasDrag::Marquee { start, base, .. }) => {
                    let a = self.canvas_win_to_world(start);
                    let b = self.canvas_win_to_world(wp);
                    let rx0 = a[0].min(b[0]);
                    let ry0 = a[1].min(b[1]);
                    let rx1 = a[0].max(b[0]);
                    let ry1 = a[1].max(b[1]);
                    let mut sel = base.clone();
                    if let Some(doc) = &self.canvas.doc {
                        for n in &doc.nodes {
                            if n.kind == "group" || !in_group_scope(doc, &n.id, &self.canvas.group_scope) {
                                continue;
                            }
                            let nx0 = n.x as f32;
                            let ny0 = n.y as f32;
                            let nx1 = (n.x + n.width) as f32;
                            let ny1 = (n.y + n.height) as f32;
                            if nx0 <= rx1 && nx1 >= rx0 && ny0 <= ry1 && ny1 >= ry0 {
                                let eff = enclosing_group_outside_scope(doc, &n.id, &self.canvas.group_scope)
                                    .unwrap_or_else(|| n.id.clone());
                                if !sel.contains(&eff) {
                                    sel.push(eff);
                                }
                            }
                        }
                    }
                    self.canvas.selected = sel;
                    self.canvas.drag = Some(CanvasDrag::Marquee { start, cur: wp, base });
                }
                Some(CanvasDrag::Pen { mut points }) => {
                    let world = self.canvas_win_to_world(wp);
                    let far = points.last().is_none_or(|p| {
                        let dx = world[0] - p[0];
                        let dy = world[1] - p[1];
                        dx * dx + dy * dy >= 9.0
                    });
                    if far {
                        points.push(world);
                    }
                    self.canvas.drag = Some(CanvasDrag::Pen { points });
                }
                Some(CanvasDrag::AutoShape { mut points }) => {
                    let world = self.canvas_win_to_world(wp);
                    let far = points.last().is_none_or(|p| {
                        let dx = world[0] - p[0];
                        let dy = world[1] - p[1];
                        dx * dx + dy * dy >= 9.0
                    });
                    if far {
                        points.push(world);
                    }
                    self.canvas.drag = Some(CanvasDrag::AutoShape { points });
                }
                Some(CanvasDrag::LineDrag { start_world, mut cur_world, mut dragging }) => {
                    let world = self.canvas_win_to_world(wp);
                    let zoom = self.canvas_camera().zoom.max(0.1);
                    if !dragging && pt_dist(start_world, world) * zoom >= 6.0 {
                        dragging = true;
                    }
                    if dragging {
                        cur_world = snapped_line_point(start_world, world, tx.mods().shift);
                    }
                    self.canvas.drag = Some(CanvasDrag::LineDrag {
                        start_world,
                        cur_world,
                        dragging,
                    });
                }
                Some(CanvasDrag::Shape { kind, start_world, .. }) => {
                    let world = self.canvas_win_to_world(wp);
                    self.canvas.drag = Some(CanvasDrag::Shape {
                        kind,
                        start_world,
                        cur_world: world,
                    });
                }
                _ => {}
            },
            Phase::Up => {
                match self.canvas.drag.take() {
                    Some(CanvasDrag::Pen { points }) => {
                        if points.len() >= 2 {
                            self.canvas_finish_ink_stroke(points, tx);
                        }
                    }
                    Some(CanvasDrag::AutoShape { points }) => {
                        if points.len() >= 2 {
                            self.canvas_finish_autoshape(points, tx);
                        }
                    }
                    Some(CanvasDrag::LineDrag { start_world, cur_world, dragging }) => {
                        if dragging && pt_dist(start_world, cur_world) >= 4.0 {
                            self.canvas_finish_polyline(vec![start_world, cur_world], false, false, true, tx);
                        } else {
                            let now = crate::app::now_ns() as f64 / 1e9;
                            self.canvas.line_draft = Some(CanvasLineDraft {
                                points: vec![start_world],
                                cursor: start_world,
                                snap_close: false,
                                last_click_world: start_world,
                                last_click_at: now,
                            });
                        }
                    }
                    Some(CanvasDrag::Shape { kind, start_world, cur_world }) => {
                        let dx = (cur_world[0] - start_world[0]).abs();
                        let dy = (cur_world[1] - start_world[1]).abs();
                        if dx >= 14.0 || dy >= 14.0 {
                            let x0 = start_world[0].min(cur_world[0]) as f64;
                            let y0 = start_world[1].min(cur_world[1]) as f64;
                            let w = (dx as f64).max(if kind == "line" { 24.0 } else { 40.0 });
                            let h = (dy as f64).max(if kind == "line" { 24.0 } else { 32.0 });
                            let flip = (cur_world[0] < start_world[0]) != (cur_world[1] < start_world[1]);
                            self.canvas_new_shape_rect(kind, x0, y0, w, h, flip, tx);
                        } else {
                            self.canvas_new_shape(kind, start_world, tx);
                        }
                    }
                    _ => {}
                }
                self.canvas.snap_guides.clear();
            }
        }
    }

    pub fn canvas_card_press(&mut self, id: &str, shift: bool, tx: &mut Tx) {
        self.canvas_commit_text_edit();
        self.canvas_commit_edge_edit();
        if self.canvas.editing_line.as_ref().is_some_and(|e| e.node_id != id) {
            self.canvas_commit_line_edit();
        }
        self.canvas_commit_lifted_edit();
        if matches!(
            self.canvas.tool,
            CanvasTool::Pen | CanvasTool::Shape(_) | CanvasTool::Line | CanvasTool::AutoShape
        ) {
            return;
        }
        self.canvas.selected_edge = None;
        self.canvas.format_sub = None;
        let effective = self
            .canvas
            .doc
            .as_ref()
            .and_then(|d| enclosing_group_outside_scope(d, id, &self.canvas.group_scope))
            .unwrap_or_else(|| id.to_string());
        if self.canvas.tool == CanvasTool::Connect {
            if let Some(from) = self.canvas.connect_from.take() {
                if from != effective {
                    self.canvas_add_edge(&from, &effective, "", false, tx);
                    self.canvas.tool = CanvasTool::Select;
                    self.canvas.selected = vec![effective];
                }
            } else {
                self.canvas.connect_from = Some(effective.clone());
                self.canvas.selected = vec![effective];
            }
            self.keys_to_note(tx);
            return;
        }
        if self.canvas.stepped_in.as_deref() != Some(effective.as_str()) {
            self.canvas.stepped_in = None;
            self.canvas.step_in_return_cam = None;
        }
        if shift {
            if self.canvas.shift_added_on_down.take().as_deref() == Some(effective.as_str()) {
                // Already added on pointer-down for this click.
            } else if let Some(pos) = self.canvas.selected.iter().position(|s| s == &effective) {
                self.canvas.selected.remove(pos);
            } else {
                self.canvas.selected.push(effective);
            }
        } else {
            self.canvas.shift_added_on_down = None;
            self.canvas.selected = vec![effective];
        }
        self.keys_to_note(tx);
    }

    pub fn canvas_card_double_press(&mut self, id: &str, tx: &mut Tx) {
        let effective = self
            .canvas
            .doc
            .as_ref()
            .and_then(|d| enclosing_group_outside_scope(d, id, &self.canvas.group_scope))
            .unwrap_or_else(|| id.to_string());
        let entered_group = effective != id;
        self.canvas.selected = vec![effective];
        self.canvas_step_in(tx);
        if entered_group {
            let next_sel = self
                .canvas
                .doc
                .as_ref()
                .and_then(|d| enclosing_group_outside_scope(d, id, &self.canvas.group_scope))
                .unwrap_or_else(|| id.to_string());
            self.canvas.selected = vec![next_sel];
        }
    }

    pub fn canvas_card_drag(&mut self, id: &str, d: &Drag, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        if self.canvas.space_held || self.canvas.tool == CanvasTool::Hand {
            self.canvas_stage_drag(d, true, tx);
            return;
        }
        if matches!(
            self.canvas.tool,
            CanvasTool::Pen | CanvasTool::Shape(_) | CanvasTool::Line | CanvasTool::AutoShape
        ) {
            self.canvas_stage_drag(d, false, tx);
            return;
        }
        if self.canvas.tool == CanvasTool::Connect {
            return;
        }
        let effective = self
            .canvas
            .doc
            .as_ref()
            .and_then(|doc| enclosing_group_outside_scope(doc, id, &self.canvas.group_scope))
            .unwrap_or_else(|| id.to_string());
        let id = effective.as_str();
        let wp = d.window_point();
        let world = self.canvas_win_to_world(wp);
        match d.phase {
            Phase::Down => {
                self.canvas_commit_text_edit();
                self.canvas_commit_edge_edit();
                self.canvas.selected_edge = None;
                if self.canvas.stepped_in.as_deref() != Some(id) {
                    self.canvas.stepped_in = None;
                    self.canvas.step_in_return_cam = None;
                }
                self.canvas.shift_added_on_down = None;
                if !self.canvas.is_selected(id) {
                    if tx.mods().shift {
                        self.canvas.selected.push(id.to_string());
                        self.canvas.shift_added_on_down = Some(id.to_string());
                    } else {
                        self.canvas.selected = vec![id.to_string()];
                    }
                }
                let Some(doc) = self.canvas.doc.clone() else { return };
                // Include all recursive members of any selected group so groups move as one unit!
                let mut move_set: HashSet<String> = self.canvas.selected.iter().cloned().collect();
                for sid in self.canvas.selected.clone() {
                    move_set.extend(group_descendants(&doc, &sid));
                }
                let origins: Vec<(String, [f32; 2])> = doc
                    .nodes
                    .iter()
                    .filter(|n| move_set.contains(&n.id))
                    .map(|n| (n.id.clone(), [n.x as f32, n.y as f32]))
                    .collect();
                self.canvas.drag = Some(CanvasDrag::Move {
                    start_world: world,
                    origins,
                    before: doc,
                    moved: false,
                });
            }
            Phase::Move => {
                let Some(CanvasDrag::Move { start_world, origins, before, mut moved }) = self.canvas.drag.clone() else {
                    return;
                };
                let mut dx = world[0] - start_world[0];
                let mut dy = world[1] - start_world[1];
                if !moved && (dx.abs() + dy.abs()) < 2.0 {
                    return;
                }
                moved = true;
                let mut guides = Vec::new();
                // Snap against unselected cards unless Alt is held (`Behaviour` board).
                if !tx.mods().alt
                    && let Some(doc) = &self.canvas.doc
                {
                    let moving_ids: HashSet<&str> = origins.iter().map(|(s, _)| s.as_str()).collect();
                    let (mut mx0, mut my0, mut mx1, mut my1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                    for (oid, orig) in &origins {
                        if let Some(n) = doc.nodes.iter().find(|n| &n.id == oid) {
                            mx0 = mx0.min(orig[0] + dx);
                            my0 = my0.min(orig[1] + dy);
                            mx1 = mx1.max(orig[0] + dx + n.width as f32);
                            my1 = my1.max(orig[1] + dy + n.height as f32);
                        }
                    }
                    let mcx = (mx0 + mx1) * 0.5;
                    let mcy = (my0 + my1) * 0.5;
                    let mut best_x: Option<(f32, f32, f32, f32)> = None;
                    let mut best_y: Option<(f32, f32, f32, f32)> = None;
                    for other in &doc.nodes {
                        if other.kind == "group" || moving_ids.contains(other.id.as_str()) {
                            continue;
                        }
                        let ox0 = other.x as f32;
                        let oy0 = other.y as f32;
                        let ox1 = (other.x + other.width) as f32;
                        let oy1 = (other.y + other.height) as f32;
                        let ocx = (ox0 + ox1) * 0.5;
                        let ocy = (oy0 + oy1) * 0.5;
                        for (m_val, o_val) in [(mx0, ox0), (mx1, ox1), (mcx, ocx), (mx0, ox1), (mx1, ox0)] {
                            let d = o_val - m_val;
                            if d.abs() <= SNAP_THRESH && best_x.is_none_or(|b| d.abs() < b.0.abs()) {
                                best_x = Some((d, o_val, my0.min(oy0) - 16.0, my1.max(oy1) + 16.0));
                            }
                        }
                        for (m_val, o_val) in [(my0, oy0), (my1, oy1), (mcy, ocy), (my0, oy1), (my1, oy0)] {
                            let d = o_val - m_val;
                            if d.abs() <= SNAP_THRESH && best_y.is_none_or(|b| d.abs() < b.0.abs()) {
                                best_y = Some((d, o_val, mx0.min(ox0) - 16.0, mx1.max(ox1) + 16.0));
                            }
                        }
                    }
                    if let Some((sd, at, lo, hi)) = best_x {
                        dx += sd;
                        guides.push(SnapGuide { vertical: true, at, lo, hi });
                    }
                    if let Some((sd, at, lo, hi)) = best_y {
                        dy += sd;
                        guides.push(SnapGuide { vertical: false, at, lo, hi });
                    }
                }
                if let Some(doc) = &mut self.canvas.doc {
                    for (oid, orig) in &origins {
                        if let Some(n) = doc.nodes.iter_mut().find(|n| &n.id == oid) {
                            n.x = (orig[0] + dx).round() as f64;
                            n.y = (orig[1] + dy).round() as f64;
                        }
                    }
                    refit_groups(doc);
                }
                self.canvas.snap_guides = guides;
                self.canvas.drag = Some(CanvasDrag::Move { start_world, origins, before, moved });
            }
            Phase::Up => {
                if let Some(CanvasDrag::Move { before, moved, .. }) = self.canvas.drag.take()
                    && moved
                {
                    // Stage 6: dropping a lifted block card onto its own source note puts it back;
                    // dropping onto another note offers to move the Markdown text there.
                    let drop_action = if self.canvas.selected.len() == 1 {
                        let lid = &self.canvas.selected[0];
                        self.canvas.doc.as_ref().and_then(|doc| {
                            let lifted = doc.nodes.iter().find(|n| &n.id == lid && n.kind == "file" && n.blocks().is_some())?;
                            let lfile = lifted.file.as_deref()?;
                            let cx = lifted.x + lifted.width * 0.5;
                            let cy = lifted.y + lifted.height * 0.5;
                            let target = doc.nodes.iter().rev().find(|n| {
                                n.id != lifted.id
                                    && n.kind == "file"
                                    && n.blocks().is_none()
                                    && n.file.as_deref().is_some_and(is_note_path)
                                    && cx >= n.x
                                    && cx <= n.x + n.width
                                    && cy >= n.y
                                    && cy <= n.y + n.height
                            })?;
                            let tfile = target.file.as_deref()?;
                            Some((lifted.id.clone(), lfile.to_string(), target.id.clone(), tfile.to_string()))
                        })
                    } else {
                        None
                    };
                    if let Some((lifted_id, lfile, target_id, tfile)) = drop_action {
                        if lfile == tfile {
                            // Restore before so Put back is one clean undo step.
                            self.canvas.doc = Some(before);
                            self.canvas_put_back(&lifted_id, tx);
                        } else if !self.is_note_locked_file(&lfile) && !self.is_note_locked_file(&tfile) {
                            self.push_canvas_undo(before);
                            self.save_active_canvas();
                            self.open_menu(
                                MenuOf::CanvasMoveBlock { lifted_id, target_id },
                                (wp[0], wp[1]),
                                tx,
                            );
                        } else {
                            self.push_canvas_undo(before);
                            self.save_active_canvas();
                            self.toast("Cannot move text to or from a locked note", tx);
                        }
                    } else {
                        self.push_canvas_undo(before);
                        self.save_active_canvas();
                    }
                }
                self.canvas.snap_guides.clear();
            }
        }
    }

    pub fn canvas_resize_drag(&mut self, id: &str, handle: ResizeHandle, d: &Drag, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let world = self.canvas_win_to_world(d.window_point());
        match d.phase {
            Phase::Down => {
                let Some(doc) = self.canvas.doc.clone() else { return };
                let Some(n) = doc.nodes.iter().find(|n| n.id == id) else { return };
                let orig_font_px = matches!(n.kind.as_str(), "text" | "shape")
                    .then(|| CanvasNodeStyle::from_node(n).font_size_px);
                let orig_points = (n.kind == "ink"
                    || (n.kind == "shape" && n.prop_str("shape") == Some("line")))
                    .then(|| {
                        if n.kind == "shape" {
                            line_node_points(n)
                        } else {
                            n.props
                                .get("points")
                                .and_then(|v| v.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|p| {
                                            let pair = p.as_array()?;
                                            Some([pair.first()?.as_f64()? as f32, pair.get(1)?.as_f64()? as f32])
                                        })
                                        .collect::<Vec<[f32; 2]>>()
                                })
                                .unwrap_or_default()
                        }
                    });
                self.canvas.drag = Some(CanvasDrag::Resize {
                    id: id.to_string(),
                    handle,
                    start_world: world,
                    orig: [n.x as f32, n.y as f32, n.width as f32, n.height as f32],
                    orig_font_px,
                    orig_points,
                    before: doc,
                    moved: false,
                });
            }
            Phase::Move => {
                let Some(CanvasDrag::Resize {
                    id,
                    handle,
                    start_world,
                    orig,
                    orig_font_px,
                    orig_points,
                    before,
                    mut moved,
                }) = self.canvas.drag.clone()
                else {
                    return;
                };
                let dx = world[0] - start_world[0];
                let dy = world[1] - start_world[1];
                if !moved && (dx.abs() + dy.abs()) < 1.5 {
                    return;
                }
                moved = true;
                let (min_w, min_h) = self
                    .canvas
                    .doc
                    .as_ref()
                    .and_then(|doc| doc.nodes.iter().find(|n| n.id == id))
                    .map(|n| match n.kind.as_str() {
                        "shape" if n.prop_str("shape") == Some("line") => (40.0f32, 24.0f32),
                        "text" | "shape" | "ink" => (64.0f32, 36.0f32),
                        _ => (160.0f32, 72.0f32),
                    })
                    .unwrap_or((160.0f32, 72.0f32));
                let (x, mut w) = match handle {
                    ResizeHandle::Ne | ResizeHandle::Se => (orig[0], (orig[2] + dx).max(min_w)),
                    ResizeHandle::Nw | ResizeHandle::Sw => {
                        let nw = (orig[2] - dx).max(min_w);
                        (orig[0] + (orig[2] - nw), nw)
                    }
                };
                let (y, mut h) = match handle {
                    ResizeHandle::Se | ResizeHandle::Sw => (orig[1], (orig[3] + dy).max(min_h)),
                    ResizeHandle::Ne | ResizeHandle::Nw => {
                        let nh = (orig[3] - dy).max(min_h);
                        (orig[1] + (orig[3] - nh), nh)
                    }
                };
                // Snap resized edges unless Alt is held.
                let mut guides = Vec::new();
                if !tx.mods().alt
                    && let Some(doc) = &self.canvas.doc
                {
                    let x1 = x + w;
                    let y1 = y + h;
                    for other in &doc.nodes {
                        if other.id == id {
                            continue;
                        }
                        let ox0 = other.x as f32;
                        let oy0 = other.y as f32;
                        let ox1 = (other.x + other.width) as f32;
                        let oy1 = (other.y + other.height) as f32;
                        if matches!(handle, ResizeHandle::Ne | ResizeHandle::Se) {
                            for ov in [ox0, ox1] {
                                if (ov - x1).abs() <= SNAP_THRESH {
                                    w = (ov - x).max(min_w);
                                    guides.push(SnapGuide { vertical: true, at: ov, lo: y.min(oy0) - 12.0, hi: y1.max(oy1) + 12.0 });
                                    break;
                                }
                            }
                        }
                        if matches!(handle, ResizeHandle::Se | ResizeHandle::Sw) {
                            for ov in [oy0, oy1] {
                                if (ov - y1).abs() <= SNAP_THRESH {
                                    h = (ov - y).max(min_h);
                                    guides.push(SnapGuide { vertical: false, at: ov, lo: x.min(ox0) - 12.0, hi: x1.max(ox1) + 12.0 });
                                    break;
                                }
                            }
                        }
                    }
                }
                let is_corner = true;
                let sx = w / orig[2].max(1.0);
                let sy = h / orig[3].max(1.0);
                if let Some(doc) = &mut self.canvas.doc {
                    if let Some(n) = doc.nodes.iter_mut().find(|n| n.id == id) {
                        let is_plain_text = n.kind == "text" && n.prop_bool("sticky") != Some(true);
                        if is_plain_text && is_corner && let Some(base_px) = orig_font_px {
                            // Scale plain text boxes proportionally by font size and refit the box
                            // tightly around the text with consistent paddings (single & multiline).
                            let scale = (sx * sy).sqrt();
                            let scaled = (base_px * scale).clamp(10.0, 144.0);
                            let rounded = ((scaled as f64) * 10.0).round() / 10.0;
                            n.props.insert("fontSizePx".into(), serde_json::json!(rounded));
                            let style = CanvasNodeStyle::from_node(n);
                            let (fit_w, fit_h) =
                                canvas_measure_text_box(node_text(n), style.font, style.font_size_px, None);
                            let nx = match handle {
                                ResizeHandle::Ne | ResizeHandle::Se => orig[0],
                                ResizeHandle::Nw | ResizeHandle::Sw => orig[0] + orig[2] - fit_w,
                            };
                            let ny = match handle {
                                ResizeHandle::Se | ResizeHandle::Sw => orig[1],
                                ResizeHandle::Ne | ResizeHandle::Nw => orig[1] + orig[3] - fit_h,
                            };
                            n.x = nx.round() as f64;
                            n.y = ny.round() as f64;
                            n.width = fit_w.round() as f64;
                            n.height = fit_h.round() as f64;
                        } else {
                            n.x = x.round() as f64;
                            n.y = y.round() as f64;
                            n.width = w.round() as f64;
                            n.height = h.round() as f64;
                            // Excalidraw-style proportional zoom on corner resize for sticky notes
                            // and shapes: font scales smoothly with box size.
                            if is_corner
                                && let Some(base_px) = orig_font_px
                            {
                                let scale = (sx * sy).sqrt();
                                let scaled = (base_px * scale).clamp(10.0, 144.0);
                                let rounded = ((scaled as f64) * 10.0).round() / 10.0;
                                n.props.insert("fontSizePx".into(), serde_json::json!(rounded));
                            }
                            // Freehand ink strokes scale their point coordinates with the resized box.
                            if let Some(ref pts) = orig_points
                                && !pts.is_empty()
                            {
                                let scaled_pts: Vec<serde_json::Value> = pts
                                    .iter()
                                    .map(|p| {
                                        let px = (((p[0] * sx) as f64) * 10.0).round() / 10.0;
                                        let py = (((p[1] * sy) as f64) * 10.0).round() / 10.0;
                                        serde_json::json!([px, py])
                                    })
                                    .collect();
                                n.props.insert("points".into(), serde_json::Value::Array(scaled_pts));
                            }
                        }
                    }
                    refit_groups(doc);
                }
                self.canvas.snap_guides = guides;
                self.canvas.drag = Some(CanvasDrag::Resize {
                    id,
                    handle,
                    start_world,
                    orig,
                    orig_font_px,
                    orig_points,
                    before,
                    moved,
                });
            }
            Phase::Up => {
                if let Some(CanvasDrag::Resize { before, moved, .. }) = self.canvas.drag.take()
                    && moved
                {
                    self.push_canvas_undo(before);
                    self.save_active_canvas();
                }
                self.canvas.snap_guides.clear();
            }
        }
    }

    // -------------------------------------------------------------------------
    // Placing Notes, Text Cards, Images, Layout Picker & Actions
    // -------------------------------------------------------------------------

    /// Places a vault note onto the active canvas at `world_pt`, using the canvas's remembered
    /// view & layout, and optionally opens the shared layout picker with live preview behind it.
    pub fn canvas_place_note_at(&mut self, rel: &str, world_pt: [f32; 2], open_picker: bool, tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let mode = self.canvas.last_view;
        let layout = self.canvas.last_layout;
        let [w, h] = default_card_size(mode);
        let id = next_node_id(&before, "n");
        let mut node = CanvasNode {
            id: id.clone(),
            kind: "file".into(),
            x: (world_pt[0] - w * 0.5).round() as f64,
            y: (world_pt[1] - h * 0.5).round() as f64,
            width: w as f64,
            height: h as f64,
            file: Some(rel.to_string()),
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        };
        set_node_view_and_layout(&mut node, mode, layout);
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.canvas.stepped_in = None;
        if let Some(from) = self.canvas.pending_connect_from.take()
            && from != id
            && let Some(doc) = &mut self.canvas.doc
        {
            let eid = next_edge_id(doc);
            doc.edges.push(CanvasEdge::new(eid, from, id.clone(), "", false));
        }
        self.save_active_canvas();
        if open_picker {
            self.canvas_open_layout_picker(&id, tx);
        }
        Some(id)
    }

    /// Places an attachment (image, PDF, etc.) onto the active canvas at `world_pt`.
    pub fn canvas_place_attachment_at(&mut self, rel: &str, world_pt: [f32; 2], tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let (w, h) = if md::is_image(rel) {
            if let Some(root) = self.vault.as_ref().map(|v| &v.path)
                && let Some(img) = self.images.file(&root.join(rel))
                && let Some([iw, ih]) = self.images.size(&img)
                && iw > 0
                && ih > 0
            {
                let max_w = 380.0f32;
                let s = (max_w / iw as f32).min(1.0);
                ((iw as f32 * s).max(160.0), (ih as f32 * s).max(120.0))
            } else {
                (320.0, 220.0)
            }
        } else {
            (280.0, 96.0)
        };
        let id = next_node_id(&before, "a");
        let node = CanvasNode {
            id: id.clone(),
            kind: "file".into(),
            x: (world_pt[0] - w * 0.5).round() as f64,
            y: (world_pt[1] - h * 0.5).round() as f64,
            width: w.round() as f64,
            height: h.round() as f64,
            file: Some(rel.to_string()),
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.canvas.stepped_in = None;
        if let Some(from) = self.canvas.pending_connect_from.take()
            && from != id
            && let Some(doc) = &mut self.canvas.doc
        {
            let eid = next_edge_id(doc);
            doc.edges.push(CanvasEdge::new(eid, from, id.clone(), "", false));
        }
        self.save_active_canvas();
        let _ = tx;
        Some(id)
    }

    /// Drops a sidebar folder onto the active canvas as a live folder pile (`N7`).
    pub fn canvas_drop_sidebar_folder(&mut self, folder: &str, win_pt: [f32; 2], tx: &mut Tx) {
        let world = self.canvas_win_to_world(win_pt);
        self.canvas_place_pile_at("folder", folder, world, tx);
    }

    /// Drops OS files onto the canvas stage (or onto a specific scene card) (`N10`).
    /// Copies external notes into the vault root, external `.canvas` files into `Canvases/`, and
    /// external images/attachments into `Attachments/`, then places cards at the drop position (or
    /// attaches an image to `target_scene` / a selected scene card).
    pub fn canvas_drop_files(
        &mut self,
        paths: &[std::path::PathBuf],
        target_scene: Option<&str>,
        tx: &mut Tx,
    ) {
        self.drop_over = false;
        let drop_pt = tx
            .drop_point()
            .map(|ev| [ev.window_x, ev.window_y])
            .or_else(|| self.canvas.drop_hover.take());
        self.canvas.drop_hover = None;
        if self.canvas.parse_error.is_some() || paths.is_empty() {
            return;
        }
        let Some(root) = self.vault.as_ref().map(|v| v.path.clone()) else {
            return;
        };
        let mut rels = Vec::new();
        for p in paths {
            let inside = p
                .canonicalize()
                .ok()
                .zip(root.canonicalize().ok())
                .and_then(|(p, r)| p.strip_prefix(&r).ok().map(std::path::Path::to_path_buf));
            if p.is_dir() {
                if let Some(r) = inside
                    && !r.as_os_str().is_empty()
                    && !r.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
                {
                    let rel = r.to_string_lossy().replace('\\', "/");
                    if self.vault.as_ref().is_some_and(|v| v.folders.iter().any(|f| f == &rel)) {
                        rels.push(rel);
                    }
                }
                continue;
            }
            let rel = match inside {
                Some(r) if !r.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) => {
                    r.to_string_lossy().replace('\\', "/")
                }
                _ => {
                    let base = p
                        .file_name()
                        .map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
                    if is_note_path(&base) {
                        let text = match std::fs::read_to_string(p) {
                            Ok(t) => t,
                            Err(e) => {
                                self.toast(&format!("Could not read {}: {e}", p.display()), tx);
                                continue;
                            }
                        };
                        let Some(saved) = self.import_note_in_vault_silent(md::base(&base), &text) else {
                            continue;
                        };
                        saved
                    } else if canvas::is_canvas(&base) {
                        let text = match std::fs::read_to_string(p) {
                            Ok(t) => t,
                            Err(e) => {
                                self.toast(&format!("Could not read {}: {e}", p.display()), tx);
                                continue;
                            }
                        };
                        let Some(saved) = self.import_canvas_in_vault_silent(canvas::canvas_name(&base), &text) else {
                            continue;
                        };
                        saved
                    } else {
                        let bytes = match std::fs::read(p) {
                            Ok(b) => b,
                            Err(e) => {
                                self.toast(&format!("Could not read {}: {e}", p.display()), tx);
                                continue;
                            }
                        };
                        let Some(saved) = self.save_attachment_bytes(&base, &bytes) else {
                            continue;
                        };
                        saved
                    }
                }
            };
            rels.push(rel);
        }
        if rels.is_empty() {
            return;
        }
        // If dropped onto a scene card (or a single scene is selected and an image was dropped),
        // attach the first dropped image directly to that scene.
        let scene_target = target_scene.map(str::to_string).or_else(|| {
            if self.canvas.selected.len() == 1
                && let Some(sid) = self.canvas.selected.first()
                && self
                    .canvas
                    .doc
                    .as_ref()
                    .and_then(|d| d.nodes.iter().find(|n| &n.id == sid))
                    .is_some_and(|n| n.kind == "scene")
            {
                Some(sid.clone())
            } else {
                None
            }
        });
        if let Some(sid) = scene_target
            && let Some(img_rel) = rels.iter().find(|r| md::is_image(r))
        {
            self.canvas_set_scene_image(&sid, img_rel);
            return;
        }
        let mut base = drop_pt
            .map(|pt| self.canvas_win_to_world(pt))
            .unwrap_or_else(|| self.canvas_view_center_world());
        for rel in rels {
            if canvas::is_canvas(&rel) {
                let spot = self.canvas_free_spot(base, 320.0, 220.0);
                self.canvas_place_canvas_at(&rel, spot, tx);
                base[0] = spot[0] + 340.0;
            } else if is_note_path(&rel) {
                let spot = self.canvas_free_spot(base, 340.0, 260.0);
                self.canvas_place_note_at(&rel, spot, false, tx);
                base[0] = spot[0] + 360.0;
            } else if self.vault.as_ref().is_some_and(|v| v.folders.iter().any(|f| f == &rel)) {
                let spot = self.canvas_free_spot(base, 300.0, 240.0);
                self.canvas_place_pile_at("folder", &rel, spot, tx);
                base[0] = spot[0] + 320.0;
            } else {
                let spot = self.canvas_free_spot(base, 280.0, 220.0);
                self.canvas_place_attachment_at(&rel, spot, tx);
                base[0] = spot[0] + 300.0;
            }
        }
    }

    /// Drops external text, URLs, or `file://` URI lists onto the active canvas at the drop point.
    pub fn canvas_drop_text(&mut self, raw: &str, tx: &mut Tx) {
        self.drop_over = false;
        let drop_pt = tx
            .drop_point()
            .map(|ev| [ev.window_x, ev.window_y])
            .or_else(|| self.canvas.drop_hover.take());
        self.canvas.drop_hover = None;
        if self.canvas.parse_error.is_some() {
            return;
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        // Linux file managers sometimes deliver `text/uri-list` as text; route `file://` lines
        // through `canvas_drop_files` so local files land as native notes/canvases/attachments.
        let file_paths: Vec<std::path::PathBuf> = trimmed
            .lines()
            .filter_map(|line| {
                let l = line.trim();
                let rest = l.strip_prefix("file://")?;
                let path_str = rest.strip_prefix("localhost").unwrap_or(rest);
                if !path_str.starts_with('/') {
                    return None;
                }
                let decoded = md::percent_decode(path_str);
                let pb = std::path::PathBuf::from(decoded);
                pb.exists().then_some(pb)
            })
            .collect();
        if !file_paths.is_empty() {
            self.canvas.drop_hover = drop_pt;
            self.canvas_drop_files(&file_paths, None, tx);
            return;
        }
        let world = drop_pt
            .map(|pt| self.canvas_win_to_world(pt))
            .unwrap_or_else(|| self.canvas_view_center_world());
        if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
            && !trimmed.contains(char::is_whitespace)
        {
            let host = trimmed
                .split("://")
                .nth(1)
                .unwrap_or(trimmed)
                .split('/')
                .next()
                .unwrap_or(trimmed);
            self.canvas_new_link(world, trimmed, host, tx);
        } else {
            self.canvas_new_text_card(world, raw, false, tx);
        }
    }

    /// Imports an external Markdown file's text into the vault root under a unique filename without
    /// switching away from the active canvas.
    fn import_note_in_vault_silent(&mut self, base: &str, text: &str) -> Option<String> {
        let v = self.vault.as_mut()?;
        let stem = if base.trim().is_empty() { "Untitled" } else { base.trim() };
        let mut name = format!("{stem}.md");
        let mut k = 2usize;
        while v.files().contains_key(&name) || v.path.join(&name).exists() {
            name = format!("{stem} {k}.md");
            k += 1;
        }
        let body = text.to_string();
        let root = v.path.clone();
        v.put(name.clone(), body.clone());
        let now = crate::app::now_ns();
        v.set_born(name.clone(), now);
        v.set_modified(name.clone(), now);
        self.writer.send(Op::Write {
            root,
            rel: name.clone(),
            text: body,
            expect_rev: None,
        });
        self.rebuild_names();
        self.sync_after_save();
        Some(name)
    }

    /// Imports an external `.canvas` file's JSON into `Canvases/` under a unique filename without
    /// switching away from the active canvas.
    fn import_canvas_in_vault_silent(&mut self, base: &str, text: &str) -> Option<String> {
        let v = self.vault.as_mut()?;
        let stem = if base.trim().is_empty() { "Canvas" } else { base.trim() };
        let dir = canvas::CANVASES_DIR;
        let _ = std::fs::create_dir_all(v.path.join(dir));
        let mut rel = format!("{dir}/{stem}.canvas");
        let mut k = 2usize;
        while v.path.join(&rel).exists() || v.canvases().contains_key(&rel) {
            rel = format!("{dir}/{stem} {k}.canvas");
            k += 1;
        }
        if std::fs::write(v.path.join(&rel), text).is_err() {
            return None;
        }
        if !v.folders.iter().any(|f| f == dir) {
            v.folders.push(dir.to_string());
        }
        v.put_canvas(rel.clone(), text.to_string());
        Some(rel)
    }

    /// Handles a drag started while holding `Space` over the transient Peek overlay (`S20`):
    /// transitions seamlessly into panning the canvas once pointer motion exceeds 4 pt, leaving
    /// zero-distance taps on Peek alone.
    pub fn canvas_peek_space_drag(&mut self, d: &Drag, tx: &mut Tx) {
        let moved = d.dx.abs() + d.dy.abs() > 4.0;
        if d.phase == Phase::Up || d.cancelled() {
            if matches!(self.canvas.drag, Some(CanvasDrag::Pan { .. })) {
                self.canvas_stage_drag(d, false, tx);
            }
            if moved {
                self.canvas.peek = None;
                self.canvas.space_opened_peek = false;
                self.canvas.space_held = false;
            }
            return;
        }
        if self.canvas.space_held {
            if d.phase == Phase::Down {
                return;
            }
            if !matches!(self.canvas.drag, Some(CanvasDrag::Pan { .. })) {
                if !moved {
                    return;
                }
                self.canvas.drag = Some(CanvasDrag::Pan { last: d.window_point() });
            }
            self.canvas_stage_drag(d, false, tx);
        }
    }

    /// Drops a sidebar note, canvas, folder, or attachment onto the active canvas at window point `[wx, wy]`.
    pub fn canvas_drop_sidebar_note(&mut self, rel: &str, win_pt: [f32; 2], tx: &mut Tx) {
        let world = self.canvas_win_to_world(win_pt);
        if canvas::is_canvas(rel) {
            self.canvas_place_canvas_at(rel, world, tx);
        } else if is_note_path(rel) {
            self.canvas_place_note_at(rel, world, true, tx);
        } else if self.vault.as_ref().is_some_and(|v| v.folders.iter().any(|f| f == rel)) {
            self.canvas_place_pile_at("folder", rel, world, tx);
        } else {
            self.canvas_place_attachment_at(rel, world, tx);
        }
    }

    /// `N`: creates a brand new Markdown note in the vault and places it at the viewport center.
    pub fn canvas_new_note(&mut self, tx: &mut Tx) {
        let center = self.canvas_view_center_world();
        self.canvas_new_note_at(center, tx);
    }

    pub fn canvas_new_note_at(&mut self, world_pt: [f32; 2], tx: &mut Tx) {
        if self.canvas.parse_error.is_some() || self.vault.is_none() {
            return;
        }
        if let Some(rel) = self.create_note_in_vault_silent("Untitled") {
            self.canvas_place_note_at(&rel, world_pt, true, tx);
        }
    }

    /// Creates a new empty note file in the vault root without switching the active tab away from
    /// the canvas.
    fn create_note_in_vault_silent(&mut self, base: &str) -> Option<String> {
        let v = self.vault.as_mut()?;
        let mut name = format!("{base}.md");
        let mut k = 2usize;
        while v.files().contains_key(&name) || v.path.join(&name).exists() {
            name = format!("{base} {k}.md");
            k += 1;
        }
        let body = format!("# {}\n\n", md::base(&name));
        let root = v.path.clone();
        v.put(name.clone(), body.clone());
        let now = crate::app::now_ns();
        v.set_born(name.clone(), now);
        v.set_modified(name.clone(), now);
        self.writer.send(Op::Write {
            root,
            rel: name.clone(),
            text: body,
            expect_rev: None,
        });
        self.rebuild_names();
        self.sync_after_save();
        Some(name)
    }

    /// `T` or pasted text: creates a `type: "text"` card and opens inline editing if `edit_now`.
    pub fn canvas_new_text_card(&mut self, world_pt: [f32; 2], initial: &str, edit_now: bool, tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let id = next_node_id(&before, "t");
        let (fw, fh) = canvas_measure_text_box(
            initial,
            CanvasFont::Hand,
            CanvasFontSize::Md.px(),
            None,
        );
        let (w, h) = (fw as f64, fh as f64);
        let mut props = BTreeMap::new();
        props.insert("text".into(), serde_json::Value::String(initial.to_string()));
        let node = CanvasNode {
            id: id.clone(),
            kind: "text".into(),
            x: (world_pt[0] as f64 - w * 0.5).round(),
            y: (world_pt[1] as f64 - h * 0.5).round(),
            width: w,
            height: h,
            file: None,
            props,
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.canvas.stepped_in = None;
        if let Some(from) = self.canvas.pending_connect_from.take()
            && from != id
            && let Some(doc) = &mut self.canvas.doc
        {
            let eid = next_edge_id(doc);
            doc.edges.push(CanvasEdge::new(eid, from, id.clone(), "", false));
        }
        self.save_active_canvas();
        if edit_now {
            self.canvas_start_text_edit(&id, tx);
        }
        Some(id)
    }

    /// Opens inline editing on a `type: "text"`, `"shape"`, `"scene"`, or `"link"` card.
    pub fn canvas_start_text_edit(&mut self, id: &str, tx: &mut Tx) {
        let Some(before) = self.canvas.doc.clone() else { return };
        let Some(node) = before
            .nodes
            .iter()
            .find(|n| n.id == id && matches!(n.kind.as_str(), "text" | "shape" | "scene" | "link"))
        else {
            return;
        };
        let txt = node_text(node);
        let mut ed = TextEdit::new(txt);
        ed.set_selection(txt.len(), txt.len());
        self.canvas.editing_text = Some((id.to_string(), ed, before));
        self.canvas_auto_zoom_for_step_in(id, tx);
        tx.focus(format!("canvas-text-edit:{id}"), false);
    }

    pub fn canvas_text_edit_mut(&mut self) -> &mut TextEdit {
        &mut self.canvas.editing_text.as_mut().expect("canvas editing_text").1
    }

    pub fn canvas_sync_text_edit(&mut self) {
        let Some((id, txt)) = self.canvas.editing_text.as_ref().map(|(id, ed, _)| (id.clone(), ed.text.clone())) else {
            return;
        };
        if let Some(doc) = &mut self.canvas.doc
            && let Some(n) = doc.nodes.iter_mut().find(|n| n.id == id)
        {
            set_node_text(n, txt);
            canvas_fit_text_node(n);
            refit_groups(doc);
        }
    }

    pub fn canvas_commit_text_edit(&mut self) {
        let Some((id, ed, before)) = self.canvas.editing_text.take() else { return };
        let changed = before
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map(node_text)
            .unwrap_or("")
            != ed.text;
        if let Some(doc) = &mut self.canvas.doc
            && let Some(n) = doc.nodes.iter_mut().find(|n| n.id == id)
        {
            set_node_text(n, ed.text.clone());
            canvas_fit_text_node(n);
            refit_groups(doc);
        }
        if changed {
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    /// Converts a `type: "text"` card into a real `.md` note in the vault and turns the card into
    /// a live `type: "file"` card pointing to it (`SPEC.md` Stage 3).
    pub fn canvas_make_card_a_note(&mut self, id: &str, tx: &mut Tx) {
        self.canvas_commit_text_edit();
        let Some(before) = self.canvas.doc.clone() else { return };
        let Some(node) = before.nodes.iter().find(|n| n.id == id && n.kind == "text") else { return };
        let body = node_text(node).to_string();
        let first_line = body
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim().trim_start_matches('#').trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("Card note");
        let base = md::clean_name(&first_line.chars().take(48).collect::<String>());
        let base = if base.is_empty() { "Card note".to_string() } else { base };
        let Some(v) = self.vault.as_mut() else { return };
        let mut rel = format!("{base}.md");
        let mut k = 2usize;
        while v.files().contains_key(&rel) || v.path.join(&rel).exists() {
            rel = format!("{base} {k}.md");
            k += 1;
        }
        let root = v.path.clone();
        v.put(rel.clone(), body.clone());
        let now = crate::app::now_ns();
        v.set_born(rel.clone(), now);
        v.set_modified(rel.clone(), now);
        self.writer.send(Op::Write {
            root,
            rel: rel.clone(),
            text: body,
            expect_rev: None,
        });
        self.rebuild_names();
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc
            && let Some(n) = doc.nodes.iter_mut().find(|n| n.id == id)
        {
            n.kind = "file".into();
            n.file = Some(rel.clone());
            n.props.remove("text");
            set_node_view_and_layout(n, Mode::Preview, None);
        }
        self.save_active_canvas();
        self.toast(&format!("Saved as {}", md::base(&rel)), tx);
    }

    /// Pastes clipboard content onto the active canvas: images go to `Attachments/` first, text
    /// becomes a Markdown text card.
    pub fn canvas_paste(&mut self, content: &rune::ClipboardContent, tx: &mut Tx) -> bool {
        if !self.is_canvas_tab() || self.canvas.parse_error.is_some() {
            return false;
        }
        if self.canvas.stepped_in.is_some() || self.canvas.editing_text.is_some() {
            return false;
        }
        let center = self.canvas_view_center_world();
        if let Some(img) = content.image()
            && content.text().trim().is_empty()
        {
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            let t = rune::LocalTime::at(ms);
            let name = format!(
                "Pasted image {:04}-{:02}-{:02} {:02}.{:02}.{:02}.png",
                t.year, t.month, t.day, t.hour, t.minute, t.second
            );
            if let Some(rel) = self.save_attachment_bytes(&name, img.png()) {
                // S16: if a single scene card is selected, attach the pasted image to it.
                if self.canvas.selected.len() == 1
                    && let Some(sid) = self.canvas.selected.first().cloned()
                    && self
                        .canvas
                        .doc
                        .as_ref()
                        .and_then(|d| d.nodes.iter().find(|n| n.id == sid))
                        .is_some_and(|n| n.kind == "scene")
                {
                    self.canvas_set_scene_image(&sid, &rel);
                } else {
                    self.canvas_place_attachment_at(&rel, center, tx);
                }
                return true;
            }
            return false;
        }
        let img_files: Vec<std::path::PathBuf> = content
            .files()
            .iter()
            .filter(|f| md::is_image(&f.to_string_lossy()))
            .cloned()
            .collect();
        if !img_files.is_empty() {
            for (idx, path) in img_files.iter().enumerate() {
                if let Ok(bytes) = std::fs::read(path) {
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("image.png");
                    if let Some(rel) = self.save_attachment_bytes(fname, &bytes) {
                        if idx == 0
                            && self.canvas.selected.len() == 1
                            && let Some(sid) = self.canvas.selected.first().cloned()
                            && self
                                .canvas
                                .doc
                                .as_ref()
                                .and_then(|d| d.nodes.iter().find(|n| n.id == sid))
                                .is_some_and(|n| n.kind == "scene")
                        {
                            self.canvas_set_scene_image(&sid, &rel);
                        } else {
                            self.canvas_place_attachment_at(
                                &rel,
                                [center[0] + idx as f32 * 24.0, center[1] + idx as f32 * 24.0],
                                tx,
                            );
                        }
                    }
                }
            }
            return true;
        }
        let txt = content.text();
        let trimmed = txt.trim();
        if !trimmed.is_empty() {
            if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
                && !trimmed.contains(char::is_whitespace)
            {
                let host = trimmed
                    .split("://")
                    .nth(1)
                    .unwrap_or(trimmed)
                    .split('/')
                    .next()
                    .unwrap_or(trimmed);
                self.canvas_new_link(center, trimmed, host, tx);
            } else {
                self.canvas_new_text_card(center, txt, false, tx);
            }
            return true;
        }
        false
    }

    /// Removes the selected cards (and any recursive members of selected groups) from the canvas
    /// (`Delete`/`Backspace`). Notes stay in their folder.
    pub fn canvas_delete_selected(&mut self, tx: &mut Tx) {
        if self.canvas.selected.is_empty() || self.canvas.parse_error.is_some() {
            return;
        }
        self.canvas_commit_text_edit();
        let Some(before) = self.canvas.doc.clone() else { return };
        let mut doomed: HashSet<String> = self.canvas.selected.iter().cloned().collect();
        for sid in &self.canvas.selected {
            doomed.extend(group_descendants(&before, sid));
        }
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.retain(|n| !doomed.contains(&n.id));
            loop {
                let mut emptied = HashSet::new();
                for n in &mut doc.nodes {
                    if n.kind == "group" {
                        let rem: Vec<serde_json::Value> = n
                            .members()
                            .into_iter()
                            .filter(|m| !doomed.contains(m))
                            .map(serde_json::Value::String)
                            .collect();
                        if rem.is_empty() {
                            emptied.insert(n.id.clone());
                        } else {
                            n.props.insert("members".into(), serde_json::Value::Array(rem));
                        }
                    }
                }
                if emptied.is_empty() {
                    break;
                }
                doomed.extend(emptied);
                doc.nodes.retain(|n| !doomed.contains(&n.id));
            }
            doc.edges.retain(|e| !doomed.contains(&e.from) && !doomed.contains(&e.to));
            refit_groups(doc);
        }
        self.canvas.group_scope.retain(|gid| !doomed.contains(gid));
        for id in &doomed {
            self.view_slots.remove(&ViewId::Card(id.clone()));
        }
        self.canvas.selected.clear();
        self.canvas.stepped_in = None;
        self.save_active_canvas();
        let _ = tx;
    }

    /// Removes a single card by id from the canvas (never deletes the note file).
    pub fn canvas_remove_card(&mut self, id: &str, tx: &mut Tx) {
        self.canvas.selected = vec![id.to_string()];
        self.canvas_delete_selected(tx);
    }

    /// Restores a deleted note from `.trash/` if it matches a missing card's `file`.
    pub fn canvas_restore_missing_note(&mut self, rel: &str, tx: &mut Tx) {
        let Some(entry) = self.trash_entries.iter().find(|e| e.original_rel == rel).cloned() else {
            self.toast("Note is no longer in Trash", tx);
            return;
        };
        self.restore_trash(&entry.name, tx);
    }

    /// Sets the live view & optional layout of card `id` in `.canvas` (never touching note front matter).
    /// When the chosen view needs more room (e.g. Preview -> Map or Board), widens the card and
    /// nudges overlapping neighbours outward — all recorded in one single undo step (`SPEC.md` Stage 5).
    pub fn canvas_set_card_view(&mut self, id: &str, mode: Mode, layout: Option<ViewLayout>, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let changed = self.canvas.doc.as_mut().is_some_and(|doc| {
            let Some(idx) = doc.nodes.iter().position(|n| n.id == id && n.kind == "file") else {
                return false;
            };
            let (old_m, old_l) = node_view_and_layout(&doc.nodes[idx]);
            if old_m == mode && old_l == layout {
                return false;
            }
            set_node_view_and_layout(&mut doc.nodes[idx], mode, layout);
            doc.nodes[idx].props.remove("viewZoom");
            doc.nodes[idx].props.remove("viewPan");
            let [tw, th] = default_card_size(mode);
            let mut grew = false;
            if doc.nodes[idx].width < tw as f64 {
                doc.nodes[idx].width = tw as f64;
                grew = true;
            }
            if matches!(mode, Mode::Map | Mode::Board) && doc.nodes[idx].height < th as f64 {
                doc.nodes[idx].height = th as f64;
                grew = true;
            }
            if grew {
                make_room_for_node(doc, id, 24.0);
            }
            true
        });
        self.canvas.last_view = mode;
        self.canvas.last_layout = layout;
        self.persist.canvas_last_view = Some(mode.id().to_string());
        self.persist.canvas_last_layout = layout.map(|l| l.id().to_string());
        self.persist_later();
        if changed {
            if let Some(slot) = self.view_slots.get_mut(&ViewId::Card(id.to_string())) {
                slot.reader.text_zoom = None;
                slot.map.views.clear();
            }
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
        if self.layer_is(crate::layer::Kind::Layouts) {
            if layout.is_some() || matches!(mode, Mode::Source | Mode::Edit) {
                self.close_layer(tx);
            } else if tx.by_keys() || tx.focus_visible() {
                tx.focus(crate::layer::mode_key(mode), true);
            }
        }
    }

    fn focus_mounted_scope(&mut self, scope: &crate::note_view::ViewScope, reset_source_caret_end: bool, tx: &mut Tx) {
        let crate::note_view::ViewScope::Mounted { id, note, mode, .. } = scope else {
            return;
        };
        match mode {
            Mode::Source => {
                let ed = self.ensure_source_edit_for(id, note);
                if reset_source_caret_end {
                    let end = ed.text.len();
                    ed.set_selection(end, end);
                }
                tx.focus(id.key("editor"), false);
            }
            Mode::Edit => {
                self.in_view(scope, |s| {
                    s.wysiwym_ensure_active();
                    s.focus_editor(tx);
                });
            }
            Mode::Board => {
                self.in_view(scope, |s| s.board_ensure_selection());
                tx.focus(id.key(crate::focus::NOTE), false);
            }
            Mode::Map => {
                self.in_view(scope, |s| {
                    s.map_view_mut();
                    s.place_due();
                });
                tx.focus(id.key(crate::focus::NOTE), false);
            }
            Mode::Preview => {
                tx.focus(id.key(crate::focus::NOTE), false);
            }
        }
    }

    /// Toggles modal Peek (`Space`) for the selected note card, rendering the real live view
    /// at reading/editing size via `ViewId::Peek`.
    pub fn canvas_toggle_peek(&mut self, tx: &mut Tx) {
        if self.canvas.peek.is_some() {
            self.canvas_close_peek(tx);
            return;
        }
        let Some(sv) = self.selected_note_side_view() else { return };
        self.canvas.stepped_in = None;
        self.canvas.format_sub = None;
        self.canvas.peek = Some(sv);
        if let Some(sc) = self.canvas_peek_scope() {
            self.focus_mounted_scope(&sc, true, tx);
        }
    }

    pub fn canvas_close_peek(&mut self, tx: &mut Tx) {
        if let Some(sc) = self.canvas_peek_scope()
            && matches!(sc, crate::note_view::ViewScope::Mounted { mode: Mode::Edit, .. })
        {
            self.in_view(&sc, |s| {
                s.wysiwym_commit_active();
                s.wysiwym.active = None;
            });
        }
        self.canvas.peek = None;
        self.canvas.space_opened_peek = false;
        self.keys_to_note(tx);
    }

    /// Toggles the docked Open-beside split pane (`Ctrl+Enter`) for the selected note card.
    pub fn canvas_toggle_beside(&mut self, tx: &mut Tx) {
        let sel = self.selected_note_side_view();
        if let Some(cur) = &self.canvas.beside
            && sel.as_ref().is_none_or(|sv| sv.file == cur.file) {
                self.canvas_close_beside(tx);
                return;
            }
        let Some(sv) = sel else { return };
        self.canvas.peek = None;
        self.canvas.format_sub = None;
        self.canvas.beside = Some(sv);
        if let Some(sc) = self.canvas_beside_scope() {
            self.focus_mounted_scope(&sc, true, tx);
        }
    }

    pub fn canvas_close_beside(&mut self, tx: &mut Tx) {
        if let Some(sc) = self.canvas_beside_scope()
            && matches!(sc, crate::note_view::ViewScope::Mounted { mode: Mode::Edit, .. })
        {
            self.in_view(&sc, |s| {
                s.wysiwym_commit_active();
                s.wysiwym.active = None;
            });
        }
        self.canvas.beside = None;
        self.keys_to_note(tx);
    }

    pub fn canvas_set_beside_mode(&mut self, mode: Mode, tx: &mut Tx) {
        if let Some(sc) = self.canvas_beside_scope()
            && matches!(sc, crate::note_view::ViewScope::Mounted { mode: Mode::Edit, .. })
        {
            self.in_view(&sc, |s| s.wysiwym_commit_active());
        }
        if let Some(bv) = &mut self.canvas.beside {
            bv.mode = mode;
            bv.layout = None;
        }
        if let Some(sc) = self.canvas_beside_scope() {
            self.focus_mounted_scope(&sc, false, tx);
        }
    }

    pub fn canvas_set_peek_mode(&mut self, mode: Mode, tx: &mut Tx) {
        if let Some(sc) = self.canvas_peek_scope()
            && matches!(sc, crate::note_view::ViewScope::Mounted { mode: Mode::Edit, .. })
        {
            self.in_view(&sc, |s| s.wysiwym_commit_active());
        }
        if let Some(pv) = &mut self.canvas.peek {
            pv.mode = mode;
            pv.layout = None;
        }
        if let Some(sc) = self.canvas_peek_scope() {
            self.focus_mounted_scope(&sc, false, tx);
        }
    }

    /// `Ctrl+Shift+Enter`: opens the selected note card's Markdown file in a normal tab.
    pub fn canvas_open_in_tab(&mut self, tx: &mut Tx) {
        if let Some(sv) = self.selected_note_side_view() {
            self.canvas.peek = None;
            self.open_file(&sv.file, None, tx);
        }
    }

    fn selected_note_side_view(&self) -> Option<CanvasSideView> {
        let doc = self.canvas.doc.as_ref()?;
        let id = self.canvas.selected.last()?;
        let node = doc.nodes.iter().find(|n| &n.id == id && n.kind == "file")?;
        let rel = node.file.as_deref()?;
        if !is_note_path(rel) || !self.files().contains_key(rel) {
            return None;
        }
        let (mode, layout) = node_view_and_layout(node);
        Some(CanvasSideView {
            node_id: node.id.clone(),
            file: rel.to_string(),
            mode,
            layout,
        })
    }

    /// `-` and `+` on a selected Preview note card: shows fewer or more heading levels
    /// (`props.maxLevel`, persisted in `.canvas` with undo).
    pub fn canvas_adjust_heading_depth(&mut self, delta: i32, _tx: &mut Tx) -> bool {
        if self.canvas.parse_error.is_some() || self.canvas.selected.len() != 1 {
            return false;
        }
        let id = self.canvas.selected[0].clone();
        let Some(before) = self.canvas.doc.clone() else { return false };
        let changed = self.canvas.doc.as_mut().is_some_and(|doc| {
            let Some(n) = doc.nodes.iter_mut().find(|n| n.id == id && n.kind == "file") else {
                return false;
            };
            let (mode, _) = node_view_and_layout(n);
            if mode != Mode::Preview {
                return false;
            }
            let cur = n.props.get("maxLevel").and_then(|v| v.as_u64());
            let next: Option<u64> = if delta < 0 {
                match cur {
                    None => Some(3),
                    Some(l) if l > 1 => Some(l - 1),
                    Some(_) => return false,
                }
            } else {
                match cur {
                    None => return false,
                    Some(l) if l < 3 => Some(l + 1),
                    Some(_) => None,
                }
            };
            match next {
                Some(l) => {
                    n.props.insert("maxLevel".into(), serde_json::Value::from(l));
                }
                None => {
                    n.props.remove("maxLevel");
                }
            }
            true
        });
        if changed {
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
        changed
    }

    /// Opens the unified mode & layout popover (`Layer::Layouts`) configured for canvas card `id`,
    /// anchored beside the card.
    pub fn canvas_open_layout_picker(&mut self, id: &str, tx: &mut Tx) {
        let Some(doc) = &self.canvas.doc else { return };
        let Some(n) = doc.nodes.iter().find(|n| n.id == id && n.kind == "file") else { return };
        let anchor = CanvasPickerAnchor::LeftEdge(self.canvas_world_to_win([(n.x + n.width) as f32 + 12.0, n.y as f32]));
        self.canvas_open_layout_picker_at(id, anchor, tx);
    }

    /// Opens the unified mode & layout popover (`Layer::Layouts`) for canvas card `id` right-aligned
    /// beside the right-edge formatting rail (`canvas-format-bar`).
    pub fn canvas_open_layout_picker_from_bar(&mut self, id: &str, right_top: [f32; 2], tx: &mut Tx) {
        self.canvas_open_layout_picker_at(id, CanvasPickerAnchor::RightEdge(right_top), tx);
    }

    fn canvas_open_layout_picker_at(&mut self, id: &str, anchor: CanvasPickerAnchor, tx: &mut Tx) {
        let Some(doc) = &self.canvas.doc else { return };
        let Some(n) = doc.nodes.iter().find(|n| n.id == id && n.kind == "file") else { return };
        let (mode, cur_layout) = node_view_and_layout(n);
        let rel = n.file.as_deref().unwrap_or("").to_string();
        let note_text = self.note_text_for(&rel);
        let focus_key = match mode {
            Mode::Preview => {
                let l = match cur_layout {
                    Some(crate::note_view::ViewLayout::Preview(l)) => l,
                    _ => crate::front_matter::preview_layout_of(note_text),
                };
                crate::layer::preview_tile_key(l)
            }
            Mode::Map => {
                let l = match cur_layout {
                    Some(crate::note_view::ViewLayout::Map(l)) => l,
                    _ => crate::map::Layout::Both,
                };
                crate::layer::tile_key(l)
            }
            Mode::Board => {
                let l = match cur_layout {
                    Some(crate::note_view::ViewLayout::Board(l)) => l,
                    _ => crate::board::layout_of(note_text),
                };
                crate::layer::board_tile_key(l)
            }
            Mode::Source | Mode::Edit => crate::layer::mode_key(mode).to_string(),
        };
        self.canvas.picker_node = Some(id.to_string());
        self.canvas.picker_anchor = Some(anchor);
        self.open_layer(Layer::Layouts(crate::layer::LayoutsPane::Both), tx);
        tx.focus(focus_key, tx.by_keys());
    }

    /// Opens the shared `PickerModal` in `PalMode::CanvasInsert` (`I`) for notes/canvases/piles.
    pub fn canvas_open_insert(&mut self, tx: &mut Tx) {
        self.canvas_open_insert_mode(PalMode::CanvasInsert, tx);
    }

    /// Opens the shared `PickerModal` in `PalMode::CanvasInsertImage` (`Shift+I`) with a live
    /// thumbnail preview pane for images and attachments.
    pub fn canvas_open_insert_image(&mut self, tx: &mut Tx) {
        self.canvas_open_insert_mode(PalMode::CanvasInsertImage, tx);
    }

    fn canvas_open_insert_mode(&mut self, mode: PalMode, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        self.canvas_commit_text_edit();
        self.open_layer(
            Layer::Palette(Palette {
                mode,
                q: TextEdit::new(""),
                idx: 0,
                move_path: None,
                slide_dir: 0,
                slide_source: crate::motion::InputSource::Keyboard,
                mode_gen: 0,
            }),
            tx,
        );
    }

    /// Steps into the selected card (`Enter` / double-click): enables scrolling & interaction on a
    /// note card, or inline editing on a text card.
    pub fn canvas_step_in(&mut self, tx: &mut Tx) {
        let Some(id) = self.canvas.selected.last().cloned() else { return };
        let Some(node) = self.canvas.doc.as_ref().and_then(|d| d.nodes.iter().find(|n| n.id == id)) else {
            return;
        };
        self.canvas.format_sub = None;
        match node.kind.as_str() {
            "group" => {
                if !self.canvas.group_scope.iter().any(|g| g == &id) {
                    self.canvas.group_scope.push(id.clone());
                }
                self.canvas.selected.clear();
            }
            "shape" if node.prop_str("shape") == Some("line") => {
                self.canvas_start_line_edit(&id, tx);
            }
            "text" | "shape" | "scene" | "link" => self.canvas_start_text_edit(&id, tx),
            "canvas" => {
                if let Some(rel) = node.file.clone() {
                    if self.canvas_is_cycle(&rel) {
                        self.toast("Cannot enter a canvas that contains itself", tx);
                    } else {
                        self.canvas_enter_nested(&rel, tx);
                    }
                }
            }
            "file" => {
                if node.blocks().is_some() && node.prop_str("view") != Some("map") {
                    self.canvas_start_lifted_edit(&id, tx);
                    return;
                }
                let branch_id = self.canvas_lifted_map_branch_node_id(node);
                if let Some(rel) = node.file.as_deref().map(str::to_string) {
                    if !is_note_path(&rel) {
                        // N9: Enter on a PDF, image, audio, CSV, or other attachment opens it in the default app.
                        if let Some(vault) = &self.vault {
                            let url = format!("file://{}", vault.path.join(&rel).display());
                            let _ = tx.open_url(&url);
                        }
                        return;
                    }
                    self.canvas.stepped_in = Some(id.clone());
                    let (mode, _) = node_view_and_layout(node);
                    self.canvas_auto_zoom_for_step_in(&id, tx);
                    if mode == Mode::Map
                        && let Some(bid) = branch_id
                    {
                        let slot = self.view_slots.entry(ViewId::Card(id.clone())).or_default();
                        if let Some(mv) = slot.map.views.get_mut(&rel) {
                            mv.branch_only = Some(bid);
                        }
                    }
                    match mode {
                        Mode::Source => {
                            let ed = self.ensure_source_edit_for(&ViewId::Card(id.clone()), &rel);
                            let end = ed.text.len();
                            ed.set_selection(end, end);
                            tx.focus(ViewId::Card(id).key("editor"), false);
                        }
                        Mode::Board => {
                            if let Some(sc) = self.canvas_node_view_scope(&id) {
                                self.in_view(&sc, |s| s.board_ensure_selection());
                            }
                            tx.focus(ViewId::Card(id).key(crate::focus::NOTE), false);
                        }
                        Mode::Map => {
                            if let Some(sc) = self.canvas_node_view_scope(&id) {
                                self.in_view(&sc, |s| {
                                    s.map_view_mut();
                                    s.place_due();
                                });
                            }
                            tx.focus(ViewId::Card(id).key(crate::focus::NOTE), false);
                        }
                        Mode::Edit => {
                            if let Some(sc) = self.canvas_node_view_scope(&id) {
                                self.in_view(&sc, |s| {
                                    s.wysiwym_ensure_active();
                                    s.focus_editor(tx);
                                });
                            }
                        }
                        Mode::Preview => {
                            tx.focus(ViewId::Card(id).key(crate::focus::NOTE), false);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // -------------------------------------------------------------------------
    // Stage 4: Lines, Groups, Selection Bar & Show list
    // -------------------------------------------------------------------------

    /// Adds a directed edge between `from` and `to` (skips self-loops & duplicate pairs).
    pub fn canvas_add_edge(&mut self, from: &str, to: &str, label: &str, is_path: bool, tx: &mut Tx) -> Option<String> {
        self.canvas_add_edge_with_blocks(from, to, label, is_path, None, None, tx)
    }

    /// Adds a directed edge between `from` and `to` with optional explicit `fromBlock`/`toBlock`
    /// targets (`S3`: dropping a line onto a specific block/line inside a note card).
    #[allow(clippy::too_many_arguments)]
    pub fn canvas_add_edge_with_blocks(
        &mut self,
        from: &str,
        to: &str,
        label: &str,
        is_path: bool,
        from_block: Option<canvas::BlockRef>,
        to_block: Option<canvas::BlockRef>,
        tx: &mut Tx,
    ) -> Option<String> {
        if from == to || self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        if before.edges.iter().any(|e| {
            e.from == from
                && e.to == to
                && e.from_block() == from_block
                && e.to_block() == to_block
        }) {
            return None;
        }
        let id = next_edge_id(&before);
        let mut edge = CanvasEdge::new(id.clone(), from, to, label, is_path);
        let fb = from_block.or_else(|| {
            before
                .nodes
                .iter()
                .find(|n| n.id == from)
                .and_then(|n| n.blocks())
                .and_then(|mut v| v.drain(..).next())
        });
        if let Some(b) = fb
            && let Ok(val) = serde_json::to_value(&b)
        {
            edge.props.insert("fromBlock".into(), val);
        }
        let tb = to_block.or_else(|| {
            before
                .nodes
                .iter()
                .find(|n| n.id == to)
                .and_then(|n| n.blocks())
                .and_then(|mut v| v.drain(..).next())
        });
        if let Some(b) = tb
            && let Ok(val) = serde_json::to_value(&b)
        {
            edge.props.insert("toBlock".into(), val);
        }
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.edges.push(edge);
        }
        self.save_active_canvas();
        let _ = tx;
        Some(id)
    }

    /// Records the unscaled layout origin of `canvas-body:{card_id}` (`MF4`: never fires on pan/zoom).
    pub fn canvas_record_card_body_origin(&mut self, card_id: &str, origin: [f32; 2], tx: &mut Tx) {
        self.canvas.card_body_origins.borrow_mut().insert(card_id.to_string(), origin);
        tx.live_only();
    }

    /// Records a real laid-out block or list-item rect in unscaled layout coordinates (`S3`, `m5`,
    /// `MF4`). Because `on_layout_tx` is independent of camera pan/zoom (`live_offset`/`live_scale`),
    /// panning and zooming never fire this callback or trigger view rebuilds.
    pub fn canvas_record_block_rect(
        &mut self,
        card_id: &str,
        line: usize,
        layout_rect: [f32; 4],
        tx: &mut Tx,
    ) {
        let Some(doc) = &self.canvas.doc else {
            tx.live_only();
            return;
        };
        if !doc.nodes.iter().any(|n| n.id == card_id) {
            tx.live_only();
            return;
        }
        let mut map = self.canvas.card_block_rects.borrow_mut();
        let entry = map.entry(card_id.to_string()).or_default();
        let same = entry.get(&line).is_some_and(|p| {
            (p[0] - layout_rect[0]).abs() < 0.75
                && (p[1] - layout_rect[1]).abs() < 0.75
                && (p[2] - layout_rect[2]).abs() < 0.75
                && (p[3] - layout_rect[3]).abs() < 0.75
        });
        if !same {
            entry.insert(line, layout_rect);
        }
        tx.live_only();
    }

    /// S18: Cached indexed blocks for `rel`, invalidated by `(vault_id, vault_writes, rel)` so
    /// anchors and lifted cards never re-index Markdown every frame.
    pub fn canvas_indexed_blocks(&self, rel: &str) -> Rc<Vec<canvas::IndexedBlock>> {
        let (vid, vw) = self.canvas_cache_epoch();
        let key = (vid, vw, rel.to_string());
        if let Some(cached) = self.canvas.blocks_cache.borrow().get(&key) {
            return Rc::clone(cached);
        }
        let blocks = Rc::new(canvas::index_note_blocks(self.note_text_for(rel)));
        let mut cache = self.canvas.blocks_cache.borrow_mut();
        if cache.len() > 128 {
            cache.clear();
        }
        cache.insert(key, Rc::clone(&blocks));
        blocks
    }

    /// Resolves `bref` against `rel` using the cached block index (`S18`, `M9`).
    pub fn canvas_resolve_block_cached(&self, rel: &str, bref: &canvas::BlockRef) -> canvas::ResolvedBlock {
        let blocks = self.canvas_indexed_blocks(rel);
        if let Some(exact) = blocks.iter().find(|b| b.block_ref == *bref) {
            return canvas::ResolvedBlock::Exact(exact.clone());
        }
        if bref.under.is_empty() {
            let hash_matches: Vec<&canvas::IndexedBlock> = blocks
                .iter()
                .filter(|b| b.block_ref.kind == bref.kind && b.block_ref.hash == bref.hash)
                .collect();
            if hash_matches.len() == 1 {
                return canvas::ResolvedBlock::Exact(hash_matches[0].clone());
            }
        }
        let mut candidates = (*blocks).clone();
        candidates.sort_by_key(|b| {
            let same_hash = b.block_ref.kind == bref.kind && b.block_ref.hash == bref.hash;
            let same_under = !bref.under.is_empty() && b.block_ref.under == bref.under;
            let same_kind = b.block_ref.kind == bref.kind;
            (!same_hash, !same_under, !same_kind, b.lines.start)
        });
        canvas::ResolvedBlock::Changed { candidates }
    }

    /// Returns the real laid-out card-local rect `[lx, ly, lw, lh]` for 0-based `line` inside
    /// `node`, from the view's own laid-out geometry (Preview/Edit `card_block_rects`, Board
    /// `card_rects`/`head_rects`, Map `laid`, or exact Source line metrics). Never guesses (`S3`, `m5`).
    pub fn canvas_block_local_rect(&self, node: &CanvasNode, line: usize) -> Option<[f32; 4]> {
        let (mode, _) = node_view_and_layout(node);
        let z = self.canvas_camera().zoom.max(0.05);
        match mode {
            Mode::Preview | Mode::Edit => {
                let map = self.canvas.card_block_rects.borrow();
                let rects = map.get(&node.id)?;
                let raw = rects.get(&line).copied().or_else(|| {
                    // Fall back to the nearest enclosing recorded block at or before `line` (only if
                    // within 2 lines, e.g. continuation line of a paragraph).
                    rects
                        .range(..=line)
                        .next_back()
                        .filter(|(l, _)| line.saturating_sub(**l) <= 2)
                        .map(|(_, r)| *r)
                })?;
                let origin = self
                    .canvas
                    .card_body_origins
                    .borrow()
                    .get(&node.id)
                    .copied()
                    .unwrap_or([0.0, 0.0]);
                let scroll_y = self
                    .view_slots
                    .get(&ViewId::Card(node.id.clone()))
                    .map_or(0.0, |sl| sl.reader.scroll.get()[0]);
                Some([raw[0] - origin[0], (raw[1] - origin[1]) - scroll_y, raw[2], raw[3]])
            }
            Mode::Board => {
                let rel = node.file.as_deref()?;
                let slot = self.view_slots.get(&ViewId::Card(node.id.clone()))?;
                let doc = self.doc_for(rel);
                let tree = crate::map::build(&doc, self.note_text_for(rel), rel);
                let nid = tree.nodes.iter().find(|n| n.own.start == line)?.id;
                let bl = slot.board.layout.borrow();
                let r = bl
                    .cards
                    .get(&nid)
                    .or_else(|| bl.heads.get(&nid))
                    .copied()?;
                let _ = z;
                Some([r[0] - bl.view[0], r[1] - bl.view[1], r[2], r[3]])
            }
            Mode::Map => {
                let rel = node.file.as_deref()?;
                let slot = self.view_slots.get(&ViewId::Card(node.id.clone()))?;
                let laid = slot.map.cached_laid()?;
                let tree = slot.map.cached_tree()?;
                let idx = tree.nodes.iter().position(|n| n.own.start == line)?;
                let place = laid.at.get(idx).copied().flatten()?;
                let view = slot.map.views.get(rel);
                let (pan, mz) = view.map(|v| (v.pan, v.zoom)).unwrap_or(([0.0, 0.0], 1.0));
                let lx = pan[0] + place.x * mz;
                let ly = pan[1] + place.y * mz;
                Some([lx, ly, place.w * mz, place.h * mz])
            }
            Mode::Source => {
                let lh = (self.settings().size as f32 * 1.55).max(16.0);
                let scroll_y = self
                    .view_slots
                    .get(&ViewId::Card(node.id.clone()))
                    .map(|sl| sl.reader.scroll.get()[0])
                    .unwrap_or(0.0);
                let ly = 16.0 + line as f32 * lh - scroll_y;
                Some([16.0, ly, (node.width as f32 - 32.0).max(40.0), lh])
            }
        }
    }

    /// Resolves which real laid-out block inside whole-note card `target_id` sits under `world_pt`
    /// (`S3`: uses real laid-out rects from the view — never estimates from `frac * blocks.len()`).
    fn canvas_block_at_world(&self, target_id: &str, world_pt: [f32; 2]) -> Option<canvas::BlockRef> {
        let doc = self.canvas.doc.as_ref()?;
        let node = doc.nodes.iter().find(|n| n.id == target_id && n.kind == "file")?;
        if node.blocks().is_some() {
            return None;
        }
        let rel = node.file.as_deref()?;
        if !is_note_path(rel) || self.is_note_locked_file(rel) {
            return None;
        }
        let header_h = 0.0f32;
        let ly = world_pt[1] - node.y as f32;
        let lx = world_pt[0] - node.x as f32;
        let card_h = node.height as f32;
        if ly < header_h || ly > card_h {
            return None;
        }
        let blocks = self.canvas_indexed_blocks(rel);
        if blocks.is_empty() {
            return None;
        }
        // Check every indexed block against its real laid-out rect inside this card.
        // Prefer the tightest (smallest-height) hit so an individual list/task item wins over its
        // enclosing list container.
        let mut best_exact: Option<(f32, &canvas::IndexedBlock)> = None;
        let mut best_near: Option<(f32, &canvas::IndexedBlock)> = None;
        for ib in blocks.iter() {
            let Some(r) = self.canvas_block_local_rect(node, ib.lines.start) else {
                continue;
            };
            // Ignore blocks scrolled completely outside the visible card body.
            if r[1] + r[3] <= header_h || r[1] >= card_h {
                continue;
            }
            let r_top = r[1].max(header_h);
            let r_bot = (r[1] + r[3]).min(card_h);
            if ly >= r_top && ly <= r_bot {
                // On Board/Map also prefer X-containment when cards sit in side-by-side columns.
                let x_pen = if lx >= r[0] && lx <= r[0] + r[2] { 0.0 } else { 1000.0 };
                let score = x_pen + r[3];
                if best_exact.is_none_or(|(s, _)| score < s) {
                    best_exact = Some((score, ib));
                }
            } else {
                let dy = if ly < r_top { r_top - ly } else { ly - r_bot };
                if dy <= 14.0 && best_near.is_none_or(|(d, _)| dy < d) {
                    best_near = Some((dy, ib));
                }
            }
        }
        best_exact
            .or(best_near)
            .map(|(_, ib)| ib.block_ref.clone())
    }

    /// Drag gesture from one of a card's 4 `ConnectionDot` handles: connects to target card or
    /// opens a quick-create menu when dropped on empty canvas space.
    pub fn canvas_port_drag(&mut self, from_id: &str, side: PortSide, d: &Drag, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let wp = d.window_point();
        let world = self.canvas_win_to_world(wp);
        match d.phase {
            Phase::Down => {
                self.canvas_commit_text_edit();
                self.canvas_commit_edge_edit();
                let Some(doc) = &self.canvas.doc else { return };
                let Some(node) = doc.nodes.iter().find(|n| n.id == from_id) else { return };
                let from_world = node_port_world(node, side);
                self.canvas.drag = Some(CanvasDrag::Connect {
                    from: from_id.to_string(),
                    from_world,
                    cur_world: world,
                    hover_target: None,
                });
            }
            Phase::Move => {
                let Some(CanvasDrag::Connect { from, from_world, .. }) = self.canvas.drag.clone() else {
                    return;
                };
                let hover = self.canvas.doc.as_ref().and_then(|doc| {
                    doc.nodes
                        .iter()
                        .rev()
                        .find(|n| {
                            n.id != from
                                && world[0] >= n.x as f32
                                && world[0] <= (n.x + n.width) as f32
                                && world[1] >= n.y as f32
                                && world[1] <= (n.y + n.height) as f32
                        })
                        .map(|n| {
                            enclosing_group_outside_scope(doc, &n.id, &self.canvas.group_scope)
                                .unwrap_or_else(|| n.id.clone())
                        })
                        .filter(|tid| tid != &from)
                });
                self.canvas.drag = Some(CanvasDrag::Connect {
                    from,
                    from_world,
                    cur_world: world,
                    hover_target: hover,
                });
            }
            Phase::Up => {
                let Some(CanvasDrag::Connect { from, cur_world, hover_target, .. }) = self.canvas.drag.take() else {
                    return;
                };
                if let Some(target) = hover_target {
                    let to_block = self.canvas_block_at_world(&target, cur_world);
                    self.canvas_add_edge_with_blocks(&from, &target, "", false, None, to_block, tx);
                } else {
                    self.open_menu(MenuOf::CanvasConnectDrop { from, world: cur_world }, (wp[0], wp[1]), tx);
                }
            }
        }
    }

    /// Hit-tests all visible user-drawn connecting lines at `world`, returning the closest edge ID
    /// within a zoom-compensated ~10 screen-pixel tolerance along the full curve/polyline.
    pub fn canvas_hit_edge_at_world(&self, world: [f32; 2]) -> Option<String> {
        if !self.canvas.show.drawn_lines {
            return None;
        }
        let doc = self.canvas.doc.as_ref()?;
        if doc.edges.is_empty() {
            return None;
        }
        let zoom = self.canvas_camera().zoom.max(0.25);
        let tol = (10.0 / zoom).clamp(8.0, 28.0);
        let sketchy = self.settings().canvas_sketchy;
        let node_map: Option<HashMap<&str, &CanvasNode>> = (doc.nodes.len() > 16).then(|| {
            doc.nodes.iter().map(|n| (n.id.as_str(), n)).collect()
        });
        let find_node = |id: &str| -> Option<&CanvasNode> {
            match &node_map {
                Some(m) => m.get(id).copied(),
                None => doc.nodes.iter().find(|n| n.id == id),
            }
        };
        let mut best: Option<(usize, f32)> = None;
        for (idx, edge) in doc.edges.iter().enumerate() {
            let (Some(a), Some(b)) = (find_node(&edge.from), find_node(&edge.to)) else {
                continue;
            };
            // Fast stack-only convex-hull AABB pre-filter before allocating a sampled polyline.
            let (p0, p1, c0, c1) = route_edge_bezier(a, b);
            let min_x = p0[0].min(p1[0]).min(c0[0]).min(c1[0]) - tol - 24.0;
            let max_x = p0[0].max(p1[0]).max(c0[0]).max(c1[0]) + tol + 24.0;
            let min_y = p0[1].min(p1[1]).min(c0[1]).min(c1[1]) - tol - 24.0;
            let max_y = p0[1].max(p1[1]).max(c0[1]).max(c1[1]) + tol + 24.0;
            if world[0] < min_x || world[0] > max_x || world[1] < min_y || world[1] > max_y {
                continue;
            }
            let estyle = CanvasEdgeStyle::from_edge(edge, sketchy);
            let pts = sample_edge_polyline(a, b, estyle.arrow_type);
            let mut min_d = f32::INFINITY;
            for seg in pts.windows(2) {
                min_d = min_d.min(pt_to_seg_dist(world, seg[0], seg[1]));
            }
            if min_d <= tol && best.is_none_or(|(_, bd)| min_d < bd) {
                best = Some((idx, min_d));
            }
        }
        best.map(|(idx, _)| doc.edges[idx].id.clone())
    }

    /// Double-clicking anywhere along a connecting line on the stage opens inline label editing.
    pub fn canvas_stage_double_press(&mut self, tx: &mut Tx) {
        if self.canvas.parse_error.is_some()
            || self.canvas.tool != CanvasTool::Select
            || self.canvas.stepped_in.is_some()
        {
            return;
        }
        let Some(wp) = self.canvas.last_pointer else { return };
        let world = self.canvas_win_to_world(wp);
        if let Some(eid) = self.canvas_hit_edge_at_world(world) {
            self.canvas_start_edge_edit(&eid, tx);
        }
    }

    fn canvas_connect_target_at(&self, fixed_node: &str, world: [f32; 2]) -> Option<String> {
        self.canvas.doc.as_ref().and_then(|doc| {
            doc.nodes
                .iter()
                .rev()
                .find(|n| {
                    n.id != fixed_node
                        && world[0] >= n.x as f32
                        && world[0] <= (n.x + n.width) as f32
                        && world[1] >= n.y as f32
                        && world[1] <= (n.y + effective_node_height(n) as f64) as f32
                })
                .map(|n| {
                    enclosing_group_outside_scope(doc, &n.id, &self.canvas.group_scope)
                        .unwrap_or_else(|| n.id.clone())
                })
                .filter(|tid| tid != fixed_node)
        })
    }

    /// Drags either endpoint (`From` or `To`) of a selected connecting line to reconnect it onto
    /// another card in one undo step (dropping on empty space cancels and keeps the line).
    pub fn canvas_edge_end_drag(&mut self, edge_id: &str, end: EdgeEnd, d: &Drag, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let wp = d.window_point();
        let world = self.canvas_win_to_world(wp);
        match d.phase {
            Phase::Down => {
                self.canvas_commit_text_edit();
                self.canvas_commit_edge_edit();
                let Some(before) = self.canvas.doc.clone() else { return };
                let Some(edge) = before.edges.iter().find(|e| e.id == edge_id) else { return };
                let (Some(a), Some(b)) = (
                    before.nodes.iter().find(|n| n.id == edge.from),
                    before.nodes.iter().find(|n| n.id == edge.to),
                ) else {
                    return;
                };
                let (p0, p1, _, _) = route_edge_bezier(a, b);
                let (fixed_node, anchor_world) = match end {
                    EdgeEnd::From => (edge.to.clone(), p1),
                    EdgeEnd::To => (edge.from.clone(), p0),
                };
                self.canvas.selected.clear();
                self.canvas.selected_edge = Some(edge_id.to_string());
                self.canvas.drag = Some(CanvasDrag::ReconnectEdge {
                    edge_id: edge_id.to_string(),
                    end,
                    fixed_node,
                    anchor_world,
                    cur_world: world,
                    hover_target: None,
                    before,
                });
            }
            Phase::Move => {
                let Some(CanvasDrag::ReconnectEdge {
                    edge_id,
                    end,
                    fixed_node,
                    anchor_world,
                    before,
                    ..
                }) = self.canvas.drag.clone()
                else {
                    return;
                };
                let hover = self.canvas_connect_target_at(&fixed_node, world);
                self.canvas.drag = Some(CanvasDrag::ReconnectEdge {
                    edge_id,
                    end,
                    fixed_node,
                    anchor_world,
                    cur_world: world,
                    hover_target: hover,
                    before,
                });
            }
            Phase::Up => {
                let Some(CanvasDrag::ReconnectEdge {
                    edge_id,
                    end,
                    fixed_node,
                    hover_target,
                    before,
                    ..
                }) = self.canvas.drag.take()
                else {
                    return;
                };
                let target = self
                    .canvas_connect_target_at(&fixed_node, world)
                    .or(hover_target)
                    .filter(|t| t != &fixed_node);
                let Some(target) = target else {
                    return;
                };
                let changed = self.canvas.doc.as_mut().is_some_and(|doc| {
                    let Some(e) = doc.edges.iter_mut().find(|e| e.id == edge_id) else {
                        return false;
                    };
                    match end {
                        EdgeEnd::From => {
                            if e.from == target {
                                return false;
                            }
                            e.from = target;
                            e.props.remove("fromBlock");
                        }
                        EdgeEnd::To => {
                            if e.to == target {
                                return false;
                            }
                            e.to = target;
                            e.props.remove("toBlock");
                        }
                    }
                    true
                });
                if changed {
                    self.push_canvas_undo(before);
                    self.save_active_canvas();
                    self.canvas.selected_edge = Some(edge_id);
                    self.keys_to_note(tx);
                }
            }
        }
    }

    pub fn canvas_select_edge(&mut self, id: &str, tx: &mut Tx) {
        self.canvas_commit_text_edit();
        self.canvas_commit_edge_edit();
        self.canvas.selected.clear();
        self.canvas.selected_edge = Some(id.to_string());
        self.keys_to_note(tx);
    }

    pub fn canvas_start_edge_edit(&mut self, id: &str, tx: &mut Tx) {
        let Some(before) = self.canvas.doc.clone() else { return };
        let Some(edge) = before.edges.iter().find(|e| e.id == id) else { return };
        let mut ed = TextEdit::new(&edge.label);
        ed.set_selection(edge.label.len(), edge.label.len());
        self.canvas.selected_edge = Some(id.to_string());
        self.canvas.editing_edge = Some((id.to_string(), ed, before));
        tx.focus(format!("canvas-edge-edit:{id}"), false);
    }

    pub fn canvas_edge_edit_mut(&mut self) -> &mut TextEdit {
        &mut self.canvas.editing_edge.as_mut().expect("canvas editing_edge").1
    }

    pub fn canvas_sync_edge_edit(&mut self) {
        let Some((id, txt)) = self.canvas.editing_edge.as_ref().map(|(id, ed, _)| (id.clone(), ed.text.clone())) else {
            return;
        };
        if let Some(doc) = &mut self.canvas.doc
            && let Some(e) = doc.edges.iter_mut().find(|e| e.id == id)
        {
            e.label = txt;
        }
    }

    pub fn canvas_commit_edge_edit(&mut self) {
        let Some((id, ed, before)) = self.canvas.editing_edge.take() else { return };
        let changed = before
            .edges
            .iter()
            .find(|e| e.id == id)
            .is_some_and(|e| e.label != ed.text);
        if let Some(doc) = &mut self.canvas.doc
            && let Some(e) = doc.edges.iter_mut().find(|e| e.id == id)
        {
            e.label = ed.text.clone();
        }
        if changed {
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    pub fn canvas_reverse_edge(&mut self, id: &str, _tx: &mut Tx) {
        let Some(before) = self.canvas.doc.clone() else { return };
        let changed = self.canvas.doc.as_mut().is_some_and(|doc| {
            let Some(e) = doc.edges.iter_mut().find(|e| e.id == id) else { return false };
            std::mem::swap(&mut e.from, &mut e.to);
            true
        });
        if changed {
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    pub fn canvas_delete_edge(&mut self, id: &str, _tx: &mut Tx) {
        let Some(before) = self.canvas.doc.clone() else { return };
        if !before.edges.iter().any(|e| e.id == id) {
            return;
        }
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.edges.retain(|e| e.id != id);
        }
        if self.canvas.selected_edge.as_deref() == Some(id) {
            self.canvas.selected_edge = None;
        }
        self.save_active_canvas();
    }

    /// `Ctrl+G`: groups the selected cards (supporting nested groups) into a `type: "group"` node.
    pub fn canvas_group_selected(&mut self, tx: &mut Tx) {
        if self.canvas.selected.is_empty() || self.canvas.parse_error.is_some() {
            return;
        }
        self.canvas_commit_text_edit();
        let Some(before) = self.canvas.doc.clone() else { return };
        let members: Vec<String> = self
            .canvas
            .selected
            .iter()
            .filter(|id| before.nodes.iter().any(|n| &n.id == *id))
            .cloned()
            .collect();
        if members.is_empty() {
            return;
        }
        let gid = next_node_id(&before, "g");
        let mut props = BTreeMap::new();
        props.insert(
            "members".into(),
            serde_json::Value::Array(members.iter().cloned().map(serde_json::Value::String).collect()),
        );
        let group_node = CanvasNode {
            id: gid.clone(),
            kind: "group".into(),
            file: None,
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 160.0,
            props,
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            // If we are inside an enclosing group scope, register this nested group as a member of it.
            if let Some(parent_gid) = self.canvas.group_scope.last().cloned()
                && let Some(pg) = doc.nodes.iter_mut().find(|n| n.id == parent_gid && n.kind == "group")
            {
                let mut pm = pg.members();
                pm.retain(|m| !members.contains(m));
                pm.push(gid.clone());
                pg.props.insert(
                    "members".into(),
                    serde_json::Value::Array(pm.into_iter().map(serde_json::Value::String).collect()),
                );
            }
            doc.nodes.insert(0, group_node);
            refit_groups(doc);
        }
        self.canvas.selected = vec![gid];
        self.save_active_canvas();
        let _ = tx;
    }

    /// `Ctrl+Shift+G`: ungroups selected group node(s) while keeping all member nodes in place
    /// and leaving them selected (one level per invocation for nested groups, with full undo).
    pub fn canvas_ungroup_selected(&mut self, tx: &mut Tx) {
        if self.canvas.selected.is_empty() || self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let group_members_by_id: HashMap<String, Vec<String>> = self
            .canvas
            .selected
            .iter()
            .filter_map(|id| {
                before
                    .nodes
                    .iter()
                    .find(|n| &n.id == id && n.kind == "group")
                    .map(|g| (g.id.clone(), g.members()))
            })
            .collect();
        if group_members_by_id.is_empty() {
            return;
        }
        let mut next_selected = Vec::new();
        for sid in &self.canvas.selected {
            if let Some(members) = group_members_by_id.get(sid) {
                for m in members {
                    if !next_selected.contains(m) {
                        next_selected.push(m.clone());
                    }
                }
            } else if !next_selected.contains(sid) {
                next_selected.push(sid.clone());
            }
        }
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.retain(|n| !group_members_by_id.contains_key(&n.id));
            doc.edges
                .retain(|e| !group_members_by_id.contains_key(&e.from) && !group_members_by_id.contains_key(&e.to));
            for n in &mut doc.nodes {
                if n.kind == "group" {
                    let old_ms = n.members();
                    if old_ms.iter().any(|m| group_members_by_id.contains_key(m)) {
                        let mut spliced = Vec::new();
                        for m in old_ms {
                            if let Some(children) = group_members_by_id.get(&m) {
                                for c in children {
                                    if !spliced.contains(c) {
                                        spliced.push(c.clone());
                                    }
                                }
                            } else if !spliced.contains(&m) {
                                spliced.push(m);
                            }
                        }
                        n.props.insert(
                            "members".into(),
                            serde_json::Value::Array(spliced.into_iter().map(serde_json::Value::String).collect()),
                        );
                    }
                }
            }
            refit_groups(doc);
        }
        self.canvas.group_scope.retain(|g| !group_members_by_id.contains_key(g));
        self.canvas.selected = next_selected;
        self.save_active_canvas();
        let _ = tx;
    }

    /// Selection bar `"Line up"`: aligns 2+ selected cards cleanly in a horizontal row.
    /// Cards on the active path come first in exact `canvas_path_order()` sequence; remaining
    /// non-path cards follow left-to-right by `(x, y)`.
    pub fn canvas_line_up_selected(&mut self, _tx: &mut Tx) {
        if self.canvas.selected.len() < 2 || self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let path_order = self.canvas_path_order();
        let mut items: Vec<(String, f64, f64, f64, Option<usize>)> = self
            .canvas
            .selected
            .iter()
            .filter_map(|id| {
                before
                    .nodes
                    .iter()
                    .find(|n| &n.id == id && n.kind != "group")
                    .map(|n| {
                        let rank = path_order.iter().position(|pid| pid == &n.id);
                        (n.id.clone(), n.x, n.y, n.width, rank)
                    })
            })
            .collect();
        if items.len() < 2 {
            return;
        }
        let start_x = items.iter().map(|i| i.1).fold(f64::MAX, f64::min);
        let top_y = items.iter().map(|i| i.2).fold(f64::MAX, f64::min);
        items.sort_by(|a, b| match (a.4, b.4) {
            (Some(ra), Some(rb)) => ra.cmp(&rb),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a
                .1
                .partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal)),
        });
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            let mut cursor_x = start_x;
            for (id, _, _, w, _) in items {
                if let Some(n) = doc.nodes.iter_mut().find(|n| n.id == id) {
                    n.x = cursor_x.round();
                    n.y = top_y.round();
                }
                cursor_x += w + 28.0;
            }
            refit_groups(doc);
        }
        self.save_active_canvas();
    }

    /// Selection bar `"Connect"`: connects selected cards sequentially (`a -> b -> c`).
    pub fn canvas_connect_selected(&mut self, _tx: &mut Tx) {
        if self.canvas.selected.len() < 2 || self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let order = self.canvas.selected.clone();
        let mut added = false;
        if let Some(doc) = &mut self.canvas.doc {
            for pair in order.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                if a != b && !doc.edges.iter().any(|e| &e.from == a && &e.to == b) {
                    let eid = next_edge_id(doc);
                    doc.edges.push(CanvasEdge::new(eid, a.clone(), b.clone(), "", false));
                    added = true;
                }
            }
        }
        if added {
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    /// `Tab`: selects the next node along a connected line from the currently selected node.
    pub fn canvas_tab_next(&mut self, reverse: bool) {
        let Some(doc) = &self.canvas.doc else { return };
        let Some(cur) = self.canvas.selected.last() else {
            if let Some(first) = doc.nodes.first() {
                self.canvas.selected = vec![first.id.clone()];
            }
            return;
        };
        let next = if reverse {
            doc.edges.iter().find(|e| &e.to == cur).map(|e| e.from.clone())
                .or_else(|| doc.edges.iter().find(|e| &e.from == cur).map(|e| e.to.clone()))
        } else {
            doc.edges.iter().find(|e| &e.from == cur).map(|e| e.to.clone())
                .or_else(|| doc.edges.iter().find(|e| &e.to == cur).map(|e| e.from.clone()))
        };
        if let Some(nid) = next {
            self.canvas.selected = vec![nid];
        }
    }

    fn canvas_cache_epoch(&self) -> (u64, u64) {
        self.vault.as_ref().map_or((0, 0), |v| (v.id(), v.writes()))
    }

    /// S18: Cached PDF page count keyed by `(vault_id, vault_writes, rel)` — never calls
    /// `std::fs::read` on every frame.
    pub fn canvas_pdf_pages(&self, rel: &str) -> Option<usize> {
        let (vid, vw) = self.canvas_cache_epoch();
        let key = (vid, vw, rel.to_string());
        if let Some(&cached) = self.canvas.pdf_pages_cache.borrow().get(&key) {
            return cached;
        }
        let pages = self
            .vault
            .as_ref()
            .and_then(|v| std::fs::read(v.path.join(rel)).ok())
            .and_then(|bytes| canvas::scan_pdf_page_count(&bytes));
        let mut cache = self.canvas.pdf_pages_cache.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(key, pages);
        pages
    }

    /// S18: Cached nested-canvas miniature rectangles keyed by `(vault_id, vault_writes, rel)` —
    /// never calls `canvas::parse` on every frame.
    pub fn canvas_nested_mini(&self, rel: &str) -> Option<Vec<NestedMiniRect>> {
        let (vid, vw) = self.canvas_cache_epoch();
        let key = (vid, vw, rel.to_string());
        if let Some(cached) = self.canvas.nested_mini_cache.borrow().get(&key) {
            return cached.clone();
        }
        let parsed = self.canvases().get(rel).and_then(|raw| canvas::parse(raw).ok()).map(|sub| {
            sub.nodes
                .into_iter()
                .map(|sn| NestedMiniRect {
                    rect: [sn.x as f32, sn.y as f32, sn.width as f32, sn.height as f32],
                    is_group: sn.kind == "group",
                    sticky_color: (sn.prop_bool("sticky") == Some(true))
                        .then(|| sn.prop_str("color").unwrap_or("sand").to_string()),
                })
                .collect::<Vec<_>>()
        });
        let mut cache = self.canvas.nested_mini_cache.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(key, parsed.clone());
        parsed
    }

    /// Groups have no collapsed/folded card UI, so legacy `props.folded` never hides members.
    pub fn canvas_folded_member_ids(&self) -> HashSet<String> {
        HashSet::new()
    }

    /// S12: Copies selected cards/groups (including all recursive group members and internal edges).
    pub fn canvas_copy_selected(&mut self, tx: &mut Tx) -> bool {
        if self.canvas.selected.is_empty() {
            return false;
        }
        let Some(doc) = &self.canvas.doc else { return false };
        let mut ids: HashSet<String> = self.canvas.selected.iter().cloned().collect();
        for sid in &self.canvas.selected {
            ids.extend(group_descendants(doc, sid));
        }
        let nodes: Vec<CanvasNode> = doc
            .nodes
            .iter()
            .filter(|n| ids.contains(&n.id))
            .cloned()
            .collect();
        if nodes.is_empty() {
            return false;
        }
        let edges: Vec<CanvasEdge> = doc
            .edges
            .iter()
            .filter(|e| ids.contains(&e.from) && ids.contains(&e.to))
            .cloned()
            .collect();
        self.canvas.clipboard = Some((nodes, edges));
        self.toast("Copied", tx);
        true
    }

    /// S12: Pastes copied cards/groups (with remapped IDs and internal edges/members) in one undo step.
    pub fn canvas_paste_cards(&mut self, tx: &mut Tx) -> bool {
        let Some((src_nodes, src_edges)) = self.canvas.clipboard.clone() else {
            return false;
        };
        self.canvas_paste_bundle(src_nodes, src_edges, 32.0, tx)
    }

    /// Duplicates selected cards/groups (including recursive group members and internal edges)
    /// directly onto the canvas in one undo step (`Ctrl+D` / vertical toolbar `Duplicate`).
    pub fn canvas_duplicate_selected(&mut self, tx: &mut Tx) -> bool {
        if self.canvas.parse_error.is_some() || self.canvas.selected.is_empty() {
            return false;
        }
        let Some(doc) = &self.canvas.doc else { return false };
        let mut ids: HashSet<String> = self.canvas.selected.iter().cloned().collect();
        for sid in &self.canvas.selected {
            ids.extend(group_descendants(doc, sid));
        }
        let nodes: Vec<CanvasNode> = doc
            .nodes
            .iter()
            .filter(|n| ids.contains(&n.id))
            .cloned()
            .collect();
        if nodes.is_empty() {
            return false;
        }
        let edges: Vec<CanvasEdge> = doc
            .edges
            .iter()
            .filter(|e| ids.contains(&e.from) && ids.contains(&e.to))
            .cloned()
            .collect();
        self.canvas_paste_bundle(nodes, edges, 24.0, tx)
    }

    fn canvas_paste_bundle(
        &mut self,
        src_nodes: Vec<CanvasNode>,
        src_edges: Vec<CanvasEdge>,
        offset: f64,
        tx: &mut Tx,
    ) -> bool {
        if self.canvas.parse_error.is_some() {
            return false;
        }
        let Some(before) = self.canvas.doc.clone() else { return false };
        let Some(doc) = &mut self.canvas.doc else { return false };
        let mut id_map: HashMap<String, String> = HashMap::new();
        let mut new_nodes: Vec<CanvasNode> = Vec::with_capacity(src_nodes.len());
        let mut top_ids: Vec<String> = Vec::new();
        let mut member_set: HashSet<String> = HashSet::new();
        for n in &src_nodes {
            if n.kind == "group" {
                for m in n.members() {
                    member_set.insert(m);
                }
            }
        }
        for n in &src_nodes {
            let prefix = match n.kind.as_str() {
                "group" => "g",
                "text" => "t",
                "shape" => "sh",
                "ink" => "k",
                "scene" => "sc",
                "link" => "w",
                "canvas" => "c",
                "pile" => "p",
                _ => "n",
            };
            let nid = {
                let mut k = 1usize;
                loop {
                    let cand = format!("{prefix}{k}");
                    if !doc.nodes.iter().any(|x| x.id == cand)
                        && !id_map.values().any(|x| x == &cand)
                    {
                        break cand;
                    }
                    k += 1;
                }
            };
            if !member_set.contains(&n.id) {
                top_ids.push(nid.clone());
            }
            id_map.insert(n.id.clone(), nid);
        }
        for mut n in src_nodes {
            let old_id = n.id.clone();
            n.id = id_map[&old_id].clone();
            n.x += offset;
            n.y += offset;
            if n.kind == "group" {
                let remapped: Vec<serde_json::Value> = n
                    .members()
                    .into_iter()
                    .map(|m| serde_json::Value::String(id_map.get(&m).cloned().unwrap_or(m)))
                    .collect();
                n.props.insert("members".into(), serde_json::Value::Array(remapped));
            }
            new_nodes.push(n);
        }
        for n in new_nodes {
            doc.nodes.push(n);
        }
        for mut e in src_edges {
            if let (Some(nf), Some(nt)) = (id_map.get(&e.from), id_map.get(&e.to)) {
                e.id = next_edge_id(doc);
                e.from = nf.clone();
                e.to = nt.clone();
                doc.edges.push(e);
            }
        }
        self.canvas.selected = top_ids;
        self.canvas.format_sub = None;
        self.push_canvas_undo(before);
        self.save_active_canvas();
        let _ = tx;
        true
    }

    /// S4: Opens and focuses the floating canvas-wide find bar (`Ctrl+F`).
    pub fn canvas_open_find(&mut self, tx: &mut Tx) {
        self.canvas.find_open = true;
        self.canvas_find_refresh(false, None);
        tx.focus("canvas-find-input", false);
    }

    /// S4: Closes the floating canvas-wide find bar.
    pub fn canvas_close_find(&mut self, tx: &mut Tx) {
        self.canvas.find_open = false;
        self.canvas.find_hits.clear();
        self.canvas.find_cur = 0;
        self.keys_to_note(tx);
    }

    pub fn canvas_find_query_mut(&mut self) -> &mut TextEdit {
        &mut self.canvas.find_query
    }

    /// S4: Recomputes matching card IDs across every card on the active canvas.
    pub fn canvas_find_refresh(&mut self, jump: bool, tx: Option<&mut Tx>) {
        let q = self.canvas.find_query.text.trim().to_lowercase();
        self.canvas.find_hits.clear();
        if q.is_empty() {
            self.canvas.find_cur = 0;
            return;
        }
        let Some(doc) = self.canvas.doc.clone() else { return };
        let mut hits: Vec<(f64, f64, String)> = Vec::new();
        for n in &doc.nodes {
            let matched = match n.kind.as_str() {
                "file" => {
                    let rel = n.file.as_deref().unwrap_or("");
                    let name_hit = rel.to_lowercase().contains(&q) || md::base(rel).to_lowercase().contains(&q);
                    if name_hit {
                        true
                    } else if is_note_path(rel) && !self.is_note_locked_file(rel) {
                        let txt = self.note_text_for(rel);
                        if let Some(brefs) = n.blocks() {
                            brefs.iter().any(|br| match canvas::resolve_block_ref(txt, br) {
                                canvas::ResolvedBlock::Exact(ib) => ib.raw.to_lowercase().contains(&q),
                                _ => false,
                            })
                        } else {
                            txt.to_lowercase().contains(&q)
                        }
                    } else {
                        false
                    }
                }
                "group" => false,
                "link" => {
                    n.prop_str("url").unwrap_or("").to_lowercase().contains(&q)
                        || node_text(n).to_lowercase().contains(&q)
                }
                "canvas" => n
                    .file
                    .as_deref()
                    .map(canvas::canvas_name)
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&q),
                "pile" => {
                    self.pile_label(n).to_lowercase().contains(&q)
                        || self
                            .canvas_pile_matches(n)
                            .iter()
                            .any(|r| r.to_lowercase().contains(&q))
                }
                _ => node_text(n).to_lowercase().contains(&q),
            };
            if matched {
                hits.push((n.y, n.x, n.id.clone()));
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        self.canvas.find_hits = hits.into_iter().map(|(_, _, id)| id).collect();
        if self.canvas.find_cur >= self.canvas.find_hits.len() {
            self.canvas.find_cur = 0;
        }
        if jump && let Some(id) = self.canvas.find_hits.get(self.canvas.find_cur).cloned() {
            self.canvas_focus_card_impl(&id);
            if let Some(tx) = tx {
                self.canvas_find_scroll_card(&id, tx);
                if self.canvas.viewport.is_gliding() {
                    tx.wake_after(Duration::from_millis(16));
                }
            }
        }
    }

    /// Active canvas find query (`S3`) when the canvas find bar is open and non-empty.
    pub fn canvas_find_query(&self) -> Option<&str> {
        if !self.canvas.find_open {
            return None;
        }
        let q = self.canvas.find_query.text.trim();
        (!q.is_empty()).then_some(q)
    }

    /// Compiled case-insensitive `FindMatcher` for active canvas find highlighting (`S3`).
    pub fn canvas_find_matcher(&self) -> Option<std::rc::Rc<crate::md::FindMatcher>> {
        let q = self.canvas_find_query()?;
        crate::md::FindMatcher::compile(q, crate::md::FindOpts::default()).ok().map(std::rc::Rc::new)
    }

    /// S3/S4: Scrolls a matched note card's live view to the first match of `canvas.find_query` so
    /// finding text inside a long card lands directly on the matching block/line in all five views.
    fn canvas_find_scroll_card(&mut self, card_id: &str, tx: &mut Tx) {
        let q = self.canvas.find_query.text.trim().to_string();
        if q.is_empty() {
            return;
        }
        let Some(sc) = self.canvas_node_view_scope(card_id) else {
            return;
        };
        let q_low = q.to_lowercase();
        let vid = ViewId::Card(card_id.to_string());
        let scroll_key = vid.key(crate::reader::SCROLL);
        self.in_view(&sc, |s| {
            let text = s.active_text().to_string();
            let Some(match_line) = text.lines().position(|l| l.to_lowercase().contains(&q_low)) else {
                return;
            };
            match s.mode {
                Mode::Preview => {
                    let doc = s.doc();
                    if let Some(bi) = doc
                        .blocks
                        .iter()
                        .position(|b| b.lines.start <= match_line && match_line < b.lines.end)
                        .or_else(|| doc.blocks.iter().rposition(|b| b.lines.start <= match_line))
                    {
                        let rk = vid.key(&s.row_key(&doc, bi));
                        tx.scroll_into_view_in(scroll_key, rk);
                    }
                }
                Mode::Edit => {
                    let doc = s.doc();
                    if let Some(bi) = doc
                        .blocks
                        .iter()
                        .position(|b| b.lines.start <= match_line && match_line < b.lines.end)
                        .or_else(|| doc.blocks.iter().rposition(|b| b.lines.start <= match_line))
                    {
                        let rk = vid.key(&format!("wysiwym-row:{}", s.row_key(&doc, bi)));
                        tx.scroll_into_view_in(scroll_key, rk);
                    }
                }
                Mode::Source => {
                    let fk = vid.key(crate::reader::FIND_CUR);
                    tx.scroll_into_view_in(scroll_key.clone(), fk);
                    // Also nudge scroll immediately when the highlight commits on the next frame.
                    let total_lines = text.lines().count().max(1) as f32;
                    let max_y = s.reader.scroll.get()[1];
                    if max_y > 1.0 {
                        let frac = (match_line as f32 / total_lines).clamp(0.0, 1.0);
                        tx.scroll_to_instant(scroll_key, 0.0, (frac * max_y).min(max_y));
                    }
                }
                Mode::Map => {
                    let t = s.map_tree();
                    if let Some(idx) = t
                        .nodes
                        .iter()
                        .position(|n| n.own.start <= match_line && match_line < n.own.end)
                    {
                        s.map_select(idx, tx);
                        s.map.viewport.stop();
                        let laid = s.map_laid();
                        if let Some(p) = laid.at[idx] {
                            let sz = [s.view_w.get().max(120.0), s.view_h.get().max(80.0)];
                            let z = s.map_camera().1.max(0.85);
                            let cx = p.x + p.w * 0.5;
                            let cy = p.y + p.h * 0.5;
                            if let Some(v) = s.map_view_mut() {
                                v.placed = true;
                            }
                            s.set_camera([sz[0] * 0.5 - cx * z, sz[1] * 0.5 - cy * z], z);
                        }
                    }
                }
                Mode::Board => {
                    let t = s.map_tree();
                    if let Some((idx, n)) = t
                        .nodes
                        .iter()
                        .enumerate()
                        .find(|(_, n)| n.own.start <= match_line && match_line < n.own.end)
                    {
                        s.board_select(n.id);
                        s.board_scroll_to_item(idx, &t, tx);
                    }
                }
            }
        });
    }

    /// S4: Jumps to the next/previous matching card in canvas find.
    pub fn canvas_find_step(&mut self, delta: i32, tx: &mut Tx) {
        if self.canvas.find_hits.is_empty() {
            self.canvas_find_refresh(false, None);
        }
        let len = self.canvas.find_hits.len();
        if len == 0 {
            return;
        }
        self.canvas.find_cur = (self.canvas.find_cur as isize + delta as isize).rem_euclid(len as isize) as usize;
        let id = self.canvas.find_hits[self.canvas.find_cur].clone();
        self.canvas_focus_card_impl(&id);
        self.canvas_find_scroll_card(&id, tx);
        if self.canvas.viewport.is_gliding() {
            tx.wake_after(Duration::from_millis(16));
        }
    }

    /// Counts for the right-panel `Show` list: `[drawn_lines, lifted_blocks, shapes_stickies]`.
    pub fn canvas_show_counts(&self) -> [usize; 3] {
        let Some(doc) = &self.canvas.doc else { return [0; 3] };
        let drawn = doc.edges.len();
        let lifted = doc.nodes.iter().filter(|n| n.blocks().is_some()).count();
        let shapes = doc
            .nodes
            .iter()
            .filter(|n| matches!(n.kind.as_str(), "shape" | "ink") || (n.kind == "text" && n.prop_bool("sticky") == Some(true)))
            .count();
        [drawn, lifted, shapes]
    }

    /// Nudges all selected cards by `(dx, dy)` world points.
    pub fn canvas_nudge(&mut self, dx: f32, dy: f32) {
        if self.canvas.selected.is_empty() || self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            let mut move_set: HashSet<String> = self.canvas.selected.iter().cloned().collect();
            for sid in self.canvas.selected.clone() {
                move_set.extend(group_descendants(doc, &sid));
            }
            for n in &mut doc.nodes {
                if move_set.contains(&n.id) {
                    n.x = (n.x + dx as f64).round();
                    n.y = (n.y + dy as f64).round();
                }
            }
            refit_groups(doc);
        }
        self.save_active_canvas();
    }

    /// Toggles Autofit mode: when enabled, navigating with arrows or Tab automatically fits and
    /// centers the focused object (or active multi-selection) in the canvas viewport.
    pub fn canvas_toggle_autofit(&mut self, tx: &mut Tx) {
        self.canvas.autofit = !self.canvas.autofit;
        if self.canvas.autofit {
            self.canvas_fit_selection_centered(tx);
        }
    }

    /// Toggles visibility of the bottom-left Canvas Overview minimap and persists the preference.
    pub fn canvas_toggle_minimap(&mut self) {
        self.persist.canvas_minimap = !self.persist.canvas_minimap;
        if !self.persist.canvas_minimap {
            self.canvas.ov_xform.set(None);
        }
        self.persist_later();
    }

    /// Unobstructed safe viewport `[x0, y0, x1, y1]` inside `"canvas-stage"` (stage-local coords),
    /// excluding any overlay sidebar/outline drawer, top canvas find bar, and the floating 40 pt
    /// bottom toolbar so fitted or stepped-in cards never sit behind window chrome.
    pub(crate) fn canvas_safe_viewport(&self) -> [f32; 4] {
        let sr = self.canvas.stage_rect.get();
        let sw = sr[2].max(320.0);
        let sh = sr[3].max(240.0);
        let left_drawer = if self.drawer() == Some(crate::app::Drawer::Sidebar)
            && !self.focus
            && self.view_w.get() < crate::app::SIDEBAR_DOCK_W
        {
            crate::page::SIDEBAR_W
        } else {
            0.0
        };
        let right_drawer = if self.drawer() == Some(crate::app::Drawer::Outline)
            && !self.focus
            && self.view_w.get() < crate::app::OUTLINE_DOCK_W
        {
            crate::page::OUTLINE_W
        } else {
            0.0
        };
        let top_chrome: f32 = if self.canvas.find_open { 52.0 } else { 0.0 };
        let bottom_chrome = if sh >= 360.0 {
            crate::page::CANVAS_BOTTOM_CHROME
        } else {
            0.0
        };
        let x0 = left_drawer.min(sw * 0.5);
        let y0 = top_chrome.min(sh * 0.4);
        let x1 = (sw - right_drawer).max(x0 + 160.0);
        let y1 = (sh - bottom_chrome).max(y0 + 120.0);
        [x0, y0, x1, y1]
    }

    /// When stepping into a card whose rendered text would be illegible (`< STEP_IN_LEGIBLE_PX`),
    /// saves the current canvas camera and glides in to fit the card inside the unobstructed
    /// viewport (accounting for open sidebar, top bar, right panel, and bottom toolbar) at normal
    /// readable text size.
    fn canvas_auto_zoom_for_step_in(&mut self, id: &str, tx: &mut Tx) {
        let Some(node) = self
            .canvas
            .doc
            .as_ref()
            .and_then(|d| d.nodes.iter().find(|n| n.id == id))
            .cloned()
        else {
            return;
        };
        let (base_px, normal_zoom) = if node.kind == "file" {
            let vz = node
                .prop_f64("viewZoom")
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(1.0) as f32;
            (14.0 * vz, (1.0 / vz).clamp(0.75, MAX_ZOOM))
        } else {
            let fpx = CanvasNodeStyle::from_node(&node).font_size_px.max(8.0);
            (fpx, (16.0 / fpx).max(1.0).clamp(0.75, MAX_ZOOM))
        };
        let cur = self.canvas_camera();
        let cam = CanvasCamera::from_2d(self.canvas.viewport.target(cur.as_2d()), cur.fitted);
        if base_px * cam.zoom >= STEP_IN_LEGIBLE_PX {
            return;
        }
        let [sx0, sy0, sx1, sy1] = self.canvas_safe_viewport();
        let usable_w = (sx1 - sx0).max(160.0);
        let usable_h = (sy1 - sy0).max(120.0);
        let pad_x = (usable_w * 0.06).clamp(20.0, 48.0);
        let pad_y = (usable_h * 0.06).clamp(20.0, 48.0);
        let fit_w = (usable_w - 2.0 * pad_x).max(80.0);
        let fit_h = (usable_h - 2.0 * pad_y).max(80.0);
        let bw = (node.width as f32).max(40.0);
        let bh = (node.height as f32).max(32.0);
        let fit_zoom = ((fit_w / bw).min(fit_h / bh)).clamp(MIN_ZOOM, MAX_ZOOM);
        let target_zoom = normal_zoom.min(fit_zoom).clamp(MIN_ZOOM, MAX_ZOOM);
        if target_zoom <= cam.zoom + 0.02 {
            return;
        }
        self.canvas.step_in_return_cam.get_or_insert(cam);
        let cx = node.x as f32 + bw * 0.5;
        let cy = node.y as f32 + bh * 0.5;
        let view_cx = (sx0 + sx1) * 0.5;
        let view_cy = (sy0 + sy1) * 0.5;
        let target = CanvasCamera {
            pan: [view_cx - cx * target_zoom, view_cy - cy * target_zoom],
            zoom: target_zoom,
            fitted: true,
        };
        self.canvas_glide_to(target, Some(tx));
    }

    /// Smoothly restores the canvas camera saved before stepping into an illegible card.
    pub fn canvas_restore_step_in_camera(&mut self, tx: &mut Tx) {
        if let Some(saved) = self.canvas.step_in_return_cam.take() {
            self.canvas_glide_to(saved, Some(tx));
        }
    }

    /// Smoothly glides and zooms the canvas so `rect` (`[x, y, w, h]` in world coords) is fit
    /// with breathing room and centered inside the unobstructed canvas viewport.
    fn canvas_fit_rect_centered(&mut self, rect: [f64; 4], tx: &mut Tx) {
        let [sx0, sy0, sx1, sy1] = self.canvas_safe_viewport();
        let usable_w = (sx1 - sx0).max(160.0);
        let usable_h = (sy1 - sy0).max(120.0);
        let pad_x = (usable_w * 0.12).clamp(32.0, 120.0);
        let pad_y = (usable_h * 0.12).clamp(32.0, 96.0);
        let bw = (rect[2] as f32).max(40.0);
        let bh = (rect[3] as f32).max(32.0);
        let zoom = (((usable_w - 2.0 * pad_x) / bw).min((usable_h - 2.0 * pad_y) / bh))
            .clamp(0.45, 1.85);
        let cx = rect[0] as f32 + bw * 0.5;
        let cy = rect[1] as f32 + bh * 0.5;
        let view_cx = (sx0 + sx1) * 0.5;
        let view_cy = (sy0 + sy1) * 0.5;
        let cam = CanvasCamera {
            pan: [view_cx - cx * zoom, view_cy - cy * zoom],
            zoom,
            fitted: true,
        };
        self.canvas_glide_to(cam, Some(tx));
    }

    /// Fits and centers the bounding box of all currently selected canvas objects.
    fn canvas_fit_selection_centered(&mut self, tx: &mut Tx) {
        let bounds = self.canvas.doc.as_ref().and_then(|doc| {
            let group_members = selected_member_ids(doc, &self.canvas.selected);
            let mut x0 = f64::INFINITY;
            let mut y0 = f64::INFINITY;
            let mut x1 = f64::NEG_INFINITY;
            let mut y1 = f64::NEG_INFINITY;
            let mut any = false;
            for n in &doc.nodes {
                if n.kind != "group" && (self.canvas.is_selected(&n.id) || group_members.contains(&n.id)) {
                    x0 = x0.min(n.x);
                    y0 = y0.min(n.y);
                    x1 = x1.max(n.x + n.width);
                    y1 = y1.max(n.y + n.height);
                    any = true;
                }
            }
            any.then_some([x0, y0, (x1 - x0).max(40.0), (y1 - y0).max(32.0)])
        });
        if let Some(rect) = bounds {
            self.canvas_fit_rect_centered(rect, tx);
        }
    }

    /// `Arrows` (`extend = false`) navigates to the nearest visible canvas object in direction
    /// `(dx, dy)` and glides it into view; `Shift+Arrows` (`extend = true`) extends selection in
    /// order (or steps back one item when moving to the previous selected card) for Group / Path.
    pub fn canvas_select_nearest(&mut self, dx: f32, dy: f32, extend: bool, tx: &mut Tx) {
        let Some(doc) = &self.canvas.doc else { return };
        if doc.nodes.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        let mut candidates: Vec<(String, [f64; 4])> = Vec::new();
        for n in &doc.nodes {
            if n.kind == "group" || !in_group_scope(doc, &n.id, &self.canvas.group_scope) {
                continue;
            }
            let is_drawing = matches!(n.kind.as_str(), "shape" | "ink")
                || (n.kind == "text" && n.prop_bool("sticky") == Some(true));
            if is_drawing && !self.canvas.show.shapes_stickies {
                continue;
            }
            let eff = enclosing_group_outside_scope(doc, &n.id, &self.canvas.group_scope)
                .unwrap_or_else(|| n.id.clone());
            if !seen.insert(eff.clone()) {
                continue;
            }
            let rect = if eff == n.id {
                [n.x, n.y, n.width, n.height]
            } else {
                let members = group_descendants(doc, &eff);
                let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
                for m in doc.nodes.iter().filter(|m| m.kind != "group" && members.contains(&m.id)) {
                    x0 = x0.min(m.x);
                    y0 = y0.min(m.y);
                    x1 = x1.max(m.x + m.width);
                    y1 = y1.max(m.y + m.height);
                }
                if x0.is_finite() {
                    [x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)]
                } else {
                    [n.x, n.y, n.width, n.height]
                }
            };
            candidates.push((eff, rect));
        }
        let cur = self
            .canvas
            .selected
            .last()
            .and_then(|id| candidates.iter().find(|(cid, _)| cid == id));
        let next_rect: Option<(String, [f64; 4])> = if let Some((cur_id, cr)) = cur {
            let cx = (cr[0] + cr[2] * 0.5) as f32;
            let cy = (cr[1] + cr[3] * 0.5) as f32;
            let mut best: Option<(f32, &(String, [f64; 4]))> = None;
            for cand in &candidates {
                if &cand.0 == cur_id {
                    continue;
                }
                let nx = (cand.1[0] + cand.1[2] * 0.5) as f32;
                let ny = (cand.1[1] + cand.1[3] * 0.5) as f32;
                let vx = nx - cx;
                let vy = ny - cy;
                let forward = vx * dx + vy * dy;
                if forward <= 1.0 {
                    continue;
                }
                let perp = (vx * dy - vy * dx).abs();
                let score = forward + perp * 2.2;
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, cand));
                }
            }
            best.map(|(_, c)| c.clone())
        } else {
            let vc = self.canvas_view_center_world();
            candidates
                .iter()
                .min_by(|a, b| {
                    let da = ((a.1[0] + a.1[2] * 0.5) as f32 - vc[0])
                        .hypot((a.1[1] + a.1[3] * 0.5) as f32 - vc[1]);
                    let db = ((b.1[0] + b.1[2] * 0.5) as f32 - vc[0])
                        .hypot((b.1[1] + b.1[3] * 0.5) as f32 - vc[1]);
                    da.total_cmp(&db)
                })
                .cloned()
        };
        if let Some((id, rect)) = next_rect {
            if extend {
                if self.canvas.selected.len() >= 2
                    && self.canvas.selected[self.canvas.selected.len() - 2] == id
                {
                    self.canvas.selected.pop();
                } else {
                    self.canvas.selected.retain(|s| s != &id);
                    self.canvas.selected.push(id);
                }
            } else {
                self.canvas.selected = vec![id];
            }
            self.canvas.selected_edge = None;
            self.canvas.format_sub = None;
            if self.canvas.autofit {
                if extend && self.canvas.selected.len() > 1 {
                    self.canvas_fit_selection_centered(tx);
                } else {
                    self.canvas_fit_rect_centered(rect, tx);
                }
            } else {
                self.canvas_glide_rect_into_view(rect, tx);
            }
        }
    }

    /// `Esc` on a canvas: steps out one level at a time, innermost to outermost:
    /// modal peek -> active drag -> inline editor -> stepped-in card -> notice/prompt/zen-edge ->
    /// open format sub-minibar -> canvas find -> path play -> non-Select tool -> entered group ->
    /// selection -> docked beside -> nested canvas. Never exits zen mode.
    pub fn canvas_esc(&mut self, tx: &mut Tx) -> bool {
        if self.canvas.peek.is_some() {
            self.canvas_close_peek(tx);
            return true;
        }
        if let Some(drag) = self.canvas.drag.take() {
            match drag {
                CanvasDrag::Move { before, .. }
                | CanvasDrag::Resize { before, .. }
                | CanvasDrag::LinePoint { before, .. } => {
                    self.canvas.doc = Some(before);
                    self.canvas.doc_gen = self.canvas.doc_gen.wrapping_add(1);
                }
                CanvasDrag::Marquee { base, .. } => {
                    self.canvas.selected = base;
                }
                CanvasDrag::Pan { .. }
                | CanvasDrag::Connect { .. }
                | CanvasDrag::ReconnectEdge { .. }
                | CanvasDrag::Pen { .. }
                | CanvasDrag::AutoShape { .. }
                | CanvasDrag::Shape { .. }
                | CanvasDrag::LineDrag { .. } => {}
            }
            self.canvas.snap_guides.clear();
            return true;
        }
        if self.canvas.line_draft.is_some() {
            self.canvas_commit_line_draft(false, tx);
            return true;
        }
        if self.canvas.editing_line.is_some() {
            self.canvas_commit_line_edit();
            self.keys_to_note(tx);
            return true;
        }
        if self.canvas.editing_text.is_some() {
            self.canvas_commit_text_edit();
            self.canvas_restore_step_in_camera(tx);
            self.keys_to_note(tx);
            return true;
        }
        if self.canvas.editing_edge.is_some() {
            self.canvas_commit_edge_edit();
            self.keys_to_note(tx);
            return true;
        }
        if self.canvas.lifted_edit_session.is_some() {
            self.canvas_commit_lifted_edit();
            self.canvas.stepped_in = None;
            self.canvas_restore_step_in_camera(tx);
            self.keys_to_note(tx);
            return true;
        }
        if let Some(nid) = self.canvas.stepped_in.take() {
            if let Some(sc) = self.canvas_node_view_scope(&nid)
                && matches!(sc, crate::note_view::ViewScope::Mounted { mode: Mode::Edit, .. })
            {
                self.in_view(&sc, |s| {
                    s.wysiwym_commit_active();
                    s.wysiwym.active = None;
                });
            }
            self.canvas_restore_step_in_camera(tx);
            self.keys_to_note(tx);
            return true;
        }
        if self.dismiss_notice() {
            return true;
        }
        if self.escape_prompts(tx) {
            return true;
        }
        if self.canvas.format_sub.take().is_some() {
            return true;
        }
        if self.canvas.find_open {
            self.canvas_close_find(tx);
            return true;
        }
        if self.canvas.play.is_some() {
            self.canvas_play_stop(tx);
            return true;
        }
        if self.canvas.tool != CanvasTool::Select || self.canvas.connect_from.is_some() {
            self.canvas.tool = CanvasTool::Select;
            self.canvas.connect_from = None;
            return true;
        }
        if let Some(gid) = self.canvas.group_scope.pop() {
            self.canvas.selected = vec![gid];
            self.canvas.format_sub = None;
            return true;
        }
        if self.canvas.selected_edge.take().is_some() {
            self.canvas.format_sub = None;
            return true;
        }
        if !self.canvas.selected.is_empty() {
            self.canvas.selected.clear();
            self.canvas.format_sub = None;
            return true;
        }
        if self.canvas.beside.is_some() {
            self.canvas_close_beside(tx);
            return true;
        }
        if !self.canvas.canvas_stack.is_empty() {
            self.canvas_leave_nested(None, tx);
            return true;
        }
        false
    }

    /// Handles canvas keyboard shortcuts (`Behaviour` board).
    pub fn canvas_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.canvas.parse_error.is_some() {
            return false;
        }
        let m = ev.mods;
        let ctrl = m.ctrl || m.cmd;

        if matches!(ev.key, Key::Escape) && m == Mods::default() {
            return self.canvas_esc(tx);
        }

        // Stage 8: While playing a path (`Ctrl+Shift+P`), arrows / Space step along it.
        if self.canvas.play.is_some() && !ctrl && !m.alt && !m.logo {
            match &ev.key {
                Key::Right | Key::Down => { self.canvas_play_step(1, tx); return true; }
                Key::Left | Key::Up => { self.canvas_play_step(-1, tx); return true; }
                Key::Text(t) if t == " " => { self.canvas_play_step(1, tx); return true; }
                _ => {}
            }
        }

        // Undo / Redo (`Ctrl+Z`, `Ctrl+Shift+Z`, `Ctrl+Y`), Find (`Ctrl+F`), Copy/Paste (`Ctrl+C`/`V`).
        if ctrl && !m.alt && !m.logo {
            let is_b = matches!(&ev.key, Key::Command('b'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("b"));
            if is_b && !m.shift && self.canvas.stepped_in.is_none() && self.canvas.peek.is_none() {
                self.toggle_left(tx);
                return true;
            }
            let is_f = matches!(&ev.key, Key::Command('f'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f"));
            if is_f && !m.shift && self.canvas.stepped_in.is_none() {
                self.canvas_open_find(tx);
                return true;
            }
            let is_c = matches!(&ev.key, Key::Command('c'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("c"));
            if is_c && !m.shift && self.canvas.stepped_in.is_none() && !self.canvas.selected.is_empty() {
                return self.canvas_copy_selected(tx);
            }
            let is_v = matches!(&ev.key, Key::Command('v'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("v"));
            if is_v && !m.shift && self.canvas.stepped_in.is_none() && self.canvas.clipboard.is_some() {
                return self.canvas_paste_cards(tx);
            }
            let is_d = matches!(&ev.key, Key::Command('d'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("d"));
            if is_d && !m.shift && self.canvas.stepped_in.is_none() && !self.canvas.selected.is_empty() {
                return self.canvas_duplicate_selected(tx);
            }
            if self.canvas.stepped_in.is_none() && self.canvas.peek.is_none() && !self.canvas.selected.is_empty() {
                let layer_op = match &ev.key {
                    Key::Text(t) if t == "[" => Some(if m.shift { CanvasLayerOp::ToBack } else { CanvasLayerOp::Backward }),
                    Key::Text(t) if t == "{" => Some(CanvasLayerOp::ToBack),
                    Key::Text(t) if t == "]" => Some(if m.shift { CanvasLayerOp::ToFront } else { CanvasLayerOp::Forward }),
                    Key::Text(t) if t == "}" => Some(CanvasLayerOp::ToFront),
                    _ => None,
                };
                if let Some(op) = layer_op {
                    self.canvas_layer_selected(op, tx);
                    return true;
                }
            }
            let is_p = matches!(&ev.key, Key::Command('p'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("p"));
            if is_p && m.shift && self.canvas.stepped_in.is_none() && self.canvas.peek.is_none() {
                if self.canvas.play.is_some() {
                    self.canvas_play_stop(tx);
                } else {
                    self.canvas_play_start(tx);
                }
                return true;
            }
            let is_z = matches!(&ev.key, Key::Command('z'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("z"));
            let is_y = matches!(&ev.key, Key::Command('y'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("y"));
            if is_z {
                return if m.shift { self.canvas_redo(tx) } else { self.canvas_undo(tx) };
            }
            if is_y && !m.shift {
                return self.canvas_redo(tx);
            }
            let is_g = matches!(&ev.key, Key::Command('g'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("g"));
            if is_g && self.canvas.stepped_in.is_none() && self.canvas.peek.is_none() {
                if m.shift {
                    self.canvas_ungroup_selected(tx);
                } else {
                    self.canvas_group_selected(tx);
                }
                return true;
            }
            let is_a = matches!(&ev.key, Key::Command('a'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("a"));
            if is_a && !m.shift && self.canvas.stepped_in.is_none() && self.canvas.peek.is_none() {
                if let Some(doc) = &self.canvas.doc {
                    let mut all = Vec::new();
                    for n in &doc.nodes {
                        if n.kind == "group" || !in_group_scope(doc, &n.id, &self.canvas.group_scope) {
                            continue;
                        }
                        let eff = enclosing_group_outside_scope(doc, &n.id, &self.canvas.group_scope)
                            .unwrap_or_else(|| n.id.clone());
                        if !all.contains(&eff) {
                            all.push(eff);
                        }
                    }
                    self.canvas.selected = all;
                }
                return true;
            }
            if matches!(&ev.key, Key::Enter) {
                if !m.shift
                    && self.canvas.selected.len() == 1
                    && let Some(id) = self.canvas.selected.first().cloned()
                    && self.canvas.doc.as_ref().is_some_and(|d| {
                        d.nodes
                            .iter()
                            .any(|n| n.id == id && n.kind == "shape" && n.prop_str("shape") == Some("line"))
                    })
                {
                    self.canvas_start_line_edit(&id, tx);
                    return true;
                }
                if m.shift {
                    self.canvas_open_in_tab(tx);
                } else {
                    self.canvas_toggle_beside(tx);
                }
                return true;
            }
            if self.canvas.stepped_in.is_none() && self.canvas.peek.is_none() {
                let is_plus = matches!(&ev.key, Key::Command('=' | '+'))
                    || matches!(&ev.key, Key::Text(t) if t == "=" || t == "+");
                let is_minus = matches!(&ev.key, Key::Command('-'))
                    || matches!(&ev.key, Key::Text(t) if t == "-");
                let is_zero = matches!(&ev.key, Key::Command('0'))
                    || matches!(&ev.key, Key::Text(t) if t == "0");
                if is_plus {
                    self.canvas_zoom_step(1.2, tx);
                    return true;
                }
                if is_minus {
                    self.canvas_zoom_step(1.0 / 1.2, tx);
                    return true;
                }
                if is_zero {
                    self.canvas_zoom_reset(tx);
                    return true;
                }
            }
        }

        // While stepped into a note card or Peek is open, never hijack single-letter typing keys.
        if self.canvas.stepped_in.is_some() || self.canvas.peek.is_some() {
            return false;
        }

        // Regular arrows: navigate between canvas objects.
        if !ctrl && !m.shift && !m.alt && !m.logo {
            match ev.key {
                Key::Left => { self.canvas_select_nearest(-1.0, 0.0, false, tx); return true; }
                Key::Right => { self.canvas_select_nearest(1.0, 0.0, false, tx); return true; }
                Key::Up => { self.canvas_select_nearest(0.0, -1.0, false, tx); return true; }
                Key::Down => { self.canvas_select_nearest(0.0, 1.0, false, tx); return true; }
                _ => {}
            }
        }

        // Shift+Arrows: extend selection across canvas objects (in order for Group / Make path).
        if m.shift && !ctrl && !m.alt && !m.logo {
            match ev.key {
                Key::Left => { self.canvas_select_nearest(-1.0, 0.0, true, tx); return true; }
                Key::Right => { self.canvas_select_nearest(1.0, 0.0, true, tx); return true; }
                Key::Up => { self.canvas_select_nearest(0.0, -1.0, true, tx); return true; }
                Key::Down => { self.canvas_select_nearest(0.0, 1.0, true, tx); return true; }
                _ => {}
            }
        }

        // Alt+Arrows: move/nudge selected objects by 24 pt.
        if m.alt && !ctrl && !m.shift && !m.logo && !self.canvas.selected.is_empty() {
            let step = 24.0;
            match ev.key {
                Key::Left => { self.canvas_nudge(-step, 0.0); return true; }
                Key::Right => { self.canvas_nudge(step, 0.0); return true; }
                Key::Up => { self.canvas_nudge(0.0, -step); return true; }
                Key::Down => { self.canvas_nudge(0.0, step); return true; }
                _ => {}
            }
        }

        if (m == Mods::default() || (m.shift && !ctrl && !m.alt && !m.logo && matches!(ev.key, Key::Tab)))
            && matches!(ev.key, Key::Tab) {
                self.canvas_tab_next(m.shift);
                if self.canvas.autofit {
                    self.canvas_fit_selection_centered(tx);
                }
                return true;
            }
        // Plain `b` / `B` toggles the sidebar on canvas, matching Reader/Map/Board.
        if !ctrl && !m.alt && !m.logo && matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("b")) {
            self.toggle_left(tx);
            return true;
        }
        // `?`: open Canvas keyboard help sheet (`S9`).
        if !ctrl && !m.alt && !m.logo && matches!(&ev.key, Key::Text(t) if t == "?") {
            self.toggle_help(tx);
            return true;
        }
        // Alt+V (Excalidraw's Draw-to-Shape shortcut) or Shift+X activates AutoShape.
        if (m.alt && !ctrl && !m.shift && !m.logo && matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("v")))
            || (m.shift && !ctrl && !m.alt && !m.logo && matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("x")))
        {
            self.canvas_commit_line_edit();
            self.canvas.line_draft = None;
            self.canvas.tool = CanvasTool::AutoShape;
            self.canvas.connect_from = None;
            return true;
        }
        // Shift+L: open Lift block or section picker for the selected note card (Stage 6).
        if m.shift && !ctrl && !m.alt && !m.logo
            && matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("l"))
            && let Some(id) = self.canvas.selected.last().cloned() {
                self.canvas_open_lift_picker(&id, tx);
                return true;
            }
        if m == Mods::default() {
            match &ev.key {
                Key::Enter => {
                    if self.canvas.line_draft.is_some() {
                        self.canvas_commit_line_draft(false, tx);
                        return true;
                    }
                    if let Some(eid) = self.canvas.selected_edge.clone() {
                        self.canvas_start_edge_edit(&eid, tx);
                        return true;
                    }
                    if !self.canvas.selected.is_empty() {
                        self.canvas_step_in(tx);
                        return true;
                    }
                }
                Key::Delete | Key::Backspace => {
                    if self.canvas.editing_line.is_some() {
                        self.canvas_line_delete_active_point(tx);
                        return true;
                    }
                    if let Some(eid) = self.canvas.selected_edge.clone() {
                        self.canvas_delete_edge(&eid, tx);
                        return true;
                    }
                    if !self.canvas.selected.is_empty() {
                        self.canvas_delete_selected(tx);
                        return true;
                    }
                }
                Key::Text(t) => match t.to_ascii_lowercase().as_str() {
                    " " => {
                        self.canvas.space_held = true;
                        if self.canvas.peek.is_some() || !self.canvas.selected.is_empty() {
                            let was_open = self.canvas.peek.is_some();
                            self.canvas_toggle_peek(tx);
                            self.canvas.space_opened_peek = !was_open && self.canvas.peek.is_some();
                        } else {
                            self.canvas.space_opened_peek = false;
                        }
                        return true;
                    }
                    "v" => { self.canvas.tool = CanvasTool::Select; self.canvas.connect_from = None; return true; }
                    "h" => { self.canvas.tool = CanvasTool::Hand; self.canvas.connect_from = None; return true; }
                    "c" => {
                        self.canvas.tool = CanvasTool::Connect;
                        self.canvas.connect_from = self.canvas.selected.last().cloned();
                        return true;
                    }
                    "n" => { self.canvas_new_note(tx); return true; }
                    "t" => {
                        let c = self.canvas_free_spot(self.canvas_view_center_world(), 260.0, 140.0);
                        self.canvas_new_text_card(c, "", true, tx);
                        return true;
                    }
                    "s" => {
                        let c = self.canvas_free_spot(self.canvas_view_center_world(), 210.0, 156.0);
                        self.canvas_new_sticky(c, "sand", true, tx);
                        return true;
                    }
                    "r" => {
                        self.canvas.tool = CanvasTool::Shape("rect");
                        self.canvas.connect_from = None;
                        return true;
                    }
                    "o" => {
                        self.canvas.tool = CanvasTool::Shape("ellipse");
                        self.canvas.connect_from = None;
                        return true;
                    }
                    "d" => {
                        self.canvas.tool = CanvasTool::Shape("diamond");
                        self.canvas.connect_from = None;
                        return true;
                    }
                    "p" => {
                        self.canvas.tool = CanvasTool::Pen;
                        self.canvas.connect_from = None;
                        return true;
                    }
                    "i" => {
                        if ev.mods.shift {
                            self.canvas_open_insert_image(tx);
                        } else {
                            self.canvas_open_insert(tx);
                        }
                        return true;
                    }
                    "f" => { self.canvas_fit_glide(true, tx); return true; }
                    "l" => {
                        let is_file = self.canvas.selected.last().is_some_and(|id| {
                            self.canvas.doc.as_ref().is_some_and(|d| {
                                d.nodes.iter().any(|n| &n.id == id && n.kind == "file")
                            })
                        });
                        if is_file && let Some(id) = self.canvas.selected.last().cloned() {
                            self.canvas_open_layout_picker(&id, tx);
                            return true;
                        }
                        self.canvas_commit_line_edit();
                        self.canvas.line_draft = None;
                        self.canvas.tool = CanvasTool::Line;
                        self.canvas.connect_from = None;
                        return true;
                    }
                    "6" => {
                        self.canvas_commit_line_edit();
                        self.canvas.line_draft = None;
                        self.canvas.tool = CanvasTool::Line;
                        self.canvas.connect_from = None;
                        return true;
                    }
                    "1" | "2" | "3" | "4" | "5" => {
                        if let Some(id) = self.canvas.selected.last().cloned() {
                            let mode = match t.as_str() {
                                "1" => Mode::Source,
                                "2" => Mode::Edit,
                                "3" => Mode::Preview,
                                "4" => Mode::Map,
                                _ => Mode::Board,
                            };
                            self.canvas_set_card_view(&id, mode, None, tx);
                            return true;
                        }
                    }
                    "-" => {
                        if self.canvas_adjust_heading_depth(-1, tx) {
                            return true;
                        }
                    }
                    "+" | "=" => {
                        if self.canvas_adjust_heading_depth(1, tx) {
                            return true;
                        }
                    }
                    "z" | "." => {
                        self.toggle_focus(tx);
                        return true;
                    }
                    "," => {
                        self.toggle_settings(tx);
                        return true;
                    }
                    "/" => {
                        self.canvas_open_find(tx);
                        return true;
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        false
    }

    pub fn canvas_open_card_menu(&mut self, id: &str, at: (f32, f32), tx: &mut Tx) {
        let effective = self
            .canvas
            .doc
            .as_ref()
            .and_then(|d| enclosing_group_outside_scope(d, id, &self.canvas.group_scope))
            .unwrap_or_else(|| id.to_string());
        if !self.canvas.is_selected(&effective) {
            self.canvas.selected = vec![effective.clone()];
        }
        self.open_menu(MenuOf::CanvasCard(effective), at, tx);
    }

    pub fn canvas_open_empty_menu(&mut self, at: (f32, f32), tx: &mut Tx) {
        let w = self.canvas_win_to_world([at.0, at.1]);
        if let Some(eid) = self.canvas_hit_edge_at_world(w) {
            self.canvas_commit_text_edit();
            self.canvas_commit_edge_edit();
            self.canvas.selected.clear();
            self.canvas.selected_edge = Some(eid.clone());
            self.open_menu(MenuOf::CanvasEdge(eid), at, tx);
            return;
        }
        self.open_menu(MenuOf::CanvasEmpty(w), at, tx);
    }

    /// Moves a canvas file to `.trash` with full 6 s Undo support.
    pub fn delete_canvas(&mut self, path: &str) {
        if self.refuse_in_note_mode() || !self.canvases().contains_key(path) {
            return;
        }
        self.deleted = Some(self.record_delete_canvas(path));
        let Some(v) = &mut self.vault else { return };
        let root = v.path.clone();
        v.take_canvas(path);
        v.remove_times(path);
        self.writer.send(Op::Delete { root, rel: path.to_string() });
        self.recent.retain(|x| x != path);
        self.close_tab(path);
        if self.canvas.loaded_path.as_deref() == Some(path) {
            self.canvas.clear();
        }
        self.focus = false;
        self.refresh_trash();
        self.sync_after_save();
    }

    /// Ingests an outside or synced `.canvas` update without losing focus or overwriting disk.
    pub(crate) fn ingest_external_canvas(&mut self, rel: &str, text: String, ensure_folders: bool) {
        let Some(v) = &mut self.vault else { return };
        if v.canvases().get(rel).is_some_and(|cur| cur == &text) {
            return;
        }
        let is_new = !v.canvases().contains_key(rel);
        v.put_canvas(rel.to_string(), text);
        let now = crate::app::now_ns();
        if is_new {
            v.set_born(rel.to_string(), now);
        }
        v.set_modified(rel.to_string(), now);
        if ensure_folders {
            let mut d = md::dir(rel).to_string();
            while !d.is_empty() {
                if !v.folders.contains(&d) {
                    v.folders.push(d.clone());
                }
                d = md::dir(&d).to_string();
            }
            v.folders.sort();
        }
        if self.active_canvas() == Some(rel) {
            self.sync_active_canvas_parse();
        self.reconcile_tab_bar();
        self.canvas_prefit_if_unfitted();
        }
    }

    /// Updates file references inside every valid `.canvas` file when a note, attachment, or
    /// canvas is renamed or moved. Unparseable canvases are skipped and never overwritten.
    pub(crate) fn update_canvas_refs_on_rename(&mut self, old_path: &str, new_path: &str) {
        if old_path == new_path {
            return;
        }
        let snapshot: Vec<(String, String)> = self.canvases().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let locked_paths: HashSet<String> = self
            .files()
            .iter()
            .filter(|(p, t)| crate::lock::is_locked(t) || self.unlocked.contains_key(*p))
            .map(|(p, _)| p.clone())
            .collect();
        let mut updates = Vec::new();
        for (cpath, raw) in snapshot {
            let Ok(mut doc) = canvas::parse(&raw) else { continue };
            if doc.rewrite_file_refs(old_path, new_path) {
                doc.strip_locked_note_text(|p| locked_paths.contains(p));
                updates.push((cpath, canvas::serialize(&doc)));
            }
        }
        if updates.is_empty() {
            return;
        }
        let Some(v) = &mut self.vault else { return };
        let root = v.path.clone();
        for (cpath, next) in updates {
            v.put_canvas(cpath.clone(), next.clone());
            v.set_modified(cpath.clone(), crate::app::now_ns());
            self.writer.send(Op::Write {
                root: root.clone(),
                rel: cpath,
                text: next,
                expect_rev: None,
            });
        }
        self.sync_active_canvas_parse();
        self.reconcile_tab_bar();
        self.canvas_prefit_if_unfitted();
    }

    /// Updates folder/file references inside every valid `.canvas` file when a folder is renamed.
    pub(crate) fn update_canvas_refs_on_folder_rename(&mut self, old_folder: &str, new_folder: &str) {
        if old_folder == new_folder || old_folder.is_empty() {
            return;
        }
        let snapshot: Vec<(String, String)> = self.canvases().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let locked_paths: HashSet<String> = self
            .files()
            .iter()
            .filter(|(p, t)| crate::lock::is_locked(t) || self.unlocked.contains_key(*p))
            .map(|(p, _)| p.clone())
            .collect();
        let mut updates = Vec::new();
        for (cpath, raw) in snapshot {
            let Ok(mut doc) = canvas::parse(&raw) else { continue };
            if doc.rewrite_folder_refs(old_folder, new_folder) {
                doc.strip_locked_note_text(|p| locked_paths.contains(p));
                updates.push((cpath, canvas::serialize(&doc)));
            }
        }
        if updates.is_empty() {
            return;
        }
        let Some(v) = &mut self.vault else { return };
        let root = v.path.clone();
        for (cpath, next) in updates {
            v.put_canvas(cpath.clone(), next.clone());
            v.set_modified(cpath.clone(), crate::app::now_ns());
            self.writer.send(Op::Write {
                root: root.clone(),
                rel: cpath,
                text: next,
                expect_rev: None,
            });
        }
        self.sync_active_canvas_parse();
        self.reconcile_tab_bar();
        self.canvas_prefit_if_unfitted();
    }

    // -------------------------------------------------------------------------
    // Stage 6: Lifting blocks & sections (fingerprint-based, never edits note)
    // -------------------------------------------------------------------------

    /// True when `rel` is an encrypted note that is currently locked (plaintext unavailable).
    pub fn is_note_locked_file(&self, rel: &str) -> bool {
        if self.unlocked.contains_key(rel) {
            return false;
        }
        self.files().get(rel).is_some_and(|raw| crate::lock::is_locked(raw))
    }

    /// Writes updated Markdown text to `rel` through Tarn's standard vault/save/sync pipeline.
    pub(crate) fn canvas_write_note_text(&mut self, rel: &str, next: String) {
        if self.is_note_locked_file(rel) || !self.files().contains_key(rel) {
            return;
        }
        let scope = crate::note_view::ViewScope::Mounted {
            id: crate::note_view::ViewId::Card(format!("__lift_write:{rel}")),
            note: rel.to_string(),
            mode: Mode::Source,
            layout: None,
            size: [360.0, 400.0],
            zoom: 1.0,
            size_override: None,
        };
        self.canvas.suppress_auto_undo += 1;
        self.in_view(&scope, |s| {
            let len = next.len();
            let ed = s.cur_edit();
            ed.text = next;
            ed.set_selection(len, len);
            s.after_edit();
            s.flush_dirty_notes(true);
        });
        self.canvas.suppress_auto_undo -= 1;
    }

    /// Opens the block/section lift picker menu beside note card `src_card_id` (`Shift+L`).
    pub fn canvas_open_lift_picker(&mut self, src_card_id: &str, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some((rel, anchor)) = self.canvas.doc.as_ref().and_then(|doc| {
            let n = doc.nodes.iter().find(|n| n.id == src_card_id && n.kind == "file" && n.blocks().is_none())?;
            let rel = n.file.clone()?;
            if !is_note_path(&rel) {
                return None;
            }
            let win = self.canvas_world_to_win([(n.x + n.width) as f32 + 12.0, n.y as f32 + 24.0]);
            Some((rel, win))
        }) else {
            return;
        };
        if self.is_note_locked_file(&rel) {
            self.toast("Cannot lift from a locked note", tx);
            return;
        }
        self.open_menu(MenuOf::CanvasLiftPicker(src_card_id.to_string()), (anchor[0], anchor[1]), tx);
    }

    /// Lifts `bref` from note card `src_card_id` onto the canvas as a linked `type: "file"` card
    /// with `props.blocks = [bref]`, without modifying the `.md` note at all (`SPEC.md` decision 4).
    pub fn canvas_lift_block(&mut self, src_card_id: &str, bref: canvas::BlockRef, tx: &mut Tx) -> Option<String> {
        self.canvas_lift_blocks(src_card_id, vec![bref], tx)
    }

    /// Lifts one or more blocks (`S2`) from note card `src_card_id` onto the canvas in a single
    /// linked card placed at a non-overlapping free spot beside the source card.
    /// Opens a link (`[[Target]]` or external URL) from inside `src_card_id` directly onto the
    /// active canvas beside `src_card_id`, reusing any existing card for that target and adding a
    /// drawn edge connecting `src_card_id -> target_id` in one undo step.
    pub fn canvas_open_link_on_canvas(
        &mut self,
        src_card_id: &str,
        target: CanvasLinkTarget,
        tx: &mut Tx,
    ) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let src = before.nodes.iter().find(|n| n.id == src_card_id)?.clone();
        let src_dir = src.file.as_deref().map(md::dir).unwrap_or("").to_string();

        let (target_id, new_node, dest_rect): (String, Option<CanvasNode>, [f64; 4]) = match target {
            CanvasLinkTarget::Wiki(raw) => {
                let (t, _) = md::wiki_parts(&raw);
                let resolved = self
                    .names
                    .resolve(&t)
                    .map(str::to_string)
                    .or_else(|| md::resolve(&src_dir, &t).filter(|p| self.files().contains_key(p)));
                let rel = match resolved {
                    Some(p) => p,
                    None => {
                        let base = t.trim().trim_end_matches(".md");
                        if base.is_empty() {
                            return None;
                        }
                        self.create_note_in_vault_silent(base)?
                    }
                };
                if let Some(existing) = before
                    .nodes
                    .iter()
                    .find(|n| n.kind == "file" && n.blocks().is_none() && n.file.as_deref() == Some(rel.as_str()))
                {
                    (
                        existing.id.clone(),
                        None,
                        [existing.x, existing.y, existing.width, existing.height],
                    )
                } else {
                    let (mode, layout) = node_view_and_layout(&src);
                    let [wf, hf] = default_card_size(mode);
                    let (w, h) = (wf as f64, hf as f64);
                    let want = [
                        (src.x + src.width + 56.0 + w * 0.5) as f32,
                        (src.y + h * 0.5) as f32,
                    ];
                    let free = self.canvas_free_spot(want, w, h);
                    let x = (free[0] as f64 - w * 0.5).round();
                    let y = (free[1] as f64 - h * 0.5).round();
                    let nid = next_node_id(&before, "n");
                    let node = CanvasNode::file(
                        nid.clone(),
                        rel,
                        [x, y, w, h],
                        mode.id(),
                        layout.map(|l| l.id()),
                    );
                    (nid, Some(node), [x, y, w, h])
                }
            }
            CanvasLinkTarget::Url(url) => {
                if let Some(existing) = before
                    .nodes
                    .iter()
                    .find(|n| n.kind == "link" && n.prop_str("url") == Some(url.as_str()))
                {
                    (
                        existing.id.clone(),
                        None,
                        [existing.x, existing.y, existing.width, existing.height],
                    )
                } else {
                    let (w, h) = (260.0, 96.0);
                    let want = [
                        (src.x + src.width + 56.0 + w * 0.5) as f32,
                        (src.y + h * 0.5) as f32,
                    ];
                    let free = self.canvas_free_spot(want, w, h);
                    let x = (free[0] as f64 - w * 0.5).round();
                    let y = (free[1] as f64 - h * 0.5).round();
                    let nid = next_node_id(&before, "w");
                    let mut props = BTreeMap::new();
                    props.insert("url".into(), serde_json::Value::String(url.clone()));
                    props.insert("title".into(), serde_json::Value::String(url));
                    let node = CanvasNode {
                        id: nid.clone(),
                        kind: "link".into(),
                        file: None,
                        x,
                        y,
                        width: w,
                        height: h,
                        props,
                        extra: BTreeMap::new(),
                    };
                    (nid, Some(node), [x, y, w, h])
                }
            }
        };

        let needs_edge = target_id != src_card_id
            && !before
                .edges
                .iter()
                .any(|e| (e.from == src_card_id && e.to == target_id) || (e.from == target_id && e.to == src_card_id));
        if new_node.is_some() || needs_edge {
            self.push_canvas_undo(before);
            if let Some(doc) = &mut self.canvas.doc {
                if let Some(node) = new_node {
                    doc.nodes.push(node);
                }
                if needs_edge {
                    let eid = next_edge_id(doc);
                    doc.edges.push(CanvasEdge::new(eid, src_card_id, &target_id, "", false));
                }
            }
            self.save_active_canvas();
        }
        self.canvas.stepped_in = None;
        self.canvas.selected = vec![target_id.clone()];
        self.canvas_glide_rect_into_view(dest_rect, tx);
        Some(target_id)
    }

    fn canvas_glide_rect_into_view(&mut self, rect: [f64; 4], tx: &mut Tx) {
        let [x, y, w, h] = rect;
        let vis = self.canvas_visible_world();
        let cam_now = self.canvas_camera();
        let pad = 24.0 / cam_now.zoom.max(0.2);
        let nx0 = x as f32;
        let ny0 = y as f32;
        let nx1 = (x + w) as f32;
        let ny1 = (y + h) as f32;
        let mut shift_x = 0.0f32;
        if nx1 > vis[0] + vis[2] - pad {
            shift_x = (vis[0] + vis[2] - pad) - nx1;
        } else if nx0 < vis[0] + pad {
            shift_x = (vis[0] + pad) - nx0;
        }
        let mut shift_y = 0.0f32;
        if ny1 > vis[1] + vis[3] - pad {
            shift_y = (vis[1] + vis[3] - pad) - ny1;
        } else if ny0 < vis[1] + pad {
            shift_y = (vis[1] + pad) - ny0;
        }
        if shift_x.abs() > 0.5 || shift_y.abs() > 0.5 {
            let mut cam = cam_now;
            cam.pan[0] += shift_x * cam.zoom;
            cam.pan[1] += shift_y * cam.zoom;
            cam.fitted = true;
            self.canvas_glide_to(cam, Some(tx));
        }
    }

    pub fn canvas_lift_blocks(
        &mut self,
        src_card_id: &str,
        brefs: Vec<canvas::BlockRef>,
        tx: &mut Tx,
    ) -> Option<String> {
        self.canvas_lift_blocks_at(src_card_id, brefs, None, None, None, tx)
    }

    /// Lifts `brefs` from `src_card_id` onto the canvas at optional world point `at`. When
    /// `view_override` is `Some("map")`, creates a live branch-only Map card instead of a prose
    /// excerpt card.
    pub fn canvas_lift_blocks_at(
        &mut self,
        src_card_id: &str,
        brefs: Vec<canvas::BlockRef>,
        at: Option<[f32; 2]>,
        view_override: Option<&str>,
        layout_override: Option<&str>,
        tx: &mut Tx,
    ) -> Option<String> {
        if self.canvas.parse_error.is_some() || brefs.is_empty() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let src = before.nodes.iter().find(|n| n.id == src_card_id && n.kind == "file")?;
        let rel = src.file.clone()?;
        if !is_note_path(&rel) {
            return None;
        }
        if self.is_note_locked_file(&rel) {
            self.toast("Cannot lift from a locked note", tx);
            return None;
        }
        let is_map_branch = view_override == Some("map");
        let existing_lifted = before
            .nodes
            .iter()
            .filter(|n| n.file.as_deref() == Some(rel.as_str()) && n.blocks().is_some())
            .count();
        let (w, h) = if is_map_branch {
            (420.0, 280.0)
        } else if brefs.len() > 1 || brefs.first().is_some_and(|b| b.kind == "heading") {
            (268.0, 180.0)
        } else {
            (268.0, 112.0)
        };
        let (x, y) = if let Some(pt) = at {
            ((pt[0] as f64 - w * 0.5).round(), (pt[1] as f64 - h * 0.5).round())
        } else {
            let want_center = [
                (src.x + src.width + 44.0 + w * 0.5) as f32,
                (src.y + (existing_lifted as f64) * 124.0 + h * 0.5) as f32,
            ];
            let free_center = self.canvas_free_spot(want_center, w, h);
            ((free_center[0] as f64 - w * 0.5).round(), (free_center[1] as f64 - h * 0.5).round())
        };
        let id = next_node_id(&before, "x");
        let mut props = BTreeMap::new();
        props.insert("blocks".into(), serde_json::to_value(brefs).ok()?);
        if let Some(v) = view_override {
            props.insert("view".into(), serde_json::Value::String(v.into()));
        }
        if let Some(l) = layout_override {
            props.insert("layout".into(), serde_json::Value::String(l.into()));
        }
        let node = CanvasNode {
            id: id.clone(),
            kind: "file".into(),
            file: Some(rel),
            x,
            y,
            width: w,
            height: h,
            props,
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.stepped_in = None;
        self.canvas.selected = vec![id.clone()];
        self.save_active_canvas();
        self.canvas_glide_rect_into_view([x, y, w, h], tx);
        self.keys_to_note(tx);
        Some(id)
    }

    /// Lifts one or more source lines (e.g. Board cards dragged or pulled onto the canvas) as a
    /// single live lifted note block card.
    pub fn canvas_lift_lines_at(
        &mut self,
        src_card_id: &str,
        lines: &[usize],
        at: Option<[f32; 2]>,
        tx: &mut Tx,
    ) -> Option<String> {
        let rel = self
            .canvas
            .doc
            .as_ref()
            .and_then(|d| d.nodes.iter().find(|n| n.id == src_card_id))
            .and_then(|n| n.file.clone())?;
        let blocks = self.canvas_indexed_blocks(&rel);
        let mut brefs: Vec<canvas::BlockRef> = Vec::new();
        for &line in lines {
            let ib = blocks
                .iter()
                .find(|b| b.lines.start <= line && line < b.lines.end)
                .or_else(|| blocks.iter().find(|b| b.section_lines.start <= line && line < b.section_lines.end));
            if let Some(ib) = ib
                && !brefs.contains(&ib.block_ref)
            {
                brefs.push(ib.block_ref.clone());
            }
        }
        self.canvas_lift_blocks_at(src_card_id, brefs, at, None, None, tx)
    }

    /// Pulls a Mind Map branch at `line` out of `src_card_id` onto the canvas as a live
    /// branch-only Map card.
    pub fn canvas_lift_map_branch(
        &mut self,
        src_card_id: &str,
        line: usize,
        at: Option<[f32; 2]>,
        tx: &mut Tx,
    ) -> Option<String> {
        let (rel, layout_str) = self.canvas.doc.as_ref().and_then(|d| {
            let n = d.nodes.iter().find(|n| n.id == src_card_id)?;
            Some((n.file.clone()?, n.prop_str("layout").map(str::to_string)))
        })?;
        let blocks = self.canvas_indexed_blocks(&rel);
        let ib = blocks
            .iter()
            .find(|b| b.lines.start <= line && line < b.lines.end)
            .or_else(|| blocks.iter().find(|b| b.section_lines.start <= line && line < b.section_lines.end))?;
        self.canvas_lift_blocks_at(
            src_card_id,
            vec![ib.block_ref.clone()],
            at,
            Some("map"),
            layout_str.as_deref(),
            tx,
        )
    }

    /// Resolves the `map::NodeId` of a pulled-out live Map branch card (`props.view == "map"` with
    /// `props.blocks: [bref]`).
    pub fn canvas_lifted_map_branch_node_id(&self, node: &CanvasNode) -> Option<crate::map::NodeId> {
        if node.prop_str("view") != Some("map") {
            return None;
        }
        let rel = node.file.as_deref()?;
        let brefs = node.blocks()?;
        let first = brefs.first()?;
        let canvas::ResolvedBlock::Exact(ib) = self.canvas_resolve_block_cached(rel, first) else {
            return None;
        };
        let doc = self.doc_for(rel);
        let tree = crate::map::build(&doc, self.note_text_for(rel), rel);
        tree.nodes
            .iter()
            .find(|n| n.own.start == ib.lines.start)
            .filter(|n| n.kind != crate::map::NodeKind::Root)
            .map(|n| n.id)
    }

    /// Returns the line range for a lifted block: full section for a single lifted heading, or
    /// strictly the block's own lines when part of a multi-block selection lift.
    pub(crate) fn canvas_lifted_block_range(ib: &canvas::IndexedBlock, multi: bool) -> std::ops::Range<usize> {
        if multi { ib.lines.clone() } else { ib.section_lines.clone() }
    }

    /// Converts a non-empty byte range `(lo, hi)` in `text` to a 0-based line range `[start, end)`.
    fn byte_span_to_line_range(text: &str, lo: usize, hi: usize) -> Option<std::ops::Range<usize>> {
        if lo >= hi || text.is_empty() {
            return None;
        }
        let hi_clamped = hi.min(text.len());
        let lo_clamped = lo.min(hi_clamped);
        if lo_clamped >= hi_clamped {
            return None;
        }
        let start_line = text.as_bytes()[..lo_clamped].iter().filter(|&&b| b == b'\n').count();
        let end_byte = if hi_clamped > lo_clamped && text.as_bytes()[hi_clamped - 1] == b'\n' {
            hi_clamped - 1
        } else {
            hi_clamped
        };
        let end_line = text.as_bytes()[..end_byte].iter().filter(|&&b| b == b'\n').count();
        Some(start_line..end_line + 1)
    }

    /// Computes the 0-based note line range currently selected inside stepped-in card `src_card_id`
    /// across Preview (`tx.text_selection()`), Source (`ViewSlot::source_edit`), and Edit (`wysiwym`).
    pub(crate) fn canvas_card_selected_line_range(&self, src_card_id: &str, tx: Option<&Tx>) -> Option<std::ops::Range<usize>> {
        let doc = self.canvas.doc.as_ref()?;
        let node = doc.nodes.iter().find(|n| n.id == src_card_id && n.kind == "file")?;
        if node.blocks().is_some() {
            return None;
        }
        let rel = node.file.as_deref()?;
        if !is_note_path(rel) || self.is_note_locked_file(rel) {
            return None;
        }
        let (mode, _) = node_view_and_layout(node);
        let vid = ViewId::Card(src_card_id.to_string());
        match mode {
            Mode::Preview => {
                let tx = tx?;
                let parsed = self.doc_for(rel);
                let (first, last) = self.selected_block_span_in(&parsed, Some(&vid), tx)?;
                Some(parsed.blocks[first].lines.start..parsed.blocks[last].lines.end)
            }
            Mode::Source => {
                let slot = self.view_slots.get(&vid)?;
                let (_, ed) = slot.source_edit.as_ref()?;
                let (lo, hi) = (ed.anchor.min(ed.focus), ed.anchor.max(ed.focus));
                Self::byte_span_to_line_range(&ed.text, lo, hi)
            }
            Mode::Edit => {
                let slot = self.view_slots.get(&vid)?;
                let ab = slot.wysiwym.active.as_ref()?;
                let (lo, hi) = (ab.edit.anchor.min(ab.edit.focus), ab.edit.anchor.max(ab.edit.focus));
                let rel_lines = Self::byte_span_to_line_range(&ab.edit.text, lo, hi)?;
                Some((ab.lines.start + rel_lines.start)..(ab.lines.start + rel_lines.end))
            }
            _ => None,
        }
    }

    /// True when stepped-in card `src_card_id` currently has a liftable text selection.
    pub fn canvas_has_card_selection(&self, src_card_id: &str) -> bool {
        let Some(doc) = self.canvas.doc.as_ref() else { return false };
        let Some(node) = doc.nodes.iter().find(|n| n.id == src_card_id && n.kind == "file") else {
            return false;
        };
        if node.blocks().is_some() {
            return false;
        }
        let Some(rel) = node.file.as_deref() else { return false };
        if !is_note_path(rel) || self.is_note_locked_file(rel) {
            return false;
        }
        let (mode, _) = node_view_and_layout(node);
        let vid = ViewId::Card(src_card_id.to_string());
        let Some(slot) = self.view_slots.get(&vid) else { return false };
        match mode {
            Mode::Preview => slot.reader.sel_bar.preview_ready && !slot.reader.sel_bar.preview_dismissed,
            Mode::Source => slot
                .source_edit
                .as_ref()
                .is_some_and(|(_, ed)| ed.anchor != ed.focus),
            Mode::Edit => slot
                .wysiwym
                .active
                .as_ref()
                .is_some_and(|ab| ab.edit.anchor != ab.edit.focus),
            _ => false,
        }
    }

    /// Collects every `BlockRef` overlapping the active selection inside `src_card_id` in note order.
    pub(crate) fn canvas_selected_blocks(&self, src_card_id: &str, tx: &Tx) -> Option<Vec<canvas::BlockRef>> {
        let rel = self
            .canvas
            .doc
            .as_ref()
            .and_then(|d| d.nodes.iter().find(|n| n.id == src_card_id))
            .and_then(|n| n.file.clone())?;
        let sel_lines = self.canvas_card_selected_line_range(src_card_id, Some(tx))?;
        let blocks = self.canvas_indexed_blocks(&rel);
        let refs: Vec<canvas::BlockRef> = blocks
            .iter()
            .filter(|b| b.lines.start < sel_lines.end && b.lines.end > sel_lines.start)
            .map(|b| b.block_ref.clone())
            .collect();
        (!refs.is_empty()).then_some(refs)
    }

    /// Lifts every block overlapping the active text selection inside `src_card_id` as one single
    /// lifted card on the canvas, clearing the text selection afterwards.
    pub fn canvas_lift_selection(&mut self, src_card_id: &str, tx: &mut Tx) -> Option<String> {
        let brefs = self.canvas_selected_blocks(src_card_id, tx)?;
        let created = self.canvas_lift_blocks(src_card_id, brefs, tx)?;
        tx.clear_text_selection();
        if let Some(slot) = self.view_slots.get_mut(&ViewId::Card(src_card_id.to_string())) {
            slot.reader.sel_bar.clear_preview();
        }
        Some(created)
    }

    /// `Shift+L` inside a stepped-in card: lifts all blocks containing the current selection as a
    /// single entity when text is selected, otherwise opens the lift picker menu.
    pub fn canvas_lift_selected_or_picker(&mut self, src_card_id: &str, tx: &mut Tx) {
        if self.canvas_lift_selection(src_card_id, tx).is_some() {
            return;
        }
        self.canvas_open_lift_picker(src_card_id, tx);
    }

    /// `p` inside a stepped-in canvas card (`Board`, `Map`, `Preview`): pulls the currently
    /// selected Board card(s), Map branch, or Preview selection onto the canvas (falling back to
    /// the lift picker when nothing specific is selected in Preview or on a Map virtual root).
    pub fn canvas_pull_active_from_card(&mut self, src_card_id: &str, tx: &mut Tx) -> bool {
        let Some(scope) = self.canvas_node_view_scope(src_card_id) else {
            return false;
        };
        let crate::note_view::ViewScope::Mounted { ref note, mode, .. } = scope else {
            return false;
        };
        if self.is_note_locked_file(note) {
            return false;
        }
        match mode {
            Mode::Preview => {
                self.canvas_lift_selected_or_picker(src_card_id, tx);
                true
            }
            Mode::Board => {
                let (busy, lines): (bool, Vec<usize>) = self.in_view(&scope, |s| {
                    if s.board.hold.active()
                        || s.board.new_column.is_some()
                        || s.board_composer_col().is_some()
                    {
                        return (true, Vec::new());
                    }
                    let (t, model) = s.board_model();
                    let sel_cards = s.board_selected_cards(&t, &model);
                    if !sel_cards.is_empty() {
                        return (false, sel_cards.into_iter().map(|ti| t.nodes[ti].own.start).collect());
                    }
                    let fallback = s
                        .board_selected()
                        .and_then(|id| t.find(id))
                        .map(|ti| vec![t.nodes[ti].own.start])
                        .unwrap_or_default();
                    (false, fallback)
                });
                if busy {
                    return false;
                }
                if !lines.is_empty() {
                    let _ = self.canvas_lift_lines_at(src_card_id, &lines, None, tx);
                } else {
                    self.canvas_open_lift_picker(src_card_id, tx);
                }
                true
            }
            Mode::Map => {
                let (busy, line): (bool, Option<usize>) = self.in_view(&scope, |s| {
                    if s.map.inline.is_some() {
                        return (true, None);
                    }
                    let t = s.map_tree();
                    let cur = s.map_selected();
                    let n = &t.nodes[cur];
                    if n.kind == crate::map::NodeKind::Root {
                        (false, None)
                    } else {
                        (false, Some(n.own.start))
                    }
                });
                if busy {
                    return false;
                }
                if let Some(line) = line {
                    let _ = self.canvas_lift_map_branch(src_card_id, line, None, tx);
                } else {
                    self.canvas_open_lift_picker(src_card_id, tx);
                }
                true
            }
            Mode::Source | Mode::Edit => false,
        }
    }

    /// Lifts the block covering 0-based `line` from note card `src_card_id` (or all blocks inside
    /// an active selection covering `line` as a single entity).
    pub fn canvas_lift_line(&mut self, src_card_id: &str, line: usize, tx: &mut Tx) -> Option<String> {
        let rel = self
            .canvas
            .doc
            .as_ref()
            .and_then(|d| d.nodes.iter().find(|n| n.id == src_card_id))
            .and_then(|n| n.file.clone())?;
        if let Some(sel_lines) = self.canvas_card_selected_line_range(src_card_id, Some(tx))
            && line >= sel_lines.start
            && line < sel_lines.end
            && let Some(created) = self.canvas_lift_selection(src_card_id, tx)
        {
            return Some(created);
        }
        let blocks = self.canvas_indexed_blocks(&rel);
        let ib = blocks
            .iter()
            .find(|b| b.lines.start <= line && line < b.lines.end)
            .or_else(|| blocks.iter().find(|b| b.section_lines.start <= line && line < b.section_lines.end))?;
        self.canvas_lift_block(src_card_id, ib.block_ref.clone(), tx)
    }

    /// Returns the confined line range `[start, end)` when `self.active_view` is currently editing
    /// a lifted card in WYSIWYM mode (`N3`).
    pub(crate) fn canvas_lifted_edit_range(&self) -> Option<std::ops::Range<usize>> {
        let sess = self.canvas.lifted_edit_session.as_ref()?;
        match &self.active_view {
            ViewId::Card(cid) if cid == &sess.card_id => Some(sess.range.clone()),
            _ => None,
        }
    }

    /// Adjusts the end of the active lifted-card edit range when lines are added/removed inside it (`N3`).
    pub(crate) fn canvas_adjust_lifted_edit_range(&mut self, delta: isize) {
        let Some(sess) = self.canvas.lifted_edit_session.as_mut() else { return };
        if !matches!(&self.active_view, ViewId::Card(cid) if cid == &sess.card_id) {
            return;
        }
        let next_end = (sess.range.end as isize + delta).max(sess.range.start as isize + 1) as usize;
        sess.range.end = next_end;
    }

    /// `"Put back"`: removes a lifted card from the canvas (closing the gap in the source note).
    pub fn canvas_put_back(&mut self, lifted_id: &str, tx: &mut Tx) {
        self.canvas_commit_lifted_edit();
        self.canvas_remove_card(lifted_id, tx);
    }

    /// Starts editing a lifted block or section card using Tarn's real `Mode::Edit` (`wysiwym`)
    /// view scoped strictly to the lifted lines (`M8`, `N2`, `N3`).
    pub fn canvas_start_lifted_edit(&mut self, id: &str, tx: &mut Tx) {
        self.canvas_commit_lifted_edit();
        let Some(before_canvas) = self.canvas.doc.clone() else { return };
        let Some(node) = before_canvas.nodes.iter().find(|n| n.id == id) else {
            return;
        };
        let Some(rel) = node.file.clone() else { return };
        if self.is_note_locked_file(&rel) {
            self.toast("Unlock note to edit", tx);
            return;
        }
        let Some(brefs) = node.blocks() else { return };
        let Some(first) = brefs.first() else { return };
        let text = self.note_text_for(&rel).to_string();
        let canvas::ResolvedBlock::Exact(ib) = canvas::resolve_block_ref(&text, first) else {
            return;
        };
        let multi = brefs.len() > 1;
        // Compute full span across all lifted refs on this card (1 ref or multi-block selection).
        let first_range = Self::canvas_lifted_block_range(&ib, multi);
        let mut span_start = first_range.start;
        let mut span_end = first_range.end;
        for br in brefs.iter().skip(1) {
            if let canvas::ResolvedBlock::Exact(extra) = canvas::resolve_block_ref(&text, br) {
                let r = Self::canvas_lifted_block_range(&extra, multi);
                span_start = span_start.min(r.start);
                span_end = span_end.max(r.end);
            }
        }
        let lift_range = span_start..span_end.max(span_start + 1);
        let doc = self.doc_for(&rel);
        let activate_range = doc
            .blocks
            .iter()
            .rev()
            .find(|b| b.lines.start < lift_range.end && lift_range.start < b.lines.end)
            .map(|b| {
                let s = b.lines.start.max(lift_range.start);
                let e = b.lines.end.min(lift_range.end);
                if s < e { s..e } else { lift_range.clone() }
            })
            .unwrap_or_else(|| lift_range.clone());

        self.canvas.stepped_in = Some(id.to_string());
        self.canvas_auto_zoom_for_step_in(id, tx);
        self.canvas.lifted_edit_session = Some(LiftedEditSession {
            card_id: id.to_string(),
            before_canvas,
            rel: rel.clone(),
            before_note: text,
            range: lift_range,
            orig_kind: first.kind.clone(),
            multi,
        });
        if let Some(sc) = self.canvas_node_view_scope(id) {
            self.canvas.suppress_auto_undo += 1;
            self.in_view(&sc, |s| {
                s.wysiwym_activate_block(activate_range, crate::wysiwym::CaretPos::End, tx);
            });
            self.canvas.suppress_auto_undo -= 1;
        }
    }

    fn lifted_kind_compatible(orig: &str, cand: &str) -> bool {
        if orig == cand {
            return true;
        }
        // Toggling a plain list item `- ` <-> task `- [ ] ` stays the same lifted item.
        matches!((orig, cand), ("item", "task") | ("task", "item"))
    }

    /// Finds updated `BlockRef`(s) strictly inside `sess.range` matching `sess.orig_kind`, NEVER
    /// falling back to an enclosing parent heading outside the lifted block (`N2`).
    fn find_lifted_session_refs(sess: &LiftedEditSession, cur_note: &str) -> Option<Vec<canvas::BlockRef>> {
        let blocks = canvas::index_note_blocks(cur_note);
        if sess.multi {
            let all: Vec<canvas::BlockRef> = blocks
                .iter()
                .filter(|b| b.lines.start < sess.range.end && b.lines.end > sess.range.start)
                .map(|b| b.block_ref.clone())
                .collect();
            return (!all.is_empty()).then_some(all);
        }
        if sess.orig_kind == "heading" {
            let h = blocks
                .iter()
                .find(|b| b.lines.start == sess.range.start && b.block_ref.kind == "heading")
                .or_else(|| {
                    blocks.iter().find(|b| {
                        b.lines.start >= sess.range.start
                            && b.lines.start < sess.range.end
                            && b.block_ref.kind == "heading"
                    })
                })?;
            return Some(vec![h.block_ref.clone()]);
        }
        // For non-heading cards (item, task, para, quote, code, etc.): collect every compatible
        // non-heading block inside `sess.range` (never a heading!).
        let matched: Vec<canvas::BlockRef> = blocks
            .iter()
            .filter(|b| {
                b.lines.start >= sess.range.start
                    && b.lines.start < sess.range.end
                    && b.block_ref.kind != "heading"
                    && (Self::lifted_kind_compatible(&sess.orig_kind, &b.block_ref.kind)
                        || b.lines.start == sess.range.start)
            })
            .map(|b| b.block_ref.clone())
            .collect();
        if matched.is_empty() {
            None
        } else {
            Some(matched)
        }
    }

    /// Keeps a lifted card's `props.blocks` fingerprint synchronized live while editing in
    /// Tarn's WYSIWYM view without ever rebinding across block kinds (`N2`).
    pub(crate) fn canvas_sync_lifted_edit_fingerprint(&mut self, card_id: &str) {
        let Some(sess) = self.canvas.lifted_edit_session.clone() else {
            return;
        };
        if sess.card_id != card_id {
            return;
        }
        let cur = self.note_text_for(&sess.rel).to_string();
        let mut updated = false;
        if let Some(updated_refs) = Self::find_lifted_session_refs(&sess, &cur)
            && let Some(doc) = &mut self.canvas.doc
            && let Some(n) = doc.nodes.iter_mut().find(|n| n.id == card_id)
            && let Ok(val) = serde_json::to_value(updated_refs)
            && n.props.get("blocks") != Some(&val) {
                n.props.insert("blocks".into(), val);
                updated = true;
            }
        if updated {
            self.save_active_canvas();
        }
    }

    /// Commits an active lifted-card WYSIWYM edit session, saves the refreshed fingerprint to
    /// `.canvas` (never rebinding across block kinds, `N2`), and pushes ONE atomic `UndoStep` (`M6`).
    pub fn canvas_commit_lifted_edit(&mut self) {
        let Some(sess) = self.canvas.lifted_edit_session.take() else {
            return;
        };
        if self.canvas.stepped_in.as_deref() == Some(sess.card_id.as_str()) {
            self.canvas.stepped_in = None;
        }
        if let Some(sc) = self.canvas_node_view_scope(&sess.card_id) {
            self.canvas.suppress_auto_undo += 1;
            self.in_view(&sc, |s| {
                s.wysiwym_commit_active();
                s.wysiwym.active = None;
                s.flush_dirty_notes(true);
            });
            self.canvas.suppress_auto_undo -= 1;
        }
        let cur = self.note_text_for(&sess.rel).to_string();
        if cur == sess.before_note {
            return;
        }
        let updated_canvas = if let Some(updated_refs) = Self::find_lifted_session_refs(&sess, &cur)
            && let Some(doc) = &mut self.canvas.doc
            && let Some(n) = doc.nodes.iter_mut().find(|n| n.id == sess.card_id)
            && let Ok(val) = serde_json::to_value(updated_refs)
        {
            n.props.insert("blocks".into(), val);
            self.save_active_canvas();
            true
        } else {
            false
        };
        self.push_undo_step(UndoStep {
            canvas: if updated_canvas { Some(sess.before_canvas) } else { None },
            notes: vec![(sess.rel, sess.before_note)],
        });
    }

    /// Re-binds a `"This line changed"` lifted card to the candidate block explicitly picked by the user.
    pub fn canvas_repick_lifted_block(&mut self, lifted_id: &str, bref: canvas::BlockRef, _tx: &mut Tx) {
        let Some(before) = self.canvas.doc.clone() else { return };
        if let Some(doc) = &mut self.canvas.doc
            && let Some(n) = doc.nodes.iter_mut().find(|n| n.id == lifted_id)
            && let Ok(val) = serde_json::to_value(vec![bref])
        {
            n.props.insert("blocks".into(), val);
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    /// Moves a lifted block's (or multi-block's) real Markdown lines from its source note to
    /// `target_card_id`'s note.
    pub fn canvas_move_lifted_to_note(&mut self, lifted_id: &str, target_card_id: &str, tx: &mut Tx) {
        let Some((src_rel, dst_rel, brefs)) = self.canvas.doc.as_ref().and_then(|doc| {
            let ln = doc.nodes.iter().find(|n| n.id == lifted_id)?;
            let tn = doc.nodes.iter().find(|n| n.id == target_card_id)?;
            let src = ln.file.clone()?;
            let dst = tn.file.clone()?;
            let brefs = ln.blocks()?;
            (!brefs.is_empty()).then_some((src, dst, brefs))
        }) else {
            return;
        };
        if self.is_note_locked_file(&src_rel) || self.is_note_locked_file(&dst_rel) {
            self.toast("Cannot move text to or from a locked note", tx);
            return;
        }
        let src_text = self.note_text_for(&src_rel).to_string();
        let dst_text = self.note_text_for(&dst_rel).to_string();
        let multi = brefs.len() > 1;
        let mut ranges = Vec::new();
        for bref in &brefs {
            let canvas::ResolvedBlock::Exact(ib) = canvas::resolve_block_ref(&src_text, bref) else {
                self.toast("This line changed — pick it again before moving", tx);
                return;
            };
            ranges.push(Self::canvas_lifted_block_range(&ib, multi));
        }
        let start = ranges.iter().map(|r| r.start).min().unwrap_or(0);
        let end = ranges.iter().map(|r| r.end).max().unwrap_or(start);
        let (new_src, new_dst, _) = canvas::move_note_lines(&src_text, start..end, &dst_text);
        let before_canvas = self.canvas.doc.clone();
        self.canvas_write_note_text(&src_rel, new_src);
        self.canvas_write_note_text(&dst_rel, new_dst);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.retain(|n| n.id != lifted_id);
            doc.edges.retain(|e| e.from != lifted_id && e.to != lifted_id);
        }
        self.canvas.selected.retain(|s| s != lifted_id);
        if self.canvas.stepped_in.as_deref() == Some(lifted_id) {
            self.canvas.stepped_in = None;
        }
        self.save_active_canvas();
        self.push_undo_step(UndoStep {
            canvas: before_canvas,
            notes: vec![(src_rel, src_text), (dst_rel.clone(), dst_text)],
        });
        self.toast(&format!("Moved text to {}", crate::md::base(&dst_rel)), tx);
    }

    // -------------------------------------------------------------------------
    // Stage 7: Drawing (stickies, shapes, freehand pen ink, scenes, web links)
    // -------------------------------------------------------------------------

    /// Creates a sticky note (`type: "text"` with `props.sticky: true` and `props.color`).
    pub fn canvas_new_sticky(&mut self, world_pt: [f32; 2], color: &str, edit_now: bool, tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let id = next_node_id(&before, "s");
        let mut props = BTreeMap::new();
        props.insert("sticky".into(), serde_json::Value::Bool(true));
        props.insert("color".into(), serde_json::Value::String(color.into()));
        props.insert("text".into(), serde_json::Value::String(String::new()));
        let w = 210.0;
        let h = 156.0;
        let node = CanvasNode {
            id: id.clone(),
            kind: "text".into(),
            file: None,
            x: (world_pt[0] as f64 - w * 0.5).round(),
            y: (world_pt[1] as f64 - h * 0.5).round(),
            width: w,
            height: h,
            props,
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.canvas.tool = CanvasTool::Select;
        self.save_active_canvas();
        if edit_now {
            self.canvas_start_text_edit(&id, tx);
        }
        Some(id)
    }

    /// Finds a nearby non-overlapping center point so stamped cards/shapes never pile directly
    /// on top of existing cards or each other (`S7`).
    pub fn canvas_free_spot(&self, base_pt: [f32; 2], w: f64, h: f64) -> [f32; 2] {
        let Some(doc) = &self.canvas.doc else { return base_pt };
        let mut pt = base_pt;
        for step in 0..24 {
            let x0 = pt[0] as f64 - w * 0.5;
            let y0 = pt[1] as f64 - h * 0.5;
            let x1 = x0 + w;
            let y1 = y0 + h;
            let overlaps = doc.nodes.iter().any(|n| {
                n.kind != "group"
                    && x0 < n.x + n.width - 8.0
                    && x1 > n.x + 8.0
                    && y0 < n.y + n.height - 8.0
                    && y1 > n.y + 8.0
            });
            if !overlaps {
                return pt;
            }
            let col = ((step + 1) % 6) as f32;
            let row = ((step + 1) / 6) as f32;
            pt = [base_pt[0] + col * (w as f32 * 0.45 + 32.0), base_pt[1] + row * (h as f32 * 0.65 + 32.0)];
        }
        pt
    }

    /// Creates a vector shape (`rect`, `ellipse`, `diamond`, or `line`) at a non-overlapping spot.
    pub fn canvas_new_shape(&mut self, shape_kind: &str, world_pt: [f32; 2], tx: &mut Tx) -> Option<String> {
        let (w, h) = match shape_kind {
            "diamond" => (180.0, 128.0),
            "ellipse" => (190.0, 112.0),
            "line" => (200.0, 40.0),
            _ => (200.0, 120.0),
        };
        let free = self.canvas_free_spot(world_pt, w, h);
        self.canvas_new_shape_rect(
            shape_kind,
            (free[0] as f64 - w * 0.5).round(),
            (free[1] as f64 - h * 0.5).round(),
            w,
            h,
            false,
            tx,
        )
    }

    /// Creates a vector shape (`rect`, `ellipse`, `diamond`, or `line`) with explicit world bounds
    /// (from drag-to-draw, `S7`).
    #[allow(clippy::too_many_arguments)]
    pub fn canvas_new_shape_rect(
        &mut self,
        shape_kind: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        flip: bool,
        _tx: &mut Tx,
    ) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let id = next_node_id(&before, "sh");
        let mut props = BTreeMap::new();
        props.insert("shape".into(), serde_json::Value::String(shape_kind.into()));
        props.insert("text".into(), serde_json::Value::String(String::new()));
        if shape_kind == "line" && flip {
            props.insert("flip".into(), serde_json::Value::Bool(true));
        }
        let node = CanvasNode {
            id: id.clone(),
            kind: "shape".into(),
            file: None,
            x: x.round(),
            y: y.round(),
            width: width.round(),
            height: height.round(),
            props,
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.canvas.tool = CanvasTool::Select;
        self.save_active_canvas();
        Some(id)
    }

    /// S16: Attaches an existing vault image (`Attachments/...`) to a `type: "scene"` card.
    pub fn canvas_set_scene_image(&mut self, id: &str, rel: &str) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        if let Some(doc) = &mut self.canvas.doc
            && let Some(n) = doc.nodes.iter_mut().find(|n| n.id == id && n.kind == "scene")
        {
            n.props.insert("image".into(), serde_json::Value::String(rel.to_string()));
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    /// Commits a freehand pen stroke as a `type: "ink"` node with normalized relative points.
    pub fn canvas_finish_ink_stroke(&mut self, points: Vec<[f32; 2]>, _tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() || points.len() < 2 {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for pt in &points {
            min_x = min_x.min(pt[0]);
            min_y = min_y.min(pt[1]);
            max_x = max_x.max(pt[0]);
            max_y = max_y.max(pt[1]);
        }
        let pad = 10.0f32;
        let ox = (min_x - pad).round();
        let oy = (min_y - pad).round();
        let w = (max_x - min_x + pad * 2.0).max(28.0).round();
        let h = (max_y - min_y + pad * 2.0).max(28.0).round();
        let rel_pts: Vec<serde_json::Value> = points
            .iter()
            .map(|p| {
                serde_json::json!([
                    ((p[0] - ox) * 10.0).round() / 10.0,
                    ((p[1] - oy) * 10.0).round() / 10.0
                ])
            })
            .collect();
        let id = next_node_id(&before, "k");
        let mut props = BTreeMap::new();
        props.insert("points".into(), serde_json::Value::Array(rel_pts));
        let node = CanvasNode {
            id: id.clone(),
            kind: "ink".into(),
            file: None,
            x: ox as f64,
            y: oy as f64,
            width: w as f64,
            height: h as f64,
            props,
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.save_active_canvas();
        Some(id)
    }

    /// Updates live rubber-band preview & start-vertex close-snapping while hovering between clicks
    /// in `CanvasTool::Line`, and tracks connecting-line hover feedback in `CanvasTool::Select`.
    pub fn canvas_stage_pointer_move(&mut self, wx: f32, wy: f32, pressing: bool, tx: &mut Tx) {
        self.canvas.last_pointer = Some([wx, wy]);
        if pressing {
            tx.live_only();
            return;
        }
        let world = self.canvas_win_to_world([wx, wy]);
        if self.canvas.line_draft.is_some() {
            let zoom = self.canvas_camera().zoom.max(0.1);
            let shift = tx.mods().shift;
            let Some(draft) = self.canvas.line_draft.as_mut() else {
                return;
            };
            if draft.points.len() >= 3 && pt_dist(world, draft.points[0]) * zoom <= 14.0 {
                draft.snap_close = true;
                draft.cursor = draft.points[0];
            } else {
                draft.snap_close = false;
                let anchor = *draft.points.last().unwrap_or(&world);
                draft.cursor = snapped_line_point(anchor, world, shift);
            }
            return;
        }
        let next_hover = if self.canvas.tool == CanvasTool::Select
            && self.canvas.drag.is_none()
            && self.canvas.stepped_in.is_none()
            && self.canvas.editing_text.is_none()
            && self.canvas.editing_edge.is_none()
            && self.canvas.peek.is_none()
        {
            self.canvas_hit_edge_at_world(world)
        } else {
            None
        };
        if self.canvas.hovered_edge != next_hover {
            self.canvas.hovered_edge = next_hover;
        } else {
            tx.live_only();
        }
    }

    /// Writes world-space vertex points into a `"line"` shape node, refitting its bounding box
    /// with uniform padding so strokes, roughness, and arrowheads never clip.
    fn write_world_points_to_line_node(node: &mut CanvasNode, world_pts: &[[f32; 2]]) {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for p in world_pts {
            min_x = min_x.min(p[0]);
            min_y = min_y.min(p[1]);
            max_x = max_x.max(p[0]);
            max_y = max_y.max(p[1]);
        }
        let pad = 12.0f32;
        let ox = (min_x - pad).round();
        let oy = (min_y - pad).round();
        let w = (max_x - min_x + pad * 2.0).max(28.0).round();
        let h = (max_y - min_y + pad * 2.0).max(28.0).round();
        let rel_pts: Vec<serde_json::Value> = world_pts
            .iter()
            .map(|p| {
                serde_json::json!([
                    ((p[0] - ox) * 10.0).round() / 10.0,
                    ((p[1] - oy) * 10.0).round() / 10.0
                ])
            })
            .collect();
        node.x = ox as f64;
        node.y = oy as f64;
        node.width = w as f64;
        node.height = h as f64;
        node.props.remove("flip");
        node.props.insert("points".into(), serde_json::Value::Array(rel_pts));
    }

    /// Commits a multi-point line, closed polygon, or standalone arrow as a `"shape"` (`shape: "line"`).
    pub fn canvas_finish_polyline(
        &mut self,
        points: Vec<[f32; 2]>,
        closed: bool,
        arrow: bool,
        return_to_select: bool,
        _tx: &mut Tx,
    ) -> Option<String> {
        if self.canvas.parse_error.is_some() || points.len() < 2 {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let id = next_node_id(&before, "sh");
        let mut props = BTreeMap::new();
        props.insert("shape".into(), serde_json::Value::String("line".into()));
        props.insert("text".into(), serde_json::Value::String(String::new()));
        if closed {
            props.insert("closed".into(), serde_json::Value::Bool(true));
        } else {
            props.insert("color".into(), serde_json::Value::String("transparent".into()));
        }
        if arrow {
            props.insert("endHead".into(), serde_json::Value::String("arrow".into()));
        }
        let mut node = CanvasNode {
            id: id.clone(),
            kind: "shape".into(),
            file: None,
            x: 0.0,
            y: 0.0,
            width: 40.0,
            height: 40.0,
            props,
            extra: BTreeMap::new(),
        };
        Self::write_world_points_to_line_node(&mut node, &points);
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        if return_to_select {
            self.canvas.tool = CanvasTool::Select;
        }
        self.save_active_canvas();
        Some(id)
    }

    /// Commits (if `>= 2` points) or cancels the in-progress `line_draft` and returns to `Select`.
    pub fn canvas_commit_line_draft(&mut self, closed: bool, tx: &mut Tx) {
        if let Some(draft) = self.canvas.line_draft.take()
            && draft.points.len() >= 2
        {
            let can_close = closed && draft.points.len() >= 3;
            self.canvas_finish_polyline(draft.points, can_close, false, true, tx);
        } else {
            self.canvas.tool = CanvasTool::Select;
        }
    }

    /// Finds the topmost non-group canvas node containing world point `pt`.
    fn canvas_node_at_world(&self, pt: [f32; 2]) -> Option<String> {
        let doc = self.canvas.doc.as_ref()?;
        doc.nodes.iter().rev().find_map(|n| {
            if n.kind == "group" {
                return None;
            }
            let x0 = n.x as f32;
            let y0 = n.y as f32;
            let x1 = x0 + n.width as f32;
            let y1 = y0 + n.height as f32;
            (pt[0] >= x0 && pt[0] <= x1 && pt[1] >= y0 && pt[1] <= y1).then(|| n.id.clone())
        })
    }

    /// Commits a Draw-to-Shape (`CanvasTool::AutoShape`) stroke, snapping recognized geometries
    /// into native Excalidraw shapes while keeping `AutoShape` active for rapid sketching.
    pub fn canvas_finish_autoshape(&mut self, points: Vec<[f32; 2]>, tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() || points.len() < 2 {
            return None;
        }
        match recognize_drawn_shape(&points) {
            RecognizedShape::Rect { x, y, w, h } => {
                let id = self.canvas_new_shape_rect("rect", x as f64, y as f64, w.max(32.0) as f64, h.max(24.0) as f64, false, tx);
                self.canvas.tool = CanvasTool::AutoShape;
                id
            }
            RecognizedShape::Ellipse { x, y, w, h } => {
                let id = self.canvas_new_shape_rect("ellipse", x as f64, y as f64, w.max(32.0) as f64, h.max(24.0) as f64, false, tx);
                self.canvas.tool = CanvasTool::AutoShape;
                id
            }
            RecognizedShape::Diamond { x, y, w, h } => {
                let id = self.canvas_new_shape_rect("diamond", x as f64, y as f64, w.max(32.0) as f64, h.max(24.0) as f64, false, tx);
                self.canvas.tool = CanvasTool::AutoShape;
                id
            }
            RecognizedShape::Line { points: lpts, closed, arrow } => {
                if arrow && lpts.len() == 2
                    && let (Some(from_id), Some(to_id)) = (
                        self.canvas_node_at_world(lpts[0]),
                        self.canvas_node_at_world(lpts[1]),
                    ) && from_id != to_id
                    {
                        self.canvas_add_edge(&from_id, &to_id, "", false, tx);
                        self.canvas.tool = CanvasTool::AutoShape;
                        return None;
                    }
                self.canvas_finish_polyline(lpts, closed, arrow, false, tx)
            }
            RecognizedShape::Ink => self.canvas_finish_ink_stroke(points, tx),
        }
    }

    /// Opens Excalidraw's Line Editor (`Ctrl+Enter` or double-click on a line/polygon).
    pub fn canvas_start_line_edit(&mut self, id: &str, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        if let Some(doc) = &mut self.canvas.doc
            && let Some(node) = doc.nodes.iter_mut().find(|n| n.id == id && n.kind == "shape" && n.prop_str("shape") == Some("line"))
        {
            // Materialize explicit `points` if this is a legacy 2-point line.
            if !node.props.contains_key("points") {
                let local = line_node_points(node);
                let world: Vec<[f32; 2]> = local.iter().map(|p| [node.x as f32 + p[0], node.y as f32 + p[1]]).collect();
                Self::write_world_points_to_line_node(node, &world);
            }
            self.canvas.selected = vec![id.to_string()];
            self.canvas.editing_line = Some(LineEditSession {
                node_id: id.to_string(),
                active_point: Some(0),
                before,
            });
            self.keys_to_note(tx);
        }
    }

    /// Exits Line Editor, pushing one undo step if vertices were modified.
    pub fn canvas_commit_line_edit(&mut self) {
        let Some(sess) = self.canvas.editing_line.take() else { return };
        let changed = self
            .canvas
            .doc
            .as_ref()
            .is_some_and(|cur| canvas::serialize(cur) != canvas::serialize(&sess.before));
        if changed {
            self.push_canvas_undo(sess.before);
            self.save_active_canvas();
        }
    }

    /// Drags vertex `index` of a line/polygon inside Line Editor.
    pub fn canvas_line_point_drag(&mut self, id: &str, index: usize, d: &Drag, tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let world = self.canvas_win_to_world(d.window_point());
        match d.phase {
            Phase::Down => {
                let Some(before) = self.canvas.doc.clone() else { return };
                if let Some(ed) = self.canvas.editing_line.as_mut()
                    && ed.node_id == id
                {
                    ed.active_point = Some(index);
                }
                self.canvas.drag = Some(CanvasDrag::LinePoint {
                    node_id: id.to_string(),
                    index,
                    before,
                    moved: false,
                });
            }
            Phase::Move => {
                let Some(CanvasDrag::LinePoint { node_id, index, before, .. }) = self.canvas.drag.clone() else {
                    return;
                };
                if let Some(doc) = &mut self.canvas.doc
                    && let Some(node) = doc.nodes.iter_mut().find(|n| n.id == node_id)
                {
                    let mut wpts: Vec<[f32; 2]> = line_node_points(node)
                        .into_iter()
                        .map(|p| [node.x as f32 + p[0], node.y as f32 + p[1]])
                        .collect();
                    if index < wpts.len() {
                        let anchor = if index > 0 {
                            wpts[index - 1]
                        } else if wpts.len() > 1 {
                            wpts[1]
                        } else {
                            world
                        };
                        wpts[index] = snapped_line_point(anchor, world, tx.mods().shift);
                        Self::write_world_points_to_line_node(node, &wpts);
                    }
                    refit_groups(doc);
                }
                self.canvas.drag = Some(CanvasDrag::LinePoint {
                    node_id,
                    index,
                    before,
                    moved: true,
                });
            }
            Phase::Up => {
                if let Some(CanvasDrag::LinePoint { before, moved, .. }) = self.canvas.drag.take()
                    && moved
                {
                    self.push_canvas_undo(before);
                    self.save_active_canvas();
                    if let Some(ed) = self.canvas.editing_line.as_mut()
                        && let Some(cur) = self.canvas.doc.clone()
                    {
                        ed.before = cur;
                    }
                }
            }
        }
    }

    /// Splits segment `seg_index` in Line Editor by inserting a new vertex at its midpoint.
    pub fn canvas_line_insert_midpoint(&mut self, id: &str, seg_index: usize, _tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let mut inserted_at = None;
        if let Some(doc) = &mut self.canvas.doc
            && let Some(node) = doc.nodes.iter_mut().find(|n| n.id == id)
        {
            let mut wpts: Vec<[f32; 2]> = line_node_points(node)
                .into_iter()
                .map(|p| [node.x as f32 + p[0], node.y as f32 + p[1]])
                .collect();
            if wpts.len() >= 2 && seg_index < wpts.len() {
                let a = wpts[seg_index];
                let b = wpts[(seg_index + 1) % wpts.len()];
                let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                let pos = seg_index + 1;
                wpts.insert(pos, mid);
                Self::write_world_points_to_line_node(node, &wpts);
                inserted_at = Some(pos);
            }
            refit_groups(doc);
        }
        if let Some(pos) = inserted_at {
            self.push_canvas_undo(before);
            self.save_active_canvas();
            if let Some(ed) = self.canvas.editing_line.as_mut()
                && ed.node_id == id
            {
                ed.active_point = Some(pos);
                if let Some(cur) = self.canvas.doc.clone() {
                    ed.before = cur;
                }
            }
        }
    }

    /// Deletes the active vertex in Line Editor (`Backspace` / `Delete`) if above minimum point count.
    pub fn canvas_line_delete_active_point(&mut self, _tx: &mut Tx) -> bool {
        let Some((id, idx)) = self.canvas.editing_line.as_ref().and_then(|e| Some((e.node_id.clone(), e.active_point?))) else {
            return false;
        };
        let Some(before) = self.canvas.doc.clone() else { return false };
        let mut deleted = false;
        let mut next_idx = None;
        if let Some(doc) = &mut self.canvas.doc
            && let Some(node) = doc.nodes.iter_mut().find(|n| n.id == id)
        {
            let closed = node.prop_bool("closed") == Some(true);
            let min_pts = if closed { 3 } else { 2 };
            let mut wpts: Vec<[f32; 2]> = line_node_points(node)
                .into_iter()
                .map(|p| [node.x as f32 + p[0], node.y as f32 + p[1]])
                .collect();
            if wpts.len() > min_pts && idx < wpts.len() {
                wpts.remove(idx);
                Self::write_world_points_to_line_node(node, &wpts);
                deleted = true;
                next_idx = Some(idx.min(wpts.len() - 1));
            }
            refit_groups(doc);
        }
        if deleted {
            self.push_canvas_undo(before);
            self.save_active_canvas();
            if let Some(ed) = self.canvas.editing_line.as_mut() {
                ed.active_point = next_idx;
                if let Some(cur) = self.canvas.doc.clone() {
                    ed.before = cur;
                }
            }
        }
        deleted
    }

    /// Excalidraw's `"Break polygon"`: reopens a closed polygon back into an open multiline.
    pub fn canvas_break_polygon(&mut self, id: &str) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let mut changed = false;
        if let Some(doc) = &mut self.canvas.doc
            && let Some(node) = doc.nodes.iter_mut().find(|n| n.id == id && n.kind == "shape" && n.prop_str("shape") == Some("line"))
            && node.prop_bool("closed") == Some(true)
        {
            node.props.remove("closed");
            node.props.insert("color".into(), serde_json::Value::String("transparent".into()));
            changed = true;
        }
        if changed {
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    /// Creates a storyboard `type: "scene"` card (picture frame + caption).
    pub fn canvas_new_scene(&mut self, world_pt: [f32; 2], caption: &str, image: Option<&str>, tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let id = next_node_id(&before, "sc");
        let mut props = BTreeMap::new();
        props.insert("text".into(), serde_json::Value::String(caption.into()));
        if let Some(img) = image {
            props.insert("image".into(), serde_json::Value::String(img.into()));
        }
        let w = 232.0;
        let h = 188.0;
        let node = CanvasNode {
            id: id.clone(),
            kind: "scene".into(),
            file: None,
            x: (world_pt[0] as f64 - w * 0.5).round(),
            y: (world_pt[1] as f64 - h * 0.5).round(),
            width: w,
            height: h,
            props,
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.save_active_canvas();
        if caption.is_empty() {
            self.canvas_start_text_edit(&id, tx);
        }
        Some(id)
    }

    /// Creates a `type: "link"` web link card (purely local, zero network fetch).
    pub fn canvas_new_link(&mut self, world_pt: [f32; 2], url: &str, title: &str, _tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let id = next_node_id(&before, "w");
        let mut props = BTreeMap::new();
        props.insert("url".into(), serde_json::Value::String(url.into()));
        props.insert("text".into(), serde_json::Value::String(title.into()));
        let w = 248.0;
        let h = 116.0;
        let node = CanvasNode {
            id: id.clone(),
            kind: "link".into(),
            file: None,
            x: (world_pt[0] as f64 - w * 0.5).round(),
            y: (world_pt[1] as f64 - h * 0.5).round(),
            width: w,
            height: h,
            props,
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.save_active_canvas();
        Some(id)
    }


    /// Updates a sticky note or shape's tint (`sand`, `sage`, `sky`, `blush`, `lavender`).
    pub fn canvas_set_node_color(&mut self, id: &str, color: &str) {
        let Some(before) = self.canvas.doc.clone() else { return };
        if let Some(doc) = &mut self.canvas.doc
            && let Some(n) = doc.nodes.iter_mut().find(|n| n.id == id)
        {
            n.props.insert("color".into(), serde_json::Value::String(color.into()));
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    /// Applies `mutate` to every currently selected formattable node as one canvas undo step.
    fn canvas_mutate_selected_style(&mut self, mutate: impl Fn(&mut CanvasNode) -> bool) {
        if self.canvas.selected.is_empty() || self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let mut targets: HashSet<String> = self.canvas.selected.iter().cloned().collect();
        targets.extend(selected_member_ids(&before, &self.canvas.selected));
        let mut changed = false;
        if let Some(doc) = &mut self.canvas.doc {
            for n in &mut doc.nodes {
                if targets.contains(&n.id) && CanvasNodeStyle::is_formattable(n) && mutate(n) {
                    changed = true;
                }
            }
        }
        if changed {
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    fn set_opt_prop(
        props: &mut BTreeMap<String, serde_json::Value>,
        key: &str,
        next: Option<serde_json::Value>,
    ) -> bool {
        if props.get(key) == next.as_ref() {
            return false;
        }
        match next {
            Some(v) => {
                props.insert(key.into(), v);
            }
            None => {
                props.remove(key);
            }
        }
        true
    }

    fn set_str_prop(props: &mut BTreeMap<String, serde_json::Value>, key: &str, id: Option<&str>) -> bool {
        Self::set_opt_prop(props, key, id.map(|s| serde_json::Value::String(s.into())))
    }

    pub fn canvas_format_selected_font(&mut self, font: CanvasFont) {
        self.canvas_mutate_selected_style(|n| {
            let is_default = font == CanvasFont::default_for_node(n);
            let changed = n.kind != "ink" && Self::set_str_prop(&mut n.props, "font", (!is_default).then_some(font.id()));
            if changed && n.kind == "text" {
                canvas_fit_text_node(n);
            }
            changed
        });
    }

    pub fn canvas_format_selected_font_size(&mut self, sz: CanvasFontSize) {
        self.canvas_mutate_selected_style(|n| {
            if n.kind == "ink" {
                return false;
            }
            let had_custom = n.props.remove("fontSizePx").is_some();
            let changed = Self::set_str_prop(&mut n.props, "fontSize", (sz != CanvasFontSize::Md).then_some(sz.id())) || had_custom;
            if changed && n.kind == "text" {
                canvas_fit_text_node(n);
            }
            changed
        });
    }

    pub fn canvas_format_selected_text_color(&mut self, color: CanvasInkColor) {
        self.canvas_mutate_selected_style(|n| {
            Self::set_str_prop(&mut n.props, "textColor", (color != CanvasInkColor::Default).then_some(color.id()))
        });
    }

    pub fn canvas_format_selected_fill_color(&mut self, color: CanvasFillColor) {
        self.canvas_mutate_selected_style(|n| {
            if n.kind == "ink" {
                return false;
            }
            let default_fill = if n.kind == "text" && n.prop_bool("sticky") == Some(true) {
                CanvasFillColor::Sand
            } else if n.kind == "text" {
                CanvasFillColor::Transparent
            } else {
                CanvasFillColor::Surface
            };
            Self::set_str_prop(&mut n.props, "color", (color != default_fill).then_some(color.id()))
        });
    }

    pub fn canvas_format_selected_stroke_width(&mut self, width: CanvasStrokeWidth) {
        self.canvas_mutate_selected_style(|n| {
            matches!(n.kind.as_str(), "shape" | "ink")
                && Self::set_str_prop(&mut n.props, "strokeWidth", (width != CanvasStrokeWidth::Thin).then_some(width.id()))
        });
    }

    pub fn canvas_format_selected_frame(&mut self, framed: bool) {
        self.canvas_mutate_selected_style(|n| {
            if matches!(n.kind.as_str(), "shape" | "ink") {
                return false;
            }
            let default_framed = !(n.kind == "text" && n.prop_bool("sticky") != Some(true));
            Self::set_opt_prop(&mut n.props, "frame", (framed != default_framed).then_some(serde_json::Value::Bool(framed)))
        });
    }

    pub fn canvas_format_selected_fill_style(&mut self, fill_style: CanvasFillStyle) {
        self.canvas_mutate_selected_style(|n| {
            n.kind == "shape" && Self::set_str_prop(&mut n.props, "fillStyle", Some(fill_style.id()))
        });
    }

    pub fn canvas_format_selected_stroke_style(&mut self, stroke_style: CanvasStrokeStyle) {
        self.canvas_mutate_selected_style(|n| {
            matches!(n.kind.as_str(), "shape" | "ink")
                && Self::set_str_prop(
                    &mut n.props,
                    "strokeStyle",
                    (stroke_style != CanvasStrokeStyle::Solid).then_some(stroke_style.id()),
                )
        });
    }

    pub fn canvas_format_selected_roughness(&mut self, roughness: CanvasRoughness) {
        self.canvas_mutate_selected_style(|n| {
            (n.kind == "shape" || (n.kind == "text" && n.prop_bool("sticky") == Some(true)))
                && Self::set_str_prop(&mut n.props, "roughness", Some(roughness.id()))
        });
    }

    pub fn canvas_format_selected_edges(&mut self, edges: CanvasEdges) {
        self.canvas_mutate_selected_style(|n| {
            n.kind != "ink" && Self::set_str_prop(&mut n.props, "edges", (edges != CanvasEdges::Round).then_some(edges.id()))
        });
    }

    pub fn canvas_format_selected_text_align(&mut self, align: CanvasTextAlign) {
        self.canvas_mutate_selected_style(|n| {
            if n.kind == "ink" {
                return false;
            }
            let default_align = if n.kind == "shape" { CanvasTextAlign::Center } else { CanvasTextAlign::Left };
            Self::set_str_prop(&mut n.props, "textAlign", (align != default_align).then_some(align.id()))
        });
    }

    pub fn canvas_format_selected_opacity(&mut self, opacity: u8) {
        let clamped = opacity.min(100);
        self.canvas_mutate_selected_style(|n| {
            Self::set_opt_prop(&mut n.props, "opacity", (clamped != 100).then_some(serde_json::Value::Number((clamped as u64).into())))
        });
    }

    fn canvas_mutate_selected_edge(&mut self, mut mutate: impl FnMut(&mut CanvasEdge) -> bool) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(eid) = self.canvas.selected_edge.clone() else {
            return;
        };
        let Some(before) = self.canvas.doc.clone() else { return };
        let mut changed = false;
        if let Some(doc) = &mut self.canvas.doc
            && let Some(edge) = doc.edges.iter_mut().find(|e| e.id == eid)
        {
            changed = mutate(edge);
        }
        if changed {
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    pub fn canvas_format_edge_color(&mut self, color: CanvasInkColor) {
        self.canvas_mutate_selected_edge(|e| {
            Self::set_str_prop(&mut e.props, "color", (color != CanvasInkColor::Default).then_some(color.id()))
        });
    }

    pub fn canvas_format_edge_stroke_width(&mut self, width: CanvasStrokeWidth) {
        self.canvas_mutate_selected_edge(|e| {
            Self::set_str_prop(&mut e.props, "strokeWidth", (width != CanvasStrokeWidth::Thin).then_some(width.id()))
        });
    }

    pub fn canvas_format_edge_stroke_style(&mut self, style: CanvasStrokeStyle) {
        self.canvas_mutate_selected_edge(|e| {
            Self::set_str_prop(&mut e.props, "strokeStyle", (style != CanvasStrokeStyle::Solid).then_some(style.id()))
        });
    }

    pub fn canvas_format_edge_roughness(&mut self, roughness: CanvasRoughness) {
        self.canvas_mutate_selected_edge(|e| Self::set_str_prop(&mut e.props, "roughness", Some(roughness.id())));
    }

    pub fn canvas_format_edge_arrow_type(&mut self, arrow_type: CanvasArrowType) {
        self.canvas_mutate_selected_edge(|e| {
            Self::set_str_prop(&mut e.props, "arrowType", (arrow_type != CanvasArrowType::Curved).then_some(arrow_type.id()))
        });
    }

    pub fn canvas_format_edge_start_head(&mut self, head: CanvasArrowhead) {
        self.canvas_mutate_selected_edge(|e| {
            Self::set_str_prop(&mut e.props, "startHead", (head != CanvasArrowhead::None).then_some(head.id()))
        });
    }

    pub fn canvas_format_edge_end_head(&mut self, head: CanvasArrowhead) {
        self.canvas_mutate_selected_edge(|e| {
            Self::set_str_prop(&mut e.props, "endHead", (head != CanvasArrowhead::Arrow).then_some(head.id()))
        });
    }

    pub fn canvas_format_edge_opacity(&mut self, opacity: u8) {
        let clamped = opacity.min(100);
        self.canvas_mutate_selected_edge(|e| {
            Self::set_opt_prop(&mut e.props, "opacity", (clamped != 100).then_some(serde_json::Value::Number((clamped as u64).into())))
        });
    }

    fn canvas_layer_targets(doc: &CanvasDoc, ids: &[String]) -> HashSet<String> {
        let mut out: HashSet<String> = ids.iter().cloned().collect();
        for sid in ids {
            out.extend(group_descendants(doc, sid));
        }
        out
    }

    /// True when applying `op` to the current selection would change the visual layer order.
    pub fn canvas_can_layer_selected(&self, op: CanvasLayerOp) -> bool {
        if self.canvas.parse_error.is_some() || self.canvas.selected.is_empty() {
            return false;
        }
        let Some(doc) = &self.canvas.doc else { return false };
        let targets = Self::canvas_layer_targets(doc, &self.canvas.selected);
        reorder_canvas_nodes(&doc.nodes, &targets, op).is_some()
    }

    /// True when applying `op` to node `id` (or the active multi-selection containing `id`) would
    /// change the visual layer order.
    pub fn canvas_can_layer_node(&self, id: &str, op: CanvasLayerOp) -> bool {
        if self.canvas.parse_error.is_some() {
            return false;
        }
        let Some(doc) = &self.canvas.doc else { return false };
        let ids: Vec<String> = if self.canvas.is_selected(id) && self.canvas.selected.len() > 1 {
            self.canvas.selected.clone()
        } else {
            vec![id.to_string()]
        };
        let targets = Self::canvas_layer_targets(doc, &ids);
        reorder_canvas_nodes(&doc.nodes, &targets, op).is_some()
    }

    /// Reorders selected canvas nodes (and recursive members of any selected groups) in z-order,
    /// persisted in standard JSON Canvas `nodes` array order with one undo step.
    pub fn canvas_layer_selected(&mut self, op: CanvasLayerOp, tx: &mut Tx) -> bool {
        let ids = self.canvas.selected.clone();
        self.canvas_layer_ids(&ids, op, tx)
    }

    /// Reorders node `id` (or the active multi-selection containing `id`) in z-order.
    pub fn canvas_layer_node(&mut self, id: &str, op: CanvasLayerOp, tx: &mut Tx) -> bool {
        let ids: Vec<String> = if self.canvas.is_selected(id) && self.canvas.selected.len() > 1 {
            self.canvas.selected.clone()
        } else {
            vec![id.to_string()]
        };
        self.canvas_layer_ids(&ids, op, tx)
    }

    fn canvas_layer_ids(&mut self, ids: &[String], op: CanvasLayerOp, _tx: &mut Tx) -> bool {
        if ids.is_empty() || self.canvas.parse_error.is_some() {
            return false;
        }
        let Some(before) = self.canvas.doc.clone() else { return false };
        let targets = Self::canvas_layer_targets(&before, ids);
        let Some(reordered) = reorder_canvas_nodes(&before.nodes, &targets, op) else {
            return false;
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes = reordered;
        }
        self.save_active_canvas();
        true
    }

    // -------------------------------------------------------------------------
    // Stage 8: Stories (paths, play, reads as, nested canvases, Nearby, piles)
    // -------------------------------------------------------------------------

    /// Toggles `props.path` on a drawn edge.
    pub fn canvas_toggle_edge_path(&mut self, id: &str) {
        let Some(before) = self.canvas.doc.clone() else { return };
        if let Some(doc) = &mut self.canvas.doc
            && let Some(e) = doc.edges.iter_mut().find(|e| e.id == id)
        {
            if e.is_path() {
                e.props.remove("path");
            } else {
                e.props.insert("path".into(), serde_json::Value::Bool(true));
            }
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    /// Selection bar `"Path"`: connects selected cards sequentially with `path: true` edges.
    pub fn canvas_path_selected(&mut self, _tx: &mut Tx) {
        if self.canvas.selected.len() < 2 || self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let order = self.canvas.selected.clone();
        let mut changed = false;
        if let Some(doc) = &mut self.canvas.doc {
            for pair in order.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                if a == b {
                    continue;
                }
                if let Some(existing) = doc.edges.iter_mut().find(|e| &e.from == a && &e.to == b) {
                    if !existing.is_path() {
                        existing.props.insert("path".into(), serde_json::Value::Bool(true));
                        changed = true;
                    }
                } else {
                    let eid = next_edge_id(doc);
                    doc.edges.push(CanvasEdge::new(eid, a.clone(), b.clone(), "", true));
                    changed = true;
                }
            }
        }
        if changed {
            self.push_canvas_undo(before);
            self.save_active_canvas();
        }
    }

    /// True when `id` participates in any `path: true` edge on the active canvas.
    pub fn canvas_node_on_path(&self, id: &str) -> bool {
        self.canvas
            .doc
            .as_ref()
            .is_some_and(|d| d.edges.iter().any(|e| e.is_path() && (e.from == id || e.to == id)))
    }

    /// True when any currently selected canvas element participates in a `path: true` edge.
    pub fn canvas_selected_has_path(&self) -> bool {
        if self.canvas.selected.is_empty() {
            return false;
        }
        self.canvas.doc.as_ref().is_some_and(|d| {
            d.edges.iter().any(|e| {
                e.is_path()
                    && (self.canvas.selected.iter().any(|id| id == &e.from)
                        || self.canvas.selected.iter().any(|id| id == &e.to))
            })
        })
    }

    /// Removes path membership from `ids`: deletes unlabeled incident `path: true` edges (clearing
    /// `props["path"]` on labeled edges so labels survive), and bridges `prev -> next` when an
    /// interior path segment is spliced out while both neighbors remain on the path.
    pub fn canvas_remove_path_for_ids(&mut self, ids: &[String], _tx: &mut Tx) {
        if ids.is_empty() || self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let drop_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let has_any = before
            .edges
            .iter()
            .any(|e| e.is_path() && (drop_set.contains(e.from.as_str()) || drop_set.contains(e.to.as_str())));
        if !has_any {
            return;
        }
        let mut next_map: HashMap<&str, Vec<&str>> = HashMap::new();
        for e in before.edges.iter().filter(|e| e.is_path()) {
            next_map.entry(e.from.as_str()).or_default().push(e.to.as_str());
        }
        let mut bridges: Vec<(String, String)> = Vec::new();
        for e in before.edges.iter().filter(|e| e.is_path()) {
            if !drop_set.contains(e.from.as_str()) && drop_set.contains(e.to.as_str()) {
                let mut stack = vec![e.to.as_str()];
                let mut visited: HashSet<&str> = HashSet::new();
                while let Some(cur) = stack.pop() {
                    if !visited.insert(cur) {
                        continue;
                    }
                    if let Some(nxts) = next_map.get(cur) {
                        for &n in nxts {
                            if drop_set.contains(n) {
                                stack.push(n);
                            } else if n != e.from.as_str() {
                                let pair = (e.from.clone(), n.to_string());
                                if !bridges.contains(&pair) {
                                    bridges.push(pair);
                                }
                            }
                        }
                    }
                }
            }
        }
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            let mut kept = Vec::with_capacity(doc.edges.len());
            for mut e in std::mem::take(&mut doc.edges) {
                if e.is_path() && (drop_set.contains(e.from.as_str()) || drop_set.contains(e.to.as_str())) {
                    if !e.label.trim().is_empty() {
                        e.props.remove("path");
                        kept.push(e);
                    }
                } else {
                    kept.push(e);
                }
            }
            doc.edges = kept;
            for (from, to) in bridges {
                if let Some(existing) = doc.edges.iter_mut().find(|e| e.from == from && e.to == to) {
                    existing.props.insert("path".into(), serde_json::Value::Bool(true));
                } else {
                    let eid = next_edge_id(doc);
                    doc.edges.push(CanvasEdge::new(eid, from, to, "", true));
                }
            }
        }
        if self.canvas.play.is_some() {
            let steps = self.canvas_path_order();
            if steps.is_empty() {
                self.canvas.play = None;
            } else if let Some(play) = &mut self.canvas.play {
                play.idx = play.idx.min(steps.len() - 1);
                play.steps = steps;
            }
        }
        self.save_active_canvas();
    }

    /// Selection bar / menu `"Remove path"`: removes path membership from all selected nodes.
    pub fn canvas_remove_path_selected(&mut self, tx: &mut Tx) {
        let ids = self.canvas.selected.clone();
        self.canvas_remove_path_for_ids(&ids, tx);
    }

    /// Removes path membership from a single node `id` (or all selected nodes when `id` is part
    /// of a multi-selection).
    pub fn canvas_remove_node_from_path(&mut self, id: &str, tx: &mut Tx) {
        if self.canvas.is_selected(id) && self.canvas.selected.len() > 1 {
            self.canvas_remove_path_selected(tx);
        } else {
            self.canvas_remove_path_for_ids(&[id.to_string()], tx);
        }
    }

    /// Clears the entire path on the active canvas (preserving any labeled edges as plain edges).
    pub fn canvas_clear_path(&mut self, tx: &mut Tx) {
        let ids = self.canvas_path_order();
        self.canvas_remove_path_for_ids(&ids, tx);
    }

    /// Ordered node IDs along the canvas's `path: true` edges (cycle-safe; independent of x/y position).
    pub fn canvas_path_order(&self) -> Vec<String> {
        let Some(doc) = &self.canvas.doc else { return Vec::new() };
        let path_edges: Vec<&CanvasEdge> = doc.edges.iter().filter(|e| e.is_path()).collect();
        if path_edges.is_empty() {
            return Vec::new();
        }
        let mut in_deg: HashMap<&str, usize> = HashMap::new();
        let mut out_map: HashMap<&str, Vec<&str>> = HashMap::new();
        for e in &path_edges {
            out_map.entry(e.from.as_str()).or_default().push(e.to.as_str());
            *in_deg.entry(e.to.as_str()).or_insert(0) += 1;
            in_deg.entry(e.from.as_str()).or_insert(0);
        }
        // Start from roots (in_deg == 0) in edge appearance order, then any remaining cycle components.
        let mut starts: Vec<&str> = Vec::new();
        for e in &path_edges {
            if *in_deg.get(e.from.as_str()).unwrap_or(&0) == 0 && !starts.contains(&e.from.as_str()) {
                starts.push(e.from.as_str());
            }
        }
        for e in &path_edges {
            if !starts.contains(&e.from.as_str()) {
                starts.push(e.from.as_str());
            }
        }
        let mut order = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for start in starts {
            if seen.contains(start) {
                continue;
            }
            let mut cur = start;
            while seen.insert(cur) {
                order.push(cur.to_string());
                if let Some(nexts) = out_map.get(cur)
                    && let Some(&nxt) = nexts.iter().find(|&&n| !seen.contains(n))
                {
                    cur = nxt;
                } else {
                    break;
                }
            }
        }
        order
    }

    /// Returns readable prose for one path step plus its optional source note path (for `[[links]]`).
    pub fn canvas_path_step_text(&self, node: &CanvasNode) -> (String, Option<String>) {
        match node.kind.as_str() {
            "file" => {
                let rel = node.file.as_deref().unwrap_or("");
                let name = md::base(rel).to_string();
                if self.is_note_locked_file(rel) {
                    return (name, Some(rel.to_string()));
                }
                if let Some(brefs) = node.blocks()
                    && let Some(first) = brefs.first()
                {
                    let note_txt = self.note_text_for(rel);
                    if let canvas::ResolvedBlock::Exact(ib) = canvas::resolve_block_ref(note_txt, first) {
                        return (ib.excerpt, Some(rel.to_string()));
                    }
                }
                (name, is_note_path(rel).then(|| rel.to_string()))
            }
            "canvas" => {
                let name = node.file.as_deref().map(canvas::canvas_name).unwrap_or("Canvas").to_string();
                (name, None)
            }
            "group" => (node.prop_str("name").unwrap_or("Group").to_string(), None),
            "pile" => (self.pile_label(node), None),
            _ => {
                let txt = node_text(node).trim();
                let first = txt.lines().find(|l| !l.trim().is_empty()).unwrap_or(&node.id);
                (first.trim_start_matches('#').trim().to_string(), None)
            }
        }
    }

    /// Starts path playback (`Ctrl+Shift+P`), focusing step 1 and saving the prior camera for `Esc`.
    pub fn canvas_play_start(&mut self, tx: &mut Tx) {
        let steps = self.canvas_path_order();
        if steps.is_empty() {
            self.toast("No path on this canvas yet", tx);
            return;
        }
        let saved_cam = self.canvas_camera();
        self.canvas.selected.clear();
        self.canvas.stepped_in = None;
        self.canvas.play = Some(CanvasPlay { steps, idx: 0, saved_cam });
        self.canvas_play_focus_current(Some(tx));
    }

    pub fn canvas_play_step(&mut self, delta: i32, tx: &mut Tx) {
        let Some(play) = &mut self.canvas.play else { return };
        if play.steps.is_empty() {
            return;
        }
        let next = (play.idx as isize + delta as isize).clamp(0, (play.steps.len() - 1) as isize) as usize;
        play.idx = next;
        self.canvas_play_focus_current(Some(tx));
    }

    pub fn canvas_play_stop(&mut self, tx: &mut Tx) {
        if let Some(play) = self.canvas.play.take() {
            self.canvas_glide_to(play.saved_cam, Some(tx));
        }
    }

    fn canvas_play_focus_current(&mut self, tx: Option<&mut Tx>) {
        let Some((nid, sr)) = self.canvas.play.as_ref().and_then(|p| p.steps.get(p.idx).cloned()).map(|id| (id, self.canvas.stage_rect.get())) else {
            return;
        };
        let Some(node) = self.canvas.doc.as_ref().and_then(|d| d.nodes.iter().find(|n| n.id == nid)).cloned() else {
            return;
        };
        let sw = sr[2].max(320.0);
        let sh = sr[3].max(240.0);
        let pad = 96.0f32;
        let zx = ((sw - pad * 2.0) / (node.width as f32).max(80.0)).min(1.6);
        let zy = ((sh - pad * 2.0) / (node.height as f32).max(60.0)).min(1.6);
        let zoom = zx.min(zy).clamp(0.45, 1.45);
        let cx = (node.x + node.width * 0.5) as f32;
        let cy = (node.y + node.height * 0.5) as f32;
        self.canvas_glide_to(
            CanvasCamera {
                pan: [sw * 0.5 - cx * zoom, sh * 0.5 - cy * zoom],
                zoom,
                fitted: true,
            },
            tx,
        );
    }

    /// `"Save as a note"` from `"The path reads as"` (`Path.dc.html`): writes a new Markdown draft
    /// in path order with `[[links]]` back to source notes, saves it, and opens it.
    pub fn canvas_path_save_as_note(&mut self, tx: &mut Tx) -> Option<String> {
        let steps = self.canvas_path_order();
        if steps.is_empty() {
            return None;
        }
        let doc = self.canvas.doc.clone()?;
        let cname = self.active_canvas().map(canvas::canvas_name).unwrap_or("Canvas").to_string();
        let mut md_body = format!("# {cname}\n\n");
        for nid in &steps {
            let Some(node) = doc.nodes.iter().find(|n| &n.id == nid) else { continue };
            let (line, src) = self.canvas_path_step_text(node);
            if let Some(rel) = src {
                let target = md::base(&rel);
                if line == target {
                    md_body.push_str(&format!("[[{target}]]\n\n"));
                } else {
                    md_body.push_str(&format!("{line} ([[{target}]])\n\n"));
                }
            } else {
                md_body.push_str(&format!("{line}\n\n"));
            }
        }
        let v = self.vault.as_mut()?;
        let base = format!("{} draft", md::clean_name(&cname));
        let mut rel = format!("{base}.md");
        let mut k = 2usize;
        while v.files().contains_key(&rel) || v.path.join(&rel).exists() {
            rel = format!("{base} {k}.md");
            k += 1;
        }
        let root = v.path.clone();
        v.put(rel.clone(), md_body.clone());
        let now = crate::app::now_ns();
        v.set_born(rel.clone(), now);
        v.set_modified(rel.clone(), now);
        self.writer.send(Op::Write {
            root,
            rel: rel.clone(),
            text: md_body,
            expect_rev: None,
        });
        self.rebuild_names();
        self.sync_after_save();
        self.open_file(&rel, None, tx);
        Some(rel)
    }

    /// True if opening `target_rel` inside the active canvas would create a cycle.
    pub fn canvas_is_cycle(&self, target_rel: &str) -> bool {
        if self.active_canvas() == Some(target_rel) {
            return true;
        }
        self.canvas.canvas_stack.iter().any(|(p, _)| p == target_rel)
    }

    /// Places a nested `type: "canvas"` miniature card at `world_pt`.
    pub fn canvas_place_canvas_at(&mut self, rel: &str, world_pt: [f32; 2], _tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let id = next_node_id(&before, "c");
        let w = 240.0;
        let h = 168.0;
        let node = CanvasNode {
            id: id.clone(),
            kind: "canvas".into(),
            file: Some(rel.to_string()),
            x: (world_pt[0] as f64 - w * 0.5).round(),
            y: (world_pt[1] as f64 - h * 0.5).round(),
            width: w,
            height: h,
            props: BTreeMap::new(),
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.save_active_canvas();
        Some(id)
    }


    /// Enters nested canvas `target_rel`, pushing the current canvas + camera onto `canvas_stack`.
    pub fn canvas_enter_nested(&mut self, target_rel: &str, tx: &mut Tx) {
        if self.canvas_is_cycle(target_rel) || !self.canvases().contains_key(target_rel) {
            return;
        }
        let Some(cur_rel) = self.active_canvas().map(str::to_string) else { return };
        let cur_cam = self.canvas_camera();
        self.canvas.canvas_stack.push((cur_rel.clone(), cur_cam));
        if let Some(pos) = self.tabs.iter().position(|t| t == &cur_rel) {
            self.tabs[pos] = target_rel.to_string();
        }
        self.active = Some(target_rel.to_string());
        self.canvas.clear();
        self.sync_active_canvas_parse();
        self.reconcile_tab_bar();
        self.canvas_prefit_if_unfitted();
        // S8: start slightly zoomed out and glide smoothly into the nested canvas's fitted camera.
        self.canvas_fit_all(false);
        let target_cam = self.canvas_camera();
        if !crate::motion::reduced() {
            let sr = self.canvas.stage_rect.get();
            let start_z = (target_cam.zoom * 0.72).max(MIN_ZOOM);
            let k = start_z / target_cam.zoom.max(0.05);
            let cx = sr[2] * 0.5;
            let cy = sr[3] * 0.5;
            let start_cam = CanvasCamera {
                pan: [cx - (cx - target_cam.pan[0]) * k, cy - (cy - target_cam.pan[1]) * k],
                zoom: start_z,
                fitted: true,
            };
            self.set_canvas_camera(start_cam);
            self.canvas_glide_to(target_cam, Some(tx));
        }
        self.keys_to_note(tx);
    }

    /// Leaves nested canvas back to parent (or to ancestor index `to_depth` when clicking breadcrumb).
    pub fn canvas_leave_nested(&mut self, to_depth: Option<usize>, tx: &mut Tx) {
        if self.canvas.canvas_stack.is_empty() {
            return;
        }
        let cur_rel = self.active_canvas().map(str::to_string);
        let (parent_rel, parent_cam) = match to_depth {
            Some(idx) if idx < self.canvas.canvas_stack.len() => {
                let pair = self.canvas.canvas_stack[idx].clone();
                self.canvas.canvas_stack.truncate(idx);
                pair
            }
            _ => self.canvas.canvas_stack.pop().expect("non-empty stack"),
        };
        if let Some(cur) = cur_rel
            && let Some(pos) = self.tabs.iter().position(|t| t == &cur)
        {
            self.tabs[pos] = parent_rel.clone();
        }
        self.active = Some(parent_rel.clone());
        self.canvas.clear();
        self.sync_active_canvas_parse();
        self.reconcile_tab_bar();
        self.canvas_prefit_if_unfitted();
        if !crate::motion::reduced() {
            let sr = self.canvas.stage_rect.get();
            let start_z = (parent_cam.zoom * 1.35).min(MAX_ZOOM);
            let k = start_z / parent_cam.zoom.max(0.05);
            let cx = sr[2] * 0.5;
            let cy = sr[3] * 0.5;
            let start_cam = CanvasCamera {
                pan: [cx - (cx - parent_cam.pan[0]) * k, cy - (cy - parent_cam.pan[1]) * k],
                zoom: start_z,
                fitted: true,
            };
            self.set_canvas_camera(start_cam);
            self.canvas_glide_to(parent_cam, Some(tx));
        } else {
            self.set_canvas_camera(parent_cam);
        }
        self.keys_to_note(tx);
    }

    /// Notes in the vault NOT yet on the active canvas that link to or from a note on the canvas.
    pub fn canvas_nearby_notes(&self) -> Vec<(String, &'static str)> {
        let Some(doc) = &self.canvas.doc else { return Vec::new() };
        let on_canvas: HashSet<&str> = doc
            .nodes
            .iter()
            .filter(|n| n.kind == "file")
            .filter_map(|n| n.file.as_deref())
            .filter(|f| is_note_path(f))
            .collect();
        if on_canvas.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<(String, &'static str)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        // Outgoing links from canvas notes.
        for &src in &on_canvas {
            for raw_target in md::wiki_links(self.note_text_for(src)) {
                let clean = md::link_target(raw_target);
                if let Some(resolved) = self.names.resolve(&clean)
                    && !on_canvas.contains(resolved)
                    && seen.insert(resolved.to_string())
                {
                    out.push((resolved.to_string(), "linked from canvas"));
                }
            }
        }
        // Incoming backlinks from other vault notes to canvas notes.
        for (rel, raw) in self.files() {
            if on_canvas.contains(rel.as_str()) || seen.contains(rel) || crate::lock::is_locked(raw) {
                continue;
            }
            let links_in = md::wiki_links(raw).into_iter().any(|raw_target| {
                let clean = md::link_target(raw_target);
                self.names.resolve(&clean).is_some_and(|r| on_canvas.contains(r))
            });
            if links_in && seen.insert(rel.clone()) {
                out.push((rel.clone(), "links to canvas"));
            }
        }
        out.sort_by_key(|a| a.0.to_lowercase());
        out
    }

    /// Places a live `type: "pile"` node backed by a folder, `#tag`, or search query.
    pub fn canvas_place_pile_at(&mut self, kind: &str, value: &str, world_pt: [f32; 2], _tx: &mut Tx) -> Option<String> {
        if self.canvas.parse_error.is_some() {
            return None;
        }
        let before = self.canvas.doc.clone()?;
        let id = next_node_id(&before, "p");
        let mut props = BTreeMap::new();
        props.insert(kind.into(), serde_json::Value::String(value.into()));
        let w = 224.0;
        let h = 152.0;
        let node = CanvasNode {
            id: id.clone(),
            kind: "pile".into(),
            file: None,
            x: (world_pt[0] as f64 - w * 0.5).round(),
            y: (world_pt[1] as f64 - h * 0.5).round(),
            width: w,
            height: h,
            props,
            extra: BTreeMap::new(),
        };
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            doc.nodes.push(node);
        }
        self.canvas.selected = vec![id.clone()];
        self.save_active_canvas();
        Some(id)
    }


    pub fn pile_label(&self, node: &CanvasNode) -> String {
        if let Some(tag) = node.prop_str("tag") {
            let t = tag.trim_start_matches('#');
            format!("#{t}")
        } else if let Some(folder) = node.prop_str("folder") {
            if folder.is_empty() { "Vault".into() } else { format!("{folder}/") }
        } else if let Some(q) = node.prop_str("query") {
            format!("\"{q}\"")
        } else {
            "Pile".into()
        }
    }

    /// Computes live vault notes matching a `type: "pile"` node (folder, `#tag`, or search query)
    /// (S18: cached per `(vault_id, vault_writes, pile_key)` so builders don't rescan every frame).
    pub fn canvas_pile_matches(&self, node: &CanvasNode) -> Vec<String> {
        let pile_key = if let Some(folder) = node.prop_str("folder") {
            format!("f:{folder}")
        } else if let Some(tag) = node.prop_str("tag") {
            format!("t:{tag}")
        } else if let Some(q) = node.prop_str("query") {
            format!("q:{q}")
        } else {
            return Vec::new();
        };
        let (vid, vw) = self.canvas_cache_epoch();
        let cache_key = (vid, vw, pile_key);
        if let Some(cached) = self.canvas.pile_matches_cache.borrow().get(&cache_key) {
            return cached.clone();
        }
        let mut out: Vec<String> = Vec::new();
        if let Some(folder) = node.prop_str("folder") {
            let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
            for rel in self.files().keys() {
                if prefix.is_empty() || rel.starts_with(&prefix) {
                    out.push(rel.clone());
                }
            }
        } else if let Some(tag) = node.prop_str("tag") {
            let needle = tag.trim_start_matches('#').trim();
            if !needle.is_empty() {
                for (rel, raw) in self.files() {
                    if crate::lock::is_locked(raw) {
                        continue;
                    }
                    let text = self.note_text_for(rel);
                    if md::all_tags(text).iter().any(|t| t.eq_ignore_ascii_case(needle)) {
                        out.push(rel.clone());
                    }
                }
            }
        } else if let Some(q) = node.prop_str("query") {
            let needle = q.trim().to_lowercase();
            if !needle.is_empty() {
                for (rel, raw) in self.files() {
                    if rel.to_lowercase().contains(&needle)
                        || (!crate::lock::is_locked(raw) && self.note_text_for(rel).to_lowercase().contains(&needle))
                    {
                        out.push(rel.clone());
                    }
                }
            }
        }
        out.sort_by_key(|a| a.to_lowercase());
        let mut cache = self.canvas.pile_matches_cache.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(cache_key, out.clone());
        out
    }

    /// `"Deal out"`: lays a pile's matching notes in a horizontal row beside the pile (one undo step).
    pub fn canvas_deal_pile(&mut self, id: &str, _tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let Some(pile) = before.nodes.iter().find(|n| n.id == id && n.kind == "pile").cloned() else {
            return;
        };
        let matches = self.canvas_pile_matches(&pile);
        if matches.is_empty() {
            return;
        }
        let mut added = Vec::new();
        let mut cursor_x = (pile.x + pile.width + 36.0) as f32;
        let row_y = pile.y as f32;
        for rel in matches {
            let already = self.canvas.doc.as_ref().is_some_and(|doc| {
                doc.nodes
                    .iter()
                    .any(|n| n.prop_str("fromPile") == Some(id) && n.file.as_deref() == Some(rel.as_str()))
            });
            if already {
                continue;
            }
            let spot = self.canvas_free_spot([cursor_x, row_y], 280.0, 300.0);
            if let Some(doc) = &mut self.canvas.doc {
                let nid = next_node_id(doc, "n");
                let mut props = BTreeMap::new();
                props.insert("view".into(), serde_json::Value::String("preview".into()));
                props.insert("fromPile".into(), serde_json::Value::String(id.to_string()));
                doc.nodes.push(CanvasNode {
                    id: nid.clone(),
                    kind: "file".into(),
                    file: Some(rel),
                    x: spot[0].round() as f64,
                    y: spot[1].round() as f64,
                    width: 280.0,
                    height: 300.0,
                    props,
                    extra: BTreeMap::new(),
                });
                cursor_x = spot[0] + 304.0;
                added.push(nid);
            }
        }
        if !added.is_empty() {
            self.push_canvas_undo(before);
            self.canvas.selected = added;
            self.save_active_canvas();
        }
    }

    /// `"Gather"`: removes all cards dealt from pile `id` back into the pile (one undo step).
    pub fn canvas_gather_pile(&mut self, id: &str, _tx: &mut Tx) {
        if self.canvas.parse_error.is_some() {
            return;
        }
        let Some(before) = self.canvas.doc.clone() else { return };
        let has_dealt = before.nodes.iter().any(|n| n.prop_str("fromPile") == Some(id));
        if !has_dealt {
            return;
        }
        self.push_canvas_undo(before);
        if let Some(doc) = &mut self.canvas.doc {
            let doomed: HashSet<String> = doc
                .nodes
                .iter()
                .filter(|n| n.prop_str("fromPile") == Some(id))
                .map(|n| n.id.clone())
                .collect();
            doc.nodes.retain(|n| !doomed.contains(&n.id));
            doc.edges.retain(|e| !doomed.contains(&e.from) && !doomed.contains(&e.to));
            self.canvas.selected = vec![id.to_string()];
            refit_groups(doc);
        }
        self.save_active_canvas();
    }
}

/// Pushes overlapping non-group neighbour cards outward with `gutter` clearance after `anchor_id`
/// expands (e.g. switching from Preview to Map or Board). Cascades cleanly across displaced
/// neighbours and refits all groups; caller records `before` as a single undo step.
fn make_room_for_node(doc: &mut CanvasDoc, anchor_id: &str, gutter: f64) {
    let mut active = vec![anchor_id.to_string()];
    for _pass in 0..16 {
        let mut next_active = Vec::new();
        for src_id in &active {
            let Some(src) = doc.nodes.iter().find(|n| &n.id == src_id && n.kind != "group").cloned() else {
                continue;
            };
            let sx0 = src.x - gutter;
            let sy0 = src.y - gutter;
            let sx1 = src.x + src.width + gutter;
            let sy1 = src.y + src.height + gutter;
            let scx = src.x + src.width * 0.5;
            let scy = src.y + src.height * 0.5;
            for other in &mut doc.nodes {
                if other.kind == "group" || other.id == *src_id || other.id == anchor_id {
                    continue;
                }
                let ox0 = other.x;
                let oy0 = other.y;
                let ox1 = other.x + other.width;
                let oy1 = other.y + other.height;
                if ox1 <= sx0 || ox0 >= sx1 || oy1 <= sy0 || oy0 >= sy1 {
                    continue;
                }
                // Overlap detected: push along the least-invasive direction away from src.
                let push_right = (src.x + src.width + gutter) - other.x;
                let push_left = (other.x + other.width + gutter) - src.x;
                let push_down = (src.y + src.height + gutter) - other.y;
                let push_up = (other.y + other.height + gutter) - src.y;
                let ocx = other.x + other.width * 0.5;
                let ocy = other.y + other.height * 0.5;
                let dx_dir = if ocx >= scx { push_right } else { -push_left };
                let dy_dir = if ocy >= scy { push_down } else { -push_up };
                if dx_dir.abs() <= dy_dir.abs() * 1.25 {
                    other.x = (other.x + dx_dir).round();
                } else {
                    other.y = (other.y + dy_dir).round();
                }
                if !next_active.contains(&other.id) {
                    next_active.push(other.id.clone());
                }
            }
        }
        if next_active.is_empty() {
            break;
        }
        active = next_active;
    }
    refit_groups(doc);
}

fn reorder_layer_track(
    slots: &[usize],
    nodes: &[CanvasNode],
    targets: &HashSet<String>,
    op: CanvasLayerOp,
) -> Vec<usize> {
    let mut order: Vec<usize> = slots.to_vec();
    match op {
        CanvasLayerOp::ToBack => {
            let mut back = Vec::with_capacity(order.len());
            let mut rest = Vec::with_capacity(order.len());
            for idx in order {
                if targets.contains(&nodes[idx].id) {
                    back.push(idx);
                } else {
                    rest.push(idx);
                }
            }
            back.extend(rest);
            order = back;
        }
        CanvasLayerOp::ToFront => {
            let mut rest = Vec::with_capacity(order.len());
            let mut front = Vec::with_capacity(order.len());
            for idx in order {
                if targets.contains(&nodes[idx].id) {
                    front.push(idx);
                } else {
                    rest.push(idx);
                }
            }
            rest.extend(front);
            order = rest;
        }
        CanvasLayerOp::Backward => {
            for i in 1..order.len() {
                if targets.contains(&nodes[order[i]].id) && !targets.contains(&nodes[order[i - 1]].id) {
                    order.swap(i - 1, i);
                }
            }
        }
        CanvasLayerOp::Forward => {
            for i in (0..order.len().saturating_sub(1)).rev() {
                if targets.contains(&nodes[order[i]].id) && !targets.contains(&nodes[order[i + 1]].id) {
                    order.swap(i, i + 1);
                }
            }
        }
    }
    order
}

/// Pure z-order reorder across group and non-group paint tracks. Returns `None` when the visual
/// order is already unchanged.
fn reorder_canvas_nodes(
    nodes: &[CanvasNode],
    targets: &HashSet<String>,
    op: CanvasLayerOp,
) -> Option<Vec<CanvasNode>> {
    if nodes.len() < 2 || targets.is_empty() {
        return None;
    }
    let group_slots: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.kind == "group")
        .map(|(i, _)| i)
        .collect();
    let card_slots: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.kind != "group")
        .map(|(i, _)| i)
        .collect();
    let new_groups = reorder_layer_track(&group_slots, nodes, targets, op);
    let new_cards = reorder_layer_track(&card_slots, nodes, targets, op);
    if new_groups == group_slots && new_cards == card_slots {
        return None;
    }
    let mut out = nodes.to_vec();
    for (&slot, &src) in group_slots.iter().zip(new_groups.iter()) {
        out[slot] = nodes[src].clone();
    }
    for (&slot, &src) in card_slots.iter().zip(new_cards.iter()) {
        out[slot] = nodes[src].clone();
    }
    Some(out)
}
