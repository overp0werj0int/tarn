//! Trash special folder gallery state, cached Canvas-style card previews, find matching, and
//! keyboard navigation (`TabKind::Trash`, `FolderLayout::Trash`).
//!
//! Pure Layer 0 / state module with zero `crate::ui::` imports so `lint.py` lower-triangular
//! boundaries stay intact.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::rc::Rc;

use rune::{Key, KeyEvent, Mods, Tx};

use crate::app::{App, TabKind};
use crate::blocks::Doc;
use crate::canvas_app::NestedMiniRect;
use crate::folders::{MenuOn, TRASH_DIR};
use crate::layer::MenuOf;
use crate::md;
use crate::vault::TrashEntry;

/// Canonical tab identifier for the vault's Trash special folder tab in `App::tabs` and `Session`.
pub const TRASH_TAB: &str = ".trash/";

/// Maximum bytes read from a trashed Markdown note to render its Canvas-style preview card.
const MAX_NOTE_PREVIEW_BYTES: usize = 8 * 1024;
/// Maximum bytes read from a trashed `.canvas` file to render its miniature layout preview.
const MAX_CANVAS_PREVIEW_BYTES: usize = 128 * 1024;

/// Cached visual preview payload for one item inside `<vault>/.trash/`.
#[derive(Clone, Debug)]
pub enum TrashCardPreview {
    /// Unlocked Markdown note parsed into Tarn's real preview blocks.
    Markdown(Rc<Doc>),
    /// Encrypted Markdown note (never exposes ciphertext).
    Locked,
    /// Trashed `.canvas` file miniature rectangles.
    Canvas(Vec<NestedMiniRect>),
    /// Trashed image file (thumbnail decoded lazily via `App::images`).
    Image,
    /// Trashed directory with summary counts.
    Folder { notes: usize, items: usize },
    /// Any other trashed file with its uppercase extension badge.
    File { ext: String },
}

/// Persistent Trash Gallery Tab UI and preview-cache state stored on `App`.
pub struct TrashState {
    /// Selected trashed item by entry filename inside `.trash/` (`TrashEntry::name`).
    pub selected: Option<String>,
    /// Most recent responsive grid column count written by `ui::trash::gallery`.
    pub grid_cols: Cell<usize>,
    /// Cached parsed previews keyed by `(vault_id, entry.name, entry.deleted_at)` so scrolling
    /// and hovering perform zero disk I/O.
    preview_cache: RefCell<HashMap<(u64, String, u128), Rc<TrashCardPreview>>>,
}

impl Default for TrashState {
    fn default() -> Self {
        Self {
            selected: None,
            grid_cols: Cell::new(1),
            preview_cache: RefCell::new(HashMap::new()),
        }
    }
}

impl TrashState {
    /// Clears selection and cached previews when switching vaults.
    pub fn reset(&mut self) {
        self.selected = None;
        self.preview_cache.borrow_mut().clear();
    }

    /// Drops cached previews (for example after trash contents change).
    pub fn invalidate(&mut self) {
        self.preview_cache.borrow_mut().clear();
    }

    /// Returns the cached card preview for `entry`, reading from `<vault>/.trash/` at most once
    /// per `(vault_id, entry.name, entry.deleted_at)`.
    pub fn preview(&self, vault: &crate::vault::Vault, entry: &TrashEntry) -> Rc<TrashCardPreview> {
        let key = (vault.id(), entry.name.clone(), entry.deleted_at);
        if let Some(hit) = self.preview_cache.borrow().get(&key) {
            return hit.clone();
        }
        let path = vault.path.join(TRASH_DIR).join(&entry.name);
        let built = Rc::new(build_card_preview(&path, entry));
        let mut cache = self.preview_cache.borrow_mut();
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(key, built.clone());
        built
    }
}

/// Element key for a Trash gallery card (`trash:<entry.name>`).
pub fn tile_key(name: &str) -> String {
    crate::folders::row_key("trash", name)
}

/// Element key for a Trash card's preview frame.
pub fn card_preview_key(name: &str) -> String {
    crate::folders::row_key("trash-preview", name)
}

/// Element key for a Trash card's hover mini-bar.
pub fn minibar_key(name: &str) -> String {
    crate::folders::row_key("trash-minibar", name)
}

/// Element key for a Trash card's hover Restore button.
pub fn restore_btn_key(name: &str) -> String {
    crate::folders::row_key("trash-restore", name)
}

/// Element key for a Trash card's hover Delete button.
pub fn delete_btn_key(name: &str) -> String {
    crate::folders::row_key("trash-delete", name)
}

/// Human-readable title for a trashed note, canvas, folder, or attachment.
pub fn display_name(entry: &TrashEntry) -> String {
    if entry.is_dir {
        entry.original_rel.rsplit('/').next().unwrap_or(&entry.name).to_string()
    } else if crate::canvas::is_canvas(&entry.original_rel) {
        crate::canvas::canvas_name(&entry.original_rel).to_string()
    } else if entry.original_rel.to_lowercase().ends_with(".md") {
        md::base(&entry.original_rel).to_string()
    } else {
        entry.original_rel.rsplit('/').next().unwrap_or(&entry.name).to_string()
    }
}

/// Original vault folder path formatted with `" / "`, or empty string for root-level entries.
pub fn original_folder(entry: &TrashEntry) -> String {
    let dir = md::dir(&entry.original_rel);
    if dir.is_empty() {
        String::new()
    } else {
        dir.replace('/', " / ")
    }
}

/// Quiet relative age label for a trashed entry (e.g. `"Just now"`, `"5m ago"`, `"2d ago"`).
pub fn format_deleted_age(deleted_at_ns: u128, now_ns: u128) -> String {
    if deleted_at_ns == 0 || now_ns <= deleted_at_ns {
        return "Just now".to_string();
    }
    let secs = (now_ns - deleted_at_ns) / 1_000_000_000;
    if secs < 60 {
        "Just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

fn read_prefix_utf8(path: &Path, max_bytes: usize) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(max_bytes.min(4096));
    (&mut f).take(max_bytes as u64).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    Some(text.replace("\r\n", "\n"))
}

fn count_dir_items(dir: &Path) -> (usize, usize) {
    let mut notes = 0usize;
    let mut items = 0usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&cur) else { continue };
        for ent in rd.flatten() {
            if items >= 500 {
                return (notes, items);
            }
            let fname = ent.file_name().to_string_lossy().into_owned();
            if fname.starts_with('.') {
                continue;
            }
            let Ok(ft) = ent.file_type() else { continue };
            if ft.is_dir() {
                stack.push(ent.path());
            } else if ft.is_file() {
                items += 1;
                if fname.to_lowercase().ends_with(".md") {
                    notes += 1;
                }
            }
        }
    }
    (notes, items)
}

fn build_card_preview(path: &Path, entry: &TrashEntry) -> TrashCardPreview {
    if entry.is_dir {
        let (notes, items) = count_dir_items(path);
        return TrashCardPreview::Folder { notes, items };
    }
    if md::is_image(&entry.original_rel) || md::is_image(&entry.name) {
        return TrashCardPreview::Image;
    }
    if crate::canvas::is_canvas(&entry.original_rel) || crate::canvas::is_canvas(&entry.name) {
        let rects = read_prefix_utf8(path, MAX_CANVAS_PREVIEW_BYTES)
            .and_then(|raw| crate::canvas::parse(&raw).ok())
            .map(|doc| {
                doc.nodes
                    .into_iter()
                    .map(|sn| NestedMiniRect {
                        rect: [sn.x as f32, sn.y as f32, sn.width as f32, sn.height as f32],
                        is_group: sn.kind == "group",
                        sticky_color: (sn.prop_bool("sticky") == Some(true))
                            .then(|| sn.prop_str("color").unwrap_or("sand").to_string()),
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        return TrashCardPreview::Canvas(rects);
    }
    if entry.original_rel.to_lowercase().ends_with(".md") || entry.name.to_lowercase().ends_with(".md") {
        let Some(raw) = read_prefix_utf8(path, MAX_NOTE_PREVIEW_BYTES) else {
            return TrashCardPreview::Markdown(Rc::new(crate::blocks::build("")));
        };
        if crate::lock::is_locked(&raw) {
            return TrashCardPreview::Locked;
        }
        return TrashCardPreview::Markdown(Rc::new(crate::blocks::build(&raw)));
    }
    let ext = Path::new(&entry.original_rel)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("FILE")
        .to_ascii_uppercase();
    TrashCardPreview::File { ext }
}

impl App {
    /// True when the Trash special folder tab (`TabKind::Trash`) is active.
    pub fn is_trash_tab(&self) -> bool {
        matches!(self.active_tab_kind(), Some(TabKind::Trash))
    }

    /// Returns the cached Canvas-style card preview for `entry` in the open vault.
    pub fn trash_card_preview(&self, entry: &TrashEntry) -> Rc<TrashCardPreview> {
        match &self.vault {
            Some(v) if v.scope == crate::vault::Scope::Folder => self.trash.preview(v, entry),
            _ => Rc::new(TrashCardPreview::File { ext: "FILE".to_string() }),
        }
    }

    /// Keeps `trash.selected` pointing at an existing trashed entry when Trash is non-empty.
    pub(crate) fn trash_sync_selection(&mut self) {
        let keep = self
            .trash
            .selected
            .as_deref()
            .is_some_and(|sel| self.trash_entries.iter().any(|e| e.name == sel));
        if !keep {
            self.trash.selected = self.trash_entries.first().map(|e| e.name.clone());
        }
    }

    /// Opens or focuses the Trash special folder tab (`TabKind::Trash`).
    pub fn open_trash(&mut self, tx: &mut Tx) {
        crate::motion::land_if_keyed(tx);
        if self.refuse_in_note_mode() || self.vault.is_none() {
            return;
        }
        let old_idx = self.active.as_ref().and_then(|a| self.tabs.iter().position(|t| t == a));
        if !self.tabs.iter().any(|t| t == TRASH_TAB) {
            self.tabs.push(TRASH_TAB.to_string());
            self.reorder = None;
        }
        let new_idx = self.tabs.iter().position(|t| t == TRASH_TAB);
        let changed = self.active.as_deref() != Some(TRASH_TAB);
        self.active = Some(TRASH_TAB.to_string());
        if changed {
            self.conflict_diff = None;
            self.cancel_unlock_job();
            self.hide_find(tx);
            let dir = match (old_idx, new_idx) {
                (Some(a), Some(b)) if b < a => -1,
                (Some(_), _) => 1,
                (None, _) => 0,
            };
            self.bump_tab(dir);
        }
        self.renaming = None;
        self.refresh_trash();
        self.trash_sync_selection();
        self.keys_to_note(tx);
        self.reconcile_tab_bar();
        self.persist_later();
    }

    /// Selects a card in the Trash gallery.
    pub fn trash_select(&mut self, name: &str, tx: &mut Tx) {
        self.trash.selected = Some(name.to_string());
        self.keys_to_note(tx);
    }

    /// Selects a Trash card and opens its right-click context menu (`Restore`, `Show in folder`, `Delete`) at `pos`.
    pub fn open_trash_item_menu(&mut self, name: &str, pos: (f32, f32), tx: &mut Tx) {
        self.trash.selected = Some(name.to_string());
        self.open_menu(MenuOf::Tree(MenuOn::TrashItem(name.to_string())), pos, tx);
    }

    /// Builds the `file://` URL of a trashed item's containing folder (`<vault>/.trash`) for
    /// `Show in folder`.
    pub fn trash_reveal_url(&self, name: &str) -> Option<String> {
        let root = self.vault.as_ref().map(|v| &v.path)?;
        let abs = root.join(TRASH_DIR).join(name);
        let dir = abs.parent().unwrap_or(root);
        Some(format!("file://{}", dir.display()))
    }

    /// Opens the trashed item's containing folder in the system file manager.
    pub fn trash_reveal_in_folder(&mut self, name: &str, tx: &mut Tx) {
        let Some(url) = self.trash_reveal_url(name) else { return };
        if let Err(e) = tx.open_url(&url) {
            self.notice = Some(format!("Could not open {url}: {e}"));
        }
    }

    /// Matching Trash entry names for the active Find query (`Ctrl+F`).
    pub fn trash_hits(&self) -> Vec<String> {
        let Ok(Some(matcher)) = self.find_matcher() else {
            return Vec::new();
        };
        self.trash_entries
            .iter()
            .filter(|e| {
                let title = display_name(e);
                !matcher.find_ranges(&title).is_empty()
                    || !matcher.find_ranges(&e.original_rel).is_empty()
                    || !matcher.find_ranges(&e.snippet).is_empty()
            })
            .map(|e| e.name.clone())
            .collect()
    }

    pub(crate) fn trash_first_hit(&self, hits: &[String]) -> usize {
        let Some(sel) = self.trash.selected.as_deref() else {
            return 0;
        };
        let Some(sel_pos) = self.trash_entries.iter().position(|e| e.name == sel) else {
            return 0;
        };
        hits.iter()
            .position(|h| {
                self.trash_entries
                    .iter()
                    .position(|e| &e.name == h)
                    .is_some_and(|p| p >= sel_pos)
            })
            .unwrap_or(0)
    }

    pub(crate) fn trash_show_hit(&mut self, tx: &mut Tx) {
        let hits = self.trash_hits();
        if let Some(name) = hits.get(self.reader.find.cur).cloned() {
            self.trash.selected = Some(name.clone());
            tx.scroll_into_view_in("trash-scroll", tile_key(&name));
        }
    }

    /// Keyboard navigation in the Trash gallery grid: arrow keys, Home/End, and Shift+F10 menu.
    pub fn trash_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.trash_entries.is_empty() {
            return false;
        }
        let n = self.trash_entries.len();
        let cur = self
            .trash
            .selected
            .as_deref()
            .and_then(|sel| self.trash_entries.iter().position(|e| e.name == sel))
            .unwrap_or(0);
        let cols = self.trash.grid_cols.get().max(1);

        if ev.mods == Mods::SHIFT && matches!(ev.key, Key::Function(10)) {
            let name = self.trash_entries[cur].name.clone();
            let pos = (self.view_w.get() * 0.5, 160.0);
            self.open_trash_item_menu(&name, pos, tx);
            return true;
        }
        if ev.mods != Mods::default() {
            return false;
        }
        let next = match ev.key {
            Key::Right => (cur + 1).min(n - 1),
            Key::Left => cur.saturating_sub(1),
            Key::Down => (cur + cols).min(n - 1),
            Key::Up => cur.saturating_sub(cols),
            Key::Home => 0,
            Key::End => n - 1,
            _ => return false,
        };
        let name = self.trash_entries[next].name.clone();
        self.trash.selected = Some(name.clone());
        tx.scroll_into_view_in("trash-scroll", tile_key(&name));
        true
    }
}
