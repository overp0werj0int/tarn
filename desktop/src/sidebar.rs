//! The sidebar's two lists as state: which one is folded and where the handle between them
//! sits, which tab is active after a close, and a tab dragged to a new place
//! (`docs/reader-writer/behavior/sidebar.md`, SB-20, SB-21, SB-33 to SB-47). Pure, with no
//! drawing: `ui::sidebar` draws from it.

use serde::{Deserialize, Serialize};

/// One of the sidebar's two lists: the Open shelf above, the vault below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Section {
    Shelf,
    Vault,
}

/// How notes inside each folder of the sidebar tree are ordered (`P-SIDE-03`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteSort {
    #[default]
    Name,
    Modified,
    Created,
}

impl NoteSort {
    /// Display label used in the compact sidebar sort trigger and sort menu.
    pub const fn label(self) -> &'static str {
        match self {
            NoteSort::Name => "A–Z",
            NoteSort::Modified => "Modified",
            NoteSort::Created => "Created",
        }
    }

    /// True when `self` is the default alphabetical order (`skip_serializing_if` helper).
    pub const fn is_default(&self) -> bool {
        matches!(self, NoteSort::Name)
    }
}

/// What `state.json` keeps of the sidebar, once for the app (SB-46, SB-47).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// The folded section. One field, so both cannot be folded at once (SB-40).
    pub folded: Option<Section>,
    /// The shelf's height after a handle drag, in points. None: the shelf fits its tabs (SB-35).
    pub shelf_h: Option<f32>,
}

impl Layout {
    /// Folds `s`, or unfolds it when it is folded. Folding one unfolds the other (SB-39, SB-40).
    #[allow(dead_code)]
    pub fn toggle(&mut self, s: Section) {
        self.folded = if self.folded == Some(s) { None } else { Some(s) };
    }

    /// Unfolds `s` if it is folded (SB-111).
    pub fn unfold(&mut self, s: Section) {
        if self.folded == Some(s) {
            self.folded = None;
        }
    }
}

/// The shelf's height in `room`, the height the shelf and the vault share. A stored height
/// wins; without one the shelf fits its tabs (`fit`) up to half the room (SB-35). Then the
/// shelf keeps `min_shelf` and the vault `min_vault` (SB-36). A room too short for both gives
/// the shelf what the vault leaves, down to nothing, so the vault's label stays (SB-132). The
/// stored height is never written back: a taller window puts the handle back.
#[allow(dead_code)]
pub fn split(stored: Option<f32>, room: f32, fit: f32, min_shelf: f32, min_vault: f32) -> f32 {
    stored.unwrap_or(fit.min(room / 2.0)).max(min_shelf).min((room - min_vault).max(0.0))
}

/// Which tab is active after the active one, at `i`, closed with `len` tabs left: the one
/// above it, or the one below when it was first (SB-20). None when no tab is left.
pub fn next_active(i: usize, len: usize) -> Option<usize> {
    (len > 0).then(|| i.saturating_sub(1).min(len - 1))
}

/// Points the pointer travels before a press on a tab lifts it: Rune's click slop, so a
/// press that does not lift is a click (SB-21).
const SLOP: f32 = 4.0;

/// A tab held by the pointer, ported from rune-kit's `shell/reorder.rs`. A press, then past
/// `SLOP` a lift that carries it from its place `from` to `to`, `dy` from the press, tabs
/// `pitch` apart. `len` is how many tabs the shelf had at the press: a drag over a shelf whose
/// tabs changed since is stale. `lead` is how far its place moved up at the lift, when the
/// outline above it folded back (SB-22).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reorder {
    from: usize,
    to: usize,
    dy: f32,
    pitch: f32,
    lifted: bool,
    len: usize,
    lead: f32,
}

impl Reorder {
    /// The pointer went down on tab `from` of `len`, tabs `pitch` apart.
    pub fn press(from: usize, len: usize, pitch: f32) -> Self {
        Reorder { from, to: from, dy: 0.0, pitch: pitch.max(1.0), lifted: false, len, lead: 0.0 }
    }

    /// The pointer moved `dy` since the press. Past the slop the tab lifts, and stays lifted.
    pub fn drag(&mut self, dy: f32) {
        self.lifted |= dy.abs() >= SLOP;
        if !self.lifted {
            return;
        }
        self.dy = dy;
        let to = self.from as f32 + ((dy + self.lead) / self.pitch).round();
        self.to = to.clamp(0.0, self.len.saturating_sub(1) as f32) as usize;
    }

    /// The lifted tab's place moved up `by`, as an outline above it folded back: it stays under
    /// the pointer (SB-22).
    pub fn lead(&mut self, by: f32) {
        self.lead = by;
        self.drag(self.dy);
    }

    /// The lifted tab, by its place before the drag.
    pub fn lifted(&self) -> Option<usize> {
        self.lifted.then_some(self.from)
    }

    /// How many tabs the shelf had at the press.
    pub fn len(&self) -> usize {
        self.len
    }

    /// How far tab `i` sits from its place: the lifted tab with the pointer, and the tabs
    /// between its place and its target a step toward the gap it left.
    pub fn shift(&self, i: usize) -> f32 {
        let Reorder { from, to, dy, pitch, lifted, lead, .. } = *self;
        if !lifted {
            0.0
        } else if i == from {
            dy + lead
        } else if from < i && i <= to {
            -pitch
        } else if to <= i && i < from {
            pitch
        } else {
            0.0
        }
    }

    /// The drop: `(from, to)` when the tab lifted and lands somewhere new.
    pub fn end(self) -> Option<(usize, usize)> {
        (self.lifted && self.from != self.to).then_some((self.from, self.to))
    }
}

/// Moves the item at `from` to `to`, the others keeping their order.
pub fn move_tab<T>(tabs: &mut Vec<T>, from: usize, to: usize) {
    if from < tabs.len() && to < tabs.len() {
        let t = tabs.remove(from);
        tabs.insert(to, t);
    }
}
