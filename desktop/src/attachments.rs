//! Vault attachments gallery model: scanning `Attachments/`, indexing live + `.trash/` note
//! backlinks with line numbers and Markdown excerpts, lightweight image header & EXIF metadata,
//! filtering, sorting, middle-elision, quiet `Unlinked` badges, trash-safe cleanup sweep, and
//! Gallery Tab + Inspector state (`P-ATT-01`, `P-ATT-02`, `P-ATT-03`).
//!
//! Pure Layer 0 / state module with zero `crate::ui::` imports so `arch_tests` lower-triangular
//! boundaries stay intact.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods, Tx};

use crate::app::{App, Screen, TabKind};
use crate::images::ATTACHMENTS;
use crate::md;
use crate::vault::Op;

/// Canonical tab identifier for the vault's Attachments Gallery Tab in `App::tabs` and `Session`.
pub const ATTACHMENTS_TAB: &str = "Attachments/";

/// Active filter pill in the Gallery Tab top bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AttachmentFilter {
    #[default]
    All,
    Images,
    Files,
    Unlinked,
}

impl AttachmentFilter {
    pub const fn key(self) -> &'static str {
        match self {
            AttachmentFilter::All => "att-filter-all",
            AttachmentFilter::Images => "att-filter-images",
            AttachmentFilter::Files => "att-filter-files",
            AttachmentFilter::Unlinked => "att-filter-unlinked",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            AttachmentFilter::All => "All",
            AttachmentFilter::Images => "Images",
            AttachmentFilter::Files => "Files",
            AttachmentFilter::Unlinked => "Unlinked",
        }
    }
}

/// Active sort order in the Gallery Tab top bar sort dropdown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AttachmentSort {
    #[default]
    Name,
    Modified,
    Size,
}

impl AttachmentSort {
    pub const fn key(self) -> &'static str {
        match self {
            AttachmentSort::Name => "att-sort-name",
            AttachmentSort::Modified => "att-sort-modified",
            AttachmentSort::Size => "att-sort-size",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            AttachmentSort::Name => "Name",
            AttachmentSort::Modified => "Modified",
            AttachmentSort::Size => "Size",
        }
    }
}

/// Raw on-disk metadata for one file under `Attachments/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedAttachment {
    /// Vault-relative path, `/`-separated (e.g. `"Attachments/photo.png"`).
    pub rel: String,
    /// Path relative to `Attachments/` (filename for top-level files).
    pub name: String,
    /// Lowercased file extension without leading dot, or empty string.
    pub ext: String,
    /// Whether `md::is_image(&rel)` holds.
    pub is_image: bool,
    /// Size in bytes.
    pub size: u64,
    /// Last modification timestamp in nanoseconds since UNIX_EPOCH.
    pub modified_ns: u128,
}

/// One backlink from an unlocked vault note to an attachment.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AttachmentBacklink {
    /// Vault-relative path of the linking note (e.g. `"Docs/Sub.md"`).
    pub note_path: String,
    /// 0-based line number of the first reference to this attachment in `note_path`.
    pub line: usize,
    /// Total number of references to this attachment in `note_path`.
    pub count: usize,
    /// 1-line surrounding Markdown excerpt showing where the attachment is referenced.
    pub excerpt: String,
}

/// Cached pixel dimensions and optional EXIF metadata read from an image file header.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct AttachmentDetails {
    pub dimensions: Option<(u32, u32)>,
    pub exif_camera: Option<String>,
    pub exif_date: Option<String>,
}

/// One attachment item enriched with its linking notes across the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentItem {
    /// Vault-relative path, `/`-separated (e.g. `"Attachments/photo.png"`).
    pub rel: String,
    /// Display name relative to `Attachments/` (filename for top-level files).
    pub name: String,
    /// Lowercased extension without leading dot, or empty string.
    pub ext: String,
    /// Whether this file is a supported raster/vector image.
    pub is_image: bool,
    /// Size in bytes.
    pub size: u64,
    /// Last modification timestamp in nanoseconds since UNIX_EPOCH.
    pub modified_ns: u128,
    /// Unlocked live notes linking to or embedding this file, sorted cleanly by path.
    pub backlinks: Vec<AttachmentBacklink>,
    /// Number of unlocked `.md` notes inside `.trash/` that still reference this file (`P-ATT-03`).
    /// Never zero when a trashed note links here, so trashed references are never flagged Unlinked
    /// or removed by unused-attachment cleanup sweeps.
    pub trash_refs: usize,
}

impl AttachmentItem {
    pub fn from_scanned(
        s: &ScannedAttachment,
        backlinks: Vec<AttachmentBacklink>,
        trash_refs: usize,
    ) -> Self {
        Self {
            rel: s.rel.clone(),
            name: s.name.clone(),
            ext: s.ext.clone(),
            is_image: s.is_image,
            size: s.size,
            modified_ns: s.modified_ns,
            backlinks,
            trash_refs,
        }
    }

    pub fn is_unlinked(&self) -> bool {
        self.backlinks.is_empty() && self.trash_refs == 0
    }
}

/// Complete cached attachment inventory for the open vault.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttachmentsInventory {
    pub items: Vec<AttachmentItem>,
    pub unlinked_count: usize,
    pub unlinked_bytes: u64,
    pub total_bytes: u64,
}

impl AttachmentsInventory {
    pub fn from_items(items: Vec<AttachmentItem>) -> Self {
        let mut unlinked_count = 0usize;
        let mut unlinked_bytes = 0u64;
        let mut total_bytes = 0u64;
        for i in &items {
            total_bytes += i.size;
            if i.is_unlinked() {
                unlinked_count += 1;
                unlinked_bytes += i.size;
            }
        }
        Self { items, unlinked_count, unlinked_bytes, total_bytes }
    }
}

/// Persistent Gallery Tab UI and cache state stored on `App`.
pub struct AttachmentsState {
    pub filter: AttachmentFilter,
    pub sort: AttachmentSort,
    /// Selected attachment by vault-relative path (`"Attachments/..."`).
    pub selected: Option<String>,
    /// Whether the `236 pt` right inspector panel is open when docked on the Gallery Tab (`P-ATT-02`).
    pub inspector_open: bool,
    /// Most recent responsive grid column count written by `ui::attachments::gallery`.
    pub grid_cols: Cell<usize>,
    /// Monotonic counter bumped whenever files inside `Attachments/` or `.trash/` change.
    pub scan_gen: u64,
    /// Last pointer click `(rel, app_time)` for double-click activation.
    pub last_click: Option<(String, f64)>,
    /// When the 2-step `ArmedDestructive` cleanup confirmation was armed (`P-ATT-03`, lapses after
    /// `ARMED_LAPSE_SECS`).
    pub clean_armed_at: Option<Instant>,
    /// Cached raw directory scan + `.trash/` reference counts keyed by `(vault_id, scan_gen)`.
    raw_cache: RefCell<Option<(u64, u64, Vec<ScannedAttachment>, HashMap<String, usize>)>>,
    /// Cached full inventory with backlinks keyed by `(vault_id, vault_writes, scan_gen)`.
    inv_cache: RefCell<Option<(u64, u64, u64, Rc<AttachmentsInventory>)>>,
    /// Cached image header / EXIF metadata keyed by `(vault_id, rel, modified_ns)` so rendering
    /// frames performs zero disk I/O.
    details_cache: RefCell<HashMap<(u64, String, u128), AttachmentDetails>>,
}

impl Default for AttachmentsState {
    fn default() -> Self {
        Self {
            filter: AttachmentFilter::All,
            sort: AttachmentSort::Name,
            selected: None,
            inspector_open: true,
            grid_cols: Cell::new(1),
            scan_gen: 0,
            last_click: None,
            clean_armed_at: None,
            raw_cache: RefCell::new(None),
            inv_cache: RefCell::new(None),
            details_cache: RefCell::new(HashMap::new()),
        }
    }
}

impl AttachmentsState {
    /// Clears selection, armed state, and caches when switching vaults.
    pub fn reset(&mut self) {
        self.filter = AttachmentFilter::All;
        self.sort = AttachmentSort::Name;
        self.selected = None;
        self.last_click = None;
        self.clean_armed_at = None;
        self.scan_gen = self.scan_gen.wrapping_add(1);
        *self.raw_cache.borrow_mut() = None;
        *self.inv_cache.borrow_mut() = None;
        self.details_cache.borrow_mut().clear();
    }

    /// True while the 2-step cleanup confirmation is currently armed within `ARMED_LAPSE_SECS`.
    pub fn clean_armed(&self) -> bool {
        let lapse = Duration::from_secs(crate::motion::ARMED_LAPSE_SECS);
        self.clean_armed_at.is_some_and(|t| t.elapsed() < lapse)
    }

    /// Disarms any pending 2-step unused-attachments cleanup confirmation.
    pub fn disarm_clean(&mut self) {
        self.clean_armed_at = None;
    }

    /// Marks the on-disk `Attachments/` and `.trash/` scans stale so the next access rescans disk.
    pub fn invalidate(&mut self) {
        self.scan_gen = self.scan_gen.wrapping_add(1);
        *self.raw_cache.borrow_mut() = None;
        *self.inv_cache.borrow_mut() = None;
        self.details_cache.borrow_mut().clear();
    }

    /// Optimistically removes `rel` from cached lists so UI updates immediately while `Writer`
    /// moves the file to `.trash/` off the UI thread.
    pub fn optimistic_remove(&mut self, vault_id: u64, rel: &str) {
        self.optimistic_remove_many(vault_id, &[rel.to_string()]);
    }

    /// Optimistically removes a batch of `rels` from cached lists while `Writer` executes
    /// `Op::DeleteBatch` off the UI thread.
    pub fn optimistic_remove_many(&mut self, vault_id: u64, rels: &[String]) {
        if rels.is_empty() {
            return;
        }
        let drop_set: HashSet<&str> = rels.iter().map(String::as_str).collect();
        self.scan_gen = self.scan_gen.wrapping_add(1);
        if let Some((vid, rev, list, trash_refs)) = self.raw_cache.borrow_mut().as_mut()
            && *vid == vault_id
        {
            list.retain(|x| !drop_set.contains(x.rel.as_str()));
            trash_refs.retain(|k, _| !drop_set.contains(k.as_str()));
            *rev = self.scan_gen;
        }
        *self.inv_cache.borrow_mut() = None;
        self.details_cache
            .borrow_mut()
            .retain(|(vid, r, _), _| *vid != vault_id || !drop_set.contains(r.as_str()));
    }

    /// Optimistically re-inserts a restored attachment while `Writer` executes `Op::Restore`.
    pub fn optimistic_restore(&mut self, vault_id: u64, item: &AttachmentItem) {
        self.scan_gen = self.scan_gen.wrapping_add(1);
        if let Some((vid, rev, list, trash_refs)) = self.raw_cache.borrow_mut().as_mut()
            && *vid == vault_id
        {
            if !list.iter().any(|x| x.rel == item.rel) {
                list.push(ScannedAttachment {
                    rel: item.rel.clone(),
                    name: item.name.clone(),
                    ext: item.ext.clone(),
                    is_image: item.is_image,
                    size: item.size,
                    modified_ns: item.modified_ns,
                });
            }
            if item.trash_refs > 0 {
                trash_refs.insert(item.rel.clone(), item.trash_refs);
            }
            *rev = self.scan_gen;
        }
        *self.inv_cache.borrow_mut() = None;
    }

    /// Returns the cached attachment inventory (scanning disk only when `vault_id` or `scan_gen`
    /// changes, and recomputing live backlinks only when `vault_writes` changes).
    pub fn inventory(&self, vault: &crate::vault::Vault) -> Rc<AttachmentsInventory> {
        let vid = vault.id();
        let writes = vault.writes();
        let rev = self.scan_gen;
        if let Some((cv, cw, cg, ref inv)) = *self.inv_cache.borrow()
            && cv == vid
            && cw == writes
            && cg == rev
        {
            return inv.clone();
        }
        let (scanned, trash_refs) = {
            let mut raw = self.raw_cache.borrow_mut();
            let fresh = raw.as_ref().is_some_and(|(cv, cg, _, _)| *cv == vid && *cg == rev);
            if !fresh {
                let list = scan_attachments_dir(&vault.path);
                let trash_notes = crate::vault::scan_trash_notes(&vault.path);
                let trefs = compute_trash_refs(&list, &trash_notes);
                *raw = Some((vid, rev, list, trefs));
            }
            raw.as_ref()
                .map(|(_, _, l, t)| (l.clone(), t.clone()))
                .unwrap_or_default()
        };
        let backlinks = compute_backlinks(&scanned, vault.files());
        let items: Vec<AttachmentItem> = scanned
            .iter()
            .map(|s| {
                let linked = backlinks.get(&s.rel).cloned().unwrap_or_default();
                let tcount = trash_refs.get(&s.rel).copied().unwrap_or(0);
                AttachmentItem::from_scanned(s, linked, tcount)
            })
            .collect();
        let inv = Rc::new(AttachmentsInventory::from_items(items));
        *self.inv_cache.borrow_mut() = Some((vid, writes, rev, inv.clone()));
        inv
    }

    /// Returns cached header/EXIF details for `item`, reading at most 128 KB once per
    /// `(vault_id, rel, modified_ns)` so scrolling and re-rendering perform zero disk I/O.
    pub fn details(&self, vault: &crate::vault::Vault, item: &AttachmentItem) -> AttachmentDetails {
        if !item.is_image {
            return AttachmentDetails::default();
        }
        let key = (vault.id(), item.rel.clone(), item.modified_ns);
        if let Some(hit) = self.details_cache.borrow().get(&key) {
            return hit.clone();
        }
        let path = vault.path.join(&item.rel);
        let parsed = read_attachment_details(&path, &item.ext);
        let mut cache = self.details_cache.borrow_mut();
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(key, parsed.clone());
        parsed
    }
}

/// Scans `<vault_root>/attachments/` recursively for non-hidden regular files.
pub fn scan_attachments_dir(root: &Path) -> Vec<ScannedAttachment> {
    let base = root.join(ATTACHMENTS);
    if !base.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut stack = vec![(base, String::new())];
    while let Some((dir, sub)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.starts_with('.') || fname == "node_modules" {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            let name = if sub.is_empty() { fname.clone() } else { format!("{sub}/{fname}") };
            if ft.is_dir() {
                stack.push((entry.path(), name));
            } else if ft.is_file() {
                let rel = format!("{ATTACHMENTS}/{name}");
                let ext = fname
                    .rsplit_once('.')
                    .map(|(_, e)| e.to_ascii_lowercase())
                    .unwrap_or_default();
                let meta = entry.metadata().ok();
                let size = meta.as_ref().map_or(0, std::fs::Metadata::len);
                let modified_ns = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                out.push(ScannedAttachment {
                    is_image: md::is_image(&rel),
                    rel,
                    name,
                    ext,
                    size,
                    modified_ns,
                });
            }
        }
    }
    out.sort_by(|a, b| a.rel.to_lowercase().cmp(&b.rel.to_lowercase()).then_with(|| a.rel.cmp(&b.rel)));
    out
}

/// Formats a 1-line surrounding Markdown excerpt for `line`, collapsing whitespace runs and
/// centering around `needle_hint` when `line` is unusually long so the attachment link stays visible.
pub fn format_backlink_excerpt(line: &str, needle_hint: &str) -> String {
    let norm = line.split_whitespace().collect::<Vec<_>>().join(" ");
    const MAX_CHARS: usize = 120;
    let chars: Vec<char> = norm.chars().collect();
    if chars.len() <= MAX_CHARS {
        return norm;
    }
    let hint_low = needle_hint.to_lowercase();
    let hit_char = if !hint_low.is_empty() {
        norm.to_lowercase()
            .find(&hint_low)
            .map(|byte_idx| norm[..byte_idx].chars().count())
    } else {
        None
    };
    let Some(pos) = hit_char else {
        let head: String = chars[..MAX_CHARS - 1].iter().collect();
        return format!("{head}…");
    };
    let start = pos.saturating_sub(36);
    if start == 0 {
        let head: String = chars[..MAX_CHARS - 1].iter().collect();
        return format!("{head}…");
    }
    let end = (start + MAX_CHARS - 2).min(chars.len());
    let slice: String = chars[start..end].iter().collect();
    if end < chars.len() {
        format!("…{slice}…")
    } else {
        format!("…{slice}")
    }
}

/// Builds lookup maps (`by_rel` and `by_base`) for fast attachment matching across notes.
fn build_attachment_lookups(
    items: &[ScannedAttachment],
) -> (HashMap<String, &str>, HashMap<String, Vec<&str>>) {
    let mut by_rel: HashMap<String, &str> = HashMap::with_capacity(items.len());
    let mut by_base: HashMap<String, Vec<&str>> = HashMap::with_capacity(items.len());
    for it in items {
        by_rel.insert(it.rel.to_lowercase(), it.rel.as_str());
        let base = it.rel.rsplit('/').next().unwrap_or(&it.rel).to_lowercase();
        by_base.entry(base).or_default().push(it.rel.as_str());
    }
    (by_rel, by_base)
}

/// Extracts all attachment canonical `rel` paths referenced on a single Markdown line (wiki
/// embeds/links and Markdown images/links). When `allow_dotdot_fallback` is true (used for
/// `.trash/` safety scanning), leading `../` segments are also stripped as a fallback so legacy
/// trashed notes without `.meta.json` still protect their referenced attachments.
fn match_line_attachments<'a>(
    line: &str,
    note_dir: &str,
    allow_dotdot_fallback: bool,
    by_rel: &HashMap<String, &'a str>,
    by_base: &HashMap<String, Vec<&'a str>>,
) -> Vec<&'a str> {
    let mut matched_rels: Vec<&'a str> = Vec::new();
    // 1. Wiki embeds & links: `![[target|alias]]` or `[[target|alias]]`
    for inner in md::wiki_links(line) {
        let (raw_target, _) = md::wiki_parts(inner);
        let target = raw_target.trim().replace('\\', "/");
        if target.is_empty() {
            continue;
        }
        let low = target.to_lowercase();
        if let Some(&rel) = by_rel.get(&low) {
            matched_rels.push(rel);
            continue;
        }
        if let Some(resolved) = md::resolve(note_dir, &target)
            && let Some(&rel) = by_rel.get(&resolved.to_lowercase())
        {
            matched_rels.push(rel);
            continue;
        }
        let base = low.rsplit('/').next().unwrap_or(&low);
        if let Some(rels) = by_base.get(base) {
            matched_rels.extend(rels.iter().copied());
        }
    }
    // 2. Markdown images & links: `![alt](target)` and `[label](target)`
    for raw in markdown_link_targets(line) {
        let decoded = md::image_src(&raw);
        let clean = decoded
            .split('#')
            .next()
            .unwrap_or(&decoded)
            .split('?')
            .next()
            .unwrap_or(&decoded)
            .trim();
        if clean.is_empty()
            || clean.starts_with("http://")
            || clean.starts_with("https://")
            || clean.starts_with("mailto:")
            || clean.starts_with("data:")
        {
            continue;
        }
        let norm = clean.replace('\\', "/");
        let mut matched = false;
        for base_dir in [note_dir, ""] {
            if let Some(resolved) = md::resolve(base_dir, &norm)
                && let Some(&rel) = by_rel.get(&resolved.to_lowercase())
            {
                matched_rels.push(rel);
                matched = true;
                break;
            }
        }
        if !matched && let Some(&rel) = by_rel.get(&norm.to_lowercase()) {
            matched_rels.push(rel);
            matched = true;
        }
        if !matched && allow_dotdot_fallback {
            let mut stripped = norm.trim_start_matches("./");
            while let Some(rest) = stripped.strip_prefix("../") {
                stripped = rest;
            }
            if let Some(&rel) = by_rel.get(&stripped.to_lowercase()) {
                matched_rels.push(rel);
            }
        }
    }
    matched_rels
}

/// Computes `attachment_rel -> sorted unique backlinks` (note path, first 0-based line number,
/// reference count, and 1-line surrounding Markdown excerpt) for all unlocked notes in `files`.
pub fn compute_backlinks(
    items: &[ScannedAttachment],
    files: &BTreeMap<String, String>,
) -> HashMap<String, Vec<AttachmentBacklink>> {
    if items.is_empty() || files.is_empty() {
        return HashMap::new();
    }
    let (by_rel, by_base) = build_attachment_lookups(items);

    // `(rel, note_path) -> (first_line, count, excerpt)`
    let mut hits: HashMap<&str, HashMap<&str, (usize, usize, String)>> = HashMap::new();
    for (note_path, text) in files {
        if crate::lock::is_locked(text) {
            continue;
        }
        let note_dir = md::dir(note_path);
        let mut fence = false;
        for (line_idx, line) in text.split('\n').enumerate() {
            if line.trim_start().starts_with("```") {
                fence = !fence;
                continue;
            }
            if fence {
                continue;
            }
            for rel in match_line_attachments(line, note_dir, false, &by_rel, &by_base) {
                let base_hint = rel.rsplit('/').next().unwrap_or(rel);
                let entry = hits
                    .entry(rel)
                    .or_default()
                    .entry(note_path.as_str())
                    .or_insert_with(|| (line_idx, 0, format_backlink_excerpt(line, base_hint)));
                entry.1 += 1;
            }
        }
    }

    hits.into_iter()
        .map(|(rel, notes)| {
            let mut list: Vec<AttachmentBacklink> = notes
                .into_iter()
                .map(|(note_path, (line, count, excerpt))| AttachmentBacklink {
                    note_path: note_path.to_string(),
                    line,
                    count,
                    excerpt,
                })
                .collect();
            list.sort_by(|a, b| {
                a.note_path
                    .to_lowercase()
                    .cmp(&b.note_path.to_lowercase())
                    .then_with(|| a.note_path.cmp(&b.note_path))
            });
            (rel.to_string(), list)
        })
        .collect()
}

/// Computes `attachment_rel -> count of trashed .md notes referencing it` across `trash_notes`
/// (`P-ATT-03` safety invariant: never flag or clean an attachment referenced by a trashed note).
pub fn compute_trash_refs(
    items: &[ScannedAttachment],
    trash_notes: &[(String, String)],
) -> HashMap<String, usize> {
    if items.is_empty() || trash_notes.is_empty() {
        return HashMap::new();
    }
    let (by_rel, by_base) = build_attachment_lookups(items);
    let mut hits: HashMap<&str, HashSet<usize>> = HashMap::new();
    for (note_idx, (note_path, text)) in trash_notes.iter().enumerate() {
        if crate::lock::is_locked(text) {
            continue;
        }
        let note_dir = md::dir(note_path);
        let mut fence = false;
        for line in text.split('\n') {
            if line.trim_start().starts_with("```") {
                fence = !fence;
                continue;
            }
            if fence {
                continue;
            }
            for rel in match_line_attachments(line, note_dir, true, &by_rel, &by_base) {
                hits.entry(rel).or_default().insert(note_idx);
            }
        }
    }
    hits.into_iter()
        .map(|(rel, set)| (rel.to_string(), set.len()))
        .collect()
}

/// Extracts raw targets from `](...)` Markdown links/images in a single line, supporting
/// `<angle bracket>` destinations and balanced parentheses.
fn markdown_link_targets(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b']' && bytes[i + 1] == b'(' {
            let start = i + 2;
            let mut j = start;
            if bytes.get(j) == Some(&b'<') {
                j += 1;
                while j < bytes.len() && bytes[j] != b'>' && bytes[j] != b'\n' {
                    j += 1;
                }
                if bytes.get(j) == Some(&b'>') {
                    let end_angle = j + 1;
                    while j < bytes.len() && bytes[j] != b')' {
                        j += 1;
                    }
                    if bytes.get(j) == Some(&b')') {
                        out.push(line[start..end_angle].to_string());
                        i = j + 1;
                        continue;
                    }
                }
            } else {
                let mut depth = 1usize;
                while j < bytes.len() && depth > 0 {
                    match bytes[j] {
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        b'\\' if j + 1 < bytes.len() => j += 1,
                        _ => {}
                    }
                    if depth > 0 {
                        j += 1;
                    }
                }
                if depth == 0 && j > start {
                    out.push(line[start..j].to_string());
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Filters and sorts `items` according to the active Gallery Tab filter and sort order.
pub fn filter_and_sort(
    items: &[AttachmentItem],
    filter: AttachmentFilter,
    sort: AttachmentSort,
) -> Vec<AttachmentItem> {
    let mut out: Vec<AttachmentItem> = items
        .iter()
        .filter(|it| match filter {
            AttachmentFilter::All => true,
            AttachmentFilter::Images => it.is_image,
            AttachmentFilter::Files => !it.is_image,
            AttachmentFilter::Unlinked => it.is_unlinked(),
        })
        .cloned()
        .collect();
    let by_name = |a: &AttachmentItem, b: &AttachmentItem| {
        a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.rel.cmp(&b.rel))
    };
    match sort {
        AttachmentSort::Name => out.sort_by(by_name),
        AttachmentSort::Modified => out.sort_by(|a, b| b.modified_ns.cmp(&a.modified_ns).then_with(|| by_name(a, b))),
        AttachmentSort::Size => out.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| by_name(a, b))),
    }
    out
}

/// Human-readable file size (`512 B`, `1.2 KB`, `48 KB`, `1.2 MB`, `214 MB`, `1.5 GB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < 10.0 * KB {
        format!("{:.1} KB", b / KB)
    } else if b < MB {
        format!("{:.0} KB", b / KB)
    } else if b < 10.0 * MB {
        format!("{:.1} MB", b / MB)
    } else if b < GB {
        format!("{:.0} MB", b / MB)
    } else {
        format!("{:.1} GB", b / GB)
    }
}

/// Outline-footer tabular summary (`128 items · 214 MB`).
pub fn format_summary(count: usize, total_bytes: u64) -> String {
    let noun = if count == 1 { "item" } else { "items" };
    format!("{count} {noun} · {}", format_bytes(total_bytes))
}

/// Per-tile metadata caption (`1.2 MB · 3 notes`, `420 KB · 1 note`, `12 KB · In trash`, `12 KB · Unlinked`).

/// Pixel dimensions formatted for the inspector details table (`1920 × 1080`).
pub fn format_dimensions(dims: (u32, u32)) -> String {
    format!("{} × {}", dims.0, dims.1)
}

/// Human-readable file format label for the inspector details table (empty extensions return `None`).
pub fn format_ext_label(ext: &str) -> Option<String> {
    let e = ext.trim();
    if e.is_empty() {
        return None;
    }
    Some(match e.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "JPEG".to_string(),
        "webp" => "WebP".to_string(),
        other => other.to_ascii_uppercase(),
    })
}

/// Formats a `modified_ns` Unix timestamp as local `YYYY-MM-DD HH:MM` (`None` when zero).
pub fn format_modified_ns(modified_ns: u128) -> Option<String> {
    if modified_ns == 0 {
        return None;
    }
    let ms = (modified_ns / 1_000_000).min(i64::MAX as u128) as i64;
    let t = rune::LocalTime::at(ms);
    Some(format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute))
}

/// Builds the ordered key/value rows for the inspector `DETAILS` table, omitting any empty keys
/// automatically (`Dimensions`, `Size`, `Modified`, `Format`, `Path`, optional `Camera`, `Taken`).
pub fn attachment_detail_rows(item: &AttachmentItem, details: &AttachmentDetails) -> Vec<(&'static str, String)> {
    let mut rows = Vec::with_capacity(7);
    if let Some((w, h)) = details.dimensions
        && w > 0
        && h > 0
    {
        rows.push(("Dimensions", format_dimensions((w, h))));
    }
    rows.push(("Size", format_bytes(item.size)));
    if let Some(m) = format_modified_ns(item.modified_ns) {
        rows.push(("Modified", m));
    }
    if let Some(fmt) = format_ext_label(&item.ext) {
        rows.push(("Format", fmt));
    }
    if !item.rel.is_empty() {
        rows.push(("Path", item.rel.clone()));
    }
    if let Some(cam) = details.exif_camera.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        rows.push(("Camera", cam.to_string()));
    }
    if let Some(dt) = details.exif_date.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        rows.push(("Taken", dt.to_string()));
    }
    rows
}

/// Maximum bytes read from an image header for lightweight dimension and EXIF extraction.
const HEADER_READ_CAP: u64 = 128 * 1024;

/// Reads up to 128 KB from `path` and parses image dimensions and optional EXIF camera/date.
pub fn read_attachment_details(path: &Path, ext: &str) -> AttachmentDetails {
    let Ok(file) = std::fs::File::open(path) else {
        return AttachmentDetails::default();
    };
    let mut buf = Vec::new();
    if file.take(HEADER_READ_CAP).read_to_end(&mut buf).is_err() {
        return AttachmentDetails::default();
    }
    parse_image_details(ext, &buf)
}

/// Pure-Rust zero-panic image header and EXIF parser supporting PNG, JPEG (+ APP1 Exif),
/// GIF, WebP (+ EXIF chunk), BMP, AVIF (`ispe`), and SVG (`width`/`height`/`viewBox`).
pub fn parse_image_details(ext: &str, bytes: &[u8]) -> AttachmentDetails {
    if bytes.is_empty() {
        return AttachmentDetails::default();
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return parse_png(bytes);
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        return parse_jpeg(bytes);
    }
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        return AttachmentDetails { dimensions: (w > 0 && h > 0).then_some((w, h)), ..Default::default() };
    }
    if bytes.len() >= 16 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return parse_webp(bytes);
    }
    if bytes.len() >= 22 && &bytes[0..2] == b"BM" {
        return parse_bmp(bytes);
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return parse_avif(bytes);
    }
    if ext.eq_ignore_ascii_case("svg") || bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        return parse_svg(bytes);
    }
    AttachmentDetails::default()
}

fn parse_png(bytes: &[u8]) -> AttachmentDetails {
    let mut out = AttachmentDetails::default();
    if bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            out.dimensions = Some((w, h));
        }
    }
    let mut pos = 8usize;
    for _ in 0..64 {
        let Some(hdr) = bytes.get(pos..pos + 8) else { break };
        let len = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
        let ctype = &hdr[4..8];
        let data_start = pos + 8;
        let Some(data_end) = data_start.checked_add(len) else { break };
        if ctype == b"eXIf"
            && let Some(data) = bytes.get(data_start..data_end)
        {
            let (cam, dt) = parse_tiff_exif(data);
            out.exif_camera = cam;
            out.exif_date = dt;
        }
        if ctype == b"IDAT" || ctype == b"IEND" {
            break;
        }
        let Some(next) = data_end.checked_add(4) else { break };
        pos = next;
    }
    out
}

fn parse_jpeg(bytes: &[u8]) -> AttachmentDetails {
    let mut out = AttachmentDetails::default();
    let mut pos = 2usize;
    let mut steps = 0usize;
    while pos + 1 < bytes.len() && steps < 256 {
        steps += 1;
        if bytes[pos] != 0xFF {
            break;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        let Some(len_bytes) = bytes.get(pos..pos + 2) else { break };
        let seg_len = u16::from_be_bytes([len_bytes[0], len_bytes[1]]) as usize;
        if seg_len < 2 {
            break;
        }
        let Some(seg_end) = pos.checked_add(seg_len) else { break };
        let payload = bytes.get(pos + 2..seg_end);
        if marker == 0xE1
            && out.exif_camera.is_none()
            && out.exif_date.is_none()
            && let Some(p) = payload
            && let Some(tiff) = p.strip_prefix(b"Exif\0\0")
        {
            let (cam, dt) = parse_tiff_exif(tiff);
            out.exif_camera = cam;
            out.exif_date = dt;
        } else if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF)
            && out.dimensions.is_none()
            && let Some(p) = payload
            && p.len() >= 5
        {
            let h = u16::from_be_bytes([p[1], p[2]]) as u32;
            let w = u16::from_be_bytes([p[3], p[4]]) as u32;
            if w > 0 && h > 0 {
                out.dimensions = Some((w, h));
            }
        }
        pos = seg_end;
    }
    out
}

fn parse_webp(bytes: &[u8]) -> AttachmentDetails {
    let mut out = AttachmentDetails::default();
    let mut pos = 12usize;
    for _ in 0..32 {
        let Some(hdr) = bytes.get(pos..pos + 8) else { break };
        let fourcc = &hdr[0..4];
        let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
        let data_start = pos + 8;
        let data = bytes.get(data_start..data_start.saturating_add(len).min(bytes.len())).unwrap_or(&[]);
        if out.dimensions.is_none() {
            match fourcc {
                b"VP8 " if data.len() >= 10 && data[3] == 0x9D && data[4] == 0x01 && data[5] == 0x2A => {
                    let w = (u16::from_le_bytes([data[6], data[7]]) & 0x3FFF) as u32;
                    let h = (u16::from_le_bytes([data[8], data[9]]) & 0x3FFF) as u32;
                    if w > 0 && h > 0 {
                        out.dimensions = Some((w, h));
                    }
                }
                b"VP8L" if data.len() >= 5 && data[0] == 0x2F => {
                    let bits = u32::from_le_bytes([data[1], data[2], data[3], data[4]]);
                    let w = (bits & 0x3FFF) + 1;
                    let h = ((bits >> 14) & 0x3FFF) + 1;
                    out.dimensions = Some((w, h));
                }
                b"VP8X" if data.len() >= 10 => {
                    let w = 1 + (data[4] as u32 | ((data[5] as u32) << 8) | ((data[6] as u32) << 16));
                    let h = 1 + (data[7] as u32 | ((data[8] as u32) << 8) | ((data[9] as u32) << 16));
                    out.dimensions = Some((w, h));
                }
                _ => {}
            }
        }
        if fourcc == b"EXIF" && out.exif_camera.is_none() && out.exif_date.is_none() {
            let tiff = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
            let (cam, dt) = parse_tiff_exif(tiff);
            out.exif_camera = cam;
            out.exif_date = dt;
        }
        let padded = len.saturating_add(len & 1);
        let Some(next) = data_start.checked_add(padded) else { break };
        if next <= pos {
            break;
        }
        pos = next;
    }
    out
}

fn parse_bmp(bytes: &[u8]) -> AttachmentDetails {
    let Some(dib_b) = bytes.get(14..18) else { return AttachmentDetails::default() };
    let dib = u32::from_le_bytes([dib_b[0], dib_b[1], dib_b[2], dib_b[3]]);
    let dims = if dib >= 40 {
        bytes.get(18..26).map(|b| {
            let w = i32::from_le_bytes([b[0], b[1], b[2], b[3]]).unsigned_abs();
            let h = i32::from_le_bytes([b[4], b[5], b[6], b[7]]).unsigned_abs();
            (w, h)
        })
    } else if dib == 12 {
        bytes.get(18..22).map(|b| {
            let w = u16::from_le_bytes([b[0], b[1]]) as u32;
            let h = u16::from_le_bytes([b[2], b[3]]) as u32;
            (w, h)
        })
    } else {
        None
    };
    AttachmentDetails { dimensions: dims.filter(|&(w, h)| w > 0 && h > 0), ..Default::default() }
}

fn parse_avif(bytes: &[u8]) -> AttachmentDetails {
    fn find_ispe(slice: &[u8], depth: u8) -> Option<(u32, u32)> {
        if depth > 6 {
            return None;
        }
        let mut pos = 0usize;
        for _ in 0..64 {
            let hdr = slice.get(pos..pos + 8)?;
            let size32 = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
            let btype = &hdr[4..8];
            let (body_start, box_end) = if size32 == 1 {
                let ext = slice.get(pos + 8..pos + 16)?;
                let sz = u64::from_be_bytes(ext.try_into().ok()?) as usize;
                if sz < 16 {
                    return None;
                }
                (pos + 16, pos.checked_add(sz)?.min(slice.len()))
            } else if size32 == 0 {
                (pos + 8, slice.len())
            } else if size32 < 8 {
                return None;
            } else {
                (pos + 8, pos.checked_add(size32)?.min(slice.len()))
            };
            let body = slice.get(body_start..box_end)?;
            match btype {
                b"ispe" if body.len() >= 12 => {
                    let w = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                    let h = u32::from_be_bytes([body[8], body[9], body[10], body[11]]);
                    if w > 0 && h > 0 {
                        return Some((w, h));
                    }
                }
                b"meta" if body.len() > 4 => {
                    if let Some(d) = find_ispe(&body[4..], depth + 1) {
                        return Some(d);
                    }
                }
                b"iprp" | b"ipco" => {
                    if let Some(d) = find_ispe(body, depth + 1) {
                        return Some(d);
                    }
                }
                _ => {}
            }
            if box_end <= pos || box_end >= slice.len() {
                break;
            }
            pos = box_end;
        }
        None
    }
    AttachmentDetails { dimensions: find_ispe(bytes, 0), ..Default::default() }
}

fn parse_svg(bytes: &[u8]) -> AttachmentDetails {
    let head = &bytes[..bytes.len().min(8192)];
    let Ok(s) = std::str::from_utf8(head) else {
        return AttachmentDetails::default();
    };
    let lower = s.to_ascii_lowercase();
    let Some(start) = lower.find("<svg") else {
        return AttachmentDetails::default();
    };
    let Some(rel_end) = s[start..].find('>') else {
        return AttachmentDetails::default();
    };
    let tag = &s[start..start + rel_end];
    let attr = |name: &str| -> Option<String> {
        let low_tag = tag.to_ascii_lowercase();
        let needle = format!("{name}=");
        let mut at = 0;
        while let Some(pos) = low_tag[at..].find(&needle) {
            let idx = at + pos;
            let prev_ok = idx == 0 || tag.as_bytes()[idx - 1].is_ascii_whitespace();
            if prev_ok {
                let rest = tag[idx + needle.len()..].trim_start();
                let q = rest.as_bytes().first().copied()?;
                if q == b'"' || q == b'\'' {
                    let inner = &rest[1..];
                    let end = inner.find(q as char)?;
                    return Some(inner[..end].trim().to_string());
                }
            }
            at = idx + needle.len();
        }
        None
    };
    let parse_len = |raw: &str| -> Option<u32> {
        let t = raw.trim();
        if t.ends_with('%') {
            return None;
        }
        let num = t.strip_suffix("px").unwrap_or(t).trim();
        let v: f64 = num.parse().ok()?;
        (v.is_finite() && v > 0.0).then_some(v.round() as u32)
    };
    if let (Some(w), Some(h)) = (attr("width").and_then(|v| parse_len(&v)), attr("height").and_then(|v| parse_len(&v)))
        && w > 0
        && h > 0
    {
        return AttachmentDetails { dimensions: Some((w, h)), ..Default::default() };
    }
    if let Some(vb) = attr("viewbox") {
        let nums: Vec<f64> = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<f64>().ok())
            .collect();
        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            return AttachmentDetails {
                dimensions: Some((nums[2].round() as u32, nums[3].round() as u32)),
                ..Default::default()
            };
        }
    }
    AttachmentDetails::default()
}

fn read_u16_e(b: &[u8], off: usize, le: bool) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
}

fn read_u32_e(b: &[u8], off: usize, le: bool) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(if le {
        u32::from_le_bytes([s[0], s[1], s[2], s[3]])
    } else {
        u32::from_be_bytes([s[0], s[1], s[2], s[3]])
    })
}

fn read_ifd_ascii(tiff: &[u8], entry: usize, le: bool) -> Option<String> {
    let typ = read_u16_e(tiff, entry + 2, le)?;
    if typ != 2 && typ != 129 {
        return None;
    }
    let count = (read_u32_e(tiff, entry + 4, le)? as usize).min(256);
    if count == 0 {
        return None;
    }
    let raw = if count <= 4 {
        tiff.get(entry + 8..entry + 8 + count)?
    } else {
        let off = read_u32_e(tiff, entry + 8, le)? as usize;
        tiff.get(off..off.checked_add(count)?)?
    };
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let text = std::str::from_utf8(&raw[..end]).ok()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Parses TIFF-encoded EXIF (`II`/`MM` header, IFD0 + ExifIFD) for camera Make/Model and date.
pub fn parse_tiff_exif(tiff: &[u8]) -> (Option<String>, Option<String>) {
    if tiff.len() < 8 {
        return (None, None);
    }
    let le = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return (None, None),
    };
    if read_u16_e(tiff, 2, le) != Some(42) {
        return (None, None);
    }
    let Some(ifd0) = read_u32_e(tiff, 4, le).map(|v| v as usize) else {
        return (None, None);
    };
    let mut make: Option<String> = None;
    let mut model: Option<String> = None;
    let mut dt_ifd0: Option<String> = None;
    let mut exif_ifd: Option<usize> = None;

    if let Some(n) = read_u16_e(tiff, ifd0, le) {
        let count = (n as usize).min(128);
        for i in 0..count {
            let entry = ifd0 + 2 + i * 12;
            let Some(tag) = read_u16_e(tiff, entry, le) else { break };
            match tag {
                0x010F => make = read_ifd_ascii(tiff, entry, le),
                0x0110 => model = read_ifd_ascii(tiff, entry, le),
                0x0132 => dt_ifd0 = read_ifd_ascii(tiff, entry, le),
                0x8769 => {
                    if let Some(off) = read_u32_e(tiff, entry + 8, le) {
                        exif_ifd = Some(off as usize);
                    }
                }
                _ => {}
            }
        }
    }

    let mut dt_orig: Option<String> = None;
    let mut dt_dig: Option<String> = None;
    if let Some(sub) = exif_ifd
        && let Some(n) = read_u16_e(tiff, sub, le)
    {
        let count = (n as usize).min(128);
        for i in 0..count {
            let entry = sub + 2 + i * 12;
            let Some(tag) = read_u16_e(tiff, entry, le) else { break };
            match tag {
                0x9003 => dt_orig = read_ifd_ascii(tiff, entry, le),
                0x9004 => dt_dig = read_ifd_ascii(tiff, entry, le),
                _ => {}
            }
        }
    }

    let camera = format_exif_camera(make.as_deref(), model.as_deref());
    let date = dt_orig
        .or(dt_dig)
        .or(dt_ifd0)
        .and_then(|raw| format_exif_date(&raw));
    (camera, date)
}

/// Combines EXIF Make and Model without duplicating the manufacturer prefix (`Canon EOS R5`).
pub fn format_exif_camera(make: Option<&str>, model: Option<&str>) -> Option<String> {
    let mk = make.map(str::trim).filter(|s| !s.is_empty());
    let md = model.map(str::trim).filter(|s| !s.is_empty());
    match (mk, md) {
        (Some(a), Some(b)) => {
            if b.to_ascii_lowercase().starts_with(&a.to_ascii_lowercase()) {
                Some(b.to_string())
            } else {
                Some(format!("{a} {b}"))
            }
        }
        (Some(a), None) => Some(a.to_string()),
        (None, Some(b)) => Some(b.to_string()),
        (None, None) => None,
    }
}

/// Normalizes an EXIF date string (`"2026:03:14 10:22:05"`) to `"2026-03-14 10:22"`, rejecting
/// placeholder zero dates.
pub fn format_exif_date(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() < 10 {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b':' || b[7] != b':' {
        return None;
    }
    let date = format!("{}-{}-{}", &s[0..4], &s[5..7], &s[8..10]);
    if date.starts_with("0000") || !date.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return None;
    }
    if s.len() >= 16 && b[10] == b' ' && b[13] == b':' {
        let hm = &s[11..16];
        if hm.chars().all(|c| c.is_ascii_digit() || c == ':') {
            return Some(format!("{date} {hm}"));
        }
    }
    Some(date)
}

/// Relative Markdown link copied on `Ctrl+C` (`![alt](Attachments/foo.png)` for images,
/// `[name](Attachments/foo.pdf)` for non-image files).
pub fn markdown_link(item: &AttachmentItem) -> String {
    let file = item.rel.rsplit('/').next().unwrap_or(&item.rel);
    let path = md::link_path(&item.rel);
    if item.is_image {
        let alt = file.rsplit_once('.').map_or(file, |(b, _)| b);
        format!("![{}]({})", alt.replace(['[', ']'], ""), path)
    } else {
        format!("[{}]({})", file.replace(['[', ']'], ""), path)
    }
}

/// Middle-elides `name` to fit within `max_w`, preserving the file extension and a short stem tail
/// (e.g. `subscription-prorati…test.png`).
pub fn elide_middle(name: &str, max_w: f32, measure: impl Fn(&str) -> f32) -> String {
    if max_w <= 0.0 || measure(name) <= max_w {
        return name.to_string();
    }
    let display = name.rsplit('/').next().unwrap_or(name);
    if measure(display) <= max_w {
        return display.to_string();
    }

    // Split stem and `.ext` when there is a reasonable extension.
    let (stem, dot_ext) = match display.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() && e.chars().count() <= 10 => (s, format!(".{e}")),
        _ => (display, String::new()),
    };
    let stem_chars: Vec<char> = stem.chars().collect();

    if !dot_ext.is_empty() {
        // Keep up to 4 trailing chars of the stem right before `.ext` (like `…test.png`) when room allows.
        let max_tail = if stem_chars.len() >= 6 { 4.min(stem_chars.len() / 3) } else { 0 };
        for tail_len in (0..=max_tail).rev() {
            let tail_stem: String = stem_chars[stem_chars.len() - tail_len..].iter().collect();
            let suffix = format!("{tail_stem}{dot_ext}");
            let avail_stem = stem_chars.len().saturating_sub(tail_len);
            if measure(&format!("…{suffix}")) > max_w {
                continue;
            }
            for pre_len in (1..=avail_stem).rev() {
                let pre: String = stem_chars[..pre_len].iter().collect();
                let cand = format!("{pre}…{suffix}");
                if measure(&cand) <= max_w {
                    return cand;
                }
            }
            return format!("…{suffix}");
        }
    }

    // Fallback (no extension or extension itself exceeds max_w): balanced middle cut.
    let all: Vec<char> = display.chars().collect();
    for keep in (2..all.len()).rev() {
        let right = (keep / 3).max(1);
        let left = keep - right;
        let pre: String = all[..left].iter().collect();
        let suf: String = all[all.len() - right..].iter().collect();
        let cand = format!("{pre}…{suf}");
        if measure(&cand) <= max_w {
            return cand;
        }
    }
    "…".to_string()
}

/// Computes the responsive gallery column count for available viewport width `avail_w`.
pub fn grid_cols(avail_w: f32, pad: f32, tile_w: f32, gap: f32) -> usize {
    let inner = (avail_w - 2.0 * pad).max(tile_w);
    ((inner + gap) / (tile_w + gap)).floor().max(1.0) as usize
}

/// Computes the next selected index for an arrow move inside a `cols`-column grid of `len` items.
pub fn grid_step(cur: Option<usize>, len: usize, cols: usize, dx: isize, dy: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let cols = cols.max(1);
    let Some(i) = cur.filter(|&i| i < len) else {
        return Some(0);
    };
    let next = if dx < 0 {
        i.saturating_sub((-dx) as usize)
    } else if dx > 0 {
        (i + dx as usize).min(len - 1)
    } else if dy < 0 {
        if i >= cols { i - cols } else { i }
    } else if dy > 0 {
        if i + cols < len {
            i + cols
        } else {
            let last_row_start = ((len - 1) / cols) * cols;
            if i < last_row_start { len - 1 } else { i }
        }
    } else {
        i
    };
    Some(next)
}

/// Stable element key for an attachment tile in the Gallery Tab grid.
pub fn tile_key(rel: &str) -> String {
    format!("att-tile:{}", rel.replace('/', "|"))
}

/// Stable element key for an attachment thumbnail frame in the Gallery Tab grid.
pub fn thumb_key(rel: &str) -> String {
    format!("att-thumb:{}", rel.replace('/', "|"))
}

/// Stable element key for the quiet `Unlinked` badge pill on an unreferenced gallery tile (`P-ATT-03`).
pub fn unlinked_badge_key(rel: &str) -> String {
    format!("att-unlinked:{}", rel.replace('/', "|"))
}

/// Double-click threshold in seconds for gallery tile pointer activation.
const DOUBLE_CLICK_SECS: f64 = 0.38;

impl App {
    /// Returns the kind of the active workspace tab, if any.
    pub fn active_tab_kind(&self) -> Option<TabKind> {
        if self.screen != Screen::Vault {
            return None;
        }
        let a = self.active.as_deref()?;
        if a == ATTACHMENTS_TAB {
            Some(TabKind::Attachments)
        } else if crate::canvas::is_canvas(a) && self.canvases().contains_key(a) {
            Some(TabKind::Canvas(a.to_string()))
        } else if self.files().contains_key(a) {
            Some(TabKind::Note(a.to_string()))
        } else {
            None
        }
    }

    /// True when the active tab is a Markdown note in the open vault.
    pub fn has_active_note(&self) -> bool {
        matches!(self.active_tab_kind(), Some(TabKind::Note(_)))
    }

    /// True when the live Attachments Gallery Tab (`TabKind::Attachments`) is active.
    pub fn is_attachments_tab(&self) -> bool {
        matches!(self.active_tab_kind(), Some(TabKind::Attachments))
    }

    /// True when the open Folder-mode vault has an `Attachments/` folder.
    pub fn has_attachments_folder(&self) -> bool {
        let Some(v) = &self.vault else { return false };
        v.scope == crate::vault::Scope::Folder
            && (v.folders.iter().any(|f| f == ATTACHMENTS) || v.path.join(ATTACHMENTS).is_dir())
    }

    /// Ensures `"Attachments"` is listed in `vault.folders` and invalidates the gallery cache
    /// after inserting or pasting an image into `Attachments/`.
    pub(crate) fn ensure_attachments_folder_listed(&mut self) {
        if let Some(v) = &mut self.vault
            && v.scope == crate::vault::Scope::Folder
            && !v.folders.iter().any(|f| f == ATTACHMENTS)
        {
            v.folders.push(ATTACHMENTS.to_string());
            v.folders.sort();
        }
        self.invalidate_attachments();
    }

    /// Marks the cached `Attachments/` listing stale so the next view rescans disk.
    pub fn invalidate_attachments(&mut self) {
        self.attachments.invalidate();
    }

    /// Returns the cached attachment inventory for the open vault.
    pub fn attachments_inventory(&self) -> Rc<AttachmentsInventory> {
        match &self.vault {
            Some(v) if v.scope == crate::vault::Scope::Folder => self.attachments.inventory(v),
            _ => Rc::new(AttachmentsInventory::default()),
        }
    }

    /// Returns the currently visible (filtered and sorted) attachments for the Gallery Tab.
    pub fn attachments_visible(&self) -> Vec<AttachmentItem> {
        let inv = self.attachments_inventory();
        filter_and_sort(&inv.items, self.attachments.filter, self.attachments.sort)
    }

    /// Ensures selection points to a valid visible item (falling back to the first visible item
    /// when non-empty).
    pub(crate) fn attachments_sync_selection(&mut self) {
        let vis = self.attachments_visible();
        let keep = self
            .attachments
            .selected
            .as_deref()
            .is_some_and(|sel| vis.iter().any(|i| i.rel == sel));
        if !keep {
            self.attachments.selected = vis.first().map(|i| i.rel.clone());
        }
    }

    /// Opens or focuses the live Attachments Gallery Tab (`TabKind::Attachments`).
    pub fn open_attachments(&mut self, tx: &mut Tx) {
        if self.refuse_in_note_mode() || self.vault.is_none() {
            return;
        }
        let old_idx = self.active.as_ref().and_then(|a| self.tabs.iter().position(|t| t == a));
        if !self.tabs.iter().any(|t| t == ATTACHMENTS_TAB) {
            self.tabs.push(ATTACHMENTS_TAB.to_string());
            self.reorder = None;
        }
        let new_idx = self.tabs.iter().position(|t| t == ATTACHMENTS_TAB);
        let changed = self.active.as_deref() != Some(ATTACHMENTS_TAB);
        self.active = Some(ATTACHMENTS_TAB.to_string());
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
        self.invalidate_attachments();
        self.attachments_sync_selection();
        self.keys_to_note(tx);
        self.persist_later();
    }

    /// Switches the Gallery Tab's active filter (`All`, `Images`, `Files`, `Unlinked`).
    pub fn set_attachment_filter(&mut self, filter: AttachmentFilter) {
        if self.attachments.filter != filter {
            self.attachments.filter = filter;
            self.attachments.disarm_clean();
            self.attachments_sync_selection();
        }
    }

    /// Switches the Gallery Tab's active sort order (`Name`, `Modified`, `Size`).
    pub fn set_attachment_sort(&mut self, sort: AttachmentSort) {
        if self.attachments.sort != sort {
            self.attachments.sort = sort;
            self.attachments_sync_selection();
        }
    }

    /// Toggles the Attachments Gallery topbar filter dropdown (`All` / `Images` / `Files` / `Unlinked`).
    pub fn toggle_attachment_filter_menu(&mut self, pos: (f32, f32), tx: &mut Tx) {
        if self.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::AttachmentFilter)) {
            self.close_layer(tx);
        } else {
            self.open_menu(crate::layer::MenuOf::AttachmentFilter, pos, tx);
        }
    }

    /// Toggles the Attachments Gallery topbar sort dropdown (`Name` / `Modified` / `Size`).
    pub fn toggle_attachment_sort_menu(&mut self, pos: (f32, f32), tx: &mut Tx) {
        if self.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::AttachmentSort)) {
            self.close_layer(tx);
        } else {
            self.open_menu(crate::layer::MenuOf::AttachmentSort, pos, tx);
        }
    }

    /// Selects attachment `rel` and opens its right-click context menu at `pos`.
    pub fn open_attachment_menu(&mut self, rel: &str, pos: (f32, f32), tx: &mut Tx) {
        self.attachments.selected = Some(rel.to_string());
        self.attachments.last_click = None;
        self.open_menu(crate::layer::MenuOf::Attachment(rel.to_string()), pos, tx);
    }

    /// Selects a gallery tile by pointer click; a second click within `DOUBLE_CLICK_SECS` opens
    /// the shared Lightbox for images (or jumps to the primary linking note for files).
    pub fn attachments_select(&mut self, rel: &str, tx: &mut Tx) {
        let now = self.now.get();
        let dbl = self
            .attachments
            .last_click
            .as_ref()
            .is_some_and(|(prev, at)| prev == rel && now - *at <= DOUBLE_CLICK_SECS);
        self.attachments.selected = Some(rel.to_string());
        self.keys_to_note(tx);
        if dbl {
            self.attachments.last_click = None;
            let item = self.attachments_visible().into_iter().find(|i| i.rel == rel);
            if let Some(it) = item {
                if it.is_image {
                    self.attachments_open_lightbox(tx);
                } else {
                    self.attachments_jump_primary_note(tx);
                }
            }
        } else {
            self.attachments.last_click = Some((rel.to_string(), now));
        }
    }

    /// Returns the currently selected visible attachment (defaulting to the first visible item).
    fn selected_attachment(&self, vis: &[AttachmentItem]) -> Option<(usize, AttachmentItem)> {
        if vis.is_empty() {
            return None;
        }
        let idx = self
            .attachments
            .selected
            .as_deref()
            .and_then(|sel| vis.iter().position(|i| i.rel == sel))
            .unwrap_or(0);
        Some((idx, vis[idx].clone()))
    }

    /// Returns the currently selected attachment for the right inspector panel.
    pub fn attachments_selected_item(&self) -> Option<AttachmentItem> {
        let vis = self.attachments_visible();
        self.selected_attachment(&vis).map(|(_, it)| it)
    }

    /// Returns cached header/EXIF details for `item` in the open vault.
    pub fn attachment_details(&self, item: &AttachmentItem) -> AttachmentDetails {
        match &self.vault {
            Some(v) if v.scope == crate::vault::Scope::Folder => self.attachments.details(v, item),
            _ => AttachmentDetails::default(),
        }
    }

    /// Opens `note_path` and jumps/scrolls directly to `line` (0-based) in Preview, Source, Map,
    /// or Board mode cleanly (`P-ATT-02`).
    pub fn attachments_jump_to(&mut self, note_path: &str, line: usize, tx: &mut Tx) {
        if !self.files().contains_key(note_path) {
            return;
        }
        let from_att = self.is_attachments_tab();
        self.close_layers(tx);
        self.open_file(note_path, None, tx);
        if from_att && self.mode == crate::app::Mode::Preview {
            self.jump_block_deferred(line);
        } else {
            self.jump(line, tx);
        }
        self.keys_to_note(tx);
    }

    /// Builds the `file://` URL of the selected attachment's containing folder for Reveal in folder.
    pub fn attachments_reveal_url(&self) -> Option<String> {
        let root = self.vault.as_ref().map(|v| &v.path)?;
        let item = self.attachments_selected_item()?;
        let abs = root.join(&item.rel);
        let dir = abs.parent().unwrap_or(root);
        Some(format!("file://{}", dir.display()))
    }

    /// Opens the selected attachment's containing folder in the system file manager (`P-ATT-02`).
    pub fn attachments_reveal_in_folder(&mut self, tx: &mut Tx) {
        let Some(url) = self.attachments_reveal_url() else { return };
        if let Err(e) = tx.open_url(&url) {
            self.notice = Some(format!("Could not open {url}: {e}"));
        }
    }

    /// Moves selection by `(dx, dy)` inside the responsive gallery grid and scrolls into view.
    pub fn attachments_step(&mut self, dx: isize, dy: isize, tx: &mut Tx) {
        let vis = self.attachments_visible();
        if vis.is_empty() {
            self.attachments.selected = None;
            return;
        }
        let cur = self
            .attachments
            .selected
            .as_deref()
            .and_then(|sel| vis.iter().position(|i| i.rel == sel));
        let cols = self.attachments.grid_cols.get().max(1);
        if let Some(next) = grid_step(cur, vis.len(), cols, dx, dy) {
            let rel = vis[next].rel.clone();
            self.attachments.selected = Some(rel.clone());
            tx.scroll_into_view_in("attachments-scroll", tile_key(&rel));
        }
    }

    /// Jumps selection to the first (`end = false`) or last (`end = true`) visible tile.
    pub fn attachments_home_end(&mut self, end: bool, tx: &mut Tx) {
        let vis = self.attachments_visible();
        let target = if end { vis.last() } else { vis.first() };
        if let Some(item) = target {
            let rel = item.rel.clone();
            self.attachments.selected = Some(rel.clone());
            tx.scroll_into_view_in("attachments-scroll", tile_key(&rel));
        }
    }

    /// `Space` in the Gallery Tab: opens the shared Lightbox (`MiniCard`) on the selected image,
    /// stepping across all visible images in the current gallery view.
    pub fn attachments_open_lightbox(&mut self, tx: &mut Tx) {
        let vis = self.attachments_visible();
        let Some((_, item)) = self.selected_attachment(&vis) else { return };
        if !item.is_image {
            self.toast("Lightbox preview is available for images", tx);
            return;
        }
        let images: Vec<md::Img> = vis
            .iter()
            .filter(|i| i.is_image)
            .map(|i| md::Img { alt: i.name.clone(), src: i.rel.clone(), embed: false })
            .collect();
        let idx = images.iter().position(|im| im.src == item.rel).unwrap_or(0);
        self.open_image_lightbox(images, idx, 0..0, tx);
    }

    /// `Enter` in the Gallery Tab: jumps to the primary linking note of the selected attachment
    /// and scrolls straight to the image line.
    pub fn attachments_jump_primary_note(&mut self, tx: &mut Tx) {
        let vis = self.attachments_visible();
        let Some((_, item)) = self.selected_attachment(&vis) else { return };
        if let Some(bl) = item.backlinks.first() {
            self.attachments_jump_to(&bl.note_path, bl.line, tx);
        } else {
            self.toast("Not linked in any note", tx);
        }
    }

    /// `Ctrl+C` in the Gallery Tab: copies the relative Markdown link for the selected attachment.
    pub fn attachments_copy_link(&mut self, tx: &mut Tx) {
        let vis = self.attachments_visible();
        let Some((_, item)) = self.selected_attachment(&vis) else { return };
        let link = markdown_link(&item);
        tx.copy(link);
        self.toast("Copied Markdown link", tx);
    }

    /// `Delete` / `Backspace` in the Gallery Tab: moves the selected attachment to `.trash/` via
    /// the background `Writer` thread and records a 6-second Undo toast entry.
    pub fn attachments_delete_selected(&mut self, tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        let vis = self.attachments_visible();
        let Some((idx, item)) = self.selected_attachment(&vis) else { return };
        let Some((root, vid)) = self.vault.as_ref().map(|v| (v.path.clone(), v.id())) else { return };
        let next_rel = if idx + 1 < vis.len() {
            Some(vis[idx + 1].rel.clone())
        } else if idx > 0 {
            Some(vis[idx - 1].rel.clone())
        } else {
            None
        };
        let rel = item.rel.clone();
        self.writer.send(Op::Delete { root, rel: rel.clone() });
        self.attachments.optimistic_remove(vid, &rel);
        self.attachments.selected = next_rel;
        self.images.forget_index();
        self.deleted = Some(crate::folders::Deleted::for_attachment(item, self.now.get()));
        self.refresh_trash();
        self.sync_after_save();
        let _ = tx;
    }

    /// Two-step `ArmedDestructive` cleanup sweep for unused attachments (`P-ATT-03`):
    ///
    /// - 1st press: arms confirmation for `ARMED_LAPSE_SECS` (2 s) without touching disk.
    /// - 2nd press (while armed): flushes pending writes, waits briefly for any in-flight `Writer`
    ///   note deletes to land in `.trash/`, rescans live `.md` files + `.trash/`, and moves ONLY
    ///   strictly unreferenced files safely into `.trash/` via `Op::DeleteBatch` off the UI thread,
    ///   arming the 6-second Undo toast for instant recovery.
    pub fn clean_unused_attachments_press(&mut self, tx: &mut Tx) {
        if self.refuse_in_note_mode() {
            return;
        }
        let inv = self.attachments_inventory();
        if inv.unlinked_count == 0 {
            self.attachments.disarm_clean();
            return;
        }
        let lapse = Duration::from_secs(crate::motion::ARMED_LAPSE_SECS);
        if !self.attachments.clean_armed() {
            self.attachments.clean_armed_at = Some(Instant::now());
            tx.wake_after(lapse);
            return;
        }
        self.attachments.disarm_clean();
        // Guarantee any pending note writes/deletes have reached disk (including `.trash/`)
        // before computing the final unlinked sweep set.
        self.flush_notes();
        self.writer.wait(Duration::from_millis(250));
        self.attachments.invalidate();
        let fresh = self.attachments_inventory();
        let unlinked: Vec<AttachmentItem> = fresh.items.iter().filter(|i| i.is_unlinked()).cloned().collect();
        if unlinked.is_empty() {
            return;
        }
        let Some((root, vid)) = self.vault.as_ref().map(|v| (v.path.clone(), v.id())) else { return };
        let rels: Vec<String> = unlinked.iter().map(|i| i.rel.clone()).collect();
        self.writer.send(Op::DeleteBatch { root, rels: rels.clone() });
        self.attachments.optimistic_remove_many(vid, &rels);
        self.attachments_sync_selection();
        self.images.forget_index();
        self.deleted = Some(crate::folders::Deleted::for_attachments(unlinked, self.now.get()));
        self.refresh_trash();
        self.sync_after_save();
        if !self.layer_is(crate::layer::Kind::Settings) && !tx.by_keys() {
            self.keys_to_note(tx);
        }
    }

    /// Disarms an expired 2-step unused-attachments cleanup confirmation (`IX-05`, `P-ATT-03`).
    pub(crate) fn poll_attachments(&mut self, _tx: &mut Tx) -> bool {
        let lapse = Duration::from_secs(crate::motion::ARMED_LAPSE_SECS);
        if let Some(t) = self.attachments.clean_armed_at
            && t.elapsed() >= lapse
        {
            self.attachments.clean_armed_at = None;
            return true;
        }
        false
    }

    /// Returns vault-relative paths of all currently visible attachments matching the active Find
    /// query (matching filename, relative path, or any linking note name via `FindMatcher`).
    pub fn attachments_hits(&self) -> Vec<String> {
        let Ok(Some(matcher)) = self.find_matcher() else {
            return Vec::new();
        };
        self.attachments_visible()
            .into_iter()
            .filter(|item| {
                !matcher.find_ranges(&item.name).is_empty()
                    || !matcher.find_ranges(&item.rel).is_empty()
                    || item.backlinks.iter().any(|bl| !matcher.find_ranges(&bl.note_path).is_empty())
            })
            .map(|item| item.rel)
            .collect()
    }

    /// First Find hit index at or after the currently selected attachment (wrapping to 0).
    pub(crate) fn attachments_first_hit(&self, hits: &[String]) -> usize {
        if hits.is_empty() {
            return 0;
        }
        let Some(sel) = self.attachments.selected.as_deref() else {
            return 0;
        };
        let vis = self.attachments_visible();
        let sel_idx = vis.iter().position(|i| i.rel == sel).unwrap_or(0);
        hits.iter()
            .position(|rel| vis.iter().position(|i| i.rel == *rel).is_some_and(|i| i >= sel_idx))
            .unwrap_or(0)
    }

    /// Selects the current Find hit attachment and scrolls it smoothly into view.
    pub(crate) fn attachments_show_hit(&mut self, tx: &mut Tx) {
        let hits = self.attachments_hits();
        if hits.is_empty() {
            return;
        }
        let idx = self.reader.find.cur.min(hits.len() - 1);
        let rel = hits[idx].clone();
        self.attachments.selected = Some(rel.clone());
        tx.scroll_into_view_in("attachments-scroll", tile_key(&rel));
    }

    /// Keyboard handler for the live Attachments Gallery Tab when keyboard focus rests on the
    /// gallery (`focus::NOTE`).
    pub(crate) fn attachments_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let m = ev.mods;
        let plain = m == Mods::default();
        let shift_only = m == Mods { shift: true, ..Mods::default() };
        let cmd_only = (m.cmd || m.ctrl) && !m.alt && !m.shift && !m.logo;
        if cmd_only {
            let is_copy = matches!(&ev.key, Key::Command(c) if c.eq_ignore_ascii_case(&'c'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("c"));
            if is_copy {
                self.attachments_copy_link(tx);
                return true;
            }
            let is_find = matches!(&ev.key, Key::Command(c) if c.eq_ignore_ascii_case(&'f'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f"));
            if is_find {
                self.open_find(tx);
                return true;
            }
            let is_find_next = matches!(&ev.key, Key::Command(c) if c.eq_ignore_ascii_case(&'g'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("g"));
            if is_find_next {
                if self.find_query().is_some() {
                    self.find_step(true, tx);
                } else {
                    self.open_find(tx);
                }
                return true;
            }
            return false;
        }
        if (plain || shift_only) && matches!(&ev.key, Key::Text(t) if t == "?") {
            self.toggle_help(tx);
            return true;
        }
        if (plain && matches!(&ev.key, Key::ContextMenu)) || (shift_only && matches!(&ev.key, Key::Function(10))) {
            if let Some(item) = self.attachments_selected_item() {
                self.open_attachment_menu(&item.rel, (self.view_w.get() * 0.5, 160.0), tx);
            }
            return true;
        }
        if shift_only {
            match &ev.key {
                Key::Text(t) if t == "N" && self.find_query().is_some() => {
                    self.find_step(false, tx);
                    return true;
                }
                Key::Function(3) => {
                    if self.find_query().is_some() {
                        self.find_step(false, tx);
                    } else {
                        self.open_find(tx);
                    }
                    return true;
                }
                _ => return false,
            }
        }
        if !plain {
            return false;
        }
        match &ev.key {
            Key::Escape if self.reader.find.open => {
                self.close_find(tx);
                true
            }
            Key::Text(t) if t == "/" => {
                self.open_find(tx);
                true
            }
            Key::Text(t) if t == "n" && self.find_query().is_some() => {
                self.find_step(true, tx);
                true
            }
            Key::Function(3) => {
                if self.find_query().is_some() {
                    self.find_step(true, tx);
                } else {
                    self.open_find(tx);
                }
                true
            }
            Key::Left => {
                self.attachments_step(-1, 0, tx);
                true
            }
            Key::Right => {
                self.attachments_step(1, 0, tx);
                true
            }
            Key::Up => {
                self.attachments_step(0, -1, tx);
                true
            }
            Key::Down => {
                self.attachments_step(0, 1, tx);
                true
            }
            Key::PageUp => {
                self.attachments_step(0, -3, tx);
                true
            }
            Key::PageDown => {
                self.attachments_step(0, 3, tx);
                true
            }
            Key::Home => {
                self.attachments_home_end(false, tx);
                true
            }
            Key::End => {
                self.attachments_home_end(true, tx);
                true
            }
            Key::Text(t) if t == " " => {
                self.attachments_open_lightbox(tx);
                true
            }
            Key::Enter => {
                self.attachments_jump_primary_note(tx);
                true
            }
            Key::Delete | Key::Backspace => {
                self.attachments_delete_selected(tx);
                true
            }
            _ => false,
        }
    }
}
