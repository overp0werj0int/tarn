//! A tab's folds (MAP-041): which nodes show nothing below them. Both's root folds a side at
//! a time (MAP-088), so it can also have one side folded and the other open.

use std::collections::HashSet;
use std::ops::Range;

use crate::map::{Layout, NodeId, ROOT, Tree};
use crate::map_geom::Dir;

/// What node leaves one side of a node: the way its branches grow and the nodes they hold, all
/// the way down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    pub dir: Dir,
    pub nodes: Range<usize>,
}

/// The root's sides, folded or not. Only Both's root has a second, and only when it has branches
/// for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    pub first: Side,
    pub second: Option<Side>,
}

impl Sides {
    pub fn each(&self) -> impl Iterator<Item = &Side> {
        std::iter::once(&self.first).chain(&self.second)
    }

    /// The way node `i`'s side of the root grows, None for the root.
    pub fn way(&self, i: usize) -> Option<Dir> {
        self.each().find(|s| s.nodes.contains(&i)).map(|s| s.dir)
    }

    /// Nodes `a` and `b` grow the same way: neither is across Both's root from the other.
    pub fn same(&self, a: usize, b: usize) -> bool {
        self.way(a) == self.way(b)
    }

    /// The side across the root from `d`.
    pub fn other(&self, d: Dir) -> Option<Dir> {
        self.second.as_ref()?;
        self.each().map(|s| s.dir).find(|&s| s != d)
    }
}

/// The direction the root's primary branches grow for `l`.
pub fn root_dir(l: Layout) -> Dir {
    match l {
        Layout::Right | Layout::Both => Dir::Right,
        Layout::Left => Dir::Left,
        Layout::Down => Dir::Down,
        Layout::Up => Dir::Up,
    }
}

/// How many of the root's children grow right in Both; the rest grow left. The split that
/// best balances the leaves either side, counted in the whole tree so that a fold never moves
/// a branch across the root. A tie puts the extra branch on the right.
fn both_split(t: &Tree) -> usize {
    let kids = &t.nodes[ROOT].children;
    let leaves = |c: usize| t.nodes[c..t.nodes[c].end].iter().filter(|n| n.children.is_empty()).count() as i64;
    let weights: Vec<i64> = kids.iter().map(|&c| leaves(c)).collect();
    let total: i64 = weights.iter().sum();
    let mut before = 0;
    let mut best = (i64::MAX, 0);
    for k in 0..=kids.len() {
        let off = (2 * before - total).abs();
        if off <= best.0 {
            best = (off, k);
        }
        before += weights.get(k).copied().unwrap_or(0);
    }
    best.1
}

/// The sides of `t`'s root in the layout its note names. Both's root grows its first children
/// right and the rest left.
pub fn sides(t: &Tree) -> Sides {
    let all = Side { dir: root_dir(t.opts.layout), nodes: 1..t.nodes.len() };
    let left = (t.opts.layout == Layout::Both).then(|| both_split(t)).and_then(|k| t.nodes[ROOT].children.get(k));
    match left {
        Some(&k) => Sides { first: Side { nodes: 1..k, ..all.clone() }, second: Some(Side { dir: Dir::Left, nodes: k..all.nodes.end }) },
        None => Sides { first: all, second: None },
    }
}

#[derive(Clone, Debug, Default)]
pub struct Folds {
    /// Nodes with everything below them folded. Both's root is here when both sides are.
    whole: HashSet<NodeId>,
    /// The one side of Both's root folded alone. It says nothing about a root with one side.
    side: Option<Dir>,
}

impl FromIterator<NodeId> for Folds {
    fn from_iter<I: IntoIterator<Item = NodeId>>(ids: I) -> Folds {
        Folds { whole: ids.into_iter().collect(), side: None }
    }
}

impl Folds {
    /// Nothing below node `id` shows.
    pub fn whole(&self, id: NodeId) -> bool {
        self.whole.contains(&id)
    }

    /// The side of a two-sided root that is folded alone.
    pub fn side(&self, sides: &Sides) -> Option<Dir> {
        self.side.filter(|_| sides.second.is_some())
    }

    pub fn is_empty(&self) -> bool {
        self.whole.is_empty() && self.side.is_none()
    }

    pub fn clear(&mut self) {
        *self = Folds::default();
    }

    /// Folds node `i` or opens it: the branches growing `d` where it has another side, else all
    /// of it. Whether anything changed.
    pub fn set(&mut self, t: &Tree, sides: &Sides, i: usize, d: Option<Dir>, fold: bool) -> bool {
        let id = t.nodes[i].id;
        let pair = d.filter(|_| i == ROOT).and_then(|d| Some((d, sides.other(d)?)));
        let Some((d, other)) = pair else {
            let half = i == ROOT && self.side.take().is_some();
            return (if fold { self.whole.insert(id) } else { self.whole.remove(&id) }) || half;
        };
        let was = (self.whole(id), self.side);
        if !fold {
            let half = self.whole.remove(&id).then_some(other);
            self.side = half.or(self.side.filter(|&s| s != d));
        } else if self.side == Some(other) {
            self.side = None;
            self.whole.insert(id);
        } else if !self.whole(id) {
            self.side = Some(d);
        }
        was != (self.whole(id), self.side)
    }

    /// Node `i`'s parent is folded, or the side of the root it is on.
    pub fn hides(&self, t: &Tree, sides: &Sides, i: usize) -> bool {
        let Some(p) = t.nodes[i].parent else { return false };
        self.whole(t.nodes[p].id) || (p == ROOT && self.side(sides).is_some_and(|d| sides.way(i) == Some(d)))
    }

    /// Opens what hides node `i`. Whether anything did. A root with one side forgets the side
    /// it had folded, so the layout's way back to two shows both.
    pub fn open_to(&mut self, t: &Tree, i: usize) -> bool {
        let sides = &sides(t);
        self.side = self.side(sides);
        let mut opened = false;
        let mut a = i;
        while let Some(p) = t.nodes[a].parent {
            opened |= self.set(t, sides, p, sides.way(a), false);
            a = p;
        }
        opened
    }

    /// The folds after a change turned `old` into `t`, where `to` says which node a node became,
    /// None when it has gone, and `sel` is the node now selected.
    pub fn follow(&mut self, old: &Tree, t: &Tree, sel: usize, to: impl Fn(NodeId) -> Option<NodeId>) {
        let shut = |id: &NodeId| t.find(*id).is_some_and(|i| !t.nodes[i].children.is_empty());
        self.whole = std::mem::take(&mut self.whole).into_iter().filter_map(&to).filter(shut).collect();
        self.keep_shown(old, t, sel, to);
    }

    /// After a change turned `old` into `t`: a root that lost a side opens the other, and a
    /// folded side opens when it now holds node `sel`, or a branch that showed has come to it
    /// as the two sides balance again. Whether anything opened.
    pub fn keep_shown(&mut self, old: &Tree, t: &Tree, sel: usize, to: impl Fn(NodeId) -> Option<NodeId>) -> bool {
        let Some(d) = self.side else { return false };
        let (was, now) = (sides(old), sides(t));
        let shown = old.nodes[ROOT].children.iter().filter(|&&c| was.way(c) != Some(d));
        let mut still = shown.filter_map(|&c| t.find(to(old.nodes[c].id)?)).chain([sel]);
        self.side = self.side(&now).filter(|_| !still.any(|i| now.way(i) == Some(d)));
        self.side.is_none()
    }
}
