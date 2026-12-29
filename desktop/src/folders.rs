//! Folders: new notes inside a folder, new folders, moving notes by drag, and the tree's menu.

use rune::{Drag, Phase, TextEdit, Tx};

use crate::app::{App, Sel};
use crate::md;
use crate::vault::Op;

/// A note being dragged in the file tree.
#[derive(Clone, Debug)]
pub struct DragNote {
    pub path: String,
    /// The pointer, in window points.
    pub x: f32,
    pub y: f32,
    /// Past the threshold: a drag, not a click.
    pub active: bool,
    /// The folder under the pointer (`""` is the root), if the note can go there.
    pub target: Option<String>,
}

/// How long a delete's toast offers Undo, in seconds.
pub const UNDO_FOR: f64 = 6.0;

/// A note move that can be undone from the 6-second Undo toast.
pub(crate) struct MovedNote {
    pub from: String,
    pub to: String,
    pub rewritten: Vec<(String, String)>,
}

/// Tabs closed in bulk ("Close hidden tabs" / "Close others"), kept for the 6-second Undo toast.
pub(crate) enum ClosedTabsUndo {
    /// Vault-mode tabs with their original 0-based indices in `App::tabs`.
    Folder(Vec<(usize, String)>),
    /// Note-mode file paths with their original 0-based indices in `App::notes`.
    Note(Vec<(usize, std::path::PathBuf)>),
}

/// What a delete (or undoable move/tab batch close) changed in the open vault, so Undo can put it
/// back: the notes' texts, the folders, the open tabs and which one was shown. Deleted files wait
/// in `.trash`.
pub struct Deleted {
    /// The note or folder's name, for the toast.
    pub name: String,
    /// Optional custom toast message (e.g. `"Kept version in Beta"` for conflict-keep Undo).
    pub custom_msg: Option<String>,
    /// When it went.
    pub at: f64,
    pub(crate) rel: String,
    folder: bool,
    notes: Vec<(String, String, Option<u128>, Option<u128>)>,
    canvases: Vec<(String, String, Option<u128>, Option<u128>)>,
    folders: Vec<String>,
    tabs: Vec<(usize, String)>,
    pinned: Vec<(usize, String)>,
    pub(crate) active: Option<String>,
    expanded: Vec<String>,
    /// Optional original note overwritten alongside the trash move (`(orig_rel, prev_content)`),
    /// restored cleanly when clicking Undo on "Keep this version".
    pub(crate) overwrite: Option<(String, Option<String>)>,
    /// Optional note move recorded for one-click Undo.
    pub(crate) moved: Option<MovedNote>,
    /// Optional attachment items moved to `.trash/` from the Gallery Tab or cleanup sweep, for optimistic Undo.
    pub(crate) attachments: Vec<crate::attachments::AttachmentItem>,
    /// Optional batch of closed hidden/other tabs recorded for one-click Undo.
    pub(crate) closed_tabs: Option<ClosedTabsUndo>,
    /// Visual tree slot `(parent_folder, note_index_in_folder)` for the `4 s` inline draining
    /// `UndoRow` (`P-MOT-05`), captured right before a single note is deleted.
    pub(crate) inline_slot: Option<(String, usize)>,
    /// True once the `4 s` inline draining window has elapsed while the `6 s` toast stays visible.
    pub(crate) inline_expired: bool,
}

impl Deleted {
    /// Builds an Undo toast record for a single deleted attachment file moved to `.trash/`.
    pub(crate) fn for_attachment(item: crate::attachments::AttachmentItem, at: f64) -> Self {
        Self::for_attachments(vec![item], at)
    }

    /// Builds an Undo toast record for one or more attachment files moved to `.trash/`.
    pub(crate) fn for_attachments(items: Vec<crate::attachments::AttachmentItem>, at: f64) -> Self {
        let (name, rel, custom_msg) = match items.as_slice() {
            [one] => (one.name.clone(), one.rel.clone(), None),
            many => (
                format!("{} attachments", many.len()),
                String::new(),
                Some(format!("Moved {} unused attachments to the trash", many.len())),
            ),
        };
        Self {
            name,
            custom_msg,
            at,
            rel,
            folder: false,
            notes: Vec::new(),
            canvases: Vec::new(),
            folders: Vec::new(),
            tabs: Vec::new(),
            pinned: Vec::new(),
            active: None,
            expanded: Vec::new(),
            overwrite: None,
            moved: None,
            attachments: items,
            closed_tabs: None,
            inline_slot: None,
            inline_expired: false,
        }
    }

    /// Builds an Undo toast record for batch-closed hidden/other tabs.
    pub(crate) fn for_closed_tabs(closed: ClosedTabsUndo, at: f64) -> Self {
        let count = match &closed {
            ClosedTabsUndo::Folder(tabs) => tabs.len(),
            ClosedTabsUndo::Note(notes) => notes.len(),
        };
        let msg = if count == 1 {
            "Closed 1 tab".to_string()
        } else {
            format!("Closed {count} tabs")
        };
        Self {
            name: msg.clone(),
            custom_msg: Some(msg),
            at,
            rel: String::new(),
            folder: false,
            notes: Vec::new(),
            canvases: Vec::new(),
            folders: Vec::new(),
            tabs: Vec::new(),
            pinned: Vec::new(),
            active: None,
            expanded: Vec::new(),
            overwrite: None,
            moved: None,
            attachments: Vec::new(),
            closed_tabs: Some(closed),
            inline_slot: None,
            inline_expired: false,
        }
    }
}

/// What the tree's menu was opened on.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuOn {
    Folder(String),
    Note(String),
    Canvas(String),
    TrashFolder,
    TrashItem(String),
    Root,
}


/// A folder being named in the tree.
pub struct NewFolder {
    pub parent: String,
    pub edit: TextEdit,
}

/// A folder being renamed inline in the tree.
pub struct RenameFolder {
    pub path: String,
    pub edit: TextEdit,
}

/// A folder of the vault's tree (`""` is the root), its rows in the tree's order: its
/// subfolders, then its notes, each by name ignoring case (SB-54).
#[derive(Debug, Default, PartialEq)]
pub struct Folder {
    pub path: String,
    pub folders: Vec<Folder>,
    /// Its notes, by path.
    pub notes: Vec<String>,
    /// The notes in it and in its subfolders (SB-52).
    pub count: usize,
}

impl Folder {
    /// The tree of `notes` and `folders`, keeping folders A–Z first and ordering notes within
    /// each folder according to `sort` (newest first for `Modified` / `Created`, A–Z tiebreaker).
    pub fn tree_sorted<'a>(
        notes: impl IntoIterator<Item = &'a String>,
        folders: &[String],
        sort: crate::sidebar::NoteSort,
        dir: crate::sidebar::SortDir,
        modified: &std::collections::HashMap<String, u128>,
        born: &std::collections::HashMap<String, u128>,
    ) -> Folder {
        use crate::sidebar::{NoteSort, SortDir};
        #[derive(Default)]
        struct Node {
            folders: std::collections::BTreeMap<String, Node>,
            notes: Vec<String>,
        }
        fn dig<'n>(mut n: &'n mut Node, path: &str) -> &'n mut Node {
            for part in path.split('/') {
                n = n.folders.entry(part.to_string()).or_default();
            }
            n
        }
        fn finish(
            n: Node,
            path: String,
            sort: NoteSort,
            dir: SortDir,
            modified: &std::collections::HashMap<String, u128>,
            born: &std::collections::HashMap<String, u128>,
        ) -> (Folder, u128, u128) {
            let mut children: Vec<(Folder, u128, u128)> = n
                .folders
                .into_iter()
                .map(|(name, child)| finish(child, md::join(&path, &name), sort, dir, modified, born))
                .collect();
            children.sort_by(|(a, a_mod, a_born), (b, b_mod, b_born)| {
                folder_sort_rank(&a.path)
                    .cmp(&folder_sort_rank(&b.path))
                    .then_with(|| match (sort, dir) {
                        (NoteSort::Name, SortDir::Asc) => natural(a.name(), b.name()),
                        (NoteSort::Name, SortDir::Desc) => natural(b.name(), a.name()),
                        (NoteSort::Modified, SortDir::Desc) => b_mod.cmp(a_mod).then_with(|| natural(a.name(), b.name())),
                        (NoteSort::Modified, SortDir::Asc) => a_mod.cmp(b_mod).then_with(|| natural(a.name(), b.name())),
                        (NoteSort::Created, SortDir::Desc) => b_born.cmp(a_born).then_with(|| natural(a.name(), b.name())),
                        (NoteSort::Created, SortDir::Asc) => a_born.cmp(b_born).then_with(|| natural(a.name(), b.name())),
                    })
            });
            let mut max_mod = 0u128;
            let mut max_born = 0u128;
            let mut folders = Vec::with_capacity(children.len());
            for (f, fm, fb) in children {
                max_mod = max_mod.max(fm);
                max_born = max_born.max(fb);
                folders.push(f);
            }
            let mut notes = n.notes;
            for p in &notes {
                max_mod = max_mod.max(modified.get(p).copied().unwrap_or(0));
                max_born = max_born.max(born.get(p).copied().unwrap_or(0));
            }
            match (sort, dir) {
                (NoteSort::Name, SortDir::Asc) => notes.sort_by(|a, b| natural(md::base(a), md::base(b))),
                (NoteSort::Name, SortDir::Desc) => notes.sort_by(|a, b| natural(md::base(b), md::base(a))),
                (NoteSort::Modified, SortDir::Desc) => notes.sort_by(|a, b| {
                    modified
                        .get(b)
                        .copied()
                        .unwrap_or(0)
                        .cmp(&modified.get(a).copied().unwrap_or(0))
                        .then_with(|| natural(md::base(a), md::base(b)))
                }),
                (NoteSort::Modified, SortDir::Asc) => notes.sort_by(|a, b| {
                    modified
                        .get(a)
                        .copied()
                        .unwrap_or(0)
                        .cmp(&modified.get(b).copied().unwrap_or(0))
                        .then_with(|| natural(md::base(a), md::base(b)))
                }),
                (NoteSort::Created, SortDir::Desc) => notes.sort_by(|a, b| {
                    born.get(b)
                        .copied()
                        .unwrap_or(0)
                        .cmp(&born.get(a).copied().unwrap_or(0))
                        .then_with(|| natural(md::base(a), md::base(b)))
                }),
                (NoteSort::Created, SortDir::Asc) => notes.sort_by(|a, b| {
                    born.get(a)
                        .copied()
                        .unwrap_or(0)
                        .cmp(&born.get(b).copied().unwrap_or(0))
                        .then_with(|| natural(md::base(a), md::base(b)))
                }),
            }
            let count = notes.len() + folders.iter().map(|f| f.count).sum::<usize>();
            (Folder { path, folders, notes, count }, max_mod, max_born)
        }
        let mut root = Node::default();
        for f in folders.iter().filter(|f| !f.is_empty()) {
            dig(&mut root, f);
        }
        for p in notes {
            let d = md::dir(p);
            let n = if d.is_empty() { &mut root } else { dig(&mut root, d) };
            n.notes.push(p.clone());
        }
        finish(root, String::new(), sort, dir, modified, born).0
    }

    /// The folder's own name, the last part of its path.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }
}

/// By name ignoring case, then as written, so two names that differ only in case keep one order.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

/// Finds `rel`'s sorted index inside `parent` (`""` for vault root) so an inline draining `UndoRow`
/// occupies the deleted note's exact row without shifting siblings below it.
fn find_note_slot(root: &Folder, parent: &str, rel: &str) -> Option<usize> {
    let mut cur = root;
    if !parent.is_empty() {
        for part in parent.split('/') {
            cur = cur.folders.iter().find(|f| f.name() == part)?;
        }
    }
    cur.notes.iter().position(|n| n == rel)
}

/// Top-level folder holding daily journal notes (`Journal/YYYY-MM-DD.md`).
pub const JOURNAL_DIR: &str = "Journal";

/// Special virtual sidebar folder showing trashed items from `<vault>/.trash/`, always displayed last.
pub const TRASH_DIR: &str = ".trash";

/// Visual and action classification of a folder in the vault tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderKind {
    Regular,
    Attachments,
    Canvases,
    Journal,
    Trash,
}

/// Fixed priority rank for special recognized folders so Attachments, Canvases, and Journal
/// stay pinned at the top regardless of sorting, while Trash stays anchored at the bottom.
fn folder_sort_rank(path: &str) -> u8 {
    match folder_kind(path) {
        FolderKind::Attachments => 0,
        FolderKind::Canvases => 1,
        FolderKind::Journal => 2,
        FolderKind::Regular => 3,
        FolderKind::Trash => 4,
    }
}

/// Classifies `path` into its folder role in the vault tree.
pub fn folder_kind(path: &str) -> FolderKind {
    match path {
        p if p == crate::images::ATTACHMENTS => FolderKind::Attachments,
        p if p == crate::canvas::CANVASES_DIR => FolderKind::Canvases,
        p if p == JOURNAL_DIR => FolderKind::Journal,
        p if p == TRASH_DIR => FolderKind::Trash,
        _ => FolderKind::Regular,
    }
}

/// Whether `path` is a Tarn-managed special folder (`Attachments`, `Canvases`, `.trash`, or inside one).
pub fn is_special_folder(path: &str) -> bool {
    for special in [crate::images::ATTACHMENTS, crate::canvas::CANVASES_DIR, TRASH_DIR] {
        if path == special
            || (path.starts_with(special) && path.as_bytes().get(special.len()) == Some(&b'/'))
        {
            return true;
        }
    }
    false
}

/// The vault's tree, kept until a note or canvas is added or taken out, folders change, the sort
/// mode changes, or relevant timestamps change, so the view does not re-sort on every frame.
#[derive(Default)]
pub struct Tree {
    at: Option<(u64, u64, u64, Vec<String>, crate::sidebar::NoteSort, crate::sidebar::SortDir, u64)>,
    root: std::rc::Rc<Folder>,
}

impl Tree {

    pub fn of_sorted(
        &mut self,
        v: &crate::vault::Vault,
        sort: crate::sidebar::NoteSort,
        dir: crate::sidebar::SortDir,
    ) -> std::rc::Rc<Folder> {
        let time_gen = match sort {
            crate::sidebar::NoteSort::Name => 0,
            crate::sidebar::NoteSort::Modified => v.modified_gen(),
            crate::sidebar::NoteSort::Created => v.born_gen(),
        };
        let fresh = self.at.as_ref().is_some_and(|(id, paths, cpaths, folders, s, d, tg)| {
            *id == v.id()
                && *paths == v.paths()
                && *cpaths == v.canvas_paths()
                && *folders == v.folders
                && *s == sort
                && *d == dir
                && *tg == time_gen
        });
        if !fresh {
            let folders_with_canvases;
            let folder_slice: &[String] = if !v.canvases().is_empty()
                && !v.folders.iter().any(|f| f == crate::canvas::CANVASES_DIR)
            {
                let mut f = v.folders.clone();
                f.push(crate::canvas::CANVASES_DIR.to_string());
                folders_with_canvases = f;
                &folders_with_canvases
            } else {
                &v.folders
            };
            self.root = std::rc::Rc::new(Folder::tree_sorted(v.files().keys(), folder_slice, sort, dir, &v.modified, &v.born));
            self.at = Some((v.id(), v.paths(), v.canvas_paths(), v.folders.clone(), sort, dir, time_gen));
        }
        self.root.clone()
    }
}

/// A tree row key holds its path with `|` for `/`, since `/` separates keys in element paths.
pub fn row_key(kind: &str, path: &str) -> String {
    format!("{kind}:{}", path.replace('/', "|"))
}

/// The folder an element path points into: a folder row is that folder, a note row is its
/// note's folder, and the tree's empty space or the vault's label is the root. The shelf, the
/// top bar, the footer and the results take no drop (SB-116).
pub fn folder_at(path: &str) -> Option<String> {
    for seg in path.split('/').rev() {
        if let Some(p) = seg.strip_prefix("dir:") {
            return Some(p.replace('|', "/"));
        }
        if let Some(p) = seg.strip_prefix("file:") {
            return Some(md::dir(&p.replace('|', "/")).to_string());
        }
        if let Some(p) = seg.strip_prefix("canvas:") {
            return Some(md::dir(&p.replace('|', "/")).to_string());
        }
    }
    path.split('/').any(|s| s == "vault").then(String::new)
}

/// Splits `Drafts/Ideas/Name` into a clean folder path and a clean note name.
fn split_path(name: &str) -> (String, String) {
    let parts: Vec<String> = name.split('/').map(md::clean_name).filter(|p| !p.is_empty() && p != "." && p != "..").collect();
    match parts.split_last() {
        Some((last, dirs)) => (dirs.join("/"), last.clone()),
        None => (String::new(), String::new()),
    }
}

impl App {
    /// A new note in `folder` (`None`: the active tab's folder, or the root with no tab: SB-12).
    /// A `name` with slashes, such as `Drafts/Idea`, makes the note in that folder from the
    /// root, creating any folders it names.
    pub fn new_note_in(&mut self, folder: Option<&str>, name: Option<&str>, tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        if self.vault.is_none() {
            return;
        }
        let mut base_folder = match folder {
            Some(f) if is_special_folder(f) => String::new(),
            Some(f) => f.to_string(),
            None => self
                .active
                .as_deref()
                .filter(|a| self.tabs.iter().any(|t| t == a))
                .map(md::dir)
                .filter(|d| !is_special_folder(d))
                .unwrap_or("")
                .to_string(),
        };
        let (sub, bn) = match name {
            Some(n) if n.contains('/') => {
                let (d, b) = split_path(n);
                // A path from the root wins over the open note's folder.
                base_folder.clear();
                (d, b)
            }
            Some(n) => (String::new(), md::clean_name(n)),
            None => (String::new(), String::new()),
        };
        let folder = if sub.is_empty() { base_folder } else { md::join(&base_folder, &sub) };
        let bn = if bn.is_empty() { "Untitled".to_string() } else { bn };
        let p = self.unique_path(&folder, &bn);
        let content = if name.is_some() { format!("# {bn}\n\n") } else { String::new() };
        if let Some(v) = &mut self.vault {
            v.put(p.clone(), content.clone());
            let now = crate::app::now_ns();
            v.set_born(p.clone(), now);
            v.set_modified(p.clone(), now);
            let mut d = folder.clone();
            while !d.is_empty() {
                if !v.folders.contains(&d) {
                    v.folders.push(d.clone());
                }
                d = md::dir(&d).to_string();
            }
            v.folders.sort();
        }
        self.rebuild_names_pub();
        self.mark_dirty_pub(&p);
        self.screen = crate::app::Screen::Vault;
        let end = content.len();
        self.open_file(&p, Some(Sel { start: end, end, line: None, force_source: false }), tx);
        if name.is_none() {
            self.mode = crate::app::Mode::Source;
            self.focus = false;
            self.start_rename(tx);
        }
    }

    /// Starts naming a new folder inside `parent` (`""` is the root).
    pub fn start_new_folder(&mut self, parent: &str, tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        let mut edit = TextEdit::new("");
        edit.focused = true;
        if !parent.is_empty() {
            self.expanded.insert(parent.to_string());
        }
        self.show_left(tx);
        // The field shows in the tree: search's results give way to it.
        self.query = TextEdit::new("");
        self.new_folder = Some(NewFolder { parent: parent.to_string(), edit });
        self.field_opened(crate::layer::Field::FolderName);
        tx.focus("new-folder", false);
    }

    /// The new folder's name field closes: Enter makes the folder (`keep`), Esc drops it. In
    /// the sidebar's drawer the note cannot take the keyboard, so the tree does, with its
    /// ring: the new folder's row; when no folder was made, the row the field was opened from,
    /// the folder of a New folder here, else the tree's current row.
    pub fn end_new_folder(&mut self, keep: bool, tx: &mut Tx) {
        let parent = self.new_folder.as_ref().map(|nf| nf.parent.clone()).unwrap_or_default();
        let made = if keep { self.commit_new_folder() } else { None };
        self.new_folder = None;
        if self.drawer() == Some(crate::app::Drawer::Sidebar) {
            let row = match made {
                Some(path) => row_key("dir", &path),
                None if !parent.is_empty() => row_key("dir", &parent),
                None => self.tree_stop().unwrap_or_else(|| self.sidebar_stop()),
            };
            tx.focus(row, true);
        }
    }

    /// Makes the folder the name field asks for, and returns its path when it was made.
    fn commit_new_folder(&mut self) -> Option<String> {
        let nf = self.new_folder.take()?;
        let name = md::clean_name(&nf.edit.text);
        if name.is_empty() || name.starts_with('.') {
            return None;
        }
        let path = md::join(&nf.parent, &name);
        let v = self.vault.as_mut()?;
        if v.folders.contains(&path) {
            self.notice = Some(format!("A folder named {name} is already there."));
            return None;
        }
        v.folders.push(path.clone());
        v.folders.sort();
        let root = v.path.clone();
        self.writer.send(Op::Mkdir { root, rel: path.clone() });
        self.expanded.insert(path.clone());
        if !nf.parent.is_empty() {
            self.expanded.insert(nf.parent);
        }
        self.persist_later();
        self.sync_after_save();
        Some(path)
    }

    /// Starts renaming folder `path` inline in the sidebar tree (`F2` or context menu).
    pub fn start_rename_folder(&mut self, path: &str, tx: &mut Tx) {
        if self.refuse_in_note_mode() || path.is_empty() || is_special_folder(path) {
            return;
        }
        if !self.vault.as_ref().is_some_and(|v| v.folders.iter().any(|f| f == path)) {
            return;
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        let mut edit = TextEdit::new(name);
        edit.set_selection(0, name.len());
        edit.focused = true;
        self.show_left(tx);
        self.query = TextEdit::new("");
        self.new_folder = None;
        self.renaming_folder = Some(RenameFolder { path: path.to_string(), edit });
        self.field_opened(crate::layer::Field::FolderName);
        tx.focus("rename-folder", false);
    }

    /// Finishes inline folder rename: Enter commits (`keep`), Esc cancels.
    pub fn end_rename_folder(&mut self, keep: bool, tx: &mut Tx) {
        let old = self.renaming_folder.as_ref().map(|rf| rf.path.clone()).unwrap_or_default();
        let renamed = if keep { self.commit_rename_folder() } else { None };
        self.renaming_folder = None;
        let target = renamed.as_deref().unwrap_or(&old);
        if self.drawer() == Some(crate::app::Drawer::Sidebar) {
            let row = if !target.is_empty() { row_key("dir", target) } else { self.tree_stop().unwrap_or_else(|| self.sidebar_stop()) };
            tx.focus(row, true);
        } else {
            self.keys_to_note(tx);
        }
    }

    /// Renames the folder on disk and updates all notes, folders, tabs, maps, expanded state, and
    /// folder-qualified wikilinks inside it.
    pub(crate) fn commit_rename_folder(&mut self) -> Option<String> {
        let rf = self.renaming_folder.take()?;
        let old = rf.path;
        let name = md::clean_name(&rf.edit.text);
        if name.is_empty() || name.starts_with('.') {
            return None;
        }
        let parent = md::dir(&old);
        let new_path = md::join(parent, &name);
        if new_path == old {
            return Some(old);
        }
        let collision = self.vault.as_ref().is_some_and(|v| {
            v.folders.iter().any(|f| f == &new_path) || (!old.eq_ignore_ascii_case(&new_path) && v.path.join(&new_path).exists())
        });
        if collision {
            self.notice = Some(format!("A folder named {name} already exists."));
            self.notice_open = None;
            return None;
        }
        self.flush_notes();
        let update = self.settings().update_links;
        let pre = format!("{old}/");
        let remap = |p: &str| -> Option<String> {
            if p == old {
                Some(new_path.clone())
            } else {
                p.strip_prefix(&pre).map(|rest| format!("{new_path}/{rest}"))
            }
        };
        let Some(v) = &mut self.vault else { return None };
        let root = v.path.clone();
        self.writer.send(Op::Rename { root, from: old.clone(), to: new_path.clone() });
        for f in &mut v.folders {
            if let Some(nf) = remap(f) {
                *f = nf;
            }
        }
        v.folders.sort();
        v.folders.dedup();
        let moved: Vec<(String, String)> = v.files().keys().filter_map(|p| remap(p).map(|np| (p.clone(), np))).collect();
        for (from, to) in &moved {
            let text = v.take(from).unwrap_or_default();
            v.put(to.clone(), text);
            v.remap_times(from, to);
        }
        let moved_canvases: Vec<(String, String)> = v.canvases().keys().filter_map(|p| remap(p).map(|np| (p.clone(), np))).collect();
        for (from, to) in &moved_canvases {
            let raw = v.take_canvas(from).unwrap_or_default();
            v.put_canvas(to.clone(), raw);
            v.remap_times(from, to);
        }
        let old_by_new: std::collections::HashMap<&str, &str> = moved
            .iter()
            .map(|(from, to)| (to.as_str(), from.as_str()))
            .collect();
        let mut rewritten = Vec::new();
        if update {
            let changed: Vec<(String, String)> = v
                .files()
                .iter()
                .filter(|(_, t)| !crate::lock::is_locked(t))
                .filter_map(|(p, t)| {
                    let src_old = old_by_new.get(p.as_str()).copied().unwrap_or(p.as_str());
                    let cur = md::rewrite_links_for_folder_rename(t, src_old, p, &old, &new_path);
                    (cur != *t).then(|| (p.clone(), cur))
                })
                .collect();
            for (p, nt) in changed {
                rewritten.push(p.clone());
                v.put(p, nt);
            }
        }
        for (from, to) in &moved {
            self.remap_note_path(from, to);
        }
        if let Some(lp) = self.canvas.loaded_path.as_deref().and_then(remap) {
            self.canvas.loaded_path = Some(lp);
        }
        for p in rewritten {
            let t = self.files().get(&p).cloned().unwrap_or_default();
            self.set_text(&p, t);
        }
        self.flush_notes();
        for t in self.tabs.iter_mut().chain(self.recent.iter_mut()).chain(self.closed_tabs.iter_mut()).chain(self.pinned.iter_mut()) {
            if let Some(nt) = remap(t) {
                *t = nt;
            }
        }
        if let Some(a) = self.active.as_deref().and_then(remap) {
            self.active = Some(a);
        }
        self.expanded = std::mem::take(&mut self.expanded).into_iter().map(|e| remap(&e).unwrap_or(e)).collect();
        self.update_canvas_refs_on_folder_rename(&old, &new_path);
        self.rebuild_names_pub();
        self.persist_later();
        self.sync_after_save();
        Some(new_path)
    }

    /// Moves a note into `folder` (`""` is the root), keeping its tab, caret and history.
    pub fn move_note(&mut self, from: &str, folder: &str, tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        if md::dir(from) == folder || !self.files().contains_key(from) {
            return;
        }
        let name = from.rsplit('/').next().unwrap_or(from).to_string();
        let to = md::join(folder, &name);
        let exists = self.files().contains_key(&to) || self.vault.as_ref().is_some_and(|v| v.path.join(&to).exists());
        if exists {
            self.notice = Some(format!("{} already has a note named {}.", if folder.is_empty() { "The folder root" } else { folder }, md::base(&name)));
            return;
        }
        self.flush_notes();
        let update = self.settings().update_links;
        let old_base_l = md::base(from).to_lowercase();
        let new_base_l = md::base(&to).to_lowercase();
        let old_base_unique = !self
            .files()
            .keys()
            .any(|k| k != from && md::base(k).to_lowercase() == old_base_l);
        let new_base_unique = !self
            .files()
            .keys()
            .any(|k| k != from && md::base(k).to_lowercase() == new_base_l);
        let Some(v) = &mut self.vault else { return };
        let root = v.path.clone();
        let text = v.take(from).unwrap_or_default();
        v.put(to.clone(), text);
        v.remap_times(from, &to);
        self.writer.send(Op::Rename { root, from: from.to_string(), to: to.clone() });
        // Update path-qualified wikilinks, Markdown links/embeds, and outbound relative links in
        // the moved note when its folder depth changes.
        let mut rewritten = Vec::new();
        let mut rewritten_prev = Vec::new();
        if update {
            if let Some(v) = &mut self.vault {
                let changed: Vec<(String, String, String)> = v
                    .files()
                    .iter()
                    .filter(|(_, t)| !crate::lock::is_locked(t))
                    .filter_map(|(p, t)| {
                        let src_old = if p == &to { from } else { p.as_str() };
                        let nt = md::rewrite_links_for_rename_in_note(
                            t,
                            src_old,
                            p,
                            from,
                            &to,
                            old_base_unique,
                            new_base_unique,
                        );
                        (nt != *t).then(|| (p.clone(), t.clone(), nt))
                    })
                    .collect();
                for (p, old_t, nt) in changed {
                    rewritten.push(p.clone());
                    rewritten_prev.push((p.clone(), old_t));
                    v.put(p, nt);
                }
            }
        }
        self.remap_note_path(from, &to);
        for p in rewritten {
            let t = self.files().get(&p).cloned().unwrap_or_default();
            self.set_text(&p, t);
        }
        self.flush_notes();
        for t in self.tabs.iter_mut().chain(self.recent.iter_mut()).chain(self.pinned.iter_mut()) {
            if t == from {
                *t = to.clone();
            }
        }
        if self.active.as_deref() == Some(from) {
            self.active = Some(to.clone());
        }
        if !folder.is_empty() {
            self.expanded.insert(folder.to_string());
        }
        let dest_label = if folder.is_empty() { "Vault root" } else { folder };
        let note_name = md::base(&to).to_string();
        self.deleted = Some(Deleted {
            name: note_name.clone(),
            custom_msg: Some(format!("Moved {note_name} to {dest_label}")),
            at: self.now.get(),
            rel: to.clone(),
            folder: false,
            notes: Vec::new(),
            canvases: Vec::new(),
            folders: Vec::new(),
            tabs: Vec::new(),
            pinned: Vec::new(),
            active: None,
            expanded: Vec::new(),
            overwrite: None,
            moved: Some(MovedNote { from: from.to_string(), to: to.clone(), rewritten: rewritten_prev }),
            attachments: Vec::new(),
            closed_tabs: None,
            inline_slot: None,
            inline_expired: false,
        });
        self.update_canvas_refs_on_rename(from, &to);
        self.rebuild_names_pub();
        self.persist_later();
        self.sync_after_save();
        let _ = tx;
    }

    /// A file row's drag: past 6 points it becomes a move, and the folder under the pointer
    /// takes the note when the button comes up.
    pub fn drag_note(&mut self, path: &str, d: &Drag, tx: &mut Tx) {
        if d.cancelled() {
            self.dragging = None;
            self.canvas.drop_hover = None;
            return;
        }
        match d.phase {
            Phase::Down => {
                self.dragging = Some(DragNote { path: path.to_string(), x: d.window_point()[0], y: d.window_point()[1], active: false, target: None });
            }
            Phase::Move => {
                let Some(dn) = &mut self.dragging else { return };
                dn.x = d.window_point()[0];
                dn.y = d.window_point()[1];
                if !dn.active && d.dx.abs() + d.dy.abs() > 6.0 {
                    dn.active = true;
                }
                if dn.active {
                    let (x, y) = (dn.x, dn.y);
                    tx.element_at(x, y, move |s: &mut App, picked, _| {
                        let in_stage = {
                            let sr = s.canvas.stage_rect.get();
                            sr[2] > 0.0 && sr[3] > 0.0 && x >= sr[0] && x <= sr[0] + sr[2] && y >= sr[1] && y <= sr[1] + sr[3]
                        };
                        let on_sidebar = picked.as_ref().is_some_and(|p| p.path().contains("sidebar"));
                        let over_canvas = s.is_canvas_tab()
                            && (picked.as_ref().is_some_and(|p| p.path().contains("canvas-stage"))
                                || (in_stage && !on_sidebar));
                        if over_canvas {
                            s.canvas.drop_hover = Some([x, y]);
                            if let Some(dn) = &mut s.dragging {
                                dn.target = None;
                            }
                            return;
                        }
                        s.canvas.drop_hover = None;
                        if s.dragging.as_ref().is_some_and(|dn| crate::canvas::is_canvas(&dn.path)) {
                            if let Some(dn) = &mut s.dragging {
                                dn.target = None;
                            }
                            return;
                        }
                        let target = picked.and_then(|p| folder_at(p.path()));
                        if let Some(dn) = &mut s.dragging {
                            dn.target = target.filter(|f| *f != md::dir(&dn.path) && !is_special_folder(f));
                        }
                    });
                }
            }
            Phase::Up => {
                let over_canvas = self.canvas.drop_hover.take();
                if let Some(dn) = self.dragging.take()
                    && dn.active
                {
                    if let Some(pt) = over_canvas {
                        if self.drawer() == Some(crate::app::Drawer::Sidebar) {
                            self.close_drawer(tx);
                        }
                        self.canvas_drop_sidebar_note(&dn.path, pt, tx);
                    } else if self.is_canvas_tab() && {
                        let sr = self.canvas.stage_rect.get();
                        let past_drawer = self.drawer() != Some(crate::app::Drawer::Sidebar)
                            || dn.x > crate::page::SIDEBAR_W;
                        past_drawer && dn.x >= sr[0] && dn.x <= sr[0] + sr[2] && dn.y >= sr[1] && dn.y <= sr[1] + sr[3]
                    } {
                        if self.drawer() == Some(crate::app::Drawer::Sidebar) {
                            self.close_drawer(tx);
                        }
                        self.canvas_drop_sidebar_note(&dn.path, [dn.x, dn.y], tx);
                    } else if let Some(t) = dn.target {
                        self.move_note(&dn.path, &t, tx);
                    }
                }
            }
        }
    }


    /// Drags a folder row from the sidebar onto an open canvas to drop a live folder pile (`N7`).
    pub fn drag_folder(&mut self, folder: &str, d: &Drag, tx: &mut Tx) {
        if d.cancelled() {
            self.dragging = None;
            self.canvas.drop_hover = None;
            return;
        }
        match d.phase {
            Phase::Down => {
                self.dragging = Some(DragNote {
                    path: folder.to_string(),
                    x: d.window_point()[0],
                    y: d.window_point()[1],
                    active: false,
                    target: None,
                });
            }
            Phase::Move => {
                let (active, x, y) = {
                    let Some(dn) = &mut self.dragging else { return };
                    dn.x = d.window_point()[0];
                    dn.y = d.window_point()[1];
                    if !dn.active && d.dx.abs() + d.dy.abs() > 6.0 {
                        dn.active = true;
                    }
                    (dn.active, dn.x, dn.y)
                };
                if active && self.is_canvas_tab() {
                    let sr = self.canvas.stage_rect.get();
                    let past_drawer = self.drawer() != Some(crate::app::Drawer::Sidebar)
                        || x > crate::page::SIDEBAR_W;
                    if past_drawer && x >= sr[0] && x <= sr[0] + sr[2] && y >= sr[1] && y <= sr[1] + sr[3] {
                        self.canvas.drop_hover = Some([x, y]);
                    } else {
                        self.canvas.drop_hover = None;
                    }
                }
            }
            Phase::Up => {
                let over_canvas = self.canvas.drop_hover.take();
                if let Some(dn) = self.dragging.take()
                    && dn.active
                    && self.is_canvas_tab()
                {
                    let sr = self.canvas.stage_rect.get();
                    let past_drawer = self.drawer() != Some(crate::app::Drawer::Sidebar)
                        || dn.x > crate::page::SIDEBAR_W;
                    let pt = over_canvas.or_else(|| {
                        (past_drawer && dn.x >= sr[0] && dn.x <= sr[0] + sr[2] && dn.y >= sr[1] && dn.y <= sr[1] + sr[3])
                            .then_some([dn.x, dn.y])
                    });
                    if let Some(pt) = pt {
                        if self.drawer() == Some(crate::app::Drawer::Sidebar) {
                            self.close_drawer(tx);
                        }
                        self.canvas_drop_sidebar_folder(&dn.path, pt, tx);
                    }
                }
            }
        }
    }

    /// The notes inside `folder`, its subfolders included.
    pub fn notes_in(&self, folder: &str) -> Vec<String> {
        let pre = format!("{folder}/");
        self.files().keys().filter(|p| p.starts_with(&pre)).cloned().collect()
    }

    /// Deletes a folder from the menu: an empty folder goes at once, and a folder with notes
    /// asks first, with the keyboard on Cancel, its ring showing, so Enter never deletes by
    /// surprise.
    pub fn ask_delete_folder(&mut self, folder: &str, at: (f32, f32), tx: &mut Tx) {
        if is_special_folder(folder) {
            return;
        }
        if self.notes_in(folder).is_empty() {
            self.delete_folder(folder);
            self.row_deleted(tx);
        } else {
            self.open_menu(crate::layer::MenuOf::DeleteFolder(folder.to_string()), at, tx);
            tx.focus("tm-cancel", true);
        }
    }

    /// Moves a folder, with every file in it, to `.trash` in the notes folder. Unsaved notes
    /// go to disk first, so the trash holds their last text.
    pub fn delete_folder(&mut self, folder: &str) {
        if self.refuse_in_note_mode() || is_special_folder(folder) {
            return;
        }
        self.flush_notes();
        let deleted = self.record_delete(folder, true);
        self.remove_folder(folder);
        self.deleted = Some(deleted);
        self.sync_after_save();
    }

    /// `delete_folder` without the sync after it, for a delete that came from a sync.
    pub(crate) fn remove_folder(&mut self, folder: &str) {
        if folder.is_empty() {
            return;
        }
        let pre = format!("{folder}/");
        let inside = |p: &str| p == folder || p.starts_with(&pre);
        self.flush_notes();
        let Some(v) = &mut self.vault else { return };
        let root = v.path.clone();
        let gone: Vec<String> = v.files().keys().filter(|p| inside(p)).cloned().collect();
        for p in &gone {
            v.take(p);
            v.remove_times(p);
        }
        v.folders.retain(|f| !inside(f));
        self.writer.send(Op::DeleteFolder { root, rel: folder.to_string() });
        for p in &gone {
            self.close_tab(p);
            self.edits.remove(p);
            self.disk_sync.remove(p);
        }
        self.recent.retain(|p| !inside(p));
        self.pinned.retain(|p| !inside(p));
        self.unlocked.retain(|p, _| !inside(p));
        self.expanded.retain(|p| !inside(p));
        if self.new_folder.as_ref().is_some_and(|nf| inside(&nf.parent)) {
            self.new_folder = None;
        }
        if self.renaming_folder.as_ref().is_some_and(|rf| inside(&rf.path)) {
            self.renaming_folder = None;
        }
        if self.active.as_deref().is_some_and(inside) {
            self.active = None;
        }
        self.rebuild_names_pub();
        self.refresh_trash();
        self.persist_later();
    }

    /// What deleting `rel`, a note or a folder, will take, for Undo. Call it before the delete,
    /// after unsaved notes went to disk.
    pub(crate) fn record_delete(&self, rel: &str, folder: bool) -> Deleted {
        let pre = format!("{rel}/");
        let inside = |p: &str| p == rel || (folder && p.starts_with(&pre));
        let (notes, folders) = self.vault.as_ref().map_or_else(Default::default, |v| {
            let notes = v
                .files()
                .iter()
                .filter(|(p, _)| inside(p))
                .map(|(p, t)| (p.clone(), t.clone(), v.born.get(p).copied(), v.modified.get(p).copied()))
                .collect();
            (notes, v.folders.iter().filter(|f| inside(f)).cloned().collect())
        });
        let name = if folder { rel.rsplit('/').next().unwrap_or(rel) } else { md::base(rel) };
        let inline_slot = (!folder).then(|| {
            let parent = md::dir(rel).to_string();
            let idx = self
                .vault_tree()
                .and_then(|root| find_note_slot(&root, &parent, rel))
                .unwrap_or(0);
            (parent, idx)
        });
        Deleted {
            name: name.to_string(),
            custom_msg: None,
            at: self.now.get(),
            rel: rel.to_string(),
            folder,
            notes,
            canvases: Vec::new(),
            folders,
            tabs: self.tabs.iter().enumerate().filter(|(_, t)| inside(t)).map(|(i, t)| (i, t.clone())).collect(),
            pinned: self.pinned.iter().enumerate().filter(|(_, p)| inside(p)).map(|(i, p)| (i, p.clone())).collect(),
            active: self.active.clone().filter(|a| inside(a)),
            expanded: self.expanded.iter().filter(|e| inside(e)).cloned().collect(),
            overwrite: None,
            moved: None,
            attachments: Vec::new(),
            closed_tabs: None,
            inline_slot,
            inline_expired: false,
        }
    }

    /// Records a single canvas move to `.trash` for 6 s Undo recovery.
    pub(crate) fn record_delete_canvas(&self, rel: &str) -> Deleted {
        let canvases = self
            .vault
            .as_ref()
            .and_then(|v| {
                v.canvases().get(rel).map(|t| {
                    vec![(
                        rel.to_string(),
                        t.clone(),
                        v.born.get(rel).copied(),
                        v.modified.get(rel).copied(),
                    )]
                })
            })
            .unwrap_or_default();
        Deleted {
            name: crate::canvas::canvas_name(rel).to_string(),
            custom_msg: None,
            at: self.now.get(),
            rel: rel.to_string(),
            folder: false,
            notes: Vec::new(),
            canvases,
            folders: Vec::new(),
            tabs: self.tabs.iter().enumerate().filter(|(_, t)| t.as_str() == rel).map(|(i, t)| (i, t.clone())).collect(),
            pinned: Vec::new(),
            active: self.active.clone().filter(|a| a == rel),
            expanded: Vec::new(),
            overwrite: None,
            moved: None,
            attachments: Vec::new(),
            closed_tabs: None,
            inline_slot: None,
            inline_expired: false,
        }
    }

    /// Undo for the last delete (or note move / closed tabs): restores from `.trash`, reverses a
    /// note move, or reopens batch-closed tabs in their previous order without changing the active tab.
    pub fn undo_delete(&mut self, tx: &mut Tx) {
        let Some(d) = self.deleted.take() else { return };
        if let Some(closed) = d.closed_tabs {
            match closed {
                ClosedTabsUndo::Folder(tabs) => {
                    let mut skipped = 0usize;
                    let mut restored = Vec::new();
                    for (orig_idx, tab_id) in tabs {
                        if !self.tab_exists(&tab_id) || self.tabs.contains(&tab_id) {
                            skipped += 1;
                            continue;
                        }
                        let idx = orig_idx.saturating_sub(skipped).min(self.tabs.len());
                        self.tabs.insert(idx, tab_id.clone());
                        restored.push(tab_id);
                    }
                    if !restored.is_empty() {
                        self.closed_tabs.retain(|p| !restored.contains(p));
                        self.reconcile_tab_bar();
                        self.persist_later();
                    }
                }
                ClosedTabsUndo::Note(notes) => {
                    let mut skipped = 0usize;
                    for (orig_idx, path) in notes {
                        if !path.is_file() || self.notes.contains(&path) {
                            skipped += 1;
                            continue;
                        }
                        let idx = orig_idx.saturating_sub(skipped).min(self.notes.len());
                        self.notes.insert(idx, path);
                    }
                    self.reconcile_tab_bar();
                }
            }
            return;
        }
        if let Some(mv) = d.moved {
            let Some(v) = &mut self.vault else { return };
            if !v.files().contains_key(&mv.to) || v.files().contains_key(&mv.from) {
                self.notice = Some(format!("Could not move {} back: something else has its name", d.name));
                return;
            }
            let root = v.path.clone();
            let text = v.take(&mv.to).unwrap_or_default();
            v.put(mv.from.clone(), text);
            v.remap_times(&mv.to, &mv.from);
            self.writer.send(Op::Rename { root, from: mv.to.clone(), to: mv.from.clone() });
            self.remap_note_path(&mv.to, &mv.from);
            for (p, old_t) in mv.rewritten {
                let target = if p == mv.to { mv.from.clone() } else { p };
                if self.files().contains_key(&target) {
                    self.set_text(&target, old_t);
                }
            }
            for t in self.tabs.iter_mut().chain(self.recent.iter_mut()).chain(self.pinned.iter_mut()) {
                if t == &mv.to {
                    *t = mv.from.clone();
                }
            }
            if self.active.as_deref() == Some(mv.to.as_str()) {
                self.active = Some(mv.from.clone());
            }
            let orig_dir = md::dir(&mv.from).to_string();
            if !orig_dir.is_empty() {
                self.expanded.insert(orig_dir);
            }
            self.flush_notes();
            self.rebuild_names_pub();
            self.persist_later();
            self.sync_after_save();
            return;
        }
        let Some(v) = &mut self.vault else { return };
        if !d.attachments.is_empty() {
            let root = v.path.clone();
            let vid = v.id();
            let mut restorable = Vec::with_capacity(d.attachments.len());
            let mut collisions = 0usize;
            for att in d.attachments {
                if v.path.join(&att.rel).exists() {
                    collisions += 1;
                } else {
                    restorable.push(att);
                }
            }
            if restorable.is_empty() {
                self.notice = Some(format!("Could not put back {}: something else has its name", d.name));
                return;
            }
            let rels: Vec<String> = restorable.iter().map(|a| a.rel.clone()).collect();
            if rels.len() == 1 {
                self.writer.send(Op::Restore { root, rel: rels[0].clone() });
            } else {
                self.writer.send(Op::RestoreBatch { root, rels });
            }
            let last_rel = restorable.first().map(|a| a.rel.clone());
            for att in &restorable {
                self.attachments.optimistic_restore(vid, att);
            }
            if let Some(sel) = last_rel {
                self.attachments.selected = Some(sel);
            }
            if collisions > 0 {
                self.notice = Some(format!("Skipped {collisions} file(s) whose name was already taken."));
            }
            self.images.forget_index();
            self.refresh_trash();
            self.sync_after_save();
            return;
        }
        if d.notes.iter().any(|(p, _, _, _)| v.files().contains_key(p))
            || d.canvases.iter().any(|(p, _, _, _)| v.canvases().contains_key(p))
            || (d.folder && v.folders.contains(&d.rel))
        {
            self.notice = Some(format!("Could not put back {}: something else has its name", d.name));
            return;
        }
        let root = v.path.clone();
        self.writer.send(Op::Restore { root: root.clone(), rel: d.rel.clone() });
        let mut restored_notes = Vec::new();
        for (p, text, born, modified) in d.notes {
            if let Some(b) = born {
                v.set_born(p.clone(), b);
            }
            if let Some(m) = modified {
                v.set_modified(p.clone(), m);
            }
            self.disk_sync.seed_from_disk(&p, &text);
            v.put(p.clone(), text.clone());
            restored_notes.push((p, text));
        }
        for (p, text, born, modified) in d.canvases {
            if let Some(b) = born {
                v.set_born(p.clone(), b);
            }
            if let Some(m) = modified {
                v.set_modified(p.clone(), m);
            }
            v.put_canvas(p, text);
        }
        for f in d.folders {
            if !v.folders.contains(&f) {
                v.folders.push(f);
            }
        }
        v.folders.sort();
        let mut synced_overwrite: Option<(String, String)> = None;
        let mut purged_overwrite: Option<String> = None;
        if let Some((orig, prev)) = d.overwrite {
            match prev {
                Some(old_text) => {
                    self.disk_sync.record_unconditional_write(&orig, &old_text);
                    v.put(orig.clone(), old_text.clone());
                    synced_overwrite = Some((orig.clone(), old_text.clone()));
                    self.writer.send(Op::Write { root, rel: orig, text: old_text, expect_rev: None });
                }
                None => {
                    self.disk_sync.remove(&orig);
                    v.take(&orig);
                    v.remove_times(&orig);
                    purged_overwrite = Some(orig.clone());
                    self.tabs.retain(|t| t != &orig);
                    self.pinned.retain(|p| p != &orig);
                    if self.active.as_deref() == Some(orig.as_str()) {
                        self.active = None;
                    }
                    self.writer.send(Op::Delete { root, rel: orig });
                }
            }
        }
        for (p, text) in restored_notes {
            if crate::lock::is_locked(&text) {
                self.purge_note_editors(&p);
            } else {
                self.sync_note_text_across_views(&p, None, &text, None, false);
            }
        }
        if let Some((orig, old_text)) = synced_overwrite {
            self.sync_note_text_across_views(&orig, None, &old_text, None, false);
        }
        if let Some(orig) = purged_overwrite {
            self.purge_note_editors(&orig);
        }
        for (i, t) in d.tabs {
            let i = i.min(self.tabs.len());
            if !self.tabs.contains(&t) {
                self.tabs.insert(i, t);
            }
        }
        for (i, p) in d.pinned {
            let i = i.min(self.pinned.len());
            if !self.pinned.contains(&p) {
                self.pinned.insert(i, p);
            }
        }
        self.expanded.extend(d.expanded);
        self.rebuild_names_pub();
        self.invalidate_attachments();
        self.refresh_trash();
        match d.active {
            Some(a) if crate::canvas::is_canvas(&a) => self.open_canvas(&a, tx),
            Some(a) => self.open_file(&a, None, tx),
            None => self.persist_later(),
        }
        self.sync_after_save();
    }

    /// Active `4 s` inline draining-Undo row target in the sidebar vault tree (`P-MOT-05`):
    /// `(parent_folder, slot_index, display_name, started_at)`.
    pub fn sidebar_inline_undo(&self) -> Option<(&str, usize, &str, f64)> {
        let d = self.deleted.as_ref()?;
        if d.folder
            || d.moved.is_some()
            || !d.attachments.is_empty()
            || d.overwrite.is_some()
            || d.closed_tabs.is_some()
            || d.inline_expired
        {
            return None;
        }
        let (parent, slot) = d.inline_slot.as_ref()?;
        if self.now.get() - d.at >= crate::motion::INLINE_UNDO_SECS {
            return None;
        }
        Some((parent.as_str(), *slot, d.name.as_str(), d.at))
    }

    /// Ends the Undo offer when its time is up, or wakes then. Drives the `4 s` inline draining
    /// hairline (`P-MOT-05`) while the `6 s` Undo toast remains active. True when the UI changed.
    pub(crate) fn expire_deleted(&mut self, t: f64, tx: &mut Tx) -> bool {
        let Some(d) = &mut self.deleted else { return false };
        let mut changed = false;
        let has_inline = !d.folder
            && d.moved.is_none()
            && d.attachments.is_empty()
            && d.overwrite.is_none()
            && d.closed_tabs.is_none()
            && d.inline_slot.is_some()
            && !d.inline_expired;
        if has_inline {
            let inline_left = d.at + crate::motion::INLINE_UNDO_SECS - t;
            if inline_left <= 0.0 {
                d.inline_expired = true;
                changed = true;
            } else if crate::motion::reduced() {
                tx.wake_after(std::time::Duration::from_secs_f64(inline_left));
            } else {
                tx.wake_after(std::time::Duration::from_millis(33));
                changed = true;
            }
        }
        let left = d.at + UNDO_FOR - t;
        if left > 0.0 {
            tx.wake_after(std::time::Duration::from_secs_f64(left));
            return changed;
        }
        self.deleted = None;
        true
    }

    /// Moves a note to `.trash` in the folder, open or not.
    pub fn delete_path(&mut self, p: &str) {
        let was = self.active.clone();
        self.active = Some(p.to_string());
        self.delete_note();
        if was.as_deref() != Some(p) {
            // Undo leaves the shown note shown.
            if let Some(d) = &mut self.deleted {
                d.active = None;
            }
            self.active = was.filter(|a| self.files().contains_key(a) || self.canvases().contains_key(a));
        }
    }
}
