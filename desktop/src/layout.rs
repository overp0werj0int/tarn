//! Unified workspace layout model (`LayoutTarget`, `Layout`, `SurfaceKind`, `LayoutSpec`).
//!
//! Every open workspace tab resolves to one [`LayoutTarget`] (a file, a folder, or a future
//! synthetic view) paired with one active [`Layout`]. All chrome — the 3-section top bar,
//! Zen floating pill (`focus_bar`), viewport overlays (`scroll_thumb`, fades, Find bar), right
//! Outline/Inspector shell, focus panes, and Command Palette commands — reads [`Layout::spec`]
//! from one single code path instead of scattering `if is_attachments()` branches.

use crate::app::{App, Mode, Screen, TabKind};

/// Layouts tied to a single Markdown file (aliases [`Mode`] to preserve `state.json` compatibility).
pub type FileLayout = Mode;

/// Layouts tied to a vault folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FolderLayout {
    /// Live Attachments Gallery (`Attachments/`).
    Attachments,
    /// Trash gallery (`Trash` / `.trash/`).
    Trash,
}

/// Unified active workspace layout — every open workspace tab resolves to exactly one `Layout`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    File(FileLayout),
    Canvas,
    Folder(FolderLayout),
}

/// Viewport / scroll / overlay physics class of a layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    /// Vertical scrolling page or grid (`col` viewport, native throw/fling, floating scrollbar
    /// thumb, Zen top/bottom fades). Used by Source, Preview, Attachments, and future Journal.
    Page,
    /// Infinite 2D pan/zoom canvas with zoom HUD and custom throw physics. Used by Map.
    Canvas,
    /// Horizontal multi-column board with per-column vertical scroll. Used by Board.
    Board,
}

/// Declarative chrome and interaction contract for a [`Layout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutSpec {
    /// Viewport scroll / thumb / fade physics class.
    pub surface: SurfaceKind,
    /// Whether Zen mode hides chrome and floats the top-right `zen-actions` pill.
    pub supports_zen: bool,
    /// Whether the Zen top hint displays word count (`Source` / `Preview` only).
    pub zen_word_count: bool,
    /// Whether the global topbar section includes Find (and `doc-main` mounts `find_bar`).
    pub supports_find: bool,
    /// Tooltip / placeholder label for Find (`"Find in note"` vs `"Find in attachments"`).
    pub find_label: &'static str,
    /// Whether the global topbar section includes Help.
    pub supports_help: bool,
    /// Whether this layout has a right Outline / Inspector panel.
    pub supports_outline: bool,
    /// Accessible title of the right Outline / Inspector panel.
    pub outline_label: &'static str,
    /// Tooltip when the right panel is open.
    pub outline_hide_tip: &'static str,
    /// Tooltip when the right panel is closed.
    pub outline_show_tip: &'static str,
}

impl Layout {
    /// Declarative chrome and viewport contract for this layout.
    pub const fn spec(self) -> LayoutSpec {
        match self {
            Layout::File(Mode::Source) => LayoutSpec {
                surface: SurfaceKind::Page,
                supports_zen: true,
                zen_word_count: true,
                supports_find: true,
                find_label: "Find in note",
                supports_help: true,
                supports_outline: true,
                outline_label: "Outline",
                outline_hide_tip: "Hide outline",
                outline_show_tip: "Show outline",
            },
            Layout::File(Mode::Edit) => LayoutSpec {
                surface: SurfaceKind::Page,
                supports_zen: true,
                zen_word_count: true,
                supports_find: true,
                find_label: "Find in note",
                supports_help: true,
                supports_outline: true,
                outline_label: "Outline",
                outline_hide_tip: "Hide outline",
                outline_show_tip: "Show outline",
            },
            Layout::File(Mode::Preview) => LayoutSpec {
                surface: SurfaceKind::Page,
                supports_zen: true,
                zen_word_count: true,
                supports_find: true,
                find_label: "Find in note",
                supports_help: true,
                supports_outline: true,
                outline_label: "Outline",
                outline_hide_tip: "Hide outline",
                outline_show_tip: "Show outline",
            },
            Layout::File(Mode::Map) => LayoutSpec {
                surface: SurfaceKind::Canvas,
                supports_zen: true,
                zen_word_count: false,
                supports_find: true,
                find_label: "Find in note",
                supports_help: true,
                supports_outline: true,
                outline_label: "Outline",
                outline_hide_tip: "Hide outline",
                outline_show_tip: "Show outline",
            },
            Layout::File(Mode::Board) => LayoutSpec {
                surface: SurfaceKind::Board,
                supports_zen: true,
                zen_word_count: false,
                supports_find: true,
                find_label: "Find in note",
                supports_help: true,
                supports_outline: true,
                outline_label: "Outline",
                outline_hide_tip: "Hide outline",
                outline_show_tip: "Show outline",
            },
            Layout::Canvas => LayoutSpec {
                surface: SurfaceKind::Canvas,
                supports_zen: true,
                zen_word_count: false,
                supports_find: true,
                find_label: "Find on canvas",
                supports_help: true,
                supports_outline: true,
                outline_label: "Canvas panel",
                outline_hide_tip: "Hide panel",
                outline_show_tip: "Show panel",
            },
            Layout::Folder(FolderLayout::Attachments) => LayoutSpec {
                surface: SurfaceKind::Page,
                supports_zen: true,
                zen_word_count: false,
                supports_find: true,
                find_label: "Find in attachments",
                supports_help: true,
                supports_outline: true,
                outline_label: "Inspector",
                outline_hide_tip: "Hide inspector",
                outline_show_tip: "Show inspector",
            },
            Layout::Folder(FolderLayout::Trash) => LayoutSpec {
                surface: SurfaceKind::Page,
                supports_zen: true,
                zen_word_count: false,
                supports_find: true,
                find_label: "Find in trash",
                supports_help: true,
                supports_outline: false,
                outline_label: "Trash",
                outline_hide_tip: "Hide panel",
                outline_show_tip: "Show panel",
            },
        }
    }

    pub const fn is_file(self) -> bool {
        matches!(self, Layout::File(_))
    }

    pub const fn find_action(self) -> Option<&'static str> {
        match self {
            Layout::File(Mode::Preview) => Some("reader.find"),
            Layout::File(Mode::Map) => Some("map.find"),
            Layout::File(Mode::Board) => Some("board.find"),
            Layout::File(Mode::Source | Mode::Edit) => Some("writer.find"),
            Layout::Canvas => Some("reader.find"),
            Layout::Folder(FolderLayout::Attachments | FolderLayout::Trash) => Some("reader.find"),
        }
    }

    pub const fn help_action(self) -> Option<&'static str> {
        match self {
            Layout::File(Mode::Preview) => Some("reader.help"),
            Layout::File(Mode::Map) => Some("map.help"),
            Layout::File(Mode::Board) => Some("board.help"),
            Layout::File(Mode::Source | Mode::Edit) => Some("app.help"),
            Layout::Canvas => Some("app.help"),
            Layout::Folder(FolderLayout::Attachments | FolderLayout::Trash) => Some("app.help"),
        }
    }

    pub const fn sidebar_action(self) -> &'static str {
        match self {
            Layout::File(Mode::Map) => "map.toggle-sidebar",
            Layout::File(Mode::Preview) => "reader.toggle-sidebar",
            Layout::File(Mode::Source | Mode::Edit | Mode::Board)
            | Layout::Canvas
            | Layout::Folder(FolderLayout::Attachments | FolderLayout::Trash) => "app.toggle-sidebar",
        }
    }

    pub const fn outline_action(self) -> &'static str {
        match self {
            Layout::File(Mode::Map) => "map.toggle-outline",
            Layout::File(Mode::Preview) => "reader.toggle-outline",
            Layout::File(Mode::Source | Mode::Edit | Mode::Board)
            | Layout::Canvas
            | Layout::Folder(FolderLayout::Attachments | FolderLayout::Trash) => "app.toggle-outline",
        }
    }
}

impl App {
    /// Resolves the active workspace tab's unified [`Layout`], or `None` when no tab is open or
    /// outside `Screen::Vault`.
    pub fn active_layout(&self) -> Option<Layout> {
        if self.screen != Screen::Vault {
            return None;
        }
        match self.active_tab_kind()? {
            TabKind::Note(_) => Some(Layout::File(self.mode)),
            TabKind::Canvas(_) => Some(Layout::Canvas),
            TabKind::Attachments => Some(Layout::Folder(FolderLayout::Attachments)),
            TabKind::Trash => Some(Layout::Folder(FolderLayout::Trash)),
        }
    }

    /// Whether the right Outline/Inspector panel prefers to be open for `layout` when docked.
    pub fn layout_right_open(&self, layout: Layout) -> bool {
        match layout {
            Layout::File(_) => self.persist.right_open,
            Layout::Canvas => self.canvas.panel_open,
            Layout::Folder(FolderLayout::Attachments) => self.attachments.inspector_open,
            Layout::Folder(FolderLayout::Trash) => false,
        }
    }

    /// True when the active workspace tab supports Zen mode.
    pub fn layout_supports_zen(&self) -> bool {
        self.active_layout().is_some_and(|l| l.spec().supports_zen)
    }
}
