//! Tarn's state and the actions that change it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::{FileDialogOptions, TextEdit, Tx};

use crate::layer::Layer;
use crate::md::{self, Names};
use crate::store::{self, Persist, Session, Settings, VaultRef};
use crate::vault::{self, Op, Scope, Vault, Writer};

/// The window width from which the outline docks beside the page; below it, it opens over
/// the page (RD-40, WR-96).
pub const OUTLINE_DOCK_W: f32 = 1100.0;
/// The window width from which the sidebar docks beside the page; below it, its button opens it
/// over the page.
pub const SIDEBAR_DOCK_W: f32 = 680.0;

/// A panel that opens over the page as a drawer in a window too narrow to show it beside the
/// page. One at a time, never with the find bar, and for this session only, so a narrow window
/// never opens with the page covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawer {
    Outline,
    Sidebar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Welcome,
    Vault,
    /// Live native Rune component gallery (`tarn --components`, `P-ENG-08`).
    Components,
}

/// Interactive state for the live Rune component gallery (`ui/gallery.rs`).
pub struct GalleryState {
    pub search: TextEdit,
    pub input_text: TextEdit,
    pub switch_on: bool,
    pub checkbox_on: bool,
    pub toggle_active: bool,
    pub seg_idx: usize,
    pub choice_idx: usize,
    pub stepper_val: i32,
    pub show_toast: bool,
    pub press_count: usize,
    pub tag_removed: bool,
}

impl Default for GalleryState {
    fn default() -> Self {
        Self {
            search: TextEdit::new(""),
            input_text: TextEdit::new("Design tokens v2"),
            switch_on: true,
            checkbox_on: true,
            toggle_active: true,
            seg_idx: 0,
            choice_idx: 0,
            stepper_val: 16,
            show_toast: true,
            press_count: 0,
            tag_removed: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Source,
    /// Typora-style live WYSIWYM editing mode.
    Edit,
    Preview,
    /// The note as a mind map (decision 0014).
    Map,
    /// The note as a kanban board (decision 0015).
    Board,
}

impl Mode {
    /// The mode `state.json` names; anything unknown is the source (MAP-064, BRD-029).
    pub fn from_id(id: &str) -> Mode {
        match id {
            "edit" => Mode::Edit,
            "preview" => Mode::Preview,
            "map" => Mode::Map,
            "board" => Mode::Board,
            _ => Mode::Source,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Mode::Source => "source",
            Mode::Edit => "edit",
            Mode::Preview => "preview",
            Mode::Map => "map",
            Mode::Board => "board",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PalMode {
    All,
    Files,
    Commands,
    Headings,
    Tasks,
    Tags,
    MoveFolder,
    CanvasInsert,
}

impl PalMode {
    /// The six inline scope pills in display order (`All | Notes | Commands | Headings | Tasks | Tags`).
    pub const SCOPES: [PalMode; 6] = [
        PalMode::All,
        PalMode::Files,
        PalMode::Commands,
        PalMode::Headings,
        PalMode::Tasks,
        PalMode::Tags,
    ];

    /// Cycles through the six inline scope pills (`All` ↔ `Notes` ↔ `Commands` ↔ `Headings` ↔ `Tasks` ↔ `Tags`).
    pub fn cycle(self, dir: i8) -> Self {
        let Some(pos) = Self::SCOPES.iter().position(|&m| m == self) else { return self };
        let len = Self::SCOPES.len();
        let next = if dir >= 0 { (pos + 1) % len } else { (pos + len - 1) % len };
        Self::SCOPES[next]
    }

    /// Position in the 6-scope pill strip (`None` for `MoveFolder`).
    pub fn cycle_index(self) -> Option<usize> {
        Self::SCOPES.iter().position(|&m| m == self)
    }

    pub const fn label(self) -> &'static str {
        match self {
            PalMode::All => "All",
            PalMode::Files => "Notes",
            PalMode::Commands => "Commands",
            PalMode::Headings => "Headings",
            PalMode::Tasks => "Tasks",
            PalMode::Tags => "Tags",
            PalMode::MoveFolder => "Move",
            PalMode::CanvasInsert => "Insert",
        }
    }

    pub const fn pill_key(self) -> &'static str {
        match self {
            PalMode::All => "pal-scope-all",
            PalMode::Files => "pal-scope-notes",
            PalMode::Commands => "pal-scope-commands",
            PalMode::Headings => "pal-scope-headings",
            PalMode::Tasks => "pal-scope-tasks",
            PalMode::Tags => "pal-scope-tags",
            PalMode::MoveFolder => "pal-scope-move",
            PalMode::CanvasInsert => "pal-scope-canvas-insert",
        }
    }
}

pub struct Palette {
    pub mode: PalMode,
    pub q: TextEdit,
    pub idx: usize,
    /// Target note path when `mode == PalMode::MoveFolder`.
    pub move_path: Option<String>,
    /// Slide direction for scope switches (`-1` = left, `1` = right, `0` = initial open).
    pub slide_dir: i8,
    /// Input source of the most recent scope switch (keyboard switches instantly; pointer slides).
    pub slide_source: crate::motion::InputSource,
    /// Monotonic counter incremented on each scope switch so the results pane transitions cleanly.
    pub mode_gen: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sec {
    Appearance,
    Editor,
    Files,
    Sync,
    Mcp,
    Keys,
}

/// Which typeface slot is currently expanded in Settings' system font picker (`P-MD-08`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontSlot {
    Preview,
    Editor,
}

pub const SECS: [(Sec, &str); 6] = [
    (Sec::Appearance, "Appearance"),
    (Sec::Editor, "Editor"),
    (Sec::Files, "Files & links"),
    (Sec::Sync, "Sync & backup"),
    (Sec::Mcp, "MCP"),
    (Sec::Keys, "Shortcuts"),
];

#[derive(Clone, Debug, PartialEq)]
pub enum SyncStatus {
    Idle,
    Testing { msg: String },
    Error { msg: String, missing: Vec<String> },
    Ok { msg: String },
}

/// Where to put the caret after opening a note.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sel {
    pub start: usize,
    pub end: usize,
    pub line: Option<usize>,
    pub force_source: bool,
}

/// Kind of active workspace tab (`P-ATT-01`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabKind {
    /// A Markdown note in the open vault.
    Note(String),
    /// A `.canvas` file in `Canvases/`.
    Canvas(String),
    /// The live Attachments Gallery Tab for `attachments/`.
    Attachments,
}

/// A tab of the Open shelf: a note of the open folder, a canvas, the vault's Attachments Gallery Tab,
/// or in Note mode a note opened as a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Shelved {
    Tab(String),
    Canvas(String),
    Attachments,
    File(PathBuf),
}

impl Shelved {
    /// The tab's element key, with `|` for `/` as the tree's rows have it.
    pub fn key(&self) -> String {
        match self {
            Shelved::Tab(p) | Shelved::Canvas(p) => crate::folders::row_key("tab", p),
            Shelved::Attachments => "tab:attachments".to_string(),
            Shelved::File(f) => crate::folders::row_key("note", &f.to_string_lossy()),
        }
    }
}

/// Stable per-heading identity for Outline collapse state (`P-SIDE-02`), surviving edits above
/// the heading while distinguishing duplicate titles at the same level by occurrence ordinal.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct OutlineKey {
    pub level: usize,
    pub text: String,
    pub nth: usize,
}

/// One visible heading row in the Outline `Contents` list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineRow {
    /// Index into `md::headings(doc)`.
    pub head_idx: usize,
    pub level: usize,
    pub line: usize,
    pub key: OutlineKey,
    pub has_children: bool,
    pub collapsed: bool,
    /// `head_idx` of the nearest visible enclosing heading, for `Left` arrow navigation.
    pub parent_head_idx: Option<usize>,
    /// `head_idx` of the first visible child heading when expanded, for `Right` arrow navigation.
    pub first_child_head_idx: Option<usize>,
}

/// One visible column jump entry in the Outline `Columns` list when viewing a Kanban board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineBoardCol {
    /// Index into `md::headings(doc)` for `ol-{head_idx}` stability, falling back to column index.
    pub head_idx: usize,
    pub col_id: u64,
    pub line: usize,
    pub title: String,
    pub branch: usize,
    pub card_count: usize,
    pub folded: bool,
    pub active: bool,
}

/// Projects `heads` (H1..H4) into visible Outline rows given a live filter `query` and the active
/// tab's `collapsed` heading set (`P-SIDE-02`).
///
/// While `query` is empty, descendants of any collapsed heading are hidden and each parent row
/// exposes its `has_children` / `collapsed` state and parent/first-child links for `Left`/`Right`
/// keyboard navigation. While `query` is non-empty, every matching H1..H4 heading is shown
/// directly (regardless of collapse state) so filtering finds headings inside collapsed groups
/// without mutating per-tab collapse state.
pub fn project_outline_rows(
    heads: &[md::Heading],
    query: &str,
    collapsed: &HashSet<OutlineKey>,
) -> Vec<OutlineRow> {
    let shown: Vec<usize> = (0..heads.len()).filter(|&i| heads[i].level <= 4).collect();
    if shown.is_empty() {
        return Vec::new();
    }
    let mut counts: HashMap<(usize, &str), usize> = HashMap::new();
    let keys: Vec<OutlineKey> = shown
        .iter()
        .map(|&i| {
            let h = &heads[i];
            let entry = counts.entry((h.level, h.text.as_str())).or_insert(0);
            let nth = *entry;
            *entry += 1;
            OutlineKey { level: h.level, text: h.text.clone(), nth }
        })
        .collect();
    let mut parents: Vec<Option<usize>> = vec![None; shown.len()];
    let mut stack: Vec<usize> = Vec::new();
    for s_idx in 0..shown.len() {
        let lv = heads[shown[s_idx]].level;
        while let Some(&top) = stack.last() {
            if heads[shown[top]].level < lv {
                break;
            }
            stack.pop();
        }
        parents[s_idx] = stack.last().copied();
        stack.push(s_idx);
    }
    let has_children: Vec<bool> = (0..shown.len())
        .map(|s_idx| {
            shown
                .get(s_idx + 1)
                .is_some_and(|&next| heads[next].level > heads[shown[s_idx]].level)
        })
        .collect();

    let q = query.trim().to_ascii_lowercase();
    if !q.is_empty() {
        let mut out = Vec::new();
        for (s_idx, &head_idx) in shown.iter().enumerate() {
            let h = &heads[head_idx];
            let label = if h.text.is_empty() { "Untitled" } else { h.text.as_str() };
            if label.to_ascii_lowercase().contains(&q) {
                out.push(OutlineRow {
                    head_idx,
                    level: h.level,
                    line: h.line,
                    key: keys[s_idx].clone(),
                    has_children: false,
                    collapsed: false,
                    parent_head_idx: None,
                    first_child_head_idx: None,
                });
            }
        }
        return out;
    }

    let mut is_collapsed = vec![false; shown.len()];
    let mut visible = vec![true; shown.len()];
    for s_idx in 0..shown.len() {
        is_collapsed[s_idx] = has_children[s_idx] && collapsed.contains(&keys[s_idx]);
        if let Some(p) = parents[s_idx]
            && (!visible[p] || is_collapsed[p])
        {
            visible[s_idx] = false;
        }
    }

    let mut out = Vec::new();
    for (s_idx, &head_idx) in shown.iter().enumerate() {
        if !visible[s_idx] {
            continue;
        }
        let h = &heads[head_idx];
        let first_child_head_idx = if has_children[s_idx] && !is_collapsed[s_idx] {
            shown.get(s_idx + 1).copied()
        } else {
            None
        };
        out.push(OutlineRow {
            head_idx,
            level: h.level,
            line: h.line,
            key: keys[s_idx].clone(),
            has_children: has_children[s_idx],
            collapsed: is_collapsed[s_idx],
            parent_head_idx: parents[s_idx].map(|p| shown[p]),
            first_child_head_idx,
        });
    }
    out
}

/// Which screen edge hosts a floating Zen-mode hover panel (`P-ZEN-01`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZenEdge {
    Left,
    #[allow(dead_code)]
    Right,
}

/// Returns whether window point `(x, y)` lies inside `edge`'s `14 pt` vertical hot band
/// (`titlebar_h + 8` down to top `45%` of remaining viewport height, clamped `140..360 pt`).
pub fn point_in_zen_band(edge: ZenEdge, (x, y): (f32, f32), vw: f32, vh: f32) -> bool {
    let (top, h) = crate::ui::tokens::size::zen_edge_band(vh);
    if y < top || y > top + h {
        return false;
    }
    let w = crate::ui::tokens::size::ZEN_EDGE_W;
    match edge {
        ZenEdge::Left => x >= 0.0 && x <= w,
        ZenEdge::Right => x >= (vw - w).max(0.0) && x <= vw,
    }
}

/// Finite state machine governing Zen-mode edge hover zones (`P-ZEN-01`):
/// - `120 ms` dwell inside a `14 pt` edge hot band before opening
/// - `600 ms` post-keystroke suppression window (typing lock)
/// - Suppression while any mouse button is held or any modal/menu layer is open
/// - `160 ms` leave grace once the pointer exits both the hot band and the open panel
/// - Mutual exclusion across `zen-actions`, `ZenEdge::Left`, and `ZenEdge::Right`
/// - `Esc` dismissal suppresses immediate re-open until the pointer leaves the hot band
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ZenHover {
    /// Currently open floating edge panel (at most one — enforces Left/Right mutual exclusion).
    pub open: Option<ZenEdge>,
    /// Hot band currently containing the pointer, if any.
    pub in_band: Option<ZenEdge>,
    /// Open floating panel currently containing the pointer, if any.
    pub in_panel: Option<ZenEdge>,
    /// Pending dwell start `(edge, started_at)` while pointer rests inside a hot band.
    pub dwell: Option<(ZenEdge, f64)>,
    /// Timestamp when the pointer left both the open edge's hot band and its panel.
    pub leave_since: Option<f64>,
    /// Timestamp of the last typed keystroke (for the `600 ms` typing lock).
    pub last_key_at: Option<f64>,
    /// Whether any mouse button is currently held down anywhere in the window.
    pub pressing: bool,
    /// Last observed window pointer position.
    pub pointer: Option<(f32, f32)>,
    /// Whether the top Zen titlebar (`zen-actions`) is hovered.
    pub actions_hovered: bool,
    /// Whether keyboard focus is inside the top Zen titlebar (`zen-actions`).
    pub actions_focused: bool,
    /// Edge dismissed via `Esc`; stays suppressed until the pointer leaves its hot band.
    pub suppressed: Option<ZenEdge>,
}

impl ZenHover {
    const EPS: f64 = 1e-6;
    const WAKE_PAD: f64 = 0.005;

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn actions_active(&self) -> bool {
        self.actions_hovered || self.actions_focused
    }

    pub fn typing_locked(&self, now: f64) -> bool {
        let lock = crate::ui::tokens::motion::ZEN_TYPING_LOCK_SECS;
        self.last_key_at.is_some_and(|t| now >= t && (now - t) + Self::EPS < lock)
    }

    /// Resets all Zen edge state (e.g. when leaving Zen mode). Returns true if a panel closed.
    pub fn reset(&mut self) -> bool {
        let was_open = self.open.is_some();
        *self = Self::default();
        was_open
    }

    /// Closes any open edge panel and cancels pending timers (e.g. when a modal/menu layer opens).
    pub fn clear_active(&mut self) -> bool {
        self.dwell = None;
        self.leave_since = None;
        self.in_panel = None;
        self.open.take().is_some()
    }

    /// Records a typed keystroke, arming the `600 ms` typing lock and cancelling pending dwell.
    pub fn on_keystroke(&mut self, now: f64) {
        self.last_key_at = Some(now);
        self.dwell = None;
    }

    /// Records a mouse button press anywhere in the window, cancelling pending dwell.
    pub fn on_press(&mut self) {
        self.pressing = true;
        self.dwell = None;
    }

    /// Updates pointer coordinates and mouse-button state; arms dwell if the pointer intentionally
    /// moves inside a hot band after a button release or after the typing lock expires.
    pub fn on_pointer_move(
        &mut self,
        pos: (f32, f32),
        pressing: bool,
        now: f64,
        vw: f32,
        vh: f32,
        blocked: bool,
        can_open: impl Fn(ZenEdge) -> bool,
    ) -> Option<f64> {
        self.pointer = Some(pos);
        self.pressing = pressing;
        if let Some(edge) = self.suppressed
            && !point_in_zen_band(edge, pos, vw, vh)
        {
            self.suppressed = None;
        }
        if pressing {
            self.dwell = None;
            return None;
        }
        if !blocked
            && !self.actions_active()
            && let Some(edge) = self.in_band
            && self.open != Some(edge)
            && self.dwell.is_none()
            && self.suppressed != Some(edge)
            && !self.typing_locked(now)
            && can_open(edge)
        {
            self.dwell = Some((edge, now));
            return Some(crate::ui::tokens::motion::ZEN_EDGE_DWELL_SECS + Self::WAKE_PAD);
        }
        None
    }

    /// Handles pointer enter/leave on `edge`'s `14 pt` hot band.
    pub fn on_band_hover(&mut self, edge: ZenEdge, inside: bool, now: f64, blocked: bool, can_open: bool) -> Option<f64> {
        if inside {
            self.in_band = Some(edge);
            if self.open == Some(edge) {
                self.leave_since = None;
                return None;
            }
            if !blocked && can_open && !self.pressing && !self.actions_active() && self.suppressed != Some(edge) && !self.typing_locked(now) {
                self.dwell = Some((edge, now));
                return Some(crate::ui::tokens::motion::ZEN_EDGE_DWELL_SECS + Self::WAKE_PAD);
            }
            if self.dwell.is_some_and(|(e, _)| e == edge) {
                self.dwell = None;
            }
            None
        } else {
            if self.in_band == Some(edge) {
                self.in_band = None;
            }
            if self.suppressed == Some(edge) {
                self.suppressed = None;
            }
            if self.dwell.is_some_and(|(e, _)| e == edge) {
                self.dwell = None;
            }
            if self.open == Some(edge) && self.in_panel != Some(edge) && self.leave_since.is_none() {
                self.leave_since = Some(now);
                return Some(crate::ui::tokens::motion::ZEN_EDGE_LEAVE_GRACE_SECS + Self::WAKE_PAD);
            }
            None
        }
    }

    /// Handles pointer enter/leave on `edge`'s open floating panel.
    pub fn on_panel_hover(&mut self, edge: ZenEdge, inside: bool, now: f64) -> Option<f64> {
        if inside {
            self.in_panel = Some(edge);
            if self.open == Some(edge) {
                self.leave_since = None;
            }
            None
        } else {
            if self.in_panel == Some(edge) {
                self.in_panel = None;
            }
            if self.open == Some(edge) && self.in_band != Some(edge) && self.leave_since.is_none() {
                self.leave_since = Some(now);
                return Some(crate::ui::tokens::motion::ZEN_EDGE_LEAVE_GRACE_SECS + Self::WAKE_PAD);
            }
            None
        }
    }

    /// Enforces mutual exclusion when the top-right `zen-actions` pill is hovered.
    pub fn on_actions_hover(&mut self, inside: bool) -> bool {
        self.actions_hovered = inside;
        if inside { self.clear_active() } else { false }
    }

    /// Enforces mutual exclusion when keyboard focus enters `zen-actions`.
    pub fn on_actions_focus(&mut self, focused: bool) -> bool {
        self.actions_focused = focused;
        if focused { self.clear_active() } else { false }
    }

    /// Dismisses the open edge panel via `Esc` and suppresses immediate re-open while the pointer
    /// remains inside that edge's hot band.
    pub fn dismiss(&mut self, vw: f32, vh: f32) -> bool {
        self.dwell = None;
        self.leave_since = None;
        self.in_panel = None;
        let Some(edge) = self.open.take() else {
            return false;
        };
        if self.in_band == Some(edge) || self.pointer.is_some_and(|p| point_in_zen_band(edge, p, vw, vh)) {
            self.suppressed = Some(edge);
        }
        true
    }

    fn next_wake(&self, now: f64) -> Option<f64> {
        let mut soonest: Option<f64> = None;
        let mut push = |rem: f64| {
            let clamped = rem.max(Self::WAKE_PAD);
            soonest = Some(soonest.map_or(clamped, |cur| cur.min(clamped)));
        };
        if let Some((_, since)) = self.dwell {
            push(crate::ui::tokens::motion::ZEN_EDGE_DWELL_SECS - (now - since));
        }
        if let Some(since) = self.leave_since {
            push(crate::ui::tokens::motion::ZEN_EDGE_LEAVE_GRACE_SECS - (now - since));
        }
        soonest
    }

    /// Advances dwell and leave-grace timers on each frame poll. Returns `(changed, timed,
    /// wake_in)`, where `timed` says the dwell or the leave grace ran out and opened or closed a
    /// panel: a pointer's doing, which slides.
    pub fn poll(
        &mut self,
        now: f64,
        active_zen: bool,
        blocked: bool,
        panel_focused: bool,
        can_open: impl Fn(ZenEdge) -> bool,
    ) -> (bool, bool, Option<f64>) {
        if !active_zen {
            return (self.reset(), false, None);
        }
        if blocked || self.actions_active() {
            return (self.clear_active(), false, None);
        }
        let mut changed = false;
        let mut timed = false;
        if let Some(open_edge) = self.open {
            if !can_open(open_edge) {
                self.open = None;
                self.leave_since = None;
                self.in_panel = None;
                changed = true;
            } else if self.in_band == Some(open_edge) || self.in_panel == Some(open_edge) || panel_focused {
                self.leave_since = None;
            } else if let Some(since) = self.leave_since {
                if (now - since) + Self::EPS >= crate::ui::tokens::motion::ZEN_EDGE_LEAVE_GRACE_SECS {
                    self.open = None;
                    self.leave_since = None;
                    self.in_panel = None;
                    changed = true;
                    timed = true;
                }
            } else {
                self.leave_since = Some(now);
            }
        }
        if let Some((edge, since)) = self.dwell {
            if self.in_band != Some(edge) || self.pressing || self.typing_locked(now) || self.suppressed == Some(edge) || !can_open(edge) {
                self.dwell = None;
            } else if (now - since) + Self::EPS >= crate::ui::tokens::motion::ZEN_EDGE_DWELL_SECS {
                self.dwell = None;
                self.leave_since = None;
                self.in_panel = None;
                if self.open != Some(edge) {
                    self.open = Some(edge);
                    changed = true;
                    timed = true;
                }
            }
        }
        (changed, timed, self.next_wake(now))
    }
}

/// Finite state machine governing opacity-only chrome recession while typing (`P-ZEN-04`):
/// - Arms when typing begins in an eligible context (Zen mode or Paragraph Focus with
///   `settings.quiet_while_typing` enabled, editor focused, no modal/menu layer open).
/// - After `800 ms` (`QUIET_TYPING_DELAY_SECS`), sets `receded = true` so non-focused chrome
///   and hints fade strictly via opacity (`0%`) with zero layout jump.
/// - Wakes on deliberate pointer movement (`> 12 px` cumulative Euclidean travel, filtering
///   resting-hand jitter), input blur, `Esc` (instant wake per `P-MOT-01`), or leaving an
///   eligible writing context.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuietTyping {
    /// Timestamp when the current active typing session began (cleared on wake).
    pub started_at: Option<f64>,
    /// Whether non-focused chrome is currently dimmed to `0%` opacity.
    pub receded: bool,
    /// Last observed window pointer position for cumulative travel tracking.
    pub last_pointer: Option<(f32, f32)>,
    /// Cumulative pointer travel (points) accumulated while armed or receded.
    pub travel: f32,
    /// When true, the most recent wake came from `Esc` and snaps opacity instantaneously
    /// (`Anim::INSTANT`, `P-MOT-01`).
    pub instant_wake: bool,
}

impl QuietTyping {
    const EPS: f64 = 1e-6;
    const WAKE_PAD: f64 = 0.005;

    pub fn is_receded(&self) -> bool {
        self.receded
    }

    /// Records a typing keystroke at `now`. Arms the `800 ms` timer if not yet armed or receded,
    /// returning the wake delay in seconds when a new timer starts.
    pub fn on_typing(&mut self, now: f64) -> Option<f64> {
        self.instant_wake = false;
        if self.receded {
            return None;
        }
        if self.started_at.is_none() {
            self.started_at = Some(now);
            self.travel = 0.0;
            return Some(crate::ui::tokens::motion::QUIET_TYPING_DELAY_SECS + Self::WAKE_PAD);
        }
        None
    }

    /// Anchors `last_pointer` on a pointer press so subsequent movement deltas measure accurately.
    pub fn seed_pointer(&mut self, pos: (f32, f32)) {
        self.last_pointer = Some(pos);
    }

    /// Observes pointer movement at window coordinates `pos`. Accumulates Euclidean travel while
    /// armed or receded and wakes once cumulative travel strictly exceeds `12 px`.
    /// Returns `true` if receded chrome woke up (requiring a view rebuild).
    pub fn on_pointer_move(&mut self, pos: (f32, f32)) -> bool {
        let prev = self.last_pointer.replace(pos);
        if !self.receded && self.started_at.is_none() {
            self.travel = 0.0;
            return false;
        }
        if let Some((px, py)) = prev {
            let dx = pos.0 - px;
            let dy = pos.1 - py;
            self.travel += (dx * dx + dy * dy).sqrt();
        }
        if self.travel > crate::ui::tokens::motion::QUIET_TYPING_WAKE_PX {
            return self.wake(false);
        }
        false
    }

    /// Wakes receded chrome and cancels any pending recession timer. Preserves `last_pointer` so
    /// subsequent pointer deltas remain anchored. Returns `true` if `receded` changed from `true`
    /// to `false`.
    pub fn wake(&mut self, instant: bool) -> bool {
        let was_receded = self.receded;
        if !was_receded && self.started_at.is_none() {
            return false;
        }
        self.started_at = None;
        self.receded = false;
        self.travel = 0.0;
        self.instant_wake = instant && was_receded;
        was_receded
    }

    /// Advances the `800 ms` active-typing timer on each frame poll. Returns `(changed, wake_in)`.
    pub fn poll(&mut self, now: f64, eligible: bool) -> (bool, Option<f64>) {
        if !eligible {
            if self.receded || self.started_at.is_some() {
                return (self.wake(false), None);
            }
            return (false, None);
        }
        if self.receded {
            return (false, None);
        }
        let Some(since) = self.started_at else {
            return (false, None);
        };
        let elapsed = (now - since).max(0.0);
        let delay = crate::ui::tokens::motion::QUIET_TYPING_DELAY_SECS;
        if elapsed + Self::EPS >= delay {
            self.receded = true;
            self.travel = 0.0;
            self.instant_wake = false;
            return (true, None);
        }
        let rem = (delay - elapsed).max(Self::WAKE_PAD);
        (false, Some(rem))
    }
}

pub struct App {
    pub screen: Screen,
    pub persist: Persist,
    pub vault: Option<Vault>,
    pub names: Names,
    pub tabs: Vec<String>,
    pub active: Option<String>,
    pub recent: Vec<String>,
    pub expanded: BTreeSet<String>,
    /// Pinned note paths for the active folder vault, in pin order (`P-SIDE-03`).
    pub pinned: Vec<String>,
    /// Active sidebar tree sort mode for the active folder vault (`P-SIDE-03`).
    pub note_sort: crate::sidebar::NoteSort,
    pub mode: Mode,
    pub query: TextEdit,
    /// Whether the collapsible sidebar note search field is expanded.
    pub search_open: bool,
    /// Live heading/column filter input at the top of the right Outline panel (`P-SIDE-02`).
    pub outline_query: TextEdit,
    /// Whether the collapsible Outline heading/column filter input is expanded.
    pub outline_filter_open: bool,
    /// Collapsed Outline heading groups per open tab path (`P-SIDE-02`, ephemeral per session).
    pub outline_collapsed: HashMap<String, HashSet<OutlineKey>>,
    /// Monotonic counter bumped when `outline_collapsed` changes so `outline-heads` memo rebuilds.
    pub outline_collapse_gen: u64,
    /// Search's results for `query`, kept until the query or the notes change (`results`).
    pub search: std::cell::RefCell<crate::search::Cache>,
    /// The vault's tree with its folders' counts, kept until its notes or folders change.
    pub tree: std::cell::RefCell<crate::folders::Tree>,
    /// The result row that has the keyboard, by its key, as the last frame saw it: the row
    /// the list fills (SB-65).
    pub res_focus: Option<String>,
    /// The sidebar header's control that Tab reaches, by its key: the last one the keyboard
    /// was on. The header is one Tab stop with arrows inside (SB-80).
    pub side_head: &'static str,
    /// True when `Ctrl+Shift+F` auto-opened a collapsed docked sidebar so Esc step 2 collapses
    /// it back (`P-PAL-04`). Cleared whenever the user manually toggles the sidebar or interacts
    /// outside search.
    pub search_opened_sidebar: bool,
    /// `200 ms` delayed spinner state machine for slow large-vault searches (`P-PAL-04`).
    pub search_spinner: crate::search::SearchSpinner,
    /// In-flight off-thread cold search job for large vaults.
    search_job: Option<crate::search::SearchJob>,
    /// Monotonic sequence number for `search_job`, bumped on spawn/cancel so stale replies drop.
    search_job_seq: u64,
    /// Last focused element key observed by `poll`, so same-frame follow-up polls don't
    /// clobber a `res_focus` set by a handler whose `tx.focus` has not yet latched.
    last_focused: Option<String>,
    /// The layers open over the page, bottom first (`crate::layer`).
    pub(crate) layers: Vec<crate::layer::Open>,
    /// Where focus goes back to, from a layer that closed in this change, for a layer that
    /// opens in its place (`crate::layer`).
    pub(crate) handed: Option<Option<String>>,
    /// A layer replaced another in this change: the one leaving goes at once (`ui::view`).
    pub(crate) layer_swap: bool,
    /// Whether `ui::view` has already rendered the current `layer_swap` commit, so same-frame
    /// follow-up polls do not clear `layer_swap` before the commit while multi-pass commits still see it.
    pub(crate) layer_swap_shown: std::cell::Cell<bool>,
    pub set_sec: Sec,
    /// Incremented whenever the active settings section changes so the body slides vertically.
    pub(crate) set_gen: u64,
    /// Vertical slide direction for settings section switches (`+1` down, `-1` up, `0` none).
    pub(crate) set_slide: i8,
    pub focus: bool,
    /// Hardened Zen-mode edge hover state machine (`P-ZEN-01`).
    pub zen_hover: ZenHover,
    /// Opacity-only chrome recession while typing state machine (`P-ZEN-04`).
    pub quiet_typing: QuietTyping,
    pub renaming: Option<TextEdit>,
    pub creating: Option<TextEdit>,
    /// One editor per open note, so each keeps its caret and undo history.
    pub edits: HashMap<String, TextEdit>,
    /// Single-line fields in settings, by key.
    pub fields: HashMap<String, TextEdit>,
    pub reveal: BTreeSet<String>,
    pub sync_status: SyncStatus,
    pub mcp_copied: bool,
    pub notice: Option<String>,
    /// Optional note path to open directly from the active notice (e.g. a sync conflict copy).
    pub notice_open: Option<String>,
    /// The last delete, while its toast offers Undo.
    pub deleted: Option<crate::folders::Deleted>,
    pub writer: Writer,
    save_at: Option<f64>,
    state_at: Option<f64>,
    /// The app clock in seconds, from `poll` (virtual in headless runs).
    pub(crate) now: std::cell::Cell<f64>,
    /// Note counts for the welcome screen's recent list, read once per visit.
    pub counts: HashMap<PathBuf, usize>,
    /// Existing Obsidian and Logseq vaults detected read-only on Welcome init (`P-SIDE-04`).
    pub detected_vaults: Vec<vault::DetectedVault>,
    /// Set by a view that wants the editor focused once it exists.
    pub want_editor_focus: bool,
    /// Heading or section ref from a startup `tarn://open?doc=...&heading=...` link, jumped once laid out.
    pub pending_heading: Option<String>,
    /// The system appearance as the last view saw it, for commands run from keys.
    pub sys_dark: std::cell::Cell<bool>,
    /// The window height as the last view saw it.
    pub view_h: std::cell::Cell<f32>,
    /// The window width as the last view saw it.
    pub view_w: std::cell::Cell<f32>,
    pub mcp_copied_at: Option<Instant>,
    pub mcp_http: Option<crate::mcp::HttpServer>,
    pub mcp_http_error: Option<String>,
    mcp_http_failed_port: Option<u16>,
    /// Most recent MCP HTTP tool/client activity `(label, unix_ms)` and last seen call count.
    pub mcp_last_activity: Option<(String, i64)>,
    mcp_seen_calls: u64,
    /// The editor's caret as the last frame saw it: note, anchor, focus, text length.
    last_caret: Option<(String, usize, usize, usize)>,
    /// A key reached the editor or window since the last frame.
    pub key_moved: bool,
    /// Rune accessed the editor's `TextEdit` since the last frame (e.g. a pointer click on the
    /// field, even when the caret stayed at the same offset).
    pub editor_accessed: bool,
    pub(crate) waker: Option<rune::Waker>,
    pub(crate) watcher: Option<crate::watch::Watcher>,
    /// How often the watcher looks at the folder: 1.5 s, shorter in tests (VER-34).
    pub(crate) watch_every: Duration,
    /// Counts name lookups rebuilt, so cached lines redraw when a link's target appears.
    pub names_gen: u64,
    /// Set by the theme watcher when Omarchy switches themes.
    theme_changed: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub dragging: Option<crate::folders::DragNote>,
    /// A tab held by the pointer on the Open shelf, by its place among the tabs it shows
    /// (SB-21). Any change to the tabs lets go of it.
    pub reorder: Option<crate::sidebar::Reorder>,
    /// A tab drag that lifted has just been let go of: the press its release sends after it,
    /// with the tab still under the pointer, is no click (SB-21). The next press down clears it.
    pub dropped: bool,
    /// The tab the shelf last scrolled to, by its element key (SB-24).
    shelf_shown: Option<String>,
    /// Active note path waiting to be scrolled into view in `side-scroll` once the sidebar shows.
    pub(crate) tree_reveal: Option<String>,
    /// The tab whose outline is folded out under it. It shows only while that tab is active,
    /// and goes once another is (SB-25, SB-26). Not kept between sessions.
    pub outline_out: Option<Shelved>,
    pub new_folder: Option<crate::folders::NewFolder>,
    /// A folder being renamed inline in the sidebar tree.
    pub renaming_folder: Option<crate::folders::RenameFolder>,
    pub sync: crate::sync::app::SyncState,
    pub images: crate::images::Images,
    /// Attachments Gallery Tab state and cached folder/backlink inventory (`P-ATT-01`).
    pub attachments: crate::attachments::AttachmentsState,
    /// Files are dragged over the note.
    pub drop_over: bool,
    /// The Settings switch whose target the pointer is in, by key (`components::switch`).
    pub hover_switch: Option<String>,
    /// Locked notes open for reading and editing, by path. The plain text lives only here and
    /// in the note's editor. The folder copy in `vault.files` stays sealed.
    pub unlocked: HashMap<String, Unlocked>,
    /// In-flight background PBKDF2 key-derivation job (`lock_app::LockJob`).
    pub lock_job: Option<crate::lock_app::LockJob>,
    /// App-clock time of the most recent user interaction, for idle auto-lock.
    pub last_activity: std::rc::Rc<std::cell::Cell<f64>>,
    /// Monotonic sequence number for `lock_job`, bumped on spawn and cancel so late results are ignored.
    pub(crate) lock_job_seq: u64,
    /// Why the last unlock failed.
    pub unlock_error: Option<String>,
    /// The reader's state: find, help, toasts, scrolling (`crate::reader`).
    pub reader: crate::reader::Reader,
    /// The writer's state: typewriter scrolling (`crate::writer_app`).
    pub wstate: crate::writer_app::WriterState,
    /// Live WYSIWYM Edit mode state (`crate::wysiwym`).
    pub wysiwym: crate::wysiwym::WysiwymState,
    /// Map mode's state: each tab's camera, folds and selection (`crate::map_app`).
    pub map: crate::map_app::MapState,
    /// Board mode's state: hold/drag, layout rects, scroll offsets (`crate::board_app`).
    pub board: crate::board_app::BoardState,
    /// Right edge of the active titlebar Layout button (`map-layout` or `board-layout`),
    /// anchoring the shared `Layer::Layouts` picker directly below it.
    pub(crate) layout_button_right: f32,
    /// Note mode's Open list: the notes opened as files, by full path, in order. Each is a
    /// vault of its own, rooted at its folder; the one shown is `vault`, read again from disk
    /// each time it is shown.
    pub notes: Vec<PathBuf>,
    /// Note mode's notes in Open but not shown, by full path: what each keeps until it shows again.
    parked: HashMap<PathBuf, Parked>,
    /// Window size has been measured by at least one layout pass (`COLDPACE`).
    pub laid_out: std::cell::Cell<bool>,
    /// Idle deadline for scheduling `Tx::prepare_text(ui::prepare_cold)` after open/switch (`COLDPACE`).
    prepare_due: Option<f64>,
    /// Snapshot of note/viewport/theme inputs last pre-warmed via `Tx::prepare_text`.
    prepared_key: Option<PrepareKey>,
    /// Folder mode's sidebar setting, kept while Note mode collapses the sidebar, so Note mode
    /// never changes what Folder mode opens with.
    folder_left: Option<bool>,
    /// Monotonic revision bumped whenever the active tab changes to a different note, keying the
    /// document stage (`tab-page:{tab_gen}`) so tab switches slide cleanly from the side without
    /// triggering on mode switches, renames, or edits.
    pub(crate) tab_gen: u64,
    /// Horizontal slide direction for the latest tab switch: `+1` enters from the trailing
    /// (right) side, `-1` enters from the leading (left) side, `0` disables the slide.
    pub(crate) tab_slide: i8,
    /// True after an in-tab mode switch (`Source`/`Preview`/`Map`) so mode content plays `WR-109`
    /// `swap()` fade, and false on a tab switch so the sliding page mounts at full 100% opacity.
    pub(crate) mode_swapped: bool,
    /// Input modality of the latest mode switch (`P-MOT-04`, `P-MOT-01`): pointer clicks glide
    /// the raised titlebar mode indicator on `TAB_SLIDE_SPRING`; keyboard switches snap instantly.
    pub(crate) mode_source: crate::motion::InputSource,
    /// User keybinding overrides loaded from `~/.config/tarn/keybindings.json`.
    pub keymap: crate::keymap::Overrides,
    /// Active keybinding capture row in Settings → Shortcuts.
    pub key_edit: Option<KeyEdit>,
    /// Live search filter in Settings → Shortcuts.
    pub keys_query: TextEdit,
    /// True once off-thread system font discovery (`theme::system_fonts_loaded`) has completed (`P-MD-08`).
    pub sys_fonts_ready: bool,
    /// Expanded system font picker slot in Settings, if any.
    pub sys_font_picker: Option<FontSlot>,
    /// Live search filter in Settings' system font picker.
    pub sys_font_query: TextEdit,
    /// Whether Settings' system font picker filters to monospaced families only.
    pub sys_font_mono_only: bool,
    /// Recently closed tabs in this folder, for `app.reopen-tab` (`Ctrl+Shift+T`).
    pub closed_tabs: Vec<String>,
    /// Back/forward navigation history within the open folder (`Alt+Left` / `Alt+Right`).
    pub nav_back: Vec<String>,
    pub nav_fwd: Vec<String>,
    nav_jumping: bool,
    /// Trashed notes and folders inside `<vault>/.trash/`, scanned on the `Writer` thread.
    pub trash_entries: Vec<crate::vault::TrashEntry>,
    /// Per-note disk sync state machine (dirty flags, confirmed on-disk rev, in-flight `Writer`
    /// queue, self-write echo suppression, and external-change conflict pausing).
    pub disk_sync: crate::disk_sync::DiskSyncTracker,
    /// Conflict copy path whose inline diff view is currently expanded under `conflict-banner`.
    pub conflict_diff: Option<String>,
    /// Per-vault conflict lookup and inline diff cache so `ui/editor.rs` never scans every vault
    /// key or runs O(N*M) LCS diff on every frame.
    conflict_cache: std::cell::RefCell<ConflictCache>,
    /// Interactive state for the live native Rune component gallery (`tarn --components`).
    pub gallery: GalleryState,
    /// Canvas mode state (`Canvases/*.canvas`).
    pub canvas: crate::canvas_app::CanvasState,
    /// Shared caches for multi-instance live note views.
    pub note_views: crate::note_view::NoteViewStore,
    /// Full independent per-instance view state (`BoardState`, `MapState`, `WysiwymState`,
    /// `Reader`, `WriterState`) for every non-Primary view (canvas card, peek, open-beside).
    pub view_slots: HashMap<crate::note_view::ViewId, crate::note_view::ViewSlot>,
    /// Fallback empty `ViewSlot` returned by `&self` view getters if a slot is not yet populated.
    pub default_view_slot: crate::note_view::ViewSlot,
    /// View identity currently executing (`ViewId::Primary` outside `App::in_view`).
    pub active_view: crate::note_view::ViewId,
    /// Optional layout override active inside `App::in_view` (from `.canvas` node `props`).
    pub active_layout_override: Option<crate::note_view::ViewLayout>,
    /// Ancestor canvas zoom factor active inside `App::in_view` (1.0 for `Primary`).
    pub active_view_zoom: f32,
    /// Deferred cross-note navigation triggered from inside a mounted card (e.g. clicking a link).
    pub pending_view_nav: Option<String>,
}

pub use crate::disk_sync::ExternalConflict;

#[derive(Default)]
struct ConflictCache {
    copies_key: Option<(u64, u64, String)>,
    copies: std::rc::Rc<Vec<(String, String)>>,
    diff_key: Option<(u64, usize, u64, usize)>,
    diff: std::rc::Rc<Vec<md::DiffLine>>,
}

/// Recording state for one action row in Settings → Shortcuts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEdit {
    pub action_id: &'static str,
    pub error: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
struct SourcePrepareKey {
    text: TextKey,
    vw_bits: u32,
    size: u32,
    font: String,
    line_height: crate::store::LineHeight,
    sys_fonts_ready: bool,
    wide: bool,
    left_vis: bool,
    right_vis: bool,
    dark: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct PalettePrepareKey {
    dark: bool,
    keymap_rev: u64,
    note_mode: bool,
    has_active: bool,
    panel_font: String,
}

/// Inputs that determine whether Source and Command Palette text layouts are already pre-warmed.
#[derive(Clone, PartialEq, Eq)]
struct PrepareKey {
    source: Option<SourcePrepareKey>,
    palette: PalettePrepareKey,
}

/// A locked note while it is open.
pub struct Unlocked {
    pub key: crate::lock::Key,
    pub text: String,
    /// Monotonic revision bumped whenever `text` is created or updated, so caches keyed on
    /// `App::active_text_key` invalidate without hashing the note's text.
    pub ver: u64,
}

impl Unlocked {
    pub fn new(key: crate::lock::Key, text: String) -> Self {
        Unlocked { key, text, ver: next_unlocked_ver() }
    }

    pub fn set_text(&mut self, text: String) {
        self.text = text;
        self.ver = next_unlocked_ver();
    }
}

fn next_unlocked_ver() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Owned cache key identifying `App::active_text()` in O(1) without hashing the note body.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextKey {
    vault_id: u64,
    path: String,
    ver: u64,
    unlocked: bool,
    len: usize,
}

/// Borrowed view of `TextKey` for allocation-free cache hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextKeyRef<'a> {
    vault_id: u64,
    path: &'a str,
    ver: u64,
    unlocked: bool,
    len: usize,
}

impl TextKey {
    pub fn matches(&self, r: TextKeyRef<'_>) -> bool {
        self.vault_id == r.vault_id
            && self.ver == r.ver
            && self.unlocked == r.unlocked
            && self.len == r.len
            && self.path == r.path
    }

    pub fn path(&self) -> &str {
        &self.path
    }
}

impl TextKeyRef<'_> {
    pub fn to_owned(self) -> TextKey {
        TextKey { vault_id: self.vault_id, path: self.path.to_owned(), ver: self.ver, unlocked: self.unlocked, len: self.len }
    }

    pub fn hash_val(self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.vault_id, self.path, self.ver, self.unlocked, self.len).hash(&mut h);
        h.finish()
    }
}

/// A note in Note mode's Open list while another shows: its editor, with the caret and undo
/// history, and its plain text if it was unlocked. `text` is what the file held, so a note
/// changed outside comes back from disk instead, locked again if it was locked.
struct Parked {
    text: String,
    edit: Option<TextEdit>,
    unlocked: Option<Unlocked>,
    map: Option<crate::map_app::MapView>,
    outline_collapsed: Option<HashSet<OutlineKey>>,
}

pub fn init() -> App {
    let mut persist = store::load();
    crate::ui::styles::set_panel_font(&persist.settings.panel_font);
    let writer = Writer::start(None);
    seed_sample(&mut persist);
    let mut app = App {
        screen: Screen::Welcome,
        persist,
        vault: None,
        names: Names::default(),
        tabs: Vec::new(),
        active: None,
        recent: Vec::new(),
        expanded: BTreeSet::new(),
        pinned: Vec::new(),
        note_sort: crate::sidebar::NoteSort::Name,
        mode: Mode::Source,
        query: TextEdit::new(""),
        search_open: false,
        outline_query: TextEdit::new(""),
        outline_filter_open: false,
        outline_collapsed: HashMap::new(),
        outline_collapse_gen: 0,
        search: Default::default(),
        tree: Default::default(),
        res_focus: None,
        side_head: "",
        search_opened_sidebar: false,
        search_spinner: crate::search::SearchSpinner::default(),
        search_job: None,
        search_job_seq: 0,
        last_focused: None,
        layers: Vec::new(),
        handed: None,
        layer_swap: false,
        layer_swap_shown: std::cell::Cell::new(false),
        set_sec: Sec::Appearance,
        set_gen: 0,
        set_slide: 0,
        focus: false,
        zen_hover: ZenHover::default(),
        quiet_typing: QuietTyping::default(),
        renaming: None,
        creating: None,
        edits: HashMap::new(),
        fields: HashMap::new(),
        reveal: BTreeSet::new(),
        sync_status: SyncStatus::Idle,
        mcp_copied: false,
        notice: None,
        notice_open: None,
        deleted: None,
        writer,
        save_at: None,
        state_at: None,
        now: std::cell::Cell::new(0.0),
        counts: HashMap::new(),
        detected_vaults: Vec::new(),
        want_editor_focus: false,
        pending_heading: None,
        sys_dark: std::cell::Cell::new(false),
        view_h: std::cell::Cell::new(800.0),
        view_w: std::cell::Cell::new(1280.0),
        mcp_copied_at: None,
        mcp_http: None,
        mcp_http_error: None,
        mcp_http_failed_port: None,
        mcp_last_activity: None,
        mcp_seen_calls: 0,
        last_caret: None,
        key_moved: false,
        editor_accessed: false,
        waker: None,
        watcher: None,
        watch_every: crate::watch::EVERY,
        names_gen: 0,
        theme_changed: None,
        dragging: None,
        reorder: None,
        dropped: false,
        shelf_shown: None,
        tree_reveal: None,
        outline_out: None,
        new_folder: None,
        renaming_folder: None,
        sync: Default::default(),
        images: Default::default(),
        attachments: Default::default(),
        drop_over: false,
        hover_switch: None,
        unlocked: HashMap::new(),
        lock_job: None,
        last_activity: std::rc::Rc::new(std::cell::Cell::new(0.0)),
        lock_job_seq: 0,
        notes: Vec::new(),
        parked: HashMap::new(),
        laid_out: std::cell::Cell::new(false),
        prepare_due: None,
        prepared_key: None,
        folder_left: None,
        unlock_error: None,
        reader: Default::default(),
        wstate: Default::default(),
        wysiwym: Default::default(),
        map: Default::default(),
        board: Default::default(),
        layout_button_right: 0.0,
        tab_gen: 0,
        tab_slide: 0,
        mode_swapped: false,
        mode_source: crate::motion::InputSource::Keyboard,
        keymap: crate::keymap::Overrides::load(),
        key_edit: None,
        keys_query: TextEdit::new(""),
        sys_fonts_ready: crate::theme::system_fonts_loaded().is_some(),
        sys_font_picker: None,
        sys_font_query: TextEdit::new(""),
        sys_font_mono_only: false,
        closed_tabs: Vec::new(),
        nav_back: Vec::new(),
        nav_fwd: Vec::new(),
        nav_jumping: false,
        trash_entries: Vec::new(),
        disk_sync: crate::disk_sync::DiskSyncTracker::new(),
        conflict_diff: None,
        conflict_cache: Default::default(),
        gallery: GalleryState::default(),
        canvas: crate::canvas_app::CanvasState::default(),
        note_views: crate::note_view::NoteViewStore::default(),
        view_slots: HashMap::new(),
        default_view_slot: crate::note_view::ViewSlot::default(),
        active_view: crate::note_view::ViewId::Primary,
        active_layout_override: None,
        active_view_zoom: 1.0,
        pending_view_nav: None,
    };
    crate::theme::reload_omarchy();
    if crate::cli::wants_components() {
        app.screen = Screen::Components;
        return app;
    }
    // The remote folder used to be one value for every notes folder. Each folder has its own now.
    for c in app.persist.settings.sync.cfg.values_mut() {
        c.remove("prefix");
    }
    app.mode = Mode::from_id(&app.persist.mode);
    app.map.back = Mode::from_id(&app.persist.back);
    app.board.back = match app.map.back {
        Mode::Preview => Mode::Preview,
        Mode::Edit => Mode::Edit,
        _ => Mode::Source,
    };
    let known: Vec<PathBuf> = app.persist.vaults.iter().map(|v| v.path.clone()).collect();
    let (start, note, heading) = match crate::cli::start_target(&known, app.persist.last.as_deref()) {
        Some(crate::cli::Start::Note(file)) => {
            if !app.start_note(&file) {
                app.screen = Screen::Welcome;
            }
            (None, None, None)
        }
        Some(crate::cli::Start::Folder(dir, note, heading)) => (Some(dir), note, heading),
        None => (app.persist.last.clone(), None, None),
    };
    if let Some(p) = start {
        app.open_startup(&p, note.as_deref());
        if app.active.is_some() {
            app.pending_heading = heading;
        }
    }
    if app.screen == Screen::Welcome {
        app.refresh_counts();
    }
    app
}

/// The sample folder: `~/Documents/Field Notes`, as the design has it. If a folder with that
/// name already exists and is not Tarn's sample, the sample goes to Tarn's data folder.
pub fn sample_path() -> PathBuf {
    let docs = store::documents_dir().join(crate::sample::NAME);
    let fallback = store::dirs().map(|d| d.data().join(crate::sample::NAME));
    let p = store::load();
    if let Some(known) = p.vaults.iter().find(|v| v.name == crate::sample::NAME && (v.path == docs || Some(&v.path) == fallback.as_ref())) {
        return known.path.clone();
    }
    if !docs.exists() {
        return docs;
    }
    fallback.unwrap_or(docs)
}

/// Writes a fresh non-destructive sample folder (`Field Notes (sample)`, `Field Notes (sample 2)`, …)
/// in `~/Documents`, falling back to Tarn's data folder if `~/Documents` is not writable (`P-ENG-05`).
fn create_fresh_sample_folder() -> std::io::Result<PathBuf> {
    let primary = crate::sample::fresh_restore_path(&store::documents_dir());
    match vault::write_sample(&primary) {
        Ok(()) => Ok(primary),
        Err(first_err) => {
            if let Some(data) = store::data_dir() {
                let fallback = crate::sample::fresh_restore_path(&data);
                if vault::write_sample(&fallback).is_ok() {
                    return Ok(fallback);
                }
            }
            Err(first_err)
        }
    }
}

fn seed_sample(p: &mut Persist) {
    if p.seeded {
        return;
    }
    let path = sample_path();
    if !path.exists() && vault::write_sample(&path).is_err() {
        return;
    }
    p.seeded = true;
    if !p.vaults.iter().any(|v| v.path == path) {
        p.vaults.push(VaultRef { name: crate::sample::NAME.into(), path: path.clone() });
    }
    let tabs: Vec<String> = crate::sample::TABS.iter().map(|s| s.to_string()).collect();
    let expanded: Vec<String> = crate::sample::EXPANDED.iter().map(|s| s.to_string()).collect();
    p.sessions.insert(
        path.to_string_lossy().into_owned(),
        Session { tabs: tabs.clone(), active: Some(tabs[0].clone()), recent: tabs, expanded, ..Default::default() },
    );
    p.last = Some(path);
    let _ = store::save(p);
}

impl App {
    pub fn settings(&self) -> &Settings {
        &self.persist.settings
    }

    pub fn start_key_edit(&mut self, action_id: &'static str, tx: &mut Tx) {
        self.key_edit = Some(KeyEdit { action_id, error: None });
        tx.focus(format!("key-rec-{action_id}"), true);
    }

    pub fn cancel_key_edit(&mut self) {
        self.key_edit = None;
    }

    pub fn clear_key_binding(&mut self, action_id: &'static str) {
        self.keymap.set(action_id, Vec::new());
        let _ = self.keymap.save();
        self.key_edit = None;
    }

    pub fn reset_key_binding(&mut self, action_id: &str) {
        self.keymap.reset(action_id);
        let _ = self.keymap.save();
        if self.key_edit.as_ref().is_some_and(|e| e.action_id == action_id) {
            self.key_edit = None;
        }
    }

    pub fn reset_all_key_bindings(&mut self) {
        self.keymap.reset_all();
        let _ = self.keymap.save();
        self.key_edit = None;
    }

    /// Captures a chord while recording an action in Settings → Shortcuts.
    pub fn handle_key_edit(&mut self, ev: &rune::KeyEvent) -> bool {
        let Some(edit) = self.key_edit.clone() else { return false };
        if matches!(ev.key, rune::Key::Tab) && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !ev.mods.logo {
            return false;
        }
        if matches!(ev.key, rune::Key::Escape) {
            self.key_edit = None;
            return true;
        }
        let Some(spec) = crate::keymap::format_event(ev) else {
            return true;
        };
        if let Some(act) = crate::keymap::action(edit.action_id)
            && act.ctx.iter().any(|&c| crate::keymap::is_reserved_field_key(c, &spec))
            && !matches!(act.id, "palette.next" | "palette.previous")
        {
            self.key_edit = Some(KeyEdit { action_id: edit.action_id, error: Some(format!("{} is reserved for text editing", crate::keymap::label_of(&spec))) });
            return true;
        }
        if let Some(other) = self.keymap.conflict(edit.action_id, &spec) {
            self.key_edit = Some(KeyEdit { action_id: edit.action_id, error: Some(format!("Already used by {}", other.name)) });
            return true;
        }
        self.keymap.set(edit.action_id, vec![spec]);
        let _ = self.keymap.save();
        self.key_edit = None;
        true
    }

    pub fn files(&self) -> &BTreeMap<String, String> {
        static EMPTY: BTreeMap<String, String> = BTreeMap::new();
        self.vault.as_ref().map_or(&EMPTY, |v| v.files())
    }

    /// The active note's text. An unlocked note gives its plain text, and a locked note none.
    pub fn active_text(&self) -> &str {
        self.active.as_deref().and_then(|a| self.note_text(a)).unwrap_or("")
    }

    /// Note `rel`'s plain text: None when it is gone, or locked and not unlocked.
    pub fn note_text(&self, rel: &str) -> Option<&str> {
        if let Some(u) = self.unlocked.get(rel) {
            return Some(&u.text);
        }
        self.files().get(rel).filter(|t| !crate::lock::is_locked(t)).map(String::as_str)
    }

    /// O(1) revision key for `active_text()`: changes whenever the vault, active note path, lock
    /// state, or note text changes, avoiding per-frame full-text hashing.
    /// Cache key for the note text shown in `view` (`None` = `Primary`).
    pub fn text_key_of<'a>(&'a self, view: Option<&'a crate::note_view::NoteViewSpec>) -> TextKeyRef<'a> {
        let vault_id = self.vault.as_ref().map_or(0, |v| v.id());
        let Some(a) = self.note_of(view) else {
            return TextKeyRef { vault_id, path: "", ver: 0, unlocked: false, len: 0 };
        };
        if let Some(u) = self.unlocked.get(a) {
            return TextKeyRef { vault_id, path: a, ver: u.ver, unlocked: true, len: u.text.len() };
        }
        match self.vault.as_ref().and_then(|v| v.files().get(a).map(|t| (v, t))) {
            Some((v, t)) if !crate::lock::is_locked(t) => TextKeyRef { vault_id, path: a, ver: v.ver(a), unlocked: false, len: t.len() },
            _ => TextKeyRef { vault_id, path: "", ver: 0, unlocked: false, len: 0 },
        }
    }

    /// Cache key for the active note's text.
    pub fn active_text_key(&self) -> TextKeyRef<'_> {
        self.text_key_of(None)
    }

    /// Mutable access to the Source `TextEdit` for `scope`, used by `on_edit`.
    pub fn cur_edit_of(&mut self, scope: &crate::note_view::ViewScope) -> &mut TextEdit {
        match scope {
            crate::note_view::ViewScope::Primary => self.cur_edit(),
            crate::note_view::ViewScope::Mounted { id, note, .. } => self.ensure_source_edit_for(id, note),
        }
    }

    /// The note at `p` is locked and not open: its text needs the password.
    pub fn note_locked(&self, p: &str) -> bool {
        !self.unlocked.contains_key(p) && self.files().get(p).is_some_and(|t| crate::lock::is_locked(t))
    }

    /// The active note is locked and needs its password before it can be read or edited.
    pub fn active_locked(&self) -> bool {
        self.active.as_deref().is_some_and(|a| self.note_locked(a))
    }

    /// The note at `p` is locked and open now.
    pub fn note_unlocked(&self, p: &str) -> bool {
        self.unlocked.contains_key(p)
    }

    /// The note at `p` is password-protected, whether sealed or unlocked in this session.
    pub fn is_locked(&self, p: &str) -> bool {
        self.unlocked.contains_key(p) || self.files().get(p).is_some_and(|t| crate::lock::is_locked(t))
    }

    pub fn is_dark(&self, system_dark: bool) -> bool {
        self.palette(system_dark).dark
    }

    /// Light or dark mode now. On Omarchy, "Match system" follows the Omarchy theme's mode.
    pub fn dark_mode(&self, system_dark: bool) -> bool {
        match self.settings().theme.as_str() {
            "dark" => true,
            "system" => crate::theme::omarchy().map_or(system_dark, |o| o.dark),
            _ => false,
        }
    }

    /// The theme picked for dark or light mode. Without a pick it is Paper or Ink, or the
    /// Omarchy theme under "Match system" when its mode matches.
    pub fn theme_id(&self, dark: bool) -> String {
        let set = self.settings();
        if let Some(id) = if dark { &set.dark_theme } else { &set.light_theme } {
            return id.clone();
        }
        if set.theme == "system" && crate::theme::omarchy().is_some_and(|o| o.dark == dark) {
            "omarchy".into()
        } else if dark {
            "ink".into()
        } else {
            "paper".into()
        }
    }

    /// The colours to draw with: the theme of the current mode, with the accent from the settings.
    pub fn palette(&self, system_dark: bool) -> &'static crate::theme::Pal {
        let dark = self.dark_mode(system_dark);
        crate::theme::themed(&self.theme_id(dark), dark, &self.settings().accent)
    }

    pub(crate) fn rebuild_names_pub(&mut self) {
        self.rebuild_names();
    }

    pub(crate) fn mark_dirty_pub(&mut self, rel: &str) {
        self.mark_dirty(rel);
    }

    pub(crate) fn rebuild_names(&mut self) {
        self.names = Names::build(self.files());
        self.names_gen += 1;
    }

    pub fn folder_list(&self) -> Vec<String> {
        let Some(v) = &self.vault else { return Vec::new() };
        let mut set: BTreeSet<String> = v.folders.iter().cloned().collect();
        for p in v.files().keys() {
            let d = md::dir(p);
            if !d.is_empty() {
                set.insert(d.to_string());
            }
        }
        set.into_iter().collect()
    }

    // ---------- Persistence ----------

    pub fn persist_later(&mut self) {
        self.state_at = Some(self.now.get() + 0.4);
    }

    fn session(&self) -> Session {
        let note_modes = self
            .board
            .note_modes
            .iter()
            .filter(|(p, _)| self.files().contains_key(p.as_str()))
            .map(|(p, m)| (p.clone(), m.id().to_string()))
            .collect();
        Session {
            tabs: self.tabs.clone(),
            active: self.active.clone(),
            recent: self.recent.iter().take(30).cloned().collect(),
            expanded: self.expanded.iter().cloned().collect(),
            note_modes,
            pinned: self.pinned.iter().filter(|p| self.files().contains_key(p.as_str())).cloned().collect(),
            sort: self.note_sort,
        }
    }

    fn store_session(&mut self) {
        if let Some(v) = self.vault.as_ref().filter(|v| v.scope == Scope::Folder) {
            let key = v.path.to_string_lossy().into_owned();
            let s = self.session();
            self.persist.sessions.insert(key, s);
        }
        if !self.note_mode() {
            self.persist.mode = self.mode.id().into();
            self.persist.back = if self.mode == Mode::Board { self.board.back } else { self.map.back }.id().into();
        }
    }

    /// What goes to `state.json`: Folder mode's sidebar setting, not Note mode's collapsed one.
    fn saved(&self) -> Persist {
        let mut p = self.persist.clone();
        if let Some(left) = self.folder_left {
            p.left_open = left;
        }
        p
    }

    /// Runs before each frame: writes due notes and settings, and picks up writer errors.
    pub fn poll(&mut self, t: f64, tx: &mut Tx) -> bool {
        self.now.set(t);
        let now = Instant::now();
        let mut changed = false;
        changed |= self.poll_zen_hover(t, tx);
        changed |= self.poll_quiet_typing(t, tx);
        changed |= self.poll_bloom(t, tx);
        changed |= self.poll_selection_bar(tx);
        changed |= self.poll_write_outcomes();
        changed |= self.apply_outside_changes();
        if self.save_at.is_some_and(|due| t >= due) {
            self.flush_notes();
        } else if let Some(due) = self.save_at {
            tx.wake_after(Duration::from_secs_f64(due - t));
        }
        if self.state_at.is_some_and(|due| t >= due) {
            self.flush_state();
        } else if let Some(due) = self.state_at {
            tx.wake_after(Duration::from_secs_f64(due - t));
        }
        if self.mcp_copied_at.is_some_and(|t| now >= t + Duration::from_millis(1600)) {
            self.mcp_copied_at = None;
            self.mcp_copied = false;
            changed = true;
        }
        changed |= self.sync_mcp_http(tx);
        changed |= self.check_link_click(tx);
        changed |= self.poll_lock(t, tx);
        changed |= self.poll_map_paste(t, tx);
        changed |= self.poll_auto_lock(t, tx);
        changed |= self.poll_trash(t, tx);
        changed |= self.poll_attachments(tx);
        changed |= self.poll_sync(t, tx);
        changed |= self.images.poll();
        changed |= self.expire_reader(t);
        self.reveal_tab(tx);
        self.reveal_tree(tx);
        changed |= self.poll_reveal(tx);
        changed |= self.expire_sheet(t);
        changed |= self.drop_stale_layers(tx);
        changed |= self.poll_menu(t, tx);
        changed |= self.expire_deleted(t, tx);
        self.poll_writer(t, tx);
        changed |= self.poll_map(t, tx);
        changed |= self.poll_board(t, tx);
        changed |= self.poll_canvas_glide(t, tx);
        changed |= self.poll_canvas_views(t, tx);
        self.write_probe_state();
        if self.want_editor_focus && self.laid_out.get() {
            self.want_editor_focus = false;
            if self.layers.is_empty() && tx.focused().is_none() {
                if self.writing_note() {
                    tx.focus("editor", false);
                } else if self.active_locked() {
                    tx.focus(crate::focus::UNLOCK_PASS, false);
                }
            }
        }
        if self.laid_out.get()
            && let Some(heading) = self.pending_heading.take()
        {
            self.go_anchor(&heading, tx);
            changed = true;
        }
        self.poll_prepare(t, tx);
        changed |= self.poll_search(t, tx);
        changed |= self.search_due(t, tx);
        let focused_now = tx.focused();
        if focused_now != self.last_focused.as_deref() {
            let prev_was_search = self.last_focused.as_deref().is_some_and(Self::is_search_focus_key);
            let now_is_search = focused_now.is_some_and(Self::is_search_focus_key);
            if prev_was_search && !now_is_search {
                self.search_opened_sidebar = false;
            }
            self.last_focused = focused_now.map(str::to_string);
            if let Some(k) = self.last_focused.as_deref() {
                if k.starts_with("res-") {
                    if self.res_focus.as_deref() != Some(k) {
                        self.res_focus = Some(k.to_string());
                        changed = true;
                    }
                } else if k == "search" && self.res_focus.is_some() {
                    self.res_focus = None;
                    changed = true;
                }
            }
        }
        if self.theme_changed.as_ref().is_some_and(|f| f.swap(false, std::sync::atomic::Ordering::SeqCst)) {
            changed |= crate::theme::reload_omarchy();
        }
        if !self.sys_fonts_ready && crate::theme::system_fonts_loaded().is_some() {
            self.sys_fonts_ready = true;
            changed = true;
        }
        if let Ok(mut e) = self.writer.errors.lock()
            && let Some(m) = e.pop()
        {
            self.notice = Some(m);
            e.clear();
            changed = true;
        }
        changed
    }

    /// Cached sync conflict copies for `active`, invalidated only when the vault's write counter
    /// or active note changes.
    pub fn conflict_copies_for(&self, active: &str) -> std::rc::Rc<Vec<(String, String)>> {
        let Some(v) = &self.vault else { return std::rc::Rc::new(Vec::new()) };
        let (id, writes) = (v.id(), v.writes());
        let mut cache = self.conflict_cache.borrow_mut();
        if let Some((cid, cw, cpath)) = &cache.copies_key
            && *cid == id
            && *cw == writes
            && cpath == active
        {
            return cache.copies.clone();
        }
        let copies: Vec<(String, String)> = v
            .files()
            .keys()
            .filter_map(|path| md::conflict_origin(path).filter(|(orig, _)| orig == active).map(|(_, dev)| (path.clone(), dev)))
            .collect();
        let rc = std::rc::Rc::new(copies);
        cache.copies_key = Some((id, writes, active.to_string()));
        cache.copies = rc.clone();
        rc
    }

    /// Cached line-by-line diff between original and conflict copy text.
    pub fn conflict_line_diff(&self, orig: &str, conf: &str) -> std::rc::Rc<Vec<md::DiffLine>> {
        use std::hash::{Hash, Hasher};
        let hash = |s: &str| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            s.hash(&mut h);
            h.finish()
        };
        let key = (hash(orig), orig.len(), hash(conf), conf.len());
        let mut cache = self.conflict_cache.borrow_mut();
        if cache.diff_key == Some(key) {
            return cache.diff.clone();
        }
        let rc = std::rc::Rc::new(md::line_diff(orig, conf));
        cache.diff_key = Some(key);
        cache.diff = rc.clone();
        rc
    }

    /// Schedules idle text pre-warming (`Tx::prepare_text(ui::prepare_cold)`) 250 ms after opening
    /// a vault note or changing viewport/theme so initial frames finish undisturbed at 60 Hz while
    /// cold 1st `Ctrl+P` (Preview->Source) and 1st `Ctrl+Shift+K` (Command Palette) hit warm caches.
    fn poll_prepare(&mut self, t: f64, tx: &mut Tx) {
        if self.screen != Screen::Vault || !self.laid_out.get() || self.active_locked() {
            return;
        }
        let vw = self.view_w.get();
        let vw_bits = vw.to_bits();
        let dark = self.dark_mode(self.sys_dark.get());
        let set = self.settings();
        let left_vis = self.persist.left_open && !self.focus && vw >= SIDEBAR_DOCK_W;
        let right_vis = self.persist.right_open && !self.focus && self.active.is_some() && vw >= OUTLINE_DOCK_W;
        let wide = self.wide();
        let note_mode = self.note_mode();
        let has_active = self.active.is_some();
        let want_source = matches!(self.mode, Mode::Preview | Mode::Map | Mode::Board) && has_active && self.active_text().len() <= 2_000_000;
        let palette_same = self.prepared_key.as_ref().is_some_and(|p| {
            p.palette.dark == dark
                && p.palette.keymap_rev == self.keymap.rev
                && p.palette.note_mode == note_mode
                && p.palette.has_active == has_active
                && p.palette.panel_font == set.panel_font
        });
        if palette_same {
            if !want_source {
                self.prepare_due = None;
                return;
            }
            let text_key = self.active_text_key();
            if self.prepared_key.as_ref().and_then(|p| p.source.as_ref()).is_some_and(|s| {
                s.text.matches(text_key)
                    && s.vw_bits == vw_bits
                    && s.size == set.size
                    && s.font == set.font
                    && s.line_height == set.line_height
                    && s.sys_fonts_ready == self.sys_fonts_ready
                    && s.wide == wide
                    && s.left_vis == left_vis
                    && s.right_vis == right_vis
                    && s.dark == dark
            }) {
                self.prepare_due = None;
                return;
            }
        }
        if self.mode == Mode::Map && (self.map.glide.is_some() || self.map.relayout.is_some()) {
            return;
        }
        match self.prepare_due {
            None => {
                self.prepare_due = Some(t + 0.25);
                tx.wake_after(Duration::from_millis(250));
            }
            Some(due) if t >= due => {
                let source = want_source.then(|| SourcePrepareKey {
                    text: self.active_text_key().to_owned(),
                    vw_bits,
                    size: set.size,
                    font: set.font.clone(),
                    line_height: set.line_height,
                    sys_fonts_ready: self.sys_fonts_ready,
                    wide,
                    left_vis,
                    right_vis,
                    dark,
                });
                let palette = PalettePrepareKey {
                    dark,
                    keymap_rev: self.keymap.rev,
                    note_mode,
                    has_active,
                    panel_font: set.panel_font.clone(),
                };
                self.prepare_due = None;
                self.prepared_key = Some(PrepareKey { source, palette });
                tx.prepare_text(crate::ui::prepare_cold, None);
            }
            Some(due) => {
                tx.wake_after(Duration::from_secs_f64((due - t).max(0.01)));
            }
        }
    }

    pub fn set_waker(&mut self, w: rune::Waker) {
        self.writer.set_waker(w.clone());
        self.images.start(w.clone());
        self.theme_changed = Some(crate::watch::watch_theme(w.clone()));
        self.waker = Some(w);
        self.watch_vault();
        if crate::theme::is_system_font(&self.settings().font)
            || crate::theme::is_system_font(&self.settings().preview_font)
        {
            self.ensure_system_fonts_loaded();
        }
    }

    /// Triggers off-thread system font discovery if not yet complete, waking the UI via `waker`.
    pub fn ensure_system_fonts_loaded(&mut self) {
        if crate::theme::system_fonts_loaded().is_some() {
            self.sys_fonts_ready = true;
            return;
        }
        crate::theme::start_system_font_scan(self.waker.clone());
    }

    /// Toggles the inline system font picker in Settings for `slot` (`P-MD-08`).
    pub fn toggle_system_font_picker(&mut self, slot: FontSlot, tx: &mut Tx) {
        if self.sys_font_picker == Some(slot) {
            self.sys_font_picker = None;
            self.sys_font_query = TextEdit::new("");
        } else {
            self.sys_font_picker = Some(slot);
            self.sys_font_query = TextEdit::new("");
            self.sys_font_mono_only = false;
            self.ensure_system_fonts_loaded();
            tx.focus("sys-font-search", false);
        }
    }

    fn watch_vault(&mut self) {
        self.watcher = self.vault.as_ref().map(|v| {
            let only = (v.scope == Scope::Note).then(|| v.files().keys().cloned().collect());
            crate::watch::start(v.path.clone(), only, self.waker.clone(), self.watch_every)
        });
    }

    /// Takes changes other apps made to the folder. Clean notes reload in place; dirty notes
    /// pause autosave and surface an inline external-change conflict banner instead of silently
    /// overwriting the external edit on disk.
    fn apply_outside_changes(&mut self) -> bool {
        let Some(w) = &self.watcher else { return false };
        let c = match w.inbox.lock() {
            Ok(mut b) => std::mem::take(&mut *b),
            Err(_) => return false,
        };
        if c.changed.is_empty() && c.removed.is_empty() && !c.attachments_changed {
            return false;
        }
        let mut any = false;
        if c.attachments_changed {
            self.invalidate_attachments();
            self.images.forget_index();
            any = true;
        }
        let mut names_changed = false;
        for (rel, text) in c.changed {
            if crate::canvas::is_canvas(&rel) {
                self.ingest_external_canvas(&rel, text, true);
                any = true;
                continue;
            }
            let local_text = self
                .vault
                .as_ref()
                .and_then(|v| v.files().get(&rel))
                .map(String::as_str);
            match self.disk_sync.on_watcher_changed(&rel, text, local_text) {
                crate::disk_sync::WatcherChangeAction::Ignore { conflict_cleared } => {
                    if conflict_cleared {
                        if self.conflict_diff.as_deref() == Some(rel.as_str()) {
                            self.conflict_diff = None;
                        }
                        any = true;
                    }
                }
                crate::disk_sync::WatcherChangeAction::Conflict => {
                    any = true;
                }
                crate::disk_sync::WatcherChangeAction::IngestExternal { text } => {
                    self.ingest_external_note(&rel, text, false);
                    any = true;
                    names_changed = true;
                }
            }
        }
        for rel in c.removed {
            if crate::canvas::is_canvas(&rel) {
                if let Some(v) = &mut self.vault
                    && v.take_canvas(&rel).is_some()
                {
                    v.remove_times(&rel);
                    any = true;
                }
                if self.tabs.contains(&rel) {
                    self.close_tab(&rel);
                }
                if self.canvas.loaded_path.as_deref() == Some(rel.as_str()) {
                    self.canvas.clear();
                }
                self.recent.retain(|x| x != &rel);
                continue;
            }
            match self.disk_sync.on_watcher_removed(&rel) {
                crate::disk_sync::WatcherRemoveAction::Conflict => {
                    any = true;
                }
                crate::disk_sync::WatcherRemoveAction::RemoveNote => {
                    if let Some(v) = &mut self.vault
                        && v.take(&rel).is_some()
                    {
                        v.remove_times(&rel);
                        any = true;
                        names_changed = true;
                    }
                    self.purge_note_editors(&rel);
                    if self.tabs.contains(&rel) {
                        self.close_tab(&rel);
                    }
                    self.recent.retain(|x| x != &rel);
                    self.pinned.retain(|x| x != &rel);
                }
            }
        }
        if names_changed {
            self.rebuild_names();
            self.board_enforce_kanban(None);
        }
        any
    }

    /// Drains `WriteOutcome` reports from the background `tarn-writer` thread into `disk_sync`
    /// (`Written` advances confirmed disk rev + echo tracking, `Conflict` pauses autosave and
    /// surfaces the inline conflict banner, `Failed` keeps the note dirty for retry).
    fn poll_write_outcomes(&mut self) -> bool {
        let cur_root = self.vault.as_ref().map(|v| v.path.clone());
        let outcomes: Vec<crate::vault::WriteOutcome> = match self.writer.write_outcomes.lock() {
            Ok(mut q) => std::mem::take(&mut *q),
            Err(_) => return false,
        };
        if outcomes.is_empty() {
            return false;
        }
        let mut changed = false;
        for out in outcomes {
            match out {
                crate::vault::WriteOutcome::Written { root, rel, rev } => {
                    if cur_root.as_ref() != Some(&root) {
                        continue;
                    }
                    self.disk_sync.on_write_ok(&rel, &rev);
                }
                crate::vault::WriteOutcome::Failed { root, rel, rev } => {
                    if cur_root.as_ref() != Some(&root) {
                        continue;
                    }
                    self.disk_sync.on_write_failed(&rel, &rev);
                    changed = true;
                }
                crate::vault::WriteOutcome::Conflict { root, rel, attempted_rev, disk_text } => {
                    if cur_root.as_ref() != Some(&root) {
                        continue;
                    }
                    let local_text = self
                        .vault
                        .as_ref()
                        .and_then(|v| v.files().get(&rel))
                        .map(String::as_str);
                    match self.disk_sync.on_write_conflict(&rel, &attempted_rev, disk_text, local_text) {
                        crate::disk_sync::WriteConflictEffect::Cleared => {
                            if self.conflict_diff.as_deref() == Some(rel.as_str()) {
                                self.conflict_diff = None;
                            }
                            changed = true;
                        }
                        crate::disk_sync::WriteConflictEffect::Conflicted => {
                            changed = true;
                        }
                        crate::disk_sync::WriteConflictEffect::Unchanged => {}
                    }
                }
            }
        }
        changed
    }

    /// Unified external-change note ingestion shared by the folder watcher (`apply_outside_changes`),
    /// sync (`sync/app.rs::apply_sync`), and "Use disk" (`resolve_external_use_disk`): updates
    /// locked/unlocked state, updates `vault`, and routes through `sync_note_text_across_views` so
    /// every mounted editor (window, cards, Peek, Open beside, lifted, Map, Board) takes the new
    /// text with clamped carets (`F1`).
    pub(crate) fn ingest_external_note(&mut self, rel: &str, text: String, ensure_folders: bool) {
        self.disk_sync.seed_from_disk(rel, &text);
        self.note_reloaded(rel);
        if self.unlocked.contains_key(rel) {
            self.outside_locked_text(rel, text);
            return;
        }
        let old = self.files().get(rel).cloned();
        if let Some(v) = &mut self.vault {
            let now = now_ns();
            let (born_ns, mod_ns) = vault::file_times(&v.path.join(rel), now);
            if old.is_none() {
                v.set_born(rel.to_string(), born_ns);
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
            }
            v.set_modified(rel.to_string(), mod_ns);
            v.put(rel.to_string(), text.clone());
        }
        if crate::lock::is_locked(&text) {
            self.purge_note_editors(rel);
        } else {
            self.sync_note_text_across_views(rel, old.as_deref(), &text, None, true);
        }
    }

    /// Remaps all per-note state keyed by relative path when a note or folder is renamed.
    pub(crate) fn remap_note_path(&mut self, from: &str, to: &str) {
        if let Some(u) = self.unlocked.remove(from) {
            self.unlocked.insert(to.to_string(), u);
        }
        if let Some(e) = self.edits.remove(from) {
            self.edits.insert(to.to_string(), e);
        }
        self.disk_sync.remap_path(from, to);
        if self.conflict_diff.as_deref() == Some(from) {
            self.conflict_diff = Some(to.to_string());
        }
        self.reader.remap_position(from, to);
        if let Some(c) = self.outline_collapsed.remove(from) {
            self.outline_collapsed.insert(to.to_string(), c);
        }
        self.drop_map(from);
        self.board_remap_path(from, to);
        self.wysiwym_remap_path(from, to);
        self.remap_view_slots_note_path(from, to);
    }

    /// Dismisses any visible notice banner and clears its open-conflict link.
    pub(crate) fn dismiss_notice(&mut self) -> bool {
        if self.notice.take().is_some() {
            self.notice_open = None;
            true
        } else {
            false
        }
    }

    /// Linear mode (`Source` or `Preview`) to remember when entering Map from any mode.
    pub(crate) fn linear_back_mode(&self) -> Mode {
        match self.mode {
            Mode::Board => self.board.back,
            m => m,
        }
    }

    /// Current 0-based source line across all five modes.
    pub(crate) fn current_source_line(&self) -> usize {
        match self.mode {
            Mode::Source => {
                let text = self.active_text();
                let caret = self.active.as_deref().and_then(|a| self.edits.get(a)).map_or(0, |e| e.focus.min(text.len()));
                md::line_col(text, caret).0
            }
            Mode::Edit => {
                let text = self.active_text();
                let caret = self
                    .wysiwym_caret_global()
                    .map(|(_, f)| f.min(text.len()))
                    .unwrap_or_else(|| self.active.as_deref().and_then(|a| self.edits.get(a)).map_or(0, |e| e.focus.min(text.len())));
                md::line_col(text, caret).0
            }
            Mode::Preview => self.doc().blocks.get(self.top()).map_or(0, |b| b.lines.start),
            Mode::Map | Mode::Board => {
                let t = self.map_tree();
                t.nodes[self.map_selected()].own.start
            }
        }
    }

    /// Focuses Preview and lands on the block containing 0-based source `line`.
    pub(crate) fn land_preview_at_line(&mut self, line: usize, tx: &mut Tx) {
        let doc = self.doc();
        let block = doc.blocks.iter().rposition(|b| b.lines.start <= line).unwrap_or(0);
        self.keys_to_note(tx);
        if block == 0 {
            tx.scroll_to_instant(crate::reader::SCROLL, 0.0, 0.0);
        } else {
            self.land(block, false, tx);
        }
    }

    /// Runs one shared `TextEdit` undo or redo step on the active note; returns the pre-step text
    /// when the note actually changed.
    pub(crate) fn undo_note(&mut self, redo: bool) -> Option<String> {
        let before = self.active_text().to_string();
        let e = self.cur_edit();
        if redo {
            e.redo();
        } else {
            e.undo();
        }
        self.after_edit();
        (self.active_text() != before).then_some(before)
    }

    /// Writes the active hold's tilt state to `TARN_PROBE_STATE` during headless probe runs (B3).
    pub(crate) fn write_probe_state(&self) {
        if !rune::is_headless() {
            return;
        }
        let Some(path) = std::env::var_os("TARN_PROBE_STATE") else { return };
        let path = std::path::PathBuf::from(path);
        let payload = match self.board.hold.tilt(self.now.get()) {
            Some((key, lean)) => format!("{{\"tilt_key\":{},\"tilt\":{lean:.6}}}", serde_json::to_string(&key).unwrap_or_else(|_| "null".into())),
            None => "{\"tilt_key\":null,\"tilt\":0.0}".to_string(),
        };
        thread_local! {
            static LAST: std::cell::RefCell<Option<(std::path::PathBuf, String)>> = const { std::cell::RefCell::new(None) };
        }
        LAST.with(|last| {
            let mut slot = last.borrow_mut();
            if slot.as_ref().is_some_and(|(p, s)| *p == path && *s == payload) {
                return;
            }
            if std::fs::write(&path, &payload).is_ok() {
                *slot = Some((path, payload));
            }
        });
    }

    /// A text field gives no click event, so a click shows as a caret move or fresh `on_edit`
    /// access with no key and no text change. With Ctrl (⌘ on macOS) held, that click follows the
    /// link under the caret, even when the caret was already resting on the link.
    fn check_link_click(&mut self, tx: &mut Tx) -> bool {
        let accessed = std::mem::take(&mut self.editor_accessed);
        let key_moved = std::mem::take(&mut self.key_moved);
        if self.mode != Mode::Source {
            self.last_caret = None;
            return false;
        }
        let Some(a) = self.active.as_deref() else {
            self.last_caret = None;
            return false;
        };
        let Some(e) = self.edits.get(a) else { return false };
        let (anchor, focus, len, focused) = (e.anchor, e.focus, e.text.len(), e.focused);
        let same_doc = self.last_caret.as_ref().is_some_and(|l| l.0 == a && l.3 == len);
        let moved = same_doc && self.last_caret.as_ref().is_some_and(|l| (l.1, l.2) != (anchor, focus));
        let cmd_held = tx.mods().cmd || (!cfg!(target_os = "macos") && tx.mods().ctrl);
        let clicked = (moved || (same_doc && accessed)) && !key_moved && anchor == focus && focused && cmd_held;
        if let Some(l) = &mut self.last_caret
            && l.0 == a
        {
            l.1 = anchor;
            l.2 = focus;
            l.3 = len;
        } else {
            self.last_caret = Some((a.to_string(), anchor, focus, len));
        }
        if clicked {
            self.follow_link_at_caret(tx);
            return true;
        }
        false
    }

    /// Clears the failed MCP HTTP port lock so `sync_mcp_http` tries binding again.
    pub fn retry_mcp_http(&mut self) {
        self.mcp_http_failed_port = None;
        self.mcp_http_error = None;
    }

    /// Starts, updates or stops the HTTP MCP server to match the settings, and surfaces recent
    /// MCP client tool activity.
    fn sync_mcp_http(&mut self, tx: &mut Tx) -> bool {
        let m = &self.persist.settings.mcp;
        let want = m.enabled && m.transport == "http" && self.folder_open();
        let port: Option<u16> = m.port.parse().ok().filter(|p| *p > 0);
        if !want || port.is_none() {
            let had = self.mcp_http.take().is_some() || self.mcp_http_error.is_some();
            if want && port.is_none() {
                let msg = Some("not running · the port must be a number from 1 to 65535".to_string());
                let changed = self.mcp_http_error != msg;
                self.mcp_http_error = msg;
                return changed;
            }
            self.mcp_http_error = None;
            return had;
        }
        let port = port.unwrap_or(3917);
        let root_ref = self.vault.as_ref().map(|v| v.path.as_path()).unwrap_or(std::path::Path::new(""));
        let update_links = self.persist.settings.update_links;
        if let Some(srv) = &self.mcp_http {
            if srv.port == port {
                if let Ok(mut c) = srv.cfg.lock()
                    && (c.root.as_path() != root_ref || c.mcp != *m || c.update_links != update_links)
                {
                    *c = crate::mcp::HttpCfg { root: root_ref.to_path_buf(), mcp: m.clone(), update_links };
                }
                let calls = srv.activity.calls.load(std::sync::atomic::Ordering::SeqCst);
                if calls != self.mcp_seen_calls {
                    self.mcp_seen_calls = calls;
                    let last = srv.activity.last.lock().ok().and_then(|g| g.clone());
                    if let Some((label, ts)) = last {
                        self.mcp_last_activity = Some((label.clone(), ts));
                        self.toast(&format!("MCP · {label}"), tx);
                    }
                    return true;
                }
                return false;
            }
            self.mcp_http = None;
        }
        let cfg = crate::mcp::HttpCfg {
            root: root_ref.to_path_buf(),
            mcp: m.clone(),
            update_links,
        };
        if self.mcp_http_error.is_some() && self.mcp_http_failed_port == Some(port) {
            return false;
        }
        match crate::mcp::serve_http(port, cfg, self.waker.clone()) {
            Ok(srv) => {
                self.mcp_http = Some(srv);
                self.mcp_http_error = None;
                self.mcp_http_failed_port = None;
                self.mcp_seen_calls = 0;
            }
            Err(e) => {
                self.mcp_http_error = Some(format!("not running · port {port}: {e}"));
                self.mcp_http_failed_port = Some(port);
            }
        }
        true
    }

    pub fn flush_notes(&mut self) {
        self.flush_dirty_notes(true);
    }

    /// Writes dirty notes that are not paused by an unresolved external-change conflict.
    pub(crate) fn flush_dirty_notes(&mut self, trigger_sync: bool) {
        self.save_at = None;
        let Some(v) = &self.vault else { return };
        let root = v.path.clone();
        let files = v.files();
        let planned = self.disk_sync.prepare_flush(|rel| files.get(rel).map(String::as_str));
        let wrote = !planned.is_empty();
        for pw in planned {
            if let Some(text) = files.get(&pw.rel) {
                self.writer.send(Op::Write {
                    root: root.clone(),
                    rel: pw.rel,
                    text: text.clone(),
                    expect_rev: pw.expect_rev,
                });
            }
        }
        if trigger_sync && wrote {
            self.sync_after_save();
        }
    }

    pub fn flush_state(&mut self) {
        self.state_at = None;
        self.store_session();
        self.writer.send(Op::SaveState(Box::new(self.saved())));
    }

    /// Saves everything now, for quitting: queued disk work finishes, then unsaved notes are
    /// written on this thread, so nothing is lost when the process ends. Notes with unresolved
    /// external conflicts write to a conflict copy instead of overwriting the external edit.
    pub fn flush_all(&mut self) {
        self.save_at = None;
        self.writer.wait(Duration::from_secs(5));
        self.poll_write_outcomes();
        let dirty_paths = self.disk_sync.dirty_paths();
        if let Some(v) = &self.vault {
            let mut taken: BTreeSet<String> = v.files().keys().cloned().collect();
            for rel in dirty_paths {
                self.disk_sync.clear_dirty(&rel);
                let Some(text) = v.files().get(&rel) else { continue };
                let disk_diverged = self.disk_sync.has_conflict(&rel)
                    || self.disk_sync.confirmed_rev(&rel).is_some_and(|exp| {
                        std::fs::read_to_string(v.path.join(&rel))
                            .ok()
                            .is_some_and(|raw| vault::content_rev(&raw.replace("\r\n", "\n")) != exp)
                    });
                let target = if disk_diverged {
                    let c = crate::sync::conflict_path(&rel, &crate::sync::device_name(), &taken);
                    taken.insert(c.clone());
                    c
                } else {
                    rel.clone()
                };
                if let Err(e) = vault::write_note(&v.path, &target, text) {
                    eprintln!("tarn: could not save {target}: {e}");
                } else if target == rel {
                    self.disk_sync.seed_from_disk(&rel, text);
                }
            }
        }
        self.store_session();
        if let Some(v) = self.vault.as_ref().filter(|v| v.scope == Scope::Folder) {
            self.persist.last = Some(v.path.clone());
        }
        let _ = store::save(&self.saved());
    }

    pub(crate) fn mark_dirty(&mut self, rel: &str) {
        self.disk_sync.mark_dirty(rel);
        if self.disk_sync.has_conflict(rel) {
            return;
        }
        if self.save_at.is_none() {
            self.save_at = Some(self.now.get() + 0.5);
            // `poll` writes the note and only runs before a frame, so wake it: an edit that
            // brings no frame of its own (an undo) would otherwise wait for the next one.
            if let Some(w) = &self.waker {
                w();
            }
        }
    }

    /// Changes a note's text from outside a single editor's keystroke (a task box, link rewrite,
    /// board/map edit, conflict apply, etc.), routing through `sync_note_text_across_views` (`F1`).
    pub fn set_text(&mut self, rel: &str, text: String) {
        if self.unlocked.contains_key(rel) {
            self.store_unlocked(rel, text.clone());
            if self.active_view == crate::note_view::ViewId::Primary {
                self.sync_note_text_across_views(rel, None, &text, None, false);
            } else if let Some(e) = self.edits.get_mut(rel)
                && e.text != text
            {
                let (a, b) = (e.anchor.min(text.len()), e.focus.min(text.len()));
                e.replace_text(text);
                e.set_selection(a, b);
            }
            return;
        }
        if let Some(v) = &mut self.vault {
            v.put(rel.to_string(), text.clone());
            v.set_modified(rel.to_string(), now_ns());
        }
        self.mark_dirty(rel);
        if self.active_view == crate::note_view::ViewId::Primary {
            self.sync_note_text_across_views(rel, None, &text, None, false);
        } else if let Some(e) = self.edits.get_mut(rel)
            && e.text != text
        {
            let (a, b) = (e.anchor.min(text.len()), e.focus.min(text.len()));
            e.replace_text(text);
            e.set_selection(a, b);
        }
    }

    // ---------- Folders ----------

    pub fn refresh_counts(&mut self) {
        self.counts = self.persist.vaults.iter().map(|v| (v.path.clone(), vault::count_notes(&v.path))).collect();
        self.refresh_detected_vaults();
    }

    pub fn refresh_detected_vaults(&mut self) {
        let known: Vec<PathBuf> = self.persist.vaults.iter().map(|v| v.path.clone()).collect();
        self.detected_vaults = vault::detect_existing_vaults(&known);
    }

    pub fn load_vault(&mut self, path: &Path) -> std::io::Result<()> {
        let v = vault::load(path)?;
        self.enter(v);
        Ok(())
    }

    /// Opens `file` in Note mode, as a vault of its own rooted at its folder, and adds it to
    /// the Open list. A note new to the list opens in preview. False, with a notice, when it
    /// can't be read.
    pub fn open_note(&mut self, file: &Path) -> bool {
        let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        if self.note_path().as_ref() == Some(&file) {
            return true;
        }
        let old_idx = self.note_path().and_then(|cur| self.notes.iter().position(|n| n == &cur));
        self.park();
        let mut parked = self.parked.remove(&file);
        if parked.is_some() {
            // Its last edits are queued for the writer: read the file after them.
            self.writer.wait(Duration::from_secs(2));
        }
        match vault::load_one(&file) {
            Ok(v) => {
                let new = !self.notes.contains(&file);
                if new {
                    self.notes.push(file.clone());
                }
                let new_idx = self.notes.iter().position(|n| n == &file);
                // After `enter`, which keeps Folder mode's mode when Note mode starts.
                self.enter(v);
                if new {
                    self.mode = Mode::Preview;
                    self.want_editor_focus = false;
                }
                let dir = match (old_idx, new_idx) {
                    (Some(a), Some(b)) if b < a => -1,
                    (Some(_), _) => 1,
                    (None, _) => 0,
                };
                self.bump_tab(dir);
                let rel = self.active.clone().unwrap_or_default();
                // The map's camera and folds hold even when the text changed meanwhile.
                if let Some(m) = parked.as_mut().and_then(|p| p.map.take()) {
                    self.map.views.insert(rel.clone(), m);
                }
                if let Some(c) = parked.as_mut().and_then(|p| p.outline_collapsed.take()) {
                    self.outline_collapsed.insert(rel.clone(), c);
                    self.outline_collapse_gen = self.outline_collapse_gen.wrapping_add(1);
                }
                if let Some(p) = parked.filter(|p| self.files().get(&rel) == Some(&p.text)) {
                    if let Some(u) = p.unlocked {
                        self.unlocked.insert(rel.clone(), u);
                    }
                    if let Some(mut e) = p.edit {
                        e.focused = matches!(self.mode, Mode::Source | Mode::Edit);
                        self.edits.insert(rel, e);
                    }
                }
                if self.mode == Mode::Map {
                    self.place_due();
                }
                self.sync_mode_for_active_note(false, !new, None);
                if self.mode == Mode::Edit {
                    self.wysiwym_ensure_active();
                }
                self.want_editor_focus = matches!(self.mode, Mode::Source | Mode::Edit) || (matches!(self.mode, Mode::Map | Mode::Board) && self.active_locked());
                true
            }
            Err(e) => {
                self.notice = Some(format!("Could not open {}: {e}", store::tilde(&file)));
                false
            }
        }
    }

    /// Whether any parked Note-mode note currently holds decrypted plaintext in memory.
    pub(crate) fn parked_has_unlocked(&self) -> bool {
        self.parked.values().any(|p| p.unlocked.is_some())
    }

    /// Drops decrypted keys and editor buffers from every parked Note-mode note so
    /// `lock_all_notes` and idle auto-lock leave zero plaintext behind.
    pub(crate) fn clear_parked_unlocked(&mut self) {
        for p in self.parked.values_mut() {
            if p.unlocked.take().is_some() {
                p.edit = None;
            }
        }
    }

    /// Keeps the shown note's editor, unlocked text and map while another note shows in Note
    /// mode.
    fn park(&mut self) {
        self.map_settle();
        let Some(file) = self.note_path() else { return };
        let Some(rel) = self.active.clone() else { return };
        let Some(text) = self.files().get(&rel).cloned() else { return };
        let (edit, unlocked, map, outline_collapsed) = (
            self.edits.remove(&rel),
            self.unlocked.remove(&rel),
            self.map.views.remove(&rel),
            self.outline_collapsed.remove(&rel),
        );
        self.parked.insert(file, Parked { text, edit, unlocked, map, outline_collapsed });
    }

    /// Starts the app in Note mode on `file`, in zen; leaving zen shows the page with the
    /// sidebar collapsed.
    pub fn start_note(&mut self, file: &Path) -> bool {
        self.focus = self.open_note(file);
        self.focus
    }

    /// Takes `file` off Note mode's Open list. Closing the note shown shows the one above it,
    /// or the one below when it was first (SB-20).
    pub fn close_note(&mut self, file: &Path) {
        let Some(i) = self.notes.iter().position(|n| n == file) else { return };
        let shown = self.note_path().as_deref() == Some(file);
        self.notes.remove(i);
        self.reorder = None;
        // A closed note forgets its undo history and locks again.
        self.parked.remove(file);
        if !shown {
            return;
        }
        while let Some(next_i) = crate::sidebar::next_active(i, self.notes.len()) {
            let next = self.notes[next_i].clone();
            if self.open_note(&next) {
                // Showing the neighbour parked the closed note.
                self.parked.remove(file);
                self.tab_slide = if next_i < i { -1 } else { 1 };
                return;
            }
            self.notes.retain(|n| *n != next);
        }
        self.flush_notes();
        self.tabs.clear();
        self.edits.clear();
        self.renaming_folder = None;
        self.lock_job = None;
        self.unlocked.clear();
        self.active = None;
        self.bump_tab(0);
        self.focus = false;
    }

    /// The full path of the note shown in Note mode.
    pub fn note_path(&self) -> Option<PathBuf> {
        let v = self.vault.as_ref().filter(|v| v.scope == Scope::Note)?;
        Some(v.path.join(self.active.as_ref()?))
    }

    /// The full on-disk path of the active note, in Folder or Note mode.
    pub fn active_path(&self) -> Option<PathBuf> {
        let v = self.vault.as_ref()?;
        Some(v.path.join(self.active.as_ref()?))
    }

    /// Copies the active note's full path to the clipboard and shows a toast.
    pub fn copy_path(&mut self, tx: &mut Tx) {
        let Some(path) = self.active_path() else { return };
        tx.copy(path.to_string_lossy().into_owned());
        self.toast("Copied path", tx);
    }

    /// Copies the full on-disk path of an Open shelf tab (folder, Attachments gallery, or single-file note).
    pub fn copy_shelved_path(&mut self, t: &Shelved, tx: &mut Tx) {
        let path = match t {
            Shelved::Tab(p) | Shelved::Canvas(p) => self.vault.as_ref().map(|v| v.path.join(p)),
            Shelved::Attachments => self.vault.as_ref().map(|v| v.path.join(crate::images::ATTACHMENTS)),
            Shelved::File(f) => Some(f.clone()),
        };
        let Some(path) = path else { return };
        tx.copy(path.to_string_lossy().into_owned());
        self.toast("Copied path", tx);
    }

    /// Closes every Open shelf tab except `keep` and makes `keep` active.
    pub fn close_other_shelved(&mut self, keep: &Shelved, tx: &mut Tx) {
        match keep {
            Shelved::Tab(p) => {
                if !self.tabs.iter().any(|t| t == p) {
                    return;
                }
                if self.active.as_deref() != Some(p.as_str()) {
                    self.open_file(p, None, tx);
                }
                let others: Vec<String> = self.tabs.iter().filter(|t| t.as_str() != p.as_str()).cloned().collect();
                for o in others {
                    self.close_tab(&o);
                }
            }
            Shelved::Canvas(p) => {
                if !self.tabs.iter().any(|t| t == p) {
                    return;
                }
                if self.active.as_deref() != Some(p.as_str()) {
                    self.open_canvas(p, tx);
                }
                let others: Vec<String> = self.tabs.iter().filter(|t| t.as_str() != p.as_str()).cloned().collect();
                for o in others {
                    self.close_tab(&o);
                }
            }
            Shelved::Attachments => {
                let att = crate::attachments::ATTACHMENTS_TAB;
                if !self.tabs.iter().any(|t| t == att) {
                    return;
                }
                if self.active.as_deref() != Some(att) {
                    self.open_attachments(tx);
                }
                let others: Vec<String> = self.tabs.iter().filter(|t| t.as_str() != att).cloned().collect();
                for o in others {
                    self.close_tab(&o);
                }
            }
            Shelved::File(f) => {
                if !self.notes.iter().any(|n| n == f) {
                    return;
                }
                if self.note_path().as_ref() != Some(f) {
                    self.open_note(f);
                }
                let others: Vec<PathBuf> = self.notes.iter().filter(|n| *n != f).cloned().collect();
                for o in others {
                    self.close_note(&o);
                }
            }
        }
        self.keys_to_note(tx);
    }

    /// Closes every open tab in the Open shelf (Folder mode or Note mode).
    pub fn close_all_tabs(&mut self, tx: &mut Tx) {
        if self.note_mode() {
            let all: Vec<PathBuf> = self.notes.clone();
            for f in all {
                self.close_note(&f);
            }
        } else {
            let all: Vec<String> = self.tabs.clone();
            for t in all {
                self.close_tab(&t);
            }
        }
        self.keys_to_note(tx);
    }

    /// Collapses every expanded folder in the vault tree.
    pub fn collapse_all_folders(&mut self) {
        if self.note_mode() {
            return;
        }
        self.expanded.clear();
        self.persist_later();
    }

    /// Reveals `folder` (and `note` inside it) in the sidebar file tree, opening the sidebar if needed.
    pub fn reveal_folder_in_sidebar(&mut self, folder: &str, note: &str, tx: &mut Tx) {
        if self.note_mode() {
            return;
        }
        self.query = TextEdit::new("");
        self.persist.sidebar.unfold(crate::sidebar::Section::Vault);
        self.expand_ancestors(note);
        if !folder.is_empty() {
            self.expanded.insert(folder.to_string());
        }
        self.tree_reveal = Some(note.to_string());
        self.show_left(tx);
        self.persist_later();
    }

    /// Opens the active Note-mode file's parent directory as a full Folder vault, keeping the note open.
    pub fn open_note_folder(&mut self, tx: &mut Tx) {
        if !self.note_mode() {
            return;
        }
        let Some(dir) = self.vault.as_ref().map(|v| v.path.clone()) else { return };
        let file = self.active.clone();
        self.open_vault(dir, tx);
        if let Some(f) = file
            && self.files().contains_key(&f)
        {
            self.open_file(&f, None, tx);
        }
    }

    /// Ctrl+O: the quick switcher, or in Note mode the system's file picker.
    pub fn quick_open(&mut self, tx: &mut Tx) {
        if !self.note_mode() {
            return self.open_palette(PalMode::Files, tx);
        }
        let directory = self.vault.as_ref().map(|v| v.path.clone());
        let options = FileDialogOptions { title: "Open a note".into(), directory, ..Default::default() }.filter("Markdown", &["md", "markdown"]);
        tx.open_file(options, |s: &mut App, result, tx| match result {
            Ok(Some(path)) => {
                // A new note opens in preview, where the editor leaves with the keyboard.
                s.open_note(&path);
                s.keys_to_note(tx);
            }
            Ok(None) => {}
            Err(e) => s.notice = Some(format!("Could not show the file picker: {e}")),
        });
    }

    /// Makes `v` the open vault. A folder takes the session it was left with and joins the list;
    /// a note in Note mode is its only tab, with the sidebar collapsed.
    fn enter(&mut self, v: Vault) {
        self.map_new_notes();
        self.flush_notes();
        self.store_session();
        self.closed_tabs.clear();
        self.nav_back.clear();
        self.nav_fwd.clear();
        match v.scope {
            Scope::Folder => {
                self.notes.clear();
                self.parked.clear();
                if let Some(left) = self.folder_left.take() {
                    self.persist.left_open = left;
                    self.mode = Mode::from_id(&self.persist.mode);
                }
                self.focus = false;
            }
            Scope::Note => {
                if self.folder_left.is_none() {
                    self.folder_left = Some(self.persist.left_open);
                    self.persist.left_open = false;
                }
            }
        }
        let path = v.path.clone();
        let saved = match v.scope {
            Scope::Folder => self.persist.sessions.get(&*path.to_string_lossy()).cloned(),
            Scope::Note => None,
        };
        let has_saved = saved.is_some();
        let ses = match v.scope {
            Scope::Folder => saved.unwrap_or_default(),
            Scope::Note => {
                let only: Vec<String> = v.files().keys().cloned().collect();
                Session { active: only.first().cloned(), tabs: only, ..Default::default() }
            }
        };
        let has_att = v.scope == Scope::Folder && v.path.join(crate::images::ATTACHMENTS).is_dir();
        let tab_ok = |p: &String| {
            v.files().contains_key(p)
                || v.canvases().contains_key(p)
                || (has_att && p == crate::attachments::ATTACHMENTS_TAB)
        };
        self.tabs = ses.tabs.into_iter().filter(tab_ok).collect();
        self.active = ses.active.filter(tab_ok).or_else(|| self.tabs.first().cloned());
        self.canvas.clear();
        self.note_views.clear();
        self.view_slots.clear();
        self.tab_slide = 0;
        self.recent = ses.recent.into_iter().filter(|p| v.files().contains_key(p)).collect();
        if self.recent.is_empty() {
            self.recent = self.tabs.iter().filter(|p| v.files().contains_key(*p)).cloned().collect();
        }
        self.attachments.reset();
        self.expanded = ses.expanded.into_iter().collect();
        self.pinned.clear();
        if v.scope == Scope::Folder {
            for p in ses.pinned {
                if v.files().contains_key(&p) && !self.pinned.contains(&p) {
                    self.pinned.push(p);
                }
            }
            self.note_sort = ses.sort;
        } else {
            self.note_sort = crate::sidebar::NoteSort::Name;
        }
        self.board.expanded.clear();
        self.wysiwym_clear();
        self.reader.fm_expanded.clear();
        self.reader.details_open.clear();
        self.reader.mermaid_source.clear();
        self.reader.code_expanded.clear();
        self.reader.code_wrapped.clear();
        self.outline_query = TextEdit::new("");
        self.outline_filter_open = false;
        self.outline_collapsed.clear();
        self.outline_collapse_gen = self.outline_collapse_gen.wrapping_add(1);
        self.board.note_modes = ses
            .note_modes
            .into_iter()
            .filter(|(p, _)| v.files().contains_key(p))
            .map(|(p, m)| (p, Mode::from_id(&m)))
            .collect();
        self.tree_reveal = None;
        // Preserve a saved session's explicitly empty `expanded: []` (SB-134). Only auto-expand
        // ancestors (and `Canvases` when canvases exist) when no saved session exists for this vault.
        if !has_saved && self.expanded.is_empty() {
            if let Some(a) = self.active.clone() {
                self.expand_ancestors(&a);
                self.tree_reveal = Some(a);
            }
            if v.scope == Scope::Folder && !v.canvases().is_empty() {
                self.expanded.insert(crate::canvas::CANVASES_DIR.to_string());
            }
        }
        if v.scope == Scope::Folder {
            self.persist.vaults.retain(|r| r.path != path);
            self.persist.vaults.insert(0, VaultRef { name: v.name.clone(), path: path.clone() });
            self.persist.last = Some(path);
        }
        self.disk_sync.reset_from_vault(v.files().iter());
        self.conflict_diff = None;
        self.vault = Some(v);
        self.sync_active_canvas_parse();
        self.edits.clear();
        self.renaming_folder = None;
        self.lock_job = None;
        // An Undo offer puts a note back into the folder it left, so it ends with that folder.
        self.deleted = None;
        self.notice_open = None;
        self.trash_entries.clear();
        // Paths name notes only within one vault: a note unlocked in the last one locks again.
        self.unlocked.clear();
        self.rebuild_names();
        self.purge_and_refresh_trash();
        if self.waker.is_some() {
            self.watch_vault();
        }
        self.screen = Screen::Vault;
        self.creating = None;
        self.query = TextEdit::new("");
        self.search_open = false;
        self.res_focus = None;
        self.search_opened_sidebar = false;
        self.reset_search_busy();
        self.layers.clear();
        self.renaming = None;
        self.ensure_edit();
        self.sync_mode_for_active_note(false, has_saved || self.persist.loaded_from_disk, None);
        if self.mode == Mode::Source
            && let Some(e) = self.cur_edit_opt()
        {
            e.focused = true;
        }
        if self.mode == Mode::Edit {
            self.wysiwym_ensure_active();
        }
        self.want_editor_focus = matches!(self.mode, Mode::Source | Mode::Edit) || (matches!(self.mode, Mode::Map | Mode::Board) && self.active_locked());
        self.persist_later();
        self.sync_auto(0.5);
    }

    /// A folder from the list is open, not a note on its own.
    pub fn folder_open(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| v.scope == Scope::Folder)
    }

    /// Note mode: notes opened as files, each in a vault of its own.
    pub fn note_mode(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| v.scope == Scope::Note)
    }

    /// Note mode has no folder to add notes or folders to, rename, move or delete them in:
    /// says so and returns true.
    pub fn refuse_in_note_mode(&mut self) -> bool {
        let note = self.note_mode();
        if note {
            self.notice = Some("This note is open as a file. Open its folder to add, rename, move or delete notes.".into());
        }
        note
    }

    pub fn open_vault(&mut self, path: PathBuf, tx: &mut Tx) {
        match self.load_vault(&path) {
            Ok(()) => {
                if let Some(v) = &self.vault {
                    tx.set_title(format!("{} · Tarn", v.name));
                }
                self.focus_editor(tx);
            }
            Err(e) => self.notice = Some(format!("Could not open {}: {e}", store::tilde(&path))),
        }
    }

    pub fn open_folder_dialog(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Open a folder of notes".into(), directory: Some(store::documents_dir()), ..Default::default() };
        tx.open_folder(options, |s: &mut App, result, tx| match result {
            Ok(Some(path)) => s.open_vault(path, tx),
            Ok(None) => {}
            Err(e) => s.notice = Some(format!("Could not show the folder picker: {e}")),
        });
    }

    pub fn go_welcome(&mut self, tx: &mut Tx) {
        self.flush_notes();
        self.store_session();
        self.screen = Screen::Welcome;
        self.search_open = false;
        self.search_opened_sidebar = false;
        self.reset_search_busy();
        self.layers.clear();
        self.focus = false;
        self.renaming = None;
        if self.folder_open() {
            self.persist.last = None;
        }
        self.watcher = None;
        self.refresh_counts();
        self.persist_later();
        tx.set_title("Tarn");
    }

    pub fn new_vault_path(&self) -> PathBuf {
        let name = self.creating.as_ref().map_or("", |e| e.text.trim());
        let name = md::clean_name(if name.is_empty() { "Untitled notebook" } else { name });
        store::documents_dir().join(name)
    }

    pub fn create_vault(&mut self, tx: &mut Tx) {
        let path = self.new_vault_path();
        if let Err(e) = std::fs::create_dir_all(&path) {
            self.notice = Some(format!("Could not create {}: {e}", store::tilde(&path)));
            return;
        }
        self.open_vault(path, tx);
    }

    pub fn forget_vault(&mut self, path: &Path, tx: &mut Tx) {
        let idx = self.persist.vaults.iter().position(|v| v.path == path);
        self.persist.vaults.retain(|v| v.path != path);
        self.persist_later();
        if self.screen == Screen::Welcome {
            self.refresh_detected_vaults();
            let target = match (idx, self.persist.vaults.len()) {
                (Some(i), n) if n > 0 => format!("recent-{}", i.min(n - 1)),
                _ => "create".to_string(),
            };
            tx.focus(&target, tx.by_keys());
        }
    }

    pub fn reset_sample(&mut self, tx: &mut Tx) {
        let path = match create_fresh_sample_folder() {
            Ok(p) => p,
            Err(e) => {
                self.notice = Some(format!("Could not restore the sample notes: {e}"));
                return;
            }
        };
        let tabs: Vec<String> = crate::sample::TABS.iter().map(|s| s.to_string()).collect();
        let expanded: Vec<String> = crate::sample::EXPANDED.iter().map(|s| s.to_string()).collect();
        self.persist.sessions.insert(
            path.to_string_lossy().into_owned(),
            Session { tabs: tabs.clone(), active: Some(tabs[0].clone()), recent: tabs, expanded, ..Default::default() },
        );
        self.open_vault(path, tx);
        if let Some(e) = self.cur_edit_opt() {
            e.set_selection(0, 0);
        }
    }

    // ---------- Notes ----------

    pub fn ensure_edit(&mut self) {
        if let Some(a) = self.active.clone() {
            self.ensure_edit_of(&a);
        }
    }

    pub(crate) fn ensure_edit_of(&mut self, rel: &str) {
        if !self.edits.contains_key(rel) {
            let mut e = TextEdit::new(self.note_text(rel).unwrap_or_default());
            e.set_selection(0, 0);
            self.edits.insert(rel.to_string(), e);
        }
    }

    /// Note `rel`'s bytes `r` become `with` as one step of its editor's undo history, so undo
    /// in any mode takes the change back, then the note saves as `set_text` does. The caret
    /// keeps its place in the text around the change.
    pub fn splice_note(&mut self, rel: &str, r: std::ops::Range<usize>, with: &str) {
        self.board_cancel_hold();
        let Some(base) = self.note_text(rel).map(str::to_string) else { return };
        let text = format!("{}{with}{}", &base[..r.start], &base[r.end..]);
        self.ensure_edit_of(rel);
        if let Some(e) = self.edits.get_mut(rel) {
            if e.text != base {
                e.replace_text(base);
            }
            let (a, f) = (e.anchor, e.focus);
            let shift = |p: usize| if p <= r.start { p } else if p >= r.end { p + with.len() - r.len() } else { r.start };
            e.undo_group(|e| {
                e.set_selection(r.start, r.end);
                e.insert(with);
            });
            e.set_selection(shift(a), shift(f));
        }
        self.set_text(rel, text);
    }

    pub fn cur_edit_opt(&mut self) -> Option<&mut TextEdit> {
        let a = self.active.clone()?;
        self.edits.get_mut(&a)
    }

    /// The active note's editor. The view only builds the editor while a note is active.
    pub fn cur_edit(&mut self) -> &mut TextEdit {
        self.ensure_edit();
        let key = self.active.clone().unwrap_or_default();
        self.edits.entry(key).or_insert_with(|| TextEdit::new(""))
    }

    /// The editor's text changed: keep the folder copy in step and save soon.
    /// Records user interaction on the app clock so idle auto-lock resets its timer.
    pub fn touch_activity(&self) {
        self.last_activity.set(self.now.get());
    }

    pub fn after_edit(&mut self) {
        self.touch_activity();
        self.zen_record_keystroke();
        self.wstate.follow = true;
        let writing_with_foot = self.writing() && self.foot_shows();
        let typewriter = self.settings().typewriter_scroll;
        self.reader.reveal.on_editor_edit(writing_with_foot, typewriter);
        let Some(a) = self.active.clone() else { return };
        if self.unlocked.contains_key(&a) {
            let changed = self.edits.get(&a).is_some_and(|e| self.unlocked.get(&a).is_some_and(|u| u.text != e.text));
            if changed && let Some(text) = self.edits.get(&a).map(|e| e.text.clone()) {
                self.store_unlocked(&a, text.clone());
                if self.active_view == crate::note_view::ViewId::Primary {
                    self.sync_note_text_across_views(&a, None, &text, Some(&crate::note_view::ViewId::Primary), false);
                }
            }
            return;
        }
        if self.note_locked(&a) {
            return;
        }
        let changed = self.edits.get(&a).is_some_and(|e| self.vault.as_ref().is_some_and(|v| v.files().get(&a).map(String::as_str) != Some(e.text.as_str())));
        if changed && let Some(text) = self.edits.get(&a).map(|e| e.text.clone()) {
            let old_key = self.active_text_key().to_owned();
            let old_text = self.vault.as_mut().and_then(|v| {
                let prev = v.replace(a.clone(), text.clone());
                v.set_modified(a.clone(), now_ns());
                prev
            });
            if self.vault.is_some() {
                self.mark_dirty(&a);
            }
            if let Some(old_text) = old_text {
                let new_key = self.active_text_key().to_owned();
                self.on_single_line_edit(old_key, new_key, &old_text, self.active_text());
            }
            self.board_enforce_kanban(None);
            if self.active_view == crate::note_view::ViewId::Primary {
                self.sync_note_text_across_views(&a, None, &text, Some(&crate::note_view::ViewId::Primary), false);
            }
        }
    }

    pub fn focus_editor(&mut self, tx: &mut Tx) {
        if self.active_view != crate::note_view::ViewId::Primary {
            if !self.active_locked() {
                if self.mode == Mode::Edit {
                    self.wysiwym_ensure_active();
                }
                tx.focus(self.vk("editor"), false);
            }
            return;
        }
        if self.active_locked() {
            tx.focus(crate::focus::UNLOCK_PASS, false);
            self.want_editor_focus = !self.laid_out.get();
        } else if matches!(self.active_layout(), Some(crate::layout::Layout::File(Mode::Source | Mode::Edit))) {
            if self.mode == Mode::Edit {
                self.wysiwym_ensure_active();
            }
            tx.focus("editor", false);
            self.want_editor_focus = !self.laid_out.get();
        }
    }

    /// Opens `dir` at startup, optionally activating `note` and expanding its ancestor folders.
    pub(crate) fn open_startup(&mut self, dir: &Path, note: Option<&str>) {
        if self.load_vault(dir).is_err() {
            self.screen = Screen::Welcome;
        } else if let Some(n) = note.filter(|n| self.files().contains_key(*n)) {
            if !self.tabs.iter().any(|t| t == n) {
                self.tabs.push(n.to_string());
            }
            self.expand_ancestors(n);
            self.active = Some(n.to_string());
            self.tree_reveal = Some(n.to_string());
            self.ensure_edit();
            self.sync_mode_for_active_note(false, self.persist.loaded_from_disk, None);
            if self.mode == Mode::Edit {
                self.wysiwym_ensure_active();
            }
            self.want_editor_focus = matches!(self.mode, Mode::Source | Mode::Edit) || self.active_locked();
        }
    }

    /// Expands every ancestor folder of `path` in the vault tree.
    pub(crate) fn expand_ancestors(&mut self, path: &str) {
        let mut d = md::dir(path).to_string();
        while !d.is_empty() {
            self.expanded.insert(d.clone());
            d = md::dir(&d).to_string();
        }
    }

    /// Whether every ancestor folder of `path` is currently expanded in the vault tree.
    pub(crate) fn ancestors_expanded(&self, path: &str) -> bool {
        let mut d = md::dir(path);
        while !d.is_empty() {
            if !self.expanded.contains(d) {
                return false;
            }
            d = md::dir(d);
        }
        true
    }

    /// Whether the vault tree (`side-scroll`) is currently visible in the sidebar or its drawer.
    pub(crate) fn tree_visible(&self) -> bool {
        self.screen == Screen::Vault
            && !self.note_mode()
            && !self.focus
            && self.sidebar_open()
            && self.query.text.trim().is_empty()
            && self.side_folded() != Some(crate::sidebar::Section::Vault)
    }

    /// Scrolls `side-scroll` to show `tree_reveal` once the vault tree is visible.
    fn reveal_tree(&mut self, tx: &mut Tx) {
        if !self.tree_visible() {
            return;
        }
        let Some(path) = self.tree_reveal.take() else { return };
        if self.files().contains_key(&path) && self.ancestors_expanded(&path) {
            tx.scroll_into_view_in("side-scroll", crate::folders::row_key("file", &path));
        } else if self.canvases().contains_key(&path) && self.ancestors_expanded(&path) {
            tx.scroll_into_view_in("side-scroll", crate::folders::row_key("canvas", &path));
        }
    }

    pub(crate) fn bump_tab(&mut self, dir: i8) {
        self.tab_gen = self.tab_gen.wrapping_add(1);
        self.tab_slide = dir;
        self.mode_swapped = false;
        self.mode_source = crate::motion::InputSource::Keyboard;
        self.outline_query = TextEdit::new("");
        self.outline_filter_open = false;
    }

    pub fn open_file(&mut self, path: &str, sel: Option<Sel>, tx: &mut Tx) {
        if self.files().get(path).is_none() {
            return;
        }
        if self.active_view != crate::note_view::ViewId::Primary {
            self.pending_view_nav = Some(path.to_string());
            return;
        }
        self.search_opened_sidebar = false;
        let old_idx = self.active.as_ref().and_then(|a| self.tabs.iter().position(|t| t == a));
        if !self.tabs.iter().any(|t| t == path) {
            self.tabs.push(path.to_string());
            self.reorder = None;
        }
        let new_idx = self.tabs.iter().position(|t| t == path);
        let changed = self.active.as_deref() != Some(path);
        let from = self.active.replace(path.to_string());
        if changed {
            self.wysiwym_commit_active();
            self.conflict_diff = None;
            if !self.nav_jumping
                && let Some(prev) = from.as_ref()
                && self.files().contains_key(prev)
                && self.nav_back.last() != Some(prev)
            {
                self.nav_back.push(prev.clone());
                if self.nav_back.len() > 64 {
                    self.nav_back.remove(0);
                }
                self.nav_fwd.clear();
            }
            self.cancel_unlock_job();
            let dir = match (old_idx, new_idx) {
                (Some(a), Some(b)) if b < a => -1,
                (Some(_), _) => 1,
                (None, _) => 0,
            };
            self.bump_tab(dir);
        }
        self.expand_ancestors(path);
        self.tree_reveal = Some(path.to_string());
        self.recent.retain(|x| x != path);
        self.recent.insert(0, path.to_string());
        self.recent.truncate(30);
        self.renaming = None;
        let force_source = sel.is_some_and(|s| s.force_source);
        if force_source {
            self.mode = Mode::Source;
        }
        self.ensure_edit();
        if changed || force_source {
            self.sync_mode_for_active_note(force_source, false, Some(tx));
        }
        if changed && self.mode == Mode::Map {
            self.place_due();
        }
        if let Some(s) = sel {
            if let Some(e) = self.cur_edit_opt() {
                let n = e.text.len();
                e.set_selection(s.start.min(n), s.end.min(n));
                e.break_history_group();
            }
            if let Some(line) = s.line.filter(|_| self.mode == Mode::Source) {
                self.place_line(line, tx);
            } else if self.mode == Mode::Edit {
                let line = s.line.unwrap_or_else(|| md::line_col(self.active_text(), s.start).0);
                self.wysiwym_enter_at(line, Some(s.start), tx);
            }
        } else if changed {
            self.switch_reading(from.as_deref(), path, tx);
            if self.mode == Mode::Edit {
                self.wysiwym_ensure_active();
            }
        }
        self.focus_editor(tx);
        self.persist_later();
    }

    pub fn close_tab(&mut self, p: &str) {
        if let Some(file) = self.note_path().filter(|_| self.active.as_deref() == Some(p)) {
            return self.close_note(&file);
        }
        let Some(i) = self.tabs.iter().position(|x| x == p) else { return };
        self.tabs.remove(i);
        if self.closed_tabs.last().map(String::as_str) != Some(p) {
            self.closed_tabs.push(p.to_string());
            if self.closed_tabs.len() > 32 {
                self.closed_tabs.remove(0);
            }
        }
        self.reorder = None;
        self.wysiwym_commit_active();
        self.edits.remove(p);
        if self.wysiwym.active.as_ref().is_some_and(|ab| ab.rel == p) {
            self.wysiwym.active = None;
        }
        self.wysiwym.remembered_line.remove(p);
        self.drop_map(p);
        self.board.expanded.remove(p);
        self.reader.fm_expanded.remove(p);
        self.reader.details_open.retain(|(path, _), _| path != p);
        self.reader.mermaid_source.retain(|(path, _)| path != p);
        self.reader.code_expanded.retain(|(path, _)| path != p);
        self.reader.code_wrapped.retain(|(path, _)| path != p);
        self.outline_collapsed.remove(p);
        // A closed note locks again.
        self.unlocked.remove(p);
        if self.active.as_deref() == Some(p) {
            self.conflict_diff = None;
            let next = crate::sidebar::next_active(i, self.tabs.len());
            self.active = next.map(|n| self.tabs[n].clone());
            self.bump_tab(match next {
                Some(n) if n < i => -1,
                Some(_) => 1,
                None => 0,
            });
            if self.active.is_none() {
                self.focus = false;
            }
            // The note that shows now has its editor, so its text shows at once.
            self.ensure_edit();
            self.sync_mode_for_active_note(false, false, None);
            if self.mode == Mode::Map {
                self.place_due();
            }
        }
        self.renaming = None;
        self.persist_later();
    }

    /// Reopens the most recently closed tab in this folder (`app.reopen-tab`, `Ctrl+Shift+T`).
    pub fn reopen_tab(&mut self, tx: &mut Tx) {
        if self.note_mode() {
            return;
        }
        while let Some(p) = self.closed_tabs.pop() {
            if p == crate::attachments::ATTACHMENTS_TAB && self.has_attachments_folder() && !self.tabs.contains(&p) {
                self.open_attachments(tx);
                return;
            }
            if crate::canvas::is_canvas(&p) && self.canvases().contains_key(&p) && !self.tabs.contains(&p) {
                self.open_canvas(&p, tx);
                return;
            }
            if self.files().contains_key(&p) && !self.tabs.contains(&p) {
                self.open_file(&p, None, tx);
                return;
            }
        }
    }

    /// Starts renaming `path` from the file tree (`F2`): opens it if needed, then focuses rename.
    pub fn rename_note_path(&mut self, path: &str, tx: &mut Tx) {
        if self.refuse_in_note_mode() || !self.files().contains_key(path) {
            return;
        }
        if self.active.as_deref() != Some(path) {
            self.open_file(path, None, tx);
        }
        self.start_rename(tx);
    }

    /// The Open shelf's tabs in their order: in Folder mode the tabs whose notes exist (plus the
    /// live Attachments Gallery Tab when open), in Note mode the notes opened as files.
    pub fn shelf(&self) -> Vec<Shelved> {
        if self.note_mode() {
            return self.notes.iter().cloned().map(Shelved::File).collect();
        }
        self.tabs
            .iter()
            .filter_map(|t| {
                if t == crate::attachments::ATTACHMENTS_TAB {
                    Some(Shelved::Attachments)
                } else if crate::canvas::is_canvas(t) && self.canvases().contains_key(t) {
                    Some(Shelved::Canvas(t.clone()))
                } else if self.files().contains_key(t) {
                    Some(Shelved::Tab(t.clone()))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Whether the sidebar shows the Open shelf: only in Note mode, where there is no vault tree
    /// (SB-119). Folder mode moves open-tab switching to the top bar's `tabs-menu-btn` dropdown.
    pub fn shelf_shows(&self) -> bool {
        self.note_mode()
    }

    /// The folded section as the sidebar draws it. Only a shown shelf and the vault under it
    /// fold, so with the shelf hidden nothing is folded and the stored fold waits (SB-125).
    pub fn side_folded(&self) -> Option<crate::sidebar::Section> {
        self.persist.sidebar.folded.filter(|_| self.shelf_shows())
    }

    /// The shelf's active tab.
    pub fn shelved(&self) -> Option<Shelved> {
        if self.note_mode() {
            return self.note_path().map(Shelved::File);
        }
        let a = self.active.as_ref()?;
        if !self.tabs.contains(a) {
            return None;
        }
        if a == crate::attachments::ATTACHMENTS_TAB {
            Some(Shelved::Attachments)
        } else if crate::canvas::is_canvas(a) {
            Some(Shelved::Canvas(a.clone()))
        } else {
            Some(Shelved::Tab(a.clone()))
        }
    }

    /// Closes a tab of the shelf (SB-20).
    pub fn close_shelved(&mut self, t: &Shelved) {
        match t {
            Shelved::Tab(p) | Shelved::Canvas(p) => self.close_tab(p),
            Shelved::Attachments => self.close_tab(crate::attachments::ATTACHMENTS_TAB),
            Shelved::File(f) => self.close_note(f),
        }
    }

    /// Switches to `t` from the Open shelf or top-bar tabs dropdown, closes any drawer, and hands
    /// keys to the note.
    pub(crate) fn activate_shelved(&mut self, t: &Shelved, tx: &mut Tx) {
        if self.shelved().as_ref() != Some(t) {
            match t {
                Shelved::Tab(p) => self.open_file(p, None, tx),
                Shelved::Canvas(p) => self.open_canvas(p, tx),
                Shelved::Attachments => self.open_attachments(tx),
                Shelved::File(f) => {
                    self.open_note(f);
                }
            }
        }
        self.close_drawer(tx);
        self.keys_to_note(tx);
    }

    /// Opens or toggles the top-bar open tabs dropdown anchored at `pos`.
    pub fn toggle_tabs_menu(&mut self, pos: (f32, f32), tx: &mut Tx) {
        if self.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::OpenTabs)) {
            self.close_layer(tx);
        } else if !self.shelf().is_empty() {
            self.open_menu(crate::layer::MenuOf::OpenTabs, pos, tx);
        }
    }

    /// Closes `t` from inside `MenuOf::OpenTabs`. Closes the menu and hands keys to the note if
    /// no tabs remain; otherwise keeps the dropdown open over the updated page context and, when
    /// `focus_next` is true (keyboard Delete/Backspace), focuses the replacement tab row.
    pub fn close_tab_in_dropdown(&mut self, t: &Shelved, focus_next: bool, tx: &mut Tx) {
        let Some(i) = self.shelf().iter().position(|x| x == t) else { return };
        self.close_shelved(t);
        let shelf = self.shelf();
        if shelf.is_empty() {
            self.close_layer(tx);
            self.keys_to_note(tx);
        } else {
            self.refresh_open_tabs_menu_context();
            if focus_next
                && let Some(n) = crate::sidebar::next_active(i, shelf.len())
            {
                tx.focus(format!("tabs-item:{}", shelf[n].key()), true);
            }
        }
    }

    /// Switches to the 0-based tab `index` in the Open shelf (`Ctrl+1`..`Ctrl+9`).
    pub fn switch_tab_index(&mut self, index: usize, tx: &mut Tx) {
        let shelf = self.shelf();
        let Some(target) = shelf.get(index).cloned() else { return };
        self.activate_shelved(&target, tx);
    }

    /// Switches to the next (`forward`) or previous tab in the Open shelf, wrapping around
    /// (`Ctrl+Tab` / `Ctrl+Shift+Tab`).
    pub fn step_tab(&mut self, forward: bool, tx: &mut Tx) {
        let shelf = self.shelf();
        if shelf.len() < 2 {
            return;
        }
        let cur = self.shelved().and_then(|on| shelf.iter().position(|t| t == &on)).unwrap_or(0);
        let next = if forward { (cur + 1) % shelf.len() } else { (cur + shelf.len() - 1) % shelf.len() };
        self.activate_shelved(&shelf[next], tx);
        self.tab_slide = if forward { 1 } else { -1 };
    }

    /// Moves the shelf's tab at `from` to `to`, both places among the tabs it shows (SB-21,
    /// SB-85). The order is kept with the folder's session.
    pub fn move_shelved(&mut self, from: usize, to: usize) {
        let shelf = self.shelf();
        let (Some(a), Some(b)) = (shelf.get(from), shelf.get(to)) else { return };
        fn tab_id(s: &Shelved) -> Option<&str> {
            match s {
                Shelved::Tab(p) | Shelved::Canvas(p) => Some(p.as_str()),
                Shelved::Attachments => Some(crate::attachments::ATTACHMENTS_TAB),
                Shelved::File(_) => None,
            }
        }
        match (tab_id(a), tab_id(b)) {
            (Some(a), Some(b)) => {
                let at = |p: &str| self.tabs.iter().position(|t| t == p);
                if let (Some(i), Some(j)) = (at(a), at(b)) {
                    crate::sidebar::move_tab(&mut self.tabs, i, j);
                }
            }
            _ => crate::sidebar::move_tab(&mut self.notes, from, to),
        }
        self.reorder = None;
        self.persist_later();
    }

    /// Delete or Backspace on a focused tab: closes it, and the keyboard goes to the tab that
    /// takes its place by SB-20's rule, or to the note when the shelf goes with it (SB-86, SB-125).
    pub fn close_focused_tab(&mut self, t: &Shelved, tx: &mut Tx) {
        let Some(i) = self.shelf().iter().position(|x| x == t) else { return };
        self.close_shelved(t);
        let shelf = self.shelf();
        match crate::sidebar::next_active(i, shelf.len()).filter(|_| self.shelf_shows() || self.zen_tabs_open()) {
            Some(n) => tx.focus(shelf[n].key(), true),
            None => self.keys_to_note(tx),
        }
    }

    /// Before each frame: when the active tab changed, by a click, a key, a close or a note
    /// opened elsewhere, the shelf scrolls just far enough to show it (SB-24), and the outline
    /// that was out stays folded, should its tab be shown again (SB-26).
    fn reveal_tab(&mut self, tx: &mut Tx) {
        let on = self.shelved();
        if self.outline_out.is_some() && self.outline_out != on {
            self.outline_out = None;
        }
        let key = on.map(|t| t.key());
        if key != self.shelf_shown {
            if let Some(k) = &key {
                tx.scroll_into_view_in("shelf-scroll", k.clone());
            }
            self.shelf_shown = key;
        }
    }

    pub fn toggle_folder(&mut self, p: &str) {
        if !self.expanded.remove(p) {
            self.expanded.insert(p.to_string());
        }
        self.persist_later();
    }

    pub(crate) fn unique_path(&self, folder: &str, base: &str) -> String {
        let files = self.files();
        let mut p = md::join(folder, &format!("{base}.md"));
        let mut n = 2;
        while files.contains_key(&p) || self.vault.as_ref().is_some_and(|v| v.path.join(&p).exists()) {
            p = md::join(folder, &format!("{base} {n}.md"));
            n += 1;
        }
        p
    }

    pub fn new_note(&mut self, name: Option<&str>, tx: &mut Tx) {
        self.new_note_in(None, name, tx);
    }

    pub fn delete_note(&mut self) {
        if self.refuse_in_note_mode() {
            return;
        }
        let Some(p) = self.active.clone() else { return };
        if crate::canvas::is_canvas(&p) {
            self.delete_canvas(&p);
            return;
        }
        // Unsaved text goes to disk first, so the trash and Undo have it.
        self.flush_notes();
        self.deleted = Some(self.record_delete(&p, false));
        self.unlocked.remove(&p);
        self.disk_sync.remove(&p);
        let Some(v) = &mut self.vault else { return };
        v.take(&p);
        v.remove_times(&p);
        let root = v.path.clone();
        self.writer.send(Op::Delete { root, rel: p.clone() });
        self.recent.retain(|x| x != &p);
        self.pinned.retain(|x| x != &p);
        self.close_tab(&p);
        self.focus = false;
        self.rebuild_names();
        self.refresh_trash();
        self.sync_after_save();
    }

    /// Scans `<vault>/.trash/` on the `Writer` thread so the sidebar count and Trash modal stay fresh.
    pub fn refresh_trash(&self) {
        if let Some(v) = self.vault.as_ref().filter(|v| v.scope == Scope::Folder) {
            self.writer.send(Op::ListTrash { root: v.path.clone() });
        }
    }

    /// Purges expired `.trash/` entries when Trash auto-expiry is enabled, then refreshes the
    /// sidebar Trash count and modal entries off the UI thread (`P-ENG-05`).
    pub fn purge_and_refresh_trash(&self) {
        if let Some(v) = self.vault.as_ref().filter(|v| v.scope == Scope::Folder) {
            if let Some(max_age_secs) = self.settings().trash_expiry_secs() {
                self.writer.send(Op::PurgeExpiredTrash { root: v.path.clone(), max_age_secs });
            } else {
                self.writer.send(Op::ListTrash { root: v.path.clone() });
            }
        }
    }

    /// Persists Trash auto-expiry (`0` = Off, `7`, `14`, `30` days) and triggers an immediate
    /// background purge when enabled (`P-ENG-05`).
    pub fn set_trash_expiry_days(&mut self, days: u16) {
        if self.settings().trash_expiry_days == days {
            return;
        }
        self.settings_mut().trash_expiry_days = days;
        if days > 0 {
            self.purge_and_refresh_trash();
        }
    }

    /// Opens the browseable Trash recovery modal (`Layer::Trash`) in folder mode.
    pub fn open_trash(&mut self, tx: &mut Tx) {
        if self.refuse_in_note_mode() || !self.folder_open() {
            return;
        }
        self.refresh_trash();
        self.open_layer(Layer::Trash(crate::layer::TrashModal::default()), tx);
    }

    /// Navigates back to the previously visited note (`Alt+Left`, `app.nav-back`).
    pub fn nav_back(&mut self, tx: &mut Tx) {
        while let Some(target) = self.nav_back.pop() {
            if !self.files().contains_key(&target) || self.active.as_deref() == Some(target.as_str()) {
                continue;
            }
            if let Some(cur) = self.active.clone() {
                self.nav_fwd.push(cur);
                if self.nav_fwd.len() > 64 {
                    self.nav_fwd.remove(0);
                }
            }
            self.nav_jumping = true;
            self.open_file(&target, None, tx);
            self.nav_jumping = false;
            return;
        }
    }

    /// Navigates forward to the next note in history (`Alt+Right`, `app.nav-forward`).
    pub fn nav_forward(&mut self, tx: &mut Tx) {
        while let Some(target) = self.nav_fwd.pop() {
            if !self.files().contains_key(&target) || self.active.as_deref() == Some(target.as_str()) {
                continue;
            }
            if let Some(cur) = self.active.clone() {
                self.nav_back.push(cur);
                if self.nav_back.len() > 64 {
                    self.nav_back.remove(0);
                }
            }
            self.nav_jumping = true;
            self.open_file(&target, None, tx);
            self.nav_jumping = false;
            return;
        }
    }

    /// Restores a trashed note or folder out of `.trash/` on the `Writer` thread.
    /// Keeps `trash-dialog` open while other items or inline undo rows remain in `.trash`.
    pub fn restore_trash(&mut self, trash_name: &str, _tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        let Some(root) = self.vault.as_ref().map(|v| v.path.clone()) else { return };
        let slot = self.trash_entries.iter().position(|e| e.name == trash_name).unwrap_or(0);
        if let Some(Layer::Trash(m)) = self.layers.iter_mut().find_map(|o| matches!(o.layer, Layer::Trash(_)).then_some(&mut o.layer)) {
            m.armed_empty = false;
            m.armed_delete = None;
            m.armed_at = None;
            m.pending_slots.insert(trash_name.to_string(), slot);
        }
        self.writer.send(Op::RestoreTrash { root, trash_name: trash_name.to_string() });
    }

    /// Two-step armed permanent delete for a single entry inside `Layer::Trash`.
    pub fn delete_trash_item_press(&mut self, trash_name: &str, tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        let lapse = std::time::Duration::from_secs(crate::motion::ARMED_LAPSE_SECS);
        let slot = self.trash_entries.iter().position(|e| e.name == trash_name).unwrap_or(0);
        let armed = self.layers.iter_mut().find_map(|o| match &mut o.layer {
            Layer::Trash(m) => {
                let fresh = m.armed_at.is_some_and(|t| t.elapsed() < lapse);
                m.armed_empty = false;
                if fresh && m.armed_delete.as_deref() == Some(trash_name) {
                    m.armed_delete = None;
                    m.armed_at = None;
                    m.pending_slots.insert(trash_name.to_string(), slot);
                    Some(true)
                } else {
                    m.armed_delete = Some(trash_name.to_string());
                    m.armed_at = Some(std::time::Instant::now());
                    tx.wake_after(lapse);
                    Some(false)
                }
            }
            _ => None,
        });
        if armed == Some(true)
            && let Some(root) = self.vault.as_ref().map(|v| v.path.clone())
        {
            self.writer.send(Op::DeleteTrashItem { root, trash_name: trash_name.to_string() });
            self.toast("Deleted permanently", tx);
        }
    }

    /// Reverses a `4 s` inline draining `UndoRow` inside `Layer::Trash` (`P-MOT-05`).
    pub fn undo_trash_row(&mut self, undo_id: u64, _tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        let Some(root) = self.vault.as_ref().map(|v| v.path.clone()) else { return };
        let row = self.layers.iter_mut().find_map(|o| match &mut o.layer {
            Layer::Trash(m) => {
                let pos = m.undo_rows.iter().position(|u| u.id == undo_id)?;
                Some(m.undo_rows.remove(pos))
            }
            _ => None,
        });
        let Some(row) = row else { return };
        match row.kind {
            crate::layer::TrashUndoKind::Restored { dest_rel, is_dir } => {
                if is_dir {
                    self.remove_folder(&dest_rel);
                } else {
                    self.flush_notes();
                    self.unlocked.remove(&dest_rel);
                    self.disk_sync.remove(&dest_rel);
                    if let Some(v) = &mut self.vault {
                        v.take(&dest_rel);
                        v.remove_times(&dest_rel);
                    }
                    self.writer.send(Op::Delete { root, rel: dest_rel.clone() });
                    self.recent.retain(|x| x != &dest_rel);
                    self.pinned.retain(|x| x != &dest_rel);
                    self.close_tab(&dest_rel);
                    self.rebuild_names();
                    self.invalidate_attachments();
                    self.images.forget_index();
                    self.refresh_trash();
                }
                self.sync_after_save();
            }
            crate::layer::TrashUndoKind::Deleted(backup) => {
                self.writer.send(Op::PutBackInTrash { root, backup });
            }
        }
    }

    /// Armed two-step Empty Trash action inside `Layer::Trash`.
    pub fn empty_trash_press(&mut self, tx: &mut Tx) {
        if self.refuse_in_note_mode() || self.trash_entries.is_empty() {
            return;
        }
        let lapse = std::time::Duration::from_secs(crate::motion::ARMED_LAPSE_SECS);
        let armed = self.layers.iter_mut().find_map(|o| match &mut o.layer {
            Layer::Trash(m) => {
                let fresh = m.armed_at.is_some_and(|t| t.elapsed() < lapse);
                m.armed_delete = None;
                if fresh && m.armed_empty {
                    m.armed_empty = false;
                    m.armed_at = None;
                    m.undo_rows.clear();
                    m.pending_slots.clear();
                    Some(true)
                } else {
                    m.armed_empty = true;
                    m.armed_at = Some(std::time::Instant::now());
                    tx.wake_after(lapse);
                    Some(false)
                }
            }
            _ => None,
        });
        if armed == Some(true)
            && let Some(root) = self.vault.as_ref().map(|v| v.path.clone())
        {
            self.deleted = None;
            self.writer.send(Op::EmptyTrash { root });
            self.toast("Emptied trash", tx);
        }
    }

    /// Drains completed trash scans/restores/empties from the `Writer` thread, disarms expired
    /// Trash delete confirmations (`IX-05`), and ticks `4 s` inline draining `UndoRow`s (`P-MOT-05`).
    fn poll_trash(&mut self, now_t: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        let lapse = std::time::Duration::from_secs(crate::motion::ARMED_LAPSE_SECS);
        for o in &mut self.layers {
            if let Layer::Trash(m) = &mut o.layer {
                if let Some(t) = m.armed_at
                    && t.elapsed() >= lapse
                {
                    m.armed_empty = false;
                    m.armed_delete = None;
                    m.armed_at = None;
                    changed = true;
                }
                let before = m.undo_rows.len();
                m.undo_rows.retain(|u| now_t - u.started_at < crate::motion::INLINE_UNDO_SECS);
                if m.undo_rows.len() != before {
                    changed = true;
                }
                if !m.undo_rows.is_empty() {
                    if crate::motion::reduced() {
                        let min_left = m
                            .undo_rows
                            .iter()
                            .map(|u| (u.started_at + crate::motion::INLINE_UNDO_SECS - now_t).max(0.01))
                            .fold(f64::INFINITY, f64::min);
                        if min_left.is_finite() {
                            tx.wake_after(Duration::from_secs_f64(min_left));
                        }
                    } else {
                        tx.wake_after(Duration::from_millis(33));
                        changed = true;
                    }
                }
            }
        }
        let events: Vec<crate::vault::TrashEvent> = match self.writer.trash_events.lock() {
            Ok(mut q) => std::mem::take(&mut *q),
            Err(_) => return changed,
        };
        if events.is_empty() {
            return changed;
        }
        for ev in events {
            let cur_root = self.vault.as_ref().filter(|v| v.scope == Scope::Folder).map(|v| v.path.clone());
            match ev {
                crate::vault::TrashEvent::Listed { root, entries } => {
                    if cur_root.as_ref() == Some(&root) && self.trash_entries != entries {
                        self.trash_entries = entries;
                        self.invalidate_attachments();
                        changed = true;
                    }
                }
                crate::vault::TrashEvent::Restored {
                    root,
                    trash_name,
                    original_rel,
                    dest_rel,
                    is_dir,
                    label,
                    files,
                    folders,
                    open_rel,
                    entries,
                } => {
                    if cur_root.as_ref() != Some(&root) {
                        continue;
                    }
                    if let Some(d) = &mut self.deleted {
                        d.attachments.retain(|a| a.rel != original_rel);
                        let drop_toast = d.rel == original_rel
                            || files.iter().any(|(p, _, _, _)| p == &d.rel)
                            || folders.iter().any(|f| f == &d.rel)
                            || (d.rel.is_empty() && d.attachments.is_empty() && d.moved.is_none());
                        if drop_toast {
                            self.deleted = None;
                        }
                    }
                    if let Some(v) = &mut self.vault {
                        for f in folders {
                            if !v.folders.contains(&f) {
                                v.folders.push(f);
                            }
                        }
                        v.folders.sort();
                        let mut restored_notes = Vec::new();
                        for (rel, text, born, modified) in files {
                            if crate::canvas::is_canvas(&rel) {
                                v.set_born(rel.clone(), born);
                                v.set_modified(rel.clone(), modified);
                                v.put_canvas(rel, text);
                            } else {
                                self.disk_sync.seed_from_disk(&rel, &text);
                                v.set_born(rel.clone(), born);
                                v.set_modified(rel.clone(), modified);
                                v.put(rel.clone(), text.clone());
                                restored_notes.push((rel, text));
                            }
                        }
                        for (rel, text) in restored_notes {
                            if crate::lock::is_locked(&text) {
                                self.purge_note_editors(&rel);
                            } else {
                                self.sync_note_text_across_views(&rel, None, &text, None, false);
                            }
                        }
                    }
                    self.trash_entries = entries;
                    let mut pushed_inline = false;
                    for o in &mut self.layers {
                        if let Layer::Trash(m) = &mut o.layer {
                            let slot = m.pending_slots.remove(&trash_name).unwrap_or(0);
                            m.next_undo_id += 1;
                            let id = m.next_undo_id;
                            m.undo_rows.push(crate::layer::TrashUndoRow {
                                id,
                                display: label.clone(),
                                slot,
                                started_at: now_t,
                                kind: crate::layer::TrashUndoKind::Restored { dest_rel: dest_rel.clone(), is_dir },
                            });
                            pushed_inline = true;
                        }
                    }
                    if pushed_inline {
                        if crate::motion::reduced() {
                            tx.wake_after(Duration::from_secs_f64(crate::motion::INLINE_UNDO_SECS));
                        } else {
                            tx.wake_after(Duration::from_millis(33));
                        }
                    }
                    self.rebuild_names();
                    self.invalidate_attachments();
                    self.images.forget_index();
                    let stay_open = (!self.trash_entries.is_empty() || pushed_inline) && self.layer_is(crate::layer::Kind::Trash);
                    if !stay_open {
                        if self.layer_is(crate::layer::Kind::Trash) {
                            self.close_layer(tx);
                        }
                        if let Some(rel) = open_rel {
                            if crate::canvas::is_canvas(&rel) {
                                self.open_canvas(&rel, tx);
                            } else if !self.is_canvas_tab() {
                                self.open_file(&rel, None, tx);
                            }
                        }
                    }
                    self.toast(&format!("Restored {label}"), tx);
                    self.sync_after_save();
                    changed = true;
                }
                crate::vault::TrashEvent::ItemDeleted { root, trash_name, entries, backup } => {
                    if cur_root.as_ref() == Some(&root) {
                        self.trash_entries = entries;
                        if let Some(backup) = backup {
                            let display = if backup.is_dir {
                                backup.original_rel.rsplit('/').next().unwrap_or(&backup.trash_name).to_string()
                            } else {
                                md::base(&backup.original_rel).to_string()
                            };
                            for o in &mut self.layers {
                                if let Layer::Trash(m) = &mut o.layer {
                                    let slot = m.pending_slots.remove(&trash_name).unwrap_or(0);
                                    m.next_undo_id += 1;
                                    let id = m.next_undo_id;
                                    m.undo_rows.push(crate::layer::TrashUndoRow {
                                        id,
                                        display: display.clone(),
                                        slot,
                                        started_at: now_t,
                                        kind: crate::layer::TrashUndoKind::Deleted(backup.clone()),
                                    });
                                    if crate::motion::reduced() {
                                        tx.wake_after(Duration::from_secs_f64(crate::motion::INLINE_UNDO_SECS));
                                    } else {
                                        tx.wake_after(Duration::from_millis(33));
                                    }
                                }
                            }
                        }
                        self.invalidate_attachments();
                        changed = true;
                    }
                }
                crate::vault::TrashEvent::Emptied { root } => {
                    if cur_root.as_ref() == Some(&root) {
                        self.trash_entries.clear();
                        self.invalidate_attachments();
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    pub fn open_today(&mut self, tx: &mut Tx) {
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let now = rune::LocalTime::at(ms);
        let p = format!("Journal/{:04}-{:02}-{:02}.md", now.year, now.month, now.day);
        let existing = self.files().get(&p).cloned();
        let text = match existing {
            Some(t) => t,
            None => {
                let c = format!("# {}\n\n#journal\n\n", long_date(now.year, now.month, now.day));
                if let Some(v) = &mut self.vault {
                    v.put(p.clone(), c.clone());
                    let now = now_ns();
                    v.set_born(p.clone(), now);
                    v.set_modified(p.clone(), now);
                    if !v.folders.iter().any(|f| f == "Journal") {
                        v.folders.push("Journal".into());
                        v.folders.sort();
                    }
                }
                self.rebuild_names();
                self.mark_dirty(&p);
                c
            }
        };
        let end = text.len();
        self.open_file(&p, Some(Sel { start: end, end, line: None, force_source: true }), tx);
    }

    /// A wiki link: opens the note it names, or creates it. A `#Heading` after the name
    /// travels to that heading in the reader, or to its node on the map, once the note is
    /// shown (RD-102, RD-04, MAP-054).
    pub fn open_link(&mut self, name: &str, tx: &mut Tx) {
        let (t, frag) = md::wiki_parts(name);
        if t.is_empty() {
            if let Some(f) = frag {
                self.go_anchor(&f, tx);
            }
            return;
        }
        match self.names.resolve(&t).map(str::to_string) {
            Some(p) => {
                let fresh = self.mode == Mode::Map && self.map.views.get(&p).is_none_or(|v| !v.placed);
                self.open_file(&p, None, tx);
                if let Some(f) = frag {
                    // `open_file` gives a map shown for the first time its fitted camera; the
                    // heading's node takes that first placement instead, at 100% (MAP-054).
                    if fresh && let Some(v) = self.map_view_mut() {
                        v.placed = false;
                    }
                    self.go_anchor(&f, tx);
                }
            }
            None => self.new_note(Some(&t), tx),
        }
    }

    /// Ticks (`done`) or clears the task box on 0-based `line` as one undo step.
    pub fn toggle_task(&mut self, line: usize, done: bool) {
        let Some(a) = self.active.clone() else { return };
        if let Some((r, with)) = crate::blocks::toggle_task_splice(self.active_text(), line, done) {
            let old_len = (self.mode == Mode::Preview).then(|| self.doc().blocks.len());
            self.splice_note(&a, r, with);
            if let Some(n) = old_len {
                self.carry_preview_row_keys(n);
            }
        }
    }

    pub fn start_rename(&mut self, tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        let Some(a) = &self.active else { return };
        let initial = if crate::canvas::is_canvas(a) {
            crate::canvas::canvas_name(a)
        } else {
            md::base(a)
        };
        let mut e = TextEdit::new(initial);
        let n = e.text.len();
        e.set_selection(0, n);
        e.focused = true;
        self.renaming = Some(e);
        self.wake_quiet_typing(true);
        self.field_opened(crate::layer::Field::NoteName);
        tx.focus("rename", false);
    }

    pub fn cancel_rename(&mut self, tx: &mut Tx) {
        self.renaming = None;
        self.focus_editor(tx);
    }

    pub fn commit_rename(&mut self, tx: &mut Tx) {
        self.commit_rename_inline();
        self.focus_editor(tx);
    }

    /// Commits an in-progress titlebar note rename without moving focus back to the editor,
    /// so Tab / Shift+Tab from the rename field can move cleanly to the topbar or sidebar.
    pub fn commit_rename_inline(&mut self) {
        let Some(e) = self.renaming.take() else { return };
        let Some(old) = self.active.clone() else { return };
        let val = md::clean_name(&e.text);
        if crate::canvas::is_canvas(&old) {
            let np = md::join(md::dir(&old), &format!("{val}.canvas"));
            let exists = self.canvases().contains_key(&np) || self.vault.as_ref().is_some_and(|v| v.path.join(&np).exists());
            if val.is_empty() || np == old {
                return;
            }
            if exists {
                self.notice = Some(format!("A canvas named “{val}” already exists."));
                return;
            }
            let Some(v) = &mut self.vault else { return };
            let root = v.path.clone();
            let raw = v.take_canvas(&old).unwrap_or_default();
            v.put_canvas(np.clone(), raw);
            v.remap_times(&old, &np);
            self.writer.send(Op::Rename { root, from: old.clone(), to: np.clone() });
            for t in self.tabs.iter_mut().chain(self.recent.iter_mut()) {
                if *t == old {
                    *t = np.clone();
                }
            }
            self.active = Some(np.clone());
            if self.canvas.loaded_path.as_deref() == Some(old.as_str()) {
                self.canvas.loaded_path = Some(np.clone());
            }
            self.update_canvas_refs_on_rename(&old, &np);
            self.persist_later();
            self.sync_after_save();
            return;
        }
        let np = md::join(md::dir(&old), &format!("{val}.md"));
        let exists = self.files().contains_key(&np);
        if val.is_empty() || np == old {
            return;
        }
        if exists {
            self.notice = Some(format!("A note named “{val}” already exists."));
            return;
        }
        // Pending writes go first, so the file to rename exists on disk.
        self.flush_notes();
        let old_base = md::base(&old).to_string();
        let update = self.settings().update_links;
        let Some(v) = &mut self.vault else { return };
        let root = v.path.clone();
        let text = v.take(&old).unwrap_or_default();
        v.put(np.clone(), text);
        v.remap_times(&old, &np);
        let mut rewritten = Vec::new();
        if update {
            let changed: Vec<(String, String)> = v.files().iter().filter_map(|(p, t)| {
                let nt = md::rewrite_links(t, &old_base, &val);
                (nt != *t).then(|| (p.clone(), nt))
            }).collect();
            for (p, nt) in changed {
                rewritten.push(p.clone());
                v.put(p, nt);
            }
        }
        // The rename goes to disk first, then any rewritten notes, the renamed one included.
        self.writer.send(Op::Rename { root, from: old.clone(), to: np.clone() });
        self.remap_note_path(&old, &np);
        for p in rewritten {
            let t = self.files().get(&p).cloned().unwrap_or_default();
            self.set_text(&p, t);
        }
        for t in self.tabs.iter_mut().chain(self.recent.iter_mut()).chain(self.pinned.iter_mut()) {
            if *t == old {
                *t = np.clone();
            }
        }
        self.active = Some(np.clone());
        self.update_canvas_refs_on_rename(&old, &np);
        self.rebuild_names();
        self.persist_later();
        self.sync_after_save();
    }

    // ---------- Modes and panels ----------

    /// Shows `to`, keeping the place: the mode buttons, the palette and the mode keys
    /// (MAP-064, MAP-065).
    pub fn show_mode(&mut self, to: Mode, tx: &mut Tx) {
        self.show_mode_inner(to, true, tx);
    }

    pub(crate) fn show_mode_inner(&mut self, to: Mode, record: bool, tx: &mut Tx) {
        if !self.has_active_note() || self.mode == to {
            return;
        }
        if to == Mode::Board && !self.active_is_kanban() {
            return;
        }
        self.mode_swapped = true;
        self.mode_source = crate::motion::InputSource::from_tx(tx);
        let from_mode = self.mode;
        if from_mode == Mode::Edit {
            self.wysiwym_commit_active();
        }
        if from_mode == Mode::Board {
            self.leave_board(to, tx);
        } else if to == Mode::Board {
            self.enter_board(tx);
        } else if from_mode == Mode::Map {
            self.leave_map(to, tx);
        } else if to == Mode::Map {
            self.enter_map(tx);
        } else if to == Mode::Edit {
            let line = self.current_source_line();
            let caret_byte = (from_mode == Mode::Source)
                .then(|| self.active.as_deref().and_then(|a| self.edits.get(a)).map(|e| e.focus))
                .flatten();
            tx.clear_text_selection();
            self.mode = Mode::Edit;
            self.wysiwym_enter_at(line, caret_byte, tx);
        } else if from_mode == Mode::Edit {
            let line = self.current_source_line();
            tx.clear_text_selection();
            self.mode = to;
            if to == Mode::Source {
                self.place_line(line, tx);
                self.keys_to_note(tx);
            } else {
                self.land_preview_at_line(line, tx);
            }
        } else {
            self.switch_mode(tx);
        }
        if record {
            self.record_note_mode(self.mode);
        }
        self.persist_later();
    }


    /// The zoom keys: a step up or down omarky's ladder, or `None` back to 14 px.
    /// Inside a mounted canvas view (stepped-in card, Peek, Beside), adjusts only that
    /// element's per-view zoom instead of mutating the global app text size.
    pub fn zoom(&mut self, up: Option<bool>, tx: &mut Tx) {
        if self.active_view != crate::note_view::ViewId::Primary {
            let factor = up.map(|inc| if inc { 1.15 } else { 1.0 / 1.15 });
            self.canvas_zoom_mounted_text(factor, tx);
            return;
        }
        let size = self.settings().size;
        self.set_text_size(up.map_or(crate::store::SIZE_DEFAULT, |up| crate::store::zoom_step(size, up)), tx);
    }

    /// A new text size. A map shown lands it at once (MAP-034): Rune's layout motion would move
    /// each fold ring on its own while each branch's curve jumped, so they'd part mid-flight.
    pub fn set_text_size(&mut self, size: u32, tx: &mut Tx) {
        self.settings_mut().size = size;
        if self.mode == Mode::Map {
            tx.instant();
        }
    }

    fn zen_edge_available(&self, edge: ZenEdge) -> bool {
        match edge {
            ZenEdge::Left => !self.shelf().is_empty(),
            ZenEdge::Right => false,
        }
    }

    /// Currently visible Zen-mode floating edge panel, enforcing mutual exclusion with layers
    /// and the top-right `zen-actions` pill (`P-ZEN-01`).
    pub fn zen_edge_open(&self) -> Option<ZenEdge> {
        if !self.focus || self.screen != Screen::Vault || self.active.is_none() || self.layer().is_some() || self.zen_hover.actions_active() {
            return None;
        }
        self.zen_hover.open.filter(|&edge| self.zen_edge_available(edge))
    }

    pub fn zen_tabs_open(&self) -> bool {
        self.zen_edge_open() == Some(ZenEdge::Left)
    }

    /// Records a typed keystroke to enforce the `600 ms` Zen edge typing lock (`P-ZEN-01`).
    pub fn zen_record_keystroke(&mut self) {
        if self.focus {
            self.zen_hover.on_keystroke(self.now.get());
        }
    }

    /// Whether opacity-only chrome recession while typing is active for the current mode and
    /// settings (`P-ZEN-04`): default on in Zen mode and Paragraph Focus when
    /// `settings.quiet_while_typing` is enabled.
    pub fn quiet_typing_enabled(&self) -> bool {
        self.settings().quiet_while_typing && (self.focus || self.settings().paragraph_focus)
    }

    /// Whether non-focused chrome and hints are currently dimmed to `0%` opacity (`P-ZEN-04`).
    pub fn chrome_receded(&self) -> bool {
        self.quiet_typing.is_receded()
            && self.quiet_typing_enabled()
            && self.writing_note()
            && self.layer().is_none()
            && self.zen_edge_open().is_none()
    }

    /// Target opacity (`0.0` when receded, `1.0` otherwise) for non-focused chrome (`P-ZEN-04`).
    pub fn chrome_opacity(&self) -> f32 {
        if self.chrome_receded() { 0.0 } else { 1.0 }
    }

    /// Records active typing in Source mode to arm the `800 ms` chrome recession timer (`P-ZEN-04`).
    pub fn quiet_record_typing(&mut self, tx: &mut Tx) {
        if !self.quiet_typing_enabled() || !self.writing_note() || self.layer().is_some() {
            return;
        }
        if let Some(wake) = self.quiet_typing.on_typing(self.now.get()) {
            tx.wake_after(Duration::from_secs_f64(wake));
        }
    }

    /// Wakes receded chrome and cancels any pending recession timer (`P-ZEN-04`).
    /// Returns `true` if chrome was receded and woke up.
    pub fn wake_quiet_typing(&mut self, instant: bool) -> bool {
        self.quiet_typing.wake(instant)
    }

    fn poll_quiet_typing(&mut self, t: f64, tx: &mut Tx) -> bool {
        let eligible = self.quiet_typing_enabled()
            && self.writing_note()
            && self.layer().is_none()
            && self.zen_edge_open().is_none()
            && tx.focused() == Some("editor");
        let (changed, wake) = self.quiet_typing.poll(t, eligible);
        if let Some(secs) = wake {
            tx.wake_after(Duration::from_secs_f64(secs));
        }
        changed
    }

    /// Passive pointer button-down observer in Zen / quiet-typing modes (`P-ZEN-01`, `P-ZEN-04`).
    pub fn zen_pointer_press(&mut self, x: f32, y: f32, tx: &mut Tx) {
        if self.focus {
            self.zen_hover.on_press();
        }
        self.quiet_typing.seed_pointer((x, y));
        tx.live_only();
    }

    /// Passive pointer move observer in Zen / quiet-typing modes: tracks Zen edge hover and
    /// `> 12 px` cumulative pointer travel to wake receded chrome without unnecessary view
    /// rebuilds (`P-ZEN-01`, `P-ZEN-04`).
    pub fn zen_pointer_move(&mut self, x: f32, y: f32, pressing: bool, tx: &mut Tx) {
        let mut needs_view = false;
        if self.focus {
            let now = self.now.get();
            let blocked = self.layer().is_some();
            let has_left = !self.shelf().is_empty();
            let (vw, vh) = (self.view_w.get(), self.view_h.get());
            if let Some(wake) = self.zen_hover.on_pointer_move((x, y), pressing, now, vw, vh, blocked, |edge| match edge {
                ZenEdge::Left => has_left,
                ZenEdge::Right => false,
            }) {
                tx.wake_after(Duration::from_secs_f64(wake));
            }
        }
        if self.quiet_typing_enabled() || self.quiet_typing.is_receded() {
            needs_view |= self.quiet_typing.on_pointer_move((x, y));
        }
        if !needs_view {
            tx.live_only();
        }
    }

    /// Pointer enter/leave on a `14 pt` Zen edge hot band (`P-ZEN-01`).
    pub fn zen_edge_hover(&mut self, edge: ZenEdge, inside: bool, tx: &mut Tx) {
        let now = self.now.get();
        let blocked = !self.focus || self.layer().is_some();
        let can_open = self.zen_edge_available(edge);
        if let Some(wake) = self.zen_hover.on_band_hover(edge, inside, now, blocked, can_open) {
            tx.wake_after(Duration::from_secs_f64(wake));
        }
        tx.live_only();
    }

    /// Pointer enter/leave on an open floating Zen edge panel (`P-ZEN-01`).
    pub fn zen_panel_hover(&mut self, edge: ZenEdge, inside: bool, tx: &mut Tx) {
        if let Some(wake) = self.zen_hover.on_panel_hover(edge, inside, self.now.get()) {
            tx.wake_after(Duration::from_secs_f64(wake));
        }
        tx.live_only();
    }

    /// Mutual exclusion when the pointer enters/leaves the top Zen titlebar (`zen-actions`).
    pub fn zen_actions_hover(&mut self, inside: bool, tx: &mut Tx) {
        if !self.zen_hover.on_actions_hover(inside) {
            tx.live_only();
        }
    }

    /// Mutual exclusion when keyboard focus enters/leaves the top Zen titlebar (`zen-actions`).
    pub fn zen_actions_focus(&mut self, focused: bool, tx: &mut Tx) {
        if !self.zen_hover.on_actions_focus(focused) {
            tx.live_only();
        }
    }

    /// Explicit click inside an open Zen floating panel takes keyboard focus into it (`P-ZEN-01`).
    pub fn zen_panel_focus(&mut self, edge: ZenEdge, tx: &mut Tx) {
        if self.zen_edge_open() != Some(edge) {
            return;
        }
        if edge == ZenEdge::Left {
            let target = self.shelved().map(|t| t.key()).unwrap_or_else(|| "open-notes".into());
            tx.focus(target, false);
        }
    }

    /// Dismisses any open Zen floating edge panel immediately (`P-ZEN-01`, `P-MOT-01`).
    pub fn dismiss_zen_edge(&mut self, tx: &mut Tx) -> bool {
        if !self.zen_hover.dismiss(self.view_w.get(), self.view_h.get()) {
            return false;
        }
        self.layer_swap = true;
        self.layer_swap_shown.set(false);
        if tx.focus_within("zen-tabs-wrap") {
            self.keys_to_note(tx);
        }
        true
    }

    fn poll_zen_hover(&mut self, t: f64, tx: &mut Tx) -> bool {
        let active_zen = self.focus && self.screen == Screen::Vault && self.active.is_some();
        let blocked = self.layer().is_some();
        let panel_focused = tx.focus_within("zen-tabs-wrap");
        let has_left = !self.shelf().is_empty();
        let (changed, timed, wake) = self.zen_hover.poll(t, active_zen, blocked, panel_focused, |edge| match edge {
            ZenEdge::Left => has_left,
            ZenEdge::Right => false,
        });
        // Rune applies a commit no input caused at once, so the panel's slide needs asking for.
        if timed {
            tx.animated();
        }
        if let Some(secs) = wake {
            tx.wake_after(Duration::from_secs_f64(secs));
        }
        changed
    }

    pub fn toggle_focus(&mut self, tx: &mut Tx) {
        if !self.layout_supports_zen() {
            return;
        }
        self.focus = !self.focus;
        if !self.focus {
            self.zen_hover.reset();
        }
        if !self.quiet_typing_enabled() {
            self.quiet_typing.wake(false);
        }
        if matches!(self.active_layout(), Some(crate::layout::Layout::File(Mode::Source | Mode::Edit))) {
            self.focus_editor(tx);
        } else {
            self.keys_to_note(tx);
        }
    }

    /// The sidebar button and keys: the docked sidebar's setting, or in a narrow window the
    /// sidebar's drawer.
    pub fn toggle_left(&mut self, tx: &mut Tx) {
        self.search_opened_sidebar = false;
        if self.view_w.get() >= SIDEBAR_DOCK_W {
            self.persist.left_open = !self.persist.left_open;
            self.persist_later();
        } else {
            self.toggle_drawer(Drawer::Sidebar, tx);
        }
    }

    /// Whether the sidebar button's sidebar is open, docked or as a drawer.
    pub fn sidebar_open(&self) -> bool {
        if self.view_w.get() >= SIDEBAR_DOCK_W { self.persist.left_open } else { self.drawer() == Some(Drawer::Sidebar) }
    }

    /// Shows the sidebar for search, a tag or a new folder: docked, or as the drawer.
    pub(crate) fn show_left(&mut self, tx: &mut Tx) {
        self.focus = false;
        self.wake_quiet_typing(true);
        if self.view_w.get() >= SIDEBAR_DOCK_W {
            self.persist.left_open = true;
        } else if self.drawer() != Some(Drawer::Sidebar) {
            self.open_layer(Layer::Drawer(Drawer::Sidebar), tx);
        }
    }

    /// The outline/inspector button and keys: the docked panel's setting, or in a narrow window
    /// the right drawer.
    pub fn toggle_right(&mut self, tx: &mut Tx) {
        if self.view_w.get() >= OUTLINE_DOCK_W {
            if self.is_attachments_tab() {
                self.attachments.inspector_open = !self.attachments.inspector_open;
            } else if self.is_canvas_tab() {
                self.canvas.panel_open = !self.canvas.panel_open;
            } else {
                self.persist.right_open = !self.persist.right_open;
                self.persist_later();
            }
        } else {
            self.toggle_drawer(Drawer::Outline, tx);
        }
    }

    /// Whether the outline/inspector panel is open, docked or as a drawer.
    pub fn outline_open(&self) -> bool {
        if self.view_w.get() >= OUTLINE_DOCK_W {
            if self.is_attachments_tab() {
                self.attachments.inspector_open
            } else if self.is_canvas_tab() {
                self.canvas.panel_open
            } else {
                self.persist.right_open
            }
        } else {
            self.drawer() == Some(Drawer::Outline)
        }
    }

    /// Opens drawer `d`, or closes it when it is open.
    pub fn toggle_drawer(&mut self, d: Drawer, tx: &mut Tx) {
        if self.drawer() == Some(d) {
            self.close_layers(tx);
        } else {
            self.open_layer(Layer::Drawer(d), tx);
            if d == Drawer::Sidebar && tx.by_keys() && !self.search_active() {
                tx.focus(self.sidebar_stop(), true);
            }
        }
    }

    /// Whether drawer `d` has its reason to be: zen mode is off and the window is too narrow to
    /// show its panel beside the page. The outline's also needs a note. A drawer that loses it
    /// closes (`crate::layer`).
    pub(crate) fn drawer_fits(&self, d: Drawer) -> bool {
        let narrow = match d {
            Drawer::Outline => self.view_w.get() < OUTLINE_DOCK_W && self.active.is_some(),
            Drawer::Sidebar => self.view_w.get() < SIDEBAR_DOCK_W,
        };
        narrow && !self.focus && self.screen == Screen::Vault
    }

    /// Settings' key: opens Settings, or closes it when it is open.
    pub fn toggle_settings(&mut self, tx: &mut Tx) {
        if self.layer_is(crate::layer::Kind::Settings) {
            self.close_layer(tx);
        } else {
            self.open_settings(tx);
        }
    }

    /// A toolbar action on the active note's selection, as one undo step.
    pub fn format(&mut self, f: crate::format::Fmt, tx: &mut Tx) {
        if self.map_format(f) {
            return;
        }
        if !self.writing() {
            return;
        }
        let e = self.target_edit();
        let ed = crate::format::apply(&e.text, e.anchor, e.focus, f);
        e.undo_group(|e| {
            e.set_selection(ed.start, ed.end);
            e.insert(&ed.insert);
            e.set_selection(ed.sel.0, ed.sel.1);
        });
        self.target_changed(tx);
    }

    /// Saves everything, then closes the window.
    pub fn quit(&mut self, tx: &mut Tx) {
        self.flush_all();
        tx.close_window();
    }

    pub fn open_settings(&mut self, tx: &mut Tx) {
        self.set_slide = 0;
        self.sys_font_picker = None;
        self.sys_font_query = TextEdit::new("");
        self.ensure_system_fonts_loaded();
        self.attachments.disarm_clean();
        self.invalidate_attachments();
        self.open_layer(crate::layer::Layer::Settings, tx);
    }

    pub fn set_settings_sec(&mut self, sec: Sec) {
        if self.set_sec == sec {
            return;
        }
        let pos = |target: Sec| SECS.iter().position(|(id, _)| *id == target).unwrap_or(0);
        self.set_slide = if pos(sec) > pos(self.set_sec) { 1 } else { -1 };
        self.set_gen += 1;
        self.set_sec = sec;
        self.key_edit = None;
        self.sys_font_picker = None;
        self.sys_font_query = TextEdit::new("");
        self.attachments.disarm_clean();
        if sec == Sec::Files {
            self.invalidate_attachments();
        }
    }

    fn is_search_focus_key(k: &str) -> bool {
        k == "search" || k == "search-clear" || k == "empty-clear-search" || k.starts_with("res-")
    }

    /// Cancels any in-flight large-vault search job and clears the delayed search spinner.
    pub(crate) fn reset_search_busy(&mut self) {
        self.search_job = None;
        self.search_job_seq = self.search_job_seq.wrapping_add(1);
        self.search_spinner.finish();
    }

    /// Whether a large-vault background search is currently pending.
    pub fn search_pending(&self) -> bool {
        self.search_job.is_some() || self.search_spinner.pending()
    }

    /// Polls any in-flight large-vault background search job and advances the `200 ms` delayed
    /// search spinner (`P-PAL-04`).
    fn poll_search(&mut self, t: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        if let Some(job) = &self.search_job
            && let Some((idx, res)) = job.try_recv()
        {
            let key = job.key;
            let seq = job.seq;
            self.search_job = None;
            if seq == self.search_job_seq
                && self.vault.as_ref().is_some_and(|v| (v.id(), v.writes()) == key)
            {
                self.search.borrow_mut().adopt(key, idx, res);
            }
            self.search_spinner.finish();
            changed = true;
        }
        let (spin_changed, wake_in) = self.search_spinner.poll(t, crate::motion::reduced());
        changed |= spin_changed;
        if let Some(secs) = wake_in {
            tx.wake_after(std::time::Duration::from_secs_f64(secs));
        }
        changed
    }

    /// Called whenever the Sidebar Search query text changes: resets result selection and kicks
    /// off an off-thread search job (with `200 ms` delayed spinner) only on cold large vaults.
    pub fn search_query_changed(&mut self, tx: &mut Tx) {
        self.res_focus = None;
        let q = self.query.text.trim().to_string();
        if q.is_empty() || self.note_mode() {
            self.reset_search_busy();
            return;
        }
        let Some(v) = self.vault.as_ref() else {
            self.reset_search_busy();
            return;
        };
        let (cached, large_cold, key) = {
            let cache = self.search.borrow();
            (cache.is_cached(v, &q), cache.is_large_cold(v), (v.id(), v.writes()))
        };
        if cached {
            self.reset_search_busy();
            return;
        }
        if large_cold {
            if self.search_job.as_ref().is_some_and(|j| j.key == key && j.query == q) {
                return;
            }
            self.search_job_seq = self.search_job_seq.wrapping_add(1);
            let job = crate::search::SearchJob::spawn(self.search_job_seq, v, q, self.waker.clone());
            self.search_job = Some(job);
            let wake = self.search_spinner.start(self.now.get());
            tx.wake_after(std::time::Duration::from_secs_f64(wake));
        } else {
            self.reset_search_busy();
        }
    }

    /// Clears the Sidebar Search query and keeps focus cleanly in `"search"`.
    pub fn clear_search_query(&mut self, tx: &mut Tx) {
        self.query = TextEdit::new("");
        self.res_focus = None;
        self.reset_search_busy();
        self.query.focused = true;
        tx.focus("search", false);
    }

    /// Whether the collapsible sidebar note search field is currently shown.
    pub fn search_active(&self) -> bool {
        self.search_open || !self.query.text.is_empty()
    }

    pub fn open_search(&mut self, tx: &mut Tx) {
        if self.note_mode() {
            return;
        }
        self.search_open = true;
        let docked = self.view_w.get() >= SIDEBAR_DOCK_W;
        if docked && !self.persist.left_open {
            self.search_opened_sidebar = true;
        }
        self.show_left(tx);
        self.res_focus = None;
        self.reader.find.q.focused = false;
        self.reader.find.replace.focused = false;
        let n = self.query.text.len();
        self.query.set_selection(0, n);
        self.query.focused = true;
        tx.focus("search", false);
    }

    /// Toggles the collapsible sidebar note search field from the header magnifier button.
    pub fn toggle_search(&mut self, tx: &mut Tx) {
        if self.note_mode() {
            return;
        }
        if self.search_active() {
            self.query = TextEdit::new("");
            self.res_focus = None;
            self.reset_search_busy();
            self.search_open = false;
            self.query.focused = false;
            self.search_opened_sidebar = false;
            if self.layer().is_none() {
                self.keys_to_note(tx);
            } else {
                tx.focus("side-search-btn", false);
            }
        } else {
            self.open_search(tx);
        }
    }

    /// The vault's tree, folders and notes in the active sort order, with each folder's count.
    pub fn vault_tree(&self) -> Option<std::rc::Rc<crate::folders::Folder>> {
        self.vault.as_ref().map(|v| self.tree.borrow_mut().of_sorted(v, self.note_sort))
    }

    /// Whether `path` is currently pinned in the active folder vault (`P-SIDE-03`).
    pub fn is_pinned(&self, path: &str) -> bool {
        self.pinned.iter().any(|p| p == path)
    }

    /// Valid pinned note paths currently present in the vault, preserving pin order (`P-SIDE-03`).
    pub fn pinned_notes(&self) -> Vec<&str> {
        let files = self.files();
        self.pinned.iter().map(String::as_str).filter(|p| files.contains_key(*p)).collect()
    }

    /// Pins or unpins `path` in `state.json` (never writing hidden files into the vault, `P-SIDE-03`).
    pub fn toggle_pin(&mut self, path: &str) {
        if self.refuse_in_note_mode() {
            return;
        }
        if let Some(idx) = self.pinned.iter().position(|p| p == path) {
            self.pinned.remove(idx);
            self.persist_later();
        } else if self.files().contains_key(path) {
            self.pinned.push(path.to_string());
            self.persist_later();
        }
    }

    /// Changes the sidebar note tree sort order (`A–Z`, `Modified`, `Created`) and persists it to
    /// `state.json` (`P-SIDE-03`).
    pub fn set_note_sort(&mut self, sort: crate::sidebar::NoteSort) {
        if self.refuse_in_note_mode() || self.note_sort == sort {
            return;
        }
        self.note_sort = sort;
        self.persist_later();
    }

    /// Opens or toggles the compact sidebar note sort picker menu anchored at `pos`.
    pub fn toggle_note_sort_menu(&mut self, pos: (f32, f32), tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        if self.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::NoteSort)) {
            self.close_layer(tx);
        } else {
            self.open_menu(crate::layer::MenuOf::NoteSort, pos, tx);
        }
    }

    /// Search's results for the field's query, or None while it holds only spaces, when the
    /// lists show instead (SB-57). Note mode has no search.
    pub fn results(&self) -> Option<std::rc::Rc<crate::search::Results>> {
        let q = self.query.text.trim();
        let v = self.vault.as_ref().filter(|_| !q.is_empty() && !self.note_mode())?;
        if let Some(job) = &self.search_job
            && job.key == (v.id(), v.writes())
            && job.query == q
        {
            let cache = self.search.borrow();
            if cache.is_cached(v, q) {
                drop(cache);
                return Some(self.search.borrow_mut().results(v, q));
            }
            return Some(cache.last_for(v).unwrap_or_else(|| {
                std::rc::Rc::new(crate::search::Results { query: q.to_string(), ..Default::default() })
            }));
        }
        Some(self.search.borrow_mut().results(v, q))
    }

    /// Opens a search result's note, or switches to its tab, in the current mode (SB-63,
    /// SB-64). A text result `at` its first match, as a byte offset and a line: in the writer
    /// the caret goes to the match's start with nothing selected; in preview the page goes to
    /// it and find marks it with the query, so Enter, `n` and `N` step through the others and
    /// Esc clears the mark.
    pub fn open_result(&mut self, path: &str, at: Option<(usize, usize)>, tx: &mut Tx) {
        let Some((pos, line)) = at else { return self.open_file(path, None, tx) };
        let q = self.query.text.trim().to_string();
        let seed = {
            let text_low = self.note_text(path).unwrap_or("").to_lowercase();
            if text_low.contains(&q.to_lowercase()) {
                q.clone()
            } else {
                q.split_whitespace().find(|t| text_low.contains(&t.to_lowercase())).unwrap_or(&q).to_string()
            }
        };
        if self.mode == Mode::Source {
            self.open_file(path, Some(Sel { start: pos, end: pos, line: Some(line), force_source: false }), tx);
            {
                let f = &mut self.reader.find;
                f.open = true;
                f.q = TextEdit::new(seed.clone());
                f.searched = seed;
                f.due = None;
            }
            let m = self.source_matches();
            self.reader.find.cur = m.iter().position(|r| r.start >= pos).unwrap_or(0);
            return;
        }
        self.open_file(path, None, tx);
        let f = &mut self.reader.find;
        f.open = true;
        f.q = TextEdit::new(seed.clone());
        f.searched = seed;
        f.due = None;
        f.cur = 0;
        self.show_match(false, tx);
    }

    /// Chooses the result keyed `key`, by a click, Enter or Space on its row or Enter in the
    /// field (SB-63, SB-64, SB-66, SB-88). A note's row opens it in the current mode and gives
    /// it the keyboard, closing the drawer, even when it showed already (SB-122). A tag's row
    /// lists the tag's notes; chosen by keys, the keyboard goes to the first of them.
    pub fn choose_result(&mut self, key: &str, tx: &mut Tx) {
        use crate::search::Row;
        let Some(r) = self.results() else { return };
        let Some(row) = r.rows().find(|row| row.key() == key) else { return };
        if let Row::Tag(tag, _) = row {
            self.search_tag(tag, tx);
            let first = self.results().and_then(|r| r.tagged.first().map(|p| Row::Tagged(p).key()));
            if let Some(k) = first.filter(|_| tx.by_keys()) {
                self.query.focused = false;
                self.res_focus = Some(k.clone());
                tx.focus(k.clone(), true);
                tx.scroll_into_view(k);
            }
            return;
        }
        let at = match row {
            Row::Text(h) => Some((h.first.pos, h.first.line)),
            _ => None,
        };
        let path = row.note().unwrap_or_default().to_string();
        self.search_opened_sidebar = false;
        self.res_focus = None;
        self.query.focused = false;
        self.open_result(&path, at, tx);
        self.close_drawer(tx);
        self.keys_to_note(tx);
    }

    /// `Ctrl+Enter` on a search result or in the search field (`P-PAL-04`): opens the matched
    /// note in a tab while keeping keyboard focus in Sidebar Search (and keeping a narrow sidebar
    /// drawer open) for rapid multi-open.
    pub fn choose_result_new_tab(&mut self, key: &str, keep_focus: &str, focus_ring: bool, tx: &mut Tx) {
        use crate::search::Row;
        let Some(r) = self.results() else { return };
        let Some(row) = r.rows().find(|row| row.key() == key) else { return };
        if let Row::Tag(tag, _) = row {
            self.search_tag(tag, tx);
            return;
        }
        let at = match row {
            Row::Text(h) => Some((h.first.pos, h.first.line)),
            _ => None,
        };
        let path = row.note().unwrap_or_default().to_string();
        let kept_auto = self.search_opened_sidebar;
        self.open_result(&path, at, tx);
        self.search_opened_sidebar = kept_auto;
        self.want_editor_focus = false;
        self.refresh_sidebar_drawer_context();
        if keep_focus == "search" {
            self.res_focus = None;
            self.query.focused = true;
            tx.focus("search", false);
        } else {
            self.res_focus = Some(keep_focus.to_string());
            self.query.focused = false;
            tx.focus(keep_focus.to_string(), focus_ring);
            tx.scroll_into_view(keep_focus.to_string());
        }
    }

    /// Whether the collapsible Outline heading/column filter input is currently shown.
    pub fn outline_filter_active(&self) -> bool {
        self.outline_filter_open || !self.outline_query.text.is_empty()
    }

    /// Expands the Outline filter input in-place and focuses it with any existing query selected.
    pub fn open_outline_filter(&mut self, tx: &mut Tx) {
        self.outline_filter_open = true;
        let n = self.outline_query.text.len();
        self.outline_query.set_selection(0, n);
        self.outline_query.focused = true;
        self.wake_quiet_typing(true);
        tx.focus("outline-filter", false);
    }

    /// Collapses the Outline filter input, clearing any query and returning focus cleanly.
    pub fn close_outline_filter(&mut self, tx: &mut Tx) {
        self.outline_query = TextEdit::new("");
        self.outline_filter_open = false;
        self.outline_query.focused = false;
        if self.layer().is_none() {
            self.keys_to_note(tx);
        } else {
            tx.focus("outline-filter-btn", false);
        }
    }

    /// Esc in Outline filter or rows (`P-SIDE-02`): a showing notice goes first; then a non-empty
    /// filter query clears and focus returns to `outline-filter` with its ring, docked or in the
    /// drawer. False when the filter was empty already (collapsing it back to the header), so the
    /// caller returns focus to the note or closes the outline drawer.
    pub fn outline_escape(&mut self, tx: &mut Tx) -> bool {
        if self.esc_takes_notice() {
            return true;
        }
        if !self.outline_query.text.is_empty() {
            self.outline_query = TextEdit::new("");
            self.outline_filter_open = true;
            self.outline_query.focused = true;
            tx.focus("outline-filter", true);
            return true;
        }
        if self.outline_filter_open {
            self.outline_filter_open = false;
            self.outline_query.focused = false;
        }
        false
    }

    /// Borrowed set of collapsed Outline heading keys for the active tab (zero allocation on view frames).
    pub fn outline_collapsed_ref(&self) -> &HashSet<OutlineKey> {
        static EMPTY: std::sync::OnceLock<HashSet<OutlineKey>> = std::sync::OnceLock::new();
        self.active
            .as_deref()
            .and_then(|rel| self.outline_collapsed.get(rel))
            .unwrap_or_else(|| EMPTY.get_or_init(HashSet::new))
    }

    /// Toggles collapsed state of Outline heading `key` on the active tab.
    pub fn toggle_outline_collapse(&mut self, key: OutlineKey) {
        let Some(rel) = self.active.clone() else { return };
        let set = self.outline_collapsed.entry(rel).or_default();
        if !set.remove(&key) {
            set.insert(key);
        }
        self.outline_collapse_gen = self.outline_collapse_gen.wrapping_add(1);
    }

    /// Explicitly collapses (`collapsed = true`) or expands (`collapsed = false`) Outline heading
    /// `key` on the active tab. Returns true when state changed.
    pub fn set_outline_collapse(&mut self, key: OutlineKey, collapsed: bool) -> bool {
        let Some(rel) = self.active.clone() else { return false };
        let set = self.outline_collapsed.entry(rel).or_default();
        let changed = if collapsed { set.insert(key) } else { set.remove(&key) };
        if changed {
            self.outline_collapse_gen = self.outline_collapse_gen.wrapping_add(1);
        }
        changed
    }

    /// Visible Outline heading rows for the active tab, respecting live filter and per-tab collapse.
    pub fn outline_rows(&self, heads: &[md::Heading]) -> Vec<OutlineRow> {
        project_outline_rows(heads, &self.outline_query.text, self.outline_collapsed_ref())
    }

    /// Visible Kanban column jump rows for Outline in Board mode, respecting live filter.
    pub fn outline_board_columns(&self, heads: &[md::Heading]) -> Vec<OutlineBoardCol> {
        if self.mode != Mode::Board || !self.active_is_kanban() {
            return Vec::new();
        }
        let (t, board) = self.board_model();
        let filters = self.board_filters();
        let active_col_id = self
            .board_selected()
            .and_then(|id| t.find(id))
            .and_then(|idx| board.find_column(idx).or_else(|| board.find_card_column(idx)))
            .map(|ci| board.columns[ci].key_id(&t));
        let q = self.outline_query.text.trim().to_ascii_lowercase();
        let mut out = Vec::with_capacity(board.columns.len());
        for (ci, col_data) in board.columns.iter().enumerate() {
            let n = &t.nodes[col_data.heading];
            let title = if n.label.is_empty() { "Untitled".to_string() } else { n.label.clone() };
            if !q.is_empty() && !title.to_ascii_lowercase().contains(&q) {
                continue;
            }
            let line = n.own.start;
            let col_id = n.id;
            let head_idx = heads.iter().position(|h| h.line == line).unwrap_or(ci);
            out.push(OutlineBoardCol {
                head_idx,
                col_id,
                line,
                title,
                branch: n.branch,
                card_count: col_data.filtered_cards(&t, filters).len(),
                folded: self.board_is_col_folded(col_id),
                active: active_col_id == Some(col_id),
            });
        }
        out
    }

    /// Esc in search, from the field or a result (SB-89, SB-90, SB-92, SB-93): a showing
    /// notice goes first; then a query clears, and the keyboard is in the field with its ring,
    /// docked or in the drawer. False when the field was empty already, for the caller's own
    /// Esc: the note takes the keyboard (`leave_search`), or the drawer closes.
    pub fn search_escape(&mut self, tx: &mut Tx) -> bool {
        if self.esc_takes_notice() {
            return true;
        }
        if self.query.text.is_empty() {
            self.search_open = false;
            self.query.focused = false;
            return false;
        }
        self.query = TextEdit::new("");
        self.res_focus = None;
        self.reset_search_busy();
        self.search_open = true;
        self.query.focused = true;
        tx.focus("search", true);
        true
    }

    /// Esc step 2 from an empty docked search field (`P-PAL-04`): collapses the search bar,
    /// returns focus directly to the active note pane and collapses the docked sidebar if
    /// `Ctrl+Shift+F` auto-opened it.
    pub fn leave_search(&mut self, tx: &mut Tx) {
        self.res_focus = None;
        self.search_open = false;
        self.query.focused = false;
        self.reset_search_busy();
        if self.search_opened_sidebar {
            self.search_opened_sidebar = false;
            if self.view_w.get() >= SIDEBAR_DOCK_W {
                self.persist.left_open = false;
            }
        }
        self.keys_to_note(tx);
    }

    /// The footer's tags button (SB-74, SB-75): every tag, as the search for "#", with the
    /// keyboard in the field and the caret after it, so typing narrows them. While the tags
    /// show it clears the field and collapses search instead.
    pub fn toggle_tags(&mut self, tx: &mut Tx) {
        if self.query.text.trim_start().starts_with('#') {
            self.query = TextEdit::new("");
            self.res_focus = None;
            self.reset_search_busy();
            self.search_open = false;
            self.query.focused = false;
            if tx.focused().is_some_and(|k| k.starts_with("res-")) {
                tx.focus("foot-tags", true);
            }
            return;
        }
        self.search_open = true;
        self.query = TextEdit::new("#");
        self.res_focus = None;
        self.reset_search_busy();
        self.query.set_selection(1, 1);
        self.query.focused = true;
        self.wake_quiet_typing(true);
        tx.focus("search", false);
    }

    pub fn search_tag(&mut self, tag: &str, tx: &mut Tx) {
        if self.note_mode() {
            return;
        }
        self.search_open = true;
        self.show_left(tx);
        self.query = TextEdit::new(format!("#{tag}"));
        self.res_focus = None;
        self.reset_search_busy();
        let n = self.query.text.len();
        self.query.set_selection(n, n);
        self.query.focused = true;
        tx.focus("search", false);
    }

    pub fn open_palette(&mut self, mode: PalMode, tx: &mut Tx) {
        self.open_layer(
            crate::layer::Layer::Palette(Palette {
                mode,
                q: TextEdit::new(""),
                idx: 0,
                move_path: None,
                slide_dir: 0,
                slide_source: crate::motion::InputSource::Pointer,
                mode_gen: 0,
            }),
            tx,
        );
        tx.focus("pal-input", false);
    }

    /// Opens the folder-picker palette to move `note_path` into another folder.
    pub fn open_move_picker(&mut self, note_path: &str, tx: &mut Tx) {
        if self.refuse_in_note_mode() || !self.files().contains_key(note_path) {
            return;
        }
        self.open_layer(
            crate::layer::Layer::Palette(Palette {
                mode: PalMode::MoveFolder,
                q: TextEdit::new(""),
                idx: 0,
                move_path: Some(note_path.to_string()),
                slide_dir: 0,
                slide_source: crate::motion::InputSource::Pointer,
                mode_gen: 0,
            }),
            tx,
        );
        tx.focus("pal-input", false);
    }

    /// Esc with the keyboard on a stop or in a field of the page, or anywhere in a drawer: a
    /// showing notice goes first, as it does from the note, and the keyboard stays where it was;
    /// the next Esc closes the drawer. Any other open layer (the palette, Settings, help, the
    /// lock dialog, the edit sheet, a menu, a menu over a drawer) takes Esc before the notice,
    /// so under one this does nothing.
    pub(crate) fn esc_takes_notice(&mut self) -> bool {
        if matches!(self.layer().map(Layer::kind), None | Some(crate::layer::Kind::Drawer(_))) && self.notice.take().is_some() {
            self.notice_open = None;
            return true;
        }
        false
    }

    /// Closes inline page prompts (new folder, folder rename, note rename, vault create).
    pub(crate) fn escape_prompts(&mut self, tx: &mut Tx) -> bool {
        if self.new_folder.is_some() {
            self.new_folder = None;
        } else if self.renaming_folder.is_some() {
            self.renaming_folder = None;
        } else if self.renaming.is_some() {
            self.cancel_rename(tx);
        } else if self.creating.is_some() {
            self.creating = None;
            tx.focus("create", tx.by_keys());
        } else {
            return false;
        }
        true
    }

    /// Esc on the page, with no layer open (an open layer takes Esc first, `keys::on_key`):
    /// the notice goes, then new folder, rename and the create prompt close, then zen mode ends.
    /// Mounted canvas views (`active_view != Primary`) never run window-level escape, and a
    /// canvas tab never exits zen mode on Esc (`Ctrl+.` / Zen button leaves zen mode instead).
    /// The keyboard stays where it was.
    pub fn escape(&mut self, tx: &mut Tx) -> bool {
        if self.active_view != crate::note_view::ViewId::Primary {
            return false;
        }
        if self.mode == Mode::Board && self.board_escape_hold(tx) {
            return true;
        }
        if self.dismiss_notice() {
            return true;
        }
        if self.escape_prompts(tx) {
            return true;
        }
        if self.dismiss_zen_edge(tx) {
            return true;
        }
        if self.is_canvas_tab() {
            return false;
        }
        if self.focus {
            self.focus = false;
            return true;
        }
        false
    }

    /// Resolves which note should display the inline `conflict-banner` / `conflict-diff-view`:
    /// on a note tab, the active note; on a canvas tab, the highest-priority mounted or placed
    /// note with an unresolved external conflict (Peek -> Open beside -> stepped-in -> placed card)
    /// so dirty mounted editors get the exact same conflict handling as the window (`F1`).
    pub(crate) fn conflict_banner_note(&self) -> Option<String> {
        let active = self.active.as_deref()?;
        if !crate::canvas::is_canvas(active) {
            return Some(active.to_string());
        }
        let has_banner = |rel: &str| {
            self.disk_sync.conflict(rel).is_some()
                || md::conflict_origin(rel).is_some()
                || !self.conflict_copies_for(rel).is_empty()
        };
        if let Some(p) = self.canvas.peek.as_ref()
            && has_banner(&p.file)
        {
            return Some(p.file.clone());
        }
        if let Some(b) = self.canvas.beside.as_ref()
            && has_banner(&b.file)
        {
            return Some(b.file.clone());
        }
        if let Some(sid) = self.canvas.stepped_in.as_deref()
            && let Some(rel) = self
                .canvas
                .doc
                .as_ref()
                .and_then(|d| d.nodes.iter().find(|n| n.id == sid))
                .and_then(|n| n.file.as_deref())
            && has_banner(rel)
        {
            return Some(rel.to_string());
        }
        if let Some(doc) = self.canvas.doc.as_ref() {
            for n in &doc.nodes {
                if let Some(rel) = n.file.as_deref()
                    && crate::canvas_app::is_note_path(rel)
                    && self.disk_sync.conflict(rel).is_some()
                {
                    return Some(rel.to_string());
                }
            }
        }
        None
    }

    /// Toggles the inline line-by-line conflict diff view for the active note or conflicted canvas note.
    pub fn toggle_conflict_diff(&mut self) {
        let Some(target) = self.conflict_banner_note() else {
            self.conflict_diff = None;
            return;
        };
        if self.conflict_diff.as_deref() == Some(target.as_str()) {
            self.conflict_diff = None;
        } else {
            self.conflict_diff = Some(target);
        }
    }

    /// Opens the original note for a sync conflict copy, or shows a notice if it was deleted.
    pub fn open_conflict_original(&mut self, orig: &str, tx: &mut Tx) {
        if self.files().contains_key(orig) {
            self.open_file(orig, None, tx);
        } else {
            self.notice = Some(format!("Original note {orig} does not exist."));
            self.notice_open = None;
        }
    }

    /// Replaces `orig` with the active conflict copy's content (as an undoable edit when open),
    /// writes atomically to disk, opens `orig`, and moves `conflict_rel` to `.trash`.
    pub fn keep_conflict_version(&mut self, conflict_rel: &str, orig: &str, tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        if self.note_locked(conflict_rel) || self.note_locked(orig) {
            self.notice = Some("Unlock both notes before resolving this conflict.".into());
            self.notice_open = None;
            return;
        }
        let Some(text) = self.note_text(conflict_rel).map(str::to_string) else { return };
        let prev_orig = self.files().get(orig).cloned();
        if prev_orig.is_some() {
            let old_len = self.note_text(orig).map_or(0, str::len);
            self.splice_note(orig, 0..old_len, &text);
        } else {
            if let Some(v) = &mut self.vault {
                v.put(orig.to_string(), text.clone());
                let now = now_ns();
                v.set_born(orig.to_string(), now);
                v.set_modified(orig.to_string(), now);
                let mut d = md::dir(orig).to_string();
                while !d.is_empty() {
                    if !v.folders.contains(&d) {
                        v.folders.push(d.clone());
                    }
                    d = md::dir(&d).to_string();
                }
                v.folders.sort();
            }
            self.sync_note_text_across_views(orig, None, &text, None, false);
            self.mark_dirty(orig);
            self.rebuild_names();
        }
        self.flush_notes();
        self.open_file(orig, None, tx);
        self.delete_path(conflict_rel);
        if let Some(d) = &mut self.deleted {
            d.custom_msg = Some(format!("Kept version in {}", md::base(orig)));
            d.overwrite = Some((orig.to_string(), prev_orig.clone()));
            // On Undo, stay on `orig` if it existed before, otherwise reopen the conflict copy.
            d.active = if prev_orig.is_some() { Some(orig.to_string()) } else { Some(conflict_rel.to_string()) };
        }
    }

    /// Resolves an external-change conflict on `rel` by writing Tarn's local version over disk.
    pub fn resolve_external_keep_mine(&mut self, rel: &str, tx: &mut Tx) {
        if self.conflict_diff.as_deref() == Some(rel) {
            self.conflict_diff = None;
        }
        let Some((root, text)) = self.vault.as_ref().and_then(|v| v.files().get(rel).map(|t| (v.path.clone(), t.clone()))) else {
            self.disk_sync.remove(rel);
            return;
        };
        self.disk_sync.record_unconditional_write(rel, &text);
        self.writer.send(Op::Write { root, rel: rel.to_string(), text, expect_rev: None });
        self.sync_after_save();
        self.toast("Kept your version", tx);
    }

    /// Resolves an external-change conflict on `rel` by loading the version currently on disk.
    pub fn resolve_external_use_disk(&mut self, rel: &str, tx: &mut Tx) {
        let Some(conflict) = self.disk_sync.resolve_use_disk(rel) else { return };
        if self.conflict_diff.as_deref() == Some(rel) {
            self.conflict_diff = None;
        }
        match conflict {
            ExternalConflict::Modified { disk_text } => {
                self.ingest_external_note(rel, disk_text, false);
                self.rebuild_names();
                self.board_enforce_kanban(None);
                self.toast("Loaded version from disk", tx);
            }
            ExternalConflict::Deleted => {
                self.resolve_external_accept_delete(rel, tx);
            }
        }
    }

    /// Resolves an external-deletion conflict on `rel` by discarding local unsaved edits and
    /// removing the note from the open vault and tabs.
    pub fn resolve_external_accept_delete(&mut self, rel: &str, tx: &mut Tx) {
        self.disk_sync.resolve_accept_delete(rel);
        if self.conflict_diff.as_deref() == Some(rel) {
            self.conflict_diff = None;
        }
        if let Some(v) = &mut self.vault {
            v.take(rel);
        }
        self.purge_note_editors(rel);
        if self.tabs.contains(&rel.to_string()) {
            self.close_tab(rel);
        }
        self.recent.retain(|x| x != rel);
        self.rebuild_names();
        self.board_enforce_kanban(None);
        self.toast("Closed removed note", tx);
    }

    /// Moves a sync conflict copy to `.trash` and switches to `orig` if it exists.
    pub fn discard_conflict_version(&mut self, conflict_rel: &str, orig: &str, tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        if self.files().contains_key(orig) {
            self.open_file(orig, None, tx);
        }
        self.delete_path(conflict_rel);
    }

    /// Moves the caret, the preview or the map to line `line`. On the map its node is selected
    /// and centred, and the map gets the keyboard (MAP-067).
    pub fn jump(&mut self, line: usize, tx: &mut Tx) {
        // From the outline's drawer: the page moves, and the drawer gives it back.
        self.close_layers(tx);
        match self.mode {
            Mode::Source => self.source_jump(line, tx),
            Mode::Edit => self.wysiwym_jump(line, tx),
            Mode::Preview => self.jump_block(line, tx),
            Mode::Map => {
                self.map_go_line(line, tx);
                self.keys_to_note(tx);
            }
            Mode::Board => self.board_jump(line, tx),
        }
    }

    pub fn set_theme(&mut self, theme: &str) {
        self.persist.settings.theme = theme.into();
        self.persist_later();
    }

    pub fn settings_mut(&mut self) -> &mut Settings {
        self.persist_later();
        &mut self.persist.settings
    }

    /// A settings text field, made on first use with `init`.
    pub fn field(&mut self, key: &str, init: impl FnOnce() -> String) -> &mut TextEdit {
        self.fields.entry(key.to_string()).or_insert_with(|| TextEdit::new(init()))
    }
}

pub(crate) fn now_ns() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

/// "Thursday 12 November", as `toLocaleDateString('en-GB')` writes it.
fn long_date(year: i32, month: u32, day: u32) -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    // Sakamoto's method: 0 is Sunday.
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let w = (y + y / 4 - y / 100 + y / 400 + T[(month as usize + 11) % 12] + day as i32).rem_euclid(7);
    format!("{} {} {}", DAYS[w as usize], day, MONTHS[(month as usize + 11) % 12])
}

#[cfg(test)]
mod zen_hover_tests {
    use super::{ZenEdge, ZenHover, point_in_zen_band};

    #[test]
    fn dwell_opens_only_after_120ms_and_quick_pass_never_opens() {
        let mut z = ZenHover::default();
        assert!(z.on_band_hover(ZenEdge::Left, true, 1.0, false, true).is_some());
        assert_eq!(z.open, None);

        // Quick pass leaving before 120 ms cancels dwell.
        let (changed, _, _) = z.poll(1.08, true, false, false, |_| true);
        assert!(!changed && z.open.is_none());
        z.on_band_hover(ZenEdge::Left, false, 1.09, false, true);
        let (changed, _, _) = z.poll(1.25, true, false, false, |_| true);
        assert!(!changed && z.open.is_none());

        // Full 120 ms dwell opens.
        z.on_band_hover(ZenEdge::Left, true, 2.0, false, true);
        let (changed, _, wake) = z.poll(2.119, true, false, false, |_| true);
        assert!(!changed && z.open.is_none() && wake.is_some());
        let (changed, _, _) = z.poll(2.12, true, false, false, |_| true);
        assert!(changed && z.open == Some(ZenEdge::Left));
    }

    #[test]
    fn typing_lock_suppresses_edge_open_for_600ms_and_cancels_pending_dwell() {
        let mut z = ZenHover::default();
        // Keystroke at t = 1.0 locks edge hover until t = 1.60.
        z.on_keystroke(1.0);
        assert!(z.typing_locked(1.0));
        assert!(z.typing_locked(1.599));
        assert!(!z.typing_locked(1.60));

        // Entering the hot band during the 600 ms window does not arm dwell.
        assert!(z.on_band_hover(ZenEdge::Left, true, 1.1, false, true).is_none());
        let (changed, _, _) = z.poll(1.4, true, false, false, |_| true);
        assert!(!changed && z.open.is_none());
        // Cursor parked inside band does not ghost-pop after typing lock expires.
        let (changed, _, _) = z.poll(2.0, true, false, false, |_| true);
        assert!(!changed && z.open.is_none());

        // Intentional pointer movement inside band after 600 ms arms 120 ms dwell.
        assert!(z.on_pointer_move((4.0, 150.0), false, 2.0, 1280.0, 800.0, false, |_| true).is_some());
        // Typing mid-dwell cancels the pending open immediately.
        z.on_keystroke(2.05);
        let (changed, _, _) = z.poll(2.20, true, false, false, |_| true);
        assert!(!changed && z.open.is_none());

        // After 600 ms from 2.05 (at 2.65), moving inside band opens after 120 ms.
        assert!(z.on_pointer_move((5.0, 150.0), false, 2.66, 1280.0, 800.0, false, |_| true).is_some());
        let (changed, _, _) = z.poll(2.78, true, false, false, |_| true);
        assert!(changed && z.open == Some(ZenEdge::Left));
    }

    #[test]
    fn mouse_button_held_and_modal_layer_block_open() {
        let mut z = ZenHover::default();
        z.on_press();
        assert!(z.on_band_hover(ZenEdge::Left, true, 1.0, false, true).is_none());
        let (changed, _, _) = z.poll(1.3, true, false, false, |_| true);
        assert!(!changed && z.open.is_none());

        // Releasing button and moving arms dwell; pressing mid-dwell cancels it.
        assert!(z.on_pointer_move((4.0, 150.0), false, 1.5, 1280.0, 800.0, false, |_| true).is_some());
        z.on_press();
        let (changed, _, _) = z.poll(1.7, true, false, false, |_| true);
        assert!(!changed && z.open.is_none());

        // Modal/menu layer (`blocked = true`) blocks open and closes open panel.
        z.on_pointer_move((4.0, 150.0), false, 2.0, 1280.0, 800.0, false, |_| true);
        let (changed, _, _) = z.poll(2.12, true, false, false, |_| true);
        assert!(changed && z.open == Some(ZenEdge::Left));
        let (changed, _, _) = z.poll(2.15, true, true, false, |_| true);
        assert!(changed && z.open.is_none());
    }

    #[test]
    fn leave_grace_holds_160ms_and_reentry_cancels_close() {
        let mut z = ZenHover::default();
        z.on_band_hover(ZenEdge::Left, true, 1.0, false, true);
        let (changed, _, _) = z.poll(1.12, true, false, false, |_| true);
        assert!(changed && z.open == Some(ZenEdge::Left));

        // Move onto panel then leave band: stays open.
        z.on_panel_hover(ZenEdge::Left, true, 1.15);
        assert!(z.on_band_hover(ZenEdge::Left, false, 1.16, false, true).is_none());
        let (changed, _, _) = z.poll(1.50, true, false, false, |_| true);
        assert!(!changed && z.open == Some(ZenEdge::Left));

        // Leave panel: stays open for 159 ms, re-entering cancels close.
        assert!(z.on_panel_hover(ZenEdge::Left, false, 2.0).is_some());
        let (changed, _, _) = z.poll(2.159, true, false, false, |_| true);
        assert!(!changed && z.open == Some(ZenEdge::Left));
        z.on_panel_hover(ZenEdge::Left, true, 2.159);
        let (changed, _, _) = z.poll(2.50, true, false, false, |_| true);
        assert!(!changed && z.open == Some(ZenEdge::Left));

        // Leave panel again and wait full 160 ms: closes.
        assert!(z.on_panel_hover(ZenEdge::Left, false, 3.0).is_some());
        let (changed, _, _) = z.poll(3.16, true, false, false, |_| true);
        assert!(changed && z.open.is_none());
    }

    #[test]
    fn mutual_exclusion_across_actions_left_right_and_esc_suppression() {
        let mut z = ZenHover::default();
        z.on_pointer_move((4.0, 150.0), false, 1.0, 1280.0, 800.0, false, |_| true);
        z.on_band_hover(ZenEdge::Left, true, 1.0, false, true);
        let (changed, _, _) = z.poll(1.12, true, false, false, |_| true);
        assert!(changed && z.open == Some(ZenEdge::Left));

        // Hovering zen-actions immediately closes Left and blocks re-open while active.
        assert!(z.on_actions_hover(true));
        assert_eq!(z.open, None);
        assert!(z.on_band_hover(ZenEdge::Left, true, 1.2, false, true).is_none());
        z.on_actions_hover(false);

        // Switching from Left to Right closes Left cleanly (only one edge open at a time).
        z.on_band_hover(ZenEdge::Left, true, 2.0, false, true);
        z.poll(2.12, true, false, false, |_| true);
        assert_eq!(z.open, Some(ZenEdge::Left));
        z.on_band_hover(ZenEdge::Left, false, 2.20, false, true);
        z.on_band_hover(ZenEdge::Right, true, 2.22, false, true);
        let (changed, _, _) = z.poll(2.34, true, false, false, |_| true);
        assert!(changed && z.open == Some(ZenEdge::Right));

        // Esc dismisses Right and suppresses immediate re-open while pointer stays in Right band.
        z.on_pointer_move((1276.0, 150.0), false, 2.35, 1280.0, 800.0, false, |_| true);
        assert!(z.dismiss(1280.0, 800.0));
        assert_eq!(z.open, None);
        assert_eq!(z.suppressed, Some(ZenEdge::Right));
        assert!(z.on_band_hover(ZenEdge::Right, true, 2.36, false, true).is_none());
        let (changed, _, _) = z.poll(2.60, true, false, false, |_| true);
        assert!(!changed && z.open.is_none());

        // Leaving Right band clears suppression so re-entry works normally.
        z.on_band_hover(ZenEdge::Right, false, 2.70, false, true);
        assert_eq!(z.suppressed, None);
        assert!(z.on_band_hover(ZenEdge::Right, true, 2.80, false, true).is_some());
        let (changed, _, _) = z.poll(2.92, true, false, false, |_| true);
        assert!(changed && z.open == Some(ZenEdge::Right));
    }

    #[test]
    fn hot_band_geometry_clears_titlebar_and_zen_actions() {
        // Titlebar is y = 0..40, zen-actions is y = 4..36; hot bands start at y = 48.
        assert!(!point_in_zen_band(ZenEdge::Left, (4.0, 20.0), 1280.0, 800.0));
        assert!(!point_in_zen_band(ZenEdge::Right, (1276.0, 20.0), 1280.0, 800.0));
        assert!(!point_in_zen_band(ZenEdge::Left, (4.0, 47.0), 1280.0, 800.0));
        assert!(point_in_zen_band(ZenEdge::Left, (4.0, 48.0), 1280.0, 800.0));
        assert!(point_in_zen_band(ZenEdge::Right, (1276.0, 150.0), 1280.0, 800.0));
        assert!(!point_in_zen_band(ZenEdge::Left, (15.0, 150.0), 1280.0, 800.0));
        assert!(!point_in_zen_band(ZenEdge::Left, (4.0, 500.0), 1280.0, 800.0));
    }
}

#[cfg(test)]
mod quiet_typing_tests {
    use super::QuietTyping;

    #[test]
    fn recedes_only_after_800ms_of_active_typing() {
        let mut q = QuietTyping::default();
        assert!(!q.is_receded());
        let wake = q.on_typing(1.0);
        assert!(wake.is_some());
        assert!(!q.is_receded());

        // Continuous typing keeps original 800 ms deadline without pushing it back.
        assert!(q.on_typing(1.30).is_none());
        let (changed, rem) = q.poll(1.799, true);
        assert!(!changed && !q.is_receded() && rem.is_some());

        let (changed, rem) = q.poll(1.80, true);
        assert!(changed && q.is_receded() && rem.is_none());

        // Further typing while receded causes no redundant rebuilds.
        assert!(q.on_typing(1.90).is_none());
        let (changed, rem) = q.poll(2.00, true);
        assert!(!changed && q.is_receded() && rem.is_none());
    }

    #[test]
    fn pointer_jitter_under_12px_stays_receded_and_over_12px_wakes() {
        let mut q = QuietTyping::default();
        q.seed_pointer((500.0, 400.0));
        q.on_typing(1.0);
        let (changed, _) = q.poll(1.80, true);
        assert!(changed && q.is_receded());

        // Small resting-hand jitter totaling exactly 12.0 px stays receded.
        assert!(!q.on_pointer_move((504.0, 400.0))); // +4 -> 4
        assert!(!q.on_pointer_move((504.0, 405.0))); // +5 -> 9
        assert!(!q.on_pointer_move((501.0, 405.0))); // +3 -> 12.0 exact
        assert!(q.is_receded());

        // Crossing > 12.0 px wakes cleanly.
        assert!(q.on_pointer_move((501.0, 406.0))); // +1 -> 13.0 > 12.0
        assert!(!q.is_receded());
        assert!(!q.instant_wake);
        assert_eq!(q.started_at, None);
    }

    #[test]
    fn deliberate_pointer_move_before_800ms_cancels_pending_recession() {
        let mut q = QuietTyping::default();
        q.seed_pointer((200.0, 200.0));
        q.on_typing(1.0);
        // Move 15 px at t = 1.4 before 800 ms elapses: cancels pending recession without waking.
        assert!(!q.on_pointer_move((215.0, 200.0)));
        assert_eq!(q.started_at, None);
        let (changed, rem) = q.poll(2.0, true);
        assert!(!changed && !q.is_receded() && rem.is_none());
    }

    #[test]
    fn wakes_on_blur_esc_and_ineligible_context_and_resets_instant_flag() {
        let mut q = QuietTyping::default();
        q.on_typing(1.0);
        assert!(q.poll(1.80, true).0 && q.is_receded());

        // Esc wakes immediately with `instant_wake = true`.
        assert!(q.wake(true));
        assert!(!q.is_receded());
        assert!(q.instant_wake);
        // Redundant wake (e.g. follow-up blur callback) when already awake is a no-op and preserves instant_wake.
        assert!(!q.wake(false));
        assert!(q.instant_wake);

        // Typing again clears instant_wake and re-arms cleanly.
        q.on_typing(3.0);
        assert!(!q.instant_wake);
        assert!(q.poll(3.80, true).0 && q.is_receded());

        // Blur / mode switch / layer open (`eligible = false`) wakes smoothly.
        let (changed, rem) = q.poll(3.90, false);
        assert!(changed && !q.is_receded() && !q.instant_wake && rem.is_none());
    }
}
