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

/// What a delete (or undoable move) changed in the open vault, so Undo can put it back: the notes'
/// texts, the folders, the open tabs and which one was shown. Deleted files wait in `.trash`.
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
    /// The tree of `notes`, by path, and `folders`, which names the empty ones too, with notes
    /// ordered alphabetically (`NoteSort::Name`).
    #[cfg(test)]
    pub fn tree<'a>(notes: impl IntoIterator<Item = &'a String>, folders: &[String]) -> Folder {
        let empty = std::collections::HashMap::new();
        Self::tree_sorted(notes, folders, crate::sidebar::NoteSort::Name, &empty, &empty)
    }

    /// The tree of `notes` and `folders`, keeping folders A–Z first and ordering notes within
    /// each folder according to `sort` (newest first for `Modified` / `Created`, A–Z tiebreaker).
    pub fn tree_sorted<'a>(
        notes: impl IntoIterator<Item = &'a String>,
        folders: &[String],
        sort: crate::sidebar::NoteSort,
        modified: &std::collections::HashMap<String, u128>,
        born: &std::collections::HashMap<String, u128>,
    ) -> Folder {
        use crate::sidebar::NoteSort;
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
            modified: &std::collections::HashMap<String, u128>,
            born: &std::collections::HashMap<String, u128>,
        ) -> Folder {
            let mut folders: Vec<Folder> = n
                .folders
                .into_iter()
                .map(|(name, child)| finish(child, md::join(&path, &name), sort, modified, born))
                .collect();
            folders.sort_by(|a, b| natural(a.name(), b.name()));
            let mut notes = n.notes;
            match sort {
                NoteSort::Name => notes.sort_by(|a, b| natural(md::base(a), md::base(b))),
                NoteSort::Modified => notes.sort_by(|a, b| {
                    modified
                        .get(b)
                        .copied()
                        .unwrap_or(0)
                        .cmp(&modified.get(a).copied().unwrap_or(0))
                        .then_with(|| natural(md::base(a), md::base(b)))
                }),
                NoteSort::Created => notes.sort_by(|a, b| {
                    born.get(b)
                        .copied()
                        .unwrap_or(0)
                        .cmp(&born.get(a).copied().unwrap_or(0))
                        .then_with(|| natural(md::base(a), md::base(b)))
                }),
            }
            let count = notes.len() + folders.iter().map(|f| f.count).sum::<usize>();
            Folder { path, folders, notes, count }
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
        finish(root, String::new(), sort, modified, born)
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

/// Whether `path` is a Quire-managed special folder (`Attachments`, `Canvases`, or inside one).
pub fn is_special_folder(path: &str) -> bool {
    for special in [crate::images::ATTACHMENTS, crate::canvas::CANVASES_DIR] {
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
    at: Option<(u64, u64, u64, Vec<String>, crate::sidebar::NoteSort, u64)>,
    root: std::rc::Rc<Folder>,
}

impl Tree {
    #[cfg(test)]
    pub fn of(&mut self, v: &crate::vault::Vault) -> std::rc::Rc<Folder> {
        self.of_sorted(v, crate::sidebar::NoteSort::Name)
    }

    pub fn of_sorted(&mut self, v: &crate::vault::Vault, sort: crate::sidebar::NoteSort) -> std::rc::Rc<Folder> {
        let time_gen = match sort {
            crate::sidebar::NoteSort::Name => 0,
            crate::sidebar::NoteSort::Modified => v.modified_gen(),
            crate::sidebar::NoteSort::Created => v.born_gen(),
        };
        let fresh = self.at.as_ref().is_some_and(|(id, paths, cpaths, folders, s, tg)| {
            *id == v.id()
                && *paths == v.paths()
                && *cpaths == v.canvas_paths()
                && *folders == v.folders
                && *s == sort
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
            self.root = std::rc::Rc::new(Folder::tree_sorted(v.files().keys(), folder_slice, sort, &v.modified, &v.born));
            self.at = Some((v.id(), v.paths(), v.canvas_paths(), v.folders.clone(), sort, time_gen));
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
        let mut rewritten = Vec::new();
        if update && !moved.is_empty() {
            let pairs: Vec<(String, String)> = moved.iter().map(|(f, t)| (md::strip_md(f).to_string(), md::strip_md(t).to_string())).collect();
            let changed: Vec<(String, String)> = v
                .files()
                .iter()
                .filter_map(|(p, t)| {
                    let mut cur = t.clone();
                    for (of, nf) in &pairs {
                        cur = md::rewrite_links(&cur, of, nf);
                    }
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
        for p in rewritten {
            let t = self.files().get(&p).cloned().unwrap_or_default();
            self.set_text(&p, t);
        }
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
        let Some(v) = &mut self.vault else { return };
        let root = v.path.clone();
        let text = v.take(from).unwrap_or_default();
        v.put(to.clone(), text);
        v.remap_times(from, &to);
        self.writer.send(Op::Rename { root, from: from.to_string(), to: to.clone() });
        // Links by note name still find it. Links that spell out the old folder follow it.
        let mut rewritten = Vec::new();
        let mut rewritten_prev = Vec::new();
        if update {
            let (old_full, new_full) = (md::strip_md(from).to_string(), md::strip_md(&to).to_string());
            if let Some(v) = &mut self.vault {
                let changed: Vec<(String, String, String)> = v.files().iter().filter_map(|(p, t)| {
                    let nt = md::rewrite_links(t, &old_full, &new_full);
                    (nt != *t).then(|| (p.clone(), t.clone(), nt))
                }).collect();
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
                        let over_canvas = s.is_canvas_tab()
                            && picked.as_ref().is_some_and(|p| p.path().contains("canvas-stage"));
                        if over_canvas {
                            s.canvas.drop_hover = Some([x, y]);
                            if let Some(dn) = &mut s.dragging {
                                dn.target = None;
                            }
                            return;
                        }
                        s.canvas.drop_hover = None;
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
                        self.canvas_drop_sidebar_note(&dn.path, pt, tx);
                    } else if self.is_canvas_tab() && {
                        let sr = self.canvas.stage_rect.get();
                        dn.x >= sr[0] && dn.x <= sr[0] + sr[2] && dn.y >= sr[1] && dn.y <= sr[1] + sr[3]
                    } {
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
                    if x >= sr[0] && x <= sr[0] + sr[2] && y >= sr[1] && y <= sr[1] + sr[3] {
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
                    let pt = over_canvas.or_else(|| {
                        (dn.x >= sr[0] && dn.x <= sr[0] + sr[2] && dn.y >= sr[1] && dn.y <= sr[1] + sr[3])
                            .then_some([dn.x, dn.y])
                    });
                    if let Some(pt) = pt {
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
            inline_slot: None,
            inline_expired: false,
        }
    }

    /// Undo for the last delete (or note move): restores from `.trash`, or reverses a note move.
    pub fn undo_delete(&mut self, tx: &mut Tx) {
        let Some(d) = self.deleted.take() else { return };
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
        if d.folder || d.moved.is_some() || !d.attachments.is_empty() || d.overwrite.is_some() || d.inline_expired {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_paths_name_their_folder() {
        assert_eq!(folder_at("root/body/sidebar/lists/vault/side-scroll/#0/tree/dir:Docs|Specs/#2"), Some("Docs/Specs".into()));
        assert_eq!(folder_at("root/body/sidebar/lists/vault/side-scroll/#0/tree/file:Journal|2026.md/#1"), Some("Journal".into()));
        assert_eq!(folder_at("root/body/sidebar/lists/vault/side-scroll/#0"), Some(String::new()), "the tree's empty space");
        assert_eq!(folder_at("root/body/sidebar/lists/vault/label-vault"), Some(String::new()), "the vault's label");
        assert_eq!(folder_at("root/body/sidebar/lists/shelf/shelf-scroll/#0/open-notes/tab:a.md"), None, "the shelf takes no drop");
        assert_eq!(folder_at("root/body/sidebar/side-top/search-box"), None, "nor the top bar");
        assert_eq!(folder_at("root/body/sidebar/results-scroll/#0/results"), None, "nor the results");
        assert_eq!(folder_at("root/body/sidebar/side-foot/foot-tags"), None, "nor the footer");
        assert_eq!(folder_at("root/body/sheet/doc-scroll"), None);
    }

    fn names(f: &Folder) -> (Vec<&str>, Vec<&str>) {
        (f.folders.iter().map(|f| f.name()).collect(), f.notes.iter().map(|n| md::base(n)).collect())
    }

    /// SB-52, SB-54: a folder counts the notes in its subfolders as well, an empty folder
    /// counts none, and each folder lists its subfolders first, then its notes, each by name
    /// ignoring case.
    #[test]
    fn counts_include_subfolders() {
        let notes: Vec<String> = ["b.md", "Zed/one.md", "apple.md", "Zed/Deep/er/two.md", "Zed/Deep/three.md", "alpha/x.md"].map(String::from).into();
        let root = Folder::tree(&notes, &["Empty".into(), "Zed/Deep".into()]);
        assert_eq!(root.count, 6, "the root counts every note");
        assert_eq!(names(&root), (vec!["alpha", "Empty", "Zed"], vec!["apple", "b"]), "folders first, then notes, ignoring case");
        let zed = &root.folders[2];
        assert_eq!((zed.path.as_str(), zed.count), ("Zed", 3), "Zed's one note and the two under it");
        assert_eq!(names(zed), (vec!["Deep"], vec!["one"]));
        assert_eq!((zed.folders[0].count, zed.folders[0].folders[0].path.as_str(), zed.folders[0].folders[0].count), (2, "Zed/Deep/er", 1));
        assert_eq!(root.folders[1].count, 0, "an empty folder counts none");
    }

    #[test]
    fn undo_reverses_note_move_and_link_rewrites() {
        let root = std::env::temp_dir().join(format!("quire-move-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Archive")).unwrap();
        std::fs::write(root.join("Beta.md"), "# Beta\n").unwrap();
        std::fs::write(root.join("Alpha.md"), "See [[Beta]].\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("Beta.md", None, tx);
            s.move_note("Beta.md", "Archive", tx);
            assert!(s.files().contains_key("Archive/Beta.md"));
            assert!(!s.files().contains_key("Beta.md"));
            assert_eq!(s.active.as_deref(), Some("Archive/Beta.md"));
            assert!(s.deleted.as_ref().and_then(|d| d.custom_msg.as_deref()).is_some_and(|m| m.contains("Moved Beta to Archive")));
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        assert!(root.join("Archive/Beta.md").is_file());
        assert!(!root.join("Beta.md").exists());

        rt.update(|s, tx| {
            s.undo_delete(tx);
            assert!(s.files().contains_key("Beta.md"));
            assert!(!s.files().contains_key("Archive/Beta.md"));
            assert_eq!(s.active.as_deref(), Some("Beta.md"));
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        assert!(root.join("Beta.md").is_file());
        assert!(!root.join("Archive/Beta.md").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The tree is built again when a note comes or goes or a folder is made, and not when a
    /// note's text changes, so typing never sorts the vault again.
    #[test]
    fn the_tree_follows_the_notes_not_their_text() {
        let mut v = crate::vault::Vault::for_tests([("a.md".to_string(), "A".to_string())].into());
        let mut tree = Tree::default();
        let first = tree.of(&v);
        assert_eq!(first.count, 1);
        v.put("a.md".into(), "A, edited".into());
        assert!(std::rc::Rc::ptr_eq(&first, &tree.of(&v)), "an edit keeps the tree");
        v.put("Box/b.md".into(), "B".into());
        assert_eq!((tree.of(&v).count, tree.of(&v).folders[0].count), (2, 1), "a new note counts at once");
        v.take("a.md");
        assert_eq!(tree.of(&v).count, 1, "a note taken out stops counting");
        v.folders.push("New".into());
        assert_eq!(tree.of(&v).folders.iter().map(|f| f.name()).collect::<Vec<_>>(), ["Box", "New"], "a new folder shows");
    }

    #[test]
    fn paths_split_into_folder_and_name() {
        assert_eq!(split_path("Drafts/Ideas/A: b"), ("Drafts/Ideas".into(), "A- b".into()));
        assert_eq!(split_path("../x"), (String::new(), "x".into()));
    }

    #[test]
    fn folder_rename_updates_paths_tabs_and_links() {
        let dir = std::env::temp_dir().join(format!("quire-folder-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Archive/Sub")).unwrap();
        std::fs::write(dir.join("Archive/Old.md"), "# Old").unwrap();
        std::fs::write(dir.join("Archive/Sub/Deep.md"), "# Deep").unwrap();
        std::fs::write(dir.join("Index.md"), "Link [[Archive/Old]] and [[Archive/Sub/Deep]]").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(dir.clone(), tx);
            s.open_file("Archive/Old.md", None, tx);
            s.expanded.insert("Archive".into());
            s.start_rename_folder("Archive", tx);
            if let Some(rf) = s.renaming_folder.as_mut() {
                rf.edit = TextEdit::new("Vaulted");
            }
            s.end_rename_folder(true, tx);
        });
        rt.update(|s, _| {
            assert_eq!(s.active.as_deref(), Some("Vaulted/Old.md"));
            assert!(s.files().contains_key("Vaulted/Old.md"));
            assert!(s.files().contains_key("Vaulted/Sub/Deep.md"));
            assert!(!s.files().contains_key("Archive/Old.md"));
            assert!(s.expanded.contains("Vaulted"));
            assert_eq!(
                s.files().get("Index.md").map(String::as_str),
                Some("Link [[Vaulted/Old]] and [[Vaulted/Sub/Deep]]")
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-SIDE-03: `Folder::tree_sorted` keeps folders A–Z first and orders notes inside each
    /// folder by `Name`, `Modified`, or `Created` (newest first, A–Z tiebreaker); `Tree` only
    /// invalidates on timestamp updates relevant to the active sort mode.
    #[test]
    fn tree_sorted_orders_by_name_modified_and_created_with_az_tiebreaker() {
        use crate::sidebar::NoteSort;
        let mut v = crate::vault::Vault::for_tests(
            [
                ("Charlie.md".into(), "C".into()),
                ("Alpha.md".into(), "A".into()),
                ("Bravo.md".into(), "B".into()),
                ("Docs/Zeta.md".into(), "Z".into()),
                ("Docs/Beta.md".into(), "D".into()),
            ]
            .into(),
        );
        v.folders = vec!["Docs".into(), "Archive".into()];
        // Modified: Bravo newest (300), Alpha & Charlie tied (100 -> A-Z tiebreaker).
        v.set_modified("Alpha.md", 100);
        v.set_modified("Bravo.md", 300);
        v.set_modified("Charlie.md", 100);
        v.set_modified("Docs/Zeta.md", 500);
        v.set_modified("Docs/Beta.md", 200);
        // Created: Charlie newest (900), Alpha (600), Bravo (300).
        v.set_born("Charlie.md", 900);
        v.set_born("Alpha.md", 600);
        v.set_born("Bravo.md", 300);
        v.set_born("Docs/Beta.md", 800);
        v.set_born("Docs/Zeta.md", 100);

        let mut tree = Tree::default();
        let by_name = tree.of_sorted(&v, NoteSort::Name);
        assert_eq!(names(&by_name), (vec!["Archive", "Docs"], vec!["Alpha", "Bravo", "Charlie"]));
        assert_eq!(names(&by_name.folders[1]), (vec![], vec!["Beta", "Zeta"]));
        // Updating modified in Name mode does not invalidate the cached tree.
        v.set_modified("Alpha.md", 100);
        assert!(std::rc::Rc::ptr_eq(&by_name, &tree.of_sorted(&v, NoteSort::Name)));

        let by_mod = tree.of_sorted(&v, NoteSort::Modified);
        assert_eq!(names(&by_mod), (vec!["Archive", "Docs"], vec!["Bravo", "Alpha", "Charlie"]));
        assert_eq!(names(&by_mod.folders[1]), (vec![], vec!["Zeta", "Beta"]));

        // Bumping Charlie's modified time moves it to the top immediately.
        v.set_modified("Charlie.md", 999);
        let by_mod2 = tree.of_sorted(&v, NoteSort::Modified);
        assert_eq!(names(&by_mod2).1, vec!["Charlie", "Bravo", "Alpha"]);

        let by_created = tree.of_sorted(&v, NoteSort::Created);
        assert_eq!(names(&by_created), (vec!["Archive", "Docs"], vec!["Charlie", "Alpha", "Bravo"]));
        assert_eq!(names(&by_created.folders[1]), (vec![], vec!["Beta", "Zeta"]));
    }

    /// P-SIDE-03: pinned note paths follow rename, move, folder rename, delete, and undo cleanly,
    /// and stale paths are dropped when reading `pinned_notes()`.
    #[test]
    fn pinned_notes_follow_rename_move_delete_and_undo() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-pinned-life-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("notes");
        std::fs::create_dir_all(root.join("Work")).unwrap();
        std::fs::write(root.join("Index.md"), "# Index\n").unwrap();
        std::fs::write(root.join("Daily.md"), "# Daily\n").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.toggle_pin("Index.md");
            s.toggle_pin("Daily.md");
            assert_eq!(s.pinned_notes(), vec!["Index.md", "Daily.md"]);

            // Rename active note -> pinned entry remaps in place.
            s.open_file("Index.md", None, tx);
            s.start_rename(tx);
            if let Some(e) = s.renaming.as_mut() {
                *e = TextEdit::new("Home");
            }
            s.commit_rename_inline();
            assert_eq!(s.pinned_notes(), vec!["Home.md", "Daily.md"]);

            // Move note into folder -> pinned entry remaps; undo move restores original path.
            s.move_note("Home.md", "Work", tx);
            assert_eq!(s.pinned_notes(), vec!["Work/Home.md", "Daily.md"]);
            s.undo_delete(tx);
            let _ = s.writer.barrier().recv();
            assert_eq!(s.pinned_notes(), vec!["Home.md", "Daily.md"]);

            // Move again + rename folder -> pinned entry follows folder rename.
            s.move_note("Home.md", "Work", tx);
            s.start_rename_folder("Work", tx);
            if let Some(rf) = s.renaming_folder.as_mut() {
                rf.edit = TextEdit::new("Projects");
            }
            s.end_rename_folder(true, tx);
            assert_eq!(s.pinned_notes(), vec!["Projects/Home.md", "Daily.md"]);

            // Delete pinned note -> removed; Undo restores it at its original index.
            s.delete_path("Projects/Home.md");
            assert_eq!(s.pinned_notes(), vec!["Daily.md"]);
            s.undo_delete(tx);
            assert_eq!(s.pinned_notes(), vec!["Projects/Home.md", "Daily.md"]);

            // Stale path in `pinned` is ignored by `pinned_notes()`.
            s.pinned.push("Ghost.md".into());
            assert_eq!(s.pinned_notes(), vec!["Projects/Home.md", "Daily.md"]);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-MOT-05: deleting a note records its exact tree slot for the `4 s` inline draining-Undo
    /// row, expires the inline row at `4 s` while keeping the `6 s` Undo toast alive, and clears
    /// both immediately when undone.
    #[test]
    fn inline_undo_row_expires_at_4s_while_toast_stays_6s() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-side-inline-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("notes");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Alpha.md"), "# Alpha\n").unwrap();
        std::fs::write(root.join("Beta.md"), "# Beta\n").unwrap();
        std::fs::write(root.join("Gamma.md"), "# Gamma\n").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.poll(1.0, tx);
            s.delete_path("Beta.md");
            let slot = s.sidebar_inline_undo().expect("inline undo row active right after delete");
            assert_eq!((slot.0, slot.1, slot.2), ("", 1, "Beta"));
            assert!(s.deleted.is_some());
        });
        rt.update(|s, tx| {
            // Still active at +2.0 s (t = 3.0).
            s.poll(3.0, tx);
            assert!(s.sidebar_inline_undo().is_some());
            assert!(s.deleted.is_some());

            // Inline row expires at +4.0 s (t = 5.0), while the 6 s Undo toast remains until t = 7.0.
            s.poll(5.05, tx);
            assert!(s.sidebar_inline_undo().is_none(), "inline undo row expires at 4 s");
            assert!(s.deleted.is_some(), "6 s Undo toast remains active after inline row expires");

            // Toast expires at +6.0 s (t = 7.0).
            s.poll(7.05, tx);
            assert!(s.deleted.is_none(), "6 s Undo toast expires at 6 s");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn special_folder_predicate_matches_exact_and_nested_only() {
        assert!(is_special_folder("Attachments"));
        assert!(is_special_folder("Attachments/2026"));
        assert!(is_special_folder("Canvases"));
        assert!(is_special_folder("Canvases/Archive"));
        assert!(!is_special_folder(""));
        assert!(!is_special_folder("AttachmentsExtra"));
        assert!(!is_special_folder("Canvases2"));
        assert!(!is_special_folder("Notes/Attachments"));
        assert!(!is_special_folder("Notes/Canvases"));
    }

    #[test]
    fn new_note_on_attachments_or_canvas_creates_in_vault_root_and_canvases_shows_in_notes_tree() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "quire-special-folders-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("notes");
        std::fs::create_dir_all(root.join("Attachments")).unwrap();
        std::fs::create_dir_all(root.join("Canvases")).unwrap();
        std::fs::write(root.join("Home.md"), "# Home\n").unwrap();
        std::fs::write(root.join("Attachments/pic.png"), b"img").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let mut rt = rune::Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.persist.left_open = true;
            s.open_attachments(tx);
        });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }

        // Empty `Canvases/` folder renders inside Notes with its icon, no standalone section, and no footer button.
        assert!(rt.find("dir:Canvases").is_some(), "Canvases folder renders in Notes tree even when empty");
        assert!(rt.find("folder-canvases").is_some(), "Canvases folder renders canvas icon");
        assert!(rt.find("canvases-section").is_none(), "separate CANVASES section is removed");
        assert_eq!(rt.state.tree_stop().as_deref(), Some("dir:Attachments"));

        // Creating a new note while on Attachments tab writes to vault root, never Attachments/.
        rt.update(|s, tx| {
            s.new_note(Some("FromAtt"), tx);
        });
        assert_eq!(rt.state.active.as_deref(), Some("FromAtt.md"));
        assert!(!rt.state.files().contains_key("Attachments/FromAtt.md"));

        // Explicit special folder arguments also fall back to vault root.
        rt.update(|s, tx| {
            s.new_note_in(Some("Attachments"), Some("ExplicitAtt"), tx);
            s.new_note_in(Some("Canvases"), Some("ExplicitCanv"), tx);
        });
        assert!(rt.state.files().contains_key("ExplicitAtt.md"));
        assert!(rt.state.files().contains_key("ExplicitCanv.md"));

        // Clicking the + button (`new-canvas`) on `dir:Canvases` creates a canvas and lists it under `Canvases`.
        let (cx, cy) = rt.find("dir:Canvases").expect("dir:Canvases");
        rt.pointer_move(cx, cy);
        rt.frame(1.0 / 60.0);
        let (px, py) = rt.find("new-canvas").expect("new-canvas + button on Canvases folder");
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.active.as_deref(), Some("Canvases/Untitled.canvas"));
        assert!(rt.state.expanded.contains("Canvases"), "creating a canvas expands Canvases folder");
        assert!(rt.find("canvas:Canvases|Untitled.canvas").is_some(), "new canvas appears under Canvases folder");
        assert_eq!(rt.state.tree_stop().as_deref(), Some("canvas:Canvases|Untitled.canvas"));

        // Creating a new note while on a canvas tab writes to vault root, never Canvases/.
        rt.update(|s, tx| {
            s.cancel_rename(tx);
            s.new_note(Some("FromCanvas"), tx);
        });
        assert_eq!(rt.state.active.as_deref(), Some("FromCanvas.md"));
        assert!(!rt.state.files().contains_key("Canvases/FromCanvas.md"));

        // Special folders ignore rename and delete requests.
        rt.update(|s, tx| {
            s.start_rename_folder("Canvases", tx);
            assert!(s.renaming_folder.is_none());
            s.start_rename_folder("Attachments", tx);
            assert!(s.renaming_folder.is_none());
            s.ask_delete_folder("Canvases", (100.0, 100.0), tx);
            s.ask_delete_folder("Attachments", (100.0, 100.0), tx);
            assert!(s.vault.as_ref().unwrap().folders.iter().any(|f| f == "Canvases"));
            assert!(s.vault.as_ref().unwrap().folders.iter().any(|f| f == "Attachments"));
        });

        // Right-clicking `dir:Canvases` offers only `New canvas`.
        rt.update(|s, tx| {
            s.open_menu(crate::layer::MenuOf::Tree(MenuOn::Folder("Canvases".into())), (40.0, 120.0), tx);
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("menu-new-canvas").is_some(), "Canvases context menu offers New canvas");
        assert!(rt.find("menu-rename-folder").is_none(), "Canvases context menu omits Rename folder");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
