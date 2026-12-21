//! Map mode on `App`: each tab's camera, folds and selection, the tree and layout of the note
//! shown, and the actions the map's keys and pointer run (decision 0014, `behavior/map.md`).
//!
//! The camera is `pan + world × zoom` in the canvas's own points. Each tab keeps it twice: as
//! plain numbers, which the view reads to choose what to mount, and as the `Live` values the
//! world element draws with, so a pan or zoom that mounts nothing new runs no view.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::time::Duration;

use rune::{Family, Live, TextEdit, TextStyle, Tx};

use crate::app::{App, Mode};
use crate::blocks::Link;
use crate::map::{self, Body, NodeId, NodeKind, ROOT, Tree};
use crate::map_geom::{Arrow, Dir, FOLD_DOT_R, Rel};
use crate::map_fold::Folds;
use crate::map_layout::{self, Laid, Metrics};
use crate::page;

pub const ZOOM_MIN: f32 = 0.1;
pub const ZOOM_MAX: f32 = 4.0;
/// How far past the canvas's edges nodes are always mounted (MAP-045).
pub const OVERSCAN: f32 = 160.0;
/// How far past the canvas's edges a fresh mount reaches, in screen points. A pan keeps the
/// mount until the canvas and its overscan leave it, so it runs the view once per
/// `REACH - OVERSCAN` points instead of each time a node crosses the edge.
const REACH: f32 = 640.0;
/// A mount outlives a zoom in by at most this factor, past which it holds too many nodes.
const MOUNT_ZOOM: f32 = 1.5;
/// Below this zoom card hover chips switch from labelled pills to compact square icon buttons.
pub const COMPACT_CHIP_ZOOM: f32 = 0.65;
/// The least zoom a map is fitted at when it opens or its layout changes; below it the map
/// shows at 1.0 instead (MAP-065, MAP-089).
const FIT_FLOOR: f32 = 0.7;

/// World-point side of compact icon-only card chips at zoom `z`, or `None` for normal full
/// labelled chips (`z >= COMPACT_CHIP_ZOOM`). Quantized in 0.04 zoom steps so pan/fine zoom
/// stays live-only while compact chips stay steadily ~20 pt on screen across 0.64× down to Fit.
pub fn chip_compact_side(z: f32) -> Option<f32> {
    if z >= COMPACT_CHIP_ZOOM {
        return None;
    }
    let qz = ((z / 0.04).round() * 0.04).clamp(0.24, 0.64);
    Some((20.0 / qz).round().clamp(30.0, 80.0))
}
/// What `ensureVisible` keeps between a node and the canvas's edges (MAP-036).
const MARGIN: f32 = 40.0;
/// Side length and outward clearance of the Show Branch Only return icon button on the side
/// opposite to the branch's expansion.
pub const BRANCH_BACK_SIDE: f32 = 24.0;
pub const BRANCH_BACK_GAP: f32 = crate::map_layout::GLASS_PAD[0] + 6.0;
/// Camera glides (MAP-043).
const GLIDE: f64 = 0.2;
/// One tab's map: kept for the session, dropped with the tab (MAP-044).
pub struct MapView {
    pub pan: [f32; 2],
    pub zoom: f32,
    pub live_pan: Live<[f32; 2]>,
    pub live_zoom: Live<f32>,
    pub folds: Folds,
    /// Bumped on every fold change, so the layout runs again.
    pub fold_ver: u64,
    pub selected: NodeId,
    /// Explicitly marked/selected non-root map nodes (complete set that may include or exclude
    /// keyboard focus `selected`, decision 0016).
    pub multi_sel: std::collections::HashSet<NodeId>,
    /// Range-selection anchor for `Shift+Click` / `Ctrl+Shift+Click` / `Shift+Arrow` extension.
    pub multi_anchor: Option<NodeId>,
    /// When set, isolates the map to only this branch and its descendants ("Show Branch Only").
    pub branch_only: Option<NodeId>,
    /// Camera `(pan, zoom)` saved right before entering Show Branch Only so exiting restores the
    /// user's prior zoom level instead of zooming out to the whole map.
    pub branch_only_cam: Option<([f32; 2], f32)>,
    /// The camera has been placed once (MAP-065).
    pub placed: bool,
    /// True after the user explicitly zoomed this map view (keys, mouse wheel, pinch, or HUD),
    /// preventing canvas card layout passes from resetting it back to fit-all.
    pub user_zoomed: bool,
    /// The world rectangle `[x0, y0, x1, y1]` the view mounts nodes in, and the zoom it was
    /// made at (`App::map_region`).
    mount: std::cell::Cell<Option<([f32; 4], f32)>>,
}

impl MapView {
    /// After change `s` turned map `old` into `t`: the folds and the selection follow their
    /// nodes, the selection else to the node at the change (MAP-010, MAP-068).
    pub(crate) fn follow(&mut self, old: &Tree, t: &Tree, s: &map::Splice) {
        let prev_sel = self.selected;
        self.selected = map::follow(old, t, s, prev_sel).unwrap_or_else(|| t.nodes[t.at_line(s.lines.start)].id);
        if !self.multi_sel.is_empty() {
            let next: std::collections::HashSet<NodeId> = self
                .multi_sel
                .iter()
                .copied()
                .filter_map(|id| map::follow(old, t, s, id))
                .filter(|&id| {
                    t.find(id).is_some_and(|i| {
                        i != ROOT && !matches!(t.nodes[i].kind, NodeKind::Footnotes | NodeKind::Footnote { .. })
                    })
                })
                .collect();
            self.multi_sel = next;
        }
        if let Some(a) = self.multi_anchor {
            self.multi_anchor = map::follow(old, t, s, a);
        }
        if let Some(b) = self.branch_only {
            self.branch_only = map::follow(old, t, s, b).filter(|&id| t.find(id).is_some_and(|i| i != ROOT));
            if self.branch_only.is_none() {
                self.branch_only_cam = None;
            }
        }
        let sel = t.find(self.selected).unwrap_or(ROOT);
        self.folds.follow(old, t, sel, |id| map::follow(old, t, s, id));
        self.fold_ver += 1;
    }
}

pub(crate) struct Glide {
    from: ([f32; 2], f32),
    pub(crate) to: ([f32; 2], f32),
    start: f64,
}

/// The typography tier of a node (MAP-038).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tier {
    Root,
    Head1,
    Head,
    Body,
    Card,
}

/// A node's source hash (`Node::src`), tier, body size, wrap width and, for pictures, the
/// images epoch.
type SizeKey = (u64, Tier, u32, u32, u64);
/// The fold version is None before the tab has a view: a new view's first folds, from the
/// note's fold comments, are version 0 and need a layout of their own. The trailing option
/// carries an active provisional `Editing::New(_)` node's reserved size so Flextree keeps it
/// clear of sibling subtrees while typing.
type LaidKey = (String, u64, Option<u64>, Option<NodeId>, u32, u64, &'static str, &'static str, u64, Option<(usize, u32, u32)>);
/// Label sizes, kept while the font epoch and the two fonts stay the same.
type Sizes = (u64, &'static str, &'static str, HashMap<SizeKey, [f32; 2]>);
/// Per-tree O(1) indexed size cache independent of `fold_ver` so folding/unfolding reuses
/// measured `[w, h]` directly without rehashing or constructing `MapSizer`.
type TreeSizesKey = (u64, u32, u32, u64, &'static str, &'static str, u64);
type TreeSizes = Option<(TreeSizesKey, Vec<Option<[f32; 2]>>)>;

pub struct MapState {
    pub views: HashMap<String, MapView>,
    /// The linear mode the map goes back to (MAP-057).
    pub back: Mode,
    /// The canvas's size as last laid out, 0 before it has been.
    pub size: Cell<[f32; 2]>,
    /// The canvas's top-left corner in the window.
    pub(crate) origin: Cell<[f32; 2]>,
    tree: RefCell<Option<(u64, Rc<Tree>)>>,
    laid: RefCell<Option<(LaidKey, Rc<Laid>)>>,
    sizes: RefCell<Sizes>,
    tree_sizes: RefCell<TreeSizes>,
    pub(crate) glide: Option<Glide>,
    /// A touchpad swipe's coast after the fingers lift (`map_throw`).
    pub(crate) throw: crate::map_throw::Throw,
    pub(crate) relayout: Option<crate::map_motion::Relayout>,
    pub(crate) frame: RefCell<Option<crate::map_motion::Frame>>,
    /// The pan when the canvas's drag began.
    pub drag_from: Option<[f32; 2]>,
    pub node_drag: Option<crate::map_drag::NodeDrag>,
    /// Active Shift+Drag / Ctrl+Shift+Drag marquee area selection on the canvas (decision 0016).
    pub marquee: Option<crate::map_drag::MarqueeDrag>,
    /// A drag just dropped, so the press its release makes is not a click.
    pub dropped: bool,
    pub inline: Option<Inline>,
    /// Inline zoom percentage editor inside `map-zoom-hud`.
    pub zoom_edit: Option<ZoomEdit>,
    /// What the field edits for the moment between its edit ending and its view going.
    pub spare: TextEdit,
    /// True while keyboard focus sits on the map canvas (`note-keys` or `map-inline-edit`).
    pub canvas_focused: bool,
    /// Pan saved before nudging the selected node clear of an overlay drawer, keyed by note path.
    pub(crate) drawer_return_pan: Option<(String, [f32; 2])>,
    /// Last Markdown copied or cut from the map, used when `map.paste` runs without an OS clipboard
    /// paste event (e.g. headless replay or rebound key).
    pub(crate) last_copied: Option<String>,
    /// Timestamp when `map_paste_menu` requested the OS clipboard, so headless runs with no
    /// clipboard backend cleanly fall back to `last_copied` after 50 ms.
    pub(crate) pending_paste: Option<f64>,
}

/// Inline zoom percentage input inside `map-zoom-hud`.
pub struct ZoomEdit {
    pub edit: TextEdit,
    /// True once the input has held keyboard focus, so losing it commits and closes.
    pub held: bool,
}

/// Element key of the inline zoom percentage input in `map-zoom-hud`.
pub const ZOOM_FIELD: &str = "zoom-pct-input";

/// The field over a node while its text is edited in place (MAP-016 to MAP-019, MAP-021).
pub struct Inline {
    pub rel: String,
    /// The note's text when the edit began: a commit splices into this text only.
    base: String,
    /// `base`'s map, whose indices the edit names.
    tree: Rc<Tree>,
    what: Editing,
    pub edit: TextEdit,
    /// Shift+Enter starts a new line, rather than committing.
    pub multi: bool,
    /// The note's text with the new node in it, and that text's hash: the map shows it until
    /// the first commit, and the file never holds it.
    preview: Option<(u64, String)>,
    /// The node selected before a new one, which Esc goes back to.
    anchor: NodeId,
    /// The field has had focus, so losing it commits (MAP-017).
    held: bool,
    /// Camera saved when auto-zooming from overview zoom (< 0.85) on `Editing::Node`, restored
    /// on Enter commit or Esc cancel unless the user manually moved the camera.
    edit_return_cam: Option<([f32; 2], f32)>,
    /// Hash of `edit.text` last checked for live field visibility.
    last_hash: u64,
    /// Text when inline editing started, so `Esc` arms before discarding modified edits.
    original: String,
    /// Clock time and edit hash of the first `Esc` press while modified, cleared after 2 s or any edit.
    armed_esc: Option<(f64, u64)>,
}

impl Inline {
    /// The change the field's text makes to `base`, or None when it makes none (MAP-018).
    fn splice(&self) -> Option<map::Splice> {
        match self.what {
            Editing::Node(i) => map::rename(&self.base, &self.tree, i, &self.edit.text),
            Editing::New(new) => map::add(&self.base, &self.tree, new.at, new.kind, &self.edit.text).ok(),
        }
    }
}

#[derive(Clone, Copy)]
enum Editing {
    Node(usize),
    New(NewNode),
}

/// A node not written yet, named in the field (MAP-021 to MAP-023, MAP-087): where it goes, the
/// kind it is written as, and the kinds its place takes.
#[derive(Clone, Copy, Debug)]
pub struct NewNode {
    pub at: map::Add,
    pub kind: map::NewKind,
    pub kinds: map::Kinds,
}

impl MapState {
    pub(crate) fn cached_tree(&self) -> Option<Rc<Tree>> {
        self.tree.borrow().as_ref().map(|(_, t)| Rc::clone(t))
    }

    pub(crate) fn cached_laid(&self) -> Option<Rc<Laid>> {
        self.laid.borrow().as_ref().map(|(_, l)| Rc::clone(l))
    }
}

impl Default for MapState {
    fn default() -> Self {
        MapState {
            views: HashMap::new(),
            back: Mode::Source,
            size: Cell::new([0.0, 0.0]),
            origin: Cell::new([0.0, 0.0]),
            tree: RefCell::new(None),
            laid: RefCell::new(None),
            sizes: RefCell::new((0, "", "", HashMap::new())),
            tree_sizes: RefCell::new(None),
            glide: None,
            throw: Default::default(),
            relayout: None,
            frame: RefCell::new(None),
            drag_from: None,
            node_drag: None,
            marquee: None,
            dropped: false,
            inline: None,
            zoom_edit: None,
            spare: TextEdit::new(""),
            canvas_focused: true,
            drawer_return_pan: None,
            last_copied: None,
            pending_paste: None,
        }
    }
}

pub fn tier(t: &Tree, i: usize) -> Tier {
    let n = &t.nodes[i];
    match &n.kind {
        _ if i == ROOT => Tier::Root,
        NodeKind::Heading { .. } if n.depth == 1 => Tier::Head1,
        NodeKind::Heading { .. } | NodeKind::Footnotes => Tier::Head,
        _ if n.card() => Tier::Card,
        _ => Tier::Body,
    }
}

/// A tier's text style at body size `b`. When `prose` is `theme::SANS` (`Inter Variable`),
/// applies Linear weights (`590` for headings/root, `400` for body), tracking, and OpenType
/// features, and `Tier::Card` uses Linear's UI monospace (`styles::mono_code`).
pub fn style(tier: Tier, b: f32, prose: Family, mono: Family) -> TextStyle {
    if prose == crate::theme::SANS {
        if tier == Tier::Card {
            let size = page::code_size(b);
            return crate::ui::styles::mono_code(size, page::line(size, 1.45));
        }
        let (size, weight, lead) = match tier {
            Tier::Root => (page::step(b, 1.5), crate::ui::styles::weight::SEMIBOLD, 1.3),
            Tier::Head1 => (page::step(b, 1.0), crate::ui::styles::weight::SEMIBOLD, 1.3),
            Tier::Head => (b, crate::ui::styles::weight::SEMIBOLD, 1.35),
            Tier::Body => (b, crate::ui::styles::weight::REGULAR, 1.45),
            Tier::Card => unreachable!(),
        };
        return crate::ui::styles::ui(size, weight, page::line(size, lead));
    }
    let (size, weight, lead, family) = match tier {
        Tier::Root => (page::step(b, 1.5), 700.0, 1.3, prose),
        Tier::Head1 => (page::step(b, 1.0), 700.0, 1.3, prose),
        Tier::Head => (b, 700.0, 1.35, prose),
        Tier::Body => (b, 400.0, 1.45, prose),
        Tier::Card => (page::code_size(b), 400.0, 1.45, mono),
    };
    TextStyle::new(size, weight).family(family).lh(page::line(size, lead))
}

/// The room a task's box takes left of its label at body size `b` (MAP-053): the box and a gap.
pub fn task_room(n: &map::Node, b: f32) -> f32 {
    match n.kind {
        NodeKind::Item { task: crate::blocks::Task::Todo | crate::blocks::Task::Done, .. } if !n.card() => page::task_box(b) + page::r(b * 0.45),
        _ => 0.0,
    }
}

/// The text of Preview's folded-heading `+N` badge at body size `b` (mono, untouched for Preview).
pub fn chip_font(b: f32, mono: Family) -> TextStyle {
    let size = (b * 0.72).round();
    crate::ui::styles::note(mono, size, crate::theme::normal_lh(mono, size))
}

/// The text of Map's Properties badge and `+N` fold pills at body size `b` (Inter Variable,
/// medium weight, tabular numerals).
pub fn ui_chip_font(b: f32) -> TextStyle {
    let size = (b * 0.72).round();
    crate::ui::styles::ui(
        size,
        crate::ui::styles::weight::MEDIUM,
        crate::theme::normal_lh(crate::theme::SANS, size),
    )
    .features(crate::ui::styles::INTER_FEATURES_TNUM)
}

/// The Properties badge by the root (MAP-006): its text and `[x, y, w, h]`, with a 24 pt
/// vertical hit target. None while the root has no place.
pub fn badge(props: usize, l: &Laid, font: TextStyle) -> Option<(String, [f32; 4])> {
    let text = format!("Properties · {props}");
    let w = rune::text::measure(&text, &[], font, None).0.ceil() + 2.0 * BADGE_PAD;
    let h = font.line_height.max(24.0);
    let at = l.badge_box([w, h], l.metrics.pad_x)?;
    Some((text, at))
}

/// Horizontal padding inside the Properties badge pill.
pub const BADGE_PAD: f32 = 6.0;

/// A folded node's `+N` badge, which takes its fold ring's place (MAP-041): its text and its
/// size, at least as tall and as wide as the ring.
pub fn pill_size(hidden: usize, font: TextStyle) -> (String, [f32; 2]) {
    let text = format!("+{hidden}");
    let h = (font.size + 6.0).max(2.0 * FOLD_DOT_R);
    let w = (rune::text::measure(&text, &[], font, None).0.ceil() + 2.0 * PILL_PAD).max(h);
    (text, [w, h])
}

/// A pill's padding either side of its text.
pub const PILL_PAD: f32 = 5.0;

/// The inline field's size for `text`: as wide as the text, at least `least` and at most
/// `max_w`, and as tall as the text wraps to at that width (breaking inside unbreakable tokens
/// wider than `max_w`).
pub fn field_size(text: &str, least: f32, st: TextStyle, max_w: f32) -> [f32; 2] {
    let shown = if text.is_empty() { "M" } else { text };
    let anywhere = rune::text::RichLayoutOptions::new().wrap_anywhere();
    let w = (rune::text::measure_with(shown, &[], st, Some(max_w), anywhere).0.ceil() + 2.0).max(least).min(max_w);
    [w, rune::text::measure_with(shown, &[], st, Some(w), anywhere).1.ceil()]
}

fn edit_hash(e: &TextEdit) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (e.text.as_str(), e.anchor, e.focus).hash(&mut h);
    h.finish()
}

/// Minimum zoom at which inline editing is legible without auto-zooming to 1.0.
const EDIT_ZOOM_MIN: f32 = 0.85;

/// What a node shows: an ordered item's number before its text.
pub fn shown_label(n: &map::Node) -> String {
    match &n.kind {
        NodeKind::Item { marker, ordered: true, .. } if !n.card() => format!("{marker} {}", n.label),
        _ => n.label.clone(),
    }
}

impl App {
    fn fonts(&self) -> (Family, Family, &'static str, &'static str) {
        (crate::theme::SANS, crate::ui::styles::ui_mono_family(), "inter-var", "ui-mono")
    }

    /// The note shown in `view` (`None` = `Primary`), as a map tree, built once per text/layout:
    /// with a new node in it while one is being named.
    pub fn map_tree_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Rc<Tree> {
        let name = self.note_of(view).unwrap_or("");
        let map = self.map_of(view);
        let layout_override = match view.and_then(|sp| sp.layout) {
            Some(crate::note_view::ViewLayout::Map(l)) => Some(l),
            None if view.is_none() => match self.active_layout_override {
                Some(crate::note_view::ViewLayout::Map(l)) => Some(l),
                _ => None,
            },
            _ => None,
        };
        let preview = map.inline.as_ref().filter(|e| e.rel == name).and_then(|e| e.preview.as_ref());
        let (doc, base_ver) = match preview {
            Some((h, text)) => (Rc::new(crate::blocks::build(text)), *h),
            None => {
                let d = self.doc_of(view);
                let h = if view.is_none() {
                    self.doc_hash().unwrap_or(0)
                } else {
                    crate::note_view::text_hash(self.text_of(view))
                };
                (d, h)
            }
        };
        let ver = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (name, base_ver, layout_override).hash(&mut h);
            h.finish()
        };
        if let Some((v, t)) = &*map.tree.borrow()
            && *v == ver
        {
            return t.clone();
        }
        let text = preview.map_or_else(|| self.text_of(view), |p| p.1.as_str());
        let mut t = map::build(&doc, text, name);
        if let Some(l) = layout_override {
            t.opts.layout = l;
        }
        let t = Rc::new(t);
        *map.tree.borrow_mut() = Some((ver, t.clone()));
        t
    }

    /// The note shown, as a map tree, built once per text: with a new node in it while one is
    /// being named.
    pub fn map_tree(&self) -> Rc<Tree> {
        self.map_tree_of(None)
    }

    /// The version of the text `map_tree_of(view)` was built from.
    fn map_ver_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> u64 {
        self.map_of(view).tree.borrow().as_ref().map_or(0, |(v, _)| *v)
    }

    /// The version of the text `map_tree` was built from.
    fn map_ver(&self) -> u64 {
        self.map_ver_of(None)
    }

    /// The map view for `view` (`None` = `Primary`), or None with no note shown.
    pub fn map_view_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<&MapView> {
        self.map_of(view).views.get(self.note_of(view)?)
    }

    /// The active tab's map, or None with no note shown.
    pub fn map_view(&self) -> Option<&MapView> {
        self.map_view_of(None)
    }

    /// The active tab's map, made with the note's opening folds on first use.
    pub fn map_view_mut(&mut self) -> Option<&mut MapView> {
        let a = self.active.clone()?;
        if !self.map.views.contains_key(&a) {
            let t = self.map_tree();
            let saved = match &self.active_view {
                crate::note_view::ViewId::Card(cid) => self.canvas_card_saved_view_camera(cid),
                _ => None,
            };
            let (pan, zoom, placed, user_zoomed) = match saved {
                Some((z, p)) => (p.unwrap_or([0.0, 0.0]), z.clamp(ZOOM_MIN, ZOOM_MAX), true, true),
                None => ([0.0, 0.0], 1.0, false, false),
            };
            let v = MapView { pan, zoom, live_pan: Live::new(pan), live_zoom: Live::new(zoom), folds: t.initial_folds().into_iter().collect(), fold_ver: 0, selected: t.root().id, multi_sel: Default::default(), multi_anchor: None, branch_only: None, branch_only_cam: None, placed, user_zoomed, mount: Default::default() };
            self.map.views.insert(a.clone(), v);
        }
        self.map.views.get_mut(&a)
    }

    /// The selected node's index in `view` (`None` = `Primary`): the root when the selection is gone.
    pub fn map_selected_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> usize {
        let t = self.map_tree_of(view);
        self.map_view_of(view).and_then(|v| t.find(v.selected)).unwrap_or(ROOT)
    }

    /// The selected node's index: the root when the selection is gone.
    pub fn map_selected(&self) -> usize {
        self.map_selected_of(None)
    }

    /// The first line of the nearest heading of level `max` or above that holds the selected
    /// node, or is it: what the outline marks on the map (MAP-067). While a provisional new node
    /// is being named, resolve from the base tree so Outline stays on the real owning heading.
    pub fn map_heading_line(&self, max: usize) -> Option<usize> {
        let name = self.active.as_deref().unwrap_or("");
        let (t, mut i) = match self.map.inline.as_ref().filter(|e| e.rel == name && e.preview.is_some()) {
            Some(e) => {
                let start = match e.what {
                    Editing::New(NewNode { at: map::Add::Child(j), .. }) => Some(j),
                    Editing::New(NewNode { at: map::Add::Before(j) | map::Add::After(j), .. }) => e.tree.nodes[j].parent.or(Some(j)),
                    Editing::Node(j) => Some(j),
                };
                (e.tree.clone(), start)
            }
            None => (self.map_tree(), Some(self.map_selected())),
        };
        while let Some(k) = i {
            if matches!(t.nodes[k].kind, NodeKind::Heading { level, .. } if level <= max) {
                return Some(t.nodes[k].own.start);
            }
            i = t.nodes[k].parent;
        }
        None
    }

    /// The layout of the note shown in `view` (`None` = `Primary`), run again only when the text,
    /// the folds, the text size or the fonts change (MAP-045).
    pub fn map_laid_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Rc<Laid> {
        let map = self.map_of(view);
        let t = self.map_tree_of(view);
        let b = self.settings().size as f32;
        let (prose, mono, prose_id, mono_id) = self.fonts();
        let epoch = rune::text::font_epoch();
        let empty = Folds::default();
        let (folds, fold_ver, view_branch_id) = self.map_view_of(view).map_or((&empty, None, None), |v| (&v.folds, Some(v.fold_ver), v.branch_only));
        let branch_id = view.and_then(|sp| sp.branch_only).or(view_branch_id);
        let branch_root = branch_id.and_then(|id| t.find(id)).filter(|&i| i != ROOT);
        let pics = self.images.epoch.get();
        let m = Metrics::new(b, &t.opts);
        let active = self.note_of(view).unwrap_or("");
        let mut sizes = map.sizes.borrow_mut();
        if (sizes.0, sizes.1, sizes.2) != (epoch, prose_id, mono_id) {
            *sizes = (epoch, prose_id, mono_id, HashMap::new());
        }
        let cache = &mut sizes.3;
        let ver = self.map_ver_of(view);
        let ts_key: TreeSizesKey = (ver, b.to_bits(), m.max_w.to_bits(), epoch, prose_id, mono_id, pics);
        let mut ts_ref = map.tree_sizes.borrow_mut();
        if ts_ref.as_ref().is_none_or(|(k, v)| *k != ts_key || v.len() != t.nodes.len()) {
            *ts_ref = Some((ts_key, vec![None; t.nodes.len()]));
        }
        let fast_sizes = &mut ts_ref.as_mut().unwrap().1;
        let mut sizer: Option<crate::ui::MapSizer<'_>> = None;
        let mut size = |i: usize| {
            let n = &t.nodes[i];
            if let Some(sz) = fast_sizes[i] {
                return sz;
            }
            let nw = m.wrap_w(&n.kind);
            let key = (n.src, tier(&t, i), b.to_bits(), nw.to_bits(), if n.pictures() { pics } else { 0 });
            let [w, h] = *cache.entry(key).or_insert_with(|| sizer.get_or_insert_with(|| crate::ui::MapSizer::for_view(self, view)).size(&t, i, nw));
            let full = [w + task_room(n, b), h];
            fast_sizes[i] = Some(full);
            full
        };
        // The node being edited takes its field's live size, so its neighbours make room as
        // the text grows (MAP-016). A node already named keeps at least its own size.
        let field = map.inline.as_ref().filter(|e| e.rel == active).and_then(|e| {
            let i = self.map_editing_of(view).filter(|&i| i < t.nodes.len())?;
            let nw = m.wrap_w(&t.nodes[i].kind);
            let room = task_room(&t.nodes[i], b);
            let (least, floor) = match e.what {
                Editing::New(_) => (220.0f32.min(nw), 0.0),
                Editing::Node(_) => {
                    let [w, h] = size(i);
                    (w - room, h)
                }
            };
            let [fw, fh] = field_size(&e.edit.text, least, style(tier(&t, i), b, prose, mono), nw);
            Some((i, fw + room, fh.max(floor)))
        });
        let field_key = field.map(|(i, w, h)| (i, w.to_bits(), h.to_bits()));
        let key: LaidKey = (active.to_string(), ver, fold_ver, branch_id, b.to_bits(), epoch, prose_id, mono_id, pics, field_key);
        if let Some((k, l)) = &*map.laid.borrow()
            && *k == key
        {
            return l.clone();
        }
        let chip = ui_chip_font(b);
        let laid = Rc::new(crate::map_layout::layout_branch(
            &t,
            folds,
            branch_root,
            m,
            |i| match field {
                Some((fi, w, h)) if fi == i => [w, h],
                _ => size(i),
            },
            |i| pill_size(t.nodes[i].end - i - 1, chip).1,
        ));
        *map.laid.borrow_mut() = Some((key, laid.clone()));
        laid
    }

    /// The layout of the note shown, run again only when the text, the folds, the text size or
    /// the fonts change (MAP-045).
    pub fn map_laid(&self) -> Rc<Laid> {
        self.map_laid_of(None)
    }

    /// The canvas's size for `view` (`None` = `Primary`), or its configured spec/window size.
    pub fn map_size_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> [f32; 2] {
        match self.map_of(view).size.get() {
            [w, h] if w > 0.0 && h > 0.0 => [w, h],
            _ => match view {
                Some(sp) => [sp.size[0].max(1.0), sp.size[1].max(1.0)],
                None => [self.view_w.get().max(1.0), self.view_h.get().max(1.0)],
            },
        }
    }

    /// The canvas's size, or a guess from the window before it has been laid out.
    pub fn map_size(&self) -> [f32; 2] {
        self.map_size_of(None)
    }

    /// The camera `view` (`None` = `Primary`) draws with.
    pub fn map_camera_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> ([f32; 2], f32) {
        self.map_view_of(view).map_or(([0.0, 0.0], 1.0), |v| (v.pan, v.zoom))
    }

    /// The camera the view draws with.
    pub fn map_camera(&self) -> ([f32; 2], f32) {
        self.map_camera_of(None)
    }

    /// The zoom the canvas HUD displays for `view`.
    pub fn map_target_zoom_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> f32 {
        self.map_of(view).glide.as_ref().map_or_else(|| self.map_camera_of(view).1, |g| g.to.1)
    }

    /// The zoom the canvas HUD displays: the glide target while a zoom glide is in flight so
    /// the readout updates immediately rather than lagging mid-glide.
    pub fn map_target_zoom(&self) -> f32 {
        self.map_target_zoom_of(None)
    }

    /// The world rectangle `view` (`None` = `Primary`) mounts nodes in.
    pub fn map_region_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> [f32; 4] {
        let ([px, py], z) = self.map_camera_of(view);
        let [w, h] = self.map_size_of(view);
        let past = |m: f32| [(-px - m) / z, (-py - m) / z, (w - px + m) / z, (h - py + m) / z];
        // On a canvas card, clip strictly near the card bounds instead of expanding by full-window
        // `REACH` (640 pt) so off-card nodes are never built or drawn (`MF4`).
        if let Some(sp) = view
            && matches!(sp.id, crate::note_view::ViewId::Card(_))
        {
            return past(if sp.interactive { 32.0 } else { 8.0 });
        }
        let need = past(OVERSCAN);
        let Some(v) = self.map_view_of(view) else { return need };
        if let Some((r, at)) = v.mount.get()
            && r[0] <= need[0]
            && r[1] <= need[1]
            && r[2] >= need[2]
            && r[3] >= need[3]
            && z <= at * MOUNT_ZOOM
        {
            return r;
        }
        let zoomed = v.mount.get().is_some_and(|(_, at)| z != at);
        let r = if zoomed { need } else { past(REACH) };
        v.mount.set(Some((r, z)));
        r
    }

    /// The world rectangle the view mounts nodes in: the last one while it still holds the
    /// canvas and its overscan and the camera has not zoomed far into it, else a fresh one that
    /// reaches `REACH` past the canvas when a pan left it. After a zoom it mounts only the
    /// overscan: a zoom outgrows any mount within a few steps, and a wide mount at low zoom
    /// holds hundreds of nodes.
    pub fn map_region(&self) -> [f32; 4] {
        self.map_region_of(None)
    }

    /// The nodes and links `view` (`None` = `Primary`) mounts: whatever meets `map_region_of`.
    pub fn map_mounted_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> (Vec<usize>, Vec<usize>) {
        let t = self.map_tree_of(view);
        let l = self.map_drawn_of(view).laid.clone();
        let [x0, y0, x1, y1] = self.map_region_of(view);
        let meets = |[a0, b0, a1, b1]: [f32; 4]| a1 >= x0 && a0 <= x1 && b1 >= y0 && b0 <= y1;
        // On a non-stepped-in canvas Map card, skip deep leaf nodes too small to read on screen
        // (`< 4.5 pt` tall) while keeping root and top branches so the fitted map silhouette stays
        // intact without building thousands of unreadable glyphs (`MF4`).
        let sel = self.map_selected_of(view);
        let finding_card = view.is_some_and(|sp| matches!(sp.id, crate::note_view::ViewId::Card(_)))
            && self.canvas_find_query().is_some();
        let card_min_h = view.and_then(|sp| {
            (matches!(sp.id, crate::note_view::ViewId::Card(_)) && !sp.interactive && !finding_card)
                .then(|| 4.5 / (self.map_camera_of(view).1 * sp.zoom).max(0.05))
        });
        let mut nodes = Vec::new();
        let mut links = Vec::new();
        for &i in &l.shown {
            let Some(p) = l.at[i] else { continue };
            let tiny_leaf = i != sel && card_min_h.is_some_and(|min_h| t.nodes[i].depth > 1 && p.h < min_h);
            if !tiny_leaf && meets(p.reach()) {
                nodes.push(i);
            }
            if !tiny_leaf && l.branch(&t, i).is_some_and(|b| meets(b.bbox(b.end))) {
                links.push(i);
            }
        }
        (nodes, links)
    }

    /// The nodes and links the view mounts: whatever meets `map_region`. Links are by child.
    pub fn map_mounted(&self) -> (Vec<usize>, Vec<usize>) {
        self.map_mounted_of(None)
    }

    /// The zoom level used for detail switches in `view` (`None` = `Primary`).
    pub fn map_detail_zoom_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> f32 {
        let base = match &self.map_of(view).glide {
            Some(g) => {
                let cur = self.map_camera_of(view).1;
                if g.to.1 > g.from.1 && cur >= 0.50 {
                    g.to.1
                } else {
                    g.from.1.min(g.to.1)
                }
            }
            None => self.map_camera_of(view).1,
        };
        match view {
            Some(sp) if matches!(sp.id, crate::note_view::ViewId::Card(_)) => base * sp.zoom,
            _ => base,
        }
    }

    /// The zoom level used for detail switches (`hit_bucket`, compact card chips).
    /// During a zoom glide, pins hit-bucket and compact-chip switches so they don't thrash mid-glide.
    pub fn map_detail_zoom(&self) -> f32 {
        self.map_detail_zoom_of(None)
    }

    fn map_signature(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let dz = self.map_detail_zoom();
        self.map_region().map(f32::to_bits).hash(&mut h);
        hit_bucket(dz).hash(&mut h);
        chip_compact_side(dz).map(f32::to_bits).hash(&mut h);
        h.finish()
    }

    /// Moves the camera at once, running no view unless what is mounted changes.
    pub fn map_move(&mut self, pan: [f32; 2], zoom: f32, tx: &mut Tx) {
        self.map.throw.stop();
        self.map_move_inner(pan, zoom, tx);
    }

    fn map_move_inner(&mut self, pan: [f32; 2], zoom: f32, tx: &mut Tx) {
        let before = self.map_signature();
        self.map.glide = None;
        self.map.zoom_edit = None;
        self.map.drawer_return_pan = None;
        if let Some(e) = &mut self.map.inline {
            e.edit_return_cam = None;
        }
        self.set_camera(pan, zoom);
        if self.map_signature() == before {
            tx.live_only();
        }
    }

    pub(crate) fn set_camera(&mut self, pan: [f32; 2], zoom: f32) {
        let zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        if let Some(v) = self.map_view_mut() {
            v.pan = pan;
            v.zoom = zoom;
            v.live_pan.set(pan);
            v.live_zoom.set(zoom);
        }
    }

    /// Glides the camera to `to` over 200 ms, or jumps under reduced motion (MAP-043).
    fn map_glide(&mut self, to: ([f32; 2], f32), tx: &mut Tx) {
        let to = (to.0, to.1.clamp(ZOOM_MIN, ZOOM_MAX));
        let from = self.map_camera();
        self.map.zoom_edit = None;
        self.map.throw.stop();
        if crate::motion::reduced() || from == to {
            self.set_camera(to.0, to.1);
            self.map.glide = None;
            return;
        }
        self.map.glide = Some(Glide { from, to, start: self.now.get() });
        tx.wake_after(Duration::from_millis(16));
    }

    /// Before each frame: a camera glide's next step. True when it mounts something new.
    pub(crate) fn poll_map(&mut self, t: f64, tx: &mut Tx) -> bool {
        let mut committed = self.place_due() | self.poll_field(tx) | self.poll_zoom_edit(tx) | self.poll_drag(t, tx) | self.poll_relayout(t, tx);
        let node_menu = matches!(self.menu(), Some(m) if matches!(m.of, crate::layer::MenuOf::Node(_)));
        let focused = node_menu
            || if self.active_view == crate::note_view::ViewId::Primary {
                tx.focused().is_none_or(|k| k == crate::focus::NOTE || k == FIELD)
            } else {
                let stepped = self.canvas.stepped_in.as_deref()
                    == match &self.active_view {
                        crate::note_view::ViewId::Card(id) => Some(id.as_str()),
                        _ => None,
                    };
                stepped
                    && (tx.focused().is_none_or(|k| k == "canvas-stage")
                        || self.tx_focused_base(tx).is_some_and(|k| k == FIELD))
            };
        if self.map.canvas_focused != focused {
            self.map.canvas_focused = focused;
            committed = true;
        }
        if let Some(([dx, dy], running)) = self.map.throw.step(t) {
            let before = self.map_signature();
            let ([px, py], z) = self.map_camera();
            self.set_camera([px + dx, py + dy], z);
            if running {
                tx.wake_after(Duration::ZERO);
            }
            committed |= self.map_signature() != before;
        }
        let Some(g) = &self.map.glide else { return committed };
        let u = ((t - g.start) / GLIDE).clamp(0.0, 1.0) as f32;
        let e = 1.0 - (1.0 - u).powi(3);
        let (from, to) = (g.from, g.to);
        let mix = |a: f32, b: f32| a + (b - a) * e;
        let before = self.map_signature();
        self.set_camera([mix(from.0[0], to.0[0]), mix(from.0[1], to.0[1])], mix(from.1, to.1));
        if u < 1.0 {
            tx.wake_after(Duration::from_millis(16));
        } else {
            self.map.glide = None;
            committed = true;
        }
        committed || self.map_signature() != before
    }

    /// A wheel or touchpad scroll over the canvas pans the camera by its deltas; the fingers'
    /// lift throws it on (`map_throw`).
    pub fn map_wheel(&mut self, e: &rune::WheelEvent, tx: &mut Tx) {
        let t = e.time.unwrap_or_else(|| tx.clock());
        let cz = self.active_view_zoom.max(0.05);
        let (dx, dy) = if e.mods.shift && e.dx == 0.0 { (e.dy / cz, 0.0) } else { (e.dx / cz, e.dy / cz) };
        if e.phase == rune::GesturePhase::Ended && (dx, dy) == (0.0, 0.0) {
            if self.map.throw.released(t, tx.clock(), self.map_size(), e.mods) {
                tx.wake_after(Duration::ZERO);
            }
            tx.live_only();
            return;
        }
        if e.precise {
            self.map.throw.moved((dx, dy), e.phase, t);
        } else {
            self.map.throw.stepped();
        }
        let ([px, py], z) = self.map_camera();
        self.map_move_inner([px + dx, py + dy], z, tx);
    }

    /// A trackpad's fingers landed: the map's coast stops where it is and opens the 50 ms fling
    /// boost window, matching Rune's built-in flings.
    pub fn touchpad_hold(&mut self) {
        self.map.throw.hold(self.now.get());
    }

    /// Scales the camera by `f` about canvas point `(x, y)`: the world point under it stays.
    pub fn map_zoom_about(&mut self, x: f32, y: f32, f: f32, tx: &mut Tx) {
        let ([px, py], z) = self.map_camera();
        let nz = (z * f).clamp(ZOOM_MIN, ZOOM_MAX);
        let (wx, wy) = ((x - px) / z, (y - py) / z);
        if let Some(v) = self.map_view_mut() {
            v.user_zoomed = true;
        }
        self.map_move([x - wx * nz, y - wy * nz], nz, tx);
    }

    /// `+`, `=`, `-`, `Ctrl+=`, `Ctrl++`, `Ctrl+-`, and the canvas zoom HUD buttons (MAP-034):
    /// about the selected node's centre, so it holds still on screen, and then by the least pan
    /// that keeps it inside the free canvas. A selected node off screen is centred instead. Glides
    /// smoothly (snapping under reduced motion) and chains from any in-flight glide target.
    pub fn map_zoom_step(&mut self, f: f32, tx: &mut Tx) {
        let (_, z) = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
        self.map_zoom_to(z * f, tx);
    }

    /// Glides to an absolute zoom level (clamped to `ZOOM_MIN..=ZOOM_MAX`) keeping the selected
    /// node anchored on screen.
    pub fn map_zoom_to(&mut self, target: f32, tx: &mut Tx) {
        if self.active.is_none() || self.active_locked() {
            return;
        }
        let ([px, py], z) = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
        let nz = target.clamp(ZOOM_MIN, ZOOM_MAX);
        let sel = self.map_selected();
        let Some(p) = self.map_laid().at[sel] else { return };
        let (wx, wy) = (p.x + p.w / 2.0, p.y + p.h / 2.0);
        let (sx, sy) = (px + wx * z, py + wy * z);
        let [x0, y0, x1, y1] = self.map_free();
        let cam = if (x0..x1).contains(&sx) && (y0..y1).contains(&sy) {
            self.kept_in(sel, ([sx - wx * nz, sy - wy * nz], nz))
        } else {
            self.centred_on(sel, nz)
        };
        if let Some(v) = self.map_view_mut() {
            v.user_zoomed = true;
        }
        self.map.drawer_return_pan = None;
        if let Some(e) = &mut self.map.inline {
            e.edit_return_cam = None;
        }
        self.map_glide(cam, tx);
    }

    /// Starts inline editing of the zoom percentage inside `map-zoom-hud`.
    pub fn map_zoom_edit_start(&mut self, tx: &mut Tx) {
        let pct = format!("{}", (self.map_target_zoom() * 100.0).round() as i32);
        let n = pct.len();
        let mut edit = TextEdit::new(pct);
        edit.set_selection(0, n);
        edit.focused = true;
        self.map.zoom_edit = Some(ZoomEdit { edit, held: false });
        tx.focus(self.vk(ZOOM_FIELD), false);
    }

    /// Applies the typed zoom percentage (clamped to `10..=400%`) and returns focus to the map.
    pub fn map_zoom_edit_commit(&mut self, tx: &mut Tx) {
        self.map_zoom_edit_apply(tx);
        self.keys_to_note(tx);
    }

    /// Cancels inline zoom editing without changing zoom and returns focus to the map.
    pub fn map_zoom_edit_cancel(&mut self, tx: &mut Tx) {
        self.map.zoom_edit = None;
        self.keys_to_note(tx);
    }

    fn map_zoom_edit_apply(&mut self, tx: &mut Tx) -> bool {
        let Some(z) = self.map.zoom_edit.take() else { return false };
        let raw = z.edit.text.trim().trim_end_matches('%').trim();
        if let Ok(pct) = raw.parse::<f32>()
            && pct.is_finite()
            && pct > 0.0
        {
            self.map_zoom_to(pct / 100.0, tx);
        }
        true
    }

    fn poll_zoom_edit(&mut self, tx: &mut Tx) -> bool {
        if self.map.zoom_edit.is_none() {
            return false;
        }
        if self.mode != Mode::Map || self.active_locked() {
            self.map.zoom_edit = None;
            return true;
        }
        if self.tx_focused_base(tx) == Some(ZOOM_FIELD) {
            if let Some(z) = &mut self.map.zoom_edit {
                z.held = true;
            }
            return false;
        }
        if self.map.zoom_edit.as_ref().is_some_and(|z| z.held) {
            return self.map_zoom_edit_apply(tx);
        }
        false
    }

    /// What the map draws, `[x0, y0, x1, y1]`: every shown node with its fold circle, its
    /// `+N` pill when folded, and the Properties badge.
    fn map_extent(&self) -> [f32; 4] {
        let t = self.map_tree();
        let l = self.map_laid();
        let font = ui_chip_font(self.settings().size as f32);
        let none = Folds::default();
        let folds = self.map_view().map_or(&none, |v| &v.folds);
        let mut boxes = Vec::new();
        for &i in l.shown.iter().filter(|&&i| !t.nodes[i].children.is_empty()) {
            let Some(p) = l.at[i] else { continue };
            for r in l.rings(&t, i, folds) {
                let [cx, cy] = p.ring(r.side.dir);
                boxes.push([cx - FOLD_DOT_R, cy - FOLD_DOT_R, 2.0 * FOLD_DOT_R, 2.0 * FOLD_DOT_R]);
                if r.folded {
                    boxes.push(p.pill_box(r.side.dir, pill_size(r.side.nodes.len(), font).1));
                }
            }
        }
        if t.props > 0 && self.map_branch_root().is_none() {
            boxes.extend(badge(t.props, &l, font).map(|b| b.1));
        }
        if let Some(br) = self.map_branch_root()
            && let Some(p) = l.at[br]
        {
            boxes.push(p.branch_back_box(BRANCH_BACK_SIDE, BRANCH_BACK_GAP));
        }
        boxes.into_iter().fold(l.bounds, |[x0, y0, x1, y1], [x, y, w, h]| [x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h)])
    }

    /// The part of the canvas that an open overlay drawer, find bar and foot pill leave clear,
    /// `[x0, y0, x1, y1]` (MAP-035).
    fn map_free(&self) -> [f32; 4] {
        let [w, h] = self.map_size();
        if self.active_view != crate::note_view::ViewId::Primary {
            return [0.0, 0.0, w, h];
        }
        let left = if self.drawer() == Some(crate::app::Drawer::Sidebar) && !self.focus && self.view_w.get() < crate::app::SIDEBAR_DOCK_W {
            crate::page::SIDEBAR_W
        } else {
            0.0
        };
        let right = if self.drawer() == Some(crate::app::Drawer::Outline) && !self.focus && self.view_w.get() < crate::app::OUTLINE_DOCK_W {
            crate::page::OUTLINE_W
        } else {
            0.0
        };
        let top = if self.reader.find.open { crate::page::find_slot_h_for_width(w, crate::app::SIDEBAR_DOCK_W) } else { 0.0 };
        let bottom = if self.foot_shows() { self.reader.reveal.band } else { 0.0 };
        [left.min(w / 2.0), top.min(h / 2.0), (w - right).max(w / 2.0), (h - bottom).max(h / 2.0)]
    }

    /// When an overlay sidebar or outline drawer opens over the map at narrow widths, nudge the
    /// selected node clear of the drawer so it stays readable beside it.
    pub(crate) fn map_drawer_opened(&mut self, tx: &mut Tx) {
        if self.mode != Mode::Map || self.active_locked() {
            return;
        }
        let sel = self.map_selected();
        let l = self.map_laid();
        let Some(p) = l.at[sel] else { return };
        let ([px, py], z) = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
        let [fx0, _, fx1, _] = self.map_free();
        let pad = 16.0;
        let dx = if fx0 > 0.0 && px + p.x * z < fx0 + pad {
            fx0 + pad - (px + p.x * z)
        } else if fx1 < self.map_size()[0] && px + p.right() * z > fx1 - pad {
            let room = (fx1 - fx0 - 2.0 * pad).max(0.0);
            if p.w * z <= room {
                fx1 - pad - (px + p.right() * z)
            } else {
                fx0 + pad - (px + p.x * z)
            }
        } else {
            0.0
        };
        if dx != 0.0 {
            if let Some(rel) = self.active.clone() {
                self.map.drawer_return_pan.get_or_insert((rel, [px, py]));
            }
            self.map_glide(([px + dx, py], z), tx);
        }
    }

    /// When an overlay drawer closes, restore the camera pan if we nudged it clear of the drawer.
    /// If the user switched to another note while the drawer was open, restore the old note's
    /// saved pan quietly instead of moving the newly active note.
    pub(crate) fn map_drawer_closed(&mut self, tx: &mut Tx) {
        let Some((rel, pan)) = self.map.drawer_return_pan.take() else { return };
        if self.mode == Mode::Map && !self.active_locked() && self.active.as_deref() == Some(rel.as_str()) {
            let z = self.map.glide.as_ref().map_or_else(|| self.map_camera().1, |g| g.to.1);
            self.map_glide((pan, z), tx);
        } else if let Some(v) = self.map.views.get_mut(&rel) {
            v.pan = pan;
            v.live_pan.set(pan);
        }
    }

    /// The camera that fits everything the map draws (MAP-035).
    fn fit_camera(&self) -> ([f32; 2], f32) {
        self.fitted(2.0)
    }

    /// The whole map centred in the free canvas, zoomed in no further than `most`.
    fn fitted(&self, most: f32) -> ([f32; 2], f32) {
        let [x0, y0, x1, y1] = self.map_extent();
        let [fx0, fy0, fx1, fy1] = self.map_free();
        let (w, h) = (fx1 - fx0, fy1 - fy0);
        let (bw, bh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let z = (w / bw * 0.95).min(h / bh * 0.95).min(most).clamp(ZOOM_MIN, ZOOM_MAX);
        ([fx0 + w / 2.0 - (x0 + bw / 2.0) * z, fy0 + h / 2.0 - (y0 + bh / 2.0) * z], z)
    }

    pub fn map_fit(&mut self, tx: &mut Tx) {
        self.map.drawer_return_pan = None;
        let [x0, y0, x1, y1] = self.map_extent();
        let [fx0, fy0, fx1, fy1] = self.map_free();
        let (w, h) = (fx1 - fx0, fy1 - fy0);
        let (bw, bh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let raw = (w / bw * 0.95).min(h / bh * 0.95);
        let cam = self.fit_camera();
        self.map_glide(cam, tx);
        if raw < ZOOM_MIN && (bw * ZOOM_MIN > w || bh * ZOOM_MIN > h) {
            self.toast("Minimum zoom (10%) \u{2014} press [ to fold branches", tx);
        }
    }

    /// The camera at zoom `z` with node `i`'s centre at the centre of the canvas's free part.
    fn centred_on(&self, i: usize, z: f32) -> ([f32; 2], f32) {
        let l = self.map_laid();
        let [x0, y0, x1, y1] = self.map_free();
        let Some(p) = l.at[i] else { return self.map_camera() };
        ([(x0 + x1) / 2.0 - (p.x + p.w / 2.0) * z, (y0 + y1) / 2.0 - (p.y + p.h / 2.0) * z], z)
    }

    /// `c`: the selected node to the middle at the current zoom (MAP-036).
    pub fn map_center(&mut self, tx: &mut Tx) {
        self.map.drawer_return_pan = None;
        let cam = self.centred_on(self.map_selected(), self.map_camera().1);
        self.map_glide(cam, tx);
    }

    /// `Ctrl+0`: zoom 1.0 on the selected node (MAP-034).
    pub fn map_zoom_reset(&mut self, tx: &mut Tx) {
        if self.active.is_none() || self.active_locked() {
            return;
        }
        if let Some(v) = self.map_view_mut() {
            v.user_zoomed = true;
        }
        self.map.drawer_return_pan = None;
        let cam = self.centred_on(self.map_selected(), 1.0);
        self.map_glide(cam, tx);
    }

    /// Pans by the least that keeps node `i` 40 points inside the canvas's free part (MAP-036).
    fn ensure_visible(&mut self, i: usize, tx: &mut Tx) {
        let cam = self.map_camera();
        let kept = self.kept_in(i, cam);
        if kept.0 != cam.0 {
            self.map_glide(kept, tx);
        }
    }

    /// Camera `cam` panned by the least that keeps node `i` 40 points inside the canvas's free
    /// part, or its top left corner there when it is too big to fit.
    fn kept_in(&self, i: usize, ([px, py], z): ([f32; 2], f32)) -> ([f32; 2], f32) {
        let Some(p) = self.map_laid().at[i] else { return ([px, py], z) };
        let [x0, y0, x1, y1] = self.map_free();
        let least = |lo: f32, hi: f32, a: f32, b: f32| {
            if hi - lo > b - a - 2.0 * MARGIN || lo < a + MARGIN {
                a + MARGIN - lo
            } else if hi > b - MARGIN {
                b - MARGIN - hi
            } else {
                0.0
            }
        };
        let dx = least(px + p.x * z, px + p.right() * z, x0, x1);
        let dy = least(py + p.y * z, py + p.bottom() * z, y0, y1);
        ([px + dx, py + dy], z)
    }

    pub(crate) fn map_select(&mut self, i: usize, tx: &mut Tx) {
        let id = self.map_tree().nodes[i].id;
        if let Some(v) = self.map_view_mut() {
            v.selected = id;
        }
        self.ensure_visible(i, tx);
    }

    /// True when node `i` is eligible for explicit multi-selection (non-root, non-footnote).
    fn map_node_selectable(t: &Tree, i: usize) -> bool {
        i != ROOT && !matches!(t.nodes[i].kind, NodeKind::Footnotes | NodeKind::Footnote { .. })
    }

    /// Clears explicit multi-selection and anchor on the active map. Returns `true` if any nodes
    /// were cleared.
    pub fn map_clear_multi(&mut self) -> bool {
        self.map_view_mut().is_some_and(|v| {
            let had = !v.multi_sel.is_empty();
            v.multi_sel.clear();
            v.multi_anchor = None;
            had
        })
    }

    /// Returns all currently selected top-level non-root node indices in document order for `view`.
    pub fn map_selected_group_of(&self, view: Option<&crate::note_view::NoteViewSpec>, t: &Tree) -> Vec<usize> {
        let Some(v) = self.map_view_of(view) else { return Vec::new() };
        if !v.multi_sel.is_empty() {
            let raw: Vec<usize> = v.multi_sel.iter().filter_map(|&id| t.find(id)).collect();
            return map::top_level_selection(t, &raw);
        }
        if let Some(i) = t.find(v.selected) {
            return map::top_level_selection(t, &[i]);
        }
        Vec::new()
    }

    /// Returns all currently selected top-level non-root node indices in document order.
    /// When `multi_sel` is non-empty, returns ONLY valid top-level nodes from `multi_sel`;
    /// falls back to keyboard focus `v.selected` only when `multi_sel` is empty (decision 0016).
    pub fn map_selected_group(&self, t: &Tree) -> Vec<usize> {
        self.map_selected_group_of(None, t)
    }

    /// `Shift+Arrows` (`map.select-*`): moves keyboard focus while extending selection from the
    /// anchor along sibling ranges (contracting cleanly on reverse steps) or adding both outgoing
    /// and incoming nodes across tree levels (decision 0016).
    pub fn map_select_arrow(&mut self, a: Arrow, tx: &mut Tx) {
        let t = self.map_tree();
        let prev = self.map_selected();
        let prev_id = t.nodes[prev].id;
        let rel = self.map_laid().toward(prev, a);
        let next = match rel {
            Some(Rel::Parent) => t.nodes[prev].parent,
            Some(Rel::Child(d)) => {
                if !t.nodes[prev].children.is_empty() {
                    let l = self.map_laid();
                    t.nodes[prev]
                        .children
                        .iter()
                        .copied()
                        .find(|&c| l.at[c].is_some_and(|p| p.dir == d))
                        .or_else(|| t.nodes[prev].children.iter().copied().find(|&c| l.at[c].is_some()))
                } else {
                    None
                }
            }
            Some(Rel::Prev) => self.map_sibling_target(&t, prev, false),
            Some(Rel::Next) => self.map_sibling_target(&t, prev, true),
            None => None,
        };
        let Some(next) = next else { return };
        let next_id = t.nodes[next].id;
        let prev_ok = Self::map_node_selectable(&t, prev);
        let next_ok = Self::map_node_selectable(&t, next);
        let sibs: Option<Vec<usize>> = if prev_ok && next_ok && matches!(rel, Some(Rel::Prev | Rel::Next)) {
            t.nodes[prev].parent.map(|p| {
                let l = self.map_laid();
                t.nodes[p]
                    .children
                    .iter()
                    .copied()
                    .filter(|&c| l.at[c].is_some() && l.sides.same(prev, c))
                    .collect()
            })
        } else {
            None
        };
        if let Some(v) = self.map_view_mut() {
            if let Some(sibs) = sibs
                && let (Some(pos), Some(next_pos)) = (sibs.iter().position(|&c| c == prev), sibs.iter().position(|&c| c == next))
            {
                let apos = v
                    .multi_anchor
                    .filter(|_| v.multi_sel.contains(&prev_id))
                    .and_then(|a| sibs.iter().position(|&c| t.nodes[c].id == a))
                    .unwrap_or_else(|| {
                        v.multi_anchor = Some(prev_id);
                        pos
                    });
                v.multi_sel.clear();
                let (lo, hi) = (apos.min(next_pos), apos.max(next_pos));
                for &c in &sibs[lo..=hi] {
                    if Self::map_node_selectable(&t, c) {
                        v.multi_sel.insert(t.nodes[c].id);
                    }
                }
            } else {
                if !v.multi_sel.contains(&prev_id) {
                    v.multi_sel.clear();
                    v.multi_anchor = None;
                }
                if prev_ok {
                    v.multi_sel.insert(prev_id);
                    v.multi_anchor.get_or_insert(prev_id);
                }
                if next_ok {
                    v.multi_sel.insert(next_id);
                    v.multi_anchor.get_or_insert(next_id);
                }
            }
            v.selected = next_id;
        }
        self.ensure_visible(next, tx);
    }

    /// `Ctrl+Shift+Space` (`map.toggle-select`): toggles the focused non-root node in/out of
    /// `multi_sel` (decision 0016).
    pub fn map_toggle_select_current(&mut self) {
        let t = self.map_tree();
        let cur = self.map_selected();
        if !Self::map_node_selectable(&t, cur) {
            return;
        }
        let id = t.nodes[cur].id;
        if let Some(v) = self.map_view_mut() {
            if v.multi_sel.remove(&id) {
                if v.multi_sel.is_empty() {
                    v.multi_anchor = None;
                }
            } else {
                v.multi_sel.insert(id);
                v.multi_anchor = Some(id);
            }
        }
    }

    /// `Shift+Click` (`additive = false`: replaces `multi_sel` and moves focus to `i`) or
    /// `Ctrl+Shift+Click` (`additive = true`: adds range without moving focus).
    fn map_range_select_to(&mut self, i: usize, additive: bool) {
        let t = self.map_tree();
        if !Self::map_node_selectable(&t, i) {
            return;
        }
        let id = t.nodes[i].id;
        let Some(v) = self.map_view_mut() else { return };
        let valid = |aid: NodeId| t.find(aid).is_some_and(|n| Self::map_node_selectable(&t, n));
        let anchor = v
            .multi_anchor
            .filter(|&a| valid(a))
            .or_else(|| valid(v.selected).then_some(v.selected))
            .unwrap_or(id);
        v.multi_anchor = Some(anchor);
        if !additive {
            v.multi_sel.clear();
        }
        if let Some(ai) = t.find(anchor)
            && let Some(p) = t.nodes[ai].parent
            && t.nodes[i].parent == Some(p)
        {
            let kids = &t.nodes[p].children;
            if let (Some(a), Some(b)) = (kids.iter().position(|&c| c == ai), kids.iter().position(|&c| c == i)) {
                let (lo, hi) = (a.min(b), a.max(b));
                for &c in &kids[lo..=hi] {
                    if Self::map_node_selectable(&t, c) {
                        v.multi_sel.insert(t.nodes[c].id);
                    }
                }
            } else {
                v.multi_sel.insert(anchor);
                v.multi_sel.insert(id);
            }
        } else {
            v.multi_sel.insert(anchor);
            v.multi_sel.insert(id);
        }
        if !additive {
            v.selected = id;
        }
    }

    fn map_sibling_target(&self, t: &Tree, i: usize, next: bool) -> Option<usize> {
        let l = self.map_laid();
        if i == ROOT {
            return None;
        }
        let p = t.nodes[i].parent?;
        let sibs: Vec<usize> = t.nodes[p]
            .children
            .iter()
            .copied()
            .filter(|&c| l.sides.same(i, c) && l.at[c].is_some())
            .collect();
        let pos = sibs.iter().position(|&c| c == i)?;
        if next {
            sibs.get(pos + 1).copied()
        } else {
            pos.checked_sub(1).and_then(|k| sibs.get(k).copied())
        }
    }

    /// Arrow keys (MAP-056): the arrow along the selected node's branches goes to its
    /// first child, the one against them to its parent, and the two across to its siblings.
    pub fn map_arrow(&mut self, a: Arrow, tx: &mut Tx) {
        self.map_clear_multi();
        match self.map_laid().toward(self.map_selected(), a) {
            Some(Rel::Parent) => self.map_parent(tx),
            Some(Rel::Child(d)) => self.map_child(d, tx),
            Some(Rel::Prev) => self.map_sibling(false, tx),
            Some(Rel::Next) => self.map_sibling(true, tx),
            None => {}
        }
    }

    /// `Alt` with an arrow (MAP-031, decision 0016): moves the selected node (or multi-selected
    /// group) the way that arrow points.
    pub fn map_move_arrow(&mut self, a: Arrow, tx: &mut Tx) {
        let (t, l) = (self.map_tree(), self.map_laid());
        let group = self.map_selected_group(&t);
        let has_multi = self.map_view().is_some_and(|v| !v.multi_sel.is_empty());
        let s = if has_multi {
            let cur = self.map_selected();
            if group.contains(&cur) {
                cur
            } else if let Some(&first) = group.first() {
                first
            } else {
                cur
            }
        } else {
            self.map_selected()
        };
        let step = match l.toward(s, a) {
            Some(Rel::Parent) => map::Step::Out,
            Some(Rel::Child(_)) => map::Step::In,
            Some(Rel::Prev) => map::Step::Up,
            Some(Rel::Next) => map::Step::Down,
            None => return,
        };
        let is_batch = self.map_editable() && !group.is_empty() && (group.len() > 1 || has_multi);
        let lead = if is_batch {
            if group.len() == 1 {
                group[0]
            } else if step == map::Step::Down {
                *group.last().unwrap()
            } else {
                group[0]
            }
        } else {
            s
        };
        if step == map::Step::In && self.map_editable() && map::step(&t, lead, step).is_ok_and(|at| !l.sides.same(lead, at.node())) {
            return self.toast(OTHER_SIDE, tx);
        }
        if is_batch {
            match map::step(&t, lead, step) {
                Ok(at) => match map::move_many_to(self.active_text(), &t, &group, at) {
                    Ok(sp) => self.map_apply(&t, &sp, tx),
                    Err(Some(why)) => self.toast(why, tx),
                    Err(None) => {}
                },
                Err(Some(why)) => self.toast(why, tx),
                Err(None) => {}
            }
            return;
        }
        self.map_step(step, tx);
    }

    fn map_parent(&mut self, tx: &mut Tx) {
        let i = self.map_selected();
        if self.map_branch_root() == Some(i) {
            return;
        }
        if let Some(p) = self.map_tree().nodes[i].parent {
            self.map_select(p, tx);
        }
    }

    /// The selected node's first child growing `d`, unfolding the node first.
    fn map_child(&mut self, d: Dir, tx: &mut Tx) {
        let t = self.map_tree();
        let i = self.map_selected();
        if t.nodes[i].children.is_empty() {
            return;
        }
        let l = self.map_laid();
        if let Some(v) = self.map_view_mut()
            && v.folds.set(&t, &l.sides, i, Some(d), false)
        {
            v.fold_ver += 1;
        }
        let l = self.map_laid();
        let Some(&c) = t.nodes[i].children.iter().find(|&&c| l.at[c].is_some_and(|p| p.dir == d)) else { return };
        self.map_select(c, tx);
        self.map_relayout(None, tx);
    }

    /// The previous or next sibling, else the nearest shown node at the same depth that way
    /// whose branches grow the same way.
    fn map_sibling(&mut self, down: bool, tx: &mut Tx) {
        let t = self.map_tree();
        let l = self.map_laid();
        let i = self.map_selected();
        let side = |n: usize| l.at[n].map(|p| p.dir);
        let like = |&&n: &&usize| t.nodes[n].depth == t.nodes[i].depth && side(n) == side(i);
        let Some(at) = l.shown.iter().position(|&n| n == i) else { return };
        let found = if down { l.shown[at + 1..].iter().find(like) } else { l.shown[..at].iter().rev().find(like) };
        if let Some(&n) = found {
            self.map_select(n, tx);
        }
    }

    pub fn map_root(&mut self, tx: &mut Tx) {
        self.map_clear_multi();
        let target = self.map_branch_root().unwrap_or(ROOT);
        self.map_select(target, tx);
    }

    /// Active Show Branch Only root index in `view`'s map tree, if isolated on a non-root branch.
    pub fn map_branch_root_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<usize> {
        let id = view
            .and_then(|sp| sp.branch_only)
            .or_else(|| self.map_view_of(view).and_then(|v| v.branch_only))?;
        let t = self.map_tree_of(view);
        t.find(id).filter(|&i| i != ROOT)
    }

    /// Active Show Branch Only root index in the current map tree, if isolated on a non-root branch.
    pub fn map_branch_root(&self) -> Option<usize> {
        self.map_branch_root_of(None)
    }

    /// Isolates the map to only branch `i` and its descendants, unfolding `i` and fitting it in view.
    pub fn map_show_branch_only(&mut self, i: usize, tx: &mut Tx) {
        if self.mode != Mode::Map || self.active.is_none() || self.active_locked() {
            return;
        }
        let t = self.map_tree();
        if i == ROOT || i >= t.nodes.len() || matches!(t.nodes[i].kind, NodeKind::Footnotes | NodeKind::Footnote { .. }) {
            return;
        }
        let id = t.nodes[i].id;
        let sides = crate::map_fold::sides(&t);
        let current_cam = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
        if let Some(v) = self.map_view_mut() {
            if v.branch_only.is_none() && v.placed {
                v.branch_only_cam = Some(current_cam);
            }
            v.branch_only = Some(id);
            v.selected = id;
            v.multi_sel.clear();
            v.multi_anchor = None;
            v.folds.set(&t, &sides, i, None, false);
            v.fold_ver += 1;
            v.mount.set(None);
        }
        self.map_relayout(None, tx);
        self.map_fit(tx);
    }

    /// Exits Show Branch Only and restores the full map at the pre-isolation zoom level, keeping
    /// the focused node comfortably in view.
    pub fn map_exit_branch_only(&mut self, tx: &mut Tx) {
        if self.mode != Mode::Map || self.active.is_none() || self.active_locked() {
            return;
        }
        let prev = self.map_view().and_then(|v| v.branch_only);
        let Some(prev_id) = prev else { return };
        let saved_cam = self.map_view_mut().and_then(|v| {
            v.branch_only = None;
            if v.selected == 0 {
                v.selected = prev_id;
            }
            v.fold_ver += 1;
            v.mount.set(None);
            v.branch_only_cam.take()
        });
        self.map_relayout(None, tx);
        if let Some(cam) = saved_cam {
            let sel = self.map_selected();
            let target = self.kept_in(sel, cam);
            self.map_glide(target, tx);
        } else {
            self.map_fit(tx);
        }
    }

    /// Toggles Show Branch Only (`Ctrl+;` / `⌘+;`): isolates the selected non-root branch, or
    /// exits back to the full map when invoked on the isolated branch root (or when on ROOT).
    pub fn map_toggle_branch_only(&mut self, tx: &mut Tx) {
        if self.mode != Mode::Map || self.active.is_none() || self.active_locked() {
            return;
        }
        let sel = self.map_selected();
        let cur = self.map_branch_root();
        if cur.is_some() && (cur == Some(sel) || sel == ROOT) {
            self.map_exit_branch_only(tx);
        } else if sel != ROOT {
            self.map_show_branch_only(sel, tx);
        }
    }

    /// `PageDown` / `PageUp` on the map canvas: smoothly glides the camera vertically by one page.
    pub fn map_page(&mut self, down: bool, tx: &mut Tx) {
        if self.mode != Mode::Map || self.active.is_none() || self.active_locked() {
            return;
        }
        let h = self.map.size.get()[1];
        let step = if h > 0.0 { crate::reader::page_step(self.b(), h) } else { 400.0 };
        let base = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
        let dy = if down { -step } else { step };
        self.map_glide(([base.0[0], base.0[1] + dy], base.1), tx);
        tx.live_only();
    }

    /// Shifts the camera pan so node `anchor` stays at its pre-change screen position `(old_p)`,
    /// runs a shifted relayout glide around it, and when `reveal_clipped` is true (keyboard
    /// expand/collapse-all), reveals the anchor if it sits clipped outside the free viewport (MAP-043).
    fn finish_anchored_fold(&mut self, anchor: usize, old_p: Option<map_layout::Place>, reveal_clipped: bool, tx: &mut Tx) {
        let new_p = self.map_laid().at[anchor];
        let shift = match (old_p, new_p) {
            (Some(a), Some(b)) => {
                let ([ax, ay], [bx, by]) = (a.ring(a.dir), b.ring(b.dir));
                [bx - ax, by - ay]
            }
            _ => [0.0, 0.0],
        };
        if shift[0] != 0.0 || shift[1] != 0.0 {
            let ([px, py], z) = self.map_camera();
            self.set_camera([px - shift[0] * z, py - shift[1] * z], z);
            if let Some(g) = &mut self.map.glide {
                g.from.0[0] -= shift[0] * g.from.1;
                g.from.0[1] -= shift[1] * g.from.1;
                g.to.0[0] -= shift[0] * g.to.1;
                g.to.0[1] -= shift[1] * g.to.1;
            }
        }
        self.map_relayout_shifted(None, shift, tx);
        if reveal_clipped
            && let Some(p) = new_p
        {
            let ([px, py], z) = self.map_camera();
            let [fx0, fy0, fx1, fy1] = self.map_free();
            let clipped = px + p.x * z < fx0 || px + p.right() * z > fx1 || py + p.y * z < fy0 || py + p.bottom() * z > fy1;
            if clipped {
                self.ensure_visible(anchor, tx);
            }
        }
    }

    /// Folds or unfolds node `i` (`all = false`), or folds/unfolds sub-branches recursively
    /// (`all = true`, MAP-041, MAP-058): when `all` is true and either `i` or any foldable
    /// descendant is folded, unfolds `i` and every descendant; otherwise folds all foldable
    /// descendants while keeping `i` open (falling back to folding `i` when it has only leaves).
    pub fn map_toggle(&mut self, i: usize, d: Option<Dir>, all: bool, tx: &mut Tx) {
        let Some(i) = self.map_press_node(i, tx) else { return };
        let t = self.map_tree();
        if t.nodes[i].children.is_empty() {
            return;
        }
        let old_p = self.map_drawn().laid.at[i];
        let l = self.map_laid();
        let Some(v) = self.map_view_mut() else { return };
        let ring = l.rings(&t, i, &v.folds).into_iter().find(|r| Some(r.side.dir) == d);
        let (self_folded, below) = ring.map_or((v.folds.whole(t.nodes[i].id), i + 1..t.nodes[i].end), |r| (r.folded, r.side.nodes));
        if all {
            let sub_branches: Vec<usize> = below.filter(|&j| !t.nodes[j].children.is_empty()).collect();
            let any_sub_folded = sub_branches.iter().any(|&j| v.folds.whole(t.nodes[j].id));
            if self_folded || any_sub_folded {
                v.folds.set(&t, &l.sides, i, d, false);
                for j in sub_branches {
                    v.folds.set(&t, &l.sides, j, None, false);
                }
            } else if !sub_branches.is_empty() {
                for j in sub_branches {
                    v.folds.set(&t, &l.sides, j, None, true);
                }
            } else {
                v.folds.set(&t, &l.sides, i, d, true);
            }
        } else {
            v.folds.set(&t, &l.sides, i, d, !self_folded);
        }
        v.fold_ver += 1;
        self.keep_selection_shown();
        self.finish_anchored_fold(i, old_p, false, tx);
    }

    pub fn map_toggle_selected(&mut self, all: bool, tx: &mut Tx) {
        let has_multi = self.map_view().is_some_and(|v| !v.multi_sel.is_empty());
        if has_multi {
            let t = self.map_tree();
            let group: Vec<usize> = self
                .map_selected_group(&t)
                .into_iter()
                .filter(|&i| !t.nodes[i].children.is_empty())
                .collect();
            if group.is_empty() {
                return;
            }
            if group.len() == 1 {
                self.map_toggle(group[0], None, all, tx);
                return;
            }
            let anchor = group.iter().copied().find(|&g| g == self.map_selected()).unwrap_or(group[0]);
            let old_p = self.map_drawn().laid.at[anchor];
            let l = self.map_laid();
            let Some(v) = self.map_view_mut() else { return };
            if all {
                let mut sub_branches = Vec::new();
                for &i in &group {
                    for (j, node) in t.nodes.iter().enumerate().take(t.nodes[i].end).skip(i + 1) {
                        if !node.children.is_empty() {
                            sub_branches.push(j);
                        }
                    }
                }
                let any_folded = group.iter().any(|&i| v.folds.whole(t.nodes[i].id))
                    || sub_branches.iter().any(|&j| v.folds.whole(t.nodes[j].id));
                if any_folded {
                    for &i in &group {
                        v.folds.set(&t, &l.sides, i, None, false);
                    }
                    for j in sub_branches {
                        v.folds.set(&t, &l.sides, j, None, false);
                    }
                } else if !sub_branches.is_empty() {
                    for j in sub_branches {
                        v.folds.set(&t, &l.sides, j, None, true);
                    }
                } else {
                    for &i in &group {
                        v.folds.set(&t, &l.sides, i, None, true);
                    }
                }
            } else {
                let any_open = group.iter().any(|&i| !v.folds.whole(t.nodes[i].id));
                for &i in &group {
                    v.folds.set(&t, &l.sides, i, None, any_open);
                }
            }
            v.fold_ver += 1;
            self.keep_selection_shown();
            self.finish_anchored_fold(anchor, old_p, false, tx);
            return;
        }
        let i = self.map_selected();
        self.map_toggle(i, None, all, tx);
    }

    /// `[` (`map.fold`) / `]` (`map.unfold`): explicitly folds (`fold = true`) or unfolds
    /// (`fold = false`) the selected branch(es) without toggling back if already in that state.
    pub fn map_set_selected_fold(&mut self, fold: bool, tx: &mut Tx) {
        let has_multi = self.map_view().is_some_and(|v| !v.multi_sel.is_empty());
        if has_multi {
            let t = self.map_tree();
            let group: Vec<usize> = self
                .map_selected_group(&t)
                .into_iter()
                .filter(|&i| !t.nodes[i].children.is_empty())
                .collect();
            if group.is_empty() {
                return;
            }
            let anchor = group.iter().copied().find(|&g| g == self.map_selected()).unwrap_or(group[0]);
            let old_p = self.map_drawn().laid.at[anchor];
            let l = self.map_laid();
            let Some(v) = self.map_view_mut() else { return };
            let any_change = group.iter().any(|&i| {
                if fold {
                    !v.folds.whole(t.nodes[i].id)
                } else {
                    l.rings(&t, i, &v.folds).into_iter().any(|r| r.folded)
                }
            });
            if !any_change {
                return;
            }
            for &i in &group {
                v.folds.set(&t, &l.sides, i, None, fold);
            }
            v.fold_ver += 1;
            self.keep_selection_shown();
            self.finish_anchored_fold(anchor, old_p, false, tx);
            return;
        }
        let i = self.map_selected();
        let Some(i) = self.map_press_node(i, tx) else { return };
        let t = self.map_tree();
        if t.nodes[i].children.is_empty() {
            return;
        }
        let old_p = self.map_drawn().laid.at[i];
        let l = self.map_laid();
        let Some(v) = self.map_view_mut() else { return };
        let already = if fold {
            v.folds.whole(t.nodes[i].id)
        } else {
            l.rings(&t, i, &v.folds).into_iter().all(|r| !r.folded)
        };
        if already {
            return;
        }
        v.folds.set(&t, &l.sides, i, None, fold);
        v.fold_ver += 1;
        self.keep_selection_shown();
        self.finish_anchored_fold(i, old_p, false, tx);
    }

    /// Resolves the single node target for Preview (`Space`) or Edit (`F2`/`e`/`E`), refusing with
    /// a toast when 2+ nodes are explicitly selected.
    fn map_single_action_target(&mut self, action: &str, tx: &mut Tx) -> Option<usize> {
        let t = self.map_tree();
        if let Some(v) = self.map_view()
            && !v.multi_sel.is_empty()
        {
            if v.multi_sel.len() > 1 {
                self.toast(&format!("{action} works on a single item"), tx);
                return None;
            }
            return self.map_selected_group(&t).first().copied();
        }
        Some(self.map_selected())
    }

    /// `Space` (`map.preview`): opens the mini-preview window for the selected node or branch
    /// (or the lightbox for an image/gallery card), matching Board mode's `Space` preview. Single
    /// node only (refused with toast when 2+ nodes are selected).
    pub fn map_preview(&mut self, tx: &mut Tx) {
        if self.mode != crate::app::Mode::Map || self.map.inline.is_some() || self.active_locked() {
            return;
        }
        let Some(i) = self.map_single_action_target("Preview", tx) else { return };
        self.map_preview_node(i, tx);
    }

    /// Opens the mini-preview window (or lightbox) on explicit node `i`.
    pub(crate) fn map_preview_node(&mut self, i: usize, tx: &mut Tx) {
        if self.mode != crate::app::Mode::Map || self.map.inline.is_some() || self.active_locked() {
            return;
        }
        if self.open_lightbox(i, 0, tx) {
            return;
        }
        let t = self.map_tree();
        let Some(n) = t.nodes.get(i) else { return };
        let lines = if !n.span.is_empty() {
            n.span.clone()
        } else if !n.own.is_empty() {
            n.own.clone()
        } else {
            let line_count = self.active_text().split('\n').count().max(1);
            0..line_count
        };
        self.open_card_sheet(n.id, lines, false, tx);
    }

    /// `}`: every fold opens (MAP-058).
    pub fn map_expand_all(&mut self, tx: &mut Tx) {
        let anchor = self.map_selected();
        let old_p = self.map_drawn().laid.at[anchor];
        if let Some(v) = self.map_view_mut()
            && !v.folds.is_empty()
        {
            v.folds.clear();
            v.fold_ver += 1;
        }
        self.finish_anchored_fold(anchor, old_p, true, tx);
    }

    /// `{`: folds every branch at depth 2 and below, or from depth 1 when those are folded
    /// already (MAP-058; depths are 1-based, the root at 1).
    pub fn map_collapse_to_level(&mut self, tx: &mut Tx) {
        let t = self.map_tree();
        let old_drawn = self.map_drawn();
        let l = self.map_laid();
        let nodes = &t.nodes;
        let branches = |from: usize| (0..nodes.len()).filter(move |&i| nodes[i].depth + 1 >= from && !nodes[i].children.is_empty());
        let Some(v) = self.map_view_mut() else { return };
        let from = if branches(2).all(|i| v.folds.whole(t.nodes[i].id)) { 1 } else { 2 };
        for i in branches(from) {
            v.folds.set(&t, &l.sides, i, None, true);
        }
        v.fold_ver += 1;
        self.keep_selection_shown();
        let anchor = self.map_selected();
        let old_p = old_drawn.laid.at[anchor];
        self.finish_anchored_fold(anchor, old_p, true, tx);
    }

    /// A fold that hides the selected node selects the fold instead (MAP-055).
    fn keep_selection_shown(&mut self) {
        let t = self.map_tree();
        let i = self.map_selected();
        let l = self.map_laid();
        let Some(v) = self.map_view_mut() else { return };
        let mut a = i;
        let mut shown = i;
        while let Some(p) = t.nodes[a].parent {
            if v.folds.hides(&t, &l.sides, a) {
                shown = p;
            }
            a = p;
        }
        v.selected = t.nodes[shown].id;
    }

    /// A node clicked on the canvas: an open field commits, then the node is selected, where
    /// it is. `Ctrl+Click` toggles non-root nodes in `multi_sel` without moving keyboard focus;
    /// `Shift+Click` replaces `multi_sel` with the range and moves focus; `Ctrl+Shift+Click` adds
    /// the range without moving focus (decision 0016). A double click edits it (MAP-016).
    pub fn map_click(&mut self, i: usize, double: bool, tx: &mut Tx) {
        if std::mem::take(&mut self.map.dropped) || self.map_editing() == Some(i) {
            return;
        }
        let Some(i) = self.map_press_node(i, tx) else { return };
        let t = self.map_tree();
        let id = t.nodes[i].id;
        let m = tx.mods();
        let ctrl = m.cmd || m.ctrl;
        if (ctrl || m.shift) && double {
            return;
        }
        if ctrl && m.shift {
            self.map_range_select_to(i, true);
            self.keys_to_note(tx);
            return;
        }
        if ctrl {
            if Self::map_node_selectable(&t, i)
                && let Some(v) = self.map_view_mut()
            {
                if v.multi_sel.remove(&id) {
                    if v.multi_sel.is_empty() {
                        v.multi_anchor = None;
                    }
                } else {
                    v.multi_sel.insert(id);
                    v.multi_anchor = Some(id);
                }
            }
            self.keys_to_note(tx);
            return;
        }
        if m.shift {
            self.map_range_select_to(i, false);
            self.keys_to_note(tx);
            return;
        }
        self.map_clear_multi();
        if let Some(v) = self.map_view_mut() {
            v.selected = id;
        }
        if double {
            self.map_edit(tx);
        } else {
            self.keys_to_note(tx);
        }
    }


    // ---------- The camera and the mode ----------

    /// The canvas laid out: its size, origin compensation when a docked panel or Zen bar shifts
    /// its left/top edge on an already-placed map (nudging the selected node clear only if a
    /// newly docked sidebar/outline now covers it), and the camera's first place once known.
    pub fn map_laid_out(&mut self, [x, y, w, h]: [f32; 4], tx: &mut Tx) {
        if self.active_view != crate::note_view::ViewId::Primary {
            let cz = self.active_view_zoom.max(0.05);
            let local = [(w / cz).max(1.0), (h / cz).max(1.0)];
            let old_size = self.map.size.get();
            self.map.origin.set([x, y]);
            self.map.size.set(local);
            let placed = old_size[0] > 0.0 && self.map_view().is_some_and(|v| v.placed);
            let resized = placed && ((old_size[0] - local[0]).abs() > 2.0 || (old_size[1] - local[1]).abs() > 2.0);
            if resized {
                let stepped = self.canvas.stepped_in.as_deref()
                    == match &self.active_view {
                        crate::note_view::ViewId::Card(id) => Some(id.as_str()),
                        _ => None,
                    };
                let user_zoomed = self.map_view().is_some_and(|v| v.user_zoomed);
                if !stepped && !user_zoomed && self.canvas_find_query().is_none() {
                    let cam = if self.map_tree().nodes.len() == 1 {
                        self.opening_camera(self.map_selected())
                    } else {
                        self.fitted(1.0)
                    };
                    self.set_camera(cam.0, cam.1);
                }
            }
            self.place_due();
            return;
        }
        let old_origin = self.map.origin.get();
        let old_size = self.map.size.get();
        let (old_pan, old_z) = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
        let size = [w, h];
        self.map.origin.set([x, y]);
        self.map.size.set(size);
        let placed = old_size[0] > 0.0 && self.map_view().is_some_and(|v| v.placed);
        if placed && (old_origin[0] != x || old_origin[1] != y) {
            let dx = old_origin[0] - x;
            let dy = old_origin[1] - y;
            if let Some(v) = self.map_view_mut() {
                let pan = [v.pan[0] + dx, v.pan[1] + dy];
                let z = v.zoom;
                self.set_camera(pan, z);
                if let Some(g) = &mut self.map.glide {
                    g.from.0[0] += dx;
                    g.from.0[1] += dy;
                    g.to.0[0] += dx;
                    g.to.0[1] += dy;
                }
            }
        }
        let left_shrunk = placed && x > old_origin[0];
        let right_shrunk = placed && (x + w) < (old_origin[0] + old_size[0]);
        if (left_shrunk || right_shrunk) && self.mode == Mode::Map && !self.active_locked() {
            let sel = self.map_selected();
            if let Some(p) = self.map_laid().at[sel] {
                let was_visible = old_pan[0] + p.right() * old_z >= 0.0
                    && old_pan[0] + p.x * old_z <= old_size[0]
                    && old_pan[1] + p.bottom() * old_z >= 0.0
                    && old_pan[1] + p.y * old_z <= old_size[1];
                if was_visible {
                    let ([px, py], z) = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
                    let pad = 16.0;
                    let nudge = if left_shrunk && px + p.x * z < 0.0 {
                        pad - (px + p.x * z)
                    } else if right_shrunk && px + p.right() * z > w {
                        if p.w * z <= (w - 2.0 * pad).max(0.0) {
                            (w - pad) - (px + p.right() * z)
                        } else {
                            pad - (px + p.x * z)
                        }
                    } else {
                        0.0
                    };
                    if nudge != 0.0 {
                        self.map_glide(([px + nudge, py], z), tx);
                    }
                }
            }
        }
        self.place_due();
    }

    /// A tab shown on the map for the first time gets its first camera once the canvas has a
    /// size. The canvas reports its size only when it changes, so a note opened while the map
    /// shows is placed from `poll_map`.
    pub(crate) fn place_due(&mut self) -> bool {
        if self.active_view != crate::note_view::ViewId::Primary
            && self.map.size.get()[0] <= 0.0
            && self.view_w.get() > 0.0
            && self.view_h.get() > 0.0
        {
            self.map.size.set([self.view_w.get(), self.view_h.get()]);
        }
        let due = self.mode == Mode::Map && self.map.size.get()[0] > 0.0 && !self.active_locked() && self.map_view_mut().is_some_and(|v| !v.placed);
        if due {
            self.place_camera();
        }
        due
    }

    /// A tab's first camera: the whole map when it fits at 0.7 or more, or does once its blocks
    /// and subtask lists fold, else 1.0 with the selected node at the edge its branches grow
    /// away from when it has children, or centred for a lone root or leaf target (MAP-065,
    /// MAP-071).
    fn place_camera(&mut self) {
        // An empty note's lone root opens at 100%, centred, not fitted up to 200% (MAP-071).
        let t = self.map_tree();
        let sel = self.map_selected();
        let alone = t.nodes.len() == 1;
        if self.active_view != crate::note_view::ViewId::Primary {
            let cam = if alone { self.opening_camera(sel) } else { self.fitted(1.0) };
            self.set_camera(cam.0, cam.1);
            if let Some(v) = self.map_view_mut() {
                v.placed = true;
            }
            return;
        }
        let mut fit = self.fit_camera();
        if fit.1 < FIT_FLOOR && !alone {
            fit = self.fold_to_fit(&t, sel).unwrap_or(fit);
        }
        let cam = if fit.1 >= FIT_FLOOR && !alone { fit } else { self.opening_camera(sel) };
        self.set_camera(cam.0, cam.1);
        if let Some(v) = self.map_view_mut() {
            v.placed = true;
        }
    }

    /// The camera at 1.0 for a map that does not fit at `FIT_FLOOR`: node `sel` near the edge its
    /// branches grow away from, so they fill the view, or centred when it is a leaf or a lone
    /// root (MAP-065, MAP-071).
    fn opening_camera(&self, sel: usize) -> ([f32; 2], f32) {
        if self.map_tree().nodes[sel].children.is_empty() {
            return self.centred_on(sel, 1.0);
        }
        self.map_laid().opening_pan(sel, self.map_free(), 1.0).map_or_else(|| self.map_camera(), |pan| (pan, 1.0))
    }

    /// The fitted camera once the map's blocks and subtask lists fold (`Tree::detail_folds`),
    /// when that clears 0.7 (MAP-065). Otherwise None, with the folds left as they were. Only
    /// while the tab's folds are still the note's own, and never on a node above `sel`. The
    /// folds are the tab's like any other: the note is not written, and `]` opens them.
    fn fold_to_fit(&mut self, t: &Tree, sel: usize) -> Option<([f32; 2], f32)> {
        let sides = crate::map_fold::sides(t);
        let v = self.map_view_mut().filter(|v| v.fold_ver == 0)?;
        let shut = |i: usize| std::iter::successors(Some(i), |&a| t.nodes[a].parent).any(|a| v.folds.whole(t.nodes[a].id));
        let above_sel = |i: usize| i < sel && sel < t.nodes[i].end;
        let fold: Vec<usize> = t.detail_folds().into_iter().filter(|&i| !shut(i) && !above_sel(i)).collect();
        if fold.is_empty() {
            return None;
        }
        let set = |s: &mut Self, shut: bool| {
            if let Some(v) = s.map_view_mut() {
                for &i in &fold {
                    v.folds.set(t, &sides, i, None, shut);
                }
                v.fold_ver += 1;
            }
        };
        set(self, true);
        let fit = self.fit_camera();
        if fit.1 >= FIT_FLOOR {
            return Some(fit);
        }
        set(self, false);
        None
    }

    /// The camera finds the selected node and centres it (MAP-065). The node is the one holding
    /// the place the linear mode was at, `span`'s lines, unless the last selected node starts
    /// inside them: then the map comes back to it, as after a round trip.
    fn map_land(&mut self, span: std::ops::Range<usize>, tx: &mut Tx) {
        let t = self.map_tree();
        let last = self.map_selected();
        let own = &t.nodes[last].own;
        let i = if !own.is_empty() && span.contains(&own.start) { last } else { t.at_line(span.start) };
        let Some(placed) = self.map_open_to(i) else { return };
        self.map.glide = None;
        if !placed {
            if self.map.size.get()[0] > 0.0 {
                self.place_camera();
            }
        } else {
            self.map_relayout(None, tx);
            let (pan, zoom) = self.centred_on(i, self.map_camera().1);
            self.set_camera(pan, zoom);
        }
    }

    /// The source lines the linear mode being left is at: the caret's line, or the preview's
    /// top block.
    fn place_span_now(&self) -> std::ops::Range<usize> {
        match self.mode {
            Mode::Preview => self.doc().blocks.get(self.top()).map_or(0..1, |b| b.lines.clone()),
            _ => {
                let line = self.current_source_line();
                line..line + 1
            }
        }
    }

    /// Shows the map, keeping the place (MAP-065).
    pub fn enter_map(&mut self, tx: &mut Tx) {
        if self.mode == Mode::Map {
            return;
        }
        tx.clear_text_selection();
        let span = self.place_span_now();
        self.map.back = self.linear_back_mode();
        self.mode_source = crate::motion::InputSource::from_tx(tx);
        self.mode = Mode::Map;
        self.close_find(tx);
        self.keys_to_note(tx);
        if self.active_locked() {
            return;
        }
        self.map_land(span, tx);
    }

    /// Leaves the map for `to`, keeping the place (MAP-065).
    pub fn leave_map(&mut self, to: Mode, tx: &mut Tx) {
        if self.mode != Mode::Map || to == Mode::Map {
            return;
        }
        let line = if self.active_locked() { 0 } else { self.current_source_line() };
        self.mode_source = crate::motion::InputSource::from_tx(tx);
        self.mode = to;
        self.map.glide = None;
        if to == Mode::Source {
            self.source_jump(line, tx);
        } else if to == Mode::Edit {
            self.wysiwym_enter_at(line, None, tx);
        } else {
            self.land_preview_at_line(line, tx);
        }
    }

    /// Esc on the map, after the layers (MAP-061, decision 0016): cancels marquee/drag, clears
    /// multi-selection, dismisses the notice, closes find, and runs `App::escape` (zen mode),
    /// staying in Map mode.
    pub fn map_escape(&mut self, tx: &mut Tx) -> bool {
        if self.map.marquee.take().is_some() {
            return true;
        }
        if self.map.node_drag.take().is_some() {
            return true;
        }
        if self.map_clear_multi() {
            return true;
        }
        if self.active_view == crate::note_view::ViewId::Primary && self.dismiss_notice() {
            return true;
        }
        if self.reader.find.open {
            self.close_find(tx);
            return true;
        }
        self.escape(tx)
    }

    /// A tab closed: its map goes with it (MAP-044).
    pub fn drop_map(&mut self, path: &str) {
        self.map.views.remove(path);
    }
}

/// What a change to the note does to the camera: bring the node at the change into view, do so
/// only where it is clipped, or leave the camera to the caller.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reveal {
    Always,
    IfClipped,
    Keep,
}

/// Zoom in powers of two, so the fold circles' 24-point screen target is sized per bucket
/// (MAP-041) and a zoom inside one bucket mounts the same elements.
pub fn hit_bucket(zoom: f32) -> i32 {
    zoom.log2().floor().clamp(-4.0, 2.0) as i32
}

// ---------- Edits: gestures that change the note (MAP-013 to MAP-025, MAP-053, MAP-059) ----------

/// The bytes `old` and `new` share at the start and at the end, on char boundaries.
fn shared(old: &str, new: &str) -> (usize, usize) {
    let mut pre = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(pre) || !new.is_char_boundary(pre) {
        pre -= 1;
    }
    let room = old.len().min(new.len()) - pre;
    let mut post = old.bytes().rev().zip(new.bytes().rev()).take(room).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - post) || !new.is_char_boundary(new.len() - post) {
        post -= 1;
    }
    (pre, post)
}

const OTHER_SIDE: &str = "Nothing above on this side to go under";

impl App {
    /// The map's gestures change only an open, unlocked note (MAP-015).
    pub fn map_editable(&self) -> bool {
        self.mode == Mode::Map && self.active.is_some() && !self.active_locked()
    }

    /// Splice `s` of the note shown, whose map was `old`, goes in as one undo step (MAP-013);
    /// the folds follow their nodes and the node at the splice's focus line is selected.
    pub(crate) fn map_apply(&mut self, old: &Tree, s: &map::Splice, tx: &mut Tx) {
        self.map_apply_inner(old, s, Reveal::Always, tx);
    }

    /// Applies splice `s` to the active note and updates the tab's map folds/selection to follow
    /// the new tree. Shared by Map mode (`map_apply_inner`) and Board mode (`board_apply`) so
    /// `map_app` carries zero upward knowledge of Board.
    pub(crate) fn map_apply_splice(&mut self, old: &Tree, s: &map::Splice) -> Option<(String, Rc<Tree>, usize)> {
        let rel = self.active.clone()?;
        let base = self.active_text().to_string();
        self.splice_into(&rel, &base, s);
        let t = self.map_follow(old, s);
        let focus = s.focus.map_or(ROOT, |l| t.at_line(l));
        Some((rel, t, focus))
    }

    fn map_apply_inner(&mut self, old: &Tree, s: &map::Splice, reveal: Reveal, tx: &mut Tx) {
        let Some((_, t, focus)) = self.map_apply_splice(old, s) else { return };
        let show = match reveal {
            Reveal::Keep => {
                self.map_open_to(self.map_selected());
                false
            }
            Reveal::Always => self.map_open_to(focus).is_some(),
            Reveal::IfClipped => self.map_open_to(focus).is_some() && self.map_clipped(&t, focus),
        };
        if show {
            self.ensure_visible(focus, tx);
        }
        self.map_relayout(Some((old, s)), tx);
    }

    /// Node `i` is not whole in the canvas's free part: its task box and first line where it
    /// has a box, else all of it.
    fn map_clipped(&self, t: &Tree, i: usize) -> bool {
        let l = self.map_laid();
        let Some(p) = l.at[i] else { return false };
        let ([px, py], z) = self.map_camera();
        let [fx0, fy0, fx1, fy1] = self.map_free();
        let b = self.settings().size as f32;
        let room = task_room(&t.nodes[i], b);
        let (x_lo, x_hi, y_lo, y_hi) = if room > 0.0 {
            let lh = page::line(b, 1.45);
            let [x_lo, x_hi] = p.task_span(l.metrics.pad_x, room);
            let (top, h) = p.content(l.metrics.pad_b);
            (x_lo, x_hi, p.y + top, p.y + top + lh.min(h))
        } else {
            (p.x, p.right(), p.y, p.bottom())
        };
        px + x_lo * z < fx0 || px + x_hi * z > fx1 || py + y_lo * z < fy0 || py + y_hi * z > fy1
    }

    /// The layout picker's pick (MAP-089): the note says `layout`, as one undo step. The
    /// selection stays, the nodes glide to their new places and the camera glides: a map that was
    /// all in view stays so when that needs no zoom under `FIT_FLOOR` (or under the zoom it had),
    /// and else shows at 1.0 as a first camera places it; a map that was not all in view keeps
    /// its zoom with the selected node centred. Picking the layout the note has writes nothing.
    pub fn map_set_layout(&mut self, layout: map::Layout, tx: &mut Tx) {
        self.map_commit(tx);
        self.close_layers(tx);
        self.keys_to_note(tx);
        if !self.map_editable() {
            return;
        }
        let old = self.map_tree();
        let s = match map::layout_splice(self.active_text(), layout) {
            Ok(s) => s,
            Err(why) => return why.into_iter().for_each(|w| self.toast(w, tx)),
        };
        let whole = self.map_all_in_view();
        self.map_apply_inner(&old, &s, Reveal::Keep, tx);
        let z = self.map_camera().1;
        let sel = self.map_selected();
        let cam = match whole.then(|| self.fitted(z)) {
            Some(fit) if fit.1 >= FIT_FLOOR.min(z) => fit,
            Some(_) => self.opening_camera(sel),
            None => self.centred_on(sel, z),
        };
        self.map_glide(cam, tx);
    }

    /// Whether the free canvas shows every node, give or take a point.
    fn map_all_in_view(&self) -> bool {
        let ([px, py], z) = self.map_camera();
        let [x0, y0, x1, y1] = self.map_extent();
        let [fx0, fy0, fx1, fy1] = self.map_free();
        px + x0 * z >= fx0 - 1.0 && py + y0 * z >= fy0 - 1.0 && px + x1 * z <= fx1 + 1.0 && py + y1 * z <= fy1 + 1.0
    }

    /// A right-click on node `i`, or the Menu key or Shift+F10 on the selected node with `at`
    /// None (MAP-062): the node's menu, under it when opened from the keyboard.
    pub fn map_node_menu(&mut self, i: usize, at: Option<(f32, f32)>, tx: &mut Tx) {
        let Some(i) = self.map_press_node(i, tx) else { return };
        let id = self.map_tree().nodes[i].id;
        if !self.map_view().is_some_and(|v| v.multi_sel.contains(&id)) {
            self.map_clear_multi();
            self.map_select(i, tx);
        }
        let Some(p) = self.map_laid().at[i] else { return };
        let ([px, py], z) = self.map_camera();
        let [ox, oy] = self.map.origin.get();
        let [mx, my] = p.menu_at();
        let under = self.view_layout_point_to_window((ox + px + mx * z, oy + py + my * z));
        self.open_menu(crate::layer::MenuOf::Node(id), at.unwrap_or(under), tx);
    }

    /// `M` (`map.move-to-heading`): opens a quick-move heading picker popup (`1`..`9`) anchored
    /// under the selected Map node(s), reusing the shared Board/Map column-picker grammar.
    pub fn map_move_menu(&mut self, tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let t = self.map_tree();
        let group = self.map_selected_group(&t);
        if group.is_empty() {
            self.toast("Select a node to move under a heading", tx);
            return;
        }
        let anchor = group.iter().copied().find(|&g| g == self.map_selected()).unwrap_or(group[0]);
        let Some(p) = self.map_laid().at[anchor] else { return };
        let ([px, py], z) = self.map_camera();
        let [ox, oy] = self.map.origin.get();
        let [mx, my] = p.menu_at();
        let under = self.view_layout_point_to_window((ox + px + mx * z, oy + py + my * z));
        self.map_open_move_menu(t.nodes[anchor].id, under, tx);
    }

    /// Opens the Move to heading picker (`MenuOf::MapMove`) for node `id`, or every selected node
    /// when it is one of them, at `at`; a toast instead when no other heading takes them.
    pub(crate) fn map_open_move_menu(&mut self, id: NodeId, at: (f32, f32), tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let t = self.map_tree();
        let group = if self.map_view().is_some_and(|v| v.multi_sel.contains(&id)) {
            self.map_selected_group(&t)
        } else {
            t.find(id).into_iter().collect()
        };
        let has_dest = (0..t.nodes.len()).any(|h| {
            matches!(t.nodes[h].kind, NodeKind::Heading { .. })
                && !group.iter().any(|&g| h >= g && h < t.nodes[g].end)
                && group.iter().any(|&g| t.nodes[g].parent != Some(h))
                && group.iter().all(|&g| map::zone(&t, g, map::Add::Child(h)).is_ok())
        });
        if !has_dest {
            self.toast("No other heading to move under", tx);
            return;
        }
        self.open_menu(crate::layer::MenuOf::MapMove(id), at, tx);
    }

    /// Moves Map node `id` (or the entire multi-selected group when `id` is part of it) to become
    /// a child of heading `target_heading`, through `App::map_apply`.
    pub fn map_move_node_to_heading(&mut self, id: NodeId, target_heading: NodeId, tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let t = self.map_tree();
        let Some(target) = t.find(target_heading) else { return };
        let in_multi = self.map_view().is_some_and(|v| !v.multi_sel.is_empty() && v.multi_sel.contains(&id));
        if in_multi {
            let group = self.map_selected_group(&t);
            if !group.is_empty() {
                match map::move_many_to(self.active_text(), &t, &group, map::Add::Child(target)) {
                    Ok(s) => {
                        self.map_apply(&t, &s, tx);
                        self.map_center(tx);
                    }
                    Err(Some(why)) => self.toast(why, tx),
                    Err(None) => {}
                }
                return;
            }
        }
        let Some(cur) = t.find(id) else { return };
        match map::move_to(self.active_text(), &t, cur, map::Add::Child(target)) {
            Ok(s) => {
                self.map_apply(&t, &s, tx);
                self.map_center(tx);
            }
            Err(Some(why)) => self.toast(why, tx),
            Err(None) => {}
        }
    }

    /// A node menu's item picked: the node it was opened on is selected again, if it is still
    /// there, for the item to act on.
    pub fn map_pick(&mut self, id: NodeId, tx: &mut Tx) -> Option<usize> {
        let i = self.map_tree().find(id)?;
        self.map_select(i, tx);
        Some(i)
    }

    /// The Edit Sheet's save in Map mode: `lines` of the note shown become `with`, and the map
    /// keeps its place on the node the sheet began at (MAP-020).
    pub fn map_replace(&mut self, lines: std::ops::Range<usize>, with: &str, tx: &mut Tx) {
        let old = self.map_tree();
        let s = map::Splice { focus: Some(lines.start), lines, with: with.split('\n').map(str::to_string).collect(), moved: None };
        self.map_apply(&old, &s, tx);
    }

    /// After change `s` to the note shown, whose map was `old`: the folds and the selection
    /// follow their nodes into the new tree (MAP-010).
    fn map_follow(&mut self, old: &Tree, s: &map::Splice) -> Rc<Tree> {
        let t = self.map_tree();
        if let Some(v) = self.map_view_mut() {
            v.follow(old, &t, s);
        }
        self.sheet_follow(old, &t, s);
        t
    }

    /// Reconciles one `MapState`'s folds, selection, and inline-edit anchor across an external
    /// reload (`was` -> `now` via `s`). Shared by Primary and every mounted `ViewSlot` (`F1`).
    pub(crate) fn reconcile_map_state_reload(
        map: &mut MapState,
        rel: &str,
        was: &Tree,
        now: &Tree,
        s: &map::Splice,
    ) {
        let Some(v) = map.views.get_mut(rel) else { return };
        let picked = v.selected;
        // A selected node the change removed gives way to the nearest node at or above where
        // it stood, rather than to the section around it.
        let gone = map::follow(was, now, s, picked)
            .is_none()
            .then(|| was.find(picked).map(|i| &was.nodes[i].own))
            .flatten();
        v.follow(was, now, s);
        if let Some(own) = gone {
            let line = s.lines.start + own.start.saturating_sub(s.lines.start).min(s.with.len());
            let above = now
                .nodes
                .iter()
                .filter(|n| !n.own.is_empty() && n.own.start <= line)
                .max_by_key(|n| n.own.start);
            v.selected = above.map_or(now.root().id, |n| n.id);
        }
        if let Some(e) = map.inline.as_mut().filter(|e| e.rel == rel && matches!(e.what, Editing::New(_))) {
            e.anchor = map::follow(was, now, s, e.anchor).unwrap_or(v.selected);
            v.selected = picked;
        }
    }

    /// Note `rel` changed outside the app from `old` (MAP-068): its map's folds and selection
    /// follow their nodes into the new text, and its camera stays. Returns the new `Tree` when
    /// the note had a live map view so downstream views can reconcile too.
    pub(crate) fn map_reloaded(&mut self, rel: &str, old: &str) -> Option<Tree> {
        let new = self.note_text(rel).map(str::to_string)?;
        if !self.map.views.contains_key(rel) {
            return None;
        }
        let tree = |text: &str| map::build(&crate::blocks::build(text), text, rel);
        let (was, now, s) = (tree(old), tree(&new), map::diff(old, &new));
        Self::reconcile_map_state_reload(&mut self.map, rel, &was, &now, &s);
        Some(now)
    }

    /// Node `i` is selected, the folds above it open, and the camera keeps it in view.
    fn map_reveal(&mut self, i: usize, tx: &mut Tx) {
        if self.map_open_to(i).is_some() {
            self.ensure_visible(i, tx);
        }
    }

    /// Node `i` is selected and the folds above it open. Whether the tab's camera has been
    /// placed, or None with no note shown.
    pub(crate) fn map_open_to(&mut self, i: usize) -> Option<bool> {
        let t = self.map_tree();
        let v = self.map_view_mut()?;
        if let Some(br_id) = v.branch_only
            && let Some(br) = t.find(br_id)
            && !(br <= i && i < t.nodes[br].end)
        {
            v.branch_only = None;
            v.branch_only_cam = None;
            v.fold_ver += 1;
            v.mount.set(None);
        }
        v.selected = t.nodes[i].id;
        if v.folds.open_to(&t, i) {
            v.fold_ver += 1;
        }
        Some(v.placed)
    }

    /// A link's target on the map (MAP-054): the node holding source line `line` selected,
    /// its folds open and centred. A tab shown for the first time opens on it at 100%.
    pub fn map_go_line(&mut self, line: usize, tx: &mut Tx) {
        let i = self.map_tree().at_line(line);
        self.map_go_node(i, tx);
    }

    /// Node `i` selected, its folds open and centred, as `map_go_line`.
    pub(crate) fn map_go_node(&mut self, i: usize, tx: &mut Tx) {
        self.map.drawer_return_pan = None;
        let Some(placed) = self.map_open_to(i) else { return };
        if placed {
            self.map_relayout(None, tx);
            let cam = self.centred_on(i, self.map_camera().1);
            self.map_glide(cam, tx);
        } else {
            let (pan, zoom) = self.centred_on(i, 1.0);
            self.set_camera(pan, zoom);
            if let Some(v) = self.map_view_mut() {
                v.placed = true;
            }
        }
    }

    /// `Delete` and `Backspace` (MAP-025, decision 0016).
    pub fn map_delete(&mut self, tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let t = self.map_tree();
        let has_multi = self.map_view().is_some_and(|v| !v.multi_sel.is_empty());
        let group = self.map_selected_group(&t);
        if group.len() > 1 {
            let n = group.len();
            match map::delete_many(self.active_text(), &t, &group) {
                Ok(s) => {
                    self.map_clear_multi();
                    self.map_apply(&t, &s, tx);
                    let undo = self.keymap.label("map.undo");
                    self.toast(&format!("Deleted {n} nodes · {undo} to undo"), tx);
                }
                Err(Some(why)) => self.toast(why, tx),
                Err(None) => {}
            }
            return;
        }
        let i = if has_multi {
            let Some(&first) = group.first() else { return };
            first
        } else {
            self.map_selected()
        };
        match map::delete(self.active_text(), &t, i) {
            Ok((s, n)) => {
                self.map_clear_multi();
                self.map_apply(&t, &s, tx);
                if n > 1 || t.nodes[i].card() {
                    let nodes = if n == 1 { "1 node".to_string() } else { format!("{n} nodes") };
                    let undo = self.keymap.label("map.undo");
                    self.toast(&format!("Deleted {nodes} · {undo} to undo"), tx);
                }
            }
            Err(Some(why)) => self.toast(why, tx),
            Err(None) => {}
        }
    }

    /// `x`, or a click on a task's box (MAP-053, decision 0016): toggles all selected tasks in one
    /// undo step when explicit selection is active, else toggles node `i`.
    pub fn map_toggle_task(&mut self, i: usize, tx: &mut Tx) {
        let has_multi = self.map_view().is_some_and(|v| !v.multi_sel.is_empty());
        if has_multi {
            let t = self.map_tree();
            let group = self.map_selected_group(&t);
            if !group.is_empty()
                && self.map_editable()
                && let Some(sp) = map::toggle_tasks_many(self.active_text(), &t, &group)
            {
                self.map_apply(&t, &sp, tx);
            }
            return;
        }
        self.map_toggle_task_inner(i, false, tx);
    }

    /// Toggles task state on node `id` from a Map preview mini-window and refreshes the open sheet.
    pub fn map_toggle_task_id(&mut self, id: NodeId, tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let t = self.map_tree();
        let Some(i) = t.find(id) else { return };
        if let Some(s) = map::toggle_task(self.active_text(), &t, i) {
            self.map_apply_inner(&t, &s, Reveal::IfClipped, tx);
        }
    }

    fn map_toggle_task_inner(&mut self, i: usize, from_pointer: bool, tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let t = self.map_tree();
        if let Some(s) = map::toggle_task(self.active_text(), &t, i) {
            self.map_apply_inner(&t, &s, if from_pointer { Reveal::IfClipped } else { Reveal::Always }, tx);
        }
    }

    /// Node `s` moves to `at`, by a drop or a key (MAP-026 to MAP-031).
    pub fn map_move_node(&mut self, s: usize, at: map::Add, tx: &mut Tx) {
        if self.map_editable() {
            let t = self.map_tree();
            let r = map::move_to(self.active_text(), &t, s, at);
            self.map_try(&t, r, tx);
        }
    }

    /// Alt+arrows, Shift+Tab (MAP-031).
    pub fn map_step(&mut self, dir: map::Step, tx: &mut Tx) {
        if self.map_editable() {
            let t = self.map_tree();
            let s = self.map_selected();
            match map::step(&t, s, dir) {
                Ok(at) => self.map_move_node(s, at, tx),
                Err(why) => self.map_try(&t, Err(why), tx),
            }
        }
    }

    /// Ctrl+Alt+1 to 6 (MAP-031): changes a heading's level, or converts a text node to that heading.
    pub fn map_level(&mut self, to: usize, tx: &mut Tx) {
        self.map_convert(map::NewKind::Heading(to), tx);
    }

    /// Converts the selected existing Map node to `kind` (Paragraph, Heading, Task, Bullet, Number).
    pub fn map_convert(&mut self, kind: map::NewKind, tx: &mut Tx) {
        if self.map_editable() {
            let t = self.map_tree();
            let r = map::convert_kind(self.active_text(), &t, self.map_selected(), kind);
            self.map_try(&t, r, tx);
        }
    }

    fn map_try(&mut self, t: &Tree, r: Result<map::Splice, map::Refused>, tx: &mut Tx) {
        match r {
            Ok(s) => self.map_apply(t, &s, tx),
            Err(Some(why)) => self.toast(why, tx),
            Err(None) => {}
        }
    }

    /// `Ctrl+Z` and `Ctrl+Shift+Z` on the map: the note's own history, shared with Source
    /// (MAP-014). The selection goes to the node the step changed, else stays on its node.
    pub fn map_undo(&mut self, redo: bool, tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let old = self.map_tree();
        let Some(before) = self.undo_note(redo) else { return };
        let s = map::diff(&before, self.active_text());
        let t = self.map_follow(&old, &s);
        let changed = t.nodes.iter().position(|n| !n.own.is_empty() && s.written().contains(&n.own.start));
        let i = changed.unwrap_or_else(|| self.map_selected());
        self.map_reveal(i, tx);
        self.map_relayout(Some((&*old, &s)), tx);
    }

    /// `Ctrl+C` and `Ctrl+Shift+C` (MAP-059, decision 0016).
    pub fn map_copy(&mut self, branch: bool, tx: &mut Tx) {
        if self.mode != Mode::Map || self.active_locked() {
            return;
        }
        let t = self.map_tree();
        let has_multi = self.map_view().is_some_and(|v| !v.multi_sel.is_empty());
        let group = self.map_selected_group(&t);
        if group.len() > 1 {
            let src = self.active_text();
            let md = group.iter().map(|&i| map::markdown(src, &t, i, branch)).collect::<Vec<_>>().join("\n");
            self.map.last_copied = Some(md.clone());
            tx.copy(md);
            self.toast(&format!("Copied {} nodes", group.len()), tx);
            return;
        }
        let target = if has_multi {
            let Some(&first) = group.first() else { return };
            first
        } else {
            self.map_selected()
        };
        let md = map::markdown(self.active_text(), &t, target, branch);
        self.map.last_copied = Some(md.clone());
        tx.copy(md);
        self.toast(if branch { "Copied the branch's Markdown" } else { "Copied" }, tx);
    }

    /// `Ctrl+X`: copies the selected node(s)' branch Markdown and deletes them as one undo step.
    pub fn map_cut(&mut self, tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let t = self.map_tree();
        let has_multi = self.map_view().is_some_and(|v| !v.multi_sel.is_empty());
        let group = self.map_selected_group(&t);
        if group.len() > 1 {
            let n = group.len();
            let md = group
                .iter()
                .map(|&i| map::markdown(self.active_text(), &t, i, true))
                .collect::<Vec<_>>()
                .join("\n");
            match map::delete_many(self.active_text(), &t, &group) {
                Ok(s) => {
                    self.map.last_copied = Some(md.clone());
                    tx.copy(md);
                    self.map_clear_multi();
                    self.map_apply(&t, &s, tx);
                    let undo = self.keymap.label("map.undo");
                    self.toast(&format!("Cut {n} nodes · {undo} to undo"), tx);
                }
                Err(Some(why)) => self.toast(why, tx),
                Err(None) => {}
            }
            return;
        }
        let i = if has_multi {
            let Some(&first) = group.first() else { return };
            first
        } else {
            self.map_selected()
        };
        match map::delete(self.active_text(), &t, i) {
            Ok((s, _)) => {
                let md = map::markdown(self.active_text(), &t, i, true);
                self.map.last_copied = Some(md.clone());
                tx.copy(md);
                self.map_clear_multi();
                self.map_apply(&t, &s, tx);
                let undo = self.keymap.label("map.undo");
                self.toast(&format!("Cut · {undo} to undo"), tx);
            }
            Err(Some(why)) => self.toast(why, tx),
            Err(None) => {}
        }
    }

    /// Map context-menu Paste: reads the OS clipboard asynchronously via Rune, falling back to
    /// `last_copied` if empty (or after 50 ms if the headless runner has no clipboard backend).
    pub fn map_paste_menu(&mut self, tx: &mut Tx) {
        if !self.map_editable() || self.map.inline.is_some() {
            return;
        }
        self.map.pending_paste = Some(self.now.get());
        tx.wake_after(std::time::Duration::from_millis(60));
        tx.read_clipboard(|s: &mut App, content, tx| {
            s.map.pending_paste = None;
            if !s.paste_content(content, tx) {
                let text = content.text();
                if !text.trim().is_empty() {
                    s.map_paste(text, tx);
                } else if let Some(last) = s.map.last_copied.clone() {
                    s.map_paste(&last, tx);
                }
            }
        });
    }

    /// Completes a pending map paste with `last_copied` if the runtime has no clipboard backend
    /// to answer `tx.read_clipboard`.
    pub(crate) fn poll_map_paste(&mut self, t: f64, tx: &mut Tx) -> bool {
        let Some(at) = self.map.pending_paste else { return false };
        if t - at < 0.05 {
            return false;
        }
        self.map.pending_paste = None;
        if let Some(last) = self.map.last_copied.clone() {
            self.map_paste(&last, tx);
            return true;
        }
        false
    }

    /// Keymap fallback for `map.paste` when `Ctrl+V` wasn't intercepted by the platform clipboard
    /// paste hook (e.g. headless script replay or a rebound paste chord): reads the live OS
    /// clipboard first, falling back to `last_copied` only when the OS clipboard is empty.
    pub fn map_paste_key(&mut self, tx: &mut Tx) {
        self.map_paste_menu(tx);
    }
}


/// The inline field's key: a text field, so the note's caret keys stay out of it.
pub const FIELD: &str = "map-inline-edit";
/// The add toolbar by a new node's glass (MAP-087): its height, matching `MINI_BAR_H` and
/// `map-zoom-hud`, its width (5 buttons of `MINI_BTN` (24), a separator of 5 (1 + 2×2), 5 gaps
/// of 1 and `MINI_BAR_PX` (2) of padding at each end), and the gap between it and the glass.
pub const KIND_BAR_H: f32 = 28.0;
pub const KIND_BAR_W: f32 = 134.0;
pub const KIND_BAR_GAP: f32 = 6.0;

/// The add toolbar's box `[x, y, w, h]` by new node `i`'s glass `[x, y, w, h]`, both in map
/// points, `k` map points to a point on screen (MAP-087). It sits `KIND_BAR_GAP` above the glass,
/// or as far under it when another node lies in that band, so the row above stays in view.
pub fn kind_bar_box(l: &Laid, i: usize, [x, y, _, h]: [f32; 4], k: f32) -> [f32; 4] {
    let (bw, bh, gap) = (KIND_BAR_W * k, KIND_BAR_H * k, KIND_BAR_GAP * k);
    let top = y - gap - bh;
    let taken = l.shown.iter().filter(|&&j| j != i).filter_map(|&j| l.at[j]).any(|p| {
        let [x0, y0, x1, y1] = p.rect();
        x0 < x + bw && x < x1 && y0 < top + bh && top < y1
    });
    if taken { [x, y + h + gap, bw, bh] } else { [x, top, bw, bh] }
}

/// What a new node is placed by: Tab, Enter, Shift+Enter (MAP-021, MAP-023).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Child,
    After,
    Before,
}

impl App {
    /// The node being edited in place in `view` (`None` = `Primary`), by index in the tree shown.
    pub fn map_editing_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<usize> {
        let note = self.note_of(view)?;
        let e = self.map_of(view).inline.as_ref().filter(|e| e.rel == note)?;
        let text = self.text_of(view);
        Some(match e.what {
            Editing::Node(i) if text == e.base => i,
            // The note changed outside the app under the field (MAP-068): it stays on its node.
            Editing::Node(i) => {
                let t = self.map_tree_of(view);
                let s = map::diff(&e.base, text);
                map::follow(&e.tree, &t, &s, e.tree.nodes[i].id)
                    .and_then(|id| t.find(id))
                    .unwrap_or_else(|| self.map_selected_of(view))
            }
            Editing::New(_) => self.map_selected_of(view),
        })
    }

    /// The node being edited in place, by index in the tree shown.
    pub fn map_editing(&self) -> Option<usize> {
        self.map_editing_of(None)
    }

    /// Mutable access to the inline `TextEdit` for `scope`, used directly by `rune::text_input::on_edit`.
    pub fn map_inline_edit_mut(&mut self, scope: &crate::note_view::ViewScope) -> &mut TextEdit {
        match scope {
            crate::note_view::ViewScope::Primary => match &mut self.map.inline {
                Some(e) => &mut e.edit,
                None => &mut self.map.spare,
            },
            crate::note_view::ViewScope::Mounted { id, .. } => {
                let slot = self.view_slots.entry(id.clone()).or_default();
                match &mut slot.map.inline {
                    Some(e) => &mut e.edit,
                    None => &mut slot.map.spare,
                }
            }
        }
    }

    /// Opens the Edit Sheet directly on the selected node's own lines (used by Image/Gallery
    /// context menu "Edit" so clicking the image still opens the lightbox).
    pub fn map_edit_sheet(&mut self, tx: &mut Tx) {
        if !self.map_editable() || self.map.inline.is_some() {
            return;
        }
        let t = self.map_tree();
        let n = &t.nodes[self.map_selected()];
        if !n.own.is_empty() {
            self.open_sheet_lines(n.own.clone(), crate::sheet::Scope::Block, tx);
        }
    }

    /// `F2`, `e` or a double click (MAP-016, MAP-019, MAP-020): the inline field on a text
    /// node, the Edit Sheet on a card, the title bar on a root named by the file. Single node
    /// only (refused with toast when 2+ nodes are selected).
    pub fn map_edit(&mut self, tx: &mut Tx) {
        if !self.map_editable() || self.map.inline.is_some() {
            return;
        }
        let Some(i) = self.map_single_action_target("Edit", tx) else { return };
        self.map_edit_node(i, tx);
    }

    /// Opens inline edit (or Edit Sheet / rename / lightbox) on explicit node `i`.
    pub(crate) fn map_edit_node(&mut self, i: usize, tx: &mut Tx) {
        if !self.map_editable() || self.map.inline.is_some() {
            return;
        }
        if self.open_lightbox(i, 0, tx) {
            return;
        }
        let t = self.map_tree();
        if let Some(v) = self.map_view_mut() {
            v.selected = t.nodes[i].id;
        }
        match map::in_place(self.active_text(), &t, i) {
            map::InPlace::Field { text, multi } => {
                let mut edit = TextEdit::new(text);
                let n = edit.text.len();
                edit.set_selection(0, n);
                self.map_open_field(Editing::Node(i), edit, multi, None, tx);
            }
            map::InPlace::Sheet(lines) => self.open_sheet_lines(lines, crate::sheet::Scope::Block, tx),
            map::InPlace::FileName => self.start_rename(tx),
            map::InPlace::Nothing => {}
        }
    }

    /// A press on node `i`'s Expand chip, or on image `k` of its gallery (MAP-047): the node is
    /// selected and its image opens in the lightbox.
    pub fn map_lightbox(&mut self, i: usize, k: usize, tx: &mut Tx) {
        let Some(i) = self.map_press_node(i, tx) else { return };
        let id = self.map_tree().nodes[i].id;
        if let Some(v) = self.map_view_mut() {
            v.selected = id;
        }
        self.open_lightbox(i, k, tx);
    }

    /// Opens the lightbox layer on `images[index]` (from Preview or Map).
    pub fn open_image_lightbox(&mut self, images: Vec<crate::md::Img>, index: usize, lines: std::ops::Range<usize>, tx: &mut Tx) {
        if images.is_empty() {
            return;
        }
        let lb = crate::layer::Lightbox { index: index.min(images.len() - 1), images, lines };
        self.open_layer(crate::layer::Layer::Lightbox(lb), tx);
    }

    /// Steps the open lightbox gallery forward (`+1`) or backward (`-1`), wrapping around.
    pub fn lightbox_step(&mut self, delta: isize) {
        let next_src = {
            let Some(open) = self.layers.last_mut() else { return };
            let crate::layer::Layer::Lightbox(lb) = &mut open.layer else { return };
            if lb.images.len() <= 1 {
                return;
            }
            let n = lb.images.len() as isize;
            lb.index = (lb.index as isize + delta).rem_euclid(n) as usize;
            lb.lines.is_empty().then(|| lb.current().src.clone())
        };
        if let Some(rel) = next_src
            && self.is_attachments_tab()
        {
            self.attachments.selected = Some(rel);
        }
    }

    /// The lightbox on node `i`'s image, or on image `k` of its gallery; false when it has none.
    pub(crate) fn open_lightbox(&mut self, i: usize, k: usize, tx: &mut Tx) -> bool {
        let t = self.map_tree();
        let Some(n) = t.nodes.get(i) else { return false };
        let Body::Card(bl) = &n.body else { return false };
        let (images, idx) = match &bl.kind {
            crate::blocks::Kind::Image { img, .. } => (vec![img.clone()], 0),
            crate::blocks::Kind::Gallery { items } if k < items.len() => {
                (items.iter().map(|it| it.img.clone()).collect(), k)
            }
            _ => return false,
        };
        self.open_image_lightbox(images, idx, n.own.clone(), tx);
        true
    }

    /// Ctrl+Enter on the selected node (MAP-054): the lightbox on an image, else its label's
    /// first link or tag, as a click on it.
    pub fn map_follow_link(&mut self, tx: &mut Tx) {
        if self.mode != Mode::Map || self.map.inline.is_some() {
            return;
        }
        let i = self.map_selected();
        if self.open_lightbox(i, 0, tx) {
            return;
        }
        let t = self.map_tree();
        let Body::Runs(runs) = &t.nodes[i].body else { return };
        match runs.iter().filter(|r| r.img.is_none()).find_map(|r| r.link.clone()) {
            Some(Link::Wiki(w)) => self.open_link(w.trim(), tx),
            Some(Link::Anchor(a)) => self.go_anchor(&a, tx),
            Some(Link::Tag(tag)) => self.search_tag(&tag, tx),
            Some(Link::Url(u)) => self.follow(&u, tx),
            None => {}
        }
    }

    /// The lightbox's Open externally: the image in the system's viewer or the browser.
    pub fn lightbox_open(&mut self, tx: &mut Tx) {
        let scope = self.layer_scope(crate::layer::Kind::Lightbox);
        let Some(img) = self.layer().and_then(|l| match l {
            crate::layer::Layer::Lightbox(lb) => Some(lb.current().clone()),
            _ => None,
        }) else {
            return;
        };
        let src = self.in_view(&scope, |s| s.image_source(&img));
        let url = match src {
            crate::images::Source::File(p) => format!("file://{}", p.display()),
            crate::images::Source::Url(u) => u,
            crate::images::Source::Missing(src) => {
                self.notice = Some(format!("No image at {src}"));
                return;
            }
        };
        if let Err(e) = tx.open_url(&url) {
            self.notice = Some(format!("Could not open {url}: {e}"));
        }
    }

    /// The lightbox's Edit Markdown: the Edit Sheet on the image's lines, in its place.
    pub fn lightbox_edit(&mut self, tx: &mut Tx) {
        let scope = self.layer_scope(crate::layer::Kind::Lightbox);
        let Some(lines) = self.layer().and_then(|l| match l {
            crate::layer::Layer::Lightbox(lb) => Some(lb.lines.clone()),
            _ => None,
        }) else {
            return;
        };
        self.in_view(&scope, |s| s.open_sheet_lines(lines, crate::sheet::Scope::Block, tx));
    }

    /// `E` (MAP-020): the Edit Sheet on the selected node's whole branch. Single node only
    /// (refused with toast when 2+ nodes are selected).
    pub fn map_edit_branch(&mut self, tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let Some(i) = self.map_single_action_target("Edit", tx) else { return };
        self.map_edit_branch_node(i, tx);
    }

    /// Opens the Edit Sheet on explicit node `i`'s whole branch.
    pub(crate) fn map_edit_branch_node(&mut self, i: usize, tx: &mut Tx) {
        if !self.map_editable() {
            return;
        }
        let t = self.map_tree();
        let n = &t.nodes[i];
        match n.kind {
            NodeKind::Footnotes => self.toast(map::FOOTNOTES, tx),
            NodeKind::Root if n.own.is_empty() => {}
            _ => self.open_sheet_lines(n.span.clone(), crate::sheet::Scope::Section, tx),
        }
    }

    /// Tab, Enter and Shift+Enter (MAP-021 to MAP-023): a new node, named in the inline field
    /// before anything is written, of its place's default kind until another is picked (MAP-087).
    pub fn map_add(&mut self, place: Place, tx: &mut Tx) {
        if !self.map_editable() || self.map.inline.is_some() {
            return;
        }
        let t = self.map_tree();
        let i = self.map_selected();
        let at = match place {
            Place::Child => map::Add::Child(i),
            Place::After => map::Add::After(i),
            Place::Before => map::Add::Before(i),
        };
        match map::default_kind(&t, at) {
            Ok(kind) => {
                let new = NewNode { at, kind, kinds: map::kinds(self.active_text(), &t, at) };
                self.map_open_field(Editing::New(new), TextEdit::new(""), true, None, tx);
                if !self.map_show_new(tx) {
                    self.map.inline = None;
                }
            }
            Err(Some(why)) => self.toast(why, tx),
            Err(None) => {}
        }
    }

    /// The zoom the add toolbar is sized for in `view`.
    pub fn map_bar_zoom_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> f32 {
        self.map_of(view).glide.as_ref().map_or_else(|| self.map_camera_of(view).1, |g| g.to.1)
    }

    /// The zoom the add toolbar is sized for (MAP-087): where a camera glide ends, else the zoom.
    pub fn map_bar_zoom(&self) -> f32 {
        self.map_bar_zoom_of(None)
    }

    /// The new node the field names in `view`, while it names one in the note shown.
    pub fn map_new_node_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<NewNode> {
        let note = self.note_of(view)?;
        let e = self.map_of(view).inline.as_ref().filter(|e| e.rel == note)?;
        match e.what {
            Editing::New(new) => Some(new),
            Editing::Node(_) => None,
        }
    }

    /// The new node the field names, while it names one in the note shown.
    pub fn map_new_node(&self) -> Option<NewNode> {
        self.map_new_node_of(None)
    }

    /// The map shows the new node the field names, as its kind, in a preview of the note the
    /// file never holds, and selects it. A zero-width space names it until the first commit, so
    /// it parses as one. False when the node can't go in.
    fn map_show_new(&mut self, tx: &mut Tx) -> bool {
        let shown = self.map_tree();
        let Some(e) = &mut self.map.inline else { return false };
        let Editing::New(new) = e.what else { return false };
        let Ok(s) = map::add(&e.base, &e.tree, new.at, new.kind, "\u{200b}") else { return false };
        let text = s.apply(&e.base);
        let change = map::diff(e.preview.as_ref().map_or(&e.base, |p| &p.1), &text);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        ("preview", &text).hash(&mut h);
        e.preview = Some((h.finish(), text));
        e.multi = !matches!(new.kind, map::NewKind::Heading(_));
        let t = self.map_tree();
        let n = s.focus.map_or(ROOT, |l| t.at_line(l));
        if let Some(v) = self.map_view_mut()
            && v.folds.keep_shown(&shown, &t, n, |id| map::follow(&shown, &t, &change, id))
        {
            v.fold_ver += 1;
        }
        self.map_open_to(n);
        self.map_relayout(Some((&*shown, &change)), tx);
        self.frame_inline_edit(n, tx);
        true
    }

    /// A type picked on the add toolbar or by its key (MAP-087): the new node is rewritten as
    /// `kind`, and the field keeps its text and the keyboard.
    pub fn map_pick_kind(&mut self, kind: map::NewKind, tx: &mut Tx) {
        let Some(mut new) = self.map_new_node() else { return };
        if !new.kinds.has(kind) {
            let what = match kind {
                map::NewKind::Heading(l) => format!("A level {l} heading"),
                map::NewKind::Paragraph => "A paragraph".into(),
                map::NewKind::Bullet | map::NewKind::Number | map::NewKind::Task => "A list item".into(),
            };
            self.toast(&format!("{what} can't go here"), tx);
            return;
        }
        if new.kind == kind {
            return;
        }
        new.kind = kind;
        if let Some(e) = &mut self.map.inline {
            e.what = Editing::New(new);
        }
        self.map_show_new(tx);
    }

    /// The add toolbar's Heading button (MAP-087): the place's heading level, then on each press
    /// the next level the place takes.
    pub fn map_pick_heading(&mut self, tx: &mut Tx) {
        let Some(new) = self.map_new_node() else { return };
        let level = match new.kind {
            map::NewKind::Heading(l) => (l + 1..=6).chain(1..l).find(|&m| new.kinds.has(map::NewKind::Heading(m))),
            _ => new.kinds.heading,
        };
        if let Some(l) = level {
            self.map_pick_kind(map::NewKind::Heading(l), tx);
        }
    }

    /// Ctrl+V with no field focused (MAP-048, MAP-084): single-line text or multi-line Markdown
    /// (including a full copied/cut branch) goes in under a container or after a leaf.
    pub fn map_paste(&mut self, text: &str, tx: &mut Tx) {
        if !self.map_editable() || self.map.inline.is_some() {
            return;
        }
        if text.trim().is_empty() {
            return;
        }
        let t = self.map_tree();
        let i = self.map_selected();
        let at = if map::takes_children(&t, i) { map::Add::Child(i) } else { map::Add::After(i) };
        let footnote = matches!(t.nodes[i].kind, NodeKind::Footnotes | NodeKind::Footnote { .. });
        match map::paste(self.active_text(), &t, at, text) {
            Ok(s) => self.map_apply(&t, &s, tx),
            Err(why) => {
                if let Some(why) = why.or(footnote.then_some(map::FOOTNOTES)) {
                    self.toast(why, tx);
                }
            }
        }
    }

    /// Where an image added on the map goes (MAP-048): a child of the selected container, else
    /// a sibling after it. None, with a toast, on the footnotes, which take no images (MAP-008).
    pub(crate) fn map_image_place(&mut self, tx: &mut Tx) -> Option<map::Add> {
        let t = self.map_tree();
        let i = self.map_selected();
        if matches!(t.nodes[i].kind, NodeKind::Footnotes | NodeKind::Footnote { .. }) {
            self.toast(map::FOOTNOTES, tx);
            return None;
        }
        Some(if map::takes_children(&t, i) { map::Add::Child(i) } else { map::Add::After(i) })
    }

    /// Image links `lines` go in as one node, one undo step, at the place for images. Several
    /// make one gallery, as they do at the editor's caret.
    pub(crate) fn map_insert_images(&mut self, lines: &[String], tx: &mut Tx) -> bool {
        self.map_commit(tx);
        let Some(at) = self.map_image_place(tx) else { return false };
        let t = self.map_tree();
        match map::add_block(self.active_text(), &t, at, &lines.join("\n")) {
            Ok(s) => {
                self.map_apply(&t, &s, tx);
                true
            }
            Err(why) => {
                if let Some(why) = why {
                    self.toast(why, tx);
                }
                false
            }
        }
    }

    /// Ensures the active inline-edit field is framed at a legible scale (>= `EDIT_ZOOM_MIN`)
    /// and fully visible inside the free canvas.
    fn frame_inline_edit(&mut self, i: usize, tx: &mut Tx) {
        let cam = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
        if cam.1 < EDIT_ZOOM_MIN {
            let to = self.centred_on(i, 1.0);
            self.map_glide(to, tx);
        }
        self.ensure_inline_visible(tx);
    }

    /// Adjusts `cam` by the least pan needed if node `i` would be clipped outside `map_free`.
    fn keep_in_view_cam(&self, i: usize, cam: ([f32; 2], f32)) -> ([f32; 2], f32) {
        let l = self.map_laid();
        let Some(p) = l.at[i] else { return cam };
        let ([px, py], z) = cam;
        let [x0, y0, x1, y1] = self.map_free();
        let nudge = |lo: f32, hi: f32, a: f32, b: f32| {
            if lo >= a && hi <= b {
                0.0
            } else if hi - lo > b - a - 2.0 * MARGIN || lo < a {
                (a + MARGIN).min(b - (hi - lo)).max(a) - lo
            } else {
                (b - MARGIN).max(a + (hi - lo)).min(b) - hi
            }
        };
        let dx = nudge(px + p.x * z, px + p.right() * z, x0, x1);
        let dy = nudge(py + p.y * z, py + p.bottom() * z, y0, y1);
        ([px + dx, py + dy], z)
    }

    /// Pans by the least needed to keep the live inline-edit field rect (growing as text is
    /// typed) `MARGIN` points inside the canvas's free part; when a tall multi-line draft
    /// exceeds the free height, tracks the caret's line so newly typed text stays in view.
    fn ensure_inline_visible(&mut self, tx: &mut Tx) {
        let Some(i) = self.map_editing() else { return };
        let Some(e) = &self.map.inline else { return };
        let t = self.map_tree();
        let l = self.map_laid();
        let Some(p) = l.at[i] else { return };
        let b = self.settings().size as f32;
        let (prose, mono, _, _) = self.fonts();
        let room = task_room(&t.nodes[i], b);
        let st = style(tier(&t, i), b, prose, mono);
        let [fw, fh] = field_size(&e.edit.text, p.w - 2.0 * l.metrics.pad_x - room, st, l.metrics.wrap_w(&t.nodes[i].kind));
        let w = p.w.max(fw + room + 2.0 * l.metrics.pad_x);
        let h = p.h.max(fh + l.metrics.pad_b) + p.line_room();
        let ([px, py], z) = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
        let [x0, y0, x1, mut y1] = self.map_free();
        let [cw, ch] = self.map_size();
        if !self.active_locked() && cw >= 360.0 && !(self.foot_shows() && cw < 640.0) {
            y1 = y1.min(ch - 48.0).max(y0 + 1.0);
        }
        let least = |lo: f32, hi: f32, a: f32, b: f32| {
            if hi - lo > b - a - 2.0 * MARGIN || lo < a + MARGIN {
                a + MARGIN - lo
            } else if hi > b - MARGIN {
                b - MARGIN - hi
            } else {
                0.0
            }
        };
        let dx = least(px + p.x * z, px + (p.x + w) * z, x0, x1);
        // A new node's add toolbar sits above or under its glass, and shows with it (MAP-087).
        let (top, bot) = if matches!(e.what, Editing::New(_)) {
            let gr = map_layout::glass_rect(p, w, p.h.max(fh + l.metrics.pad_b), l.metrics.pad_b);
            let [_, by, _, bh] = kind_bar_box(&l, i, gr, 1.0 / z);
            (p.y.min(by), (p.y + h).max(by + bh))
        } else {
            (p.y, p.y + h)
        };
        let (lo_y, hi_y) = (py + top * z, py + bot * z);
        let dy = if hi_y - lo_y > (y1 - y0) - 2.0 * MARGIN {
            let anywhere = rune::text::RichLayoutOptions::new().wrap_anywhere();
            let mut end = e.edit.focus.min(e.edit.text.len());
            while end > 0 && !e.edit.text.is_char_boundary(end) {
                end -= 1;
            }
            let pre = &e.edit.text[..end];
            let extra = if pre.ends_with('\n') { st.line_height } else { 0.0 };
            let body = pre.strip_suffix('\n').unwrap_or(pre);
            let base = if body.is_empty() {
                st.line_height
            } else {
                rune::text::measure_with(body, &[], st, Some(fw), anywhere).1.ceil()
            };
            let caret_h = (base + extra).max(st.line_height).min(fh);
            let top = p.content(l.metrics.pad_b).0;
            let under = if p.overlined() { 0.0 } else { l.metrics.pad_b + p.line_room() };
            let tail = if end == e.edit.text.len() { under } else { 0.0 };
            let caret_bot = py + (p.y + top + caret_h + tail) * z;
            let caret_top = py + (p.y + top + (caret_h - st.line_height).max(0.0)) * z;
            let pad = 16.0f32.min(((y1 - y0) - st.line_height * z).max(0.0) / 2.0);
            if caret_bot > y1 - pad {
                (y1 - pad) - caret_bot
            } else if caret_top < y0 + pad {
                (y0 + pad) - caret_top
            } else {
                0.0
            }
        } else {
            least(lo_y, hi_y, y0, y1)
        };
        if dx != 0.0 || dy != 0.0 {
            self.map_glide(([px + dx, py + dy], z), tx);
        }
    }

    fn map_open_field(&mut self, what: Editing, edit: TextEdit, multi: bool, preview: Option<(u64, String)>, tx: &mut Tx) {
        let Some(rel) = self.active.clone() else { return };
        let tree = self.map_tree();
        let base = self.active_text().to_string();
        let anchor = tree.nodes[self.map_selected()].id;
        let cam = self.map.glide.as_ref().map_or_else(|| self.map_camera(), |g| g.to);
        let edit_return_cam = Some(cam).filter(|c| c.1 < EDIT_ZOOM_MIN);
        let last_hash = edit_hash(&edit);
        let original = edit.text.clone();
        self.map.inline = Some(Inline { rel, base, tree, what, edit, multi, preview, anchor, held: false, edit_return_cam, last_hash, original, armed_esc: None });
        self.ac_reset();
        tx.focus(self.vk(FIELD), false);
        if let Editing::Node(i) = what {
            self.frame_inline_edit(i, tx);
        }
    }

    /// Context for inline autocomplete in `MapInline`: `(rel, edit, base_text, own_line_bytes)`.
    pub(crate) fn map_inline_edit_context(&self) -> Option<(&str, &TextEdit, &str, Option<std::ops::Range<usize>>)> {
        let e = self.map.inline.as_ref()?;
        let own = match e.what {
            Editing::Node(i) => e.tree.nodes.get(i).map(|n| crate::sheet::line_bytes(&e.base, &n.own)),
            Editing::New(_) => None,
        };
        Some((e.rel.as_str(), &e.edit, e.base.as_str(), own))
    }

    /// Clears armed double-Esc discard on the active inline field without touching autocomplete state.
    pub(crate) fn map_disarm_esc(&mut self) {
        if let Some(e) = &mut self.map.inline {
            e.armed_esc = None;
        }
    }

    /// Enter, Tab, a click away (MAP-017): the field's text goes into the note, unless it is
    /// empty or unchanged (MAP-018). True when a field was open and has closed.
    pub fn map_commit(&mut self, tx: &mut Tx) -> bool {
        self.map_commit_inner(false, tx)
    }

    fn map_commit_inner(&mut self, restore_cam: bool, tx: &mut Tx) -> bool {
        let Some(e) = self.map.inline.take() else { return false };
        self.ac_reset();
        let return_cam = restore_cam.then_some(e.edit_return_cam).flatten();
        let Some(s) = e.splice() else {
            self.map_back_to(&e, tx);
            if let Some(cam) = return_cam {
                let cam = self.keep_in_view_cam(self.map_selected(), cam);
                self.map_glide(cam, tx);
            }
            return true;
        };
        if self.note_text(&e.rel) != Some(e.base.as_str()) {
            self.notice = Some(crate::sheet::CHANGED.into());
            // The field stays with its text to copy while its note is on the map (SHEET-044).
            if self.mode == Mode::Map && Some(e.rel.as_str()) == self.active.as_deref() {
                self.map.inline = Some(Inline { held: false, ..e });
                return false;
            }
            self.map_back_to(&e, tx);
            return true;
        }
        if Some(e.rel.as_str()) == self.active.as_deref() {
            self.map_apply(&e.tree, &s, tx);
            if let Some(cam) = return_cam {
                let cam = self.keep_in_view_cam(self.map_selected(), cam);
                self.map_glide(cam, tx);
            }
        } else {
            self.splice_into(&e.rel, &e.base, &s);
        }
        true
    }

    /// Before the notes shown change under the map (another folder, another note in Note
    /// mode): an open field's text goes into its note, as a click away would.
    pub(crate) fn map_settle(&mut self) {
        let Some(e) = self.map.inline.take() else { return };
        if let Some(s) = e.splice()
            && self.note_text(&e.rel) == Some(e.base.as_str())
        {
            self.splice_into(&e.rel, &e.base, &s);
        }
    }

    /// Splice `s` into note `rel`, whose text is `base`, as one change.
    pub(crate) fn splice_into(&mut self, rel: &str, base: &str, s: &map::Splice) {
        let new = s.apply(base);
        let (pre, post) = shared(base, &new);
        self.splice_note(rel, pre..base.len() - post, &new[pre..new.len() - post]);
    }

    /// A new folder of notes is shown (MAP-044): the last one's maps go, but for a Note mode
    /// note's, which `park` has kept.
    pub(crate) fn map_new_notes(&mut self) {
        self.map_settle();
        self.map.views.clear();
        self.map.glide = None;
        self.map.relayout = None;
        self.map.node_drag = None;
        self.map.zoom_edit = None;
        self.map.drawer_return_pan = None;
    }

    /// Esc in the field (MAP-017): unmodified edits cancel at once; modified edits arm discard
    /// with a toast and discard on a second Esc within 2 s (matching the Edit Sheet). Resuming
    /// edits disarms so a subsequent Esc re-arms instead of discarding immediately.
    pub fn map_cancel(&mut self, tx: &mut Tx) {
        if let Some(e) = &mut self.map.inline
            && e.edit.text != e.original
        {
            let now = self.now.get();
            let h = edit_hash(&e.edit);
            if !e.armed_esc.is_some_and(|(at, ah)| now - at <= 2.0 && ah == h) {
                e.armed_esc = Some((now, h));
                self.toast("Press Esc again to discard", tx);
                tx.wake_after(std::time::Duration::from_millis(2050));
                return;
            }
        }
        if let Some(e) = self.map.inline.take() {
            self.ac_reset();
            self.map_back_to(&e, tx);
            if let Some(cam) = e.edit_return_cam {
                let cam = self.keep_in_view_cam(self.map_selected(), cam);
                self.map_glide(cam, tx);
            }
        }
        self.keys_to_note(tx);
    }

    /// Disarms any pending double-Esc discard when the inline field is edited again.
    pub fn map_inline_changed(&mut self) {
        if let Some(e) = &mut self.map.inline {
            e.armed_esc = None;
        }
        self.ac_after_edit();
    }

    /// After an edit that wrote nothing: the selection is where it was before a new node, and
    /// the new node goes.
    fn map_back_to(&mut self, e: &Inline, tx: &mut Tx) {
        if let (Editing::New(_), Some(v)) = (e.what, self.map.views.get_mut(&e.rel)) {
            v.selected = e.anchor;
            self.map_relayout(None, tx);
        }
    }

    /// A key in the inline field before the field's own (KEY-145 to KEY-149, MAP-016).
    pub fn map_field_key(&mut self, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        if ev.key == rune::Key::Escape && !ev.mods.logo && self.ac_dismiss() {
            return true;
        }
        let plain = ev.mods == rune::Mods::default();
        let shift_only = ev.mods == rune::Mods { shift: true, ..Default::default() };
        if self.ac_active() {
            if plain {
                match ev.key {
                    rune::Key::Down => {
                        self.ac_step(true);
                        return true;
                    }
                    rune::Key::Up => {
                        self.ac_step(false);
                        return true;
                    }
                    rune::Key::Enter | rune::Key::Tab => {
                        self.ac_accept(None, tx);
                        return true;
                    }
                    _ => {}
                }
            } else if shift_only && ev.key == rune::Key::Tab {
                self.ac_step(false);
                return true;
            }
        } else if (plain || shift_only)
            && ev.key == rune::Key::Tab
            && self.ac_tab_slot(crate::writer::AcTarget::MapInline, shift_only, tx)
        {
            return true;
        }
        let multi = self.map.inline.as_ref().is_some_and(|e| e.multi);
        for a in self.keymap.lookup(crate::keymap::Ctx::MapEdit, ev) {
            match a.id {
                "mapedit.newline" if multi => {
                    self.map_inline_changed();
                    return false;
                }
                "mapedit.commit" | "mapedit.newline" => {
                    if self.map_commit_inner(true, tx) {
                        self.keys_to_note(tx);
                    }
                }
                "mapedit.commit-outdent" => {
                    let unnamed = self.map.inline.as_ref().is_some_and(|e| matches!(e.what, Editing::New(_)) && e.edit.text.trim().is_empty());
                    if self.map_commit(tx) {
                        self.keys_to_note(tx);
                        if !unnamed {
                            self.map_step(map::Step::Out, tx);
                        }
                    }
                }
                "mapedit.cancel" => {
                    if !self.esc_takes_notice() {
                        self.map_cancel(tx);
                    }
                }
                "mapedit.paragraph" | "mapedit.heading-1" | "mapedit.heading-2" | "mapedit.heading-3" | "mapedit.heading-4" | "mapedit.heading-5" | "mapedit.heading-6" => {
                    // While a node is renamed the chord goes to the field, as Ctrl+Alt (AltGr) types.
                    if self.map_new_node().is_none() {
                        return false;
                    }
                    let level = a.id.strip_prefix("mapedit.heading-").and_then(|l| l.parse().ok());
                    self.map_pick_kind(level.map_or(map::NewKind::Paragraph, map::NewKind::Heading), tx);
                }
                "mapedit.numbered" | "mapedit.bulleted" | "mapedit.task" => {
                    if self.map_new_node().is_none() {
                        return false;
                    }
                    let kind = match a.id {
                        "mapedit.numbered" => map::NewKind::Number,
                        "mapedit.bulleted" => map::NewKind::Bullet,
                        _ => map::NewKind::Task,
                    };
                    self.map_pick_kind(kind, tx);
                }
                "mapedit.commit-add-child" => {
                    let chain_cam = self.map.inline.as_ref().and_then(|e| e.edit_return_cam);
                    if self.map_commit(tx) {
                        self.keys_to_note(tx);
                        self.map_add(Place::Child, tx);
                        if let (Some(cam), Some(e)) = (chain_cam, &mut self.map.inline) {
                            e.edit_return_cam.get_or_insert(cam);
                        }
                    }
                }
                id => match crate::keys::handler(id) {
                    Some(run) => run(self, tx),
                    None => continue,
                },
            }
            return true;
        }
        self.map_inline_changed();
        false
    }

    /// A formatting chord while the field holds focus acts on its text (MAP-016).
    pub fn map_format(&mut self, f: crate::format::Fmt) -> bool {
        let Some(e) = &mut self.map.inline else { return false };
        let ed = crate::format::apply(&e.edit.text, e.edit.anchor, e.edit.focus, f);
        e.edit.undo_group(|e| {
            e.set_selection(ed.start, ed.end);
            e.insert(&ed.insert);
            e.set_selection(ed.sel.0, ed.sel.1);
        });
        e.armed_esc = None;
        self.ac_after_edit();
        true
    }

    /// Before each frame: a field that lost focus, or whose note or mode went, commits.
    /// While focused, re-checks visibility whenever the typed text or caret changes.
    fn poll_field(&mut self, tx: &mut Tx) -> bool {
        let focused = self.tx_focused_base(tx) == Some(FIELD) && self.mode == Mode::Map;
        let Some(e) = &mut self.map.inline else { return false };
        if focused {
            e.held = true;
            let h = edit_hash(&e.edit);
            if h != e.last_hash {
                e.last_hash = h;
                e.armed_esc = None;
                self.ensure_inline_visible(tx);
            }
            return false;
        }
        if !e.held && self.mode == Mode::Map && Some(e.rel.as_str()) == self.active.as_deref() {
            return false;
        }
        let restore = self.mode == Mode::Map && Some(e.rel.as_str()) == self.active.as_deref();
        self.map_commit_inner(restore, tx)
    }

    /// A click on node `i`'s task box (MAP-053): toggles in place without panning a task
    /// already wholly inside the canvas out from under the pointer. When `Ctrl`/`Shift` is held,
    /// delegates to `map_click` so multi-selection works across the whole node footprint.
    pub fn map_task_click(&mut self, i: usize, tx: &mut Tx) {
        let m = tx.mods();
        if m.cmd || m.ctrl || m.shift {
            self.map_click(i, false, tx);
            return;
        }
        let Some(i) = self.map_press_node(i, tx) else { return };
        self.map_toggle_task_inner(i, true, tx);
        self.keys_to_note(tx);
    }

    /// A click on the Properties badge (MAP-006): the Edit Sheet on the front matter.
    pub fn map_props(&mut self, tx: &mut Tx) {
        self.map_commit(tx);
        if self.map_editable() && self.map.inline.is_none() {
            let lines = map::front_lines(self.active_text());
            self.open_sheet_lines(lines, crate::sheet::Scope::Block, tx);
        }
    }

    /// A press on node `i` of the tree shown: an open field commits first, and the press then
    /// lands on the same node in the new tree.
    pub(crate) fn map_press_node(&mut self, i: usize, tx: &mut Tx) -> Option<usize> {
        let shown = self.map_tree();
        let text = self.map.inline.as_ref().and_then(|e| e.preview.as_ref()).map_or_else(|| self.active_text().to_string(), |p| p.1.clone());
        let restore = self.map.inline.is_some();
        if !self.map_commit_inner(restore, tx) {
            return Some(i);
        }
        let t = self.map_tree();
        let s = map::diff(&text, self.active_text());
        map::follow(&shown, &t, &s, shown.nodes.get(i)?.id).and_then(|id| t.find(id))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn map_armed_esc_disarms_on_resumed_typing() {
        let dir = std::env::temp_dir().join(format!("quire-map-esc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Beta.md"), "# Beta\n\n## Details\n\nBody.\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(dir.clone(), tx);
            s.open_file("Beta.md", None, tx);
            s.mode = crate::app::Mode::Map;
            s.now.set(1.0);
            s.map_edit(tx);
            assert!(s.map.inline.is_some());
            // Dirty the text and press Esc once -> arms discard, stays open.
            let inline = s.map.inline.as_mut().unwrap();
            inline.edit.insert(" dirty");
            s.now.set(1.3);
            s.map_cancel(tx);
            assert!(s.map.inline.is_some(), "first Esc on dirty edit arms discard");
            // Resume typing -> disarms armed_esc; next Esc within 2s must re-arm, NOT discard!
            s.map.inline.as_mut().unwrap().edit.insert(" more");
            s.map_inline_changed();
            s.now.set(2.0);
            s.map_cancel(tx);
            assert!(s.map.inline.is_some(), "Esc after resumed typing must re-arm instead of discarding");
            // Second Esc immediately with no further edits discards cleanly.
            s.now.set(2.3);
            s.map_cancel(tx);
            assert!(s.map.inline.is_none(), "second consecutive Esc within 2s discards edit");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn map_paste_key_prefers_live_clipboard_and_falls_back_to_last_copied() {
        let dir = std::env::temp_dir().join(format!("quire-map-paste-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Beta.md"), "# Beta\n\n## One\n\nParagraph.\n").unwrap();

        let clip = rune::clipboard::memory();
        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.use_clipboard(&clip);
        rt.update(|s, tx| {
            s.open_vault(dir.clone(), tx);
            s.open_file("Beta.md", None, tx);
            s.mode = crate::app::Mode::Map;
            // Live external clipboard text must win over stale last_copied.
            s.map.last_copied = Some("Stale internal copy".to_string());
        });
        clip.set_content(rune::ClipboardContent::new("Fresh external copy"));
        rt.update(|s, tx| s.map_paste_key(tx));
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        let text = rt.state.active_text().to_string();
        assert!(text.contains("Fresh external copy"), "live clipboard should win over stale last_copied: {text:?}");
        assert!(!text.contains("Stale internal copy"), "stale last_copied must not shadow live clipboard: {text:?}");

        // When OS clipboard is empty, map_paste_key falls back to last_copied.
        clip.set_content(rune::ClipboardContent::default());
        rt.update(|s, tx| s.map_paste_key(tx));
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        let text2 = rt.state.active_text().to_string();
        assert!(text2.contains("Stale internal copy"), "empty OS clipboard should fall back to last_copied: {text2:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn show_branch_only_isolates_branch_and_places_back_icon_on_opposite_side() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-map-branch-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let md = "# Root\n\n## Alpha\n\n- A1\n- A2\n\n## Beta\n\n- B1\n";
        std::fs::write(dir.join("Map.md"), md).unwrap();

        let mut rt = crate::scroll_tests::vault(&dir, &[("Map.md", md)], crate::watch::EVERY);
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| {
            s.open_file("Map.md", None, tx);
            s.show_mode(crate::app::Mode::Map, tx);
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }

        let t = rt.state.map_tree();
        let alpha_idx = t.nodes.iter().position(|n| n.label == "Alpha").expect("Alpha branch");
        let beta_idx = t.nodes.iter().position(|n| n.label == "Beta").expect("Beta branch");
        let a1_idx = t.nodes.iter().position(|n| n.label == "A1").expect("A1 leaf");

        // Zoom in to a custom level (1.75×) before isolating Alpha so exiting must restore it.
        rt.update(|s, tx| {
            let (pan, _) = s.map_camera();
            s.set_camera(pan, 1.75);
            s.map_select(alpha_idx, tx);
            s.map_node_menu(alpha_idx, Some((400.0, 300.0)), tx);
        });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.find("menu-branch-only").is_some(), "right-click menu exposes Show branch only");
        let zoom_before_iso = rt.state.map_camera().1;
        assert!((zoom_before_iso - 1.75).abs() < 0.01, "pre-isolation zoom set to 1.75");

        // Trigger Ctrl+; to isolate Alpha branch.
        rt.update(|s, tx| s.dismiss(tx));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        rt.key(rune::KeyEvent {
            key: rune::Key::Command(';'),
            mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Default::default() },
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }

        assert_eq!(rt.state.map_branch_root(), Some(alpha_idx), "Ctrl+; isolates Alpha branch");
        let laid = rt.state.map_laid();
        assert!(laid.at[crate::map::ROOT].is_none(), "document root hidden in Show Branch Only");
        assert!(laid.at[beta_idx].is_none(), "sibling Beta branch hidden in Show Branch Only");
        assert!(laid.at[alpha_idx].is_some(), "isolated Alpha branch shown");
        assert!(laid.at[a1_idx].is_some(), "child A1 of isolated branch shown");

        // Opposite-side return icon sits strictly left of Alpha when expanding Right, visible when focused on Alpha.
        let els = rt.elements();
        let back_btn = els
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("map-branch-back"))
            .expect("map-branch-back button rendered");
        let back_wrap = els
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("map-branch-back-wrap"))
            .expect("map-branch-back-wrap rendered");
        let alpha_key = format!("map-node:{}", t.nodes[alpha_idx].own.start + 1);
        let alpha_el = els
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(alpha_key.as_str()))
            .expect("Alpha node element rendered");
        assert!(
            back_btn.rect[0] + back_btn.rect[2] <= alpha_el.rect[0] + 1.0,
            "in Right layout, back icon {:?} must sit on opposite (left) side of Alpha {:?}",
            back_btn.rect,
            alpha_el.rect
        );
        assert!((back_wrap.opacity - 1.0).abs() < 0.05, "back icon is visible when focused on the isolated branch");

        // Clicking the opposite-side back icon exits Show Branch Only and restores prior zoom.
        let (bx, by) = (back_btn.rect[0] + back_btn.rect[2] / 2.0, back_btn.rect[1] + back_btn.rect[3] / 2.0);
        rt.pointer_move(bx, by);
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.map_branch_root(), None, "clicking back icon restores full map");
        let full = rt.state.map_laid();
        assert!(full.at[crate::map::ROOT].is_some() && full.at[beta_idx].is_some(), "full map shows root and sibling Beta again");
        let zoom_after_exit = rt.state.map_camera().1;
        assert!(
            (zoom_after_exit - zoom_before_iso).abs() < 0.02,
            "exiting Show Branch Only must restore prior zoom {zoom_before_iso:.2}, got {zoom_after_exit:.2}"
        );

        // Re-isolate via Ctrl+; and exit via Ctrl+; -> must also restore prior zoom.
        rt.key(rune::KeyEvent {
            key: rune::Key::Command(';'),
            mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Default::default() },
        });
        for _ in 0..16 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.map_branch_root(), Some(alpha_idx), "second Ctrl+; re-isolates Alpha");
        rt.key(rune::KeyEvent {
            key: rune::Key::Command(';'),
            mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Default::default() },
        });
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.map_branch_root(), None, "Ctrl+; exits Show Branch Only");
        let zoom_after_key = rt.state.map_camera().1;
        assert!(
            (zoom_after_key - zoom_before_iso).abs() < 0.02,
            "Ctrl+; back must restore prior zoom {zoom_before_iso:.2}, got {zoom_after_key:.2}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
