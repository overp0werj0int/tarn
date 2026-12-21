//! Board mode state and actions on `App` (`docs/reader-writer/behavior/board.md`, decision 0015).
//!
//! Selection is shared with Map mode (`MapView::selected`); edits go through `map.rs` and
//! `App::map_apply` so undo, save, locked notes and sync work identically.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rune::{Drag, Live, Phase, Tx};

use crate::app::{App, Mode};
use crate::board::{self, Board, Slot, SlotParent};
use crate::board_drag::Hold;
use crate::layer::MenuOf;
use crate::map::{self, NodeId};

/// Sentinel column scroll key used by the shared vertical swimlanes viewport (`board-lanes-scroll`)
/// so `SelectionGlass` and keyboard reveal track vertical swimlane scrolling through the exact same
/// live-scroll path as per-column vertical scrolling.
pub const LANES_SCROLL_ID: u64 = u64::MAX;

/// Element key for the inline new-column header title field (`P-BRD-03`).
pub const NEW_COL_FIELD: &str = "board-new-col-input";

/// In-progress inline new-column creation draft appended to the right end of the board.
pub struct NewColumn {
    /// Note identity and text revision when inline creation began; stale drafts clear automatically.
    pub origin: crate::app::TextKey,
    pub edit: rune::TextEdit,
    /// True until the newly mounted column has been scrolled smoothly into view.
    pub scroll_pending: bool,
}

/// Element key of the inline new-card composer's title field (`BRD-032`).
pub const COMPOSER_FIELD: &str = "board-composer-input";
/// Element key of the inline new-card composer card (`BRD-032`).
pub const COMPOSER: &str = "board-composer";

/// The inline new-card composer open at the end of one column (`BRD-032`).
pub struct Composer {
    /// The note it adds to; it shows and commits only while that note is active.
    pub rel: String,
    /// The column heading's `NodeId`.
    pub col: NodeId,
    /// The swimlane cell it was opened in, by the lane's tag (`Some(None)` is the Untagged lane),
    /// or `None` for the column as a whole.
    pub lane: Option<Option<String>>,
    pub edit: rune::TextEdit,
}

/// Active `4 s` inline draining-Undo row anchoring a recently deleted Board card (or multi-card
/// batch) in place so clicking `Undo` reverses the deletion with no layout hole (`P-MOT-05`).
#[derive(Clone, Debug)]
pub struct BoardInlineUndo {
    /// Post-delete `(note_path, text_rev)` so any subsequent edit invalidates the inline row.
    pub origin: crate::app::TextKey,
    /// Owning column heading `NodeId` in the post-delete tree.
    pub col_id: u64,
    /// Top-level card index in `col_id` (also used as fallback when a parent's last subtask goes).
    pub slot_idx: usize,
    /// Parent card `NodeId` and subtask index when deleting a subtask under an expanded parent.
    pub parent_sub: Option<(NodeId, usize)>,
    /// Primary `#tag` (`None` = untagged) for matching horizontal swimlane cells.
    pub lane_tag: Option<String>,
    /// Inline status text (e.g. `"Deleted “Audit state machines”"` or `"Deleted 2 cards"`).
    pub message: String,
    /// Frame clock (`App::now`) when the deletion occurred.
    pub started_at: f64,
}

/// Layout rectangles reported by Rune (`El::on_layout`) during the last frame, in window points.
#[derive(Default)]
pub struct BoardLayout {
    /// Board canvas viewport `[x, y, w, h]` in window points.
    pub view: [f32; 4],
    /// Columns scroll viewport `[x, y, w, h]` in window points (below any H1 board header).
    pub scroll_view: [f32; 4],
    /// Origin `[x, y]` of `board-row` in window points when laid out.
    pub row_origin: [f32; 2],
    /// Total laid-out width of `board-row` for clamping horizontal scroll.
    pub row_w: f32,
    /// Column outer rects by column heading `NodeId`, a folded column's rail included.
    pub cols: HashMap<u64, [f32; 4]>,
    /// Column header rects by column heading `NodeId`; a folded column's is its whole rail.
    pub heads: HashMap<u64, [f32; 4]>,
    /// Scroll-invariant `board-row`-local `[x, y, w, h]` of each column header for change detection.
    pub head_rel: HashMap<u64, [f32; 4]>,
    /// Column scroll-area rects by column heading `NodeId`.
    pub col_views: HashMap<u64, [f32; 4]>,
    /// Column card-stack content height by column heading `NodeId`, for clamping vertical scroll.
    pub col_content_h: HashMap<u64, f32>,
    /// Card rects by `NodeId` (top-level cards and the rows of unfolded checklists).
    pub cards: HashMap<NodeId, [f32; 4]>,
    /// Scroll-invariant `[row_local_x, col_content_y, w, h]` of each card for change detection.
    pub card_rel: HashMap<NodeId, [f32; 4]>,
    /// Owning column id and that column's `col_scroll` when each card was laid out, so
    /// scroll-invariant coordinates remain exact mid-glide.
    pub card_scroll: HashMap<NodeId, (u64, f32)>,
    /// Expanded subtask-list container rects by parent card `NodeId`.
    pub sub_lists: HashMap<NodeId, [f32; 4]>,
    /// Laid-out window rect of the active card drop slot spacer, for exact settle targeting.
    pub card_slot: Option<[f32; 4]>,
    /// `board-row`-local rect of the active card drop slot, for smooth cross-column dropzone glide.
    pub card_slot_rel: Option<[f32; 4]>,
    /// Laid-out window rect of the active column drop slot spacer, for exact settle targeting.
    pub col_slot: Option<[f32; 4]>,
    /// `board-row`-local rect of the active column drop slot, for smooth column dropzone glide.
    pub col_slot_rel: Option<[f32; 4]>,
    /// Laid-out window rects of `(col_idx, lane_tag)` cells when horizontal swimlanes are enabled.
    pub lane_cells: Vec<(usize, Option<String>, [f32; 4])>,
    /// Laid-out window rect of the top-bar Tags dropdown trigger (`board-tags-btn`).
    pub tags_btn: [f32; 4],
    /// Origin `[x, y]` of `board-tags-list` in window points when laid out.
    pub tag_list_origin: [f32; 2],
    /// Laid-out window rects of tag rows inside `board-tags-menu`, keyed by lowercased tag name.
    pub tag_rows: HashMap<String, [f32; 4]>,
    /// `board-tags-list`-local rect of the active tag drop slot spacer for smooth dropzone glide.
    pub tag_slot_rel: Option<[f32; 4]>,
    /// Laid-out window rect of the inline new-column draft (`board-new-col`), for smooth reveal.
    pub new_col: Option<[f32; 4]>,
    /// Window-space origin `[x, y]` of the `900×900` radial reference frame when a radial layout is active.
    pub radial_origin: [f32; 2],
    pub radial_scale: f32,
    pub radial_base_origin: [f32; 2],
    pub radial_base_center: [f32; 2],
    pub radial_base_scale: f32,
    /// Ordered sector tag slots (`Some("ui")` or `None` for untagged) rendered in the radial layout.
    pub radial_sectors: Vec<Option<String>>,
}

pub const RADIAL_ZOOM_MIN: f32 = 0.45;
pub const RADIAL_ZOOM_MAX: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadialCamera {
    pub pan: [f32; 2],
    pub zoom: f32,
}

impl Default for RadialCamera {
    fn default() -> Self {
        Self { pan: [0.0, 0.0], zoom: 1.0 }
    }
}

/// Active pointer drag state for reordering a tag row inside the Tags dropdown.
#[derive(Clone, Debug)]
pub struct TagDrag {
    pub tag: String,
    pub from_idx: usize,
    pub target_idx: usize,
    pub start_y: f32,
    pub grab_y: f32,
    pub row_w: f32,
    pub row_h: f32,
    pub moved: bool,
}

/// Anchor linking the mounted `board-selection` glass rim to horizontal board scroll and
/// vertical column scroll so scrolling translates and clips the rim live on the GPU with zero
/// view commits while keeping one single persistent glass element across columns and rails.
#[derive(Clone, Copy)]
pub struct SelColAnchor {
    pub base_offset_x: f32,
    pub base_offset_y: f32,
    pub base_scroll_x: f32,
    pub col_id: Option<u64>,
    pub base_scroll: f32,
    pub vis_top: f32,
    pub card_h: f32,
    pub col_h: f32,
}

/// `board-row` kept at width `w` while folded columns leave it. Rune clamps a horizontal scroll
/// offset to the laid-out content at once, so a board scrolled past the narrower row's end
/// would jump by the folded width in one frame. Held, the offset glides to `end` on the
/// columns' own spring instead, and the hold lets go once it gets there (or at `until`).
#[derive(Clone, Copy)]
pub struct RowHold {
    pub w: f32,
    /// Width of `board-row` once the folded columns have left it.
    pub natural: f32,
    /// Scroll offset of the narrower row's end.
    pub end: f32,
    /// Frame-clock time the hold lets go even if a hand stopped the glide short of `end`.
    pub until: f64,
}

/// Board mode state held on `App`.
pub struct BoardState {
    /// Last linear mode (`Source` or `Preview`), used when leaving Board if a note stops being Kanban (BRD-001).
    pub back: Mode,
    /// Active drag / settle state machine.
    pub hold: Hold,
    /// Layout reports from Rune (`El::on_layout_tx`).
    pub layout: RefCell<BoardLayout>,
    /// Horizontal pan state while dragging empty board space `(start_scroll_x, start_pointer_x)`.
    pub pan_drag: Option<(f32, f32)>,
    /// Current horizontal scroll offset of `board-scroll`.
    pub scroll_x: Rc<Cell<f32>>,
    /// Current vertical scroll offset per column (keyed by column heading `NodeId`).
    pub col_scroll: Rc<RefCell<HashMap<u64, f32>>>,
    /// Live vertical offset applied to `board-selection` while its owning column scrolls.
    pub sel_scroll_offset: Live<[f32; 2]>,
    /// Live opacity of `board-selection` (0 when scrolled outside its column viewport).
    pub sel_scroll_opacity: Live<f32>,
    /// Live `board-row`-local rect of the active card drop slot (`board-slot`), smoothed on `layout_glide_spring`.
    pub card_slot_live: Live<[f32; 4]>,
    /// Live `board-row`-local rect of the active column drop slot (`board-col-slot`), smoothed on `layout_glide_spring`.
    pub col_slot_live: Live<[f32; 4]>,
    /// Column scroll anchor for the currently mounted `board-selection` card rim.
    pub sel_col_anchor: Rc<Cell<Option<SelColAnchor>>>,
    /// Expanded parent task cards per note path (default folded).
    pub expanded: HashMap<String, HashSet<NodeId>>,
    /// Columns folded to rails in their place in the row, per note path (ephemeral, default open).
    pub folded_cols: HashMap<String, HashSet<NodeId>>,
    /// Columns gliding between rail and open column, and the frame-clock time their glide ends.
    /// Their hosts clip to the gliding frame until then, so an opening column's cards never
    /// spill over the columns making room for it.
    pub fold_glide: Option<(HashSet<NodeId>, f64)>,
    /// Notes whose H1 board header preamble is currently unfolded (default folded).
    pub header_expanded: HashSet<String>,
    /// Explicit per-note mode chosen by the user in this session/vault. A kanban note without
    /// an entry here automatically enters Board mode when opened.
    pub note_modes: HashMap<String, Mode>,
    /// Board item awaiting a smooth post-layout reveal (e.g. after Alt+arrow move or drop settle).
    pub pending_reveal: Option<NodeId>,
    /// Active PageUp/PageDown vertical scroll glide targets per column, for chained glides.
    pub col_glide: HashMap<u64, (f32, f64)>,
    /// Active PageUp/PageDown horizontal scroll glide target on `board-scroll`.
    pub row_glide: Option<(f32, f64)>,
    /// `board-row`'s width held while folded columns leave a board scrolled near its end.
    pub row_hold: Option<RowHold>,
    /// Ephemeral "Hide done" filter per note path (never persisted to Markdown or state).
    pub hide_done: HashSet<String>,
    /// Ephemeral solo `#tag` filter per note path (e.g. clicking `#tag` on a card).
    pub tag_filter: HashMap<String, String>,
    /// Per-note locked display/swimlane order for board tags (captured on first show so moving
    /// cards between columns does not reshuffle swimlanes; rearrangeable via the Tags dropdown).
    pub tag_order: RefCell<HashMap<String, Vec<String>>>,
    /// Per-note set of lowercased tag names toggled off in the Tags dropdown.
    pub hidden_tags: HashMap<String, HashSet<String>>,
    /// Notes whose untagged cards are toggled off in the Tags dropdown.
    pub hide_untagged: HashSet<String>,
    /// Active drag-to-reorder state for a row inside the Tags dropdown.
    pub tag_drag: Option<TagDrag>,
    /// Live `board-tags-list`-local rect of the active tag drop slot (`board-tag-slot`), smoothed
    /// on `layout_glide_spring`.
    pub tag_slot_live: Live<[f32; 4]>,
    /// Live `[dx, dy]` pointer offset for the lifted tag row while dragging (zero view commits).
    pub tag_drag_offset: Live<[f32; 2]>,
    /// Notes currently grouped into cross-board horizontal swimlanes by `#tag` (ephemeral, default off).
    pub swimlanes: HashSet<String>,
    /// Folded horizontal swimlane keys (`"tag:<lower>"` or `"untagged"`) per note path (ephemeral, default open).
    pub folded_lanes: HashMap<String, HashSet<String>>,
    /// Last applied temporary in-card Find scroll `(card_id, match_k, query)` so stepping matches
    /// scrolls once without fighting manual wheel scrolling inside a matched card.
    pub find_card_scrolled: RefCell<Option<(NodeId, usize, String)>>,
    /// Cached `Board` projection paired with the `Rc<map::Tree>` it was built from (`Rc::ptr_eq`
    /// stays immune to pointer reuse because the old tree is held until replaced).
    pub(crate) board_cache: RefCell<Option<(Rc<map::Tree>, Rc<Board>)>>,
    /// Explicitly marked/selected board items (homogeneous: all task cards OR all column headings;
    /// complete set that may include or exclude keyboard focus `MapView::selected`, decision 0016).
    pub multi_sel: HashSet<NodeId>,
    /// Range-selection anchor for `Shift+Arrow` / `Shift+Click` / `Ctrl+Shift+Click` extension.
    pub multi_anchor: Option<NodeId>,
    /// Active inline new-column creation draft (`P-BRD-03`), appended on the right end of the board.
    pub new_column: Option<NewColumn>,
    /// Scratch `TextEdit` returned by `on_edit` if a trailing input event lands after `new_column` closes.
    pub new_column_spare: rune::TextEdit,
    /// The inline new-card composer, when one is open (`BRD-032`).
    pub composer: Option<Composer>,
    /// Scratch `TextEdit` returned by `on_edit` if a trailing input event lands after `composer` closes.
    pub composer_spare: rune::TextEdit,
    /// Active `4 s` inline draining-Undo row for a recently deleted Board card (`P-MOT-05`).
    pub inline_undo: Option<BoardInlineUndo>,
    /// Top-level card currently hovered by the pointer in Column Kanban layout (`live_only`).
    pub hovered_card: Option<NodeId>,
    /// Unfolded subtask row currently hovered by the pointer in Column Kanban layout (`live_only`).
    pub hovered_subtask: Option<NodeId>,
    pub hovered_radial_card: Option<NodeId>,
    pub radial_cam: HashMap<String, RadialCamera>,
    pub radial_pan_drag: Option<[f32; 2]>,
    pub radial_throw: crate::map_throw::Throw,
    pub radial_live_pan: Live<[f32; 2]>,
    pub radial_live_zoom: Live<f32>,
    pub radial_scan_rot: Live<f32>,
    pub radial_breathe_scale: Live<f32>,
    pub radial_breathe_rot: Live<f32>,
    pub radial_legend_expanded: HashSet<String>,
}

impl Default for BoardState {
    fn default() -> Self {
        BoardState {
            back: Mode::Source,
            hold: Hold::None,
            layout: RefCell::new(BoardLayout::default()),
            pan_drag: None,
            scroll_x: Rc::new(Cell::new(0.0)),
            col_scroll: Rc::new(RefCell::new(HashMap::new())),
            sel_scroll_offset: Live::new([0.0, 0.0]),
            sel_scroll_opacity: Live::new(1.0),
            card_slot_live: Live::new([0.0; 4]),
            col_slot_live: Live::new([0.0; 4]),
            sel_col_anchor: Rc::new(Cell::new(None)),
            expanded: HashMap::new(),
            folded_cols: HashMap::new(),
            fold_glide: None,
            header_expanded: HashSet::new(),
            note_modes: HashMap::new(),
            pending_reveal: None,
            col_glide: HashMap::new(),
            row_glide: None,
            row_hold: None,
            hide_done: HashSet::new(),
            tag_filter: HashMap::new(),
            tag_order: RefCell::new(HashMap::new()),
            hidden_tags: HashMap::new(),
            hide_untagged: HashSet::new(),
            tag_drag: None,
            tag_slot_live: Live::new([0.0; 4]),
            tag_drag_offset: Live::new([0.0, 0.0]),
            swimlanes: HashSet::new(),
            folded_lanes: HashMap::new(),
            find_card_scrolled: RefCell::new(None),
            board_cache: RefCell::new(None),
            multi_sel: HashSet::new(),
            multi_anchor: None,
            new_column: None,
            new_column_spare: rune::TextEdit::new(""),
            composer: None,
            composer_spare: rune::TextEdit::new(""),
            inline_undo: None,
            hovered_card: None,
            hovered_subtask: None,
            hovered_radial_card: None,
            radial_cam: HashMap::new(),
            radial_pan_drag: None,
            radial_throw: crate::map_throw::Throw::default(),
            radial_live_pan: Live::new([0.0, 0.0]),
            radial_live_zoom: Live::new(1.0),
            radial_scan_rot: Live::new(0.0),
            radial_breathe_scale: Live::new(1.0),
            radial_breathe_rot: Live::new(0.0),
            radial_legend_expanded: HashSet::new(),
        }
    }
}

impl App {
    /// True when the active note is unlocked and declares `kanban-plugin` in front matter.
    pub fn active_is_kanban(&self) -> bool {
        if self.screen != crate::app::Screen::Vault || self.active.is_none() || self.active_locked() {
            return false;
        }
        board::is_kanban_text(self.active_text())
    }

    /// True when Board mode shows an open, unlocked kanban note (or any unlocked note inside a
    /// non-Primary mounted Board view, where the view is chosen on the canvas rather than in front
    /// matter).
    pub fn board_editable(&self) -> bool {
        if self.mode != Mode::Board {
            return false;
        }
        if self.active_view != crate::note_view::ViewId::Primary {
            return self.screen == crate::app::Screen::Vault
                && self.active.is_some()
                && !self.active_locked();
        }
        self.active_is_kanban()
    }

    pub fn board_layout_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> board::Layout {
        if let Some(sp) = view {
            return sp.board_layout(self.text_of(view));
        }
        if let Some(crate::note_view::ViewLayout::Board(l)) = self.active_layout_override {
            return l;
        }
        board::layout_of(self.active_text())
    }

    pub fn board_layout(&self) -> board::Layout {
        self.board_layout_of(None)
    }

    pub fn board_is_radial(&self) -> bool {
        self.board_layout().is_radial()
    }

    pub fn board_set_layout(&mut self, layout: board::Layout, tx: &mut Tx) {
        self.close_layers(tx);
        self.keys_to_note(tx);
        if !self.board_editable() {
            return;
        }
        self.board_clear_drafts();
        self.board_cancel_hold();
        self.board_clear_hover();
        self.board.hovered_radial_card = None;
        self.board.radial_throw.stop();
        self.board.radial_pan_drag = None;
        self.board.radial_live_pan.set([0.0, 0.0]);
        self.board.radial_live_zoom.set(1.0);
        if let Some(rel) = self.active.as_deref() {
            self.board.radial_cam.remove(rel);
        }
        let (t, _) = self.board_model();
        match board::layout_splice(self.active_text(), layout) {
            Ok(s) => self.board_apply(&t, &s, tx),
            Err(Some(msg)) => self.toast(msg, tx),
            Err(None) => {}
        }
    }

    pub fn board_hover_radial_card(&mut self, id: NodeId, inside: bool) {
        if inside {
            self.board.hovered_radial_card = Some(id);
        } else if self.board.hovered_radial_card == Some(id) {
            self.board.hovered_radial_card = None;
        }
    }

    /// Updates the hovered top-level card in Column Kanban layout without triggering a view rebuild.
    pub fn board_hover_card(&mut self, id: NodeId, inside: bool, tx: &mut Tx) {
        if inside {
            self.board.hovered_card = Some(id);
        } else if self.board.hovered_card == Some(id) {
            self.board.hovered_card = None;
        }
        tx.live_only();
    }

    /// Updates the hovered unfolded subtask row in Column Kanban layout without triggering a view rebuild.
    pub fn board_hover_subtask(&mut self, id: NodeId, inside: bool, tx: &mut Tx) {
        if inside {
            self.board.hovered_subtask = Some(id);
        } else if self.board.hovered_subtask == Some(id) {
            self.board.hovered_subtask = None;
        }
        tx.live_only();
    }

    /// Clears tracked pointer hover on Column Kanban cards and subtasks.
    pub fn board_clear_hover(&mut self) {
        self.board.hovered_card = None;
        self.board.hovered_subtask = None;
    }

    /// Deepest currently hovered card/subtask in Column Kanban layout (subtask row wins over its parent card).
    pub fn board_hovered_card(&self) -> Option<NodeId> {
        self.board.hovered_subtask.or(self.board.hovered_card)
    }

    pub fn board_radial_camera_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> RadialCamera {
        self.note_of(view)
            .and_then(|rel| self.board_of(view).radial_cam.get(rel).copied())
            .unwrap_or_default()
    }

    pub fn board_radial_camera(&self) -> RadialCamera {
        self.board_radial_camera_of(None)
    }

    pub fn board_radial_set_camera(&mut self, mut cam: RadialCamera) {
        cam.zoom = cam.zoom.clamp(RADIAL_ZOOM_MIN, RADIAL_ZOOM_MAX);
        {
            let mut l = self.board.layout.borrow_mut();
            let view = l.view;
            let base_scale = l.radial_base_scale.max(0.5);
            let base_center = l.radial_base_center;
            let r_bound = 450.0 * base_scale * cam.zoom;
            let cx_screen = (base_center[0] * cam.zoom + cam.pan[0]).clamp(-r_bound, view[2].max(320.0) + r_bound);
            let cy_screen = (base_center[1] * cam.zoom + cam.pan[1]).clamp(-r_bound, view[3].max(240.0) + r_bound);
            cam.pan = [cx_screen - base_center[0] * cam.zoom, cy_screen - base_center[1] * cam.zoom];
            l.radial_origin = [
                view[0] + cam.pan[0] + l.radial_base_origin[0] * cam.zoom,
                view[1] + cam.pan[1] + l.radial_base_origin[1] * cam.zoom,
            ];
            l.radial_scale = base_scale * cam.zoom;
        }
        self.board.radial_live_pan.set(cam.pan);
        self.board.radial_live_zoom.set(cam.zoom);
        if let Some(rel) = self.active.clone() {
            self.board.radial_cam.insert(rel, cam);
        }
    }

    pub fn board_radial_zoom_about(&mut self, canvas_x: f32, canvas_y: f32, factor: f32, tx: &mut Tx) {
        if !self.board_editable() || !self.board_is_radial() || !factor.is_finite() || factor <= 0.0 {
            return;
        }
        self.board.radial_throw.stop();
        let cam = self.board_radial_camera();
        let nz = (cam.zoom * factor).clamp(RADIAL_ZOOM_MIN, RADIAL_ZOOM_MAX);
        if (nz - cam.zoom).abs() < 1e-5 {
            tx.live_only();
            return;
        }
        let wx = (canvas_x - cam.pan[0]) / cam.zoom;
        let wy = (canvas_y - cam.pan[1]) / cam.zoom;
        let next = RadialCamera {
            pan: [canvas_x - wx * nz, canvas_y - wy * nz],
            zoom: nz,
        };
        let old_pct = (cam.zoom * 100.0).round() as i32;
        let new_pct = (nz * 100.0).round() as i32;
        self.board_radial_set_camera(next);
        if old_pct == new_pct {
            tx.live_only();
        }
    }

    pub fn board_radial_zoom_step(&mut self, factor: f32, tx: &mut Tx) {
        let view = self.board.layout.borrow().view;
        let cx = if view[2] > 1.0 { view[2] * 0.5 } else { 640.0 };
        let cy = if view[3] > 1.0 { view[3] * 0.5 } else { 400.0 };
        self.board_radial_zoom_about(cx, cy, factor, tx);
    }

    pub fn board_radial_zoom_reset(&mut self, _tx: &mut Tx) {
        self.board.radial_throw.stop();
        self.board.radial_pan_drag = None;
        self.board_radial_set_camera(RadialCamera::default());
        if let Some(rel) = self.active.as_deref() {
            self.board.radial_cam.remove(rel);
        }
    }

    pub fn board_radial_wheel(&mut self, e: &rune::WheelEvent, tx: &mut Tx) {
        if !self.board_editable() || !self.board_is_radial() {
            return;
        }
        if e.mods.cmd || e.mods.ctrl {
            self.board_radial_zoom_about(e.x, e.y, 1.0 - e.dy / 200.0, tx);
            return;
        }
        let t = e.time.unwrap_or_else(|| tx.clock());
        let (dx, dy) = if e.mods.shift && e.dx == 0.0 { (e.dy, 0.0) } else { (e.dx, e.dy) };
        if e.phase == rune::GesturePhase::Ended && (dx, dy) == (0.0, 0.0) {
            let v = self.board.layout.borrow().view;
            let extent = [v[2].max(320.0), v[3].max(240.0)];
            if self.board.radial_throw.released(t, tx.clock(), extent, e.mods) {
                tx.wake_after(std::time::Duration::ZERO);
            }
            tx.live_only();
            return;
        }
        if e.precise {
            self.board.radial_throw.moved((dx, dy), e.phase, t);
        } else {
            self.board.radial_throw.stepped();
        }
        let mut cam = self.board_radial_camera();
        cam.pan[0] += dx;
        cam.pan[1] += dy;
        self.board_radial_set_camera(cam);
        tx.live_only();
    }

    pub fn board_radial_magnify(&mut self, e: &rune::MagnifyEvent, tx: &mut Tx) {
        self.board_radial_zoom_about(e.x, e.y, 1.0 + e.delta, tx);
    }

    pub fn board_radial_pan_drag(&mut self, d: &rune::Drag, tx: &mut Tx) {
        if !self.board_editable() || !self.board_is_radial() || !self.layers.is_empty() {
            self.board.radial_pan_drag = None;
            return;
        }
        match d.phase {
            rune::Phase::Down => {
                self.board.radial_throw.stop();
                self.board.radial_pan_drag = Some(self.board_radial_camera().pan);
                tx.live_only();
            }
            rune::Phase::Move => {
                let Some(start) = self.board.radial_pan_drag else { return };
                let z = self.active_view_zoom.max(0.05);
                let mut cam = self.board_radial_camera();
                cam.pan = [start[0] + d.dx / z, start[1] + d.dy / z];
                self.board_radial_set_camera(cam);
                tx.live_only();
            }
            rune::Phase::Up => {
                self.board.radial_pan_drag = None;
                tx.live_only();
            }
        }
    }

    pub fn board_radial_double_click(&mut self, tx: &mut Tx) {
        if !self.board_editable() || !self.layers.is_empty() {
            return;
        }
        let Some(kind) = crate::board_radial::RadialKind::from_layout(self.board_layout()) else {
            return;
        };
        let Some(pt) = tx.press_point() else { return };
        let (r_origin, r_scale, sectors) = {
            let l = self.board.layout.borrow();
            (l.radial_origin, l.radial_scale, l.radial_sectors.clone())
        };
        if r_scale <= 1e-4 {
            return;
        }
        let (t, model) = self.board_model();
        if model.columns.is_empty() {
            return;
        }
        let spec = crate::board_radial::RadialSpec::new(kind, model.columns.len(), sectors.len().max(1));
        let rp = crate::board_radial::view_to_ref([pt.window_x, pt.window_y], r_origin, r_scale);
        let dx = rp[0] - spec.cx;
        let dy = rp[1] - spec.cy;
        let a = dy.atan2(dx);
        let dist = dx.hypot(dy) / spec.wobble(a);
        if dist > spec.rings[0] * 1.08 {
            return;
        }
        let (ring, sector) = spec.cell_at(rp[0], rp[1]);
        let col_heading = model.columns[ring.min(model.columns.len() - 1)].key_id(&t);
        let lane = sectors.get(sector).cloned().flatten();
        self.board_new_card_in_lane(col_heading, lane, tx);
    }

    pub fn board_touchpad_hold(&mut self) {
        self.board.radial_throw.hold(self.now.get());
    }

    /// Borrowed expanded parent card `NodeId`s for `view` (zero allocation on view frames).
    pub fn board_expanded_ref_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> &HashSet<NodeId> {
        static EMPTY: std::sync::OnceLock<HashSet<NodeId>> = std::sync::OnceLock::new();
        self.note_of(view)
            .and_then(|rel| self.board_of(view).expanded.get(rel))
            .unwrap_or_else(|| EMPTY.get_or_init(HashSet::new))
    }

    /// Borrowed expanded parent card `NodeId`s for the active note (zero allocation on view frames).
    pub fn board_expanded_ref(&self) -> &HashSet<NodeId> {
        self.board_expanded_ref_of(None)
    }

    /// Expanded parent card `NodeId`s for the active note (default empty = all folded).
    pub fn board_expanded(&self) -> HashSet<NodeId> {
        self.board_expanded_ref().clone()
    }

    /// True when parent card `id` is currently unfolded on the active note's board.
    pub fn board_is_expanded(&self, id: NodeId) -> bool {
        self.board_expanded_ref().contains(&id)
    }

    /// True when `view`'s H1 preamble Markdown is unfolded (default folded).
    pub fn board_header_expanded_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> bool {
        self.note_of(view)
            .is_some_and(|rel| self.board_of(view).header_expanded.contains(rel))
    }

    /// True when the active board's H1 preamble Markdown is unfolded (default folded).
    pub fn board_header_expanded(&self) -> bool {
        self.board_header_expanded_of(None)
    }

    /// True when `view`'s radial top-right Columns legend card is expanded.
    pub fn board_radial_legend_expanded_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> bool {
        self.note_of(view)
            .is_some_and(|rel| self.board_of(view).radial_legend_expanded.contains(rel))
    }

    /// True when the active radial board's top-right Columns legend card is expanded.
    pub fn board_radial_legend_expanded(&self) -> bool {
        self.board_radial_legend_expanded_of(None)
    }

    /// Sets the active radial board's top-right Columns legend card expanded state explicitly.
    pub fn board_set_radial_legend_expanded(&mut self, expanded: bool) {
        let Some(rel) = self.active.clone() else { return };
        if expanded {
            self.board.radial_legend_expanded.insert(rel);
        } else {
            self.board.radial_legend_expanded.remove(&rel);
        }
    }

    /// Toggles the active radial board's top-right Columns legend card, focusing it while open so
    /// Esc can dismiss it cleanly.
    pub fn board_toggle_radial_legend(&mut self, tx: &mut Tx) {
        let Some(rel) = self.active.clone() else { return };
        let opened = if self.board.radial_legend_expanded.remove(&rel) {
            false
        } else {
            self.board.radial_legend_expanded.insert(rel);
            true
        };
        if opened {
            tx.focus(self.vk("board-radial-legend-toggle"), tx.by_keys());
        } else {
            self.keys_to_note(tx);
        }
        tx.animated();
    }

    /// Toggles the radial board's top-left Header card, focusing it while open so Esc closes it.
    pub fn board_radial_toggle_header(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let opened = if self.board.header_expanded.remove(&rel) {
            false
        } else {
            self.board.header_expanded.insert(rel);
            true
        };
        if opened {
            tx.focus(self.vk("board-title-fold"), tx.by_keys());
        } else {
            self.keys_to_note(tx);
        }
        tx.animated();
    }

    /// Borrowed folded column heading `NodeId`s for `view` (zero allocation on view frames).
    pub fn board_folded_cols_ref_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> &HashSet<NodeId> {
        static EMPTY: std::sync::OnceLock<HashSet<NodeId>> = std::sync::OnceLock::new();
        self.note_of(view)
            .and_then(|rel| self.board_of(view).folded_cols.get(rel))
            .unwrap_or_else(|| EMPTY.get_or_init(HashSet::new))
    }

    /// Borrowed folded column heading `NodeId`s for the active note (zero allocation on view frames).
    pub fn board_folded_cols_ref(&self) -> &HashSet<NodeId> {
        self.board_folded_cols_ref_of(None)
    }

    /// Folded column heading `NodeId`s (drawn as rails) for the active note.
    pub fn board_folded_cols(&self) -> HashSet<NodeId> {
        self.board_folded_cols_ref().clone()
    }

    /// True when column heading `id` is currently folded to a rail in `view`.
    pub fn board_is_col_folded_of(&self, view: Option<&crate::note_view::NoteViewSpec>, id: NodeId) -> bool {
        self.board_folded_cols_ref_of(view).contains(&id)
    }

    /// True when column heading `id` is currently folded to a rail.
    pub fn board_is_col_folded(&self, id: NodeId) -> bool {
        self.board_is_col_folded_of(None, id)
    }

    /// Folds column `id` to a rail in its own place in the row, or opens its rail back into the
    /// column (BRD-033).
    pub fn board_toggle_fold_column(&mut self, id: NodeId, tx: &mut Tx) {
        let fold = !self.board_is_col_folded(id);
        self.board_set_columns_folded(&[id], fold, tx);
    }

    /// A press on a rail: opens the column, or with `Ctrl` or `Shift` adds the rail to the
    /// column selection as a press on a header does (decision 0016).
    pub fn board_click_rail(&mut self, id: NodeId, tx: &mut Tx) {
        let m = tx.mods();
        if m.cmd || m.ctrl || m.shift {
            self.board_click(id, true, false, tx);
            return;
        }
        self.board_clear_drafts();
        self.board_set_columns_folded(&[id], false, tx);
    }

    /// Clips the hosts of `ids` while their frames glide between rail and column, and wakes
    /// when the glide ends to let go. Reduced motion has no glide to clip.
    fn board_start_fold_glide(&mut self, ids: HashSet<NodeId>, tx: &mut Tx) {
        if crate::motion::reduced() {
            self.board.fold_glide = None;
            return;
        }
        // A spring of this response settles well within four of it.
        let secs = f64::from(crate::motion::LAYOUT_GLIDE_SPRING_SECS) * 4.0;
        self.board.fold_glide = Some((ids, self.now.get() + secs));
        tx.animated();
        tx.wake_after(std::time::Duration::from_secs_f64(secs));
    }

    /// Toggles the fold on the active board's H1 header preamble Markdown.
    pub fn board_toggle_header_fold(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        if !self.board.header_expanded.remove(&rel) {
            self.board.header_expanded.insert(rel);
        }
        if self.tx_focused_base(tx) != Some("board-title-fold") {
            self.keys_to_note(tx);
        }
    }

    /// Sets the active board's H1 header preamble fold state explicitly (for Left/Right arrows on
    /// `board-title-fold` without losing keyboard focus).
    pub fn board_set_header_expanded(&mut self, expanded: bool) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        if expanded {
            self.board.header_expanded.insert(rel);
        } else {
            self.board.header_expanded.remove(&rel);
        }
    }

    /// Called when Tab enters the Kanban columns stop (`board-columns`): shows the selection,
    /// or selects the first column's first visible card (else its header or rail).
    pub fn board_focus_columns(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        if let Some(i) = self.board_selected_index(&t) {
            self.board_select(t.nodes[i].id);
            self.board_scroll_to_item(i, &t, tx);
        }
    }

    /// Vertical arrow movement inside open Kanban columns; on a rail it stays put. Clears any
    /// active multi-selection.
    pub fn board_move_sel_v_open(&mut self, dir: isize, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        self.board_clear_multi();
        let t = self.map_tree();
        let model = board::build(&t);
        let radial = self.board_is_radial();
        let expanded = if radial { HashSet::new() } else { self.board_expanded() };
        let folded = if radial { HashSet::new() } else { self.board_folded_cols() };
        let filters = self.board_filters();
        let tag_order = self.board_ordered_tags(&t, &model);
        let lanes = self.board_open_lanes(&t, &model, filters, &tag_order);
        let col_vis = |ci: usize| -> Vec<(usize, usize)> {
            match &lanes {
                Some(ls) => model.columns[ci].visible_cards_in_lanes(&t, &expanded, None, filters, ls),
                None => model.columns[ci].visible_cards_filtered(&t, &expanded, None, filters),
            }
        };
        let Some(cur) = self.board_selected_index(&t) else { return };
        if let Some(ci) = model.find_column(cur) {
            if folded.contains(&model.columns[ci].key_id(&t)) {
                return;
            }
            if dir > 0
                && let Some(&(first, _)) = col_vis(ci).first()
            {
                self.board_select_and_show(first, &t, tx);
            }
            return;
        }
        let Some(ci) = model.find_card_column(cur) else { return };
        let vis = col_vis(ci);
        let Some(pos) = vis.iter().position(|&(n, _)| n == cur) else { return };
        if dir < 0 {
            if pos > 0 {
                self.board_select_and_show(vis[pos - 1].0, &t, tx);
            } else {
                self.board_select_and_show(model.columns[ci].heading, &t, tx);
            }
        } else if pos + 1 < vis.len() {
            self.board_select_and_show(vis[pos + 1].0, &t, tx);
        }
    }

    /// Key handler while the Kanban columns Tab stop (`board-columns`) has focus: Tab / Shift+Tab
    /// passes through to move between major components; arrows walk columns, rails and cards in
    /// row order; other Board shortcuts act on the selected item.
    pub fn board_columns_key(&mut self, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        if ev.key == rune::Key::Tab && !crate::focus::chord(ev) {
            return false;
        }
        if self.layer().is_some() || !self.board_editable() {
            return false;
        }
        if matches!(self.tx_focused_base(tx), Some(NEW_COL_FIELD | COMPOSER_FIELD)) {
            return false;
        }
        if ev.mods == rune::Mods::default() {
            match ev.key {
                rune::Key::Up => {
                    self.board_move_sel_v_open(-1, tx);
                    return true;
                }
                rune::Key::Down => {
                    self.board_move_sel_v_open(1, tx);
                    return true;
                }
                rune::Key::Left => {
                    self.board_move_sel_h(-1, tx);
                    return true;
                }
                rune::Key::Right => {
                    self.board_move_sel_h(1, tx);
                    return true;
                }
                rune::Key::Escape => {
                    if self.board_cancel_new_column(tx) || self.board_close_composer(tx) {
                        return true;
                    }
                    if self.board_clear_multi() {
                        return true;
                    }
                    if !self.esc_takes_notice() {
                        self.keys_to_note(tx);
                    }
                    return true;
                }
                _ => {}
            }
        } else if ev.mods == (rune::Mods { shift: true, ..Default::default() }) {
            match ev.key {
                rune::Key::Up => {
                    self.board_extend_sel_v(-1, tx);
                    return true;
                }
                rune::Key::Down => {
                    self.board_extend_sel_v(1, tx);
                    return true;
                }
                rune::Key::Left => {
                    self.board_extend_sel_h(-1, tx);
                    return true;
                }
                rune::Key::Right => {
                    self.board_extend_sel_h(1, tx);
                    return true;
                }
                _ => {}
            }
        } else if ev.mods.shift && (ev.mods.cmd || ev.mods.ctrl) && !ev.mods.alt && matches!(&ev.key, rune::Key::Text(t) if t == " ") {
            self.board_toggle_select_current();
            return true;
        }
        if crate::focus::chord(ev) {
            return false;
        }
        // Dispatch Board context shortcuts (Enter, Space, f, n, x, e, j/k/h/l, Home/End, etc.).
        if let Some(run) = self
            .keymap
            .lookup(crate::keymap::Ctx::Board, ev)
            .into_iter()
            .find_map(|a| crate::keys::handler(a.id))
        {
            run(self, tx);
            return true;
        }
        false
    }

    /// Combined ephemeral visibility filters for `view`.
    pub fn board_filters_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> board::BoardFilters<'_> {
        let rel = self.note_of(view);
        let board = self.board_of(view);
        board::BoardFilters {
            hide_done: rel.is_some_and(|r| board.hide_done.contains(r)),
            tag_filter: rel.and_then(|r| board.tag_filter.get(r).map(String::as_str)),
            hidden_tags: rel.and_then(|r| board.hidden_tags.get(r)),
            hide_untagged: rel.is_some_and(|r| board.hide_untagged.contains(r)),
        }
    }

    /// Combined ephemeral visibility filters for the active board.
    pub fn board_filters(&self) -> board::BoardFilters<'_> {
        self.board_filters_of(None)
    }

    /// True when `tag` is currently checked/visible in the Tags dropdown for `view`.
    pub fn board_tag_is_visible_of(&self, view: Option<&crate::note_view::NoteViewSpec>, tag: &str) -> bool {
        let Some(rel) = self.note_of(view) else { return true };
        let b = self.board_of(view);
        if let Some(solo) = b.tag_filter.get(rel) {
            return solo.eq_ignore_ascii_case(tag);
        }
        !b.hidden_tags.get(rel).is_some_and(|set| set.contains(&tag.to_ascii_lowercase()))
    }

    /// True when `tag` is currently checked/visible in the Tags dropdown.
    pub fn board_tag_is_visible(&self, tag: &str) -> bool {
        self.board_tag_is_visible_of(None, tag)
    }

    /// True when untagged cards are currently checked/visible in the Tags dropdown for `view`.
    pub fn board_untagged_is_visible_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> bool {
        let Some(rel) = self.note_of(view) else { return true };
        let b = self.board_of(view);
        if b.tag_filter.contains_key(rel) {
            return false;
        }
        !b.hide_untagged.contains(rel)
    }

    /// True when untagged cards are currently checked/visible in the Tags dropdown.
    pub fn board_untagged_is_visible(&self) -> bool {
        self.board_untagged_is_visible_of(None)
    }

    pub fn board_ordered_tags_of(&self, view: Option<&crate::note_view::NoteViewSpec>, t: &map::Tree, model: &Board) -> Vec<String> {
        let current = model.primary_tags(t);
        let Some(rel) = self.note_of(view) else { return current };
        let mut map = self.board_of(view).tag_order.borrow_mut();
        let entry = map.entry(rel.to_string()).or_insert_with(|| current.clone());
        for tg in &current {
            if !entry.iter().any(|existing| existing.eq_ignore_ascii_case(tg)) {
                entry.push(tg.clone());
            }
        }
        let mut present: HashMap<String, String> = current
            .into_iter()
            .map(|tg| (tg.to_ascii_lowercase(), tg))
            .collect();
        let mut out = Vec::with_capacity(present.len());
        for saved in entry.iter() {
            if let Some(orig) = present.remove(&saved.to_ascii_lowercase()) {
                out.push(orig);
            }
        }
        out
    }

    /// Returns the active note's ordered list of current primary board tags, capturing and locking
    /// their order on first show so moving cards between columns does not reorder swimlanes.
    /// Newly added tags are appended to the end without disturbing existing order.
    pub fn board_ordered_tags(&self, t: &map::Tree, model: &Board) -> Vec<String> {
        self.board_ordered_tags_of(None, t, model)
    }

    /// True when cross-board horizontal swimlanes by `#tag` are enabled on `view`.
    pub fn board_swimlanes_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> bool {
        self.note_of(view).is_some_and(|rel| self.board_of(view).swimlanes.contains(rel))
    }

    /// True when cross-board horizontal swimlanes by `#tag` are enabled on the current board.
    pub fn board_swimlanes(&self) -> bool {
        self.board_swimlanes_of(None)
    }

    /// Borrowed folded swimlane keys for `view` (zero allocation on view frames).
    pub fn board_folded_lanes_ref_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> &HashSet<String> {
        static EMPTY: std::sync::OnceLock<HashSet<String>> = std::sync::OnceLock::new();
        self.note_of(view)
            .and_then(|rel| self.board_of(view).folded_lanes.get(rel))
            .unwrap_or_else(|| EMPTY.get_or_init(HashSet::new))
    }

    /// Borrowed folded swimlane keys for the active note (zero allocation on view frames).
    pub fn board_folded_lanes_ref(&self) -> &HashSet<String> {
        self.board_folded_lanes_ref_of(None)
    }

    /// True when swimlane `lane_key` is currently folded on the active board.
    pub fn board_lane_folded(&self, lane_key: &str) -> bool {
        self.board_folded_lanes_ref().contains(lane_key)
    }

    /// Toggles folding of horizontal swimlane `lane_key` (mirroring top board header fold).
    pub fn board_toggle_lane_fold(&mut self, lane_key: &str, tx: &mut Tx) {
        let now_folded = !self.board_lane_folded(lane_key);
        self.board_set_lane_folded(lane_key, now_folded, tx);
    }

    /// Explicitly sets horizontal swimlane `lane_key`'s folded state (`true` = folded, `false` = open).
    pub fn board_set_lane_folded(&mut self, lane_key: &str, folded: bool, tx: &mut Tx) {
        let Some(rel) = self.active.clone() else { return };
        let set = self.board.folded_lanes.entry(rel).or_default();
        let changed = if folded {
            set.insert(lane_key.to_string())
        } else {
            set.remove(lane_key)
        };
        if !changed {
            return;
        }
        self.board_clear_lane_layout();
        if folded {
            // If the selected card lives inside the newly folded swimlane, step selection to its
            // column header so selection is never left on a hidden card.
            let t = self.map_tree();
            let model = board::build(&t);
            if let Some(cur) = self.board_selected_index(&t)
                && let Some(ci) = model.find_card_column(cur)
                && let Some(card) = model.card(cur)
            {
                let cur_lane_key = match card.primary_tag(&t) {
                    Some(pt) => format!("tag:{}", pt.to_ascii_lowercase()),
                    None => "untagged".to_string(),
                };
                if cur_lane_key == lane_key {
                    self.board_select(model.columns[ci].key_id(&t));
                }
            }
        }
        let fold_key = format!("board-lane-fold:{lane_key}");
        if self.tx_focused_base(tx) != Some(fold_key.as_str()) {
            self.keys_to_note(tx);
        }
    }

    /// Open (non-folded) swimlanes for keyboard navigation when swimlanes are enabled.
    fn board_open_lanes(&self, t: &map::Tree, model: &board::Board, filters: board::BoardFilters<'_>, tag_order: &[String]) -> Option<Vec<board::Swimlane>> {
        if self.board_is_radial() || !self.board_swimlanes() {
            return None;
        }
        let folded_lanes = self.board_folded_lanes_ref();
        let ls: Vec<board::Swimlane> = model
            .swimlanes(t, filters, tag_order)
            .into_iter()
            .filter(|l| !folded_lanes.contains(&l.key()))
            .collect();
        Some(ls)
    }

    /// Clears any in-progress tag row drag and its sliding dropzone rect.
    pub(crate) fn board_clear_tag_drag(&mut self) {
        self.board.tag_drag = None;
        self.board.tag_drag_offset.set([0.0, 0.0]);
        self.board.layout.borrow_mut().tag_slot_rel = None;
    }

    /// The top bar's Tags menu (`MenuOf::BoardTags`) is open.
    pub fn board_tags_menu_open(&self) -> bool {
        self.menu().is_some_and(|m| matches!(m.of, MenuOf::BoardTags))
    }

    /// Opens the top bar's Tags menu under `board-tags-btn`, or closes it when open. It is a
    /// menu layer, so it takes the keyboard as it opens and gives it back as it closes.
    pub fn board_toggle_tags_menu(&mut self, tx: &mut Tx) {
        if self.board_tags_menu_open() {
            self.close_layer(tx);
            return;
        }
        if !self.board_editable() {
            return;
        }
        // The title bar stays live over a drawer: the drawer closes rather than holding the menu.
        self.close_layers(tx);
        self.board_clear_tag_drag();
        let raw_at = {
            let mut l = self.board.layout.borrow_mut();
            l.tag_rows.clear();
            let [x, y, w, h] = l.tags_btn;
            (x + w, y + h)
        };
        let at = self.view_layout_point_to_window(raw_at);
        self.open_menu(MenuOf::BoardTags, at, tx);
    }

    /// Records the window rect of `board-tags-btn` and keeps the open Tags menu anchored under
    /// its bottom-right corner.
    pub fn board_tags_btn_laid_out(&mut self, r: [f32; 4], tx: &mut Tx) {
        self.board.layout.borrow_mut().tags_btn = r;
        let at = self.view_layout_point_to_window((r[0] + r[2], r[1] + r[3]));
        match self.menu_mut().filter(|m| matches!(m.of, MenuOf::BoardTags)) {
            Some(m) if (m.at.0 - at.0).abs() > 0.5 || (m.at.1 - at.1).abs() > 0.5 => m.at = at,
            _ => tx.live_only(),
        }
    }

    /// Records the reorderable tag rows container's window origin for local drop-slot coordinates.
    pub fn board_tags_list_laid_out(&self, r: [f32; 4], tx: &mut Tx) {
        self.board.layout.borrow_mut().tag_list_origin = [r[0], r[1]];
        tx.live_only();
    }

    /// Records a tag row's window rect inside `board-tags-menu` for drag-to-reorder.
    pub fn board_tag_row_laid_out(&self, tag: &str, r: [f32; 4], tx: &mut Tx) {
        self.board.layout.borrow_mut().tag_rows.insert(tag.to_ascii_lowercase(), r);
        tx.live_only();
    }

    /// Records the active tag drop slot spacer's list-local rect, updating the smoothed `Live`
    /// rect with zero view commits so `board-tag-slot` glides smoothly between tag positions.
    pub fn board_tag_slot_laid_out(&self, r: [f32; 4], tx: &mut Tx) {
        let mut l = self.board.layout.borrow_mut();
        let rel = [r[0] - l.tag_list_origin[0], r[1] - l.tag_list_origin[1], r[2], r[3]];
        l.tag_slot_rel = Some(rel);
        drop(l);
        self.board.tag_slot_live.set(rel);
        tx.live_only();
    }

    fn board_clear_lane_layout(&self) {
        let mut l = self.board.layout.borrow_mut();
        l.cards.clear();
        l.card_rel.clear();
        l.card_scroll.clear();
        l.lane_cells.clear();
    }

    /// Converts an active solo `tag_filter` into explicit `hidden_tags` + `hide_untagged` when the
    /// user toggles an individual tag checkbox inside the Tags dropdown.
    fn board_materialize_solo_tag_filter(&mut self, rel: &str) {
        let Some(solo) = self.board.tag_filter.remove(rel) else { return };
        let (t, model) = self.board_model();
        let all = self.board_ordered_tags(&t, &model);
        let hidden = self.board.hidden_tags.entry(rel.to_string()).or_default();
        hidden.clear();
        for tg in all {
            if !tg.eq_ignore_ascii_case(&solo) {
                hidden.insert(tg.to_ascii_lowercase());
            }
        }
        self.board.hide_untagged.insert(rel.to_string());
    }

    /// Toggles visibility of `tag` from the Tags dropdown (controls both displayed cards and
    /// swimlanes).
    pub fn board_toggle_tag_visible(&mut self, tag: &str) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        self.board_materialize_solo_tag_filter(&rel);
        let key = tag.to_ascii_lowercase();
        let set = self.board.hidden_tags.entry(rel).or_default();
        if !set.remove(&key) {
            set.insert(key);
        }
        self.board_clear_lane_layout();
        self.board_ensure_selection();
    }

    /// Toggles visibility of untagged cards from the Tags dropdown.
    pub fn board_toggle_untagged_visible(&mut self) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        self.board_materialize_solo_tag_filter(&rel);
        if !self.board.hide_untagged.remove(&rel) {
            self.board.hide_untagged.insert(rel);
        }
        self.board_clear_lane_layout();
        self.board_ensure_selection();
    }

    /// Clears tag-only visibility filters (from "Show all" inside the Tags dropdown).
    pub fn board_reset_tag_filters(&mut self) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let a = self.board.tag_filter.remove(&rel).is_some();
        let b = self.board.hidden_tags.remove(&rel).is_some_and(|s| !s.is_empty());
        let c = self.board.hide_untagged.remove(&rel);
        if a || b || c {
            self.board_clear_lane_layout();
            self.board_ensure_selection();
        }
    }

    /// Moves `tag` up (`dir = -1`) or down (`dir = 1`) in the active note's locked tag order.
    pub fn board_move_tag_order(&mut self, tag: &str, dir: isize) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let ordered = self.board_ordered_tags(&t, &model);
        let Some(pos) = ordered.iter().position(|x| x.eq_ignore_ascii_case(tag)) else { return };
        let Some(target) = pos.checked_add_signed(dir) else { return };
        if target >= ordered.len() {
            return;
        }
        self.board_reorder_tag_to(tag, target);
    }

    /// Moves `tag` to `target_idx` within the currently present ordered tags for the active note.
    pub fn board_reorder_tag_to(&mut self, tag: &str, target_idx: usize) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let (t, model) = self.board_model();
        let mut ordered = self.board_ordered_tags(&t, &model);
        let Some(from_idx) = ordered.iter().position(|x| x.eq_ignore_ascii_case(tag)) else { return };
        let to_idx = target_idx.min(ordered.len().saturating_sub(1));
        if from_idx == to_idx {
            return;
        }
        let moved = ordered.remove(from_idx);
        ordered.insert(to_idx, moved);
        {
            let mut map = self.board.tag_order.borrow_mut();
            let saved = map.entry(rel).or_default();
            // Keep any currently absent historical tags after the active reordered list.
            let mut next = ordered;
            for old in saved.iter() {
                if !next.iter().any(|x| x.eq_ignore_ascii_case(old)) {
                    next.push(old.clone());
                }
            }
            *saved = next;
        }
        self.board_clear_lane_layout();
        self.board_ensure_selection();
    }

    /// Vertical drag-to-reorder handler on a tag row inside `board-tags-menu`, driving an animated
    /// sliding dropzone (`board-tag-slot`) and lifted row overlay while sibling rows glide clear.
    pub fn board_tag_row_drag(&mut self, tag: &str, d: &Drag, tx: &mut Tx) {
        if !self.board_editable() || !self.board_tags_menu_open() {
            return;
        }
        let wy = d.window_point()[1];
        match d.phase {
            Phase::Down => {
                let (t, model) = self.board_model();
                let ordered = self.board_ordered_tags(&t, &model);
                let Some(from_idx) = ordered.iter().position(|x| x.eq_ignore_ascii_case(tag)) else {
                    tx.live_only();
                    return;
                };
                let (grab_y, row_w, row_h) = {
                    let l = self.board.layout.borrow();
                    if let Some(&r) = l.tag_rows.get(&tag.to_ascii_lowercase()) {
                        ((wy - r[1]).clamp(0.0, r[3]), r[2], r[3])
                    } else {
                        (15.0, 244.0, 30.0)
                    }
                };
                self.board.tag_drag = Some(TagDrag {
                    tag: tag.to_string(),
                    from_idx,
                    target_idx: from_idx,
                    start_y: wy,
                    grab_y,
                    row_w,
                    row_h,
                    moved: false,
                });
                self.board.tag_drag_offset.set([0.0, 0.0]);
                tx.live_only();
            }
            Phase::Move => {
                let Some(ref mut td) = self.board.tag_drag else { return };
                if !td.tag.eq_ignore_ascii_case(tag) {
                    return;
                }
                let just_started = if !td.moved {
                    if (wy - td.start_y).abs() <= 4.0 {
                        tx.live_only();
                        return;
                    }
                    td.moved = true;
                    true
                } else {
                    false
                };
                let start_y = td.start_y;
                let prev_target = td.target_idx;
                let row_w = td.row_w;
                let row_h = td.row_h;
                let grab_y = td.grab_y;
                let (t, model) = self.board_model();
                let ordered = self.board_ordered_tags(&t, &model);
                let rest: Vec<&String> = ordered.iter().filter(|x| !x.eq_ignore_ascii_case(tag)).collect();
                let (next_idx, list_origin, total_h) = {
                    let mut l = self.board.layout.borrow_mut();
                    let origin = l.tag_list_origin;
                    if just_started {
                        let seed = l
                            .tag_rows
                            .get(&tag.to_ascii_lowercase())
                            .map(|r| [r[0] - origin[0], r[1] - origin[1], r[2], r[3]])
                            .unwrap_or([0.0, (start_y - grab_y - origin[1]).max(0.0), row_w, row_h]);
                        l.tag_slot_rel = Some(seed);
                        self.board.tag_slot_live.set(seed);
                    }
                    let mut idx = 0usize;
                    for (k, tg) in rest.iter().enumerate() {
                        if let Some(&r) = l.tag_rows.get(&tg.to_ascii_lowercase()) {
                            let mid = r[1] + r[3] * 0.5;
                            if wy > mid {
                                idx = k + 1;
                            }
                        }
                    }
                    let max_y = (ordered.len() as f32) * (row_h + 1.0);
                    (idx.min(rest.len()), origin, max_y)
                };
                let base_y = start_y - grab_y - list_origin[1];
                let min_dy = -base_y;
                let max_dy = (total_h - row_h - base_y).max(min_dy);
                self.board.tag_drag_offset.set([0.0, (wy - start_y).clamp(min_dy, max_dy)]);
                if let Some(ref mut td) = self.board.tag_drag {
                    td.target_idx = next_idx;
                }
                if !(just_started || next_idx != prev_target) {
                    tx.live_only();
                }
            }
            Phase::Up => {
                let finished = self.board.tag_drag.take();
                self.board.tag_drag_offset.set([0.0, 0.0]);
                self.board.layout.borrow_mut().tag_slot_rel = None;
                if let Some(td) = finished
                    && td.moved
                    && td.target_idx != td.from_idx
                {
                    self.board_reorder_tag_to(&td.tag, td.target_idx);
                }
            }
        }
    }

    /// Toggles cross-board horizontal swimlanes by `#tag` on the active board.
    pub fn board_toggle_swimlanes(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        self.board_clear_drafts();
        self.board_clear_hover();
        let Some(rel) = self.active.clone() else { return };
        if !self.board.swimlanes.remove(&rel) {
            self.board.swimlanes.insert(rel);
        }
        {
            let mut l = self.board.layout.borrow_mut();
            l.cards.clear();
            l.card_rel.clear();
            l.card_scroll.clear();
            l.heads.clear();
            l.head_rel.clear();
            l.col_views.clear();
            l.col_content_h.clear();
            l.lane_cells.clear();
        }
        self.board.col_scroll.borrow_mut().clear();
        self.board.col_glide.clear();
        self.board_ensure_selection();
        self.keys_to_note(tx);
    }

    /// Records a swimlane cell's window rect for drag-drop targeting in swimlane mode.
    pub fn board_lane_cell_laid_out(&self, col_idx: usize, lane_tag: Option<String>, r: [f32; 4], tx: &mut Tx) {
        let mut l = self.board.layout.borrow_mut();
        if let Some(entry) = l.lane_cells.iter_mut().find(|(ci, tg, _)| *ci == col_idx && *tg == lane_tag) {
            entry.2 = r;
        } else {
            l.lane_cells.push((col_idx, lane_tag, r));
        }
        tx.live_only();
    }

    /// Toggles the ephemeral "Hide done" filter for the active board.
    pub fn board_toggle_hide_done(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        self.board_clear_drafts();
        self.board_clear_hover();
        let Some(rel) = self.active.clone() else { return };
        if !self.board.hide_done.remove(&rel) {
            self.board.hide_done.insert(rel);
        }
        self.board_ensure_selection();
        self.keys_to_note(tx);
    }

    /// Toggles an ephemeral `#tag` solo filter for the active board (clicking the active tag clears it).
    pub fn board_toggle_tag_filter(&mut self, tag: &str, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        self.board.hidden_tags.remove(&rel);
        self.board.hide_untagged.remove(&rel);
        if self.board.tag_filter.get(&rel).is_some_and(|cur| cur.eq_ignore_ascii_case(tag)) {
            self.board.tag_filter.remove(&rel);
        } else {
            self.board.tag_filter.insert(rel, tag.to_string());
        }
        self.board_clear_lane_layout();
        self.board_ensure_selection();
        self.keys_to_note(tx);
    }

    /// Clears all ephemeral filters on the active board, returning true if anything changed.
    pub fn board_clear_filters(&mut self, tx: &mut Tx) -> bool {
        let Some(rel) = self.active.clone() else { return false };
        let a = self.board.hide_done.remove(&rel);
        let b = self.board.tag_filter.remove(&rel).is_some();
        let c = self.board.hidden_tags.remove(&rel).is_some_and(|s| !s.is_empty());
        let d = self.board.hide_untagged.remove(&rel);
        if a || b || c || d {
            self.board_clear_lane_layout();
            self.board_ensure_selection();
            self.keys_to_note(tx);
            true
        } else {
            false
        }
    }

    /// Scrolls a card's temporary 3-line Find viewport (`board-card-scroll:{id}`) once when a new
    /// current Find match lands inside an overflowing card.
    pub fn board_card_find_scroll_laid_out(&self, id: NodeId, match_k: usize, q: &str, target_y: f32, tx: &mut Tx) {
        let mut last = self.board.find_card_scrolled.borrow_mut();
        let same = last.as_ref().is_some_and(|(lid, lk, lq)| *lid == id && *lk == match_k && lq == q);
        if !same {
            *last = Some((id, match_k, q.to_string()));
            let key = self.vk(&format!("board-card-scroll:{id}"));
            if crate::motion::reduced() {
                tx.scroll_to_instant(key, 0.0, target_y);
            } else {
                tx.animated();
                tx.scroll_to(key, 0.0, target_y);
            }
        }
        tx.live_only();
    }

    /// Returns the cached task-only board projection for `view`.
    pub fn board_model_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> (Rc<map::Tree>, Rc<Board>) {
        let t = self.map_tree_of(view);
        let board = self.board_of(view);
        if let Some((cached_t, cached_b)) = board.board_cache.borrow().as_ref()
            && Rc::ptr_eq(cached_t, &t)
        {
            return (t, cached_b.clone());
        }
        let b = Rc::new(board::build(&t));
        *board.board_cache.borrow_mut() = Some((t.clone(), b.clone()));
        (t, b)
    }

    /// Returns the cached task-only board projection for the current `map::Tree`.
    pub fn board_model(&self) -> (Rc<map::Tree>, Rc<Board>) {
        self.board_model_of(None)
    }

    /// Records the user's explicit mode choice for the active note so future switches respect it.
    pub(crate) fn record_note_mode(&mut self, mode: Mode) {
        if let Some(rel) = self.active.clone() {
            self.board.note_modes.insert(rel, mode);
        }
    }

    /// Leaves Board mode cleanly if the active note is no longer eligible for Kanban (locked,
    /// missing `kanban-plugin`, or switched to a non-kanban note).
    pub(crate) fn board_enforce_kanban(&mut self, tx: Option<&mut Tx>) {
        if self.active_view != crate::note_view::ViewId::Primary {
            return;
        }
        if self.mode == Mode::Board && !self.active_is_kanban() {
            self.board_cancel_hold();
            self.board_clear_drafts();
            self.board_clear_hover();
            self.board.pan_drag = None;
            self.board_clear_tag_drag();
            let back = match self.board.back {
                Mode::Preview => Mode::Preview,
                _ => Mode::Source,
            };
            self.mode = back;
            self.mode_source = crate::motion::InputSource::Keyboard;
            if let Some(tx) = tx {
                if self.sheet().is_some_and(|sh| sh.card.is_some()) {
                    self.close_layer(tx);
                }
                self.keys_to_note(tx);
            } else if self.sheet().is_some_and(|sh| sh.card.is_some()) {
                self.layers.clear();
            }
        }
    }

    /// Syncs `App::mode` when opening or switching to the active note:
    /// - Non-kanban notes can never stay in Board mode (fall back to `board.back`).
    /// - Kanban notes with no saved mode state automatically enter Board mode.
    /// - Kanban notes with an explicit mode state restore that mode.
    pub(crate) fn sync_mode_for_active_note(&mut self, force_source: bool, has_explicit_state: bool, tx: Option<&mut Tx>) {
        self.board_clear_hover();
        let Some(rel) = self.active.clone() else { return };
        if force_source {
            self.board.note_modes.insert(rel, Mode::Source);
            return;
        }
        if !self.active_is_kanban() {
            self.board_enforce_kanban(tx);
            return;
        }
        if let Some(&chosen) = self.board.note_modes.get(&rel) {
            if chosen != self.mode {
                if let Some(tx) = tx {
                    self.show_mode_inner(chosen, false, tx);
                    self.mode_source = crate::motion::InputSource::Keyboard;
                } else {
                    self.mode = chosen;
                    self.mode_source = crate::motion::InputSource::Keyboard;
                    if chosen == Mode::Board {
                        self.board_ensure_selection();
                    }
                }
            }
        } else if !has_explicit_state {
            // Kanban note with no saved mode state: enter Board mode automatically.
            if self.mode != Mode::Board {
                if let Some(tx) = tx {
                    self.enter_board(tx);
                    self.mode_source = crate::motion::InputSource::Keyboard;
                } else {
                    if matches!(self.mode, Mode::Source | Mode::Preview) {
                        self.board.back = self.mode;
                    }
                    self.mode = Mode::Board;
                    self.mode_source = crate::motion::InputSource::Keyboard;
                    self.board_ensure_selection();
                }
            }
        } else {
            self.board.note_modes.insert(rel, self.mode);
        }
    }

    /// Enters Board mode, keeping selection synced with Map/Source/Preview (BRD-024).
    pub fn enter_board(&mut self, tx: &mut Tx) {
        if self.mode == Mode::Board || !self.active_is_kanban() {
            return;
        }
        tx.clear_text_selection();
        let from = self.mode;
        self.board.back = match from {
            Mode::Source | Mode::Edit | Mode::Preview => from,
            Mode::Map => match self.map.back {
                Mode::Preview => Mode::Preview,
                Mode::Edit => Mode::Edit,
                _ => Mode::Source,
            },
            Mode::Board => self.board.back,
        };
        let line = if !self.active_locked() && matches!(from, Mode::Source | Mode::Edit | Mode::Preview) {
            Some(self.current_source_line())
        } else {
            None
        };
        self.mode_source = crate::motion::InputSource::from_tx(tx);
        self.mode = Mode::Board;
        self.board_cancel_hold();
        self.board_clear_drafts();
        self.board_clear_hover();
        self.board.pan_drag = None;
        self.close_find(tx);
        self.keys_to_note(tx);
        let (t, b) = self.board_model();
        let expanded = self.board_expanded();
        if let Some(l) = line {
            let at = t.at_line(l);
            if let Some(item) = board::item_of(&t, &b, &expanded, at).or_else(|| board::default_selection(&b))
                && let Some(v) = self.map_view_mut()
            {
                v.selected = t.nodes[item].id;
            }
        } else {
            self.board_ensure_selection();
        }
    }

    /// Leaves Board mode for `to`, keeping the selected node's line (BRD-024).
    pub fn leave_board(&mut self, to: Mode, tx: &mut Tx) {
        if self.mode != Mode::Board || to == Mode::Board {
            return;
        }
        self.board_cancel_hold();
        self.board_clear_drafts();
        self.board_clear_hover();
        self.board.pan_drag = None;
        self.board_clear_tag_drag();
        let line = if self.active_locked() {
            0
        } else {
            let t = self.map_tree();
            let sel = self.board_selected_index(&t).unwrap_or(map::ROOT);
            t.nodes[sel].own.start
        };
        if to == Mode::Map {
            self.board_ensure_selection();
            self.enter_map(tx);
            return;
        }
        self.mode_source = crate::motion::InputSource::from_tx(tx);
        self.mode = to;
        if to == Mode::Source {
            self.source_jump(line, tx);
        } else if to == Mode::Edit {
            self.wysiwym_enter_at(line, None, tx);
        } else {
            self.land_preview_at_line(line, tx);
        }
    }

    /// Remaps all per-note Board state when a note or folder is renamed from `from` to `to`.
    pub(crate) fn board_remap_path(&mut self, from: &str, to: &str) {
        if let Some(v) = self.board.expanded.remove(from) {
            self.board.expanded.insert(to.to_string(), v);
        }
        if let Some(v) = self.board.folded_cols.remove(from) {
            self.board.folded_cols.insert(to.to_string(), v);
        }
        if self.board.header_expanded.remove(from) {
            self.board.header_expanded.insert(to.to_string());
        }
        if self.board.radial_legend_expanded.remove(from) {
            self.board.radial_legend_expanded.insert(to.to_string());
        }
        if let Some(v) = self.board.folded_lanes.remove(from) {
            self.board.folded_lanes.insert(to.to_string(), v);
        }
        if let Some(v) = self.board.note_modes.remove(from) {
            self.board.note_modes.insert(to.to_string(), v);
        }
        if self.board.hide_done.remove(from) {
            self.board.hide_done.insert(to.to_string());
        }
        if let Some(v) = self.board.tag_filter.remove(from) {
            self.board.tag_filter.insert(to.to_string(), v);
        }
        if let Some(v) = self.board.tag_order.borrow_mut().remove(from) {
            self.board.tag_order.borrow_mut().insert(to.to_string(), v);
        }
        if let Some(v) = self.board.hidden_tags.remove(from) {
            self.board.hidden_tags.insert(to.to_string(), v);
        }
        if self.board.hide_untagged.remove(from) {
            self.board.hide_untagged.insert(to.to_string());
        }
        if self.board.swimlanes.remove(from) {
            self.board.swimlanes.insert(to.to_string());
        }
    }

    /// Selected board item index in `t`, reading `MapView::selected` and projecting any hidden or
    /// nested node to its deepest visible card/column heading (including folded columns), falling
    /// back to the first visible item.
    /// Resolves `MapView::selected` to the currently selected board item index for `view`.
    pub fn board_selected_index_of(&self, view: Option<&crate::note_view::NoteViewSpec>, t: &map::Tree) -> Option<usize> {
        let b = board::build(t);
        let radial = self.board_layout_of(view).is_radial();
        let expanded = if radial { HashSet::new() } else { self.board_expanded_ref_of(view).clone() };
        let folded = if radial { HashSet::new() } else { self.board_folded_cols_ref_of(view).clone() };
        let filters = self.board_filters_of(view);
        let is_open_col = |ci: usize| !folded.contains(&b.columns[ci].key_id(t));
        if let Some(v) = self.map_view_of(view)
            && let Some(i) = t.find(v.selected)
            && let Some(item) = board::item_of(t, &b, &expanded, i)
        {
            if b.find_column(item).is_some() {
                return Some(item);
            }
            if let Some(ci) = b.find_card_column(item) {
                if !is_open_col(ci) {
                    return Some(b.columns[ci].heading);
                }
                if b.card(item).is_some_and(|c| c.matches_filters(t, filters)) {
                    return Some(item);
                }
            }
        }
        for (ci, col) in b.columns.iter().enumerate() {
            if !is_open_col(ci) {
                continue;
            }
            if let Some(&(first, _)) = col.visible_cards_filtered(t, &expanded, None, filters).first() {
                return Some(first);
            }
            return Some(col.heading);
        }
        b.columns.first().map(|c| c.heading)
    }

    pub fn board_selected_index(&self, t: &map::Tree) -> Option<usize> {
        self.board_selected_index_of(None, t)
    }

    /// Selected board item's `NodeId` for `view`, if the board has any selectable card or column header.
    pub fn board_selected_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<NodeId> {
        let t = self.map_tree_of(view);
        self.board_selected_index_of(view, &t).map(|i| t.nodes[i].id)
    }

    /// Selected board item's `NodeId`, if the board has any selectable card or column header.
    pub fn board_selected(&self) -> Option<NodeId> {
        self.board_selected_of(None)
    }

    /// Ensures `MapView::selected` points to a valid board item when entering or editing.
    pub fn board_ensure_selection(&mut self) {
        let t = self.map_tree();
        let wanted = self.board_selected_index(&t).map(|i| t.nodes[i].id);
        if let Some(id) = wanted
            && let Some(v) = self.map_view_mut()
        {
            v.selected = id;
        }
    }

    /// Selects a card or column header by its `NodeId` without stealing focus (BRD-012, BRD-024).
    pub fn board_select(&mut self, id: NodeId) {
        if let Hold::Settling { from_drag: false, what, .. } = self.board.hold
            && matches!(what, crate::board_drag::Held::Card(cid) if cid != id)
        {
            self.board.hold = Hold::None;
        }
        if let Some(v) = self.map_view_mut() {
            v.selected = id;
        }
    }

    /// Expands all ancestor cards of task card `i` so it is visible on the board.
    pub fn board_expand_ancestors(&mut self, i: usize, t: &map::Tree, model: &Board) {
        let Some(rel) = self.active.clone() else { return };
        let anc = board::ancestors_to_expand(t, model, i);
        if !anc.is_empty() {
            self.board.expanded.entry(rel).or_default().extend(anc);
        }
    }

    /// Toggles the folding handle on task card `id` (revealing or hiding its subtasks as checklist rows).
    pub fn board_toggle_fold(&mut self, id: NodeId, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let t = self.map_tree();
        let model = board::build(&t);
        let Some(i) = t.find(id) else { return };
        let Some(card) = model.card(i) else { return };
        if card.subtasks.is_empty() {
            return;
        }
        let set = self.board.expanded.entry(rel).or_default();
        if !set.remove(&id) {
            set.insert(id);
        }
        self.board_select(id);
        self.keys_to_note(tx);
    }

    /// `f` (`board.toggle-fold`): toggles subtask folding on the selected task card(s), or
    /// folds/unfolds the selected column header(s).
    pub fn board_toggle_selected_fold(&mut self, tx: &mut Tx) {
        if !self.board_editable() || self.board_is_radial() {
            return;
        }
        let (t, model) = self.board_model();
        let ids = self.board_fold_targets(&t, &model);
        if !ids.is_empty() {
            let any_open = ids.iter().any(|&id| !self.board_is_col_folded(id));
            self.board_set_columns_folded(&ids, any_open, tx);
            return;
        }
        let cards = self.board_selected_cards(&t, &model);
        let foldable: Vec<NodeId> = cards
            .into_iter()
            .filter(|&i| model.card(i).is_some_and(|c| !c.subtasks.is_empty()))
            .map(|i| t.nodes[i].id)
            .collect();
        if foldable.is_empty() {
            return;
        }
        let expand = foldable.iter().any(|&id| !self.board_expanded_ref().contains(&id));
        if let Some(rel) = self.active.clone() {
            let set = self.board.expanded.entry(rel).or_default();
            for id in foldable {
                if expand {
                    set.insert(id);
                } else {
                    set.remove(&id);
                }
            }
        }
        self.keys_to_note(tx);
    }

    /// `[` (`board.fold`) / `]` (`board.unfold`): explicitly folds (`fold = true`) or unfolds
    /// (`fold = false`) the selected column header(s) or task card(s)' subtasks.
    pub fn board_set_selected_fold(&mut self, fold: bool, tx: &mut Tx) {
        if !self.board_editable() || self.board_is_radial() {
            return;
        }
        let (t, model) = self.board_model();
        let ids = self.board_fold_targets(&t, &model);
        if !ids.is_empty() {
            self.board_set_columns_folded(&ids, fold, tx);
            return;
        }
        let cards = self.board_selected_cards(&t, &model);
        let foldable: Vec<NodeId> = cards
            .into_iter()
            .filter(|&i| model.card(i).is_some_and(|c| !c.subtasks.is_empty()))
            .map(|i| t.nodes[i].id)
            .collect();
        if foldable.is_empty() {
            return;
        }
        let mut changed = false;
        if let Some(rel) = self.active.clone() {
            let set = self.board.expanded.entry(rel).or_default();
            for id in foldable {
                if fold {
                    changed |= set.remove(&id);
                } else {
                    changed |= set.insert(id);
                }
            }
        }
        if changed {
            self.keys_to_note(tx);
        }
    }

    /// The columns `[`, `]` and `f` act on: the selected columns, else the focused header or
    /// rail, even while cards are marked.
    fn board_fold_targets(&self, t: &map::Tree, model: &Board) -> Vec<NodeId> {
        let mut cols = self.board_selected_columns(t, model);
        if cols.is_empty()
            && let Some(cur) = self.board_selected_index(t)
            && model.find_column(cur).is_some()
        {
            cols.push(cur);
        }
        cols.into_iter().map(|i| t.nodes[i].id).collect()
    }

    /// Folds the columns `ids` to rails in their own places in the row, or opens them back
    /// (BRD-033, decision 0016). Each changed column's frame glides between its two widths with
    /// the columns beside it. A fold keeps the selection on the column (a card in it projects
    /// to its rail); an unfold selects the first column opened and shows it.
    pub fn board_set_columns_folded(&mut self, ids: &[NodeId], fold: bool, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let changed: Vec<NodeId> = ids.iter().copied().filter(|&id| self.board_is_col_folded(id) != fold).collect();
        let Some(&first) = changed.first() else { return };
        let reduced = crate::motion::reduced();
        let col_w = crate::page::r(self.settings().size as f32 * 20.0);
        let set = self.board.folded_cols.entry(rel).or_default();
        let mut l = self.board.layout.borrow_mut();
        for &id in &changed {
            if fold {
                set.insert(id);
            } else {
                set.remove(&id);
            }
            // The column's rect changes shape; its header's stays until the rail or header
            // reports, so the selection glides from one to the other. Under reduced motion
            // nothing glides: an opening column's rect and header are known now (the rail's
            // place at the column's width), and a rail's height is not, so the outline waits
            // for it rather than showing a frame at the header it left.
            match l.cols.remove(&id) {
                Some(r) if reduced && !fold => {
                    l.cols.insert(id, [r[0], r[1], col_w, r[3]]);
                    l.row_w += col_w - r[2];
                    let [ox, oy] = l.row_origin;
                    let pad = crate::page::BOARD_COL_PAD;
                    l.head_rel.insert(id, [r[0] - ox + pad, r[1] - oy + pad, col_w - 2.0 * pad, crate::page::BOARD_HEAD_H]);
                }
                _ if reduced => {
                    l.head_rel.remove(&id);
                }
                _ => {}
            }
            l.col_views.remove(&id);
        }
        drop(l);
        self.board_clear_multi();
        if fold {
            self.board_hold_row_for_fold(changed.len(), tx);
            self.board_ensure_selection();
        } else {
            self.board_select(first);
            let t = self.map_tree();
            match t.find(first) {
                // Nothing glides: show the column in the same frame it opens in.
                Some(i) if reduced => self.board_scroll_to_item(i, &t, tx),
                _ => {
                    self.board.pending_reveal = Some(first);
                    tx.wake_after(std::time::Duration::ZERO);
                }
            }
        }
        self.board_start_fold_glide(changed.into_iter().collect(), tx);
        // A rail is part of the columns stop, so a fold from there keeps the stop and its ring.
        if self.tx_focused_base(tx) != Some("board-columns") {
            self.keys_to_note(tx);
        }
    }

    /// Carries expanded parent card `NodeId`s, folded column `NodeId`s, and explicit multi-selection
    /// IDs across a splice edit (decision 0016).
    pub(crate) fn board_follow_expanded(
        &mut self,
        rel: &str,
        old: &map::Tree,
        new: &map::Tree,
        s: &map::Splice,
    ) {
        if let Some(set) = self.board.expanded.get_mut(rel) {
            let next: HashSet<NodeId> = set.iter().filter_map(|&id| map::follow(old, new, s, id)).collect();
            *set = next;
        }
        if let Some(set) = self.board.folded_cols.get_mut(rel) {
            let next: HashSet<NodeId> = set.iter().filter_map(|&id| map::follow(old, new, s, id)).collect();
            *set = next;
        }
        if !self.board.multi_sel.is_empty() {
            let next: HashSet<NodeId> = self
                .board
                .multi_sel
                .iter()
                .copied()
                .filter_map(|id| map::follow(old, new, s, id))
                .collect();
            self.board.multi_sel = next;
        }
        if let Some(a) = self.board.multi_anchor {
            self.board.multi_anchor = map::follow(old, new, s, a);
        }
        if let Some(h) = self.board.hovered_card {
            self.board.hovered_card = map::follow(old, new, s, h);
        }
        if let Some(h) = self.board.hovered_subtask {
            self.board.hovered_subtask = map::follow(old, new, s, h);
        }
    }

    /// Reconciles one `BoardState` (expanded cards, folded columns, selection, and open inline
    /// composer column anchor) across an outside reload (`F1`).
    pub(crate) fn reconcile_board_state_reload(
        board: &mut BoardState,
        rel: &str,
        was: Option<&map::Tree>,
        new: &map::Tree,
        s: Option<&map::Splice>,
    ) {
        if let Some(set) = board.expanded.get_mut(rel) {
            set.retain(|&id| new.find(id).is_some());
        }
        if let Some(set) = board.folded_cols.get_mut(rel) {
            set.retain(|&id| new.find(id).is_some());
        }
        board.multi_sel.retain(|&id| new.find(id).is_some());
        if board.multi_anchor.is_some_and(|a| new.find(a).is_none()) {
            board.multi_anchor = None;
        }
        if board.hovered_card.is_some_and(|h| new.find(h).is_none()) {
            board.hovered_card = None;
        }
        if board.hovered_subtask.is_some_and(|h| new.find(h).is_none()) {
            board.hovered_subtask = None;
        }
        if let Some(c) = board.composer.as_mut()
            && c.rel == rel
        {
            if let (Some(was), Some(s)) = (was, s) {
                if let Some(next_col) = map::follow(was, new, s, c.col) {
                    c.col = next_col;
                } else if new.find(c.col).is_none() {
                    board.composer = None;
                }
            } else if new.find(c.col).is_none() {
                board.composer = None;
            }
        }
    }

    /// Carries expanded parent card `NodeId`s and folded columns across an outside reload.
    pub(crate) fn board_reloaded(&mut self, rel: &str, new: &map::Tree) {
        Self::reconcile_board_state_reload(&mut self.board, rel, None, new, None);
    }

    /// Clicks a card (opens card mini window in Preview mode) or a column header (selects, or
    /// opens the whole column preview mini window on double-click).
    /// `Ctrl+Click` toggles the item in multi-selection without moving keyboard focus; `Shift+Click`
    /// replaces selection with the contiguous range and moves focus; `Ctrl+Shift+Click` adds the
    /// range without moving focus (decision 0016).
    pub fn board_click(&mut self, id: NodeId, is_head: bool, double: bool, tx: &mut Tx) {
        self.board_clear_drafts();
        let m = tx.mods();
        let ctrl = m.cmd || m.ctrl;
        if (ctrl || m.shift) && double {
            return;
        }
        if ctrl && m.shift {
            self.board_range_select_to(id, is_head, true);
            self.keys_to_note(tx);
            return;
        }
        if ctrl {
            self.board_toggle_multi_item(id, is_head);
            self.keys_to_note(tx);
            return;
        }
        if m.shift {
            self.board_range_select_to(id, is_head, false);
            self.keys_to_note(tx);
            return;
        }
        self.board_clear_multi();
        self.board_select(id);
        self.keys_to_note(tx);
        if is_head {
            if double {
                self.board_open_column(id, false, tx);
            }
        } else if !double {
            self.board_open_card(id, false, tx);
        }
    }

    /// Opens the mini window on column heading `id` showing the whole column's Markdown in Preview
    /// (`editing = false`) or Edit (`editing = true`) mode.
    pub fn board_open_column(&mut self, id: NodeId, editing: bool, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        let Some(i) = t.find(id) else { return };
        if !board::is_heading(&t, i) {
            return;
        }
        self.board_select(id);
        let lines = t.nodes[i].span.clone();
        if !lines.is_empty() {
            self.open_card_sheet(id, lines, editing, tx);
        }
    }

    /// Opens the card mini window for task card `id` in Preview (`editing = false`) or Edit
    /// (`editing = true`) mode, reusing `Layer::Sheet`.
    pub fn board_open_card(&mut self, id: NodeId, editing: bool, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        let Some(i) = t.find(id) else { return };
        if !board::is_task(&t, i) {
            return;
        }
        self.board_select(id);
        let lines = t.nodes[i].span.clone();
        if !lines.is_empty() {
            self.open_card_sheet(id, lines, editing, tx);
        }
    }

    /// Opens the inline composer at the end of column `col_heading` and gives it the keyboard
    /// (`BRD-032`). A folded column unfolds first. A composer open elsewhere moves here with its
    /// text.
    pub fn board_new_card(&mut self, col_heading: NodeId, tx: &mut Tx) {
        self.board_open_composer(col_heading, None, tx);
    }

    /// Opens the composer in the swimlane cell of column `col_heading` and lane `lane` (the
    /// lane's tag, `None` for Untagged), so the cards it adds land in that lane (`BRD-032`).
    pub fn board_new_card_in_lane(&mut self, col_heading: NodeId, lane: Option<String>, tx: &mut Tx) {
        self.board_open_composer(col_heading, Some(lane), tx);
    }

    fn board_open_composer(&mut self, col_heading: NodeId, lane: Option<Option<String>>, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let t = self.map_tree();
        if !t.find(col_heading).is_some_and(|i| board::is_heading(&t, i)) {
            return;
        }
        if self.board_is_col_folded(col_heading) {
            self.board_toggle_fold_column(col_heading, tx);
        }
        self.board_cancel_hold();
        self.board_clear_multi();
        self.board_cancel_new_column(tx);
        let mut edit = match self.board.composer.take() {
            Some(cm) if cm.rel == rel => cm.edit,
            _ => rune::TextEdit::new(""),
        };
        edit.focused = true;
        self.board.composer = Some(Composer { rel, col: col_heading, lane, edit });
        self.ac_reset();
        tx.focus(self.vk(COMPOSER_FIELD), false);
        tx.scroll_into_view(self.vk(COMPOSER));
    }

    /// The composer's `TextEdit`, or a scratch one once it has closed.
    pub fn board_composer_edit(&mut self) -> &mut rune::TextEdit {
        match &mut self.board.composer {
            Some(cm) => &mut cm.edit,
            None => &mut self.board.composer_spare,
        }
    }

    /// The swimlane cell the composer is open in for `view`, as `(column, lane tag)`.
    pub fn board_composer_cell_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<(NodeId, Option<&str>)> {
        let cm = self.board_of(view).composer.as_ref().filter(|cm| Some(cm.rel.as_str()) == self.note_of(view))?;
        cm.lane.as_ref().map(|lane| (cm.col, lane.as_deref()))
    }

    /// The swimlane cell the composer is open in, as `(column, lane tag)`, when it is open in one
    /// on the active note.
    pub fn board_composer_cell(&self) -> Option<(NodeId, Option<&str>)> {
        self.board_composer_cell_of(None)
    }

    /// The composer's column on `view`, when one is open there.
    pub fn board_composer_col_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<NodeId> {
        self.board_of(view).composer.as_ref().filter(|cm| Some(cm.rel.as_str()) == self.note_of(view)).map(|cm| cm.col)
    }

    /// The composer's column on the active note, when one is open there.
    pub fn board_composer_col(&self) -> Option<NodeId> {
        self.board_composer_col_of(None)
    }

    /// A key in the composer's field (`BRD-032`): the tag list's keys while it shows, then
    /// `field.submit` adds the card and keeps the composer open, `field.submit-open` adds it and
    /// opens it in the card editor, and `field.cancel` or `Tab` closes it.
    pub fn board_composer_key(&mut self, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        if ev.key == rune::Key::Escape && !ev.mods.logo && self.ac_dismiss() {
            return true;
        }
        let plain = ev.mods == rune::Mods::default();
        let shift_only = ev.mods == rune::Mods { shift: true, ..Default::default() };
        if self.ac_active() {
            match ev.key {
                rune::Key::Down if plain => {
                    self.ac_step(true);
                    return true;
                }
                rune::Key::Up if plain => {
                    self.ac_step(false);
                    return true;
                }
                rune::Key::Enter | rune::Key::Tab if plain => {
                    self.ac_accept(None, tx);
                    return true;
                }
                rune::Key::Tab if shift_only => {
                    self.ac_step(false);
                    return true;
                }
                _ => {}
            }
        }
        for a in self.keymap.lookup(crate::keymap::Ctx::Field, ev) {
            match a.id {
                "field.submit" => {
                    self.board_composer_commit(false, tx);
                    return true;
                }
                "field.submit-open" => {
                    self.board_composer_commit(true, tx);
                    return true;
                }
                "field.cancel" => {
                    if !self.esc_takes_notice() {
                        self.board_close_composer(tx);
                    }
                    return true;
                }
                _ => {}
            }
        }
        if ev.key == rune::Key::Tab && !crate::focus::chord(ev) {
            self.board_close_composer(tx);
            return true;
        }
        false
    }

    /// Adds the composer's text as `- [ ] <text>` at the end of its column in one undo step and
    /// selects the new card. With `open` the composer closes and the card opens in the card
    /// editor; otherwise the composer empties and stays for the next card. Nothing typed closes
    /// the composer, or with `open` opens the card editor on a new task instead.
    pub fn board_composer_commit(&mut self, open: bool, tx: &mut Tx) {
        let Some(col) = self.board_composer_col() else {
            self.board_close_composer(tx);
            return;
        };
        let title = self.board.composer.as_ref().map(|cm| cm.edit.text.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        let lane_tag = self.board_composer_cell().and_then(|(_, lane)| lane.map(str::to_owned));
        self.ac_reset();
        if title.is_empty() {
            self.board_close_composer(tx);
            if open {
                self.open_new_card_sheet(col, tx);
            }
            return;
        }
        let old_tree = self.map_tree();
        let old_text = self.active_text().to_string();
        let Some(splice) = old_tree
            .find(col)
            .filter(|&ci| board::is_heading(&old_tree, ci))
            .and_then(|ci| board::new_task_splice(&old_text, &old_tree, ci, &format!("- [ ] {}", with_lane_tag(&title, lane_tag.as_deref()))))
        else {
            self.board_close_composer(tx);
            return;
        };
        let focus_line = splice.focus.unwrap_or(splice.lines.start);
        self.board_apply(&old_tree, &splice, tx);
        self.flush_notes();
        let new_tree = self.map_tree();
        let at = new_tree.at_line(focus_line);
        let new_id = board::is_task(&new_tree, at).then(|| new_tree.nodes[at].id);
        if let Some(id) = new_id {
            self.board_select(id);
        }
        if open {
            self.board_close_composer(tx);
            if let Some(id) = new_id {
                self.board_open_card(id, true, tx);
            }
            return;
        }
        if let Some(cm) = self.board.composer.as_mut() {
            cm.edit = rune::TextEdit::new("");
            cm.edit.focused = true;
        }
        tx.focus(self.vk(COMPOSER_FIELD), false);
        tx.scroll_into_view(self.vk(COMPOSER));
    }

    /// Closes the composer with nothing written and gives the keyboard back to the board.
    /// Returns whether one was open.
    pub fn board_close_composer(&mut self, tx: &mut Tx) -> bool {
        if self.board.composer.take().is_none() {
            return false;
        }
        self.ac_reset();
        self.keys_to_note(tx);
        true
    }

    /// Starts inline column creation (`P-BRD-03`): appends a draft column on the right with an
    /// auto-focused inline `26 pt` title field in its `32 pt` header and scrolls it smoothly into
    /// view once laid out.
    pub fn board_start_add_column(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        self.board_cancel_hold();
        self.board_clear_tag_drag();
        self.board_clear_multi();
        self.board.composer = None;
        let origin = self.active_text_key().to_owned();
        let scroll_pending = !self.board_is_radial();
        if let Some(nc) = self.board.new_column.as_mut() {
            nc.origin = origin;
            nc.edit.focused = true;
            nc.scroll_pending = scroll_pending;
        } else {
            let mut edit = rune::TextEdit::new("");
            edit.focused = true;
            self.board.new_column = Some(NewColumn { origin, edit, scroll_pending });
        }
        self.board.layout.borrow_mut().new_col = None;
        tx.focus(self.vk(NEW_COL_FIELD), false);
        tx.wake_after(std::time::Duration::ZERO);
    }

    /// Mutable `TextEdit` backing the inline new-column header title field.
    pub fn board_new_column_edit(&mut self) -> &mut rune::TextEdit {
        match &mut self.board.new_column {
            Some(nc) => &mut nc.edit,
            None => &mut self.board.new_column_spare,
        }
    }

    /// Key handler for the inline new-column title field (`Enter` commits, `Esc` cancels).
    pub fn board_new_column_key(&mut self, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        for a in self.keymap.lookup(crate::keymap::Ctx::Field, ev) {
            match a.id {
                "field.submit" => {
                    self.board_commit_new_column(tx);
                    return true;
                }
                "field.cancel" => {
                    if !self.esc_takes_notice() {
                        self.board_cancel_new_column(tx);
                    }
                    return true;
                }
                _ => {}
            }
        }
        if ev.key == rune::Key::Escape
            && !ev.mods.logo
            && self.keymap.chords("field.cancel").contains(&"Esc")
        {
            if !self.esc_takes_notice() {
                self.board_cancel_new_column(tx);
            }
            return true;
        }
        if ev.key == rune::Key::Tab && !crate::focus::chord(ev) {
            self.board_cancel_new_column(tx);
            return true;
        }
        false
    }

    /// Commits the inline new-column draft: writes `## <Title>` at the end of the board in one
    /// shared undo step, selects the new column, and reveals it. An empty or whitespace-only title
    /// cancels without modifying the `.md` file.
    pub fn board_commit_new_column(&mut self, tx: &mut Tx) {
        let Some(nc) = self.board.new_column.take() else { return };
        self.board.layout.borrow_mut().new_col = None;
        if !self.board_editable() || !nc.origin.matches(self.active_text_key()) {
            self.keys_to_note(tx);
            return;
        }
        let old_tree = self.map_tree();
        let old_text = self.active_text().to_string();
        let Some(splice) = board::new_column_splice(&old_text, &old_tree, &nc.edit.text) else {
            self.keys_to_note(tx);
            return;
        };
        let focus_line = splice.focus.unwrap_or(splice.lines.start);
        let first = !board::build(&old_tree).has_headings();
        self.board_clear_multi();
        self.board_apply(&old_tree, &splice, tx);
        self.flush_notes();
        let new_tree = self.map_tree();
        let at = new_tree.at_line(focus_line);
        self.keys_to_note(tx);
        if board::is_heading(&new_tree, at) {
            let new_id = new_tree.nodes[at].id;
            self.board_select(new_id);
            self.board.pending_reveal = Some(new_id);
            tx.wake_after(std::time::Duration::ZERO);
            if first {
                self.board_new_card(new_id, tx);
            }
        }
    }

    /// Cancels an active inline new-column draft without modifying the `.md` file.
    pub fn board_cancel_new_column(&mut self, tx: &mut Tx) -> bool {
        if self.board.new_column.take().is_some() {
            self.board.layout.borrow_mut().new_col = None;
            self.keys_to_note(tx);
            return true;
        }
        false
    }

    /// Drops the inline new-column draft and the new-card composer without moving focus (for
    /// mode, note and layer changes and clicks elsewhere on the board).
    pub(crate) fn board_clear_drafts(&mut self) {
        if self.board.new_column.take().is_some() {
            self.board.layout.borrow_mut().new_col = None;
        }
        self.board.composer = None;
    }

    /// Records the inline new-column draft's laid-out window rect and wakes `poll_board` to glide
    /// it smoothly into view.
    pub fn board_new_col_laid_out(&self, r: [f32; 4], tx: &mut Tx) {
        self.board.layout.borrow_mut().new_col = Some(r);
        if self.board.new_column.as_ref().is_some_and(|nc| nc.scroll_pending) {
            tx.wake_after(std::time::Duration::ZERO);
        }
        tx.live_only();
    }

    /// Glides `board-scroll` smoothly horizontally so the inline new column sits cleanly in view
    /// with outer breathing room. Returns `true` once resolved (or `false` if waiting on layout).
    pub(crate) fn board_scroll_to_new_column(&mut self, tx: &mut Tx) -> bool {
        let Some(nc) = self.board.new_column.as_mut() else { return true };
        if !nc.scroll_pending {
            return true;
        }
        let b = self.settings().size as f32;
        let outer_pad = crate::page::r(b * 16.0 / 14.0);
        let cur_x = self.board.scroll_x.get();
        let now = self.now.get();
        let from_x = crate::reader::glide_from(cur_x, self.board.row_glide, now);
        let target = {
            let layout = self.board.layout.borrow();
            let vw = if layout.scroll_view[2] > 0.0 { layout.scroll_view[2] } else { layout.view[2] };
            let Some(col_r) = layout.new_col else { return false };
            if vw <= 0.0 || layout.row_w <= 0.0 {
                return false;
            }
            let col_left_in_row = col_r[0] - layout.row_origin[0];
            let col_right_in_row = col_left_in_row + col_r[2];
            let vis_left = col_left_in_row - from_x;
            let vis_right = col_right_in_row - from_x;
            let delta = if vis_left < outer_pad {
                vis_left - outer_pad
            } else if vis_right > vw - outer_pad {
                vis_right - (vw - outer_pad)
            } else {
                0.0
            };
            if delta.abs() > 0.5 {
                let row_w = layout.row_w.max(col_right_in_row + outer_pad);
                let max_x = (row_w - vw).max(0.0);
                let next_x = (from_x + delta).clamp(0.0, max_x);
                ((next_x - from_x).abs() > 0.5).then_some(next_x)
            } else {
                None
            }
        };
        if let Some(nc) = self.board.new_column.as_mut() {
            nc.scroll_pending = false;
        }
        if let Some(next_x) = target {
            let sk = self.vk("board-scroll");
            if crate::motion::reduced() {
                self.board.scroll_x.set(next_x);
                self.board.row_glide = None;
                tx.scroll_to_instant(sk, next_x, 0.0);
            } else {
                self.board.row_glide = Some((next_x, now));
                tx.animated();
                tx.scroll_to(sk, next_x, 0.0);
            }
        }
        true
    }

    /// `c` (`board.new-task`): opens the new-card composer in the active column (the selected
    /// card's or header's column, falling back to the first column).
    pub fn board_new_card_in_active_column(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        let model = board::build(&t);
        let col_idx = self
            .board_selected_index(&t)
            .and_then(|cur| model.find_column(cur).or_else(|| model.find_card_column(cur)))
            .or_else(|| (!model.columns.is_empty()).then_some(0));
        let Some(ci) = col_idx else {
            self.board_start_add_column(tx);
            return;
        };
        let hid = model.columns[ci].key_id(&t);
        self.board_new_card(hid, tx);
    }

    /// `M` (`board.move-to-column`): opens a quick-move column picker popup anchored to the
    /// selected card(s) (choosing a column or pressing `1`..`9` moves them immediately).
    pub fn board_move_menu(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let cards = self.board_selected_cards(&t, &model);
        if cards.is_empty() {
            self.toast("Select a card to move to another column", tx);
            return;
        }
        let anchor = self
            .board_selected_index(&t)
            .filter(|cur| cards.contains(cur))
            .unwrap_or(cards[0]);
        let id = t.nodes[anchor].id;
        let raw_pos = self
            .board
            .layout
            .borrow()
            .cards
            .get(&id)
            .map_or((300.0, 140.0), |r| (r[0] + 12.0, r[1] + r[3] + 4.0));
        let pos = self.view_layout_point_to_window(raw_pos);
        self.board_open_move_menu(id, pos, tx);
    }

    /// Opens the Move to column picker (`MenuOf::BoardMove`) for card `id`, or every selected
    /// card when it is one of them, at `at`; a toast instead when no other column takes them.
    pub(crate) fn board_open_move_menu(&mut self, id: NodeId, at: (f32, f32), tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let cards = if self.board.multi_sel.contains(&id) {
            self.board_selected_cards(&t, &model)
        } else {
            t.find(id).filter(|&i| model.card(i).is_some()).into_iter().collect()
        };
        let has_dest = model.columns.iter().enumerate().any(|(ci, _)| {
            cards.iter().any(|&c| {
                !(model.find_card_column(c) == Some(ci)
                    && model.find_card_slot(c).is_some_and(|(p, _)| p == SlotParent::Column(ci)))
            })
        });
        if !has_dest {
            self.toast("No other column to move to", tx);
            return;
        }
        self.open_menu(crate::layer::MenuOf::BoardMove(id), at, tx);
    }

    /// Resolves the single item target for Preview (`Space`) or Edit (`Enter`/`e`/`F2`), refusing
    /// with a toast when 2+ items are explicitly selected.
    fn board_single_item_target(&mut self, action: &str, tx: &mut Tx) -> Option<usize> {
        let (t, model) = self.board_model();
        if !self.board.multi_sel.is_empty() {
            let cards = self.board_selected_cards(&t, &model);
            let cols = self.board_selected_columns(&t, &model);
            let items = if !cards.is_empty() { cards } else { cols };
            if items.len() > 1 {
                self.toast(&format!("{action} works on a single item"), tx);
                return None;
            }
            return items.first().copied();
        }
        self.board_selected_index(&t)
    }

    /// `Space` (`board.open`): opens the selected card's mini window in Preview mode, or opens
    /// the selected column's (open or folded) whole-column mini window in Preview mode. Single
    /// item only (refused with toast when 2+ items are selected).
    pub fn board_open_selected(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let Some(i) = self.board_single_item_target("Preview", tx) else { return };
        let t = self.map_tree();
        let n = &t.nodes[i];
        if n.parent == Some(map::ROOT) && board::is_heading(&t, i) {
            self.board_open_column(n.id, false, tx);
        } else {
            self.board_open_card(n.id, false, tx);
        }
    }

    /// `Enter` / `e` / `F2` (`board.edit`): opens the selected card's mini window directly in
    /// Edit mode, or opens the selected column's (open or folded) whole-column mini editor. Single
    /// item only (refused with toast when 2+ items are selected).
    pub fn board_edit_selected(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let Some(i) = self.board_single_item_target("Edit", tx) else { return };
        let t = self.map_tree();
        let n = &t.nodes[i];
        if n.parent == Some(map::ROOT) && board::is_heading(&t, i) {
            self.board_open_column(n.id, true, tx);
        } else {
            self.board_open_card(n.id, true, tx);
        }
    }

    /// Toggles task state on node `id`, finding it again in the current tree (BRD-011, BRD-027, A6).
    pub fn board_toggle_task(&mut self, id: NodeId, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        let Some(i) = t.find(id) else { return };
        if let Some(s) = map::toggle_task(self.active_text(), &t, i) {
            self.board_apply(&t, &s, tx);
        }
    }

    /// Inserts image Markdown lines into the open card/column preview mini-window or the selected
    /// Board card/column, keeping task card images indented inside the card's body.
    pub(crate) fn board_insert_images(&mut self, lines: &[String], tx: &mut Tx) -> bool {
        if !self.board_editable() || lines.is_empty() {
            return false;
        }
        let preview_node = self
            .sheet()
            .and_then(|sh| sh.card)
            .filter(|c| !c.editing)
            .map(|c| c.node);
        let old_tree = self.map_tree();
        let old_text = self.active_text().to_string();
        let target_id = preview_node.or_else(|| self.board_selected());
        let i = target_id.and_then(|id| old_tree.find(id)).unwrap_or(map::ROOT);
        let target_node_id = old_tree.nodes[i].id;

        let splice = if board::is_task(&old_tree, i) {
            let n = &old_tree.nodes[i];
            let src_lines: Vec<&str> = old_text.split('\n').collect();
            let first = src_lines.get(n.own.start).copied().unwrap_or("");
            let item_indent = &first[..first.len() - first.trim_start_matches([' ', '\t']).len()];
            let body_indent = format!("{item_indent}  ");
            let mut with: Vec<String> = n
                .span
                .clone()
                .map(|l| src_lines.get(l).copied().unwrap_or("").to_string())
                .collect();
            if with.last().is_some_and(|l| !l.trim().is_empty()) {
                with.push(String::new());
            }
            for l in lines {
                with.push(format!("{body_indent}{l}"));
            }
            map::Splice {
                focus: Some(n.own.start),
                lines: n.span.clone(),
                with,
                moved: None,
            }
        } else {
            match map::add_block(&old_text, &old_tree, map::Add::Child(i), &lines.join("\n")) {
                Ok(s) => s,
                Err(why) => {
                    if let Some(why) = why {
                        self.toast(why, tx);
                    }
                    return false;
                }
            }
        };

        self.board_apply(&old_tree, &splice, tx);
        self.flush_notes();
        let new_tree = self.map_tree();
        let next_id = map::follow(&old_tree, &new_tree, &splice, target_node_id).unwrap_or(target_node_id);
        if let Some(ni) = new_tree.find(next_id) {
            self.board_select(new_tree.nodes[ni].id);
        }
        true
    }

    /// Applies a `map::Splice` from Board mode through `App::map_apply_splice` and reconciles
    /// Board expansion, selection, and kanban eligibility (BRD-019, MAP-013, C7).
    pub fn board_apply(&mut self, old: &map::Tree, s: &map::Splice, tx: &mut Tx) {
        self.board.inline_undo = None;
        if let Some((rel, new_t, focus)) = self.map_apply_splice(old, s) {
            let (_, model) = self.board_model();
            let expanded = self.board_expanded();
            if let Some(item) = board::item_of(&new_t, &model, &expanded, focus)
                && let Some(v) = self.map_view_mut()
            {
                v.selected = new_t.nodes[item].id;
            }
            self.board_follow_expanded(&rel, old, &new_t, s);
        }
        self.board_enforce_kanban(Some(tx));
        if self.mode == Mode::Board && self.layer().is_none() && crate::focus::on_note(tx) {
            self.keys_to_note(tx);
        }
    }

    /// Maximum horizontal scroll offset for `board-scroll` (C2).
    pub fn board_max_scroll_x(&self) -> f32 {
        let layout = self.board.layout.borrow();
        (layout.row_w - layout.view[2]).max(0.0)
    }

    /// Before `count` open columns fold to rails: when the board is scrolled past the
    /// narrower row's end, holds `board-row` at its width and glides `board-scroll` to that end
    /// on the columns' spring, so the board slides over rather than jumping (`RowHold`).
    /// Reduced motion lets the offset clamp at once, as nothing glides there.
    fn board_hold_row_for_fold(&mut self, count: usize, tx: &mut Tx) {
        if crate::motion::reduced() {
            return;
        }
        let (w, vw) = {
            let l = self.board.layout.borrow();
            (l.row_w, if l.scroll_view[2] > 0.0 { l.scroll_view[2] } else { l.view[2] })
        };
        if w <= 0.0 || vw <= 0.0 {
            return;
        }
        let b = self.settings().size as f32;
        let narrows_by = crate::page::r(b * 20.0) - crate::page::BOARD_RAIL_W;
        let natural = self.board.row_hold.map_or(w, |h| h.natural) - count as f32 * narrows_by;
        let end = (natural - vw).max(0.0);
        if self.board.scroll_x.get() <= end + 0.5 {
            return;
        }
        let now = self.now.get();
        self.board.row_hold = Some(RowHold { w, natural, end, until: now + 1.0 });
        self.board.row_glide = Some((end, now));
        tx.animated();
        let sk = self.vk("board-scroll");
        tx.scroll_to_with(sk, end, 0.0, rune::Spring::new(crate::motion::LAYOUT_GLIDE_SPRING_SECS, 0.0));
    }

    /// Lets go of `board.row_hold` once `board-scroll` reached the narrower row's end, the hold
    /// ran out, or Board closed. Returns whether the view must rebuild.
    pub(crate) fn board_release_row_hold(&mut self, now: f64, tx: &mut Tx) -> bool {
        let Some(h) = self.board.row_hold else { return false };
        if self.mode == Mode::Board && self.board.scroll_x.get() > h.end + 0.5 && now < h.until {
            tx.wake_after(std::time::Duration::from_millis(33));
            return false;
        }
        self.board.row_hold = None;
        true
    }

    /// Horizontal drag pan on empty board space (BRD-007).
    pub fn board_pan_drag(&mut self, d: &Drag, tx: &mut Tx) {
        if self.board.hold.active() {
            return;
        }
        match d.phase {
            Phase::Down => {
                self.board.pan_drag = Some((self.board.scroll_x.get(), d.window_point()[0]));
                tx.live_only();
            }
            Phase::Move => {
                if let Some((from_x, start_px)) = self.board.pan_drag {
                    let z = self.active_view_zoom.max(0.05);
                    let next = (from_x - (d.window_point()[0] - start_px) / z).clamp(0.0, self.board_max_scroll_x());
                    self.board.scroll_x.set(next);
                    let sk = self.vk("board-scroll");
                    tx.scroll_to_instant(sk, next, 0.0);
                    tx.live_only();
                }
            }
            Phase::Up => {
                self.board.pan_drag = None;
            }
        }
    }

    /// Records the board canvas rect from `El::on_layout_tx`; commits only when height changes
    /// (`avail_h` depends on it), keeping pure scroll frames commit-free.
    pub fn board_view_laid_out(&self, r: [f32; 4], tx: &mut Tx) {
        let mut l = self.board.layout.borrow_mut();
        let height_changed = (l.view[3] - r[3]).abs() > 0.5;
        l.view = r;
        if !height_changed {
            tx.live_only();
        }
    }

    /// Records `board-scroll`'s viewport rect from `El::on_layout_tx`; commits only when height
    /// changes (e.g. unfolding/folding the H1 board header) so columns cap to the real scroll height.
    pub fn board_scroll_view_laid_out(&self, r: [f32; 4], tx: &mut Tx) {
        let mut l = self.board.layout.borrow_mut();
        let height_changed = (l.scroll_view[3] - r[3]).abs() > 0.5;
        l.scroll_view = r;
        if !height_changed {
            tx.live_only();
        }
    }

    /// Records the active card drop slot spacer's window and row-local rect, updating the
    /// smoothed `Live` rect with zero view commits so `board-slot` glides smoothly everywhere.
    pub fn board_card_slot_laid_out(&self, r: [f32; 4], tx: &mut Tx) {
        let mut l = self.board.layout.borrow_mut();
        l.card_slot = Some(r);
        let rel = [r[0] - l.row_origin[0], r[1] - l.row_origin[1], r[2], r[3]];
        l.card_slot_rel = Some(rel);
        drop(l);
        self.board.card_slot_live.set(rel);
        tx.live_only();
    }

    /// Records the active column drop slot spacer's window and row-local rect, updating the
    /// smoothed `Live` rect with zero view commits so `board-col-slot` glides smoothly.
    pub fn board_col_slot_laid_out(&self, r: [f32; 4], tx: &mut Tx) {
        let mut l = self.board.layout.borrow_mut();
        l.col_slot = Some(r);
        let rel = [r[0] - l.row_origin[0], r[1] - l.row_origin[1], r[2], r[3]];
        l.col_slot_rel = Some(rel);
        drop(l);
        self.board.col_slot_live.set(rel);
        tx.live_only();
    }

    /// Records the board row's origin and total width from `El::on_layout_tx`; commits only on
    /// first mount so `SelectionGlass` can appear, never on scroll frames.
    pub fn board_row_laid_out(&self, r: [f32; 4], tx: &mut Tx) {
        let mut l = self.board.layout.borrow_mut();
        let first = l.row_w <= 0.0 && r[2] > 0.0;
        l.row_origin = [r[0], r[1]];
        l.row_w = r[2];
        if !first {
            tx.live_only();
        }
    }

    /// Records a column's outer rect from `El::on_layout_tx` (bookkeeping only).
    pub fn board_col_laid_out(&self, col_key: u64, r: [f32; 4], tx: &mut Tx) {
        self.board.layout.borrow_mut().cols.insert(col_key, r);
        tx.live_only();
    }

    /// Records a column header's (or rail's) rect from `El::on_layout_tx`; commits only when the
    /// selected header mounts or changes its row-local rect, never during scroll translation.
    pub fn board_head_laid_out(&self, col_key: u64, r: [f32; 4], tx: &mut Tx) {
        let mut l = self.board.layout.borrow_mut();
        let rel = [r[0] - l.row_origin[0], r[1] - l.row_origin[1], r[2], r[3]];
        let prev = l.head_rel.insert(col_key, rel);
        l.heads.insert(col_key, r);
        drop(l);
        let moved = prev.is_none_or(|p| (0..4).any(|k| (p[k] - rel[k]).abs() > 0.5));
        if !(moved && self.board_selected() == Some(col_key)) {
            tx.live_only();
        } else if self.board.fold_glide.as_ref().is_some_and(|(ids, _)| ids.contains(&col_key)) {
            // The header became a rail or the rail a header: the outline glides over with the
            // column, though this commit comes from layout rather than the key or click.
            tx.animated();
        }
    }

    /// Records a column's cards scroll viewport rect from `El::on_layout_tx` (bookkeeping only).
    pub fn board_col_view_laid_out(&self, col_key: u64, r: [f32; 4], tx: &mut Tx) {
        self.board.layout.borrow_mut().col_views.insert(col_key, r);
        tx.live_only();
    }

    /// Records a column's card-stack content height from `El::on_layout_tx` (bookkeeping only).
    pub fn board_col_content_laid_out(&self, col_key: u64, h: f32, tx: &mut Tx) {
        self.board.layout.borrow_mut().col_content_h.insert(col_key, h);
        tx.live_only();
    }

    /// Records a card's rect and owning column's scroll offset from `El::on_layout_tx`; commits
    /// only when the selected card mounts or changes its scroll-invariant rect, never during
    /// horizontal or vertical scroll translation.
    pub fn board_card_laid_out(&self, id: NodeId, col_key: u64, r: [f32; 4], tx: &mut Tx) {
        let cy = self.board.col_scroll.borrow().get(&col_key).copied().unwrap_or(0.0);
        let mut l = self.board.layout.borrow_mut();
        let cv_y = l.col_views.get(&col_key).map_or(l.row_origin[1], |cv| cv[1]);
        let rel = [r[0] - l.row_origin[0], (r[1] - cv_y) + cy, r[2], r[3]];
        let prev = l.card_rel.insert(id, rel);
        l.cards.insert(id, r);
        l.card_scroll.insert(id, (col_key, cy));
        drop(l);
        let moved = prev.is_none_or(|p| (0..4).any(|k| (p[k] - rel[k]).abs() > 0.5));
        if !(moved && self.board_selected() == Some(id)) {
            tx.live_only();
        }
    }

    /// Records an expanded subtask container's rect from `El::on_layout_tx` (bookkeeping only).
    pub fn board_sub_list_laid_out(&self, parent_id: NodeId, r: [f32; 4], tx: &mut Tx) {
        self.board.layout.borrow_mut().sub_lists.insert(parent_id, r);
        tx.live_only();
    }

    /// Cancels any active board hold when the note changes outside the app (BRD-023).
    pub fn board_cancel_hold(&mut self) {
        self.board.hold = Hold::None;
    }

    /// Smoothly glides the board row and owning column by the least that shows board item `i`
    /// with breathing room (BRD-025, BRD-030), preserving full outer padding on first/last columns.
    pub fn board_scroll_to_item(&mut self, i: usize, t: &map::Tree, tx: &mut Tx) {
        if self.board_layout().is_radial() {
            return;
        }
        let n = &t.nodes[i];
        let is_head = n.parent == Some(map::ROOT) && board::is_heading(t, i);
        let model = board::build(t);
        let col_id = if is_head {
            Some(n.id)
        } else {
            model.find_card_column(i).map(|ci| model.columns[ci].key_id(t))
        };
        let cur_x = self.board.scroll_x.get();
        let Some(cid) = col_id else { return };
        let scroll_cid = if self.board_swimlanes() { LANES_SCROLL_ID } else { cid };
        let cur_y = self.board.col_scroll.borrow().get(&scroll_cid).copied().unwrap_or(0.0);
        let reduced = crate::motion::reduced();
        let now = self.now.get();
        let b = self.settings().size as f32;
        let outer_pad = crate::page::r(b * 16.0 / 14.0);
        let from_x = crate::reader::glide_from(cur_x, self.board.row_glide, now);
        let from_y = crate::reader::glide_from(cur_y, self.board.col_glide.get(&scroll_cid).copied(), now);

        let (h_target, h_fallback, v_target, v_fallback) = {
            let layout = self.board.layout.borrow();

            // 1. Horizontal canvas glide on `board-scroll` using scroll-invariant `board-row` coordinates.
            let mut h_target = None;
            let mut h_fallback = false;
            if let Some(&col_r) = layout.cols.get(&cid)
                && layout.view[2] > 0.0
            {
                let vw = layout.view[2];
                let col_left_in_row = col_r[0] - layout.row_origin[0];
                let col_right_in_row = col_left_in_row + col_r[2];
                let vis_left = col_left_in_row - from_x;
                let vis_right = col_right_in_row - from_x;
                let delta = if vis_left < outer_pad {
                    vis_left - outer_pad
                } else if vis_right > vw - outer_pad {
                    vis_right - (vw - outer_pad)
                } else {
                    0.0
                };
                if delta.abs() > 0.5 {
                    let max_x = (layout.row_w - vw).max(0.0);
                    let next_x = (from_x + delta).clamp(0.0, max_x);
                    if (next_x - from_x).abs() > 0.5 {
                        h_target = Some(next_x);
                    }
                }
            } else {
                h_fallback = true;
            }

            // 2. Vertical glide on `board-col-scroll:{cid}` (or `board-lanes-scroll` in swimlanes).
            let mut v_target = None;
            let mut v_fallback = false;
            if !is_head {
                let fresh_card = layout
                    .card_scroll
                    .get(&n.id)
                    .filter(|&&(card_cid, _)| card_cid == scroll_cid)
                    .and_then(|&(_, laid_y)| layout.cards.get(&n.id).map(|&r| (r, laid_y)));
                if let (Some((card_r, laid_y)), Some(&cv)) = (fresh_card, layout.col_views.get(&scroll_cid)) {
                    let vpad = crate::page::BOARD_COL_REVEAL_PAD;
                    let card_top_in_col = (card_r[1] - cv[1]) + laid_y;
                    let vis_top = card_top_in_col - from_y;
                    let vis_bot = vis_top + card_r[3];
                    let delta = if vis_top < vpad {
                        vis_top - vpad
                    } else if vis_bot > cv[3] - vpad {
                        vis_bot - (cv[3] - vpad)
                    } else {
                        0.0
                    };
                    if delta.abs() > 0.5 {
                        let content_h = layout.col_content_h.get(&scroll_cid).copied().unwrap_or(0.0);
                        let max_y = (content_h - cv[3]).max(0.0);
                        let next_y = (from_y + delta).clamp(0.0, max_y);
                        if (next_y - from_y).abs() > 0.5 {
                            v_target = Some(next_y);
                        }
                    }
                } else {
                    v_fallback = true;
                }
            }
            (h_target, h_fallback, v_target, v_fallback)
        };

        if let Some(next_x) = h_target {
            let sk = self.vk("board-scroll");
            if reduced {
                self.board.scroll_x.set(next_x);
                self.board.row_glide = None;
                tx.scroll_to_instant(sk, next_x, 0.0);
            } else {
                self.board.row_glide = Some((next_x, now));
                tx.animated();
                tx.scroll_to(sk, next_x, 0.0);
            }
        } else if h_fallback {
            tx.scroll_into_view(self.vk(&format!("board-col-host:{cid}")));
        }

        if let Some(next_y) = v_target {
            let raw_key = if scroll_cid == LANES_SCROLL_ID {
                "board-lanes-scroll".to_string()
            } else {
                format!("board-col-scroll:{scroll_cid}")
            };
            let key = self.vk(&raw_key);
            if reduced {
                self.board.col_scroll.borrow_mut().insert(scroll_cid, next_y);
                self.board.col_glide.remove(&scroll_cid);
                tx.scroll_to_instant(key, 0.0, next_y);
            } else {
                self.board.col_glide.insert(scroll_cid, (next_y, now));
                tx.animated();
                tx.scroll_to(key, 0.0, next_y);
            }
        } else if v_fallback {
            let row = matches!(model.find_card_slot(i), Some((board::SlotParent::Card(_), _)));
            let raw = if row { format!("board-subtask:{}", n.id) } else { card_key(n.id) };
            tx.scroll_into_view(self.vk(&raw));
        }
    }

    /// Selects item `i` in `t` and scrolls it into view (without stealing focus from Find).
    fn board_select_and_show(&mut self, i: usize, t: &map::Tree, tx: &mut Tx) {
        let id = t.nodes[i].id;
        self.board_select(id);
        if crate::focus::on_note(tx) {
            self.keys_to_note(tx);
        }
        self.board_scroll_to_item(i, t, tx);
    }

    /// `Up` (`dir = -1`) and `Down` (`dir = 1`) in Board mode (BRD-025): walks the selected
    /// column's header, top-level cards and unfolded subtask rows; a rail has nothing to walk.
    pub fn board_move_sel_v(&mut self, dir: isize, tx: &mut Tx) {
        self.board_move_sel_v_open(dir, tx);
    }

    /// Picks the height-matched visible card in `next_ci` corresponding to card `cur` in `ci`,
    /// falling back to the same index or last visible card. Shared by `Left`/`Right` and
    /// `Shift+Left`/`Shift+Right`.
    fn board_adjacent_card_target(
        &self,
        t: &map::Tree,
        model: &Board,
        ci: usize,
        cur: usize,
        next_ci: usize,
    ) -> Option<usize> {
        let expanded = if self.board_is_radial() { HashSet::new() } else { self.board_expanded() };
        let filters = self.board_filters();
        let next_col = &model.columns[next_ci];
        let tag_order = self.board_ordered_tags(t, model);
        let lanes = self.board_open_lanes(t, model, filters, &tag_order);
        let vis = match &lanes {
            Some(ls) => next_col.visible_cards_in_lanes(t, &expanded, None, filters, ls),
            None => next_col.visible_cards_filtered(t, &expanded, None, filters),
        };
        if vis.is_empty() {
            return None;
        }
        let layout = self.board.layout.borrow();
        let cur_id = t.nodes[cur].id;
        if let Some(&cur_r) = layout.cards.get(&cur_id) {
            let cur_y = cur_r[1] + cur_r[3] * 0.5;
            vis.iter()
                .map(|&(c, _)| c)
                .find(|&c| layout.cards.get(&t.nodes[c].id).is_some_and(|r| cur_y >= r[1] && cur_y <= r[1] + r[3]))
                .or_else(|| {
                    vis.iter()
                        .map(|&(c, _)| c)
                        .filter_map(|c| {
                            let r = layout.cards.get(&t.nodes[c].id)?;
                            Some((c, ((r[1] + r[3] * 0.5) - cur_y).abs()))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(c, _)| c)
                })
                .or_else(|| vis.last().map(|&(c, _)| c))
        } else {
            let cur_vis = model.columns[ci].visible_cards_filtered(t, &expanded, None, filters);
            let ki = cur_vis.iter().position(|&(c, _)| c == cur).unwrap_or(0);
            vis.get(ki).or_else(|| vis.last()).map(|&(c, _)| c)
        }
    }

    /// `Left` (`dir = -1`) and `Right` (`dir = 1`) in Board mode (BRD-025), walking columns and
    /// rails in row order: from a card picks the visible card at the same vertical height in the
    /// adjacent open column (else its last visible card, else its header); from a header, or into
    /// a rail, selects the adjacent column's header or rail. Clears any active multi-selection.
    pub fn board_move_sel_h(&mut self, dir: isize, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        self.board_clear_multi();
        let t = self.map_tree();
        let model = board::build(&t);
        let Some(cur) = self.board_selected_index(&t) else { return };
        let (ci, is_card) = if let Some(ci) = model.find_column(cur) {
            (ci, false)
        } else if let Some(ci) = model.find_card_column(cur) {
            (ci, true)
        } else {
            return;
        };
        let Some(next_ci) = ci.checked_add_signed(dir).filter(|&k| k < model.columns.len()) else { return };
        let next_col = &model.columns[next_ci];
        let target = if is_card && (self.board_is_radial() || !self.board_is_col_folded(next_col.key_id(&t))) {
            self.board_adjacent_card_target(&t, &model, ci, cur, next_ci)
                .unwrap_or(next_col.heading)
        } else {
            next_col.heading
        };
        self.board_select_and_show(target, &t, tx);
    }

    /// `Home` (BRD-025): selects the first column's header (or rail) and glides smoothly to it.
    pub fn board_home(&mut self, tx: &mut Tx) {
        self.board_select_end_column(false, tx);
    }

    /// `End` (BRD-025): selects the last column's header (or rail) and glides smoothly to it.
    pub fn board_end(&mut self, tx: &mut Tx) {
        self.board_select_end_column(true, tx);
    }

    fn board_select_end_column(&mut self, last: bool, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        self.board_clear_multi();
        let t = self.map_tree();
        let model = board::build(&t);
        let target = if last { model.columns.last() } else { model.columns.first() };
        if let Some(col) = target {
            self.board_select_and_show(col.heading, &t, tx);
        }
    }

    /// `PageDown` / `PageUp` (BRD-025): smoothly scrolls the selected item's column vertically by
    /// one page (or scrolls `board-scroll` horizontally when that column fits vertically).
    pub fn board_page(&mut self, down: bool, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        let model = board::build(&t);
        let reduced = crate::motion::reduced();
        let now = self.now.get();
        let dir = if down { 1.0 } else { -1.0 };
        let sel_col = if self.board_swimlanes() {
            Some(LANES_SCROLL_ID)
        } else {
            self.board_selected_index(&t).and_then(|cur| {
                model
                    .find_column(cur)
                    .or_else(|| model.find_card_column(cur))
                    .map(|ci| model.columns[ci].key_id(&t))
            })
        };

        let layout = self.board.layout.borrow();
        if let Some(cid) = sel_col
            && let (Some(&cv), Some(&content_h)) = (layout.col_views.get(&cid), layout.col_content_h.get(&cid))
        {
            let max_y = (content_h - cv[3]).max(0.0);
            if max_y > 0.5 {
                let step = crate::reader::page_step(self.b(), cv[3]);
                let cur_y = self.board.col_scroll.borrow().get(&cid).copied().unwrap_or(0.0);
                let from = crate::reader::glide_from(cur_y, self.board.col_glide.get(&cid).copied(), now);
                let to = (from + dir * step).clamp(0.0, max_y);
                drop(layout);
                let raw_key = if cid == LANES_SCROLL_ID {
                    "board-lanes-scroll".to_string()
                } else {
                    format!("board-col-scroll:{cid}")
                };
                let key = self.vk(&raw_key);
                if reduced {
                    self.board.col_scroll.borrow_mut().insert(cid, to);
                    self.board.col_glide.remove(&cid);
                    tx.scroll_to_instant(key, 0.0, to);
                } else {
                    self.board.col_glide.insert(cid, (to, now));
                    tx.scroll_to_with(key, 0.0, to, rune::Spring::new(0.16, 0.0));
                }
                tx.live_only();
                return;
            }
        }
        let vw = if layout.scroll_view[2] > 0.0 { layout.scroll_view[2] } else { layout.view[2] };
        let max_x = (layout.row_w - vw).max(0.0);
        drop(layout);
        if max_x > 0.5 {
            let step = (vw - 80.0).max(160.0);
            let cur_x = self.board.scroll_x.get();
            let from = crate::reader::glide_from(cur_x, self.board.row_glide, now);
            let to = (from + dir * step).clamp(0.0, max_x);
            let sk = self.vk("board-scroll");
            if reduced {
                self.board.scroll_x.set(to);
                self.board.row_glide = None;
                tx.scroll_to_instant(sk, to, 0.0);
            } else {
                self.board.row_glide = Some((to, now));
                tx.scroll_to_with(sk, to, 0.0, rune::Spring::new(0.16, 0.0));
            }
            tx.live_only();
        }
    }

    /// `Alt+Up` (`dir = -1`) and `Alt+Down` (`dir = 1`): moves the selected card(s) (or subtask row)
    /// one place within their parent list (BRD-026, decision 0016).
    pub fn board_move_card_v(&mut self, dir: isize, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let cards = self.board_selected_cards(&t, &model);
        if cards.is_empty() {
            return;
        }
        let roots = map::top_level_selection(&t, &cards);
        if roots.is_empty() {
            return;
        }
        if roots.len() > 1 {
            let Some((parent, _)) = model.find_card_slot(roots[0]) else { return };
            if !roots.iter().all(|&r| model.find_card_slot(r).is_some_and(|(p, _)| p == parent)) {
                self.toast("Select cards in one column to reorder vertically", tx);
                return;
            }
            let selected_set: HashSet<usize> = roots.iter().copied().collect();
            let list = model.rest(parent, None);
            let first_pos = list.iter().position(|n| selected_set.contains(n)).unwrap_or(0);
            let rest_before = list[..first_pos].iter().filter(|n| !selected_set.contains(n)).count();
            let rest_total = list.iter().filter(|n| !selected_set.contains(n)).count();
            let Some(next_slot) = rest_before.checked_add_signed(dir) else { return };
            if next_slot > rest_total {
                return;
            }
            let slot = Slot { parent, index: next_slot };
            match board::move_cards_to_slot(self.active_text(), &t, &model, &roots, slot) {
                Ok(sp) => self.board_apply(&t, &sp, tx),
                Err(Some(why)) => self.toast(why, tx),
                Err(None) => {}
            }
            return;
        }
        let cur = roots[0];
        let Some((parent, ki)) = model.find_card_slot(cur) else { return };
        let count = model.rest(parent, None).len();
        let Some(next_ki) = ki.checked_add_signed(dir) else { return };
        if next_ki >= count {
            return;
        }
        let slot = Slot { parent, index: next_ki };
        match board::slot_add(&model, &t, cur, slot) {
            Ok(add) => self.board_run_move(&t, cur, add, None, tx),
            Err(Some(why)) => self.toast(why, tx),
            Err(None) => {}
        }
    }

    /// Picks the outline target that stays in source column `src_ci` after moving `moved` card(s)
    /// to another column: the next remaining visible card at or after the first moved card's
    /// visual slot (falling back to the last remaining visible card), or the source column header
    /// when no visible cards remain.
    fn board_source_stay_target(
        &self,
        t: &map::Tree,
        model: &Board,
        src_ci: usize,
        moved: &[usize],
    ) -> Option<NodeId> {
        let col = model.columns.get(src_ci)?;
        let expanded = if self.board_is_radial() { HashSet::new() } else { self.board_expanded() };
        let filters = self.board_filters();
        let tag_order = self.board_ordered_tags(t, model);
        let lanes = self.board_open_lanes(t, model, filters, &tag_order);
        let vis: Vec<usize> = match &lanes {
            Some(ls) => col.visible_cards_in_lanes(t, &expanded, None, filters, ls),
            None => col.visible_cards_filtered(t, &expanded, None, filters),
        }
        .into_iter()
        .map(|(n, _)| n)
        .collect();
        let is_moved = |n: usize| moved.iter().any(|&m| n >= m && n < t.nodes[m].end);
        let first_pos = vis.iter().position(|&n| is_moved(n)).unwrap_or(0);
        let remaining: Vec<usize> = vis.into_iter().filter(|&n| !is_moved(n)).collect();
        remaining
            .get(first_pos)
            .or_else(|| remaining.last())
            .map(|&n| t.nodes[n].id)
            .or_else(|| Some(col.key_id(t)))
    }

    /// `Alt+Left` (`dir = -1`) and `Alt+Right` (`dir = 1`): moves the selected card(s) to the end
    /// of the adjacent column (keeping the outline in the source column), or moves the selected
    /// column(s) left/right (BRD-026, decision 0016).
    pub fn board_move_h(&mut self, dir: isize, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let sel_cols = self.board_selected_columns(&t, &model);
        if sel_cols.len() > 1 {
            let sel_set: HashSet<usize> = sel_cols.iter().copied().collect();
            let first_ci = model.columns.iter().position(|c| sel_set.contains(&c.heading)).unwrap_or(0);
            let rest_before = model.columns[..first_ci].iter().filter(|c| !sel_set.contains(&c.heading)).count();
            let rest_total = model.columns.iter().filter(|c| !sel_set.contains(&c.heading)).count();
            let Some(next_slot) = rest_before.checked_add_signed(dir) else { return };
            if next_slot > rest_total {
                return;
            }
            match board::move_columns_to_slot(self.active_text(), &t, &model, &sel_cols, next_slot) {
                Ok(sp) => self.board_apply(&t, &sp, tx),
                Err(Some(why)) => self.toast(why, tx),
                Err(None) => {}
            }
            return;
        }
        if sel_cols.len() == 1 {
            let col_node = sel_cols[0];
            let Some(ci) = model.find_column(col_node) else { return };
            let Some(next_ci) = ci.checked_add_signed(dir) else { return };
            if next_ci >= model.columns.len() {
                return;
            }
            match board::column_add(&model, &t, col_node, next_ci) {
                Ok(add) => self.board_run_move(&t, col_node, add, None, tx),
                Err(Some(why)) => self.toast(why, tx),
                Err(None) => {}
            }
            return;
        }
        let sel_cards = self.board_selected_cards(&t, &model);
        if sel_cards.len() > 1 {
            let anchor_card = self
                .board_selected_index(&t)
                .filter(|cur| sel_cards.contains(cur))
                .unwrap_or(sel_cards[0]);
            let Some(src_ci) = model.find_card_column(anchor_card) else { return };
            let Some(next_ci) = src_ci.checked_add_signed(dir) else { return };
            let Some(target_col) = model.columns.get(next_ci) else { return };
            let stay_id = self.board_source_stay_target(&t, &model, src_ci, &sel_cards);
            let slot = Slot { parent: SlotParent::Column(next_ci), index: target_col.cards.len() };
            match board::move_cards_to_slot(self.active_text(), &t, &model, &sel_cards, slot) {
                Ok(sp) => {
                    self.board_apply(&t, &sp, tx);
                    self.board_clear_multi();
                    let new_t = self.map_tree();
                    if let Some(stay_next) = stay_id.and_then(|sid| map::follow(&t, &new_t, &sp, sid)) {
                        self.board_select(stay_next);
                        self.board.pending_reveal = Some(stay_next);
                        tx.wake_after(std::time::Duration::ZERO);
                    }
                }
                Err(Some(why)) => self.toast(why, tx),
                Err(None) => {}
            }
            return;
        }
        if let Some(&cur) = sel_cards.first() {
            let Some(src_ci) = model.find_card_column(cur) else { return };
            let Some(next_ci) = src_ci.checked_add_signed(dir) else { return };
            let Some(target_col) = model.columns.get(next_ci) else { return };
            let stay_id = self.board_source_stay_target(&t, &model, src_ci, &[cur]);
            let want = Slot { parent: SlotParent::Column(next_ci), index: target_col.cards.len() };
            if let Some(allowed) = board::nearest_allowed(&model, &t, cur, want) {
                match board::slot_add(&model, &t, cur, allowed) {
                    Ok(add) => self.board_run_move(&t, cur, add, stay_id, tx),
                    Err(Some(why)) => self.toast(why, tx),
                    Err(None) => {}
                }
            } else if let Some(why) = board::slot_refusal(&model, &t, cur, want) {
                self.toast(why, tx);
            }
        }
    }

    /// Moves card `id` (or the entire multi-card selection when `id` is part of it) to the end of
    /// the column identified by `target_col_key_id`, keeping the outline in the source column when
    /// moving across columns (BRD-028, decision 0016).
    pub fn board_move_card_to_column(&mut self, id: NodeId, target_col_key_id: u64, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let Some(target_ci) = model.columns.iter().position(|c| c.key_id(&t) == target_col_key_id) else { return };
        let sel_cards = self.board_selected_cards(&t, &model);
        if !self.board.multi_sel.is_empty() && self.board.multi_sel.contains(&id) && sel_cards.len() > 1 {
            let anchor_card = t
                .find(id)
                .filter(|cur| sel_cards.contains(cur))
                .or_else(|| self.board_selected_index(&t).filter(|cur| sel_cards.contains(cur)))
                .unwrap_or(sel_cards[0]);
            let src_ci = model.find_card_column(anchor_card);
            let stay_id = src_ci
                .filter(|&s| s != target_ci)
                .and_then(|s| self.board_source_stay_target(&t, &model, s, &sel_cards));
            let want = Slot { parent: SlotParent::Column(target_ci), index: model.columns[target_ci].cards.len() };
            match board::move_cards_to_slot(self.active_text(), &t, &model, &sel_cards, want) {
                Ok(sp) => {
                    self.board_apply(&t, &sp, tx);
                    if stay_id.is_some() {
                        self.board_clear_multi();
                        let new_t = self.map_tree();
                        if let Some(stay_next) = stay_id.and_then(|sid| map::follow(&t, &new_t, &sp, sid)) {
                            self.board_select(stay_next);
                            self.board.pending_reveal = Some(stay_next);
                            tx.wake_after(std::time::Duration::ZERO);
                        }
                    }
                }
                Err(Some(why)) => self.toast(why, tx),
                Err(None) => {}
            }
            return;
        }
        let Some(cur) = t.find(id) else { return };
        let src_ci = model.find_card_column(cur);
        let stay_id = src_ci
            .filter(|&s| s != target_ci)
            .and_then(|s| self.board_source_stay_target(&t, &model, s, &[cur]));
        let want = Slot { parent: SlotParent::Column(target_ci), index: model.columns[target_ci].cards.len() };
        if let Some(allowed) = board::nearest_allowed(&model, &t, cur, want) {
            if !board::is_same_slot(&model, cur, allowed) {
                match board::slot_add(&model, &t, cur, allowed) {
                    Ok(add) => self.board_run_move(&t, cur, add, stay_id, tx),
                    Err(Some(why)) => self.toast(why, tx),
                    Err(None) => {}
                }
            }
        } else if let Some(why) = board::slot_refusal(&model, &t, cur, want) {
            self.toast(why, tx);
        }
    }

    fn board_run_move(&mut self, t: &map::Tree, cur: usize, add: map::Add, stay_id: Option<NodeId>, tx: &mut Tx) {
        let old_id = t.nodes[cur].id;
        let is_head = t.nodes[cur].parent == Some(map::ROOT) && board::is_heading(t, cur);
        let old_model = board::build(t);
        let old_col = (!is_head)
            .then(|| old_model.find_card_column(cur).map(|ci| old_model.columns[ci].key_id(t)))
            .flatten();
        let old_rect: Option<([f32; 2], [f32; 2])> = if !is_head {
            if let Hold::Settling { what: crate::board_drag::Held::Card(cid), from, to, size, start, awaiting_target, .. } = self.board.hold
                && cid == old_id
            {
                let pos = if awaiting_target {
                    from
                } else {
                    let frac = ((self.now.get() - start) / crate::board_drag::SETTLE_SECS).clamp(0.0, 1.0) as f32;
                    let k = crate::board_drag::ease_out(frac);
                    [from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k]
                };
                Some((pos, size))
            } else {
                let l = self.board.layout.borrow();
                l.cards.get(&old_id).map(|r| ([r[0] - l.view[0], r[1] - l.view[1]], [r[2], r[3]]))
            }
        } else {
            None
        };
        match map::move_to(self.active_text(), t, cur, add) {
            Ok(splice) => {
                self.board_apply(t, &splice, tx);
                let new_t = self.map_tree();
                let moved_id = map::follow(t, &new_t, &splice, old_id).or_else(|| self.board_selected());
                let stay_next = stay_id.and_then(|sid| map::follow(t, &new_t, &splice, sid));
                if stay_id.is_some() {
                    self.board_clear_multi();
                    if let Some(sid) = stay_next {
                        self.board_select(sid);
                    }
                }
                // Drop stale layout entries for the moved item so post-layout slide / reveal uses
                // fresh column geometry and updated `col_content_h`.
                {
                    let mut l = self.board.layout.borrow_mut();
                    l.cards.remove(&old_id);
                    l.card_scroll.remove(&old_id);
                    if let Some(id) = moved_id {
                        l.cards.remove(&id);
                        l.card_scroll.remove(&id);
                    }
                }
                let new_model = board::build(&new_t);
                let new_col = moved_id
                    .and_then(|id| new_t.find(id))
                    .and_then(|i| new_model.find_card_column(i))
                    .map(|ci| new_model.columns[ci].key_id(&new_t));
                let dest_folded = new_col.is_some_and(|cid| self.board_is_col_folded(cid));
                let reveal_target = if stay_id.is_some() { stay_next } else { moved_id };
                if !is_head
                    && !crate::motion::reduced()
                    && !dest_folded
                    && old_col.is_some()
                    && new_col.is_some()
                    && old_col != new_col
                    && let (Some(id), Some((from, size))) = (moved_id, old_rect)
                {
                    self.board.pending_reveal = reveal_target;
                    self.start_key_slide(id, from, size, tx);
                } else {
                    self.board.pending_reveal = reveal_target;
                    tx.wake_after(std::time::Duration::ZERO);
                }
            }
            Err(Some(why)) => self.toast(why, tx),
            Err(None) => {}
        }
    }

    /// `x` (BRD-027, decision 0016): toggles task checkbox on the currently selected card(s).
    pub fn board_toggle_selected_task(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let cards = self.board_selected_cards(&t, &model);
        if cards.is_empty() {
            return;
        }
        if cards.len() > 1 {
            if let Some(sp) = map::toggle_tasks_many(self.active_text(), &t, &cards) {
                self.board_apply(&t, &sp, tx);
            }
            return;
        }
        self.board_toggle_task(t.nodes[cards[0]].id, tx);
    }

    /// Active `4 s` inline draining-Undo row for `view`, if still fresh (`P-MOT-05`).
    pub fn board_inline_undo_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<&BoardInlineUndo> {
        let u = self.board_of(view).inline_undo.as_ref()?;
        if view.is_none() && (!self.board_editable() || !u.origin.matches(self.active_text_key())) {
            return None;
        }
        if let Some(sp) = view {
            if u.origin.path() != sp.note {
                return None;
            }
        }
        if self.now.get() - u.started_at >= crate::motion::INLINE_UNDO_SECS {
            return None;
        }
        Some(u)
    }

    /// Active `4 s` inline draining-Undo row for the current Board note, if still fresh (`P-MOT-05`).
    pub fn board_inline_undo(&self) -> Option<&BoardInlineUndo> {
        self.board_inline_undo_of(None)
    }

    /// Captures a board card's pre-delete slot coordinates (`col_idx`, top-level `slot_idx`,
    /// optional `(parent_id, sub_idx)`, and primary swimlane tag) before applying a delete splice.
    fn capture_board_delete_slot(
        t: &map::Tree,
        model: &Board,
        node: usize,
    ) -> Option<(usize, usize, Option<(NodeId, usize)>, Option<String>)> {
        let ci = model.find_card_column(node)?;
        let lane_tag = model.card(node).and_then(|c| c.primary_tag(t));
        match model.find_card_slot(node)? {
            (SlotParent::Column(_), idx) => Some((ci, idx, None, lane_tag)),
            (SlotParent::Card(parent_node), sub_idx) => {
                let parent_id = t.nodes[parent_node].id;
                let top_idx = model.columns[ci]
                    .cards
                    .iter()
                    .position(|c| c.find(node).is_some())
                    .map_or(model.columns[ci].cards.len(), |p| p + 1);
                Some((ci, top_idx, Some((parent_id, sub_idx)), lane_tag))
            }
        }
    }

    /// Arms the `4 s` inline draining-Undo row in place after `board_apply` completes (`P-MOT-05`).
    fn arm_board_inline_undo(
        &mut self,
        slot: Option<(usize, usize, Option<(NodeId, usize)>, Option<String>)>,
        message: String,
        tx: &mut Tx,
    ) {
        let Some((ci, slot_idx, parent_sub, lane_tag)) = slot else { return };
        if !self.board_editable() {
            return;
        }
        let (new_t, new_model) = self.board_model();
        let Some(col_data) = new_model.columns.get(ci) else { return };
        let col_id = col_data.key_id(&new_t);
        self.board.inline_undo = Some(BoardInlineUndo {
            origin: self.active_text_key().to_owned(),
            col_id,
            slot_idx,
            parent_sub,
            lane_tag,
            message,
            started_at: self.now.get(),
        });
        if crate::motion::reduced() {
            tx.wake_after(std::time::Duration::from_secs_f64(crate::motion::INLINE_UNDO_SECS));
        } else {
            tx.wake_after(std::time::Duration::from_millis(33));
        }
    }

    /// Click handler for the Board inline draining-Undo row: verifies the note has not changed
    /// since the card delete and invokes `board_undo` to restore the card(s) in place (`P-MOT-05`).
    pub fn board_undo_inline(&mut self, tx: &mut Tx) {
        let Some(u) = self.board.inline_undo.take() else { return };
        if !self.board_editable() || !u.origin.matches(self.active_text_key()) {
            return;
        }
        self.board_undo(false, tx);
    }

    /// `Delete` / `Backspace` (BRD-027, decision 0016): deletes the selected card(s) with Map's
    /// toast and an inline `4 s` draining `UndoRow` in the deleted card's slot (`P-MOT-05`), or
    /// the selected column(s) as the column's own delete button does (`BRD-009`).
    pub fn board_delete(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let cols = self.board_selected_columns(&t, &model);
        if !cols.is_empty() {
            let ids: Vec<NodeId> = cols.iter().map(|&i| t.nodes[i].id).collect();
            self.board_delete_columns(&ids, tx);
            return;
        }
        let cards = self.board_selected_cards(&t, &model);
        if cards.is_empty() {
            return;
        }
        let roots = map::top_level_selection(&t, &cards);
        if roots.len() > 1 {
            let n = roots.len();
            let slot = roots.first().and_then(|&first| Self::capture_board_delete_slot(&t, &model, first));
            match map::delete_many(self.active_text(), &t, &roots) {
                Ok(sp) => {
                    self.board_clear_multi();
                    self.board_apply(&t, &sp, tx);
                    self.arm_board_inline_undo(slot, format!("Deleted {n} cards"), tx);
                    let undo = self.keymap.label("board.undo");
                    self.toast(&format!("Deleted {n} cards · {undo} to undo"), tx);
                }
                Err(Some(why)) => self.toast(why, tx),
                Err(None) => {}
            }
            return;
        }
        let Some(&i) = roots.first() else { return };
        let slot = Self::capture_board_delete_slot(&t, &model, i);
        // The card's title as the card draws it, without its edge `#tag`s.
        let label = match model.card(i) {
            Some(card) => board::card_face(&t, card).title.iter().map(|r| r.t.as_str()).collect::<String>(),
            None => t.nodes[i].label.clone(),
        };
        let label = label.trim();
        let inline_msg = if label.is_empty() {
            "Deleted card".to_string()
        } else {
            format!("Deleted “{label}”")
        };
        match map::delete(self.active_text(), &t, i) {
            Ok((s, n)) => {
                self.board_clear_multi();
                self.board_apply(&t, &s, tx);
                self.arm_board_inline_undo(slot, inline_msg, tx);
                if n > 1 || t.nodes[i].card() {
                    let nodes = if n == 1 { "1 node".to_string() } else { format!("{n} nodes") };
                    let undo = self.keymap.label("board.undo");
                    self.toast(&format!("Deleted {nodes} · {undo} to undo"), tx);
                }
            }
            Err(Some(why)) => self.toast(why, tx),
            Err(None) => {}
        }
    }

    /// Deletes the column headings `ids` and their subtrees in one shared undo step (`BRD-009`),
    /// from the column mini-bar or `Delete` on selected headers, clearing folded/layout/
    /// multi-selection state and surfacing an Undo toast so `Ctrl+Z` restores the columns and all
    /// their cards cleanly.
    pub fn board_delete_columns(&mut self, ids: &[NodeId], tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let heads: Vec<usize> =
            model.columns.iter().filter(|c| ids.contains(&c.key_id(&t))).map(|c| c.heading).collect();
        let Some(&first) = heads.first() else { return };
        let label = t.nodes[first].label.trim().to_string();
        match map::delete_many(self.active_text(), &t, &heads) {
            Ok(s) => {
                for &h in &heads {
                    let id = t.nodes[h].id;
                    if let Some(rel) = self.active.as_deref()
                        && let Some(set) = self.board.folded_cols.get_mut(rel)
                    {
                        set.remove(&id);
                    }
                    let mut l = self.board.layout.borrow_mut();
                    l.cols.remove(&id);
                    l.heads.remove(&id);
                    l.head_rel.remove(&id);
                    l.col_views.remove(&id);
                }
                self.board_clear_multi();
                self.board_apply(&t, &s, tx);
                self.board_ensure_selection();
                let undo = self.keymap.label("board.undo");
                let msg = match heads.len() {
                    1 if label.is_empty() => format!("Deleted column · {undo} to undo"),
                    1 => format!("Deleted column “{label}” · {undo} to undo"),
                    n => format!("Deleted {n} columns · {undo} to undo"),
                };
                self.toast(&msg, tx);
            }
            Err(Some(why)) => self.toast(why, tx),
            Err(None) => {}
        }
    }

    /// `Ctrl+C` (BRD-027, decision 0016): copies the selected card(s)' Markdown (or column header(s)'
    /// own line).
    pub fn board_copy(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let cards = self.board_selected_cards(&t, &model);
        if !cards.is_empty() {
            let roots = map::top_level_selection(&t, &cards);
            if roots.len() > 1 {
                let src = self.active_text();
                let joined: Vec<String> = roots.iter().map(|&i| map::markdown(src, &t, i, true)).collect();
                tx.copy(joined.join("\n"));
                self.toast(&format!("Copied {} cards", roots.len()), tx);
            } else if let Some(&i) = roots.first() {
                let md = map::markdown(self.active_text(), &t, i, true);
                tx.copy(md);
                self.toast("Copied", tx);
            }
            return;
        }
        let cols = self.board_selected_columns(&t, &model);
        if cols.len() > 1 {
            let src = self.active_text();
            let joined: Vec<String> = cols.iter().map(|&i| map::markdown(src, &t, i, false)).collect();
            tx.copy(joined.join("\n"));
            self.toast(&format!("Copied {} columns", cols.len()), tx);
        } else if let Some(&i) = cols.first() {
            let md = map::markdown(self.active_text(), &t, i, false);
            tx.copy(md);
            self.toast("Copied", tx);
        }
    }

    /// `Ctrl+Z` and `Ctrl+Shift+Z` / `Ctrl+Y` (BRD-027): note's shared undo/redo history.
    pub fn board_undo(&mut self, redo: bool, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        self.board.inline_undo = None;
        let rel = self.active.clone();
        let old = self.map_tree();
        let Some(before) = self.undo_note(redo) else { return };
        let s = map::diff(&before, self.active_text());
        let (t, model) = self.board_model();
        if let Some(v) = self.map_view_mut() {
            v.follow(&old, &t, &s);
        }
        self.board_enforce_kanban(Some(tx));
        if self.mode != Mode::Board {
            if let Some(rel) = rel {
                self.board_follow_expanded(&rel, &old, &t, &s);
            }
            return;
        }
        let expanded = self.board_expanded();
        let changed = t.nodes.iter().position(|n| !n.own.is_empty() && s.written().contains(&n.own.start));
        let item = changed
            .and_then(|c| board::item_of(&t, &model, &expanded, c))
            .or_else(|| self.board_selected_index(&t));
        if let Some(item) = item {
            self.board_select_and_show(item, &t, tx);
        }
        if let Some(rel) = rel {
            self.board_follow_expanded(&rel, &old, &t, &s);
        }
    }

    /// `Ctrl+Enter` (BRD-027): follows the selected card's first link.
    pub fn board_follow_link(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        let Some(i) = self.board_selected_index(&t) else { return };
        let map::Body::Runs(runs) = &t.nodes[i].body else { return };
        match runs.iter().filter(|r| r.img.is_none()).find_map(|r| r.link.clone()) {
            Some(crate::blocks::Link::Wiki(w)) => self.open_link(w.trim(), tx),
            Some(crate::blocks::Link::Anchor(a)) => self.go_anchor(&a, tx),
            Some(crate::blocks::Link::Tag(tag)) => self.board_toggle_tag_filter(&tag, tx),
            Some(crate::blocks::Link::Url(u)) => self.follow(&u, tx),
            None => {}
        }
    }

    /// `Esc` in Board mode (BRD-019, BRD-030, decision 0016): cancels an active hold, else the new
    /// column draft, else clears multi-selection, else dismisses notice, else closes Find, else
    /// clears active ephemeral board filters, else runs `app.escape`. The open Tags menu is a
    /// layer, so its Esc never reaches here.
    pub fn board_escape(&mut self, tx: &mut Tx) -> bool {
        if self.board_escape_hold(tx) {
            return true;
        }
        if self.board_cancel_new_column(tx) {
            return true;
        }
        if self.board_clear_multi() {
            return true;
        }
        if self.active_view == crate::note_view::ViewId::Primary && self.dismiss_notice() {
            return true;
        }
        if self.reader.find.open {
            self.board.find_card_scrolled.borrow_mut().take();
            self.close_find(tx);
            return true;
        }
        if self.board_clear_filters(tx) {
            return true;
        }
        self.escape(tx)
    }

    /// Opens the card context menu at `at` (or below the card for keyboard Shift+F10, BRD-028).
    pub fn board_card_menu(&mut self, id: NodeId, at: Option<(f32, f32)>, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        let Some(i) = t.find(id) else { return };
        let model = board::build(&t);
        if model.card(i).is_none() {
            return;
        }
        if !self.board.multi_sel.contains(&id) {
            self.board_clear_multi();
            self.board_select(id);
        }
        let pos = at.unwrap_or_else(|| {
            let raw = self
                .board
                .layout
                .borrow()
                .cards
                .get(&id)
                .map_or((300.0, 140.0), |r| (r[0] + 12.0, r[1] + r[3] + 4.0));
            self.view_layout_point_to_window(raw)
        });
        self.open_menu(crate::layer::MenuOf::BoardCard(id), pos, tx);
    }

    /// Opens the column context menu at `at` (or below the header for keyboard Shift+F10).
    pub fn board_column_menu(&mut self, id: NodeId, at: Option<(f32, f32)>, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        let Some(i) = t.find(id) else { return };
        let model = board::build(&t);
        if !model.columns.iter().any(|c| c.heading == i) {
            return;
        }
        if !self.board.multi_sel.contains(&id) {
            self.board_clear_multi();
            self.board_select(id);
        }
        let pos = at.unwrap_or_else(|| {
            let raw = self
                .board
                .layout
                .borrow()
                .heads
                .get(&id)
                .map_or((300.0, 140.0), |r| (r[0] + 12.0, r[1] + r[3] + 4.0));
            self.view_layout_point_to_window(raw)
        });
        self.open_menu(crate::layer::MenuOf::BoardColumn(id), pos, tx);
    }

    /// Find matches on the board: column titles and all task cards (including folded subtasks) in
    /// note order (BRD-030).
    pub fn board_hits(&self) -> Vec<crate::map_find::Hit> {
        let Ok(Some(matcher)) = self.find_matcher() else { return Vec::new() };
        let t = self.map_tree();
        let model = board::build(&t);
        let mut out = Vec::new();
        let mut visit = |i: usize| {
            if out.len() >= crate::md::FIND_MATCH_CAP {
                return;
            }
            let n = &t.nodes[i];
            if let Some(text) = crate::map_find::label_text(n) {
                for k in 0..matcher.find_ranges(&text).len() {
                    out.push(crate::map_find::Hit { node: i, pid: None, k });
                    if out.len() >= crate::md::FIND_MATCH_CAP {
                        break;
                    }
                }
            }
        };
        for col in &model.columns {
            visit(col.heading);
            for c in col.all_cards() {
                visit(c);
            }
        }
        out
    }

    /// First board match at or after the selected board item (BRD-030).
    pub(crate) fn board_first_hit(&self, hits: &[crate::map_find::Hit]) -> usize {
        let t = self.map_tree();
        let sel = self.board_selected_index(&t).unwrap_or(0);
        hits.iter().position(|h| h.node >= sel).unwrap_or(0)
    }

    /// Selects and scrolls to the current Board Find match, unfolding ancestor cards and a folded
    /// column holding it, and clearing conflicting ephemeral filters if needed (BRD-030).
    pub(crate) fn board_show_hit(&mut self, tx: &mut Tx) {
        let hits = self.board_hits();
        if let Some(h) = hits.get(self.reader.find.cur) {
            let t = self.map_tree();
            let model = board::build(&t);
            if h.node < t.nodes.len() {
                if let Some(rel) = self.active.clone()
                    && let Some(card) = model.card(h.node)
                {
                    if self.board.hide_done.contains(&rel) && board::task_state(&t, h.node) == Some(crate::blocks::Task::Done) {
                        self.board.hide_done.remove(&rel);
                    }
                    if let Some(tg) = self.board.tag_filter.get(&rel)
                        && !card.has_tag(&t, tg)
                    {
                        self.board.tag_filter.remove(&rel);
                    }
                    match card.primary_tag(&t) {
                        Some(pt) => {
                            let lower = pt.to_ascii_lowercase();
                            if let Some(set) = self.board.hidden_tags.get_mut(&rel) {
                                set.remove(&lower);
                            }
                            if let Some(fl) = self.board.folded_lanes.get_mut(&rel) {
                                fl.remove(&format!("tag:{lower}"));
                            }
                        }
                        None => {
                            self.board.hide_untagged.remove(&rel);
                            if let Some(fl) = self.board.folded_lanes.get_mut(&rel) {
                                fl.remove("untagged");
                            }
                        }
                    }
                }
                self.board_expand_ancestors(h.node, &t, &model);
                // A match on a card in a folded column opens its rail, as a folded lane opens,
                // and shows the card once the column has laid out.
                if let Some(cid) = model
                    .find_card_column(h.node)
                    .map(|ci| model.columns[ci].key_id(&t))
                    .filter(|&cid| self.board_is_col_folded(cid))
                    && let Some(set) = self.active.as_deref().and_then(|rel| self.board.folded_cols.get_mut(rel))
                {
                    set.remove(&cid);
                    self.board.layout.borrow_mut().cols.remove(&cid);
                    self.board_start_fold_glide(HashSet::from([cid]), tx);
                    self.board_select(t.nodes[h.node].id);
                    self.board.pending_reveal = Some(t.nodes[h.node].id);
                    tx.wake_after(std::time::Duration::ZERO);
                    return;
                }
                self.board_select_and_show(h.node, &t, tx);
            }
        }
    }

    /// Outline click in Board mode (BRD-030): selects that heading's column header and scrolls it
    /// into view.
    pub fn board_jump(&mut self, line: usize, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let t = self.map_tree();
        let model = board::build(&t);
        let expanded = self.board_expanded();
        if let Some(item) = board::item_of(&t, &model, &expanded, t.at_line(line)) {
            self.board_select_and_show(item, &t, tx);
            self.keys_to_note(tx);
        }
    }

    /// Opens the Kanban card input-multiselect Tag Picker (`t`, `Layer::TagPicker`) for the
    /// currently selected card(s). Split into `Board` and `All notes` sections.
    pub fn board_open_tag_picker(&mut self, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let targets: Vec<NodeId> = self
            .board_selected_cards(&t, &model)
            .into_iter()
            .map(|i| t.nodes[i].id)
            .collect();
        if targets.is_empty() {
            return;
        }
        self.board_open_tag_picker_for(targets, tx);
    }

    /// Opens the Tag Picker modal for explicit card `targets`.
    pub fn board_open_tag_picker_for(&mut self, targets: Vec<NodeId>, tx: &mut Tx) {
        if !self.board_editable() || targets.is_empty() {
            return;
        }
        let (t, model) = self.board_model();
        let target_indices: Vec<usize> = targets.iter().filter_map(|&id| t.find(id)).filter(|&i| model.card(i).is_some()).collect();
        if target_indices.is_empty() {
            return;
        }
        // Tags present on all targeted cards form the initial checked state.
        let mut initial = board::card_tags(&t, target_indices[0]);
        for &idx in &target_indices[1..] {
            let other: HashSet<String> = board::card_tags(&t, idx).into_iter().map(|s| s.to_ascii_lowercase()).collect();
            initial.retain(|tg| other.contains(&tg.to_ascii_lowercase()));
        }
        let board_tags = model.all_board_tags(&t);
        let board_set: HashSet<String> = board_tags.iter().map(|(tg, _)| tg.to_ascii_lowercase()).collect();
        let active_rel = self.active.clone().unwrap_or_default();
        let vault_tags: Vec<(String, usize)> = if let Some(vault) = self.vault.as_ref() {
            self.search
                .borrow_mut()
                .all_tags_excluding(vault, &active_rel)
                .into_iter()
                .filter(|(tg, _)| !board_set.contains(&tg.to_ascii_lowercase()))
                .collect()
        } else {
            Vec::new()
        };
        let picker = crate::layer::TagPicker {
            targets,
            selected: initial.clone(),
            initial,
            board_tags,
            vault_tags,
            q: rune::TextEdit::new(""),
            idx: 0,
        };
        self.open_layer(crate::layer::Layer::TagPicker(picker), tx);
        tx.focus("tag-picker-input", false);
    }

    /// Clears any explicit multi-selection and range anchor. Returns `true` if any selected items
    /// were cleared.
    pub fn board_clear_multi(&mut self) -> bool {
        let had = !self.board.multi_sel.is_empty();
        self.board.multi_sel.clear();
        self.board.multi_anchor = None;
        had
    }

    /// True when `id` is in the explicit selection set for `view`.
    pub fn board_is_multi_selected_of(&self, view: Option<&crate::note_view::NoteViewSpec>, id: NodeId) -> bool {
        self.board_of(view).multi_sel.contains(&id)
    }

    /// True when `id` is in the explicit selection set (may also be the focused item).
    pub fn board_is_multi_selected(&self, id: NodeId) -> bool {
        self.board_is_multi_selected_of(None, id)
    }

    /// Returns all currently selected card indices in document order for `view`.
    pub(crate) fn board_selected_cards_of(&self, view: Option<&crate::note_view::NoteViewSpec>, t: &map::Tree, model: &Board) -> Vec<usize> {
        let board = self.board_of(view);
        if !board.multi_sel.is_empty() {
            let mut indices: Vec<usize> = board
                .multi_sel
                .iter()
                .filter_map(|&id| t.find(id))
                .filter(|&i| model.card(i).is_some())
                .collect();
            indices.sort_unstable();
            indices.dedup();
            return indices;
        }
        if let Some(cur) = self.board_selected_index_of(view, t)
            && model.card(cur).is_some()
        {
            return vec![cur];
        }
        Vec::new()
    }

    /// Returns all currently selected card indices in document order (homogeneous: empty when
    /// columns are explicitly selected). When `multi_sel` is non-empty, returns ONLY valid cards
    /// from `multi_sel`; falls back to keyboard focus only when `multi_sel` is empty.
    pub(crate) fn board_selected_cards(&self, t: &map::Tree, model: &Board) -> Vec<usize> {
        self.board_selected_cards_of(None, t, model)
    }

    /// Returns all currently selected column heading indices in document order for `view`.
    pub(crate) fn board_selected_columns_of(&self, view: Option<&crate::note_view::NoteViewSpec>, t: &map::Tree, model: &Board) -> Vec<usize> {
        let board = self.board_of(view);
        if !board.multi_sel.is_empty() {
            let mut indices: Vec<usize> = board
                .multi_sel
                .iter()
                .filter_map(|&id| t.find(id))
                .filter(|&i| model.find_column(i).is_some())
                .collect();
            indices.sort_unstable();
            indices.dedup();
            return indices;
        }
        if let Some(cur) = self.board_selected_index_of(view, t)
            && model.find_column(cur).is_some()
        {
            return vec![cur];
        }
        Vec::new()
    }

    /// Returns all currently selected column heading indices in document order (homogeneous: empty
    /// when cards are explicitly selected). When `multi_sel` is non-empty, returns ONLY valid
    /// columns from `multi_sel`; falls back to keyboard focus only when `multi_sel` is empty.
    pub(crate) fn board_selected_columns(&self, t: &map::Tree, model: &Board) -> Vec<usize> {
        self.board_selected_columns_of(None, t, model)
    }

    /// Ensures `multi_sel` (and `multi_anchor`) only contains items matching `is_head` (homogeneity
    /// invariant).
    fn board_enforce_multi_kind(&mut self, t: &map::Tree, model: &Board, is_head: bool) {
        let matches = |id: NodeId| {
            t.find(id).is_some_and(|i| {
                if is_head {
                    model.find_column(i).is_some()
                } else {
                    model.card(i).is_some()
                }
            })
        };
        self.board.multi_sel.retain(|&id| matches(id));
        if self.board.multi_anchor.is_some_and(|a| !matches(a)) {
            self.board.multi_anchor = None;
        }
    }

    /// `Ctrl+Click`: toggles `id` in/out of `multi_sel` without moving keyboard focus (`selected`)
    /// and without silently adding the focused item, while preserving homogeneity (cards vs
    /// columns).
    pub fn board_toggle_multi_item(&mut self, id: NodeId, is_head: bool) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        self.board_enforce_multi_kind(&t, &model, is_head);
        if self.board.multi_sel.remove(&id) {
            if self.board.multi_sel.is_empty() {
                self.board.multi_anchor = None;
            }
        } else {
            self.board.multi_sel.insert(id);
            self.board.multi_anchor = Some(id);
        }
    }

    /// `Ctrl+Shift+Space` (`board.toggle-select`): toggles the currently focused card or column
    /// in/out of the explicit selection set while preserving homogeneity.
    pub fn board_toggle_select_current(&mut self) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let Some(cur) = self.board_selected_index(&t) else { return };
        let is_head = model.find_column(cur).is_some();
        let cur_id = t.nodes[cur].id;
        self.board_enforce_multi_kind(&t, &model, is_head);
        if self.board.multi_sel.remove(&cur_id) {
            if self.board.multi_sel.is_empty() {
                self.board.multi_anchor = None;
            }
        } else {
            self.board.multi_sel.insert(cur_id);
            self.board.multi_anchor = Some(cur_id);
        }
    }

    /// `Shift+Click` (`additive = false`: replaces `multi_sel` and moves keyboard focus to `id`)
    /// or `Ctrl+Shift+Click` (`additive = true`: adds range to `multi_sel` without moving keyboard
    /// focus). Always marks BOTH endpoints (`anchor` and `id`).
    pub fn board_range_select_to(&mut self, id: NodeId, is_head: bool, additive: bool) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let matches_kind = |aid: NodeId| {
            t.find(aid).is_some_and(|i| {
                if is_head {
                    model.find_column(i).is_some()
                } else {
                    model.card(i).is_some()
                }
            })
        };
        let anchor = self
            .board
            .multi_anchor
            .filter(|&a| matches_kind(a))
            .or_else(|| self.board_selected().filter(|&a| matches_kind(a)))
            .unwrap_or(id);
        self.board.multi_anchor = Some(anchor);
        if additive {
            self.board_enforce_multi_kind(&t, &model, is_head);
        } else {
            self.board.multi_sel.clear();
        }
        let expanded = if self.board_is_radial() { HashSet::new() } else { self.board_expanded() };
        let filters = self.board_filters();
        let tag_order = self.board_ordered_tags(&t, &model);
        let lanes = self.board_open_lanes(&t, &model, filters, &tag_order);

        if is_head {
            let cols: Vec<NodeId> = model.columns.iter().map(|c| c.key_id(&t)).collect();
            if let (Some(a), Some(b)) = (cols.iter().position(|&c| c == anchor), cols.iter().position(|&c| c == id)) {
                let (lo, hi) = (a.min(b), a.max(b));
                for &cid in &cols[lo..=hi] {
                    self.board.multi_sel.insert(cid);
                }
            } else {
                self.board.multi_sel.insert(anchor);
                self.board.multi_sel.insert(id);
            }
            if !additive {
                self.board_select(id);
            }
            return;
        }

        if let (Some(ai), Some(bi)) = (t.find(anchor), t.find(id))
            && let (Some(ac), Some(bc)) = (model.find_card_column(ai), model.find_card_column(bi))
            && ac == bc
        {
            let vis: Vec<NodeId> = match &lanes {
                Some(ls) => model.columns[ac].visible_cards_in_lanes(&t, &expanded, None, filters, ls),
                None => model.columns[ac].visible_cards_filtered(&t, &expanded, None, filters),
            }
            .into_iter()
            .map(|(n, _)| t.nodes[n].id)
            .collect();
            if let (Some(a), Some(b)) = (vis.iter().position(|&c| c == anchor), vis.iter().position(|&c| c == id)) {
                let (lo, hi) = (a.min(b), a.max(b));
                for &cid in &vis[lo..=hi] {
                    self.board.multi_sel.insert(cid);
                }
                if !additive {
                    self.board_select(id);
                }
                return;
            }
        }
        // Cross-column fallback: include both anchor and target.
        self.board.multi_sel.insert(anchor);
        self.board.multi_sel.insert(id);
        if !additive {
            self.board_select(id);
        }
    }

    /// `Shift+Up` / `Shift+Down` (`board.select-up` / `board.select-down`): extends/contracts
    /// contiguous card selection within the current open column, marking BOTH outgoing/anchor and
    /// incoming cards in `multi_sel` (decision 0016).
    pub fn board_extend_sel_v(&mut self, dir: isize, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let Some(cur) = self.board_selected_index(&t) else { return };
        let Some(ci) = model.find_card_column(cur) else { return };
        let expanded = if self.board_is_radial() { HashSet::new() } else { self.board_expanded() };
        let filters = self.board_filters();
        let tag_order = self.board_ordered_tags(&t, &model);
        let lanes = self.board_open_lanes(&t, &model, filters, &tag_order);
        let vis: Vec<usize> = match &lanes {
            Some(ls) => model.columns[ci].visible_cards_in_lanes(&t, &expanded, None, filters, ls),
            None => model.columns[ci].visible_cards_filtered(&t, &expanded, None, filters),
        }
        .into_iter()
        .map(|(n, _)| n)
        .collect();
        let Some(pos) = vis.iter().position(|&n| n == cur) else { return };
        let Some(next_pos) = pos.checked_add_signed(dir) else { return };
        let Some(&next_node) = vis.get(next_pos) else { return };
        let cur_id = t.nodes[cur].id;
        self.board_enforce_multi_kind(&t, &model, false);
        let apos = self
            .board
            .multi_anchor
            .filter(|_| self.board.multi_sel.contains(&cur_id))
            .and_then(|a| vis.iter().position(|&n| t.nodes[n].id == a))
            .unwrap_or_else(|| {
                self.board.multi_anchor = Some(cur_id);
                pos
            });
        self.board.multi_sel.clear();
        let (lo, hi) = (apos.min(next_pos), apos.max(next_pos));
        for &n in &vis[lo..=hi] {
            self.board.multi_sel.insert(t.nodes[n].id);
        }
        self.board_select_and_show(next_node, &t, tx);
    }

    /// `Shift+Left` / `Shift+Right` (`board.select-left` / `board.select-right`): extends
    /// contiguous column selection across headers and rails in row order, or adds the adjacent
    /// open column's height-matched card when on a card, marking BOTH outgoing and incoming items
    /// (decision 0016).
    pub fn board_extend_sel_h(&mut self, dir: isize, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let (t, model) = self.board_model();
        let Some(cur) = self.board_selected_index(&t) else { return };
        let folded = self.board_folded_cols();
        if let Some(ci) = model.find_column(cur) {
            let cur_id = model.columns[ci].key_id(&t);
            let Some(next_ci) = ci.checked_add_signed(dir).filter(|&k| k < model.columns.len()) else { return };
            let next_node = model.columns[next_ci].heading;
            self.board_enforce_multi_kind(&t, &model, true);
            let apos = self
                .board
                .multi_anchor
                .filter(|_| self.board.multi_sel.contains(&cur_id))
                .and_then(|a| model.columns.iter().position(|c| c.key_id(&t) == a))
                .unwrap_or_else(|| {
                    self.board.multi_anchor = Some(cur_id);
                    ci
                });
            self.board.multi_sel.clear();
            let (lo, hi) = (apos.min(next_ci), apos.max(next_ci));
            for col in &model.columns[lo..=hi] {
                self.board.multi_sel.insert(col.key_id(&t));
            }
            self.board_select_and_show(next_node, &t, tx);
            return;
        }
        // Card cross-column extension: add the height-matched card in the adjacent open column.
        let Some(ci) = model.find_card_column(cur) else { return };
        let mut step_ci = ci;
        let next_ci = loop {
            let Some(cand) = step_ci.checked_add_signed(dir) else { return };
            let Some(c) = model.columns.get(cand) else { return };
            if !folded.contains(&c.key_id(&t)) {
                break cand;
            }
            step_ci = cand;
        };
        let Some(target) = self.board_adjacent_card_target(&t, &model, ci, cur, next_ci) else {
            return;
        };
        let cur_id = t.nodes[cur].id;
        let target_id = t.nodes[target].id;
        self.board_enforce_multi_kind(&t, &model, false);
        self.board.multi_anchor.get_or_insert(cur_id);
        self.board.multi_sel.insert(cur_id);
        self.board.multi_sel.insert(target_id);
        self.board_select_and_show(target, &t, tx);
    }

    /// `Ctrl+A` (`board.select-column-down`): in Column Kanban layout, selects all visible items
    /// from the mouse-hovered card/subtask in the active column (moving keyboard focus to it) or
    /// from the currently selected item down to the end of the column.
    pub fn board_select_column_down(&mut self, tx: &mut Tx) {
        if !self.board_editable() || self.board_is_radial() {
            return;
        }
        let (t, model) = self.board_model();
        let cur = self.board_selected_index(&t);
        let hovered = self.board_hovered_card();
        let ci = cur
            .and_then(|i| model.find_column(i).or_else(|| model.find_card_column(i)))
            .or_else(|| {
                hovered
                    .and_then(|id| t.find(id))
                    .and_then(|i| model.find_card_column(i))
            });
        let Some(ci) = ci else { return };
        if self.board_is_col_folded(model.columns[ci].key_id(&t)) {
            return;
        }
        let expanded = self.board_expanded();
        let filters = self.board_filters();
        let tag_order = self.board_ordered_tags(&t, &model);
        let lanes = self.board_open_lanes(&t, &model, filters, &tag_order);
        let vis: Vec<usize> = match &lanes {
            Some(ls) => model.columns[ci].visible_cards_in_lanes(&t, &expanded, None, filters, ls),
            None => model.columns[ci].visible_cards_filtered(&t, &expanded, None, filters),
        }
        .into_iter()
        .map(|(n, _)| n)
        .collect();
        if vis.is_empty() {
            return;
        }
        let hovered_pos = hovered.and_then(|hid| vis.iter().position(|&n| t.nodes[n].id == hid));
        let start_pos = hovered_pos.or_else(|| {
            cur.and_then(|c| {
                if model.find_column(c) == Some(ci) {
                    Some(0)
                } else {
                    vis.iter().position(|&n| n == c)
                }
            })
        });
        let Some(start_pos) = start_pos else { return };
        let top_node = vis[start_pos];
        self.board.multi_sel.clear();
        for &n in &vis[start_pos..] {
            self.board.multi_sel.insert(t.nodes[n].id);
        }
        self.board.multi_anchor = vis.last().map(|&n| t.nodes[n].id);
        self.board_select_and_show(top_node, &t, tx);
    }

    /// Toggles `tag` in the open Tag Picker's multiselect set (case-insensitive).
    pub fn tag_picker_toggle(&mut self, tag: &str, clear_query: bool) {
        let Some(tp) = self.tag_picker_mut() else { return };
        let clean = sanitize_tag_input(tag);
        if clean.is_empty() {
            return;
        }
        if let Some(pos) = tp.selected.iter().position(|t| t.eq_ignore_ascii_case(&clean)) {
            tp.selected.remove(pos);
        } else {
            tp.selected.push(clean);
        }
        if clear_query && !tp.q.text.is_empty() {
            tp.q = rune::TextEdit::new("");
            tp.idx = 0;
        }
    }

    /// Tab in Tag Picker: autocompletes the highlighted tag name into the search input; if already
    /// completed, toggles that tag and clears the input so multiple tags can be added in one pass.
    pub fn tag_picker_tab(&mut self) {
        let rows = self.tag_picker().map(tag_picker_rows).unwrap_or_default();
        let Some(tp) = self.tag_picker_mut() else { return };
        let Some(row) = rows.get(tp.idx.min(rows.len().saturating_sub(1))) else { return };
        let raw_q = sanitize_tag_input(&tp.q.text);
        if raw_q.eq_ignore_ascii_case(&row.tag) {
            let tg = row.tag.clone();
            self.tag_picker_toggle(&tg, true);
        } else {
            let mut next = rune::TextEdit::new(&row.tag);
            next.anchor = row.tag.len();
            next.focus = row.tag.len();
            tp.q = next;
            tp.idx = 0;
        }
    }

    /// Commits all Tag Picker selections to the target card(s) as one undo step and closes the modal.
    pub fn tag_picker_apply(&mut self, tx: &mut Tx) {
        let scope = self.layer_scope(crate::layer::Kind::TagPicker);
        let Some((targets, initial, selected)) = self
            .tag_picker()
            .map(|tp| (tp.targets.clone(), tp.initial.clone(), tp.selected.clone()))
        else {
            return;
        };
        let init_low: HashSet<String> = initial.iter().map(|s| s.to_ascii_lowercase()).collect();
        let sel_low: HashSet<String> = selected.iter().map(|s| s.to_ascii_lowercase()).collect();
        let add: Vec<String> = selected
            .iter()
            .filter(|s| !init_low.contains(&s.to_ascii_lowercase()))
            .cloned()
            .collect();
        let remove: Vec<String> = initial
            .iter()
            .filter(|s| !sel_low.contains(&s.to_ascii_lowercase()))
            .cloned()
            .collect();
        self.close_layer(tx);
        if add.is_empty() && remove.is_empty() {
            return;
        }
        self.in_view(&scope, |s| {
            let t = s.map_tree();
            let nodes: Vec<usize> = targets.iter().filter_map(|&id| t.find(id)).collect();
            let src = s.active_text().to_string();
            if let Some(sp) = board::set_cards_tags_splice(&src, &t, &nodes, &add, &remove) {
                s.board_apply(&t, &sp, tx);
            }
        });
    }
}

/// Strips a leading `#` and keeps only valid `#tag` characters (`A-Z`, `a-z`, `0-9`, `_`, `-`, `/`).
pub fn sanitize_tag_input(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('#');
    trimmed
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
        .collect()
}

/// `title` with ` #lane` added at its end, unless it already holds that tag, so a card added in
/// a swimlane cell lands in that lane.
fn with_lane_tag(title: &str, lane: Option<&str>) -> String {
    match lane {
        Some(lane) if !title.split_whitespace().any(|w| w.strip_prefix('#').is_some_and(|w| sanitize_tag_input(w).eq_ignore_ascii_case(lane))) => {
            format!("{title} #{lane}")
        }
        _ => title.to_owned(),
    }
}

/// Which section a row in the Tag Picker belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagRowKind {
    Board,
    All,
    Create,
}

/// One selectable row in the filtered Tag Picker list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagPickerRow {
    pub tag: String,
    pub count: Option<usize>,
    pub kind: TagRowKind,
}

/// Computes the filtered, split selectable rows (`Board` section, `All notes` section, and optional
/// `Create #tag` row) for the Tag Picker.
pub fn tag_picker_rows(tp: &crate::layer::TagPicker) -> Vec<TagPickerRow> {
    let q = sanitize_tag_input(&tp.q.text);
    let q_low = q.to_ascii_lowercase();
    let matches = |tg: &str| q_low.is_empty() || tg.to_ascii_lowercase().contains(&q_low);

    let mut rows = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for (tg, n) in &tp.board_tags {
        if matches(tg) && seen.insert(tg.to_ascii_lowercase()) {
            rows.push(TagPickerRow { tag: tg.clone(), count: Some(*n), kind: TagRowKind::Board });
        }
    }
    // Include any newly added/selected tags not already in board_tags when they match the filter.
    for tg in &tp.selected {
        let low = tg.to_ascii_lowercase();
        let in_vault = tp.vault_tags.iter().any(|(v, _)| v.to_ascii_lowercase() == low);
        if !in_vault && matches(tg) && seen.insert(low) {
            rows.push(TagPickerRow { tag: tg.clone(), count: None, kind: TagRowKind::Board });
        }
    }
    for (tg, n) in &tp.vault_tags {
        if matches(tg) && seen.insert(tg.to_ascii_lowercase()) {
            rows.push(TagPickerRow { tag: tg.clone(), count: Some(*n), kind: TagRowKind::All });
        }
    }
    if !q.is_empty() && !seen.contains(&q_low) {
        rows.push(TagPickerRow { tag: q, count: None, kind: TagRowKind::Create });
    }
    rows
}

/// Stable element key for a board column.
pub fn col_key(id: NodeId) -> String {
    format!("board-col:{id}")
}

/// Stable element key for a board column header.
pub fn head_key(id: NodeId) -> String {
    format!("board-head:{id}")
}

/// Stable element key for a board card (keyed by `NodeId`, never by source line).
pub fn card_key(id: NodeId) -> String {
    format!("board-card:{id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P-MOT-05: deleting a Board card arms an inline `4 s` draining-Undo row at the card's exact
    /// slot, clicking Undo restores the card cleanly, and any subsequent edit invalidates it.
    #[test]
    fn board_inline_undo_restores_deleted_card_and_clears_on_edit() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-board-inline-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("notes");
        std::fs::create_dir_all(&root).unwrap();
        let src = "---\nkanban-plugin: board\n---\n# Sprint\n\n## Todo\n\n- [ ] First task\n- [ ] Second task\n\n## Done\n\n- [x] Shipped\n";
        std::fs::write(root.join("Board.md"), src).unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("Board.md", None, tx);
            s.poll(1.0, tx);
            assert_eq!(s.mode, Mode::Board);
            s.board_delete(tx);
            let u = s.board_inline_undo().expect("board inline undo active after card delete");
            assert_eq!(u.slot_idx, 0);
            assert!(u.message.contains("First task"));
            assert!(!s.active_text().contains("First task"));

            s.board_undo_inline(tx);
            assert!(s.board_inline_undo().is_none(), "inline undo clears after Undo");
            assert!(s.active_text().contains("First task"), "deleted card restored");

            // Delete again and verify expiry at 4 s.
            s.board_delete(tx);
            assert!(s.board_inline_undo().is_some());
            s.poll(5.1, tx);
            assert!(s.board_inline_undo().is_none(), "board inline undo expires at 4 s");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn board_delete_column_removes_open_and_folded_columns_with_undo() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-board-del-col-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("notes");
        std::fs::create_dir_all(&root).unwrap();
        let src = "---\nkanban-plugin: board\n---\n# Sprint\n\n## Todo\n\n- [ ] First task\n\n## Doing\n\n- [ ] Active task\n\n## Done\n\n- [x] Shipped\n";
        std::fs::write(root.join("Board.md"), src).unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("Board.md", None, tx);
            s.poll(1.0, tx);
            assert_eq!(s.mode, Mode::Board);
            let (t, model) = s.board_model();
            let doing_id = model.columns[1].key_id(&t);
            let done_id = model.columns[2].key_id(&t);

            // Delete an open column directly without editing.
            s.board_delete_columns(&[doing_id], tx);
            assert!(!s.active_text().contains("## Doing"), "Doing column removed");
            assert!(!s.active_text().contains("Active task"), "Doing subtree removed");
            assert!(s.active_text().contains("## Todo") && s.active_text().contains("## Done"));

            // Undo restores the whole column + its cards in one step.
            s.board_undo(false, tx);
            assert_eq!(s.active_text(), src, "Undo restores deleted column verbatim");

            // Fold a column to its rail and delete it, as Delete on the selected rail does.
            s.board_toggle_fold_column(done_id, tx);
            assert!(s.board_is_col_folded(done_id));
            s.board_delete_columns(&[done_id], tx);
            assert!(!s.board_is_col_folded(done_id), "folded state cleared on delete");
            assert!(!s.active_text().contains("## Done"), "folded column deleted");
            assert!(!s.active_text().contains("Shipped"), "folded column cards deleted");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn setup_board_runtime(tag: &str, note: &str) -> (std::path::PathBuf, rune::Runtime<App>) {
        let dir = std::env::temp_dir().join(format!("quire-board-layouts-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("notes");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Board.md"), note).unwrap();
        // SAFETY: callers hold scroll_tests::ENV lock.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }
        let mut rt = rune::Runtime::new(
            crate::app::init(),
            crate::ui::view,
            (1280.0, 800.0),
            rune::Env { system_dark: false, scale: 1.0 },
        );
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.frame(1.0 / 60.0);
        let v = root.clone();
        rt.update(move |s, tx| {
            s.open_vault(v, tx);
            s.open_file("Board.md", None, tx);
        });
        for _ in 0..5 {
            rt.frame(1.0 / 60.0);
        }
        (dir, rt)
    }

    fn rect_of(rt: &rune::Runtime<App>, key: &str) -> Option<[f32; 4]> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .map(|e| e.rect)
    }

    fn focused_of(rt: &mut rune::Runtime<App>) -> Option<String> {
        let mut out = None;
        rt.update(|_, tx| out = tx.focused().map(str::to_string));
        out
    }

    fn click_key(rt: &mut rune::Runtime<App>, key: &str) {
        let r = rect_of(rt, key).unwrap_or_else(|| panic!("expected element {key} to be mounted"));
        let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn board_layout_picker_button_hotkey_tiles_undo_and_map_parity() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let src = "---\nkanban-plugin: board\n---\n# Sprint\n\n## Raw\n\n- [ ] Voice capture #product\n- [ ] Sticker packs #play\n\n## Shaped\n\n- [ ] Onboarding quiz #product\n\n## Tested\n\n- [ ] Offline mode #play\n\n## Core\n\n- [ ] One-tap share #product\n";
        let (dir, mut rt) = setup_board_runtime("picker", src);
        assert_eq!(rt.state.mode, Mode::Board);
        assert_eq!(rt.state.board_layout(), board::Layout::Columns);

        // 1. Clicking the titlebar Layout button opens the unified picker focused on `layout-columns`.
        click_key(&mut rt, "board-layout");
        assert!(rect_of(&rt, "layouts").is_some(), "layout picker opens under board-layout");
        assert!(rect_of(&rt, "layout-columns").is_some());
        assert!(rect_of(&rt, "layout-dither").is_some());
        assert!(rect_of(&rt, "layout-amoeba").is_some());
        assert_eq!(focused_of(&mut rt).as_deref(), Some("layout-columns"));

        // Escape dismisses without modifying the note.
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(rect_of(&rt, "layouts").is_none());
        assert_eq!(rt.state.active_text(), src);

        // 2. Pressing `L` opens the picker; clicking Dither writes `kanban-layout: dither` and switches view.
        rt.key(rune::KeyEvent { key: rune::Key::Text("L".into()), mods: rune::Mods { shift: true, ..Default::default() } });
        rt.frame(1.0 / 60.0);
        assert_eq!(focused_of(&mut rt).as_deref(), Some("layout-columns"));
        click_key(&mut rt, "layout-dither");
        assert!(rect_of(&rt, "layouts").is_none());
        assert_eq!(rt.state.board_layout(), board::Layout::Dither);
        assert!(rt.state.active_text().contains("kanban-layout: dither"));
        assert!(rect_of(&rt, "dither-backdrop").is_some(), "Dither backdrop mounted");
        assert!(rect_of(&rt, "dither-static").is_some());

        // 3. Pressing `L` again focuses `layout-dither`; pressing `3` picks Amoeba.
        rt.key(rune::KeyEvent { key: rune::Key::Text("L".into()), mods: rune::Mods { shift: true, ..Default::default() } });
        rt.frame(1.0 / 60.0);
        assert_eq!(focused_of(&mut rt).as_deref(), Some("layout-dither"));
        rt.key(rune::KeyEvent { key: rune::Key::Text("3".into()), mods: rune::Mods::default() });
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.board_layout(), board::Layout::Amoeba);
        assert!(rt.state.active_text().contains("kanban-layout: amoeba"));
        assert!(rect_of(&rt, "amoeba-backdrop").is_some(), "Amoeba backdrop mounted");
        assert!(rect_of(&rt, "amoeba-core").is_some());

        // 4. Picking Columns removes `kanban-layout:` and restores original bytes; Ctrl+Z undoes back to Amoeba.
        click_key(&mut rt, "board-layout");
        click_key(&mut rt, "layout-columns");
        assert_eq!(rt.state.board_layout(), board::Layout::Columns);
        assert_eq!(rt.state.active_text(), src, "Columns restores original note bytes");
        assert!(rect_of(&rt, "board-row").is_some());

        let cmd = rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Default::default() };
        rt.key(rune::KeyEvent { key: rune::Key::Command('z'), mods: cmd });
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.board_layout(), board::Layout::Amoeba, "Ctrl+Z undoes layout change");

        // 5. Map mode still uses the exact same unified picker without regression.
        rt.update(|s, tx| s.show_mode(Mode::Map, tx));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        click_key(&mut rt, "map-layout");
        assert!(rect_of(&rt, "layouts").is_some());
        assert!(rect_of(&rt, "layout-down").is_some());
        click_key(&mut rt, "layout-down");
        assert_eq!(rt.state.map_tree().opts.layout, crate::map::Layout::Down);
        assert!(rt.state.active_text().contains("layout: down"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn radial_dither_and_amoeba_card_click_mini_window_and_keyboard_nav_work() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        for (word, layout) in [("dither", board::Layout::Dither), ("amoeba", board::Layout::Amoeba)] {
            let src = format!(
                "---\nkanban-plugin: board\nkanban-layout: {word}\n---\n# Sprint\n\n## Raw\n\n- [ ] Alpha task #product\n- [ ] Beta task #play\n\n## Core\n\n- [ ] Gamma task #product\n"
            );
            let (dir, mut rt) = setup_board_runtime(word, &src);
            assert_eq!(rt.state.board_layout(), layout);
            let (t, model) = rt.state.board_model();
            let alpha_id = t.nodes[model.columns[0].cards[0].node].id;
            let beta_id = t.nodes[model.columns[0].cards[1].node].id;
            let gamma_id = t.nodes[model.columns[1].cards[0].node].id;

            // Clicking a card chip opens the Card Mini Window (`Layer::Sheet`).
            click_key(&mut rt, &card_key(alpha_id));
            assert!(rt.state.layer_is(crate::layer::Kind::Sheet), "{word}: clicking card opens Card Mini Window");
            rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.layer_is(crate::layer::Kind::Sheet));

            // Arrow navigation moves selection across cards and columns.
            assert_eq!(rt.state.board_selected(), Some(alpha_id));
            rt.key(rune::KeyEvent { key: rune::Key::Down, mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.board_selected(), Some(beta_id), "{word}: Down selects next card");

            rt.key(rune::KeyEvent { key: rune::Key::Right, mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.board_selected(), Some(gamma_id), "{word}: Right moves to next ring");

            rt.key(rune::KeyEvent { key: rune::Key::Left, mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.board_selected(), Some(alpha_id), "{word}: Left returns to previous ring row 0");

            // `x` toggles task completion.
            rt.key(rune::KeyEvent { key: rune::Key::Text("x".into()), mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.active_text().contains("- [x] Alpha task #product"), "{word}: x ticks task");

            // `Space` opens the Card Mini Window for the selected card.
            rt.key(rune::KeyEvent { key: rune::Key::Text(" ".into()), mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.layer_is(crate::layer::Kind::Sheet), "{word}: Space opens Card Mini Window");
            rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);

            // `c` opens inline card composer in the bottom-left corner.
            rt.key(rune::KeyEvent { key: rune::Key::Text("c".into()), mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);
            assert!(rect_of(&rt, COMPOSER_FIELD).is_some(), "{word}: c opens inline composer");
            rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);
            assert!(rect_of(&rt, COMPOSER_FIELD).is_none());

            // `Delete` deletes the selected card and shows `board-undo-row`; Ctrl+Z restores it.
            rt.key(rune::KeyEvent { key: rune::Key::Delete, mods: rune::Mods::default() });
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.active_text().contains("Alpha task"), "{word}: Delete removes card");
            assert!(rect_of(&rt, "board-undo-row").is_some(), "{word}: inline undo row shown");

            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn radial_drag_across_rings_and_sectors_moves_and_retags_in_one_undo_step() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        for (word, kind) in [
            ("dither", crate::board_radial::RadialKind::Dither),
            ("amoeba", crate::board_radial::RadialKind::Amoeba),
        ] {
            let src = format!(
                "---\nkanban-plugin: board\nkanban-layout: {word}\n---\n# Sprint\n\n## Raw\n\n- [ ] Voice capture #product\n- [ ] Sticker packs #play\n\n## Shaped\n\n- [ ] Onboarding quiz #product\n\n## Tested\n\n- [ ] Offline mode #play\n\n## Core\n\n- [ ] One-tap share #product\n"
            );
            let (dir, mut rt) = setup_board_runtime(&format!("drag-{word}"), &src);
            let (t, model) = rt.state.board_model();
            let card_id = t.nodes[model.columns[0].cards[0].node].id;
            let start_rect = rect_of(&rt, &card_key(card_id)).expect("card rect mounted");
            let sx = start_rect[0] + start_rect[2] * 0.5;
            let sy = start_rect[1] + start_rect[3] * 0.5;

            let num_rings = model.columns.len();
            let (r_origin, r_scale, num_sectors) = {
                let l = rt.state.board.layout.borrow();
                (l.radial_origin, l.radial_scale, l.radial_sectors.len())
            };
            assert_eq!(num_rings, 4);
            assert_eq!(num_sectors, 2);
            let spec = crate::board_radial::RadialSpec::new(kind, num_rings, num_sectors);
            let target_win = crate::board_radial::ref_to_view(spec.slot_pos(2, 1, 0, 1), r_origin, r_scale);

            // Drag slowly so release velocity is near zero and lands precisely in `(ring=2, sector=1)`.
            rt.pointer_down(sx, sy);
            rt.frame(1.0 / 60.0);
            for step in 1..=6 {
                let frac = step as f32 / 6.0;
                rt.pointer_move(sx + (target_win[0] - sx) * frac, sy + (target_win[1] - sy) * frac);
                rt.frame(1.0 / 60.0);
            }
            // Pause > 80ms before release so throw projection stays zero and lands on target cell.
            for _ in 0..8 {
                rt.frame(1.0 / 60.0);
            }
            rt.pointer_up(target_win[0], target_win[1]);
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }

            let after = rt.state.active_text().to_string();
            let tested_pos = after.find("## Tested").unwrap();
            let core_pos = after.find("## Core").unwrap();
            let moved_pos = after
                .find("- [ ] Voice capture #play")
                .unwrap_or_else(|| panic!("{word}: expected moved + retagged card, got:\n{after}"));
            assert!(
                moved_pos > tested_pos && moved_pos < core_pos,
                "{word}: card should live under ## Tested:\n{after}"
            );

            // Single Ctrl+Z reverts BOTH the column move and the `#tag` rewrite in one undo step.
            let cmd = rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Default::default() };
            rt.key(rune::KeyEvent { key: rune::Key::Command('z'), mods: cmd });
            for _ in 0..3 {
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(
                rt.state.active_text(),
                src,
                "{word}: one Ctrl+Z must undo both ring move and sector retag"
            );

            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn board_ctrl_a_selects_from_selected_or_same_column_hover_down_to_column_end() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let src = concat!(
            "---\nkanban-plugin: board\n---\n# Sprint\n\n",
            "## Todo\n\n",
            "- [ ] Card A\n",
            "  - [ ] Sub A1\n",
            "  - [ ] Sub A2\n",
            "- [ ] Card B\n",
            "- [ ] Card C\n",
            "- [ ] Card D\n\n",
            "## Doing\n\n",
            "- [ ] Other 1\n",
            "- [ ] Other 2\n",
        );
        let (dir, mut rt) = setup_board_runtime("ctrl-a-col-down", src);
        assert_eq!(rt.state.mode, Mode::Board);
        assert_eq!(rt.state.board_layout(), board::Layout::Columns);

        let cmd = rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Default::default() };
        let ctrl_a = |rt: &mut rune::Runtime<App>| {
            rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd });
            rt.frame(1.0 / 60.0);
        };
        let hover_key = |rt: &mut rune::Runtime<App>, key: &str| {
            let r = rect_of(rt, key).unwrap_or_else(|| panic!("expected element {key} to be mounted"));
            rt.pointer_move(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
            rt.frame(1.0 / 60.0);
        };

        let (t, model) = rt.state.board_model();
        let todo_head = model.columns[0].key_id(&t);
        let card_a = t.nodes[model.columns[0].cards[0].node].id;
        let sub_a1 = t.nodes[model.columns[0].cards[0].subtasks[0].node].id;
        let sub_a2 = t.nodes[model.columns[0].cards[0].subtasks[1].node].id;
        let card_b = t.nodes[model.columns[0].cards[1].node].id;
        let card_c = t.nodes[model.columns[0].cards[2].node].id;
        let card_d = t.nodes[model.columns[0].cards[3].node].id;
        let other_1 = t.nodes[model.columns[1].cards[0].node].id;
        let other_2 = t.nodes[model.columns[1].cards[1].node].id;

        // 1. With Card B selected and no hovered card, Ctrl+A selects B..=D (leaving A and Doing unselected).
        rt.update(|s, _| s.board_select(card_b));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.board_hovered_card(), None);
        ctrl_a(&mut rt);
        assert_eq!(rt.state.board.multi_sel, HashSet::from([card_b, card_c, card_d]));
        assert_eq!(rt.state.board_selected(), Some(card_b));
        assert!(rect_of(&rt, &format!("board-multi-sel:{card_b}")).is_some());
        assert!(rect_of(&rt, &format!("board-multi-sel:{card_c}")).is_some());
        assert!(rect_of(&rt, &format!("board-multi-sel:{card_d}")).is_some());
        assert!(rect_of(&rt, &format!("board-multi-sel:{card_a}")).is_none());
        assert!(rect_of(&rt, &format!("board-multi-sel:{other_1}")).is_none());
        assert!(rect_of(&rt, "board-multi-bar").is_some());

        // Shift+Up extends upward to Card A; Shift+Down contracts back to Card B..=D.
        rt.key(rune::KeyEvent { key: rune::Key::Up, mods: rune::Mods { shift: true, ..Default::default() } });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.board.multi_sel, HashSet::from([card_a, card_b, card_c, card_d]));
        assert_eq!(rt.state.board_selected(), Some(card_a));
        rt.key(rune::KeyEvent { key: rune::Key::Down, mods: rune::Mods { shift: true, ..Default::default() } });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.board.multi_sel, HashSet::from([card_b, card_c, card_d]));
        assert_eq!(rt.state.board_selected(), Some(card_b));

        // Batch `x` toggles all selected cards (B, C, D) in one undo step, leaving A and Doing untouched.
        rt.key(rune::KeyEvent { key: rune::Key::Text("x".into()), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        let toggled = rt.state.active_text().to_string();
        assert!(toggled.contains("- [ ] Card A"), "Card A stays unchecked");
        assert!(toggled.contains("- [x] Card B"), "Card B toggled");
        assert!(toggled.contains("- [x] Card C"), "Card C toggled");
        assert!(toggled.contains("- [x] Card D"), "Card D toggled");
        assert!(toggled.contains("- [ ] Other 1"), "Doing cards stay unchecked");
        rt.key(rune::KeyEvent { key: rune::Key::Command('z'), mods: cmd });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.active_text(), src, "Ctrl+Z restores all toggled cards in one step");

        // Esc clears multi-selection and keeps keyboard focus on Card B.
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.board.multi_sel.is_empty());
        assert!(rect_of(&rt, "board-multi-bar").is_none());

        // 2. Hovering a different card in the SAME column selects from hovered down AND moves focus to top selected.
        rt.update(|s, _| s.board_select(card_c));
        rt.frame(1.0 / 60.0);
        hover_key(&mut rt, &card_key(card_a));
        assert_eq!(rt.state.board_hovered_card(), Some(card_a));
        ctrl_a(&mut rt);
        assert_eq!(rt.state.board.multi_sel, HashSet::from([card_a, card_b, card_c, card_d]));
        assert_eq!(rt.state.board_selected(), Some(card_a), "focus moves to hovered top selected element");

        // Hovering a lower card in the SAME column also anchors there and moves focus down to it.
        hover_key(&mut rt, &card_key(card_c));
        assert_eq!(rt.state.board_hovered_card(), Some(card_c));
        ctrl_a(&mut rt);
        assert_eq!(rt.state.board.multi_sel, HashSet::from([card_c, card_d]));
        assert_eq!(rt.state.board_selected(), Some(card_c), "focus moves to hovered lower card");

        // 3. Hovering a card in a DIFFERENT column ignores the other column's hover and uses active column's selection.
        rt.update(|s, _| {
            s.board_clear_multi();
            s.board_select(card_b);
        });
        rt.frame(1.0 / 60.0);
        hover_key(&mut rt, &card_key(other_1));
        assert_eq!(rt.state.board_hovered_card(), Some(other_1));
        ctrl_a(&mut rt);
        assert_eq!(rt.state.board.multi_sel, HashSet::from([card_b, card_c, card_d]));
        assert_eq!(rt.state.board_selected(), Some(card_b), "other column hover is ignored");
        assert!(!rt.state.board.multi_sel.contains(&other_1));
        assert!(!rt.state.board.multi_sel.contains(&other_2));

        // 4. With column header selected (and no hover in that column), Ctrl+A selects all visible cards in the column
        //    and moves focus to the top selected card.
        rt.pointer_move(4.0, 4.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.board_hovered_card(), None);
        rt.update(|s, _| {
            s.board_clear_multi();
            s.board_select(todo_head);
        });
        rt.frame(1.0 / 60.0);
        ctrl_a(&mut rt);
        assert_eq!(rt.state.board.multi_sel, HashSet::from([card_a, card_b, card_c, card_d]));
        assert_eq!(rt.state.board_selected(), Some(card_a), "header Ctrl+A moves focus to first card");

        // 5. Expanded subtasks: hovering an unfolded subtask row selects from that subtask down to column end.
        rt.update(|s, tx| {
            s.board_clear_multi();
            s.board_toggle_fold(card_a, tx);
            s.board_select(card_d);
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        hover_key(&mut rt, &format!("board-subtask:{sub_a2}"));
        assert_eq!(rt.state.board_hovered_card(), Some(sub_a2));
        ctrl_a(&mut rt);
        assert_eq!(rt.state.board.multi_sel, HashSet::from([sub_a2, card_b, card_c, card_d]));
        assert_eq!(rt.state.board_selected(), Some(sub_a2));
        assert!(!rt.state.board.multi_sel.contains(&sub_a1));
        assert!(!rt.state.board.multi_sel.contains(&card_a));

        // Moving pointer off subtask back onto parent card title keeps parent card hovered.
        hover_key(&mut rt, &format!("board-card-title:{card_a}"));
        assert_eq!(rt.state.board_hovered_card(), Some(card_a));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn board_ctrl_a_respects_text_inputs_and_skips_radial_layouts() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let src = concat!(
            "---\nkanban-plugin: board\n---\n# Sprint\n\n",
            "## Todo\n\n",
            "- [ ] Task 1 #a\n",
            "- [ ] Task 2 #b\n\n",
            "## Done\n\n",
            "- [x] Task 3 #a\n",
        );
        let (dir, mut rt) = setup_board_runtime("ctrl-a-guards", src);
        let cmd = rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Default::default() };

        // 1. Inside card composer (`board-composer-input`), Ctrl+A selects composer text, never board cards.
        rt.key(rune::KeyEvent { key: rune::Key::Text("c".into()), mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
        assert_eq!(focused_of(&mut rt).as_deref(), Some(COMPOSER_FIELD));
        for ch in "Draft".chars() {
            rt.key(rune::KeyEvent { key: rune::Key::Text(ch.to_string()), mods: rune::Mods::default() });
        }
        rt.frame(1.0 / 60.0);
        rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.board.multi_sel.is_empty(), "Ctrl+A in card composer does not select board cards");
        let cm = rt.state.board.composer.as_ref().expect("composer open");
        assert_eq!((cm.edit.anchor.min(cm.edit.focus), cm.edit.anchor.max(cm.edit.focus)), (0, 5), "Ctrl+A selected composer text");
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);

        // 2. Inside new-column field (`board-new-col-input`), Ctrl+A selects field text, never board cards.
        rt.update(|s, tx| s.board_start_add_column(tx));
        rt.frame(1.0 / 60.0);
        assert_eq!(focused_of(&mut rt).as_deref(), Some(NEW_COL_FIELD));
        for ch in "Backlog".chars() {
            rt.key(rune::KeyEvent { key: rune::Key::Text(ch.to_string()), mods: rune::Mods::default() });
        }
        rt.frame(1.0 / 60.0);
        rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.board.multi_sel.is_empty(), "Ctrl+A in new-column field does not select board cards");
        let nc = rt.state.board.new_column.as_ref().expect("new-column draft open");
        assert_eq!((nc.edit.anchor.min(nc.edit.focus), nc.edit.anchor.max(nc.edit.focus)), (0, 7), "Ctrl+A selected new-column text");
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);

        // 3. Inside Find bar (`find-input`), Ctrl+A does not select board cards.
        rt.key(rune::KeyEvent { key: rune::Key::Command('f'), mods: cmd });
        rt.frame(1.0 / 60.0);
        assert_eq!(focused_of(&mut rt).as_deref(), Some("find-input"));
        rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.board.multi_sel.is_empty(), "Ctrl+A in Find input does not select board cards");
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);

        // 4. Non-Column radial layouts (Dither, Amoeba): Ctrl+A does nothing.
        for layout in [board::Layout::Dither, board::Layout::Amoeba] {
            rt.update(|s, tx| s.board_set_layout(layout, tx));
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(rt.state.board_layout(), layout);
            rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.board.multi_sel.is_empty(), "Ctrl+A is a no-op in {layout:?} layout");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn board_ctrl_a_swimlanes_order_columns_stop_and_tab_switch_clears_hover() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let src = concat!(
            "---\nkanban-plugin: board\n---\n# Sprint\n\n",
            "## Todo\n\n",
            "- [ ] First B #b\n",
            "- [ ] Second A #a\n",
            "- [ ] Third B #b\n",
            "- [ ] Fourth untagged\n\n",
            "## Done\n\n",
            "- [x] Shipped #a\n",
        );
        let (dir, mut rt) = setup_board_runtime("ctrl-a-swimlanes", src);
        let cmd = rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Default::default() };

        // Enable swimlanes: tag order is [#b, #a, untagged], so Todo visual order is:
        // [First B (#b), Third B (#b), Second A (#a), Fourth untagged].
        rt.update(|s, tx| s.board_toggle_swimlanes(tx));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        let (t, model) = rt.state.board_model();
        let first_b = t.nodes[model.columns[0].cards[0].node].id;
        let second_a = t.nodes[model.columns[0].cards[1].node].id;
        let third_b = t.nodes[model.columns[0].cards[2].node].id;
        let fourth_untagged = t.nodes[model.columns[0].cards[3].node].id;

        // Focus the `board-columns` Tab stop, select Third B, and press Ctrl+A:
        // visual order from Third B down is [Third B, Second A, Fourth untagged] (First B is above).
        rt.update(|s, tx| {
            tx.focus("board-columns", true);
            s.board_select(third_b);
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(focused_of(&mut rt).as_deref(), Some("board-columns"));
        rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.board.multi_sel, HashSet::from([third_b, second_a, fourth_untagged]));
        assert!(!rt.state.board.multi_sel.contains(&first_b));
        assert_eq!(rt.state.board_selected(), Some(third_b));

        // Hovering a card and switching tabs clears tracked hover cleanly.
        let r = rect_of(&rt, &card_key(first_b)).expect("first_b mounted");
        rt.pointer_move(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.board_hovered_card(), Some(first_b));
        rt.update(|s, tx| s.new_note(None, tx));
        rt.frame(1.0 / 60.0);
        assert_ne!(rt.state.active.as_deref(), Some("Board.md"));
        assert_eq!(rt.state.board_hovered_card(), None, "switching notes clears hovered card");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn board_column_right_click_menu_and_no_floating_bars() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-board-col-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let md = "---\nkanban-plugin: board\n---\n\n# Board\n\n## Todo\n\n- [ ] Ship fix\n\n## Done\n\n- [x] Old task\n";
        std::fs::write(dir.join("Board.md"), md).unwrap();

        let mut rt = crate::scroll_tests::vault(&dir, &[("Board.md", md)], crate::watch::EVERY);
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| {
            s.open_file("Board.md", None, tx);
            s.show_mode(crate::app::Mode::Board, tx);
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }

        let (t, model) = rt.state.board_model();
        let todo_id = t.nodes[model.columns[0].heading].id;
        let card_id = t.nodes[model.columns[0].cards[0].node].id;

        // No floating hover mini-bars on column headers or cards.
        let els = rt.elements();
        assert!(
            els.iter().all(|e| !e.key.as_deref().is_some_and(|k| k.starts_with("board-col-actions:") || k.starts_with("board-card-actions:"))),
            "board columns and cards must not render floating hover mini-bars"
        );

        // Open column header context menu and fold the column.
        rt.update(|s, tx| s.board_column_menu(todo_id, Some((200.0, 120.0)), tx));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.find("board-col-menu").is_some(), "column context menu mounts");
        assert!(rt.find("menu-board-col-add").is_some(), "column menu has New task");
        assert!(rt.find("menu-board-col-open").is_some(), "column menu has Open");
        assert!(rt.find("menu-board-col-edit").is_some(), "column menu has Edit column");
        assert!(rt.find("menu-board-col-delete").is_some(), "column menu has Delete column");
        let fold_pt = rt.find("menu-board-col-fold").expect("column menu has Fold column");
        rt.pointer_move(fold_pt.0, fold_pt.1);
        rt.pointer_down(fold_pt.0, fold_pt.1);
        rt.pointer_up(fold_pt.0, fold_pt.1);
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.board_is_col_folded(todo_id), "Fold column menu item folds the column");

        // Re-open column menu on the folded rail and unfold it back.
        rt.update(|s, tx| s.board_column_menu(todo_id, Some((200.0, 120.0)), tx));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        let unfold_pt = rt.find("menu-board-col-fold").expect("folded column menu has Unfold column");
        rt.pointer_move(unfold_pt.0, unfold_pt.1);
        rt.pointer_down(unfold_pt.0, unfold_pt.1);
        rt.pointer_up(unfold_pt.0, unfold_pt.1);
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.state.board_is_col_folded(todo_id), "Unfold column menu item unfolds the column");

        // Card context menu exposes Mark done (`menu-board-toggle`) and toggles the task.
        rt.update(|s, tx| s.board_card_menu(card_id, Some((220.0, 200.0)), tx));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        let toggle_pt = rt.find("menu-board-toggle").expect("card menu has Mark done");
        rt.pointer_move(toggle_pt.0, toggle_pt.1);
        rt.pointer_down(toggle_pt.0, toggle_pt.1);
        rt.pointer_up(toggle_pt.0, toggle_pt.1);
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.active_text().contains("- [x] Ship fix"), "Mark done in card menu toggles task");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
