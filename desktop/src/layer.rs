//! The layers over the window: everything that opens over the page and takes the keyboard
//! while it is open (ARCHITECTURE.md, "Layers"). One model for all of them:
//!
//! - At most one layer is open. A menu can open over the layer it was opened in (a field's
//!   menu over the edit sheet, a row's menu over the sidebar's drawer), and the Tag Picker over
//!   a card's mini window; anything else replaces whatever was open.
//! - Each layer remembers where focus was when it opened, and gives it back as it closes, by
//!   whatever way it closes.
//! - Each remembers what the page showed when it opened. A light layer (a menu or a drawer)
//!   closes when that changes; every layer closes when the window leaves the folder.
//! - `keys::on_key` decides what a key does while one is open, and `ui::layer` gives each its
//!   plane, its scrim and its outside-press behaviour.

use rune::Tx;

use crate::app::{App, Drawer, Mode, Palette, Screen};
use crate::folders::MenuOn;
use crate::sheet::Sheet;

pub enum LockDialog {
    /// Setting a new password, with why the last try was refused.
    Set(Option<String>),
    /// Changing the password of an already-unlocked note in place, with any validation error.
    Change(Option<String>),
    /// Confirming removing the password and saving the note as plain text on disk.
    ConfirmRemove,
    /// Unlocking a locked note in place (e.g. from a canvas card) without leaving the current tab.
    UnlockNote { rel: String, error: Option<String> },
}

/// State of the Kanban card input-multiselect Tag Picker (`Layer::TagPicker`, `t`).
pub struct TagPicker {
    /// Card node IDs being tagged (1 for single selection, N for multi-selection).
    pub targets: Vec<crate::map::NodeId>,
    /// Tags initially present on all target cards when opened (used to compute add/remove delta).
    pub initial: Vec<String>,
    /// Tags currently toggled on in this pass.
    pub selected: Vec<String>,
    /// Tags appearing on the current board `(tag, card_count)`.
    pub board_tags: Vec<(String, usize)>,
    /// Tags appearing across other notes in the vault `(tag, note_count)` (excluding `board_tags`).
    pub vault_tags: Vec<(String, usize)>,
    /// Search / new-tag input.
    pub q: rune::TextEdit,
    /// Highlighted row index across the combined selectable list.
    pub idx: usize,
}

/// Which popover pane(s) `Layer::Layouts` renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutsPane {
    /// Display mode list only (left half of the titlebar split pill, `mode-menu-btn`).
    Mode,
    /// Layout tile grid only (right half of the titlebar split pill `layout-menu-btn` or `L`).
    Layout,
    /// Both mode list and contextual layout tile grid together (Canvas file card picker).
    Both,
}

pub enum Layer {
    /// The quick switcher or the command palette.
    Palette(Palette),
    /// Kanban card tag multiselect picker (`t`).
    TagPicker(TagPicker),
    Settings,
    /// The lock dialog: setting a password or confirming its removal.
    Lock(LockDialog),
    /// The keyboard help, with its search.
    Help(crate::help::Search),
    /// The edit sheet over the reader.
    Sheet(Box<Sheet>),
    /// The sidebar or the outline over the page, in a window too narrow to dock it.
    Drawer(Drawer),
    Menu(Menu),
    /// An image on the map, large (MAP-047).
    Lightbox(Lightbox),
    /// Expanded full-width scrollable Preview table in a `MiniCard` (`P-PRV-04`).
    Table(ExpandedTable),
    /// Expanded zoomable Mermaid diagram in a `MiniCard` (`P-MD-06`).
    Mermaid(ExpandedMermaid),
    /// Display mode menu and/or layout tile selector (`LayoutsPane`).
    Layouts(LayoutsPane),
}

/// Expanded full-width table modal (`Layer::Table`, `P-PRV-04`), identified by its first source line.
pub struct ExpandedTable {
    pub line: usize,
}

/// Expanded zoomable Mermaid diagram modal (`Layer::Mermaid`, `P-MD-06`), identified by its first
/// source line and current zoom multiplier (`0.5..=3.0`).
pub struct ExpandedMermaid {
    pub line: usize,
    pub zoom: f32,
}

/// The lightbox's image (or gallery of images), and the source lines its Edit Markdown button opens.
pub struct Lightbox {
    pub images: Vec<crate::md::Img>,
    pub index: usize,
    pub lines: std::ops::Range<usize>,
}

impl Lightbox {
    pub fn current(&self) -> &crate::md::Img {
        &self.images[self.index.min(self.images.len().saturating_sub(1))]
    }
}

/// Grace window (seconds) keeping an open submenu alive while the pointer moves diagonally
/// across sibling parent rows inside the hover-intent safe triangle (`P-MOT-02`).
pub const SUBMENU_INTENT_GRACE_SECS: f64 = 0.30;

/// Active child submenu anchored to a trigger row of the open [`Menu`].
#[derive(Clone, Debug, PartialEq)]
pub struct OpenSubmenu {
    /// Key of the parent trigger row (e.g. `"menu-export"`, `"menu-move-folder"`).
    pub trigger_key: String,
    /// Trigger row's laid-out rect `[x, y, w, h]` in window coordinates.
    pub trigger_rect: [f32; 4],
    /// Input source that opened this submenu (`Pointer` animates, `Keyboard` snaps instantly, `P-MOT-01`).
    pub opened_by: crate::motion::InputSource,
}

/// Deferred hover action queued while the pointer traverses the hover-intent safe triangle.
#[derive(Clone, Debug, PartialEq)]
pub enum PendingSubmenuHover {
    Close,
    Open { trigger_key: String, trigger_rect: [f32; 4] },
}

/// A menu, at the point it opened at, on what it opened on.
pub struct Menu {
    pub at: (f32, f32),
    pub of: MenuOf,
    /// Currently open child submenu, if any.
    pub submenu: Option<OpenSubmenu>,
    /// Last recorded pointer position over the parent menu surface (window coordinates).
    pub pointer: Option<(f32, f32)>,
    /// Pointer apex where the user began heading from the trigger row toward the submenu.
    pub intent_origin: Option<(f32, f32)>,
    /// Deadline (`App::now`) when a guarded sibling hover commits if the pointer stays parked.
    pub intent_until: Option<f64>,
    /// Sibling hover target deferred while inside the safe triangle.
    pub pending_hover: Option<PendingSubmenuHover>,
    /// Whether the pointer is currently inside the open submenu panel.
    pub in_submenu: bool,
    /// True when the last submenu dismissal was keyboard-triggered (`Transition::none()`).
    pub sub_instant_exit: bool,
    /// Last laid-out parent menu panel rect `[x, y, w, h]`.
    pub parent_rect: [f32; 4],
    /// Last laid-out submenu panel rect `[x, y, w, h]`.
    pub sub_rect: [f32; 4],
    /// Live laid-out window rects for parent menu trigger rows (updated via `live_only`).
    pub row_rects: std::collections::HashMap<String, [f32; 4]>,
    /// Mounted view scope active when this menu opened (`Primary` for the main window).
    pub view_scope: crate::note_view::ViewScope,
}

impl Menu {
    pub fn new(at: (f32, f32), of: MenuOf) -> Self {
        Self {
            at,
            of,
            submenu: None,
            pointer: None,
            intent_origin: None,
            intent_until: None,
            pending_hover: None,
            in_submenu: false,
            sub_instant_exit: false,
            parent_rect: [0.0; 4],
            sub_rect: [0.0; 4],
            row_rects: std::collections::HashMap::new(),
            view_scope: crate::note_view::ViewScope::Primary,
        }
    }
}

/// Returns true when pointer `p` lies inside the hover-intent safe triangle stretching from
/// `origin` to the near vertical edge of `sub_rect` (`sub_on_right` chooses the left or right
/// edge of `sub_rect`), with small outer slop so brisk diagonal motion never drops the submenu.
pub fn point_in_safe_triangle(p: (f32, f32), origin: (f32, f32), sub_rect: [f32; 4], sub_on_right: bool) -> bool {
    let [sx, sy, sw, sh] = sub_rect;
    if sw <= 0.0 || sh <= 0.0 {
        return false;
    }
    const APEX_SLOP: f32 = 4.0;
    const EDGE_SLOP: f32 = 6.0;
    let a = if sub_on_right { (origin.0 - APEX_SLOP, origin.1) } else { (origin.0 + APEX_SLOP, origin.1) };
    let edge_x = if sub_on_right { sx } else { sx + sw };
    let b = (edge_x, sy - EDGE_SLOP);
    let c = (edge_x, sy + sh + EDGE_SLOP);
    // Require `p` to lie between the apex and the submenu edge along X so moving backward away
    // from the submenu immediately exits grace.
    let in_x = if sub_on_right { p.0 >= a.0 && p.0 <= edge_x + 2.0 } else { p.0 <= a.0 && p.0 >= edge_x - 2.0 };
    if !in_x {
        return false;
    }
    let cross = |u: (f32, f32), v: (f32, f32), q: (f32, f32)| (v.0 - u.0) * (q.1 - u.1) - (v.1 - u.1) * (q.0 - u.0);
    let d1 = cross(a, b, p);
    let d2 = cross(b, c, p);
    let d3 = cross(c, a, p);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

/// What a menu was opened on.
pub enum MenuOf {
    /// The vault's label in the sidebar: switch folder, new folder.
    Folder,
    /// A note, a folder or the tree's empty space (`folders::MenuOn`).
    Tree(MenuOn),
    /// The tree menu's second step for a folder with notes: delete it or not.
    DeleteFolder(String),
    /// A text field, by key: the source editor or the edit sheet's (WR-135, SHEET-032).
    Edit(String),
    /// A block of the page, by its first source line (RD-68).
    Block(usize),
    /// A map node (MAP-062).
    Node(crate::map::NodeId),
    /// Quick-move heading picker for a map node (`M`).
    MapMove(crate::map::NodeId),
    /// A board card (BRD-028).
    BoardCard(crate::map::NodeId),
    /// A board column header or folded rail.
    BoardColumn(crate::map::NodeId),
    /// Quick-move column picker for a board card (`M`).
    BoardMove(crate::map::NodeId),
    /// The board's Tags menu under the top bar's `board-tags-btn` (BRD-009): show or hide each
    /// tag and set the swimlane order. `Menu::at` is the button's bottom-right corner.
    BoardTags,
    /// A recent folder row on the welcome screen.
    RecentVault(std::path::PathBuf),
    /// An Open shelf tab in the sidebar: rename, copy path, close, close others.
    Tab(crate::app::Shelved),
    /// Copy-format picker for a Preview or expanded table (`Markdown`, `CSV`, `TSV`, `P-PRV-04`).
    TableCopy(usize),
    /// A row of a table in Edit mode, by the table's first line. Row 0 is the header.
    TableRow(usize, usize),
    /// A column of a table in Edit mode.
    TableColumn(usize, usize),
    /// Sidebar note sort order picker (`A–Z`, `Modified`, `Created`, `P-SIDE-03`).
    NoteSort,
    /// Attachments Gallery topbar filter dropdown (`All`, `Images`, `Files`, `Unlinked`).
    AttachmentFilter,
    /// Attachments Gallery topbar sort dropdown (`Name`, `Modified`, `Size`).
    AttachmentSort,
    /// Right-click context menu on an attachment tile (`Preview`, `Open linking note`,
    /// `Copy link`, `Show in folder`, `Move to trash`).
    Attachment(String),
    /// Top-bar open tabs dropdown under `tabs-menu-btn`.
    OpenTabs,
    /// Right-click context menu on a card inside an open canvas.
    CanvasCard(String),
    /// Right-click context menu on empty canvas table space (world coordinates).
    CanvasEmpty([f32; 2]),
    /// Right-click context menu on a drawn canvas edge (`edge_id`).
    CanvasEdge(String),
    /// Quick menu when dragging a connection line into empty space (`Threads.dc.html`).
    CanvasConnectDrop { from: String, world: [f32; 2] },
    /// Picker listing blocks & sections of a note card to lift onto the canvas (Stage 6).
    CanvasLiftPicker(String),
    /// Confirmation popover when dropping a lifted block card onto a different note card (Stage 6).
    CanvasMoveBlock { lifted_id: String, target_id: String },
}

impl MenuOf {
    /// The key of the menu's card, which the view gives it and a keyboard open focuses.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Folder => "vault-menu",
            Self::Tree(_) | Self::DeleteFolder(_) => "tree-menu",
            Self::Edit(_) => "edit-menu",
            Self::Block(_) => "block-menu",
            Self::Node(_) => "node-menu",
            Self::MapMove(_) => "map-move-menu",
            Self::BoardCard(_) => "board-card-menu",
            Self::BoardColumn(_) => "board-col-menu",
            Self::BoardMove(_) => "board-move-menu",
            Self::BoardTags => "board-tags-menu",
            Self::RecentVault(_) => "recent-menu",
            Self::Tab(_) => "tab-menu",
            Self::TableCopy(_) => "table-copy-menu",
            Self::TableRow(..) => "table-row-menu",
            Self::TableColumn(..) => "table-column-menu",
            Self::NoteSort => "sort-menu",
            Self::AttachmentFilter => "att-filter-menu",
            Self::AttachmentSort => "att-sort-menu",
            Self::Attachment(_) => "att-menu",
            Self::OpenTabs => "tabs-menu",
            Self::CanvasCard(_) => "canvas-card-menu",
            Self::CanvasEmpty(_) => "canvas-empty-menu",
            Self::CanvasEdge(_) => "canvas-edge-menu",
            Self::CanvasConnectDrop { .. } => "canvas-connect-drop-menu",
            Self::CanvasLiftPicker(_) => "canvas-lift-picker-menu",
            Self::CanvasMoveBlock { .. } => "canvas-move-block-menu",
        }
    }
}

/// Which layer, without its state: what a key toggles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Palette,
    TagPicker,
    Settings,
    Lock,
    Help,
    Sheet,
    Drawer(Drawer),
    Menu,
    Lightbox,
    Table,
    Mermaid,
    Layouts,
}

impl Layer {
    pub fn kind(&self) -> Kind {
        match self {
            Layer::Palette(_) => Kind::Palette,
            Layer::TagPicker(_) => Kind::TagPicker,
            Layer::Settings => Kind::Settings,
            Layer::Lock(_) => Kind::Lock,
            Layer::Help(_) => Kind::Help,
            Layer::Sheet(_) => Kind::Sheet,
            Layer::Drawer(d) => Kind::Drawer(*d),
            Layer::Menu(_) => Kind::Menu,
            Layer::Lightbox(_) => Kind::Lightbox,
            Layer::Table(_) => Kind::Table,
            Layer::Mermaid(_) => Kind::Mermaid,
            Layer::Layouts(_) => Kind::Layouts,
        }
    }
}

impl Kind {
    /// A menu, a drawer or the layout picker: the page around it stays in view, so a window
    /// shortcut closes it and acts as if it had not been there, and a change to the page closes it.
    pub fn light(self) -> bool {
        matches!(self, Kind::Drawer(_) | Kind::Menu | Kind::Layouts)
    }
}

/// The key of the unified popover's mode row for `m`.
pub fn mode_key(m: Mode) -> &'static str {
    match m {
        Mode::Source => "mode-source",
        Mode::Edit => "mode-edit",
        Mode::Preview => "mode-preview",
        Mode::Map => "mode-map",
        Mode::Board => "mode-board",
    }
}

/// The key of the layout picker's tile for a map layout `l`.
pub fn tile_key(l: crate::map::Layout) -> String {
    format!("layout-{}", l.word())
}

/// The key of the layout picker's tile for a board layout `l`.
pub fn board_tile_key(l: crate::board::Layout) -> String {
    format!("layout-{}", l.word())
}

/// The key of the layout picker's tile for a preview layout `l`.
pub fn preview_tile_key(l: crate::front_matter::PreviewLayout) -> String {
    format!("layout-{}", l.word())
}

/// A field the page opens for a name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    /// The note's name, in the title bar.
    NoteName,
    /// A new folder's name, in the tree.
    FolderName,
}

impl Field {
    /// The drawer the field shows in while that drawer is open; None when it shows under
    /// every layer.
    fn drawer(self) -> Option<Drawer> {
        match self {
            Field::NoteName => None,
            Field::FolderName => Some(Drawer::Sidebar),
        }
    }
}

/// An open layer.
pub struct Open {
    pub layer: Layer,
    /// Whether the pointer or the keyboard opened this layer (`P-MOT-01`).
    pub opened_by: crate::motion::InputSource,
    /// The element focus goes back to as it closes; `None` leaves it to Rune's modal, which
    /// gives it back to what had it.
    back: Option<String>,
    /// What the page showed as it opened.
    over: Context,
    /// The window's size as it opened: a menu closes when it changes, since the page under
    /// it reflows.
    size: (f32, f32),
    /// Mounted view scope active when this layer opened (`Primary` for the main window, `N4`/`N5`).
    pub view_scope: crate::note_view::ViewScope,
}

/// What the page shows: the screen, the folder, the note and how it shows. A light layer
/// closes when it changes.
#[derive(Clone, PartialEq, Debug)]
struct Context {
    screen: Screen,
    folder: Option<std::path::PathBuf>,
    note: Option<String>,
    mode: Mode,
    locked: bool,
    zen: bool,
    docked: (bool, bool),
}

impl App {
    fn context(&self) -> Context {
        Context {
            screen: self.screen,
            folder: self.vault.as_ref().map(|v| v.path.clone()),
            note: self.active.clone(),
            mode: self.mode,
            locked: self.active.as_deref().is_some_and(|a| self.note_locked(a)),
            zen: self.focus,
            docked: (self.persist.left_open, self.persist.right_open),
        }
    }

    fn window_size(&self) -> (f32, f32) {
        (self.view_w.get(), self.view_h.get())
    }

    /// The top layer, if one is open.
    pub fn layer(&self) -> Option<&Layer> {
        self.layers.last().map(|o| &o.layer)
    }

    /// Every open layer, bottom first.
    pub fn open_layers(&self) -> impl DoubleEndedIterator<Item = &Layer> {
        self.layers.iter().map(|o| &o.layer)
    }

    /// Every open layer entry (with input-source metadata), bottom first.
    pub fn open_entries(&self) -> impl DoubleEndedIterator<Item = &Open> {
        self.layers.iter()
    }

    pub fn layer_is(&self, kind: Kind) -> bool {
        self.layer().is_some_and(|l| l.kind() == kind)
    }

    /// The open palette or quick switcher.
    pub fn pal(&self) -> Option<&Palette> {
        self.open_layers().find_map(|l| match l {
            Layer::Palette(p) => Some(p),
            _ => None,
        })
    }

    pub fn pal_mut(&mut self) -> Option<&mut Palette> {
        self.layers.iter_mut().find_map(|o| match &mut o.layer {
            Layer::Palette(p) => Some(p),
            _ => None,
        })
    }

    /// The open Kanban card Tag Picker.
    pub fn tag_picker(&self) -> Option<&TagPicker> {
        self.open_layers().find_map(|l| match l {
            Layer::TagPicker(tp) => Some(tp),
            _ => None,
        })
    }

    pub fn tag_picker_mut(&mut self) -> Option<&mut TagPicker> {
        self.layers.iter_mut().find_map(|o| match &mut o.layer {
            Layer::TagPicker(tp) => Some(tp),
            _ => None,
        })
    }

    /// The open drawer.
    pub fn drawer(&self) -> Option<Drawer> {
        self.open_layers().find_map(|l| match l {
            Layer::Drawer(d) => Some(*d),
            _ => None,
        })
    }

    /// The open menu.
    pub fn menu(&self) -> Option<&Menu> {
        self.open_layers().find_map(|l| match l {
            Layer::Menu(m) => Some(m),
            _ => None,
        })
    }

    /// What opened the menu: a press, or the keyboard.
    pub fn menu_opened_by(&self) -> crate::motion::InputSource {
        self.open_entries().find(|o| matches!(o.layer, Layer::Menu(_))).map_or_else(Default::default, |o| o.opened_by)
    }

    /// Mutable access to the open menu.
    pub fn menu_mut(&mut self) -> Option<&mut Menu> {
        self.layers.iter_mut().find_map(|o| match &mut o.layer {
            Layer::Menu(m) => Some(m),
            _ => None,
        })
    }

    /// Records the parent menu's laid-out window rectangle without triggering a view rebuild.
    pub fn menu_record_parent_rect(&mut self, rect: [f32; 4], tx: &mut Tx) {
        if let Some(m) = self.menu_mut() {
            m.parent_rect = rect;
        }
        tx.live_only();
    }

    /// Records the open submenu's laid-out window rectangle without triggering a view rebuild.
    pub fn menu_record_sub_rect(&mut self, rect: [f32; 4], tx: &mut Tx) {
        if let Some(m) = self.menu_mut() {
            m.sub_rect = rect;
        }
        tx.live_only();
    }

    /// Records a parent menu trigger row's live window rectangle without triggering a view rebuild.
    pub fn menu_record_row_rect(&mut self, key: &str, rect: [f32; 4], tx: &mut Tx) {
        if let Some(m) = self.menu_mut() {
            m.row_rects.insert(key.to_string(), rect);
            if let Some(open) = &mut m.submenu
                && open.trigger_key == key
            {
                open.trigger_rect = rect;
            }
        }
        tx.live_only();
    }

    /// Opens the child submenu anchored to `trigger_key`. Keyboard opens (`ArrowRight`, `Enter`,
    /// `Space`) snap immediately (`InputSource::Keyboard`, `P-MOT-01`) and focus `sub_key`'s
    /// first item with a visible ring.
    pub fn open_submenu(
        &mut self,
        trigger_key: String,
        fallback_rect: [f32; 4],
        sub_key: &str,
        source: crate::motion::InputSource,
        tx: &mut Tx,
    ) {
        let Some(m) = self.menu_mut() else { return };
        let trigger_rect = m.row_rects.get(&trigger_key).copied().unwrap_or(fallback_rect);
        let center = (trigger_rect[0] + trigger_rect[2] * 0.5, trigger_rect[1] + trigger_rect[3] * 0.5);
        m.submenu = Some(OpenSubmenu { trigger_key, trigger_rect, opened_by: source });
        m.pending_hover = None;
        m.intent_until = None;
        m.in_submenu = false;
        m.sub_instant_exit = source.is_keyboard();
        m.intent_origin = m.pointer.or(Some(center));
        if source.is_keyboard() {
            tx.focus(sub_key.to_string(), true);
        }
    }

    /// Closes the active child submenu. When `refocus_trigger` is true (`ArrowLeft`), keyboard
    /// focus returns to the parent trigger row with its ring visible.
    pub fn close_submenu(&mut self, refocus_trigger: bool, source: crate::motion::InputSource, tx: &mut Tx) {
        let Some(m) = self.menu_mut() else { return };
        let prev = m.submenu.take();
        m.pending_hover = None;
        m.intent_until = None;
        m.in_submenu = false;
        m.sub_rect = [0.0; 4];
        m.sub_instant_exit = source.is_keyboard();
        if refocus_trigger && let Some(open) = prev {
            tx.focus(open.trigger_key, true);
        }
    }

    /// Handles pointer hover entering a parent menu row, applying hover-intent safe-triangle grace
    /// so diagonal movement from an open submenu's trigger toward the submenu never drops it.
    pub fn menu_hover_row(&mut self, row_key: &str, submenu_fallback: Option<[f32; 4]>, tx: &mut Tx) {
        let now = self.now.get();
        let Some(m) = self.menu_mut() else { return };
        match &m.submenu {
            None => {
                if let Some(fb) = submenu_fallback {
                    let trigger_rect = m.row_rects.get(row_key).copied().unwrap_or(fb);
                    let center = (trigger_rect[0] + trigger_rect[2] * 0.5, trigger_rect[1] + trigger_rect[3] * 0.5);
                    m.submenu = Some(OpenSubmenu {
                        trigger_key: row_key.to_string(),
                        trigger_rect,
                        opened_by: crate::motion::InputSource::Pointer,
                    });
                    m.intent_origin = m.pointer.or(Some(center));
                    m.pending_hover = None;
                    m.intent_until = None;
                    m.sub_instant_exit = false;
                } else {
                    tx.live_only();
                }
            }
            Some(open) if open.trigger_key == row_key => {
                m.pending_hover = None;
                m.intent_until = None;
                if let Some(ptr) = m.pointer {
                    m.intent_origin = Some(ptr);
                }
                tx.live_only();
            }
            Some(_) => {
                let in_grace = m.pointer.zip(m.intent_origin).is_some_and(|(ptr, origin)| {
                    let sub_on_right = m.sub_rect[0] >= m.parent_rect[0];
                    point_in_safe_triangle(ptr, origin, m.sub_rect, sub_on_right)
                });
                if in_grace {
                    m.pending_hover = Some(match submenu_fallback {
                        Some(fb) => {
                            let trigger_rect = m.row_rects.get(row_key).copied().unwrap_or(fb);
                            PendingSubmenuHover::Open { trigger_key: row_key.to_string(), trigger_rect }
                        }
                        None => PendingSubmenuHover::Close,
                    });
                    m.intent_until = Some(now + SUBMENU_INTENT_GRACE_SECS);
                    tx.wake_after(std::time::Duration::from_secs_f64(SUBMENU_INTENT_GRACE_SECS + 0.01));
                    tx.live_only();
                } else if let Some(fb) = submenu_fallback {
                    let trigger_rect = m.row_rects.get(row_key).copied().unwrap_or(fb);
                    let center = (trigger_rect[0] + trigger_rect[2] * 0.5, trigger_rect[1] + trigger_rect[3] * 0.5);
                    m.submenu = Some(OpenSubmenu {
                        trigger_key: row_key.to_string(),
                        trigger_rect,
                        opened_by: crate::motion::InputSource::Pointer,
                    });
                    m.intent_origin = m.pointer.or(Some(center));
                    m.pending_hover = None;
                    m.intent_until = None;
                    m.sub_rect = [0.0; 4];
                    m.sub_instant_exit = false;
                } else {
                    m.submenu = None;
                    m.pending_hover = None;
                    m.intent_until = None;
                    m.sub_rect = [0.0; 4];
                    m.sub_instant_exit = false;
                }
            }
        }
    }

    /// Tracks pointer movement over the parent menu body to maintain the safe-triangle apex and
    /// immediately commit a deferred sibling hover once the pointer leaves the corridor.
    pub fn menu_pointer_move(&mut self, x: f32, y: f32, tx: &mut Tx) {
        let now = self.now.get();
        let Some(m) = self.menu_mut() else {
            tx.live_only();
            return;
        };
        m.pointer = Some((x, y));
        let Some(open) = &m.submenu else {
            tx.live_only();
            return;
        };
        let tr = m.row_rects.get(&open.trigger_key).copied().unwrap_or(open.trigger_rect);
        let on_trigger = x >= tr[0] && x <= tr[0] + tr[2] && y >= tr[1] && y <= tr[1] + tr[3];
        if on_trigger {
            m.intent_origin = Some((x, y));
            m.pending_hover = None;
            m.intent_until = None;
            tx.live_only();
            return;
        }
        if m.pending_hover.is_some() {
            let sub_on_right = m.sub_rect[0] >= m.parent_rect[0];
            let still_in = m.intent_origin.is_some_and(|origin| point_in_safe_triangle((x, y), origin, m.sub_rect, sub_on_right));
            if still_in {
                m.intent_until = Some(now + SUBMENU_INTENT_GRACE_SECS);
                tx.wake_after(std::time::Duration::from_secs_f64(SUBMENU_INTENT_GRACE_SECS + 0.01));
                tx.live_only();
            } else {
                Self::commit_pending_submenu(m);
            }
        } else {
            tx.live_only();
        }
    }

    /// Tracks pointer enter/leave on the open submenu panel; entering cancels any pending sibling close.
    pub fn menu_submenu_hover(&mut self, inside: bool, tx: &mut Tx) {
        if let Some(m) = self.menu_mut() {
            m.in_submenu = inside;
            if inside {
                m.pending_hover = None;
                m.intent_until = None;
            }
        }
        tx.live_only();
    }

    fn commit_pending_submenu(m: &mut Menu) -> bool {
        m.intent_until = None;
        let Some(pending) = m.pending_hover.take() else { return false };
        match pending {
            PendingSubmenuHover::Close => {
                m.sub_rect = [0.0; 4];
                m.sub_instant_exit = false;
                m.submenu.take().is_some()
            }
            PendingSubmenuHover::Open { trigger_key, trigger_rect } => {
                let center = (trigger_rect[0] + trigger_rect[2] * 0.5, trigger_rect[1] + trigger_rect[3] * 0.5);
                m.submenu = Some(OpenSubmenu {
                    trigger_key,
                    trigger_rect,
                    opened_by: crate::motion::InputSource::Pointer,
                });
                m.intent_origin = m.pointer.or(Some(center));
                m.sub_rect = [0.0; 4];
                m.sub_instant_exit = false;
                true
            }
        }
    }

    /// Expires a parked hover-intent grace timer once the pointer rests outside the trigger row.
    pub(crate) fn poll_menu(&mut self, t: f64, tx: &mut Tx) -> bool {
        let Some(m) = self.menu_mut() else { return false };
        if m.in_submenu {
            return false;
        }
        let Some(until) = m.intent_until else { return false };
        if t >= until {
            Self::commit_pending_submenu(m)
        } else {
            tx.wake_after(std::time::Duration::from_secs_f64((until - t).max(0.01)));
            false
        }
    }

    /// View scope associated with the topmost open layer of `kind`, or `Primary`.
    pub fn layer_scope(&self, kind: Kind) -> crate::note_view::ViewScope {
        self.layers
            .iter()
            .rev()
            .find(|o| o.layer.kind() == kind)
            .map(|o| o.view_scope.clone())
            .unwrap_or(crate::note_view::ViewScope::Primary)
    }

    /// The open edit sheet.
    pub fn sheet(&self) -> Option<&Sheet> {
        self.open_layers().find_map(|l| match l {
            Layer::Sheet(sh) => Some(&**sh),
            _ => None,
        })
    }

    pub fn sheet_mut(&mut self) -> Option<&mut Sheet> {
        self.layers.iter_mut().find_map(|o| match &mut o.layer {
            Layer::Sheet(sh) => Some(&mut **sh),
            _ => None,
        })
    }

    /// The lock dialog refuses a password, and says why.
    pub fn refuse_lock(&mut self, why: String) {
        if let Some(Layer::Lock(LockDialog::Set(e) | LockDialog::Change(e))) = self.layers.last_mut().map(|o| &mut o.layer) {
            *e = Some(why);
        }
    }

    /// Opens `layer` over the page, closing whatever was open. It takes over where focus goes
    /// back to from the layer it replaces, so a palette that gives way to Settings still hands
    /// the keyboard back to the note. A menu opens over the layer it was opened in, replacing
    /// only a menu, and a field's menu gives focus back to its field; the Tag Picker opens over a
    /// card's mini window and gives focus back inside it. Find closes too, keeping
    /// its query, and the layer gives the keyboard back to the note, not to find's field.
    pub fn open_layer(&mut self, mut layer: Layer, tx: &mut Tx) {
        let mut view_scope = self.current_view_scope();
        if view_scope.is_primary()
            && matches!(layer, Layer::Menu(_) | Layer::TagPicker(_) | Layer::Sheet(_))
            && let Some(parent_scope) = self
                .layers
                .iter()
                .rev()
                .find_map(|o| (!o.view_scope.is_primary()).then(|| o.view_scope.clone()))
        {
            view_scope = parent_scope;
        }
        if let Layer::Menu(ref mut m) = layer
            && m.view_scope.is_primary()
        {
            m.view_scope = view_scope.clone();
        }
        if let Layer::Sheet(ref mut sh) = layer
            && sh.view_scope.is_primary()
        {
            sh.view_scope = view_scope.clone();
        }
        let found = self.hide_find(tx);
        if found && !self.writing_note() {
            // Find's field had the keyboard; the reader's page takes it back as the layer closes.
            tx.blur();
        }
        let replaced = match &layer {
            Layer::Menu(_) => self.layers.pop_if(|o| matches!(o.layer, Layer::Menu(_))).into_iter().collect(),
            // The Tag Picker opens over a card's mini window, which then shows the tags it set.
            Layer::TagPicker(_) if self.layer_is(Kind::Sheet) => Vec::new(),
            _ => std::mem::take(&mut self.layers),
        };
        if replaced.iter().any(|o| matches!(o.layer, Layer::Sheet(_))) {
            self.sheet_settle_notice();
        }
        if replaced.iter().any(|o| matches!(o.layer, Layer::Lock(_))) {
            self.cancel_lock_job();
        }
        if !matches!(layer, Layer::Layouts(_)) && replaced.iter().any(|o| matches!(o.layer, Layer::Layouts(_))) {
            self.canvas.picker_node = None;
        }
        // One that gives way to this one, now or earlier in this change, leaves at once rather
        // than fading out under it.
        self.layer_swap = !replaced.is_empty() || self.handed.is_some();
        self.layer_swap_shown.set(false);
        // A drag in the tree or on the board under it ends: its ghost would outlive the press.
        self.dragging = None;
        if !matches!(layer, Layer::Drawer(Drawer::Sidebar)) {
            self.search_opened_sidebar = false;
        }
        self.quiet_typing.wake(false);
        self.reader.bloom.reset();
        self.board_cancel_hold();
        self.board_clear_drafts();
        let back = match (&layer, replaced.into_iter().next()) {
            (Layer::Menu(Menu { of: MenuOf::Edit(field), .. }), _) => Some(field.to_string()),
            (_, Some(first)) => first.back,
            (_, None) if found => self.writing_note().then(|| "editor".to_string()),
            (_, None) => self.handed.take().unwrap_or_else(|| self.focus_now(tx)),
        };
        self.handed = None;
        // Opened by keys, a drawer's first stop takes the keyboard with its ring, so the next
        // key visibly acts on it. Rune's modal would focus it without one.
        if let Layer::Drawer(d) = &layer {
            if tx.by_keys() {
                let target = if *d == Drawer::Sidebar {
                    if self.note_mode() { self.sidebar_stop() } else { "search".into() }
                } else {
                    "outline-over".into()
                };
                tx.focus(target, true);
            }
            // When the sidebar drawer opens, scroll an expanded active note into view so deep
            // notes are visible even inside short drawers (520×400, 640×480).
            if *d == Drawer::Sidebar
                && !self.note_mode()
                && self.query.text.trim().is_empty()
                && self.side_folded() != Some(crate::sidebar::Section::Vault)
                && let Some(a) = self.active.as_deref()
                && self.files().contains_key(a)
                && self.ancestors_expanded(a)
            {
                self.tree_reveal = None;
                tx.scroll_into_view_in("side-scroll", crate::folders::row_key("file", a));
            }
        }
        let opened_by = crate::motion::InputSource::from_tx(tx);
        if opened_by.is_keyboard() {
            // A layer opened by keys shows whole at once (`P-MOT-01`). `Transition::none()` on its
            // plane is not enough: what the plane holds mounts in the same commit and would play
            // Rune's default 0.3 s fade.
            tx.instant();
        }
        self.layers.push(Open { layer, opened_by, back, over: self.context(), size: self.window_size(), view_scope });
        if self.drawer().is_some() {
            self.map_drawer_opened(tx);
        }
    }

    /// Returns which pane of `Layer::Layouts` is currently active on top, if any.
    pub fn layouts_pane(&self) -> Option<LayoutsPane> {
        match self.layer() {
            Some(Layer::Layouts(pane)) => Some(*pane),
            _ => None,
        }
    }

    /// Opens or toggles the display mode menu (`Layer::Layouts(LayoutsPane::Mode)`) from the
    /// left half of the titlebar split pill (`mode-menu-btn`).
    pub fn toggle_mode_menu(&mut self, tx: &mut Tx) {
        if self.layouts_pane() == Some(LayoutsPane::Mode) && self.canvas.picker_node.is_none() {
            self.close_layer(tx);
            return;
        }
        if !self.active_layout().is_some_and(crate::layout::Layout::is_file) || self.active_locked() {
            return;
        }
        if self.drawer().is_some() {
            self.close_layers(tx);
        }
        match self.mode {
            Mode::Map => {
                self.map_commit(tx);
            }
            Mode::Board => self.board_clear_drafts(),
            _ => {}
        }
        let target = mode_key(self.mode);
        let by_keys = tx.by_keys();
        if self.layouts_pane().is_some() {
            tx.instant();
        }
        self.open_layer(Layer::Layouts(LayoutsPane::Mode), tx);
        if by_keys {
            tx.focus(target, true);
        }
    }

    /// Opens or toggles the layout tile selector (`Layer::Layouts(LayoutsPane::Layout)`) from the
    /// right half of the titlebar split pill (`layout-menu-btn`).
    pub fn toggle_layout_picker(&mut self, tx: &mut Tx) {
        if self.layouts_pane() == Some(LayoutsPane::Layout) && self.canvas.picker_node.is_none() {
            self.close_layer(tx);
            return;
        }
        if !self.active_layout().is_some_and(crate::layout::Layout::is_file) || self.active_locked() {
            return;
        }
        let focus_key = match self.mode {
            Mode::Preview => preview_tile_key(self.preview_layout()),
            Mode::Map => {
                self.map_commit(tx);
                tile_key(self.map_tree().opts.layout)
            }
            Mode::Board => {
                self.board_clear_drafts();
                board_tile_key(self.board_layout())
            }
            Mode::Source | Mode::Edit => return,
        };
        if self.drawer().is_some() {
            self.close_layers(tx);
        }
        let by_keys = tx.by_keys();
        if self.layouts_pane().is_some() {
            tx.instant();
        }
        self.open_layer(Layer::Layouts(LayoutsPane::Layout), tx);
        if by_keys {
            tx.focus(focus_key, true);
        }
    }

    /// Switches display mode from inside the mode menu (`Layer::Layouts(LayoutsPane::Mode)`) and
    /// closes the popover so focus lands cleanly on the new view.
    pub fn pick_mode_in_popover(&mut self, to: Mode, tx: &mut Tx) {
        if to == Mode::Board && !self.active_is_kanban() {
            return;
        }
        self.close_layer(tx);
        self.show_mode(to, tx);
    }

    /// Opens the layout picker for Preview, Map, or Board mode and puts the keyboard on the tile
    /// of the note's active layout, ringed when opened by keys (MAP-089). Closes it when already open.
    pub fn open_layouts(&mut self, tx: &mut Tx) {
        if let crate::note_view::ViewId::Card(cid) = self.active_view.clone() {
            if self.layer_is(Kind::Layouts) {
                self.canvas.picker_node = None;
                self.close_layer(tx);
            } else {
                self.canvas_open_layout_picker(&cid, tx);
            }
            return;
        }
        if self.layouts_pane() == Some(LayoutsPane::Layout) {
            self.close_layer(tx);
            return;
        }
        let focus_key = match self.mode {
            Mode::Preview => {
                if !self.has_active_note() || self.active_locked() {
                    return;
                }
                preview_tile_key(self.preview_layout())
            }
            Mode::Map => {
                if !self.map_editable() {
                    return;
                }
                self.map_commit(tx);
                tile_key(self.map_tree().opts.layout)
            }
            Mode::Board => {
                if !self.board_editable() {
                    return;
                }
                self.board_clear_drafts();
                board_tile_key(self.board_layout())
            }
            _ => return,
        };
        self.open_layer(Layer::Layouts(LayoutsPane::Layout), tx);
        tx.focus(focus_key, tx.by_keys());
    }

    /// Opens a menu of `of` at `at`. A key that opens it (Shift+F10, the Menu key, `M`, Enter)
    /// marks its first item, as a native menu does (WR-193): the keys that come next land on a
    /// highlight the user can see. Single-action pointer menus that arm Enter immediately
    /// (`RecentVault`) show visible focus on their item right away (`REVEALWEL`).
    pub fn open_menu(&mut self, of: MenuOf, at: (f32, f32), tx: &mut Tx) {
        let mark = tx.by_keys() || matches!(of, MenuOf::RecentVault(_));
        let focus_target = match of {
            MenuOf::OpenTabs => self
                .tab_bar_model()
                .hidden_tabs()
                .into_iter()
                .next()
                .map(|t| format!("tabs-item:{}", t.key()))
                .unwrap_or_else(|| of.key().to_string()),
            _ => of.key().to_string(),
        };
        self.open_layer(Layer::Menu(Menu::new(at, of)), tx);
        if mark {
            tx.focus(focus_target, true);
        }
    }

    /// Opens a layer outside any event (a scene, a test): focus goes back where Rune's modal
    /// found it.
    pub fn show_layer(&mut self, layer: Layer) {
        if self.layers.iter().any(|o| matches!(o.layer, Layer::Lock(_))) {
            self.cancel_lock_job();
        }
        if !matches!(layer, Layer::Layouts(_)) && self.layers.iter().any(|o| matches!(o.layer, Layer::Layouts(_))) {
            self.canvas.picker_node = None;
        }
        self.layers.clear();
        self.quiet_typing.wake(false);
        self.reader.bloom.reset();
        self.board_cancel_hold();
        self.board_clear_drafts();
        self.layers.push(Open { layer, opened_by: crate::motion::InputSource::Pointer, back: None, over: self.context(), size: self.window_size(), view_scope: self.current_view_scope() });
    }

    /// Where focus is as a layer opens: what had it, and in the writer, the note. A press on a
    /// button in the window's chrome leaves the note's caret where it was, so a layer opened by
    /// the pointer hands the keyboard back to the note.
    fn focus_now(&self, tx: &Tx) -> Option<String> {
        let note = self.writing_note().then(|| "editor".to_string());
        if tx.by_keys() { tx.focused().map(str::to_string).or(note) } else { note.or_else(|| tx.focused().map(str::to_string)) }
    }

    /// The note is open in the writer (`Source` or `Edit` live WYSIWYM mode).
    pub(crate) fn writing_note(&self) -> bool {
        self.screen == Screen::Vault
            && matches!(self.mode, Mode::Source | Mode::Edit)
            && self.has_active_note()
            && !self.active_locked()
    }

    /// The keyboard goes back to the note: to the editor in the writer, else to the reader's
    /// anchor (`focus::NOTE`), which hands the reader its keys. Tab then goes on from the note,
    /// into its links, however the note got the keyboard.
    pub fn keys_to_note(&mut self, tx: &mut Tx) {
        if self.active_view != crate::note_view::ViewId::Primary {
            match self.mode {
                Mode::Source | Mode::Edit => tx.focus(self.vk("editor"), false),
                _ => tx.focus(self.vk(crate::focus::NOTE), false),
            }
            return;
        }
        if self.is_canvas_tab() {
            tx.focus("canvas-stage", false);
            return;
        }
        if self.writing_note() {
            self.focus_editor(tx);
        } else if self.screen == Screen::Vault && self.active_locked() {
            tx.focus(crate::focus::UNLOCK_PASS, false);
        } else if self.screen == Screen::Vault {
            tx.focus(crate::focus::NOTE, false);
        } else {
            tx.blur();
        }
    }

    /// Closes the top layer and gives focus back to where it was before it opened.
    pub fn close_layer(&mut self, tx: &mut Tx) {
        if let Some(open) = self.layers.pop() {
            if crate::motion::InputSource::from_tx(tx).is_keyboard() {
                self.layer_swap = true;
                self.layer_swap_shown.set(false);
            }
            if matches!(open.layer, Layer::Settings) {
                self.key_edit = None;
                self.keys_query = rune::TextEdit::new("");
                self.sys_font_picker = None;
                self.sys_font_query = rune::TextEdit::new("");
                self.attachments.disarm_clean();
            }
            if matches!(open.layer, Layer::Sheet(_)) {
                self.sheet_settle_notice();
            }
            if matches!(open.layer, Layer::Lock(_)) {
                self.cancel_lock_job();
            }
            if matches!(open.layer, Layer::Drawer(_)) {
                self.map_drawer_closed(tx);
            }
            if matches!(open.layer, Layer::Layouts(_)) {
                self.canvas.picker_node = None;
            }
            // S7: When closing a layer opened from a mounted view (card, Peek, Open-beside) and
            // no parent layer remains, return keyboard focus to that mounted view instead of
            // falling back to `canvas-stage`.
            if self.layers.is_empty()
                && let crate::note_view::ViewScope::Mounted { id, mode, .. } = &open.view_scope
            {
                let prefix = id.prefix().unwrap_or_default();
                let back_in_view = open.back.as_deref().is_some_and(|k| k.starts_with(&prefix));
                if back_in_view {
                    self.give_back(open.back, tx);
                } else {
                    let target = match mode {
                        Mode::Source | Mode::Edit => id.key("editor"),
                        _ => id.key(crate::focus::NOTE),
                    };
                    tx.focus(target, false);
                }
            } else {
                self.give_back(open.back, tx);
            }
        }
    }

    /// A menu's item is picked: the menu closes, giving focus back, and the item runs. An item
    /// that opens a name field gives it the keyboard (`field_opened`).
    pub fn pick(&mut self, run: &dyn Fn(&mut App, &mut Tx), tx: &mut Tx) {
        let scope = self
            .menu()
            .map(|m| m.view_scope.clone())
            .unwrap_or(crate::note_view::ViewScope::Primary);
        self.close_layer(tx);
        self.in_view(&scope, |s| run(s, tx));
    }

    /// A name field opens and asks for the keyboard, from a menu's item, a button or a key.
    /// When it shows behind the layers still open (a note's name in the title bar, behind the
    /// sidebar's drawer), they close, with no hand-back, so the field takes the keys rather
    /// than a stop in the drawer.
    pub(crate) fn field_opened(&mut self, field: Field) {
        if !self.layers.is_empty() && field.drawer() != self.drawer() {
            if self.sheet().is_some() {
                self.sheet_settle_notice();
            }
            if self.layers.iter().any(|o| matches!(o.layer, Layer::Lock(_))) {
                self.cancel_lock_job();
            }
            if self.layers.iter().any(|o| matches!(o.layer, Layer::Layouts(_))) {
                self.canvas.picker_node = None;
            }
            self.layers.clear();
            self.handed = None;
        }
    }

    /// A row's menu deleted what the row showed. The row cannot take focus back, so the drawer
    /// it was in closes and the note gets the keys, as when the open note is deleted.
    pub fn row_deleted(&mut self, tx: &mut Tx) {
        self.close_drawer(tx);
        self.keys_to_note(tx);
    }

    /// Refreshes the page-context snapshot of any layers opened from `from..` (e.g. opened from
    /// inside `App::in_view` on a canvas card so `drop_stale_layers` compares against the canvas).
    pub(crate) fn refresh_layers_context_from(&mut self, from: usize) {
        if self.layers.len() > from {
            let ctx = self.context();
            let size = self.window_size();
            for open in &mut self.layers[from..] {
                open.over = ctx.clone();
                open.size = size;
            }
        }
    }

    /// Refreshes the page-context snapshot of any open Sidebar drawer so `Ctrl+Enter`
    /// multi-open from search keeps the drawer open instead of closing it as stale (`P-PAL-04`).
    pub(crate) fn refresh_sidebar_drawer_context(&mut self) {
        let now = self.context();
        for open in &mut self.layers {
            if matches!(open.layer, Layer::Drawer(Drawer::Sidebar)) {
                open.over = now.clone();
            }
        }
    }

    /// Refreshes the page-context snapshot of any open `MenuOf::OpenTabs` dropdown so closing
    /// the active tab inside it keeps the dropdown open while other tabs remain.
    pub(crate) fn refresh_open_tabs_menu_context(&mut self) {
        let now = self.context();
        for open in &mut self.layers {
            if matches!(open.layer, Layer::Menu(Menu { of: MenuOf::OpenTabs, .. })) {
                open.over = now.clone();
            }
        }
    }

    /// Closes a drawer that is open, with no hand-back: the caller gives the keyboard on.
    pub(crate) fn close_drawer(&mut self, tx: &mut Tx) {
        let had_drawer = self.drawer().is_some();
        if had_drawer && crate::motion::InputSource::from_tx(tx).is_keyboard() {
            self.layer_swap = true;
            self.layer_swap_shown.set(false);
        }
        self.layers.retain(|o| !matches!(o.layer, Layer::Drawer(_)));
        if had_drawer {
            self.map_drawer_closed(tx);
        }
    }

    /// Closes every open layer.
    pub fn close_layers(&mut self, tx: &mut Tx) {
        if !self.layers.is_empty() {
            if crate::motion::InputSource::from_tx(tx).is_keyboard() {
                self.layer_swap = true;
                self.layer_swap_shown.set(false);
            }
            self.key_edit = None;
            self.keys_query = rune::TextEdit::new("");
            self.sys_font_picker = None;
            self.sys_font_query = rune::TextEdit::new("");
            self.attachments.disarm_clean();
            if self.sheet().is_some() {
                self.sheet_settle_notice();
            }
            if self.layers.iter().any(|o| matches!(o.layer, Layer::Lock(_))) {
                self.cancel_lock_job();
            }
            if self.layers.iter().any(|o| matches!(o.layer, Layer::Layouts(_))) {
                self.canvas.picker_node = None;
            }
            let had_drawer = self.drawer().is_some();
            let back = self.layers.swap_remove(0).back;
            self.layers.clear();
            if had_drawer {
                self.map_drawer_closed(tx);
            }
            self.give_back(back, tx);
        }
    }

    /// Esc, or a press outside the top layer. The edit sheet asks before it drops a change
    /// (SHEET-037 to SHEET-039).
    pub fn dismiss(&mut self, tx: &mut Tx) {
        match self.layer() {
            Some(Layer::Sheet(_)) => self.sheet_escape(tx),
            Some(_) => self.close_layer(tx),
            None => {}
        }
    }

    /// Focus goes back where it was, unless this change already put it somewhere (a picked
    /// item that renames a note focuses the name). A layer that opens in the same change
    /// takes it over (`open_layer`).
    fn give_back(&mut self, back: Option<String>, tx: &mut Tx) {
        if let Some(key) = &back {
            // A stop shows its ring, so the next key visibly acts on it (FOCUS).
            tx.return_focus(key.clone(), tx.focus_visible() || crate::focus::stop(key).is_some());
        }
        self.handed = Some(back);
    }

    /// Before each frame: a layer whose page changed under it closes, and with it everything
    /// over it; a menu closes when the window's size changes too. A layer opened in the same
    /// change keeps its hand-over only until then.
    pub(crate) fn drop_stale_layers(&mut self, tx: &mut Tx) -> bool {
        self.handed = None;
        if self.layer_swap_shown.take() {
            self.layer_swap = false;
        }
        if self.layers.is_empty() {
            return false;
        }
        let now = self.context();
        let size = self.window_size();
        let gone = |o: &Open| match o.layer {
            Layer::Drawer(d) => !self.drawer_fits(d),
            Layer::Menu(_) => o.size != size,
            Layer::Table(_) | Layer::Mermaid(_) => o.over.note != now.note || o.over.mode != now.mode || now.locked,
            _ => false,
        };
        let stale = |o: &Open| o.over.screen != now.screen || o.over.folder != now.folder || (o.layer.kind().light() && o.over != now) || gone(o);
        let Some(i) = self.layers.iter().position(stale) else { return false };
        if self.layers[i..].iter().any(|o| matches!(o.layer, Layer::Sheet(_))) {
            self.sheet_settle_notice();
        }
        if self.layers[i..].iter().any(|o| matches!(o.layer, Layer::Lock(_))) {
            self.cancel_lock_job();
        }
        if self.layers[i..].iter().any(|o| matches!(o.layer, Layer::Layouts(_))) {
            self.canvas.picker_node = None;
        }
        let had_drawer = self.layers[i..].iter().any(|o| matches!(o.layer, Layer::Drawer(_)));
        let back = self.layers[i].back.clone();
        self.layers.truncate(i);
        if had_drawer {
            self.map_drawer_closed(tx);
        }
        if i == 0 {
            self.give_back(back, tx);
            self.handed = None;
        }
        true
    }
}

/// The layer an action's key opens and closes again: pressed while that layer is open, it
/// closes it, rather than closing it and acting.
pub fn toggles(id: &str) -> Option<Kind> {
    match id {
        "app.settings" | "reader.settings" | "map.settings" | "board.settings" => Some(Kind::Settings),
        "app.help" | "reader.help" | "map.help" | "board.help" => Some(Kind::Help),
        "app.toggle-sidebar" | "reader.toggle-sidebar" | "map.toggle-sidebar" | "board.toggle-sidebar" => Some(Kind::Drawer(Drawer::Sidebar)),
        "app.toggle-outline" | "reader.toggle-outline" | "map.toggle-outline" | "board.toggle-outline" => Some(Kind::Drawer(Drawer::Outline)),
        "map.layout" | "board.layout" | "reader.layout" => Some(Kind::Layouts),
        _ => None,
    }
}
