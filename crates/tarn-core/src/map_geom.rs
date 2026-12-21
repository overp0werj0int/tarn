//! The geometry beside one map node: its fold ring, where its branches leave and land, its
//! `+N` pill, the room culling keeps for it, and the branch between two nodes. A node's place
//! carries the way its branches grow (`Place::dir`), and everything here follows it. Only this
//! file and `map_layout.rs` match on `Dir`; the rest of the map asks a `Place`, a `Branch` or
//! the `Laid`.

use std::hash::{Hash, Hasher};

/// Room past a node's growing side for its fold ring and count pill, in world points.
pub const FOLD_ROOM: f32 = 64.0;
/// How far a fold ring's hit box may reach back over its node (MAP-041).
pub const FOLD_HIT_BACK: f32 = 6.0;
/// An expanded node's fold ring: beside the middle of the node's growing side, just outside
/// its outline, where its branches leave (MAP-041). Its radius, and the gap between the node
/// and the ring, wide enough to clear the selection outline.
pub const FOLD_DOT_R: f32 = 7.0;
pub const FOLD_DOT_GAP: f32 = 6.0;

/// The stroke width of the branch into a node at `depth` and of the node's line: 2.5 under
/// the root, then towards 1.
pub fn line_width(depth: usize) -> f32 {
    1.0 + 3.0 / 2f32.powi(depth.min(30) as i32)
}

/// How tall the curly bracket along a label is, where branches grow down or up.
const BRACE_H: f32 = 12.0;
/// Shared smooth bend geometry used by curly brackets (`brace`) and vertical branch turns
/// (`Branch::segments`): reach along the vertical stem (`BEND_MAIN`), reach along the horizontal
/// crossbar (`BEND_CROSS`), and inner cubic handle ratio along the crossbar (`BEND_HANDLE`).
pub const BEND_MAIN: f32 = BRACE_H / 2.0;
pub const BEND_CROSS: f32 = 14.0;
pub const BEND_HANDLE: f32 = 0.4;

/// Single smooth corner-bend primitive from `stem` (on the stem leg) around right-angle `corner`
/// onto `bar` (on the crossbar leg).
pub fn smooth_bend(stem: [f32; 2], corner: [f32; 2], bar: [f32; 2]) -> [[f32; 2]; 4] {
    let c2 = [
        corner[0] + (bar[0] - corner[0]) * BEND_HANDLE,
        corner[1] + (bar[1] - corner[1]) * BEND_HANDLE,
    ];
    [stem, corner, c2, bar]
}

/// Mirror of [`smooth_bend`]: curves from `bar` (on the crossbar leg) around `corner` back onto
/// `stem` (on the stem leg).
pub fn smooth_bend_rev(bar: [f32; 2], corner: [f32; 2], stem: [f32; 2]) -> [[f32; 2]; 4] {
    let [p0, c1, c2, p3] = smooth_bend(stem, corner, bar);
    [p3, c2, c1, p0]
}

/// The room a node's line takes beside its label: the bracket's height where branches grow
/// `dir` down or up, else the underline's width. The root has no line.
pub fn line_room(depth: usize, dir: Dir) -> f32 {
    match depth {
        0 => 0.0,
        _ if dir.vertical() => BRACE_H,
        d => line_width(d),
    }
}

/// The way a node's branches grow: away from its parent, towards its children.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    Right,
    Left,
    Down,
    Up,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// What an arrow means on a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rel {
    Parent,
    /// The first child growing this way.
    Child(Dir),
    Prev,
    Next,
}

impl Dir {
    pub fn vertical(self) -> bool {
        matches!(self, Dir::Down | Dir::Up)
    }

    /// Opposite direction (from an isolated branch back toward its hidden parent).
    pub fn opposite(self) -> Dir {
        match self {
            Dir::Right => Dir::Left,
            Dir::Left => Dir::Right,
            Dir::Down => Dir::Up,
            Dir::Up => Dir::Down,
        }
    }

    /// The arrow along the branches goes to a child and the one against them to the parent.
    /// Across them, the arrow towards earlier siblings (up, or left in a vertical layout) is
    /// Prev and the other Next.
    pub fn rel(self, a: Arrow) -> Rel {
        match (self, a) {
            (Dir::Right, Arrow::Right) | (Dir::Left, Arrow::Left) | (Dir::Down, Arrow::Down) | (Dir::Up, Arrow::Up) => Rel::Child(self),
            (Dir::Right, Arrow::Left) | (Dir::Left, Arrow::Right) | (Dir::Down, Arrow::Up) | (Dir::Up, Arrow::Down) => Rel::Parent,
            (Dir::Right | Dir::Left, Arrow::Up) | (Dir::Down | Dir::Up, Arrow::Left) => Rel::Prev,
            (Dir::Right | Dir::Left, Arrow::Down) | (Dir::Down | Dir::Up, Arrow::Right) => Rel::Next,
        }
    }

    /// One step this way.
    pub fn unit(self) -> [f32; 2] {
        match self {
            Dir::Right => [1.0, 0.0],
            Dir::Left => [-1.0, 0.0],
            Dir::Down => [0.0, 1.0],
            Dir::Up => [0.0, -1.0],
        }
    }

    /// The axis the branches run along, 0 for x and 1 for y, and whether they run towards
    /// its greater end.
    pub fn axis(self) -> (usize, bool) {
        (self.vertical() as usize, matches!(self, Dir::Right | Dir::Down))
    }

    /// `[x0, y0, x1, y1]` from a span along the branches and one across them.
    pub fn rect([m0, m1]: [f32; 2], [c0, c1]: [f32; 2], vertical: bool) -> [f32; 4] {
        if vertical { [c0, m0, c1, m1] } else { [m0, c0, m1, c1] }
    }

    /// A bar from `from` running this way: `len` long and `thick` across, `[x, y, w, h]`.
    fn bar_from(self, [x, y]: [f32; 2], len: f32, thick: f32) -> [f32; 4] {
        let [ux, uy] = self.unit();
        if self.vertical() { [x - thick / 2.0, y + len * uy.min(0.0), thick, len] } else { [x + len * ux.min(0.0), y - thick / 2.0, len, thick] }
    }
}

/// A node's box in world points, and the way its branches grow. `h` is its content with the
/// padding to its line; the line takes `line_room` more. The line is an underline where
/// branches grow sideways. Where they grow down or up it is a curly bracket along the edge the
/// branch into the node comes to, over the label or under it, its point towards the branch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub depth: usize,
    pub dir: Dir,
}

impl Place {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    /// The node's line is a curly bracket.
    pub fn braced(&self) -> bool {
        self.depth > 0 && self.dir.vertical()
    }

    /// The line is over the label, not under it.
    pub fn overlined(&self) -> bool {
        self.depth > 0 && self.dir == Dir::Down
    }

    pub fn line_room(&self) -> f32 {
        line_room(self.depth, self.dir)
    }

    /// The top of the line, from the node's top.
    pub fn line_top(&self) -> f32 {
        if self.overlined() { 0.0 } else { self.h }
    }

    /// The middle of the underline's thickness.
    pub fn line_y(&self) -> f32 {
        self.y + self.line_top() + self.line_room() / 2.0
    }

    /// The content's top from the node's, and its height, with `pad` between it and the line.
    /// Content over its line keeps the padding in its height, and the root, with no line, has
    /// half of it above and half below.
    pub fn content(&self, pad: f32) -> (f32, f32) {
        if self.depth == 0 {
            (pad / 2.0, self.h - pad)
        } else if self.overlined() {
            (self.line_room() + pad, self.h - pad)
        } else {
            (0.0, self.h)
        }
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h + self.line_room()
    }

    /// The box with its line, `[x0, y0, x1, y1]`.
    pub fn rect(&self) -> [f32; 4] {
        [self.x, self.y, self.right(), self.bottom()]
    }

    /// The middle of side `d` of the box with its line. What sits beside a node is
    /// placed from here, out along `d`.
    pub fn side_mid(&self, d: Dir) -> [f32; 2] {
        match d {
            Dir::Right => [self.right(), self.y + self.h / 2.0],
            Dir::Left => [self.x, self.y + self.h / 2.0],
            Dir::Down => [self.x + self.w / 2.0, self.bottom()],
            Dir::Up => [self.x + self.w / 2.0, self.y],
        }
    }

    /// The point `by` out from the middle of side `d`.
    fn out(&self, d: Dir, by: f32) -> [f32; 2] {
        let ([x, y], [ux, uy]) = (self.side_mid(d), d.unit());
        [x + by * ux, y + by * uy]
    }

    /// The fold ring's centre on side `d`: beyond the middle of that side.
    pub fn ring(&self, d: Dir) -> [f32; 2] {
        self.out(d, FOLD_DOT_GAP + FOLD_DOT_R)
    }

    /// Where branches growing `d` leave the node: the ring's far edge.
    pub fn branch_start(&self, d: Dir) -> [f32; 2] {
        let ([x, y], [ux, uy]) = (self.ring(d), d.unit());
        [x + FOLD_DOT_R * ux, y + FOLD_DOT_R * uy]
    }

    /// Where the branch into this node lands.
    pub fn entry(&self) -> [f32; 2] {
        match self.dir {
            Dir::Right => [self.x, self.line_y()],
            Dir::Left => [self.right(), self.line_y()],
            Dir::Down => [self.x + self.w / 2.0, self.y],
            Dir::Up => [self.x + self.w / 2.0, self.bottom()],
        }
    }

    /// The far end of the underline, when the branch into this node runs on as it. None where
    /// the branch lands on the point of the node's bracket, which the node draws.
    pub fn underline_end(&self) -> Option<[f32; 2]> {
        match self.dir {
            Dir::Right => Some([self.right(), self.line_y()]),
            Dir::Left => Some([self.x, self.line_y()]),
            Dir::Down | Dir::Up => None,
        }
    }

    /// A `+N` pill of `size` in the ring's place on side `d`, `[x, y, w, h]`: it starts where
    /// the ring's near edge would be and is centred on the ring across.
    pub fn pill_box(&self, d: Dir, [w, h]: [f32; 2]) -> [f32; 4] {
        let (len, thick) = if d.vertical() { (h, w) } else { (w, h) };
        d.bar_from(self.out(d, FOLD_DOT_GAP), len, thick)
    }

    /// Small return-to-full-map icon button box `[x, y, w, h]` placed on the side opposite to
    /// the branch's expansion (`self.dir.opposite()`), `gap` points past that edge.
    pub fn branch_back_box(&self, side: f32, gap: f32) -> [f32; 4] {
        let back = self.dir.opposite();
        back.bar_from(self.out(back, gap), side, side)
    }

    /// What culling must keep to show the node, `[x0, y0, x1, y1]`: its box with `FOLD_ROOM`
    /// on its growing side for the ring and the pill.
    pub fn reach(&self) -> [f32; 4] {
        let ([x0, y0, x1, y1], [ux, uy]) = (self.rect(), self.dir.unit());
        [x0 + FOLD_ROOM * ux.min(0.0), y0 + FOLD_ROOM * uy.min(0.0), x1 + FOLD_ROOM * ux.max(0.0), y1 + FOLD_ROOM * uy.max(0.0)]
    }

    /// This place moved so its branch lands at `pt`.
    pub fn landed_at(self, pt: [f32; 2]) -> Place {
        let [ex, ey] = self.entry();
        Place { x: pt[0] - (ex - self.x), y: pt[1] - (ey - self.y), ..self }
    }

    /// Where a task's box `bx` wide sits in a node `room` wider for it, from the node's corner:
    /// always left of the label (`MAP-053`), with its hit target's `[lo, hi]` bounds staying off
    /// the label (and clear of the left fold ring's `FOLD_HIT_BACK` reach on `Dir::Left` nodes).
    pub fn task_slot(&self, pad_x: f32, room: f32, _bx: f32) -> (f32, [f32; 2]) {
        let lo = if self.dir == Dir::Left { FOLD_HIT_BACK.min(pad_x) } else { f32::NEG_INFINITY };
        (pad_x, [lo, pad_x + room])
    }

    /// The world x span of the `room` a task's box takes left of the label.
    pub fn task_span(&self, pad_x: f32, room: f32) -> [f32; 2] {
        [self.x + pad_x, self.x + pad_x + room]
    }

    /// The room left and right of the label in a node `room` wider for a task's box.
    pub fn label_pads(&self, pad_x: f32, room: f32) -> [f32; 2] {
        [pad_x + room, pad_x]
    }

    /// Where a menu opened on the node from the keyboard hangs: under it, and under its fold
    /// ring where that is below it.
    pub fn menu_at(&self) -> [f32; 2] {
        let clear = if self.dir == Dir::Down { FOLD_DOT_GAP + 2.0 * FOLD_DOT_R } else { FOLD_HIT_BACK };
        [self.x, self.bottom() + clear + 4.0]
    }

    /// The node's span along the axis its siblings stack on, line included: top to bottom
    /// where branches grow sideways, left to right where they grow down or up. It increases in
    /// document order.
    pub fn cross(&self) -> [f32; 2] {
        if self.dir.vertical() { [self.x, self.right()] } else { [self.y, self.bottom()] }
    }

    /// The node's span along the axis its branches grow on.
    pub fn main(&self) -> [f32; 2] {
        if self.dir.vertical() { [self.y, self.bottom()] } else { [self.x, self.right()] }
    }

    /// World point `w` as `(main, cross)` on this node's axes.
    pub fn along(&self, [x, y]: [f32; 2]) -> (f32, f32) {
        if self.dir.vertical() { (y, x) } else { (x, y) }
    }

    /// A bar as long as the node, `thick` wide, starting at `c` across, `[x, y, w, h]`.
    pub fn bar(&self, c: f32, thick: f32) -> [f32; 4] {
        if self.dir.vertical() { [c, self.y, thick, self.bottom() - self.y] } else { [self.x, c, self.w, thick] }
    }

    /// The stub of a branch a Child drop shows, `len` long and `thick` wide, out of the growing
    /// side: `[x, y, w, h]` from the corner of the node's box grown by `pad` all round. It
    /// leaves the frame at the underline of a node that has one.
    pub fn child_stub(&self, len: f32, thick: f32, pad: f32) -> [f32; 4] {
        let framed = Place { x: 0.0, y: 0.0, w: self.w + 2.0 * pad, h: self.h + 2.0 * pad, ..*self };
        let [x, y] = framed.side_mid(self.dir);
        let from = if self.dir.vertical() || self.depth == 0 { [x, y] } else { [x, self.line_y() - self.y + pad] };
        self.dir.bar_from(from, len, thick)
    }
}

/// One branch: from the parent's ring edge to `to` (where the straight arm starts outside the
/// child's selection outline), through `entry` (the child's box edge) and on along its underline.
#[derive(Clone, Copy, Debug)]
pub struct Branch {
    pub from: [f32; 2],
    pub to: [f32; 2],
    /// Where the branch meets the child's box (underline start or curly bracket tip).
    pub entry: [f32; 2],
    /// The far end of the straight segment from `to`, where the branch draws it.
    pub end: Option<[f32; 2]>,
    pub dir: Dir,
    pub lw: f32,
}

/// One piece of a branch path from `from` to `to`.
#[derive(Clone, Copy, Debug)]
pub enum BranchSeg {
    Line([f32; 2], [f32; 2]),
    Cubic([[f32; 2]; 4]),
}

impl BranchSeg {
    pub fn map(self, mut f: impl FnMut([f32; 2]) -> [f32; 2]) -> Self {
        match self {
            BranchSeg::Line(a, b) => BranchSeg::Line(f(a), f(b)),
            BranchSeg::Cubic([a, c1, c2, z]) => BranchSeg::Cubic([f(a), f(c1), f(c2), f(z)]),
        }
    }
}

impl Branch {
    /// Piecewise path from `from` to `to`: horizontal layouts use a single smooth cubic Bézier
    /// fanning from the fold ring into the straight arm — keeping the classic symmetric S-curve
    /// (`h = 0.5`) on normal nodes and smoothly pulling the leaf-side handle back up to `1.0`
    /// when `cross_len > main_len` (tall cards/tables) so the bend straightening into the leaf
    /// stays round (~4× larger radius) while keeping a flowing diagonal sweep; vertical layouts
    /// use the shared `smooth_bend` / `smooth_bend_rev` brace curvature.
    pub fn segments(&self) -> Vec<BranchSeg> {
        let (a, z) = (self.from, self.to);
        let (k, fwd) = self.dir.axis();
        let j = 1 - k;
        let sm = if fwd { 1.0 } else { -1.0 };
        let (m0, m1) = (a[k], z[k]);
        let (c0, c1) = (a[j], z[j]);
        let main_len = (m1 - m0) * sm;
        let dc = c1 - c0;
        let cross_len = dc.abs();
        if cross_len < 0.5 || main_len < 0.5 {
            return vec![BranchSeg::Line(a, z)];
        }
        let sc = dc.signum();
        let pt = |m: f32, c: f32| if k == 0 { [m, c] } else { [c, m] };
        if !self.dir.vertical() {
            let ratio = cross_len / main_len;
            let extra = ((ratio - 1.0) / 2.5).clamp(0.0, 1.0);
            let h1 = 0.5;
            let h2 = 0.5 + 0.5 * extra;
            let c1_pt = pt(m0 + sm * main_len * h1, c0);
            let c2_pt = pt(m1 - sm * main_len * h2, c1);
            return vec![BranchSeg::Cubic([a, c1_pt, c2_pt, z])];
        }
        let mid_m = (m0 + m1) / 2.0;
        let rm = BEND_MAIN.min(main_len / 2.0);
        let p1 = pt(mid_m - sm * rm, c0);
        let p4 = pt(mid_m + sm * rm, c1);
        let mut out = Vec::with_capacity(5);
        if main_len / 2.0 - rm > 0.25 {
            out.push(BranchSeg::Line(a, p1));
        }
        if cross_len < 2.0 * BEND_MAIN {
            out.push(BranchSeg::Cubic([p1, pt(mid_m, c0), pt(mid_m, c1), p4]));
        } else {
            let rc = BEND_CROSS.min(cross_len / 2.0);
            let p2 = pt(mid_m, c0 + sc * rc);
            let p3 = pt(mid_m, c1 - sc * rc);
            out.push(BranchSeg::Cubic(smooth_bend(p1, pt(mid_m, c0), p2)));
            if cross_len - 2.0 * rc > 0.25 {
                out.push(BranchSeg::Line(p2, p3));
            }
            out.push(BranchSeg::Cubic(smooth_bend_rev(p3, pt(mid_m, c1), p4)));
        }
        if main_len / 2.0 - rm > 0.25 {
            out.push(BranchSeg::Line(p4, z));
        }
        out
    }

    /// The box round the curve and the underline to `end`, `[x0, y0, x1, y1]`: widened by the
    /// stroke across the branch, and at least a point each way.
    pub fn bbox(&self, end: Option<[f32; 2]>) -> [f32; 4] {
        let pts = [self.from, self.to, end.unwrap_or(self.to)];
        let lo = |k: usize| pts.iter().map(|p| p[k]).fold(f32::MAX, f32::min);
        let hi = |k: usize| pts.iter().map(|p| p[k]).fold(f32::MIN, f32::max);
        let [wx, wy] = if self.dir.vertical() { [self.lw, 0.0] } else { [0.0, self.lw] };
        let (x0, y0) = (lo(0) - wx, lo(1) - wy);
        [x0, y0, (hi(0) + wx).max(x0 + 1.0), (hi(1) + wy).max(y0 + 1.0)]
    }

    /// What a drawing of this branch in `color` depends on, wherever the branch sits: its
    /// shape from its box's corner, its direction, its width and the colour.
    pub fn hash(&self, end: Option<[f32; 2]>, color: impl Hash) -> u64 {
        let [x0, y0, ..] = self.bbox(end);
        let rel = |[x, y]: [f32; 2]| [(x - x0).to_bits(), (y - y0).to_bits()];
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.dir, rel(self.from), rel(self.to), end.map(rel), self.lw.to_bits(), color).hash(&mut h);
        h.finish()
    }
}
