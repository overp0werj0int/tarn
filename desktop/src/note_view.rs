//! Multi-instance live note views (`ViewId`, `ViewLayout`, `NoteViewSpec`, `NoteViewStore`).
//!
//! Decouples Tarn's five real views (`Source`, `Edit`, `Preview`, `Map`, `Board`) from "the active
//! note in the main window" so a canvas can mount multiple live views (including two views of the
//! same note in different modes/layouts) with independent scroll, camera, folds, and non-clashing
//! element keys while keeping `ViewId::Primary` 100% identical to existing single-note behaviour.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use crate::app::{App, Mode};
use crate::blocks::{self, Doc};
use crate::board;
use crate::board_app::BoardState;
use crate::front_matter::PreviewLayout;
use crate::map;
use crate::map_app::MapState;
use crate::reader::Reader;
use crate::writer_app::WriterState;
use crate::wysiwym::WysiwymState;

/// Identity of one live note-view instance on screen.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ViewId {
    /// The normal note window: uses legacy element keys verbatim (`"preview"`, `"map-world"`, etc.).
    Primary,
    /// One card on a canvas, keyed by canvas node id (e.g. `"n1"`).
    Card(String),
    /// Modal peek view (`Space` on a canvas card, Stage 5).
    Peek,
    /// Open-beside side pane (`Ctrl+Enter` on a canvas card, Stage 5).
    Beside,
    /// The edit sheet or card window's Edit view, on the sheet's draft (`crate::sheet`). Its
    /// field takes the key of the sheet's source field, `crate::sheet::EDITOR`.
    Sheet,
}

impl ViewId {
    /// Returns a non-clashing element key for `base` scoped to this view instance.
    pub fn key(&self, base: &str) -> String {
        match self {
            ViewId::Primary => base.to_string(),
            ViewId::Card(id) => format!("cv:{id}:{base}"),
            ViewId::Peek => format!("peek:{base}"),
            ViewId::Beside => format!("beside:{base}"),
            ViewId::Sheet => format!("sheet-{base}"),
        }
    }

    pub fn prefix(&self) -> Option<String> {
        match self {
            ViewId::Primary => None,
            ViewId::Card(id) => Some(format!("cv:{id}:")),
            ViewId::Peek => Some("peek:".into()),
            ViewId::Beside => Some("beside:".into()),
            ViewId::Sheet => Some("sheet-".into()),
        }
    }
}

/// Optional layout override for a note-view instance (saved in `.canvas`, never touching note front matter).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewLayout {
    Preview(PreviewLayout),
    Map(map::Layout),
    Board(board::Layout),
}

impl ViewLayout {
    pub fn from_mode_str(mode: Mode, layout: Option<&str>) -> Option<Self> {
        let s = layout?.to_ascii_lowercase();
        match mode {
            Mode::Preview => Some(ViewLayout::Preview(match s.as_str() {
                "typeset" => PreviewLayout::Typeset,
                _ => PreviewLayout::Default,
            })),
            Mode::Map => Some(ViewLayout::Map(match s.as_str() {
                "right" => map::Layout::Right,
                "left" => map::Layout::Left,
                "down" => map::Layout::Down,
                "up" => map::Layout::Up,
                _ => map::Layout::Both,
            })),
            Mode::Board => Some(ViewLayout::Board(
                board::Layout::parse(&s).unwrap_or(board::Layout::Columns),
            )),
            Mode::Source | Mode::Edit => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            ViewLayout::Preview(PreviewLayout::Default) => "default",
            ViewLayout::Preview(PreviewLayout::Typeset) => "typeset",
            ViewLayout::Map(map::Layout::Both) => "both",
            ViewLayout::Map(map::Layout::Right) => "right",
            ViewLayout::Map(map::Layout::Left) => "left",
            ViewLayout::Map(map::Layout::Down) => "down",
            ViewLayout::Map(map::Layout::Up) => "up",
            ViewLayout::Board(l) => l.word(),
        }
    }
}

/// Cloneable execution scope captured by view event handlers so `App::in_view` runs the exact
/// existing controller method against the right note, layout, viewport size, and per-view state.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum ViewScope {
    #[default]
    Primary,
    Mounted {
        id: ViewId,
        note: String,
        mode: Mode,
        layout: Option<ViewLayout>,
        size: [f32; 2],
        zoom: f32,
        size_override: Option<f32>,
    },
}

impl ViewScope {
    pub fn is_primary(&self) -> bool {
        matches!(self, ViewScope::Primary)
    }

    /// Reconstructs a `NoteViewSpec` from a `Mounted` scope (for scoped menus/popups).
    pub fn to_spec(&self) -> Option<NoteViewSpec> {
        match self {
            ViewScope::Primary => None,
            ViewScope::Mounted { id, note, mode, layout, size, zoom, size_override } => Some(NoteViewSpec {
                id: id.clone(),
                note: note.clone(),
                mode: *mode,
                layout: *layout,
                size: *size,
                zoom: *zoom,
                interactive: true,
                max_level: None,
                only_lines: None,
                lifted_out: Vec::new(),
                font_override: None,
                size_override: *size_override,
                ink_override: None,
                bg_override: None,
                branch_only: None,
            }),
        }
    }
}

/// Full independent per-instance state for any non-Primary live note view (canvas card, peek, or
/// open-beside), using the exact same state types as the main window.
#[derive(Default)]
pub struct ViewSlot {
    pub board: BoardState,
    pub map: MapState,
    pub wysiwym: WysiwymState,
    pub reader: Reader,
    pub wstate: WriterState,
    /// Per-view Source `TextEdit` (`(note_rel, edit)`), kept strictly independent from
    /// `App::edits[rel]` and from every other mounted view of the same note (`MF1`, `MF2`).
    pub source_edit: Option<(String, rune::TextEdit)>,
}

/// Specification telling any of Tarn's five real views what note, mode, layout, and viewport size
/// to render.
#[derive(Clone, Debug)]
pub struct NoteViewSpec {
    pub id: ViewId,
    pub note: String,
    pub mode: Mode,
    pub layout: Option<ViewLayout>,
    pub size: [f32; 2],
    /// Effective scale factor of the ancestor canvas (1.0 when unscaled or Primary).
    pub zoom: f32,
    /// True when the user has stepped into this view (scroll wheel, clicks, editing enabled).
    pub interactive: bool,
    /// Optional maximum heading depth shown on a canvas card (`None` = all levels).
    pub max_level: Option<usize>,
    /// Optional subset of source line ranges (Stage 6 lifted blocks/sections).
    pub only_lines: Option<Vec<Range<usize>>>,
    /// Source line ranges currently lifted out of this note onto the canvas:
    /// `(source_lines, preview_excerpt, target_card_id)`.
    pub lifted_out: Vec<(Range<usize>, String, String)>,
    /// Optional Excalidraw-style per-card formatting overrides (`None` = use note/app defaults).
    pub font_override: Option<crate::canvas_app::CanvasFont>,
    pub size_override: Option<f32>,
    pub ink_override: Option<rune::Color>,
    pub bg_override: Option<rune::Color>,
    /// Optional Map branch isolation root (`Show Branch Only`) for a pulled-out Map branch card.
    pub branch_only: Option<crate::map::NodeId>,
}

impl NoteViewSpec {
    pub fn card(card_id: impl Into<String>, note: impl Into<String>, mode: Mode, layout: Option<ViewLayout>, size: [f32; 2]) -> Self {
        Self {
            id: ViewId::Card(card_id.into()),
            note: note.into(),
            mode,
            layout,
            size,
            zoom: 1.0,
            interactive: false,
            max_level: None,
            only_lines: None,
            lifted_out: Vec::new(),
            font_override: None,
            size_override: None,
            ink_override: None,
            bg_override: None,
            branch_only: None,
        }
    }

    pub fn peek(note: impl Into<String>, mode: Mode, layout: Option<ViewLayout>, size: [f32; 2]) -> Self {
        Self {
            id: ViewId::Peek,
            note: note.into(),
            mode,
            layout,
            size,
            zoom: 1.0,
            interactive: true,
            max_level: None,
            only_lines: None,
            lifted_out: Vec::new(),
            font_override: None,
            size_override: None,
            ink_override: None,
            bg_override: None,
            branch_only: None,
        }
    }

    pub fn beside(note: impl Into<String>, mode: Mode, layout: Option<ViewLayout>, size: [f32; 2]) -> Self {
        Self {
            id: ViewId::Beside,
            note: note.into(),
            mode,
            layout,
            size,
            zoom: 1.0,
            interactive: true,
            max_level: None,
            only_lines: None,
            lifted_out: Vec::new(),
            font_override: None,
            size_override: None,
            ink_override: None,
            bg_override: None,
            branch_only: None,
        }
    }

    /// The edit sheet's Edit view on its `draft`.
    pub fn sheet(draft: impl Into<String>, size: [f32; 2]) -> Self {
        Self { id: ViewId::Sheet, ..Self::peek(draft, Mode::Edit, None, size) }
    }

    pub fn scope(&self) -> ViewScope {
        match &self.id {
            ViewId::Primary => ViewScope::Primary,
            id => ViewScope::Mounted {
                id: id.clone(),
                note: self.note.clone(),
                mode: self.mode,
                layout: self.layout,
                size: self.size,
                zoom: self.zoom.max(0.05),
                size_override: self.size_override,
            },
        }
    }

    pub fn preview_layout(&self, text: &str) -> PreviewLayout {
        match self.layout {
            Some(ViewLayout::Preview(l)) => l,
            _ => crate::front_matter::preview_layout_of(text),
        }
    }

    pub fn board_layout(&self, text: &str) -> board::Layout {
        match self.layout {
            Some(ViewLayout::Board(l)) => l,
            _ => board::layout_of(text),
        }
    }
}

/// Shared immutable parsed-doc cache for non-Primary note views.
#[derive(Default)]
pub struct NoteViewStore {
    docs: RefCell<HashMap<String, (u64, Rc<Doc>)>>,
}

impl NoteViewStore {
    pub fn clear(&self) {
        self.docs.borrow_mut().clear();
    }
}

pub fn text_hash(text: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

impl App {
    /// Returns the `ViewScope` for whichever view is currently executing (`Primary` outside `in_view`).
    pub fn current_view_scope(&self) -> ViewScope {
        match &self.active_view {
            ViewId::Primary => ViewScope::Primary,
            id => ViewScope::Mounted {
                id: id.clone(),
                note: self.active.clone().unwrap_or_default(),
                mode: self.mode,
                layout: self.active_layout_override,
                size: [self.view_w.get(), self.view_h.get()],
                zoom: self.active_view_zoom,
                size_override: self.active_size_override,
            },
        }
    }

    /// Prefixes element key `base` for the currently executing view (`Primary` returns `base` verbatim).
    pub fn vk(&self, base: &str) -> String {
        self.active_view.key(base)
    }

    /// Returns `tx.focused()` with the currently executing view's prefix stripped (or `None` if focus
    /// belongs to a different view instance).
    pub fn tx_focused_base<'a>(&self, tx: &'a rune::Tx) -> Option<&'a str> {
        let f = tx.focused()?;
        match self.active_view.prefix() {
            None => Some(f),
            Some(ref pre) => f.strip_prefix(pre.as_str()),
        }
    }

    /// Resolves the `BoardState` for `view` (`None` = `Primary`).
    pub fn board_of(&self, view: Option<&NoteViewSpec>) -> &BoardState {
        match view {
            None | Some(NoteViewSpec { id: ViewId::Primary, .. }) => &self.board,
            Some(sp) => self.view_slots.get(&sp.id).map_or(&self.default_view_slot.board, |sl| &sl.board),
        }
    }

    /// Resolves the `MapState` for `view` (`None` = `Primary`).
    pub fn map_of(&self, view: Option<&NoteViewSpec>) -> &MapState {
        match view {
            None | Some(NoteViewSpec { id: ViewId::Primary, .. }) => &self.map,
            Some(sp) => self.view_slots.get(&sp.id).map_or(&self.default_view_slot.map, |sl| &sl.map),
        }
    }

    /// Resolves the `Reader` for `view` (`None` = `Primary`).
    pub fn reader_of(&self, view: Option<&NoteViewSpec>) -> &Reader {
        match view {
            None | Some(NoteViewSpec { id: ViewId::Primary, .. }) => &self.reader,
            Some(sp) => self.view_slots.get(&sp.id).map_or(&self.default_view_slot.reader, |sl| &sl.reader),
        }
    }

    /// Resolves the `WysiwymState` for `view` (`None` = `Primary`).
    pub fn wysiwym_of(&self, view: Option<&NoteViewSpec>) -> &WysiwymState {
        match view {
            None | Some(NoteViewSpec { id: ViewId::Primary, .. }) => &self.wysiwym,
            Some(sp) => self.view_slots.get(&sp.id).map_or(&self.default_view_slot.wysiwym, |sl| &sl.wysiwym),
        }
    }

    /// Resolves the `WriterState` for `view` (`None` = `Primary`).
    pub fn wstate_of(&self, view: Option<&NoteViewSpec>) -> &WriterState {
        match view {
            None | Some(NoteViewSpec { id: ViewId::Primary, .. }) => &self.wstate,
            Some(sp) => self.view_slots.get(&sp.id).map_or(&self.default_view_slot.wstate, |sl| &sl.wstate),
        }
    }

    /// Resolves the note path for `view` (`None` = `Primary` active note).
    pub fn note_of<'a>(&'a self, view: Option<&'a NoteViewSpec>) -> Option<&'a str> {
        match view {
            None | Some(NoteViewSpec { id: ViewId::Primary, .. }) => self.active.as_deref(),
            Some(sp) => Some(sp.note.as_str()),
        }
    }

    /// Resolves the readable plain text for `view` (`None` = `Primary` active text).
    pub fn text_of<'a>(&'a self, view: Option<&'a NoteViewSpec>) -> &'a str {
        match view {
            None | Some(NoteViewSpec { id: ViewId::Primary, .. }) => self.active_text(),
            Some(sp) => self.note_text_for(&sp.note),
        }
    }

    /// Resolves the parsed `blocks::Doc` for `view` (`None` = `Primary` active doc).
    pub fn doc_of(&self, view: Option<&NoteViewSpec>) -> Rc<Doc> {
        match view {
            None | Some(NoteViewSpec { id: ViewId::Primary, .. }) => self.doc(),
            Some(sp) => self.doc_for(&sp.note),
        }
    }

    /// Executes `f(self)` inside `scope`: for `Primary` runs directly; for a mounted view swaps
    /// its full `ViewSlot` (`BoardState`, `MapState`, `WysiwymState`, `Reader`, `WriterState`,
    /// and its per-view `source_edit`) and note/mode/layout/size context in, runs the existing
    /// `App` method unchanged, swaps everything back, and syncs any note text change to every
    /// other mounted editor of that note (`MF1`, `MF2`).
    pub fn in_view<R>(&mut self, scope: &ViewScope, f: impl FnOnce(&mut Self) -> R) -> R {
        let ViewScope::Mounted { id, note, mode, layout, size, zoom, size_override } = scope else {
            return f(self);
        };
        let mut slot = self.view_slots.remove(id).unwrap_or_default();
        std::mem::swap(&mut self.board, &mut slot.board);
        std::mem::swap(&mut self.map, &mut slot.map);
        std::mem::swap(&mut self.wysiwym, &mut slot.wysiwym);
        std::mem::swap(&mut self.reader, &mut slot.reader);
        std::mem::swap(&mut self.wstate, &mut slot.wstate);
        // The window draws the sheet's autocomplete, so both share one session.
        if *id == ViewId::Sheet {
            self.wstate.share_ac(&mut slot.wstate);
        }
        let prev_primary_edit = self.edits.remove(note);
        if let Some((path, ed)) = slot.source_edit.take()
            && path == *note
        {
            self.edits.insert(note.clone(), ed);
        }

        let prev_active = self.active.replace(note.clone());
        let prev_mode = std::mem::replace(&mut self.mode, *mode);
        let prev_view = std::mem::replace(&mut self.active_view, id.clone());
        let prev_layout = std::mem::replace(&mut self.active_layout_override, *layout);
        let prev_size_override = std::mem::replace(&mut self.active_size_override, *size_override);
        let prev_zoom = std::mem::replace(&mut self.active_view_zoom, *zoom);
        let prev_vw = self.view_w.replace(size[0]);
        let prev_vh = self.view_h.replace(size[1]);

        let prev_layers_len = self.layers.len();
        let before_ver = (
            self.vault.as_ref().map_or(0, |v| v.ver(note)),
            self.unlocked.get(note).map_or(0, |u| u.ver),
        );
        let capture_undo = self.canvas.loaded_path.is_some()
            && self.canvas.suppress_auto_undo == 0
            && *id != ViewId::Sheet
            && !matches!(id, ViewId::Card(cid) if cid.starts_with("__lift_write:"))
            && !self.is_note_locked_file(note);
        let before_note_text = capture_undo.then(|| self.note_text_for(note).to_string());

        let before_card_cam: Option<([f32; 2], f32)> = match id {
            ViewId::Card(_) if *mode == Mode::Map => self
                .map
                .viewport
                .glide
                .map(|g| (g.to.pan, g.to.zoom))
                .or_else(|| self.map.views.get(note).filter(|v| v.user_zoomed).map(|v| (v.pan, v.zoom))),
            _ => None,
        };

        let out = f(self);

        let after_card_cam = match id {
            ViewId::Card(_) if *mode == Mode::Map => {
                let zoomed = self.map.views.get(note).is_some_and(|v| v.user_zoomed);
                let cam = zoomed.then(|| {
                    self.map
                        .viewport
                        .glide
                        .map(|g| (g.to.pan, g.to.zoom))
                        .or_else(|| self.map.views.get(note).map(|v| (v.pan, v.zoom)))
                }).flatten();
                Some((cam, zoomed))
            }
            _ => None,
        };

        let navigated_to = match &self.active {
            Some(cur) if cur != note => Some(cur.clone()),
            _ => None,
        };

        self.view_w.set(prev_vw);
        self.view_h.set(prev_vh);
        self.active_view_zoom = prev_zoom;
        self.active_size_override = prev_size_override;
        self.active_layout_override = prev_layout;
        self.active_view = prev_view;
        self.mode = prev_mode;
        self.active = prev_active;

        let mounted_edit = self.edits.remove(note);
        if let Some(pe) = prev_primary_edit {
            self.edits.insert(note.clone(), pe);
        }
        if let Some(ed) = mounted_edit {
            slot.source_edit = Some((note.clone(), ed));
        }

        std::mem::swap(&mut self.board, &mut slot.board);
        std::mem::swap(&mut self.map, &mut slot.map);
        std::mem::swap(&mut self.wysiwym, &mut slot.wysiwym);
        std::mem::swap(&mut self.reader, &mut slot.reader);
        if *id == ViewId::Sheet {
            self.wstate.share_ac(&mut slot.wstate);
        }
        std::mem::swap(&mut self.wstate, &mut slot.wstate);
        // Hoist any toast raised inside the mounted view onto the window's toast bar so it shows.
        if let Some(t) = slot.reader.toast.take() {
            self.reader.toast = Some(t);
        }
        if !matches!(id, ViewId::Card(cid) if cid.starts_with("__lift_write:")) {
            self.view_slots.insert(id.clone(), slot);
        }

        if let ViewId::Card(cid) = id
            && !cid.starts_with("__lift_write:")
            && let Some((after_cam, _)) = after_card_cam
            && after_cam != before_card_cam
        {
            match after_cam {
                Some((pan, z)) => self.canvas_save_card_view_zoom(cid, Some(z), Some(pan)),
                None => self.canvas_save_card_view_zoom(cid, None, None),
            }
        }

        self.refresh_layers_context_from(prev_layers_len);

        let after_ver = (
            self.vault.as_ref().map_or(0, |v| v.ver(note)),
            self.unlocked.get(note).map_or(0, |u| u.ver),
        );
        if after_ver != before_ver {
            let after_owned = self.note_text_for(note).to_string();
            self.sync_note_text_across_views(note, None, &after_owned, Some(id), false);
        }

        let undo_handled = std::mem::take(&mut self.canvas.undo_handled_in_view);
        let is_lifted_edit = matches!(id, ViewId::Card(cid) if self.canvas.lifted_edit_session.as_ref().is_some_and(|sess| sess.card_id == *cid));
        if !undo_handled && let Some(before) = before_note_text {
            let after = self.note_text_for(note);
            if after != before {
                if is_lifted_edit {
                    if let ViewId::Card(cid) = id {
                        self.canvas_sync_lifted_edit_fingerprint(cid);
                    }
                } else {
                    let coalesce = matches!(mode, Mode::Source | Mode::Edit);
                    self.push_canvas_note_undo(note.clone(), before, coalesce);
                }
            }
        }

        if let Some(target) = navigated_to {
            self.pending_view_nav = Some(target);
        }
        out
    }

    /// Maps a point `(lx, ly)` from the current view's unscaled layout space (where `on_layout_tx`
    /// reports `board.layout.*` and `map.origin`) into window points for anchoring popups/menus
    /// (`N13`). Identity for `Primary`, `Peek`, and `Beside`.
    pub(crate) fn view_layout_point_to_window(&self, pt: (f32, f32)) -> (f32, f32) {
        if let ViewId::Card(ref cid) = self.active_view
            && let Some(doc) = &self.canvas.doc
            && let Some(node) = doc.nodes.iter().find(|n| n.id == *cid)
        {
            let origin = match self.mode {
                Mode::Board => {
                    let v = self.board.layout.borrow().view;
                    [v[0], v[1]]
                }
                Mode::Map => self.map.bounds.get().local_origin(),
                _ => [0.0, 0.0],
            };
            let card_local_x = pt.0 - origin[0];
            let card_local_y = 28.0 + (pt.1 - origin[1]);
            let win = self.canvas_world_to_win([node.x as f32 + card_local_x, node.y as f32 + card_local_y]);
            return (win[0], win[1]);
        }
        pt
    }

    /// Direct mutable access to the Board inline card composer `TextEdit` for `scope`.
    pub fn board_composer_edit_of(&mut self, scope: &ViewScope) -> &mut rune::TextEdit {
        let board = match scope {
            ViewScope::Primary => &mut self.board,
            ViewScope::Mounted { id, .. } => &mut self.view_slots.entry(id.clone()).or_default().board,
        };
        match &mut board.composer {
            Some(c) => &mut c.edit,
            None => &mut board.composer_spare,
        }
    }

    /// Direct mutable access to the Board inline new-column `TextEdit` for `scope`.
    pub fn board_new_column_edit_of(&mut self, scope: &ViewScope) -> &mut rune::TextEdit {
        let board = match scope {
            ViewScope::Primary => &mut self.board,
            ViewScope::Mounted { id, .. } => &mut self.view_slots.entry(id.clone()).or_default().board,
        };
        match &mut board.new_column {
            Some(nc) => &mut nc.edit,
            None => &mut board.new_column_spare,
        }
    }

    /// Ensures every note card on the active canvas has its own dedicated `ViewSlot` in `self.view_slots`,
    /// hydrating persisted per-element zoom/pan from `node.props` on first creation.
    pub fn canvas_ensure_view_slots(&mut self) {
        let Some(doc) = self.active_canvas_doc() else { return };
        let specs: Vec<_> = doc
            .nodes
            .iter()
            .filter(|n| n.kind == "file")
            .map(|n| {
                let (m, l) = crate::canvas_app::node_view_and_layout(n);
                let z = n.prop_f64("viewZoom").filter(|v| v.is_finite() && *v > 0.0).map(|v| v as f32);
                let pan = n
                    .props
                    .get("viewPan")
                    .and_then(|v| v.as_array())
                    .filter(|a| a.len() == 2)
                    .and_then(|a| Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32]))
                    .filter(|p| p[0].is_finite() && p[1].is_finite());
                (ViewId::Card(n.id.clone()), n.file.clone().unwrap_or_default(), m, l, z, pan)
            })
            .collect();
        for (id, _rel, mode, _layout, saved_z, _saved_pan) in specs {
            let slot = self.view_slots.entry(id).or_default();
            if let Some(z) = saved_z
                && mode != Mode::Map
                && slot.reader.text_zoom.is_none()
            {
                slot.reader.text_zoom = Some(z.clamp(0.5, 2.5));
            }
        }
    }

    /// Flushes any cross-note navigation queued while executing inside a mounted view (`in_view`).
    pub fn flush_pending_view_nav(&mut self, tx: &mut rune::Tx) -> bool {
        if let Some(target) = self.pending_view_nav.take() {
            self.open_file(&target, None, tx);
            true
        } else {
            false
        }
    }

    /// Effective base text size override for a canvas file card, shared by card rendering and
    /// `ViewScope` construction so layout (`map_laid_of`) and drawing (`map_look`) always agree.
    pub(crate) fn canvas_card_size_override(
        &self,
        node: &crate::canvas::CanvasNode,
        mode: Mode,
        layout: Option<ViewLayout>,
    ) -> Option<f32> {
        let style = crate::canvas_app::CanvasNodeStyle::from_node_with_sketchy(node, self.settings().canvas_sketchy);
        let _ = layout;
        let view_zoom = if mode == Mode::Map {
            1.0
        } else {
            self.view_slots
                .get(&ViewId::Card(node.id.clone()))
                .and_then(|sl| sl.reader.text_zoom)
                .or_else(|| node.prop_f64("viewZoom").filter(|v| v.is_finite() && *v > 0.0).map(|v| v as f32))
                .unwrap_or(1.0)
        };
        if style.size_explicit || (view_zoom - 1.0).abs() > 0.005 {
            let base_px = if style.size_explicit {
                style.font_size_px
            } else {
                self.settings().size_for(matches!(mode, Mode::Preview | Mode::Edit)) as f32
            };
            Some((base_px * view_zoom).clamp(8.0, 72.0))
        } else {
            None
        }
    }

    /// Ticks active mounted note views on the current canvas (drag settle, glides,
    /// inline undo expiry) and applies any deferred cross-note navigation from a clicked link.
    pub fn poll_canvas_views(&mut self, t: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = self.flush_pending_view_nav(tx);
        let mut scopes: Vec<ViewScope> = Vec::new();
        if let Some(doc) = self.active_canvas_doc() {
            let zoom = self.active_canvas_zoom();
            for n in &doc.nodes {
                if n.kind != "file" {
                    continue;
                }
                let Some(rel) = n.file.as_deref() else {
                    continue;
                };
                if !crate::canvas_app::is_note_path(rel) {
                    continue;
                }
                let (mode, layout) = crate::canvas_app::node_view_and_layout(n);
                if !matches!(mode, Mode::Map | Mode::Board) {
                    continue;
                }
                let id = ViewId::Card(n.id.clone());
                // Skip idle Column Board cards that have no active drag, fold glide, hold, or
                // inline undo timer to avoid redundant per-tick `in_view` context swaps.
                if mode == Mode::Board
                    && let Some(slot) = self.view_slots.get(&id)
                    && slot.board.fold_glide.is_none()
                    && slot.board.new_column.is_none()
                    && matches!(slot.board.hold, crate::board_drag::Hold::None)
                    && slot.board.row_hold.is_none()
                    && slot.board.inline_undo.is_none()
                    && slot.board.col_glide.is_empty()
                    && slot.board.row_glide.is_none()
                    && slot.board.pending_reveal.is_none()
                {
                    continue;
                }
                let size_override = self.canvas_card_size_override(n, mode, layout);
                scopes.push(ViewScope::Mounted {
                    id,
                    note: rel.to_string(),
                    mode,
                    layout,
                    size: [n.width as f32, (n.height as f32 - 28.0).max(80.0)],
                    zoom,
                    size_override,
                });
            }
        }
        if let Some(sc) = self.canvas_peek_scope() {
            scopes.push(sc);
        }
        if let Some(sc) = self.canvas_beside_scope() {
            scopes.push(sc);
        }
        if let Some(sc) = self.tab_preview_scope() {
            scopes.push(sc);
        }
        for sc in &scopes {
            if let ViewScope::Mounted { mode, .. } = sc {
                match mode {
                    Mode::Board => {
                        changed |= self.in_view(sc, |s| s.poll_board(t, tx));
                    }
                    Mode::Map => {
                        changed |= self.in_view(sc, |s| s.poll_map(t, tx));
                    }
                    _ => {}
                }
            }
        }
        changed
    }

    /// Returns the `ViewScope` for a canvas node id on the active canvas, if it is a live note card.
    pub fn canvas_node_view_scope(&self, node_id: &str) -> Option<ViewScope> {
        let doc = self.active_canvas_doc()?;
        let node = doc.nodes.iter().find(|n| n.id == node_id && n.kind == "file")?;
        let rel = node.file.as_deref()?;
        if !crate::canvas_app::is_note_path(rel) {
            return None;
        }
        let (mode, layout) = if node.blocks().is_some() {
            (Mode::Edit, None)
        } else {
            crate::canvas_app::node_view_and_layout(node)
        };
        let zoom = self.active_canvas_zoom();
        let size_override = self.canvas_card_size_override(node, mode, layout);
        Some(ViewScope::Mounted {
            id: ViewId::Card(node.id.clone()),
            note: rel.to_string(),
            mode,
            layout,
            size: [node.width as f32, (node.height as f32 - 28.0).max(80.0)],
            zoom,
            size_override,
        })
    }

    /// Returns the `ViewScope` for the hovered hidden-tab preview card (`NoteViewSpec::card`
    /// reusing the exact same live Canvas-card codepath for `Preview`, `Source`, `Edit`, `Map`,
    /// and `Board`).
    pub fn tab_preview_scope(&self) -> Option<ViewScope> {
        let (tab, _) = self.tab_bar.preview_card_target()?;
        let crate::app::Shelved::Tab(rel) = tab else { return None };
        let text = self.note_text_for_preview(tab)?;
        let mode = self.note_mode_for_preview(rel, &text);
        if !matches!(mode, Mode::Map | Mode::Board) {
            return None;
        }
        Some(ViewScope::Mounted {
            id: ViewId::Card(format!("tab-preview:{rel}")),
            note: rel.clone(),
            mode,
            layout: None,
            size: [640.0, 464.0],
            zoom: 1.0,
            size_override: None,
        })
    }

    /// Returns the `ViewScope` for the active modal Peek view (`Space` on a canvas card).
    pub fn canvas_peek_scope(&self) -> Option<ViewScope> {
        let pv = self.canvas.peek.as_ref()?;
        let sr = self.canvas.stage_rect.get();
        let w = (sr[2] - 64.0).clamp(360.0, 740.0);
        let h = (sr[3] - 64.0).clamp(280.0, 580.0);
        Some(ViewScope::Mounted {
            id: ViewId::Peek,
            note: pv.file.clone(),
            mode: pv.mode,
            layout: pv.layout,
            size: [w, (h - 40.0).max(160.0)],
            zoom: 1.0,
            size_override: None,
        })
    }

    /// Returns the `ViewScope` for the docked Open-beside pane (`Ctrl+Enter` on a canvas card).
    pub fn canvas_beside_scope(&self) -> Option<ViewScope> {
        let bv = self.canvas.beside.as_ref()?;
        let sr = self.canvas.stage_rect.get();
        let w = (sr[2] * 0.42).clamp(340.0, 520.0);
        let h = sr[3].max(320.0);
        Some(ViewScope::Mounted {
            id: ViewId::Beside,
            note: bv.file.clone(),
            mode: bv.mode,
            layout: bv.layout,
            size: [w, (h - 38.0).max(160.0)],
            zoom: 1.0,
            size_override: None,
        })
    }

    /// Returns the readable text of `rel` (unlocked plaintext if unlocked, empty string if locked,
    /// else vault file text). Never returns ciphertext for a locked note.
    pub fn note_text_for<'a>(&'a self, rel: &str) -> &'a str {
        if let Some((text, _)) = self.draft_text(rel) {
            return text;
        }
        if let Some(u) = self.unlocked.get(rel) {
            return &u.text;
        }
        let Some(raw) = self.files().get(rel) else {
            return "";
        };
        if crate::lock::is_locked(raw) { "" } else { raw.as_str() }
    }

    /// Cached parsed `blocks::Doc` for any note `rel` in the open vault.
    pub fn doc_for(&self, rel: &str) -> Rc<Doc> {
        let text = self.note_text_for(rel);
        let h = text_hash(text);
        if let Some((old_h, doc)) = self.note_views.docs.borrow().get(rel)
            && *old_h == h
        {
            return doc.clone();
        }
        let doc = Rc::new(blocks::build(text));
        self.note_views.docs.borrow_mut().insert(rel.to_string(), (h, doc.clone()));
        doc
    }

    /// Returns the independent Source `TextEdit` for `view` (`None` = `Primary` -> `App::edits`,
    /// `Some(sp)` -> `ViewSlot::source_edit`), never sharing one `TextEdit` across two mounted
    /// Source editors (`MF1`).
    pub fn source_edit_of(&self, view: Option<&NoteViewSpec>) -> Option<&rune::TextEdit> {
        match view {
            None | Some(NoteViewSpec { id: ViewId::Primary, .. }) => {
                self.active.as_deref().and_then(|a| self.edits.get(a))
            }
            Some(sp) => self
                .view_slots
                .get(&sp.id)
                .and_then(|slot| slot.source_edit.as_ref().filter(|(p, _)| p == &sp.note).map(|(_, ed)| ed)),
        }
    }

    /// Ensures an independent Source `TextEdit` exists for `(id, rel)` (`MF1`, `MF2`).
    pub fn ensure_source_edit_for(&mut self, id: &ViewId, rel: &str) -> &mut rune::TextEdit {
        if *id == ViewId::Primary {
            return self.ensure_edit_for(rel);
        }
        let cur_text = self.note_text_for(rel).to_string();
        let slot = self.view_slots.entry(id.clone()).or_default();
        let needs_init = slot.source_edit.as_ref().is_none_or(|(p, _)| p != rel);
        if needs_init {
            let mut ed = rune::TextEdit::new(&cur_text);
            let end = ed.text.len();
            ed.set_selection(end, end);
            slot.source_edit = Some((rel.to_string(), ed));
        }
        &mut slot.source_edit.as_mut().expect("initialized above").1
    }

    /// Single canonical path for updating every mounted editor and view (`Primary` + every
    /// `ViewSlot` Source, Edit/WYSIWYM, Map, Board, and `canvas.lifted_edit_session`) whenever a
    /// note's readable text changes outside a single editor's live keystroke: external watcher
    /// reload, sync apply, "Use disk", conflict resolution, unlock/password-change, task ticks,
    /// Board/Map edits, link rewrites, trash/undo restore, canvas undo/redo, lifted edits, put
    /// back, or move-to-note (`F1`, `MF1`, `MF2`).
    ///
    /// - `exclude`: the `ViewId` whose own editor already holds `new_text` (live typing), or
    ///   `None` when the text came from outside all editors.
    /// - `old_text`: previous readable text when available, used to reconcile Map/Board state
    ///   when `reconcile_spatial` is true.
    pub(crate) fn sync_note_text_across_views(
        &mut self,
        rel: &str,
        old_text: Option<&str>,
        new_text: &str,
        exclude: Option<&ViewId>,
        reconcile_spatial: bool,
    ) {
        fn clamp_char(s: &str, mut p: usize) -> usize {
            p = p.min(s.len());
            while p > 0 && !s.is_char_boundary(p) {
                p -= 1;
            }
            p
        }
        /// Maps byte offset `p` measured in `old_text` into `new_text` through `utf8_diff`:
        /// positions before the edit stay, after it shift by the length delta, and inside it
        /// land at the end of the replacement (`N1`, shared by Source and Edit views).
        fn shift_byte_through_diff(p: usize, old_text: &str, new_text: &str) -> usize {
            if old_text == new_text {
                return clamp_char(new_text, p);
            }
            let (start, old_end, new_end) = crate::wysiwym::utf8_diff(old_text, new_text);
            let raw = if p <= start {
                p
            } else if p >= old_end {
                (p + new_end).saturating_sub(old_end)
            } else {
                new_end
            };
            clamp_char(new_text, raw)
        }
        fn sync_text_edit(ed: &mut rune::TextEdit, new_text: &str) {
            if ed.text == new_text {
                return;
            }
            let (a, f, focused) = (ed.anchor, ed.focus, ed.focused);
            let na = shift_byte_through_diff(a, &ed.text, new_text);
            let nf = shift_byte_through_diff(f, &ed.text, new_text);
            ed.replace_text(new_text.to_string());
            ed.set_selection(na, nf);
            ed.focused = focused;
        }
        fn sync_wysiwym_active(ws: &mut WysiwymState, rel: &str, old_text: Option<&str>, new_text: &str) {
            if let Some(&old_b) = ws.remembered_byte.get(rel) {
                let prev = ws.remembered_text.get(rel).map(String::as_str).or(old_text);
                let new_b = match prev {
                    Some(prev_s) => shift_byte_through_diff(old_b, prev_s, new_text),
                    None => clamp_char(new_text, old_b),
                };
                ws.remembered_byte.insert(rel.to_string(), new_b);
                ws.remembered_line.insert(rel.to_string(), crate::md::line_col(new_text, new_b).0);
                ws.remembered_text.insert(rel.to_string(), new_text.to_string());
            }
            let Some(ab) = ws.active.as_mut() else { return };
            if ab.rel != rel || ab.synced_text == new_text {
                return;
            }
            let (start, old_end, new_end) = crate::wysiwym::utf8_diff(&ab.synced_text, new_text);
            let old_block_bytes = crate::sheet::line_bytes(&ab.synced_text, &ab.lines);
            let old_nl = ab.synced_text[start..old_end].matches('\n').count() as isize;
            let new_nl = new_text[start..new_end].matches('\n').count() as isize;
            let line_delta = new_nl - old_nl;
            if old_end <= old_block_bytes.start {
                let ns = (ab.lines.start as isize + line_delta).max(0) as usize;
                let ne = (ab.lines.end as isize + line_delta).max(ns as isize + 1) as usize;
                ab.lines = ns..ne;
            } else if start < old_block_bytes.end && line_delta != 0 {
                let ne = (ab.lines.end as isize + line_delta).max(ab.lines.start as isize + 1) as usize;
                ab.lines = ab.lines.start..ne;
            }
            let total_lines = new_text.split('\n').count().max(1);
            let ls = ab.lines.start.min(total_lines.saturating_sub(1));
            let le = ab.lines.end.clamp(ls + 1, total_lines);
            ab.lines = ls..le;
            let new_slice = if new_text.is_empty() {
                ""
            } else {
                let r = crate::sheet::line_bytes(new_text, &ab.lines);
                &new_text[r]
            };
            sync_text_edit(&mut ab.edit, new_slice);
            ab.synced_text = new_text.to_string();
            ab.base_text = new_text.to_string();
            ab.dirty_in_block = false;
            let block_start = crate::sheet::line_bytes(new_text, &ab.lines).start;
            let gf = clamp_char(new_text, block_start + ab.edit.focus.min(ab.edit.text.len()));
            ws.remembered_byte.insert(rel.to_string(), gf);
            ws.remembered_line.insert(rel.to_string(), crate::md::line_col(new_text, gf).0);
            ws.remembered_text.insert(rel.to_string(), new_text.to_string());
        }

        // Reconcile any active lifted-card edit session for `rel` when updated from outside that card.
        let lifted_card_id = self
            .canvas
            .lifted_edit_session
            .as_ref()
            .filter(|sess| sess.rel == rel && exclude != Some(&ViewId::Card(sess.card_id.clone())))
            .map(|sess| sess.card_id.clone());
        if let Some(cid) = lifted_card_id {
            let resolve_brefs = |s: &App, brefs: &[crate::canvas::BlockRef]| -> Option<std::ops::Range<usize>> {
                let mut lo = usize::MAX;
                let mut hi = 0usize;
                for br in brefs {
                    match s.canvas_resolve_block_cached(rel, br) {
                        crate::canvas::ResolvedBlock::Exact(ib) => {
                            lo = lo.min(ib.lines.start);
                            hi = hi.max(ib.lines.end);
                        }
                        crate::canvas::ResolvedBlock::Changed { .. } => return None,
                    }
                }
                (lo < hi).then_some(lo..hi)
            };
            let cur_resolved = self
                .canvas
                .doc
                .as_ref()
                .and_then(|d| d.nodes.iter().find(|n| n.id == cid))
                .and_then(|n| n.blocks())
                .and_then(|brefs| resolve_brefs(self, &brefs));
            // N4: If the lifted card's current `blocks` hash reflects unsaved typing that was just
            // discarded (e.g. "Use disk"), also check `sess.before_canvas`'s original `blocks`:
            // if the disk note still holds the original lifted line, restore the card's block ref
            // instead of stranding it on "This line changed".
            let (resolved_lines, restored_blocks) = if let Some(lines) = cur_resolved {
                (Some(lines), None)
            } else {
                let orig_brefs = self
                    .canvas
                    .lifted_edit_session
                    .as_ref()
                    .and_then(|sess| sess.before_canvas.nodes.iter().find(|n| n.id == cid))
                    .and_then(|n| n.blocks());
                if let Some(brefs) = orig_brefs
                    && let Some(lines) = resolve_brefs(self, &brefs)
                {
                    (Some(lines), Some(brefs))
                } else {
                    (None, None)
                }
            };
            if let Some(brefs) = restored_blocks
                && let Ok(val) = serde_json::to_value(brefs)
                && let Some(doc) = self.canvas.doc.as_mut()
                && let Some(n) = doc.nodes.iter_mut().find(|n| n.id == cid)
            {
                n.props.insert("blocks".into(), val);
                self.save_active_canvas();
            }
            match resolved_lines {
                Some(new_lines) => {
                    if let Some(sess) = self.canvas.lifted_edit_session.as_mut() {
                        sess.range = new_lines.clone();
                        sess.before_note = new_text.to_string();
                    }
                    if let Some(slot) = self.view_slots.get_mut(&ViewId::Card(cid.clone()))
                        && let Some(ab) = slot.wysiwym.active.as_mut()
                        && ab.rel == rel
                    {
                        ab.lines = new_lines;
                        let new_slice = if new_text.is_empty() {
                            ""
                        } else {
                            let r = crate::sheet::line_bytes(new_text, &ab.lines);
                            &new_text[r]
                        };
                        sync_text_edit(&mut ab.edit, new_slice);
                        ab.synced_text = new_text.to_string();
                        ab.base_text = new_text.to_string();
                        ab.dirty_in_block = false;
                        let block_start = crate::sheet::line_bytes(new_text, &ab.lines).start;
                        let gf = clamp_char(new_text, block_start + ab.edit.focus.min(ab.edit.text.len()));
                        slot.wysiwym.remembered_byte.insert(rel.to_string(), gf);
                        slot.wysiwym.remembered_line.insert(rel.to_string(), crate::md::line_col(new_text, gf).0);
                        slot.wysiwym.remembered_text.insert(rel.to_string(), new_text.to_string());
                    }
                }
                None => {
                    // Outside edit rewrote/deleted the lifted block: cancel stale edit session so
                    // "This line changed" appears instead of letting stale edits clobber disk.
                    self.canvas.lifted_edit_session = None;
                    if self.canvas.stepped_in.as_deref() == Some(cid.as_str()) {
                        self.canvas.stepped_in = None;
                    }
                    if let Some(slot) = self.view_slots.get_mut(&ViewId::Card(cid)) {
                        slot.wysiwym.active = None;
                    }
                }
            }
        }

        if exclude != Some(&ViewId::Primary) {
            if let Some(ed) = self.edits.get_mut(rel) {
                sync_text_edit(ed, new_text);
            }
            sync_wysiwym_active(&mut self.wysiwym, rel, old_text, new_text);
        }
        for (vid, slot) in self.view_slots.iter_mut() {
            if exclude == Some(vid) {
                continue;
            }
            if let Some((path, ed)) = slot.source_edit.as_mut()
                && path == rel
            {
                sync_text_edit(ed, new_text);
            }
            sync_wysiwym_active(&mut slot.wysiwym, rel, old_text, new_text);
        }

        if reconcile_spatial
            && let Some(old) = old_text
            && old != new_text
        {
            let any_spatial = self.map.views.contains_key(rel)
                || self.board.expanded.contains_key(rel)
                || self.board.folded_cols.contains_key(rel)
                || self.board.composer.as_ref().is_some_and(|c| c.rel == rel)
                || self.view_slots.values().any(|sl| {
                    sl.map.views.contains_key(rel)
                        || sl.board.expanded.contains_key(rel)
                        || sl.board.folded_cols.contains_key(rel)
                        || sl.board.composer.as_ref().is_some_and(|c| c.rel == rel)
                });
            if any_spatial {
                let was = crate::map::build(&blocks::build(old), old, rel);
                let now = crate::map::build(&blocks::build(new_text), new_text, rel);
                let splice = crate::map::diff(old, new_text);
                if exclude != Some(&ViewId::Primary) {
                    Self::reconcile_map_state_reload(&mut self.map, rel, &was, &now, &splice);
                    Self::reconcile_board_state_reload(&mut self.board, rel, Some(&was), &now, Some(&splice));
                }
                for (vid, slot) in self.view_slots.iter_mut() {
                    if exclude == Some(vid) {
                        continue;
                    }
                    Self::reconcile_map_state_reload(&mut slot.map, rel, &was, &now, &splice);
                    Self::reconcile_board_state_reload(&mut slot.board, rel, Some(&was), &now, Some(&splice));
                }
            }
        }
    }

    /// Drops every cached editor buffer and inline editing session for `rel` across `Primary` and
    /// all mounted `ViewSlot`s (used on relock, password change elsewhere, lock-all, and external
    /// deletion so locked plaintext or deleted note text never lingers in any mounted view).
    pub(crate) fn purge_note_editors(&mut self, rel: &str) {
        self.edits.remove(rel);
        if self.wysiwym.active.as_ref().is_some_and(|ab| ab.rel == rel) {
            self.wysiwym.active = None;
        }
        if self.map.inline.as_ref().is_some_and(|e| e.rel == rel) {
            self.map.inline = None;
        }
        if self.board.composer.as_ref().is_some_and(|c| c.rel == rel) {
            self.board.composer = None;
        }
        if self.canvas.lifted_edit_session.as_ref().is_some_and(|s| s.rel == rel) {
            self.canvas.lifted_edit_session = None;
        }
        for slot in self.view_slots.values_mut() {
            if slot.source_edit.as_ref().is_some_and(|(p, _)| p == rel) {
                slot.source_edit = None;
            }
            if slot.wysiwym.active.as_ref().is_some_and(|ab| ab.rel == rel) {
                slot.wysiwym.active = None;
            }
            if slot.map.inline.as_ref().is_some_and(|e| e.rel == rel) {
                slot.map.inline = None;
            }
            if slot.board.composer.as_ref().is_some_and(|c| c.rel == rel) {
                slot.board.composer = None;
            }
        }
    }

    /// Remaps all per-view editor, reader, map, board, and lifted-edit references from `from` to
    /// `to` when a note or folder is renamed or moved (`F1`).
    pub(crate) fn remap_view_slots_note_path(&mut self, from: &str, to: &str) {
        if let Some(sess) = self.canvas.lifted_edit_session.as_mut()
            && sess.rel == from
        {
            sess.rel = to.to_string();
        }
        if let Some(p) = self.canvas.peek.as_mut()
            && p.file == from
        {
            p.file = to.to_string();
        }
        if let Some(b) = self.canvas.beside.as_mut()
            && b.file == from
        {
            b.file = to.to_string();
        }
        for slot in self.view_slots.values_mut() {
            if let Some((path, _)) = slot.source_edit.as_mut()
                && path == from
            {
                *path = to.to_string();
            }
            if let Some(ab) = slot.wysiwym.active.as_mut()
                && ab.rel == from
            {
                ab.rel = to.to_string();
            }
            if let Some(line) = slot.wysiwym.remembered_line.remove(from) {
                slot.wysiwym.remembered_line.insert(to.to_string(), line);
            }
            if let Some(byte) = slot.wysiwym.remembered_byte.remove(from) {
                slot.wysiwym.remembered_byte.insert(to.to_string(), byte);
            }
            if let Some(txt) = slot.wysiwym.remembered_text.remove(from) {
                slot.wysiwym.remembered_text.insert(to.to_string(), txt);
            }
            slot.reader.remap_position(from, to);
            if let Some(mv) = slot.map.views.remove(from) {
                slot.map.views.insert(to.to_string(), mv);
            }
            if let Some(inl) = slot.map.inline.as_mut()
                && inl.rel == from
            {
                inl.rel = to.to_string();
            }
            if let Some(exp) = slot.board.expanded.remove(from) {
                slot.board.expanded.insert(to.to_string(), exp);
            }
            if let Some(fc) = slot.board.folded_cols.remove(from) {
                slot.board.folded_cols.insert(to.to_string(), fc);
            }
            if let Some(c) = slot.board.composer.as_mut()
                && c.rel == from
            {
                c.rel = to.to_string();
            }
        }
    }

    /// Ensures a live `TextEdit` exists in `self.edits` for `rel` (never clobbering in-flight
    /// keystrokes before `on_input_change` commits them via `after_edit`).
    pub fn ensure_edit_for(&mut self, rel: &str) -> &mut rune::TextEdit {
        if !self.edits.contains_key(rel) {
            let cur_text = self.note_text_for(rel).to_string();
            self.edits.insert(rel.to_string(), rune::TextEdit::new(&cur_text));
        }
        self.edits.get_mut(rel).expect("inserted above")
    }

    /// Focuses/selects a lifted target card on the active canvas.
    pub fn canvas_focus_card(&mut self, card_id: &str) {
        self.canvas_focus_card_impl(card_id);
    }
}
