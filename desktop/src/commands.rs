//! The command palette and quick switcher: which items show, and what they do.

use rune::Tx;

use crate::app::{App, Mode, PalMode};
use crate::md;

pub type Run = fn(&mut App, &mut Tx);

/// Semantic icon tag for palette commands and items (mapped to Phosphor glyphs in `ui/palette.rs`,
/// matching regular menus 1:1 without coupling `commands` to `ui`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdIcon {
    FilePlus,
    FolderPlus,
    Calendar,
    FileText,
    Code,
    Eye,
    Map,
    Kanban,
    Search,
    Focus,
    SidebarLeft,
    SidebarRight,
    Theme,
    Pencil,
    FolderOpen,
    Folder,
    Trash,
    Close,
    Collapse,
    Reset,
    Back,
    Forward,
    Sync,
    Layout,
    Image,
    Lock,
    LockOpen,
    Key,
    Help,
    Settings,
    Tag,
    Heading,
    TaskOpen,
    TaskDone,
    Plus,
    Pin,
    Sort,
    Copy,
    Export,
    Table,
}

pub struct Cmd {
    pub label: String,
    /// The keymap action whose chord the palette shows, or "".
    pub action: &'static str,
    pub icon: CmdIcon,
    pub destructive: bool,
    /// Invisible search synonyms matched alongside `label` (never rendered in palette rows).
    pub keywords: &'static [&'static str],
    pub run: Run,
}

fn cmd(
    label: impl Into<String>,
    action: &'static str,
    icon: CmdIcon,
    keywords: &'static [&'static str],
    run: Run,
) -> Cmd {
    Cmd { label: label.into(), action, icon, destructive: false, keywords, run }
}

fn cmd_destructive(
    label: impl Into<String>,
    action: &'static str,
    icon: CmdIcon,
    keywords: &'static [&'static str],
    run: Run,
) -> Cmd {
    Cmd { label: label.into(), action, icon, destructive: true, keywords, run }
}

/// The names a command goes by both in the palette and on its button's tooltip, each the
/// action a press performs in the state the app is in, so a user meets one vocabulary (TN).
pub fn show_name(m: Mode) -> &'static str {
    match m {
        Mode::Source => "Show source",
        Mode::Edit => "Show edit",
        Mode::Preview => "Show preview",
        Mode::Map => "Show map",
        Mode::Board => "Switch to Board",
    }
}

/// The action whose key switches to `m`: each mode has its own idempotent chord.
pub fn mode_action(m: Mode) -> &'static str {
    match m {
        Mode::Source => "app.mode-source",
        Mode::Edit => "app.mode-edit",
        Mode::Preview => "app.mode-preview",
        Mode::Map => "app.mode-map",
        Mode::Board => "app.mode-board",
    }
}

pub fn show(m: Mode) -> Run {
    match m {
        Mode::Source => |s, tx| s.show_mode(Mode::Source, tx),
        Mode::Edit => |s, tx| s.show_mode(Mode::Edit, tx),
        Mode::Preview => |s, tx| s.show_mode(Mode::Preview, tx),
        Mode::Map => |s, tx| s.show_mode(Mode::Map, tx),
        Mode::Board => |s, tx| s.show_mode(Mode::Board, tx),
    }
}

pub fn zen_name(s: &App) -> &'static str {
    if s.focus { "Leave zen mode" } else { "Enter zen mode" }
}

pub fn sidebar_name(s: &App) -> &'static str {
    if s.sidebar_open() { "Hide sidebar" } else { "Show sidebar" }
}

pub fn outline_name(s: &App) -> &'static str {
    let open = s.outline_open();
    match s.active_layout() {
        Some(l) => {
            let sp = l.spec();
            if open { sp.outline_hide_tip } else { sp.outline_show_tip }
        }
        None => if open { "Hide outline" } else { "Show outline" },
    }
}

pub const INSERT_IMAGE: &str = "Insert image…";

/// The lock's name for a note that is unlocked now (it locks again) or plain (it gets a
/// password).
pub fn lock_name(unlocked: bool) -> &'static str {
    if unlocked { "Lock note now" } else { "Lock note with a password…" }
}

pub fn commands(s: &App, dark: bool) -> Vec<Cmd> {
    let has = s.has_active_note();
    let has_tab = s.active.is_some();
    let mut v = vec![
        cmd("New note", "app.new-note", CmdIcon::FilePlus, &["create", "add", "blank", "document", "file"], |s, tx| s.new_note(None, tx)),
        cmd("New canvas", "", CmdIcon::Map, &["create", "board", "whiteboard", "table", "spatial"], |s, tx| s.new_canvas(None, tx)),
        cmd("New folder", "", CmdIcon::FolderPlus, &["create", "directory", "mkdir"], |s, tx| s.start_new_folder("", tx)),
        cmd("Open today's journal entry", "", CmdIcon::Calendar, &["daily", "diary", "today", "log"], |s, tx| s.open_today(tx)),
        cmd("Open quick switcher", "app.quick-switcher", CmdIcon::FileText, &["files", "jump", "goto", "find note"], |s, tx| s.quick_open(tx)),
    ];
    if !s.note_mode() && s.has_attachments_folder() {
        v.push(cmd(
            "Open attachments gallery",
            "",
            CmdIcon::Image,
            &["attachments", "gallery", "images", "media", "assets", "files"],
            |s, tx| s.open_attachments(tx),
        ));
    }
    if has {
        for m in [Mode::Source, Mode::Edit, Mode::Preview, Mode::Map, Mode::Board] {
            if m == Mode::Board && !s.active_is_kanban() {
                continue;
            }
            if m != s.mode {
                let (ic, kw): (CmdIcon, &'static [&'static str]) = match m {
                    Mode::Source => (CmdIcon::Code, &["edit", "editor", "markdown", "raw", "write", "writer"]),
                    Mode::Edit => (CmdIcon::Pencil, &["wysiwym", "wysiwyg", "typora", "live", "edit", "rich", "write"]),
                    Mode::Preview => (CmdIcon::Eye, &["read", "reader", "render", "view"]),
                    Mode::Map => (CmdIcon::Map, &["mindmap", "mind map", "markmap", "graph", "tree"]),
                    Mode::Board => (CmdIcon::Kanban, &["kanban", "columns", "cards", "trello"]),
                };
                v.push(cmd(show_name(m), mode_action(m), ic, kw, show(m)));
            }
        }
    }
    v.push(cmd("Search all notes", "app.search-notes", CmdIcon::Search, &["grep", "full text", "global search", "find in files"], |s, tx| s.open_search(tx)));
    if let Some(layout) = s.active_layout()
        && layout.spec().supports_find
        && !(layout.is_file() && s.active_locked())
        && let Some(find_action) = layout.find_action()
    {
        let find_run: Run = match layout {
            crate::layout::Layout::File(Mode::Source | Mode::Edit) => |s, tx| s.writer_find(tx),
            _ => |s, tx| s.open_find(tx),
        };
        v.push(cmd(layout.spec().find_label, find_action, CmdIcon::Search, &["search", "ctrl+f"], find_run));
        if matches!(layout, crate::layout::Layout::File(Mode::Source | Mode::Edit)) {
            v.push(cmd("Find and replace", "writer.replace", CmdIcon::Search, &["substitute", "search and replace"], |s, tx| s.writer_replace(tx)));
        }
    }
    if s.layout_supports_zen() {
        v.push(cmd(zen_name(s), "app.focus-mode", CmdIcon::Focus, &["focus", "distraction free", "fullscreen", "minimal"], |s, tx| s.toggle_focus(tx)));
    }
    v.push(cmd(sidebar_name(s), "app.toggle-sidebar", CmdIcon::SidebarLeft, &["left panel", "navigation", "explorer", "drawer"], |s, tx| s.toggle_left(tx)));
    v.push(cmd(outline_name(s), "app.toggle-outline", CmdIcon::SidebarRight, &["toc", "table of contents", "headings", "right panel", "backlinks"], |s, tx| s.toggle_right(tx)));
    if dark {
        v.push(cmd("Use light theme", "", CmdIcon::Theme, &["light mode", "day mode", "appearance", "colors"], |s, _| s.set_theme("light")));
    } else {
        v.push(cmd("Use dark theme", "", CmdIcon::Theme, &["dark mode", "night mode", "appearance", "colors"], |s, _| s.set_theme("dark")));
    }
    if has {
        if !s.note_mode()
            && let Some(a) = s.active.as_deref()
        {
            let pinned = s.is_pinned(a);
            v.push(cmd(
                if pinned { "Unpin note" } else { "Pin note" },
                "",
                CmdIcon::Pin,
                &["pin", "favorite", "star", "sidebar", "bookmark"],
                |s, _| {
                    if let Some(a) = s.active.clone() {
                        s.toggle_pin(&a);
                    }
                },
            ));
        }
        v.push(cmd("Rename note", "", CmdIcon::Pencil, &["title", "retitle", "mv"], |s, tx| s.start_rename(tx)));
        v.push(cmd("Move to folder…", "", CmdIcon::FolderOpen, &["refile", "organize", "directory"], |s, tx| {
            if let Some(a) = s.active.clone() {
                s.open_move_picker(&a, tx);
            }
        }));
        v.push(cmd_destructive("Delete note", "", CmdIcon::Trash, &["remove", "trash", "rm"], |s, _| s.delete_note()));
    }
    if has_tab {
        v.push(cmd("Close tab", "app.close-tab", CmdIcon::Close, &["dismiss", "exit tab"], |s, tx| {
            if let Some(a) = s.active.clone() {
                s.close_tab(&a);
                s.keys_to_note(tx);
            }
        }));
    }
    if !s.shelf().is_empty() {
        v.push(cmd("Close all tabs", "", CmdIcon::Close, &["clear tabs"], |s, tx| s.close_all_tabs(tx)));
    }
    if !s.note_mode() {
        v.push(cmd("Collapse all folders", "", CmdIcon::Collapse, &["fold", "fold all", "close folders", "tree"], |s, _| s.collapse_all_folders()));
        for (sort, lbl, kw) in [
            (crate::sidebar::NoteSort::Name, "Sort notes: A–Z", &["sort", "alphabetical", "name", "order", "sidebar"][..]),
            (crate::sidebar::NoteSort::Modified, "Sort notes: Modified", &["sort", "recent", "updated", "mtime", "order", "sidebar"][..]),
            (crate::sidebar::NoteSort::Created, "Sort notes: Created", &["sort", "newest", "born", "ctime", "order", "sidebar"][..]),
        ] {
            if s.note_sort != sort {
                let run: Run = match sort {
                    crate::sidebar::NoteSort::Name => |s, _| s.set_note_sort(crate::sidebar::NoteSort::Name),
                    crate::sidebar::NoteSort::Modified => |s, _| s.set_note_sort(crate::sidebar::NoteSort::Modified),
                    crate::sidebar::NoteSort::Created => |s, _| s.set_note_sort(crate::sidebar::NoteSort::Created),
                };
                v.push(cmd(lbl, "", CmdIcon::Sort, kw, run));
            }
        }
    }
    if !s.closed_tabs.is_empty() || !s.note_mode() {
        v.push(cmd("Reopen closed tab", "app.reopen-tab", CmdIcon::Reset, &["undo close", "restore tab"], |s, tx| s.reopen_tab(tx)));
    }
    if !s.nav_back.is_empty() {
        v.push(cmd("Go Back", "app.nav-back", CmdIcon::Back, &["previous", "history"], |s, tx| s.nav_back(tx)));
    }
    if !s.nav_fwd.is_empty() {
        v.push(cmd("Go Forward", "app.nav-forward", CmdIcon::Forward, &["next", "history"], |s, tx| s.nav_forward(tx)));
    }
    if s.sync_ready() {
        v.push(cmd("Sync now", "", CmdIcon::Sync, &["cloud", "upload", "pull", "push", "refresh"], |s, _| s.sync_now()));
    }
    if has && s.mode == Mode::Preview && !s.active_locked() {
        v.push(cmd(
            "Choose preview layout…",
            "reader.layout",
            CmdIcon::Layout,
            &["typeset", "onyx", "book", "serif", "tufte", "sidenotes", "reading layout"],
            |s, tx| s.open_layouts(tx),
        ));
    }
    if has && s.mode == Mode::Map && !s.active_locked() {
        v.push(cmd("Choose map layout…", "map.layout", CmdIcon::Layout, &["direction", "orientation", "mindmap layout"], |s, tx| s.open_layouts(tx)));
        let isolated = s.map_branch_root().is_some();
        let label = if isolated { "Show full map" } else { "Show branch only" };
        v.push(cmd(label, "map.branch-only", CmdIcon::Focus, &["isolate", "focus branch", "hoist", "zoom branch", "show all"], |s, tx| {
            if s.map_branch_root().is_some() {
                s.map_exit_branch_only(tx);
            } else {
                s.map_toggle_branch_only(tx);
            }
        }));
    }
    if has && s.mode == Mode::Board && !s.active_locked() {
        v.push(cmd("Choose board layout…", "board.layout", CmdIcon::Layout, &["radial", "dither", "amoeba", "kanban layout", "columns"], |s, tx| s.open_layouts(tx)));
        v.push(cmd("Add board column", "", CmdIcon::Plus, &["new column", "kanban column", "list"], |s, tx| s.board_start_add_column(tx)));
    }
    if has {
        v.push(cmd(INSERT_IMAGE, "app.insert-image", CmdIcon::Image, &["picture", "photo", "attach", "media"], |s, tx| s.pick_image(tx)));
    }
    if has && !s.active_locked() {
        v.push(cmd(
            "Export as HTML…",
            "",
            CmdIcon::Export,
            &["export", "html", "webpage", "save html", "standalone", "publish"],
            |s, tx| {
                if let Some(a) = s.active.clone() {
                    s.export_note_html(&a, tx);
                }
            },
        ));
        v.push(cmd(
            "Copy as rich text / HTML",
            "",
            CmdIcon::Copy,
            &["copy html", "rich text", "rtf", "formatted", "word", "google docs", "clipboard"],
            |s, tx| s.copy_selection_or_note_rich_html(tx),
        ));
        if s.writing() {
            v.push(cmd(
                "Insert table",
                "",
                CmdIcon::Table,
                &["table", "gfm", "grid", "columns", "rows", "markdown"],
                |s, tx| s.insert_table(tx),
            ));
            v.push(cmd(
                "Paste as plain text",
                "",
                CmdIcon::Copy,
                &["paste plain", "unformatted", "strip formatting", "raw paste"],
                |s, tx| s.paste_plain(tx),
            ));
        }
    }
    if let Some(a) = has.then(|| s.active.as_deref()).flatten() {
        if s.note_unlocked(a) {
            v.push(cmd(lock_name(true), "note.lock", CmdIcon::Lock, &["encrypt", "relock", "seal", "protect"], |s, tx| {
                s.relock();
                tx.focus(crate::focus::UNLOCK_PASS, false);
            }));
            v.push(cmd("Change password…", "", CmdIcon::Key, &["passphrase", "rekey", "security"], |s, tx| s.ask_change_password(tx)));
            v.push(cmd("Remove password", "", CmdIcon::LockOpen, &["decrypt", "unlock permanently", "unprotect"], |s, tx| s.ask_remove_password(tx)));
        } else if !s.note_locked(a) {
            v.push(cmd(lock_name(false), "note.lock", CmdIcon::Lock, &["encrypt", "protect", "password", "private", "seal"], |s, tx| s.ask_lock(tx)));
        }
    }
    if !s.unlocked.is_empty() || s.parked_has_unlocked() {
        v.push(cmd("Lock all notes", "note.lock-all", CmdIcon::Lock, &["encrypt all", "relock all", "panic"], |s, tx| {
            s.lock_all_notes(tx);
            s.toast("Locked all notes", tx);
        }));
    }
    let help_action = match s.mode {
        Mode::Preview => "reader.help",
        Mode::Map => "map.help",
        Mode::Board => "board.help",
        Mode::Source | Mode::Edit => "app.help",
    };
    v.push(cmd("Keyboard shortcuts", help_action, CmdIcon::Help, &["hotkeys", "keybindings", "cheatsheet", "help"], |s, tx| s.toggle_help(tx)));
    v.push(cmd("Open trash…", "", CmdIcon::Trash, &["bin", "deleted", "recover", "restore"], |s, tx| s.open_trash(tx)));
    v.push(cmd("Open settings", "app.settings", CmdIcon::Settings, &["preferences", "config", "configuration", "options", "prefs"], |s, tx| s.open_settings(tx)));
    if !cfg!(target_os = "macos") {
        v.push(cmd("Quit", "app.quit", CmdIcon::Close, &["exit", "close app"], |s, tx| s.quit(tx)));
    }
    v.push(cmd("Switch folder…", "", CmdIcon::FolderOpen, &["vault", "workspace", "open folder", "welcome"], |s, tx| s.go_welcome(tx)));
    v.push(cmd("Restore sample notes", "", CmdIcon::Reset, &["reset", "demo", "field notes", "example"], |s, tx| s.reset_sample(tx)));
    if s.note_mode() {
        // Note mode has no folder of notes to add to, search, rename or delete in.
        const FOLDER_ONLY: [&str; 10] = ["New note", "New canvas", "New folder", "Open today's journal entry", "Search all notes", "Rename note", "Move to folder…", "Delete note", "Open trash…", "Collapse all folders"];
        v.retain(|c| !FOLDER_ONLY.contains(&c.label.as_str()));
        for c in &mut v {
            match c.label.as_str() {
                "Open quick switcher" => c.label = "Open a note…".into(),
                "Close tab" => c.label = "Close note".into(),
                _ => {}
            }
        }
    }
    v
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PalSection {
    Commands,
    Notes,
    Headings,
    Tasks,
    Tags,
    Folders,
}

impl PalSection {
    pub const fn title(self) -> &'static str {
        match self {
            PalSection::Commands => "Commands",
            PalSection::Notes => "Notes",
            PalSection::Headings => "Headings",
            PalSection::Tasks => "Tasks",
            PalSection::Tags => "Tags",
            PalSection::Folders => "Folders",
        }
    }

    /// Section caption shown in the palette; labels `Notes` as `"Recent Notes"` on an empty
    /// unified `All` query (`P-PAL-02`).
    pub const fn title_for(self, empty_all: bool) -> &'static str {
        if empty_all && matches!(self, PalSection::Notes) {
            "Recent Notes"
        } else {
            self.title()
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            PalSection::Commands => "pal-sec-commands",
            PalSection::Notes => "pal-sec-notes",
            PalSection::Headings => "pal-sec-headings",
            PalSection::Tasks => "pal-sec-tasks",
            PalSection::Tags => "pal-sec-tags",
            PalSection::Folders => "pal-sec-folders",
        }
    }

    /// Maximum rows shown per group in unified `All` mode on an empty query (`emptyLimit`, `P-PAL-02`).
    pub const fn empty_limit(self) -> usize {
        match self {
            PalSection::Notes => 5,
            PalSection::Commands => 5,
            PalSection::Headings => 4,
            PalSection::Tasks => 4,
            PalSection::Tags => 4,
            PalSection::Folders => 50,
        }
    }

    /// Maximum rows shown per group in unified `All` mode while filtering.
    pub const fn query_limit(self) -> usize {
        match self {
            PalSection::Notes | PalSection::Commands | PalSection::Headings | PalSection::Tasks | PalSection::Tags => 5,
            PalSection::Folders => 50,
        }
    }
}

#[derive(Clone)]
pub enum Action {
    Open(String),
    OpenAt { path: String, line: usize },
    FilterTag(String),
    Create(String),
    Cmd(Run),
    Move { note: String, folder: String },
    CanvasInsertNote(String),
    CanvasInsertAttachment(String),
    CanvasInsertCanvas(String),
    CanvasInsertPileFolder(String),
    CanvasInsertPileTag(String),
    CanvasInsertPileSearch(String),
    CanvasInsertScene,
    CanvasInsertLink(String),
}

pub struct Item {
    /// Section this item belongs to (used for uppercase section captions with tabular counts).
    pub section: PalSection,
    /// Optional dimmed directory prefix rendered before `segs` (e.g. `"docs/behavior/"`).
    pub prefix: String,
    /// Label pieces; true marks matched characters.
    pub segs: Vec<(String, bool)>,
    /// Optional dimmed directory prefix rendered before trailing `sub` on heading/task rows.
    pub sub_prefix: String,
    pub sub: String,
    pub icon: CmdIcon,
    pub destructive: bool,
    pub done: bool,
    pub action: Action,
    pub locked: bool,
    pub unlocked: bool,
    pub conflict: bool,
}

pub struct PalData {
    pub mode: PalMode,
    pub items: Vec<Item>,
    pub idx: usize,
    /// Full number of matched items before per-section/list capping.
    pub total: usize,
    /// Full match count for each section present in `items`.
    pub section_counts: Vec<(PalSection, usize)>,
}

impl PalData {
    pub fn section_count(&self, sec: PalSection) -> usize {
        self.section_counts.iter().find(|(s, _)| *s == sec).map_or(0, |(_, n)| *n)
    }
}

/// Splits `s` into runs of matched and unmatched characters.
pub fn segs(s: &str, idx: &[usize]) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for (i, c) in s.chars().enumerate() {
        let hit = idx.contains(&i);
        match out.last_mut() {
            Some((t, h)) if *h == hit => t.push(c),
            _ => out.push((c.to_string(), hit)),
        }
    }
    out
}

fn dir_prefix(path: &str) -> String {
    let d = md::dir(path);
    if d.is_empty() { String::new() } else { format!("{d}/") }
}

fn highlight_sub(text: &str, needle: &str) -> Vec<(String, bool)> {
    if needle.is_empty() {
        return vec![(text.to_string(), false)];
    }
    let low = text.to_lowercase();
    let Some(pos) = low.find(needle) else {
        return vec![(text.to_string(), false)];
    };
    let start = low[..pos].chars().count();
    let len = needle.chars().count();
    let idx: Vec<usize> = (start..start + len).collect();
    segs(text, &idx)
}

/// Scores a primary title/label match on a shared cross-group scale so Notes, Commands,
/// Headings, and Tasks compete fairly during dynamic group promotion (`P-PAL-02`).
fn primary_score(q: &str, text: &str) -> Option<(f32, Vec<usize>)> {
    let (sc, idx) = md::fuzzy(q, text)?;
    let exact_bonus = if text.eq_ignore_ascii_case(q) { 100.0 } else { 0.0 };
    Some((sc + 500.0 + exact_bonus, idx))
}

/// Scores a hidden command synonym (`Cmd::keywords`). Exact synonym hits float `Commands` above
/// non-exact matches in other groups without outranking an exact primary title match; shorter or
/// fuzzy synonym hits still find the command without hijacking unrelated short queries.
fn keyword_score(q: &str, kw: &str) -> Option<f32> {
    let (sc, _) = md::fuzzy(q, kw)?;
    if kw.eq_ignore_ascii_case(q) {
        return Some(sc + 580.0);
    }
    if q.chars().count() >= 3 && kw.to_lowercase().starts_with(&q.to_lowercase()) {
        Some(sc + 450.0)
    } else {
        Some(sc + 350.0)
    }
}

fn match_command(q: &str, cmd: &Cmd) -> Option<(f32, Vec<usize>)> {
    let label_hit = primary_score(q, &cmd.label);
    let best_kw = cmd.keywords.iter().filter_map(|kw| keyword_score(q, kw)).fold(None, |acc: Option<f32>, sc| {
        Some(acc.map_or(sc, |prev| prev.max(sc)))
    });
    match (label_hit, best_kw) {
        (Some((l_sc, idx)), Some(k_sc)) => Some((l_sc.max(k_sc), idx)),
        (Some(hit), None) => Some(hit),
        (None, Some(k_sc)) => Some((k_sc, Vec::new())),
        (None, None) => None,
    }
}

fn build_note_items(s: &App, q: &str, limit: usize, allow_create: bool) -> (Vec<Item>, usize, f32) {
    let files = s.files();
    let mut best = 0.0f32;
    let list: Vec<(String, Vec<usize>)> = if q.is_empty() {
        let rec: Vec<&String> = s.recent.iter().filter(|x| files.contains_key(*x)).collect();
        let mut rest: Vec<&String> = files.keys().filter(|x| !rec.contains(x)).collect();
        rest.sort();
        rec.into_iter().chain(rest).map(|x| (x.clone(), vec![])).collect()
    } else {
        let mut scored: Vec<(f32, String, Vec<usize>)> = files
            .keys()
            .filter_map(|x| {
                if let Some((sc, idx)) = primary_score(q, md::base(x)) {
                    return Some((sc, x.clone(), idx));
                }
                md::fuzzy(q, md::strip_md(x)).map(|(sc, _)| (sc, x.clone(), vec![]))
            })
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.1.cmp(&b.1)));
        if let Some(first) = scored.first() {
            best = first.0;
        }
        scored.into_iter().map(|(_, x, i)| (x, i)).collect()
    };
    let total = list.len();
    let mut items = Vec::new();
    for (x, idx) in list.into_iter().take(limit) {
        let locked = s.note_locked(&x);
        let unlocked = s.note_unlocked(&x);
        let conflict = md::conflict_origin(&x).is_some();
        items.push(Item {
            section: PalSection::Notes,
            prefix: dir_prefix(&x),
            segs: segs(md::base(&x), &idx),
            sub_prefix: String::new(),
            sub: String::new(),
            icon: CmdIcon::FileText,
            destructive: false,
            done: false,
            action: Action::Open(x),
            locked,
            unlocked,
            conflict,
        });
    }
    if allow_create && !s.note_mode() && !q.is_empty() && !files.keys().any(|x| md::base(x).eq_ignore_ascii_case(q)) {
        items.push(Item {
            section: PalSection::Notes,
            prefix: String::new(),
            segs: vec![(format!("Create note “{q}”"), false)],
            sub_prefix: String::new(),
            sub: "new".into(),
            icon: CmdIcon::FilePlus,
            destructive: false,
            done: false,
            action: Action::Create(q.to_string()),
            locked: false,
            unlocked: false,
            conflict: false,
        });
    }
    (items, total, best)
}

fn build_command_items(s: &App, dark: bool, q: &str, limit: usize) -> (Vec<Item>, usize, f32) {
    let cmds = commands(s, dark);
    let mut best = 0.0f32;
    let mut list: Vec<(f32, Cmd, Vec<usize>)> = if q.is_empty() {
        cmds.into_iter().map(|c| (0.0, c, vec![])).collect()
    } else {
        cmds.into_iter()
            .filter_map(|c| match_command(q, &c).map(|(sc, idx)| (sc, c, idx)))
            .collect()
    };
    if !q.is_empty() {
        list.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        if let Some(first) = list.first() {
            best = first.0;
        }
    }
    let total = list.len();
    let items = list
        .into_iter()
        .take(limit)
        .map(|(_, c, idx)| Item {
            section: PalSection::Commands,
            prefix: String::new(),
            segs: segs(&c.label, &idx),
            sub_prefix: String::new(),
            sub: s.keymap.label(c.action),
            icon: c.icon,
            destructive: c.destructive,
            done: false,
            action: Action::Cmd(c.run),
            locked: false,
            unlocked: false,
            conflict: false,
        })
        .collect();
    (items, total, best)
}

fn build_heading_items(s: &App, q: &str, limit: usize) -> (Vec<Item>, usize, f32) {
    let Some(v) = s.vault.as_ref() else { return (Vec::new(), 0, 0.0) };
    let (hits, total) = s.search.borrow_mut().palette_headings(v, &s.unlocked, q, s.active.as_deref(), limit);
    let best = if q.is_empty() {
        0.0
    } else {
        hits.first().map_or(0.0, |h| {
            primary_score(q, &h.text)
                .map(|(sc, _)| sc)
                .or_else(|| md::fuzzy(q, &format!("{} {}", md::base(&h.path), h.text)).map(|(sc, _)| sc))
                .unwrap_or(h.score)
        })
    };
    let items = hits
        .into_iter()
        .map(|h| {
            let locked = s.note_locked(&h.path);
            let unlocked = s.note_unlocked(&h.path);
            let conflict = md::conflict_origin(&h.path).is_some();
            let sub_prefix = dir_prefix(&h.path);
            let sub = md::base(&h.path).to_string();
            Item {
                section: PalSection::Headings,
                prefix: String::new(),
                segs: segs(&h.text, &h.segs),
                sub_prefix,
                sub,
                icon: CmdIcon::Heading,
                destructive: false,
                done: false,
                action: Action::OpenAt { path: h.path, line: h.line },
                locked,
                unlocked,
                conflict,
            }
        })
        .collect();
    (items, total, best)
}

fn build_task_items(s: &App, q: &str, limit: usize) -> (Vec<Item>, usize, f32) {
    let Some(v) = s.vault.as_ref() else { return (Vec::new(), 0, 0.0) };
    let (hits, total) = s.search.borrow_mut().palette_tasks(v, &s.unlocked, q, s.active.as_deref(), limit);
    let best = if q.is_empty() {
        0.0
    } else {
        hits.first().map_or(0.0, |h| {
            primary_score(q, &h.text)
                .map(|(sc, _)| sc)
                .or_else(|| md::fuzzy(q, &format!("{} {}", md::base(&h.path), h.text)).map(|(sc, _)| sc))
                .unwrap_or(h.score)
        })
    };
    let items = hits
        .into_iter()
        .map(|h| {
            let locked = s.note_locked(&h.path);
            let unlocked = s.note_unlocked(&h.path);
            let conflict = md::conflict_origin(&h.path).is_some();
            let sub_prefix = dir_prefix(&h.path);
            let sub = md::base(&h.path).to_string();
            Item {
                section: PalSection::Tasks,
                prefix: String::new(),
                segs: segs(&h.text, &h.segs),
                sub_prefix,
                sub,
                icon: if h.done { CmdIcon::TaskDone } else { CmdIcon::TaskOpen },
                destructive: false,
                done: h.done,
                action: Action::OpenAt { path: h.path, line: h.line },
                locked,
                unlocked,
                conflict,
            }
        })
        .collect();
    (items, total, best)
}

fn build_tag_items(s: &App, q: &str, tag_limit: usize, note_limit: usize) -> (Vec<Item>, Vec<Item>, usize, usize, f32) {
    let Some(v) = s.vault.as_ref() else { return (Vec::new(), Vec::new(), 0, 0, 0.0) };
    let ql = q.to_lowercase();
    let tag_only = ql.strip_prefix('#').map(|t| t.trim().to_string());
    let res = s.search.borrow_mut().palette_search(v, q);
    let term = tag_only.as_deref().unwrap_or(&ql);

    let mut best = 0.0f32;
    if !term.is_empty()
        && let Some((first_tag, _)) = res.tags.first()
    {
        best = if first_tag == term {
            1480.0
        } else if first_tag.starts_with(term) {
            1420.0
        } else {
            1350.0
        };
    }

    let tag_total = res.tags.len();
    let tag_items: Vec<Item> = res
        .tags
        .iter()
        .take(tag_limit)
        .map(|(tag, cnt)| {
            let lbl = format!("#{tag}");
            let sub = format!("{cnt} {}", if *cnt == 1 { "note" } else { "notes" });
            Item {
                section: PalSection::Tags,
                prefix: String::new(),
                segs: highlight_sub(&lbl, term),
                sub_prefix: String::new(),
                sub,
                icon: CmdIcon::Tag,
                destructive: false,
                done: false,
                action: Action::FilterTag(tag.clone()),
                locked: false,
                unlocked: false,
                conflict: false,
            }
        })
        .collect();

    let note_total = res.tagged_notes.len();
    let note_items: Vec<Item> = res
        .tagged_notes
        .iter()
        .take(note_limit)
        .map(|(path, _)| Item {
            section: PalSection::Notes,
            prefix: dir_prefix(path),
            segs: vec![(md::base(path).to_string(), false)],
            sub_prefix: String::new(),
            sub: String::new(),
            icon: CmdIcon::FileText,
            destructive: false,
            done: false,
            action: Action::Open(path.clone()),
            locked: s.note_locked(path),
            unlocked: s.note_unlocked(path),
            conflict: md::conflict_origin(path).is_some(),
        })
        .collect();

    (tag_items, note_items, tag_total, note_total, best)
}

pub fn pal_data(s: &App, dark: bool) -> Option<PalData> {
    let p = s.pal()?;
    Some(pal_data_for(s, dark, p.mode, &p.q.text, p.idx, p.move_path.as_deref()))
}

/// Builds palette items for a given mode, query, and index (shared with idle pre-warming).
pub fn pal_data_for(s: &App, dark: bool, mode: PalMode, raw_q: &str, raw_idx: usize, move_path: Option<&str>) -> PalData {
    let q = raw_q.trim();
    let mut items = Vec::new();
    let mut section_counts: Vec<(PalSection, usize)> = Vec::new();
    let total;

    match mode {
        PalMode::CanvasInsert => {
            let (mut note_items, note_total, _) = build_note_items(s, q, 60, false);
            for it in &mut note_items {
                if let Action::Open(path) = &it.action {
                    it.action = Action::CanvasInsertNote(path.clone());
                }
            }
            let mut att_items = Vec::new();
            if let Some(v) = &s.vault {
                for rel in crate::images::list(&v.path) {
                    let name = std::path::Path::new(&rel)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&rel)
                        .to_string();
                    let matched = if q.is_empty() {
                        Some((0.0f32, Vec::new()))
                    } else {
                        md::fuzzy(q, &name)
                    };
                    if let Some((_, idxs)) = matched {
                        att_items.push(Item {
                            section: PalSection::Notes,
                            prefix: String::new(),
                            segs: segs(&name, &idxs),
                            sub_prefix: String::new(),
                            sub: "Attachment".into(),
                            icon: if md::is_image(&rel) { CmdIcon::Image } else { CmdIcon::FileText },
                            destructive: false,
                            done: false,
                            action: Action::CanvasInsertAttachment(rel),
                            locked: false,
                            unlocked: false,
                            conflict: false,
                        });
                    }
                }
            }
            let mut extra_items = Vec::new();
            for cpath in s.canvases().keys() {
                if s.active_canvas() == Some(cpath.as_str()) {
                    continue;
                }
                let cname = crate::canvas::canvas_name(cpath).to_string();
                let matched = if q.is_empty() {
                    Some((0.0f32, Vec::new()))
                } else {
                    md::fuzzy(q, &cname)
                };
                if let Some((_, idxs)) = matched {
                    extra_items.push(Item {
                        section: PalSection::Folders,
                        prefix: "Canvases / ".into(),
                        segs: segs(&cname, &idxs),
                        sub_prefix: String::new(),
                        sub: "Canvas".into(),
                        icon: CmdIcon::Folder,
                        destructive: false,
                        done: false,
                        action: Action::CanvasInsertCanvas(cpath.clone()),
                        locked: false,
                        unlocked: false,
                        conflict: false,
                    });
                }
            }
            if let Some(v) = &s.vault {
                let mut fset: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
                for f in &v.folders {
                    if !f.is_empty() && f != crate::canvas::CANVASES_DIR {
                        fset.insert(f.clone());
                    }
                }
                for p in v.files().keys() {
                    let d = md::dir(p);
                    if !d.is_empty() {
                        fset.insert(d.to_string());
                    }
                }
                for folder in fset {
                    let matched = if q.is_empty() {
                        Some((0.0f32, Vec::new()))
                    } else {
                        md::fuzzy(q, &folder)
                    };
                    if let Some((_, idxs)) = matched {
                        extra_items.push(Item {
                            section: PalSection::Folders,
                            prefix: String::new(),
                            segs: segs(&folder, &idxs),
                            sub_prefix: String::new(),
                            sub: "Folder pile".into(),
                            icon: CmdIcon::Folder,
                            destructive: false,
                            done: false,
                            action: Action::CanvasInsertPileFolder(folder),
                            locked: false,
                            unlocked: false,
                            conflict: false,
                        });
                    }
                }
            }
            if q.is_empty() || md::fuzzy(q, "New scene").is_some() {
                let idxs = if q.is_empty() { Vec::new() } else { md::fuzzy(q, "New scene").map(|(_, v)| v).unwrap_or_default() };
                extra_items.push(Item {
                    section: PalSection::Folders,
                    prefix: String::new(),
                    segs: segs("New scene", &idxs),
                    sub_prefix: String::new(),
                    sub: "Storyboard".into(),
                    icon: CmdIcon::Image,
                    destructive: false,
                    done: false,
                    action: Action::CanvasInsertScene,
                    locked: false,
                    unlocked: false,
                    conflict: false,
                });
            }
            if q.is_empty() || md::fuzzy(q, "New web link").is_some() {
                let idxs = if q.is_empty() { Vec::new() } else { md::fuzzy(q, "New web link").map(|(_, v)| v).unwrap_or_default() };
                extra_items.push(Item {
                    section: PalSection::Folders,
                    prefix: String::new(),
                    segs: segs("New web link", &idxs),
                    sub_prefix: String::new(),
                    sub: "Web link".into(),
                    icon: CmdIcon::FileText,
                    destructive: false,
                    done: false,
                    action: Action::CanvasInsertLink("https://".to_string()),
                    locked: false,
                    unlocked: false,
                    conflict: false,
                });
            }
            if let Some(tag_q) = q.strip_prefix('#').map(str::trim).filter(|t| !t.is_empty()) {
                extra_items.push(Item {
                    section: PalSection::Tags,
                    prefix: String::new(),
                    segs: vec![(format!("#{tag_q}"), true)],
                    sub_prefix: String::new(),
                    sub: "Tag pile".into(),
                    icon: CmdIcon::Tag,
                    destructive: false,
                    done: false,
                    action: Action::CanvasInsertPileTag(tag_q.to_string()),
                    locked: false,
                    unlocked: false,
                    conflict: false,
                });
            } else if q.starts_with("http://") || q.starts_with("https://") {
                extra_items.push(Item {
                    section: PalSection::Folders,
                    prefix: String::new(),
                    segs: vec![(q.to_string(), true)],
                    sub_prefix: String::new(),
                    sub: "Web link".into(),
                    icon: CmdIcon::FileText,
                    destructive: false,
                    done: false,
                    action: Action::CanvasInsertLink(q.to_string()),
                    locked: false,
                    unlocked: false,
                    conflict: false,
                });
            } else if !q.is_empty() {
                extra_items.push(Item {
                    section: PalSection::Folders,
                    prefix: String::new(),
                    segs: vec![(format!("Pile matching \"{q}\""), false)],
                    sub_prefix: String::new(),
                    sub: "Search pile".into(),
                    icon: CmdIcon::Folder,
                    destructive: false,
                    done: false,
                    action: Action::CanvasInsertPileSearch(q.to_string()),
                    locked: false,
                    unlocked: false,
                    conflict: false,
                });
            }
            let primary_count = note_total + att_items.len();
            total = primary_count + extra_items.len();
            if primary_count > 0 {
                section_counts.push((PalSection::Notes, primary_count));
            }
            if !extra_items.is_empty() {
                section_counts.push((PalSection::Folders, extra_items.len()));
            }
            items = note_items;
            items.extend(att_items);
            items.extend(extra_items);
        }
        PalMode::MoveFolder => {
            let note = move_path.unwrap_or_default();
            let cur_dir = md::dir(note);
            let mut folders: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            folders.insert(String::new());
            if let Some(v) = &s.vault {
                for f in &v.folders {
                    if !f.is_empty() {
                        folders.insert(f.clone());
                    }
                }
                for p in v.files().keys() {
                    let mut d = md::dir(p).to_string();
                    while !d.is_empty() {
                        folders.insert(d.clone());
                        d = md::dir(&d).to_string();
                    }
                }
            }
            let mut candidates: Vec<(String, String)> = folders
                .into_iter()
                .filter(|f| f.as_str() != cur_dir)
                .map(|f| {
                    let lbl = if f.is_empty() { "Vault root".to_string() } else { f.clone() };
                    (f, lbl)
                })
                .collect();
            candidates.sort_by(|a, b| a.0.is_empty().cmp(&b.0.is_empty()).reverse().then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
            let mut list: Vec<(f32, String, String, Vec<usize>)> = if q.is_empty() {
                candidates.into_iter().map(|(f, l)| (0.0, f, l, vec![])).collect()
            } else {
                candidates
                    .into_iter()
                    .filter_map(|(f, l)| md::fuzzy(q, &l).map(|(sc, idx)| (sc, f, l, idx)))
                    .collect()
            };
            if !q.is_empty() {
                list.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            }
            total = list.len();
            if total > 0 {
                section_counts.push((PalSection::Folders, total));
            }
            for (_, folder, lbl, idx) in list {
                let sub = if folder.is_empty() { "/".to_string() } else { String::new() };
                let icon = if folder.is_empty() { CmdIcon::FolderOpen } else { CmdIcon::Folder };
                items.push(Item {
                    section: PalSection::Folders,
                    prefix: String::new(),
                    segs: segs(&lbl, &idx),
                    sub_prefix: String::new(),
                    sub,
                    icon,
                    destructive: false,
                    done: false,
                    action: Action::Move { note: note.to_string(), folder },
                    locked: false,
                    unlocked: false,
                    conflict: false,
                });
            }
        }
        PalMode::Files => {
            let (note_items, note_total, _) = build_note_items(s, q, 50, true);
            total = note_total;
            if !note_items.is_empty() {
                section_counts.push((PalSection::Notes, note_total));
            }
            items = note_items;
        }
        PalMode::Commands => {
            let (cmd_items, cmd_total, _) = build_command_items(s, dark, q, usize::MAX);
            total = cmd_total;
            if cmd_total > 0 {
                section_counts.push((PalSection::Commands, cmd_total));
            }
            items = cmd_items;
        }
        PalMode::Headings => {
            let (h_items, h_total, _) = build_heading_items(s, q, 60);
            total = h_total;
            if h_total > 0 {
                section_counts.push((PalSection::Headings, h_total));
            }
            items = h_items;
        }
        PalMode::Tasks => {
            let (t_items, t_total, _) = build_task_items(s, q, 60);
            total = t_total;
            if t_total > 0 {
                section_counts.push((PalSection::Tasks, t_total));
            }
            items = t_items;
        }
        PalMode::Tags => {
            let (tag_items, note_items, tag_total, note_total, _) = build_tag_items(s, q, 40, 40);
            let exact_drill = q.strip_prefix('#').map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty());
            if exact_drill.is_some() && !note_items.is_empty() {
                section_counts.push((PalSection::Notes, note_total));
                items.extend(note_items);
                // Keep partial/related tags accessible below when more than just the exact tag matched.
                let extra_tags: Vec<Item> = tag_items
                    .into_iter()
                    .filter(|it| !matches!(&it.action, Action::FilterTag(tg) if exact_drill.as_deref() == Some(tg.as_str())))
                    .collect();
                if !extra_tags.is_empty() {
                    section_counts.push((PalSection::Tags, extra_tags.len()));
                    items.extend(extra_tags);
                }
                total = note_total;
            } else {
                if tag_total > 0 {
                    section_counts.push((PalSection::Tags, tag_total));
                    items.extend(tag_items);
                }
                if note_total > 0 {
                    section_counts.push((PalSection::Notes, note_total));
                    items.extend(note_items);
                }
                total = tag_total + note_total;
            }
        }
        PalMode::All => {
            if q.starts_with('#') {
                let (tag_items, note_items, tag_total, note_total, _) = build_tag_items(s, q, 10, 10);
                let (task_items, task_total, _) = build_task_items(s, q, 6);
                if tag_total > 0 {
                    section_counts.push((PalSection::Tags, tag_total));
                    items.extend(tag_items);
                }
                if note_total > 0 {
                    section_counts.push((PalSection::Notes, note_total));
                    items.extend(note_items);
                }
                if task_total > 0 {
                    section_counts.push((PalSection::Tasks, task_total));
                    items.extend(task_items);
                }
                total = tag_total + note_total + task_total;
            } else if q.is_empty() {
                let (note_items, note_total, _) = build_note_items(s, "", PalSection::Notes.empty_limit(), false);
                let (cmd_items, cmd_total, _) = build_command_items(s, dark, "", PalSection::Commands.empty_limit());
                let (h_items, h_total, _) = build_heading_items(s, "", PalSection::Headings.empty_limit());
                let (t_items, t_total, _) = build_task_items(s, "", PalSection::Tasks.empty_limit());
                let (tag_items, _, tag_total, _, _) = build_tag_items(s, "", PalSection::Tags.empty_limit(), 0);
                for (sec, group, cnt) in [
                    (PalSection::Notes, note_items, note_total),
                    (PalSection::Commands, cmd_items, cmd_total),
                    (PalSection::Headings, h_items, h_total),
                    (PalSection::Tasks, t_items, t_total),
                    (PalSection::Tags, tag_items, tag_total),
                ] {
                    if !group.is_empty() {
                        section_counts.push((sec, cnt));
                        items.extend(group);
                    }
                }
                total = note_total + cmd_total + h_total + t_total + tag_total;
            } else {
                let (note_items, note_total, note_best) = build_note_items(s, q, PalSection::Notes.query_limit(), false);
                let (cmd_items, cmd_total, cmd_best) = build_command_items(s, dark, q, PalSection::Commands.query_limit());
                let (h_items, h_total, h_best) = build_heading_items(s, q, PalSection::Headings.query_limit());
                let (t_items, t_total, t_best) = build_task_items(s, q, PalSection::Tasks.query_limit());
                let (tag_items, _, tag_total, _, tag_best) = build_tag_items(s, q, PalSection::Tags.query_limit(), 0);
                let mut groups = vec![
                    (note_best, 0usize, PalSection::Notes, note_items, note_total),
                    (cmd_best, 1usize, PalSection::Commands, cmd_items, cmd_total),
                    (h_best, 2usize, PalSection::Headings, h_items, h_total),
                    (t_best, 3usize, PalSection::Tasks, t_items, t_total),
                    (tag_best, 4usize, PalSection::Tags, tag_items, tag_total),
                ];
                groups.retain(|g| !g.3.is_empty());
                groups.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.1.cmp(&b.1)));
                let mut sum = 0usize;
                for (_, _, sec, group, cnt) in groups {
                    section_counts.push((sec, cnt));
                    items.extend(group);
                    sum += cnt;
                }
                if items.is_empty() && !s.note_mode() {
                    items.push(Item {
                        section: PalSection::Notes,
                        prefix: String::new(),
                        segs: vec![(format!("Create note “{q}”"), false)],
                        sub_prefix: String::new(),
                        sub: "new".into(),
                        icon: CmdIcon::FilePlus,
                        destructive: false,
                        done: false,
                        action: Action::Create(q.to_string()),
                        locked: false,
                        unlocked: false,
                        conflict: false,
                    });
                    // The offer to create a note is no match: its section counts none.
                    section_counts.push((PalSection::Notes, 0));
                }
                total = sum;
            }
        }
    }

    let idx = raw_idx.min(items.len().saturating_sub(1));
    PalData { mode, items, idx, total, section_counts }
}

/// Runs a row: the palette closes first (except when drilling into a `#tag` inside the palette),
/// so a command that opens a layer opens it in the palette's place.
pub fn run(s: &mut App, action: Action, tx: &mut Tx) {
    if let Action::FilterTag(tag) = action {
        let already_filtered = s.pal().is_some_and(|p| p.mode == PalMode::Tags && p.q.text.trim().eq_ignore_ascii_case(&format!("#{tag}")));
        if already_filtered {
            s.close_layer(tx);
            s.search_tag(&tag, tx);
            return;
        }
        let source = crate::motion::InputSource::from_tx(tx);
        if let Some(p) = s.pal_mut() {
            if p.mode != PalMode::Tags {
                p.slide_dir = 1;
                p.slide_source = source;
                p.mode = PalMode::Tags;
                p.mode_gen = p.mode_gen.wrapping_add(1);
            }
            p.q = rune::TextEdit::new(format!("#{tag}"));
            let n = p.q.text.len();
            p.q.set_selection(n, n);
            p.idx = 0;
        }
        tx.focus("pal-input", false);
        return;
    }
    s.close_layer(tx);
    match action {
        Action::Open(p) => s.open_file(&p, None, tx),
        Action::OpenAt { path, line } => {
            s.open_file(&path, None, tx);
            s.jump(line, tx);
        }
        Action::FilterTag(_) => unreachable!(),
        Action::Create(q) => s.new_note(Some(&q), tx),
        Action::Cmd(f) => f(s, tx),
        Action::Move { note, folder } => s.move_note(&note, &folder, tx),
        Action::CanvasInsertNote(path) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_note_at(&path, at, true, tx);
        }
        Action::CanvasInsertAttachment(path) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_attachment_at(&path, at, tx);
        }
        Action::CanvasInsertCanvas(path) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_canvas_at(&path, at, tx);
        }
        Action::CanvasInsertPileFolder(folder) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_pile_at("folder", &folder, at, tx);
        }
        Action::CanvasInsertPileTag(tag) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_pile_at("tag", &tag, at, tx);
        }
        Action::CanvasInsertPileSearch(q) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_pile_at("query", &q, at, tx);
        }
        Action::CanvasInsertScene => {
            let base = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            let center = s.canvas_free_spot(base, 232.0, 188.0);
            s.canvas_new_scene(center, "", None, tx);
        }
        Action::CanvasInsertLink(url) => {
            let base = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            let center = s.canvas_free_spot(base, 248.0, 116.0);
            let title = url
                .split("://")
                .nth(1)
                .unwrap_or(&url)
                .split('/')
                .next()
                .filter(|h| !h.is_empty())
                .unwrap_or("Link");
            if let Some(id) = s.canvas_new_link(center, &url, title, tx)
                && url == "https://"
            {
                s.canvas_start_text_edit(&id, tx);
            }
        }
    }
}

/// Runs a row via `Ctrl+Enter` (`New tab`): closes the palette and opens notes/headings/tasks in a
/// tab (keeping existing open tabs intact) or opens sidebar tag search for tags.
pub fn run_new_tab(s: &mut App, action: Action, tx: &mut Tx) {
    s.close_layer(tx);
    match action {
        Action::Open(p) => s.open_file(&p, None, tx),
        Action::OpenAt { path, line } => {
            s.open_file(&path, None, tx);
            s.jump(line, tx);
        }
        Action::FilterTag(tag) => s.search_tag(&tag, tx),
        Action::Create(q) => s.new_note(Some(&q), tx),
        Action::Cmd(f) => f(s, tx),
        Action::Move { note, folder } => s.move_note(&note, &folder, tx),
        Action::CanvasInsertNote(path) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_note_at(&path, at, true, tx);
        }
        Action::CanvasInsertAttachment(path) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_attachment_at(&path, at, tx);
        }
        Action::CanvasInsertCanvas(path) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_canvas_at(&path, at, tx);
        }
        Action::CanvasInsertPileFolder(folder) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_pile_at("folder", &folder, at, tx);
        }
        Action::CanvasInsertPileTag(tag) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_pile_at("tag", &tag, at, tx);
        }
        Action::CanvasInsertPileSearch(q) => {
            let at = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            s.canvas_place_pile_at("query", &q, at, tx);
        }
        Action::CanvasInsertScene => {
            let base = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            let center = s.canvas_free_spot(base, 232.0, 188.0);
            s.canvas_new_scene(center, "", None, tx);
        }
        Action::CanvasInsertLink(url) => {
            let base = s.canvas.pending_insert_world.take().unwrap_or_else(|| s.canvas_view_center_world());
            let center = s.canvas_free_spot(base, 248.0, 116.0);
            let title = url
                .split("://")
                .nth(1)
                .unwrap_or(&url)
                .split('/')
                .next()
                .filter(|h| !h.is_empty())
                .unwrap_or("Link");
            if let Some(id) = s.canvas_new_link(center, &url, title, tx)
                && url == "https://"
            {
                s.canvas_start_text_edit(&id, tx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_app(notes: &[(&str, &str)], active: &str) -> (App, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "tarn-cmds-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, body) in notes {
            let path = dir.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, body).unwrap();
        }
        let mut rt = rune::Runtime::new(
            crate::app::init(),
            crate::ui::view,
            (1280.0, 800.0),
            rune::Env { system_dark: false, scale: 1.0 },
        );
        let d = dir.clone();
        let act = active.to_string();
        rt.update(move |s, tx| {
            s.open_vault(d, tx);
            s.open_file(&act, None, tx);
            s.mode = Mode::Source;
        });
        (rt.state, dir)
    }

    fn item_text(it: &Item) -> String {
        it.segs.iter().map(|(s, _)| s.as_str()).collect()
    }

    #[test]
    fn empty_query_preserves_fixed_order_and_empty_limits() {
        let (app, dir) = test_app(
            &[
                ("Alpha.md", "# Alpha\n\n## H1\n## H2\n## H3\n## H4\n## H5\n\n- [ ] T1 #a #b #c #d #e\n- [ ] T2\n- [ ] T3\n- [ ] T4\n- [ ] T5\n"),
                ("Beta.md", "# Beta\n"),
                ("Gamma.md", "# Gamma\n"),
                ("Delta.md", "# Delta\n"),
                ("Epsilon.md", "# Epsilon\n"),
                ("Zeta.md", "# Zeta\n"),
                ("Eta.md", "# Eta\n"),
            ],
            "Alpha.md",
        );

        let d = pal_data_for(&app, false, PalMode::All, "", 0, None);
        let order: Vec<PalSection> = d.section_counts.iter().map(|(s, _)| *s).collect();
        assert_eq!(
            order,
            vec![
                PalSection::Notes,
                PalSection::Commands,
                PalSection::Headings,
                PalSection::Tasks,
                PalSection::Tags,
            ],
            "empty query must preserve fixed group order (Recent Notes, Commands, Headings, Tasks, Tags)"
        );
        for sec in order {
            let shown = d.items.iter().filter(|it| it.section == sec).count();
            assert_eq!(shown, sec.empty_limit(), "{sec:?} must respect empty_limit()");
        }
        assert_eq!(d.section_count(PalSection::Notes), 7);
        assert_eq!(PalSection::Notes.title_for(true), "Recent Notes");
        assert_eq!(PalSection::Notes.title_for(false), "Notes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_command_synonyms_promote_commands_above_weak_note_hits() {
        let (app, dir) = test_app(
            &[
                ("KanbanNote.md", "---\nkanban-plugin: board\n---\n\n# Board\n"),
                ("Project References.md", "# Project References\n"),
                ("Daily Remarks Modeled.md", "# Daily Remarks Modeled\n"),
                ("Topics.md", "# Topics\n"),
                ("Field Outline Draft.md", "# Field Outline Draft\n"),
            ],
            "KanbanNote.md",
        );

        // "preferences" matches "Open settings" via hidden keyword and beats weak fuzzy note "Project References".
        let d = pal_data_for(&app, false, PalMode::All, "preferences", 0, None);
        assert_eq!(d.section_counts[0].0, PalSection::Commands, "Commands must float above weak note hit");
        assert!(d.section_counts.iter().any(|(s, _)| *s == PalSection::Notes), "weak note hit should still appear below");
        let top = item_text(&d.items[0]);
        assert_eq!(top, "Open settings");
        assert!(!top.to_lowercase().contains("preferences"), "synonym stays invisible in row label");

        // "dark mode" matches "Use dark theme" in light theme and beats weak fuzzy note "Daily Remarks Modeled".
        let d = pal_data_for(&app, false, PalMode::All, "dark mode", 0, None);
        assert_eq!(d.section_counts[0].0, PalSection::Commands);
        assert_eq!(item_text(&d.items[0]), "Use dark theme");

        // "kanban" matches "Switch to Board" when active note is a kanban note.
        let d = pal_data_for(&app, false, PalMode::All, "kanban", 0, None);
        assert_eq!(d.section_counts[0].0, PalSection::Commands);
        assert_eq!(item_text(&d.items[0]), "Switch to Board");

        // "toc" matches outline toggle command and floats above weak fuzzy note "Topics".
        let d = pal_data_for(&app, false, PalMode::All, "toc", 0, None);
        assert_eq!(d.section_counts[0].0, PalSection::Commands);
        assert!(matches!(item_text(&d.items[0]).as_str(), "Show outline" | "Hide outline"));

        // "fold" matches "Collapse all folders" and floats above weak fuzzy notes.
        let d = pal_data_for(&app, false, PalMode::All, "fold", 0, None);
        assert_eq!(d.section_counts[0].0, PalSection::Commands);
        assert_eq!(item_text(&d.items[0]), "Collapse all folders");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dynamic_promotion_ranks_groups_fairly_without_task_inflation() {
        let (app, dir) = test_app(
            &[
                (
                    "Home.md",
                    "# Home\n\n## Release Notes\n\n- [ ] New feature idea\n- [ ] Update roadmap soon\n",
                ),
                ("Roadmap.md", "# Roadmap\n"),
            ],
            "Home.md",
        );

        // Exact note match floats Notes above open task mentioning "roadmap".
        let d = pal_data_for(&app, false, PalMode::All, "Roadmap", 0, None);
        assert_eq!(d.section_counts[0].0, PalSection::Notes);
        assert_eq!(item_text(&d.items[0]), "Roadmap");

        // Exact command match floats Commands above an open task in the active note starting with "New".
        let d = pal_data_for(&app, false, PalMode::All, "New note", 0, None);
        assert_eq!(d.section_counts[0].0, PalSection::Commands);
        assert_eq!(item_text(&d.items[0]), "New note");

        // Exact heading match floats Headings to the top.
        let d = pal_data_for(&app, false, PalMode::All, "Release Notes", 0, None);
        assert_eq!(d.section_counts[0].0, PalSection::Headings);
        assert_eq!(item_text(&d.items[0]), "Release Notes");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
