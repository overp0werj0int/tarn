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
#[cfg(test)]
pub fn format_item_meta(item: &AttachmentItem) -> String {
    let size = format_bytes(item.size);
    match item.backlinks.len() {
        0 if item.trash_refs > 0 => format!("{size} · In trash"),
        0 => format!("{size} · Unlinked"),
        1 => format!("{size} · 1 note"),
        n => format!("{size} · {n} notes"),
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(name: &str, is_image: bool, size: u64, modified_ns: u128, linked: &[&str]) -> AttachmentItem {
        let rel = format!("{ATTACHMENTS}/{name}");
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        AttachmentItem {
            rel: rel.clone(),
            name: name.to_string(),
            ext,
            is_image,
            size,
            modified_ns,
            backlinks: linked
                .iter()
                .map(|s| AttachmentBacklink {
                    note_path: (*s).to_string(),
                    line: 0,
                    count: 1,
                    excerpt: format!("![{name}]({rel})"),
                })
                .collect(),
            trash_refs: 0,
        }
    }

    #[test]
    fn elide_middle_preserves_extension_and_tail() {
        let mono = |s: &str| s.chars().count() as f32 * 7.0;
        assert_eq!(elide_middle("short.png", 160.0, mono), "short.png");
        let long = "subscription-proration-integration-test.png";
        let out = elide_middle(long, 160.0, mono);
        assert!(mono(&out) <= 160.0, "elided {out:?} exceeds 160 pt");
        assert!(out.starts_with("subscription-"), "keeps prefix: {out:?}");
        assert!(out.contains('…'), "has ellipsis: {out:?}");
        assert!(out.ends_with("test.png"), "preserves tail + extension: {out:?}");
    }

    #[test]
    fn format_bytes_and_summary_match_spec_examples() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(48 * 1024), "48 KB");
        assert_eq!(format_bytes((1.2 * 1024.0 * 1024.0) as u64), "1.2 MB");
        assert_eq!(format_bytes(214 * 1024 * 1024), "214 MB");
        assert_eq!(format_summary(128, 214 * 1024 * 1024), "128 items · 214 MB");
        assert_eq!(format_summary(1, 2048), "1 item · 2.0 KB");
    }

    #[test]
    fn filter_and_sort_orders_all_modes_deterministically() {
        let items = vec![
            mk("zeta.png", true, 500, 100, &["Note.md"]),
            mk("alpha.pdf", false, 5000, 300, &[]),
            mk("beta.jpg", true, 2000, 200, &["A.md", "B.md"]),
        ];

        let by_name = filter_and_sort(&items, AttachmentFilter::All, AttachmentSort::Name);
        assert_eq!(by_name.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["alpha.pdf", "beta.jpg", "zeta.png"]);

        let by_mod = filter_and_sort(&items, AttachmentFilter::All, AttachmentSort::Modified);
        assert_eq!(by_mod.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["alpha.pdf", "beta.jpg", "zeta.png"]);

        let by_size = filter_and_sort(&items, AttachmentFilter::All, AttachmentSort::Size);
        assert_eq!(by_size.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["alpha.pdf", "beta.jpg", "zeta.png"]);

        let imgs = filter_and_sort(&items, AttachmentFilter::Images, AttachmentSort::Size);
        assert_eq!(imgs.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["beta.jpg", "zeta.png"]);

        let files = filter_and_sort(&items, AttachmentFilter::Files, AttachmentSort::Name);
        assert_eq!(files.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["alpha.pdf"]);

        let unlinked = filter_and_sort(&items, AttachmentFilter::Unlinked, AttachmentSort::Name);
        assert_eq!(unlinked.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["alpha.pdf"]);
    }

    #[test]
    fn compute_backlinks_finds_markdown_relative_and_wiki_embeds_skipping_locked() {
        let scanned = vec![
            ScannedAttachment { rel: "Attachments/hero.png".into(), name: "hero.png".into(), ext: "png".into(), is_image: true, size: 100, modified_ns: 1 },
            ScannedAttachment { rel: "Attachments/My Doc.pdf".into(), name: "My Doc.pdf".into(), ext: "pdf".into(), is_image: false, size: 200, modified_ns: 2 },
            ScannedAttachment { rel: "Attachments/orphan.png".into(), name: "orphan.png".into(), ext: "png".into(), is_image: true, size: 50, modified_ns: 3 },
        ];
        let mut files = BTreeMap::new();
        files.insert("Home.md".into(), "![Hero](Attachments/hero.png)\n[Spec](Attachments/My%20Doc.pdf)\n".into());
        files.insert("Docs/Sub.md".into(), "See ![](../Attachments/hero.png) and ![[My Doc.pdf]].\n```\n![fake](Attachments/orphan.png)\n```\n".into());
        files.insert("Secret.md".into(), format!("{}\n![x](Attachments/orphan.png)\n", crate::lock::MAGIC));

        let links = compute_backlinks(&scanned, &files);
        let hero = links.get("Attachments/hero.png").expect("hero backlinks");
        assert_eq!(hero.len(), 2);
        assert_eq!(hero[0].note_path, "Docs/Sub.md");
        assert_eq!(hero[0].line, 0);
        assert_eq!(hero[0].count, 1);
        assert_eq!(hero[0].excerpt, "See ![](../Attachments/hero.png) and ![[My Doc.pdf]].");
        assert_eq!(hero[1].note_path, "Home.md");
        assert_eq!(hero[1].line, 0);
        assert_eq!(hero[1].excerpt, "![Hero](Attachments/hero.png)");

        let doc = links.get("Attachments/My Doc.pdf").expect("pdf backlinks");
        assert_eq!(doc.iter().map(|b| (b.note_path.as_str(), b.line)).collect::<Vec<_>>(), vec![("Docs/Sub.md", 0), ("Home.md", 1)]);
        assert!(!links.contains_key("Attachments/orphan.png"));
    }

    #[test]
    fn markdown_link_encodes_spaces_and_distinguishes_images_from_files() {
        let img = mk("My Shot.png", true, 100, 1, &[]);
        assert_eq!(markdown_link(&img), "![My Shot](Attachments/My%20Shot.png)");
        let pdf = mk("Q4 Report.pdf", false, 200, 1, &[]);
        assert_eq!(markdown_link(&pdf), "[Q4 Report.pdf](Attachments/Q4%20Report.pdf)");
    }

    #[test]
    fn grid_step_navigates_rows_and_clamps_partial_last_row() {
        // 5 items in a 3-column grid:
        // [0, 1, 2]
        // [3, 4]
        assert_eq!(grid_step(None, 5, 3, 1, 0), Some(0));
        assert_eq!(grid_step(Some(0), 5, 3, 1, 0), Some(1));
        assert_eq!(grid_step(Some(2), 5, 3, 0, 1), Some(4)); // clamps to partial last row
        assert_eq!(grid_step(Some(4), 5, 3, 0, -1), Some(1));
        assert_eq!(grid_step(Some(1), 5, 3, 0, -1), Some(1)); // stays in top row
        assert_eq!(grid_step(Some(4), 5, 3, 0, 1), Some(4));  // stays in bottom row
    }

    #[test]
    fn gallery_tab_end_to_end_navigation_filters_sort_lightbox_jump_copy_and_trash_undo() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-att-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        let att_dir = vault.join("Attachments");
        std::fs::create_dir_all(&att_dir).unwrap();
        // SAFETY: caller holds `scroll_tests::ENV`.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }

        // Real 1x1 PNG bytes for async thumbnail decode & lightbox verification.
        let png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
            0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
            0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
            0x42, 0x60, 0x82,
        ];
        // Write 3 distinct attachments: a linked PNG, a large unlinked PDF, and a long-named linked PNG.
        let long_png = "subscription-proration-integration-test.png";
        std::fs::write(att_dir.join("alpha.png"), png).unwrap();
        std::fs::write(att_dir.join("spec.pdf"), vec![b'P'; 4096]).unwrap();
        std::fs::write(att_dir.join(long_png), [png, &[0u8; 512]].concat()).unwrap();
        std::fs::write(
            vault.join("Overview.md"),
            format!("# Overview\n\n![alpha](Attachments/alpha.png)\n![long](Attachments/{long_png})\n"),
        )
        .unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_file("Overview.md", None, tx);
        });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }

        // 1. Clicking `dir:Attachments` in the sidebar tree opens the Gallery Tab (`TabKind::Attachments`).
        let att_row = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dir:Attachments") && !e.exiting)
            .expect("dir:Attachments in vault tree");
        let (ax, ay) = (att_row.rect[0] + att_row.rect[2] * 0.5, att_row.rect[1] + att_row.rect[3] * 0.5);
        rt.pointer_move(ax, ay);
        rt.pointer_down(ax, ay);
        rt.pointer_up(ax, ay);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.active_tab_kind(), Some(TabKind::Attachments));
        let els = rt.elements();
        assert!(rt.state.shelf().contains(&crate::app::Shelved::Attachments));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("tabs-menu-btn") && !e.exiting));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("att-gallery") && !e.exiting));
        let thumb0 = els
            .iter()
            .find(|e| e.key.as_deref() == Some("att-thumb:Attachments|alpha.png") && !e.exiting)
            .expect("alpha.png thumbnail");
        assert!((thumb0.rect[2] - 160.0).abs() < 0.5 && (thumb0.rect[3] - 120.0).abs() < 0.5, "4:3 160x120 tile: {:?}", thumb0.rect);

        // Long filename is middle-elided while preserving extension; no duplicate metadata row under tiles.
        let long_name = els
            .iter()
            .find(|e| e.key.as_deref() == Some("att-name:2") && !e.exiting)
            .and_then(|e| e.text.clone())
            .expect("elided long filename");
        assert!(long_name.contains('…') && long_name.ends_with(".png"), "expected middle-elided .png, got {long_name:?}");
        assert!(
            els.iter().all(|e| e.key.as_deref() != Some("att-meta:0") || e.exiting),
            "per-tile metadata row must be removed (shown in outline inspector instead)",
        );

        // Selection outline encloses only the filename pill, not the thumbnail image.
        let name_wrap0 = els
            .iter()
            .find(|e| e.key.as_deref() == Some("att-name-wrap:0") && !e.exiting)
            .expect("filename wrapper 0");
        let sel0 = els
            .iter()
            .find(|e| e.key.as_deref() == Some("att-selection") && !e.exiting)
            .expect("att-selection");
        assert!(
            (sel0.rect[1] - name_wrap0.rect[1]).abs() < 1.0 && (sel0.rect[3] - name_wrap0.rect[3]).abs() < 1.0,
            "selection outline must frame only filename pill: sel={:?} name={:?} thumb={:?}",
            sel0.rect, name_wrap0.rect, thumb0.rect,
        );
        assert!(
            sel0.rect[1] >= thumb0.rect[1] + thumb0.rect[3],
            "selection outline must not overlap the thumbnail image",
        );

        // Total layout summary sits in the outline footer, not the top bar.
        let sum_el = els
            .iter()
            .find(|e| e.key.as_deref() == Some("att-summary") && !e.exiting)
            .expect("att-summary in outline footer");
        assert!(
            sum_el.path.contains("/outline/") && !sum_el.path.contains("/titlebar/"),
            "att-summary must live in the outline footer, got path={}",
            sum_el.path,
        );

        // 2. Sort dropdown (`att-sort-btn` -> `att-sort-size`) puts `spec.pdf` (4096 B) first.
        let sort_btn = els
            .iter()
            .find(|e| e.key.as_deref() == Some("att-sort-btn") && !e.exiting)
            .expect("Sort dropdown button");
        rt.pointer_move(sort_btn.rect[0] + 10.0, sort_btn.rect[1] + 10.0);
        rt.pointer_down(sort_btn.rect[0] + 10.0, sort_btn.rect[1] + 10.0);
        rt.pointer_up(sort_btn.rect[0] + 10.0, sort_btn.rect[1] + 10.0);
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let size_item = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("att-sort-size") && !e.exiting)
            .expect("Size sort menu item");
        rt.pointer_move(size_item.rect[0] + 12.0, size_item.rect[1] + 10.0);
        rt.pointer_down(size_item.rect[0] + 12.0, size_item.rect[1] + 10.0);
        rt.pointer_up(size_item.rect[0] + 12.0, size_item.rect[1] + 10.0);
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let first_by_size = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("att-name:0") && !e.exiting)
            .and_then(|e| e.text);
        assert_eq!(first_by_size.as_deref(), Some("spec.pdf"));

        // Filter dropdown (`att-filter-btn` -> `att-filter-unlinked`) shows only `spec.pdf` (`1 item · 4.0 KB`).
        let filter_btn = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("att-filter-btn") && !e.exiting)
            .expect("Filter dropdown button");
        rt.pointer_move(filter_btn.rect[0] + 10.0, filter_btn.rect[1] + 10.0);
        rt.pointer_down(filter_btn.rect[0] + 10.0, filter_btn.rect[1] + 10.0);
        rt.pointer_up(filter_btn.rect[0] + 10.0, filter_btn.rect[1] + 10.0);
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let unlinked_item = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("att-filter-unlinked") && !e.exiting)
            .expect("Unlinked filter menu item");
        rt.pointer_move(unlinked_item.rect[0] + 12.0, unlinked_item.rect[1] + 10.0);
        rt.pointer_down(unlinked_item.rect[0] + 12.0, unlinked_item.rect[1] + 10.0);
        rt.pointer_up(unlinked_item.rect[0] + 12.0, unlinked_item.rect[1] + 10.0);
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let unlinked_summary = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("att-summary") && !e.exiting)
            .and_then(|e| e.text);
        assert_eq!(unlinked_summary.as_deref(), Some("1 item · 4.0 KB"));

        // Switch back to All + Name sort, verify arrow-key navigation moves `Highlight::spatial`.
        rt.update(|s, tx| {
            s.set_attachment_filter(AttachmentFilter::All);
            s.set_attachment_sort(AttachmentSort::Name);
            s.attachments.selected = Some("Attachments/alpha.png".into());
            s.keys_to_note(tx);
        });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let sel_before = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("att-selection") && !e.exiting)
            .expect("att-selection before")
            .rect;
        let foc = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            rt.state.attachments.selected.as_deref(),
            Some("Attachments/spec.pdf"),
            "focused={foc:?} tab={:?} vis={:?}",
            rt.state.active_tab_kind(),
            rt.state.attachments_visible().iter().map(|i| i.rel.clone()).collect::<Vec<_>>()
        );
        let sel_after = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("att-selection") && !e.exiting)
            .expect("att-selection after")
            .rect;
        assert!(sel_after[0] > sel_before[0] + 150.0, "spatial highlight moved right: {sel_before:?} -> {sel_after:?}");

        // 3. Space on an image opens the shared Lightbox (`MiniCard`), Esc closes it.
        rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.attachments.selected.as_deref(), Some("Attachments/alpha.png"));
        rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.layer_is(crate::layer::Kind::Lightbox), "Space opens shared Lightbox");
        let lb_els = rt.elements();
        assert!(lb_els.iter().any(|e| e.key.as_deref() == Some("lightbox-card") && !e.exiting));
        assert!(!lb_els.iter().any(|e| e.key.as_deref() == Some("lightbox-edit") && !e.exiting), "Gallery lightbox hides Edit Markdown");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.layer().is_none(), "Esc closes Lightbox");

        // 4. Ctrl+C copies the relative Markdown image link.
        rt.key(KeyEvent {
            key: Key::Command('c'),
            mods: Mods { cmd: true, ctrl: true, ..Mods::default() },
        });
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.reader.toast.as_ref().map(|(m, _)| m.as_str()), Some("Copied Markdown link"));

        // 5. Enter jumps to the primary linking note (`Overview.md`).
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.active_tab_kind(), Some(TabKind::Note("Overview.md".into())));

        // 6. Reopen Gallery, Delete moves `spec.pdf` to `.trash/`, Undo restores it cleanly.
        rt.update(|s, tx| {
            s.open_attachments(tx);
            s.attachments.selected = Some("Attachments/spec.pdf".into());
        });
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        rt.key(KeyEvent { key: Key::Delete, mods: Mods::default() });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!att_dir.join("spec.pdf").exists(), "Delete moved spec.pdf out of Attachments/");
        assert!(vault.join(".trash/Attachments - spec.pdf").is_file(), "spec.pdf landed in .trash/");
        assert!(rt.state.deleted.is_some(), "Undo toast armed");

        rt.update(|s, tx| s.undo_delete(tx));
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(att_dir.join("spec.pdf").is_file(), "Undo restored spec.pdf to Attachments/");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Builds a minimal valid JPEG with a `w × h` SOF0 frame and an optional APP1 EXIF block.
    fn make_test_jpeg(w: u16, h: u16, make: Option<&str>, model: Option<&str>, dt_orig: Option<&str>, big_endian: bool) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        if make.is_some() || model.is_some() || dt_orig.is_some() {
            let mut tiff = Vec::new();
            let push_u16 = |v: &mut Vec<u8>, x: u16| {
                v.extend_from_slice(&if big_endian { x.to_be_bytes() } else { x.to_le_bytes() });
            };
            let push_u32 = |v: &mut Vec<u8>, x: u32| {
                v.extend_from_slice(&if big_endian { x.to_be_bytes() } else { x.to_le_bytes() });
            };
            tiff.extend_from_slice(if big_endian { b"MM" } else { b"II" });
            push_u16(&mut tiff, 42);
            push_u32(&mut tiff, 8); // IFD0 offset

            let ifd0_count = make.is_some() as u16 + model.is_some() as u16 + dt_orig.is_some() as u16;
            push_u16(&mut tiff, ifd0_count);
            let mut extra_data = Vec::new();
            let mut next_off = 8 + 2 + ifd0_count as u32 * 12 + 4;
            let mut write_ascii = |tiff: &mut Vec<u8>, tag: u16, s: &str| {
                let mut bytes = s.as_bytes().to_vec();
                bytes.push(0);
                push_u16(tiff, tag);
                push_u16(tiff, 2); // ASCII
                push_u32(tiff, bytes.len() as u32);
                if bytes.len() <= 4 {
                    let mut pad = [0u8; 4];
                    pad[..bytes.len()].copy_from_slice(&bytes);
                    tiff.extend_from_slice(&pad);
                } else {
                    push_u32(tiff, next_off);
                    next_off += bytes.len() as u32;
                    extra_data.extend_from_slice(&bytes);
                }
            };
            if let Some(m) = make {
                write_ascii(&mut tiff, 0x010F, m);
            }
            if let Some(m) = model {
                write_ascii(&mut tiff, 0x0110, m);
            }
            let exif_ifd_off = if dt_orig.is_some() {
                let off = next_off;
                push_u16(&mut tiff, 0x8769);
                push_u16(&mut tiff, 4); // LONG
                push_u32(&mut tiff, 1);
                push_u32(&mut tiff, off);
                Some(off)
            } else {
                None
            };
            push_u32(&mut tiff, 0); // next IFD
            tiff.extend_from_slice(&extra_data);

            if let (Some(dt), Some(sub_off)) = (dt_orig, exif_ifd_off) {
                assert_eq!(tiff.len() as u32, sub_off);
                let mut dt_bytes = dt.as_bytes().to_vec();
                dt_bytes.push(0);
                let dt_off = sub_off + 2 + 12 + 4;
                push_u16(&mut tiff, 1);
                push_u16(&mut tiff, 0x9003);
                push_u16(&mut tiff, 2);
                push_u32(&mut tiff, dt_bytes.len() as u32);
                push_u32(&mut tiff, dt_off);
                push_u32(&mut tiff, 0);
                tiff.extend_from_slice(&dt_bytes);
            }

            let mut app1 = b"Exif\0\0".to_vec();
            app1.extend_from_slice(&tiff);
            let seg_len = (app1.len() + 2) as u16;
            out.extend_from_slice(&[0xFF, 0xE1]);
            out.extend_from_slice(&seg_len.to_be_bytes());
            out.extend_from_slice(&app1);
        }
        // SOF0 segment: length=11, precision=8, height, width, 1 component
        out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08]);
        out.extend_from_slice(&h.to_be_bytes());
        out.extend_from_slice(&w.to_be_bytes());
        out.extend_from_slice(&[0x01, 0x01, 0x11, 0x00, 0xFF, 0xD9]);
        out
    }

    #[test]
    fn parse_image_details_reads_all_formats_exif_and_survives_malformed_bytes() {
        // 1. JPEG little-endian EXIF + dimensions
        let jpg_le = make_test_jpeg(1920, 1080, Some("Fujifilm"), Some("X100VI"), Some("2026:03:14 10:22:05"), false);
        let d_le = parse_image_details("jpg", &jpg_le);
        assert_eq!(d_le.dimensions, Some((1920, 1080)));
        assert_eq!(d_le.exif_camera.as_deref(), Some("Fujifilm X100VI"));
        assert_eq!(d_le.exif_date.as_deref(), Some("2026-03-14 10:22"));

        // 2. JPEG big-endian EXIF where Model already begins with Make (no duplicate prefix)
        let jpg_be = make_test_jpeg(800, 600, Some("Canon"), Some("Canon EOS R5"), Some("2025:11:02 18:05:00"), true);
        let d_be = parse_image_details("jpeg", &jpg_be);
        assert_eq!(d_be.dimensions, Some((800, 600)));
        assert_eq!(d_be.exif_camera.as_deref(), Some("Canon EOS R5"));
        assert_eq!(d_be.exif_date.as_deref(), Some("2025-11-02 18:05"));

        // 3. GIF89a
        let gif = b"GIF89a\x40\x01\xf0\x00\x00\x00\x00";
        assert_eq!(parse_image_details("gif", gif).dimensions, Some((320, 240)));

        // 4. WebP VP8X (640 x 480 -> w-1=639=0x027F, h-1=479=0x01DF)
        let webp = b"RIFF\x1e\x00\x00\x00WEBPVP8X\x0a\x00\x00\x00\x00\x00\x00\x00\x7f\x02\x00\xdf\x01\x00";
        assert_eq!(parse_image_details("webp", webp).dimensions, Some((640, 480)));

        // 5. BMP (128 x 64)
        let mut bmp = vec![0u8; 26];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&128i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-64i32).to_le_bytes());
        assert_eq!(parse_image_details("bmp", &bmp).dimensions, Some((128, 64)));

        // 6. SVG width/height and viewBox fallback
        let svg1 = br#"<svg xmlns="http://www.w3.org/2000/svg" width="400px" height="250px"></svg>"#;
        assert_eq!(parse_image_details("svg", svg1).dimensions, Some((400, 250)));
        let svg2 = br#"<svg viewBox="0 0 1024 512"></svg>"#;
        assert_eq!(parse_image_details("svg", svg2).dimensions, Some((1024, 512)));

        // 7. AVIF (ftyp + meta -> iprp -> ipco -> ispe)
        let mut ispe = Vec::new();
        ispe.extend_from_slice(&20u32.to_be_bytes());
        ispe.extend_from_slice(b"ispe");
        ispe.extend_from_slice(&0u32.to_be_bytes());
        ispe.extend_from_slice(&1440u32.to_be_bytes());
        ispe.extend_from_slice(&900u32.to_be_bytes());
        let wrap = |tag: &[u8; 4], full: bool, body: &[u8]| {
            let extra = if full { 4 } else { 0 };
            let mut v = Vec::new();
            v.extend_from_slice(&((8 + extra + body.len()) as u32).to_be_bytes());
            v.extend_from_slice(tag);
            if full {
                v.extend_from_slice(&0u32.to_be_bytes());
            }
            v.extend_from_slice(body);
            v
        };
        let mut avif = wrap(b"ftyp", false, b"avif\0\0\0\0avif");
        avif.extend_from_slice(&wrap(b"meta", true, &wrap(b"iprp", false, &wrap(b"ipco", false, &ispe))));
        assert_eq!(parse_image_details("avif", &avif).dimensions, Some((1440, 900)));

        // 8. Truncated / corrupted inputs never panic
        for bad in [
            &[][..],
            &[0xFF][..],
            &[0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x01][..],
            b"\x89PNG\r\n\x1a\n\x00\x00\x00",
            b"RIFF\xFF\xFF\xFF\xFFWEBPVP8 \xFF\xFF\xFF\xFF",
            b"II*\0\xFF\xFF\xFF\xFF",
        ] {
            let _ = parse_image_details("jpg", bad);
            let _ = parse_tiff_exif(bad);
        }
    }

    #[test]
    fn attachment_detail_rows_omits_empty_keys_automatically() {
        let img = mk("shot.jpg", true, 2048, 1_700_000_000_000_000_000, &[]);
        let full = AttachmentDetails {
            dimensions: Some((1920, 1080)),
            exif_camera: Some("Apple iPhone 15".into()),
            exif_date: Some("2026-03-14 10:22".into()),
        };
        let keys: Vec<&str> = attachment_detail_rows(&img, &full).into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys, vec!["Dimensions", "Size", "Modified", "Format", "Path", "Camera", "Taken"]);

        let plain = AttachmentItem {
            rel: "Attachments/readme".into(),
            name: "readme".into(),
            ext: String::new(),
            is_image: false,
            size: 128,
            modified_ns: 0,
            backlinks: Vec::new(),
            trash_refs: 0,
        };
        let plain_keys: Vec<&str> = attachment_detail_rows(&plain, &AttachmentDetails::default())
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(plain_keys, vec!["Size", "Path"]);
    }

    #[test]
    fn inspector_shows_linked_from_excerpts_details_footer_and_jumps_to_image_line() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-att-insp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        let att_dir = vault.join("Attachments");
        std::fs::create_dir_all(vault.join("Docs")).unwrap();
        std::fs::create_dir_all(&att_dir).unwrap();
        // SAFETY: caller holds `scroll_tests::ENV`.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }

        let jpg = make_test_jpeg(640, 480, Some("Fujifilm"), Some("X100VI"), Some("2026:03:14 10:22:05"), false);
        std::fs::write(att_dir.join("photo.jpg"), &jpg).unwrap();
        std::fs::write(att_dir.join("notes.txt"), b"plain text note").unwrap();

        let mut long_md = String::from("# Long Note\n\n");
        for i in 0..45 {
            long_md.push_str(&format!("Paragraph {i} filler line with enough words to create vertical scroll height.\n\n"));
        }
        let img_line = long_md.lines().count();
        long_md.push_str("See ![Photo](Attachments/photo.jpg) below.\n\nTrailing paragraph.\n");
        std::fs::write(vault.join("LongNote.md"), &long_md).unwrap();
        std::fs::write(
            vault.join("Docs/Guide.md"),
            "# Guide\n\nFirst ![](../Attachments/photo.jpg)\n\nSecond ![[photo.jpg]]\n",
        )
        .unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_file("LongNote.md", None, tx);
            s.mode = crate::app::Mode::Preview;
            s.persist.right_open = false;
        });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }

        // Open Gallery Tab: right 236 pt inspector opens automatically without mutating note `right_open`.
        rt.update(|s, tx| s.open_attachments(tx));
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.state.persist.right_open, "note outline pref stays untouched");
        // Select photo.jpg explicitly (sort by Name puts notes.txt first, photo.jpg second).
        rt.update(|s, tx| s.attachments_select("Attachments/photo.jpg", tx));
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }

        let els = rt.elements();
        let panel = els
            .iter()
            .find(|e| e.key.as_deref() == Some("outline") && !e.exiting)
            .expect("236 pt right inspector panel");
        assert!((panel.rect[2] - 236.0).abs() < 0.5, "inspector width must be 236 pt: {:?}", panel.rect);

        // Every focusable stop inside `/outline/` resolves to `Pane::Outline`.
        for e in els.iter().filter(|e| e.focusable && !e.exiting && e.path.contains("/outline/")) {
            let k = e.key.as_deref().unwrap_or("");
            assert_eq!(crate::focus::stop(k), Some(crate::focus::Pane::Outline), "inspector stop {k:?} must be Pane::Outline");
        }

        let txt = |k: &str| {
            els.iter()
                .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
                .and_then(|e| e.text.clone())
        };
        assert_eq!(txt("insp-linked-header").as_deref(), Some("LINKED FROM · 2"));
        assert_eq!(txt("insp-bl-excerpt-0").as_deref(), Some("First ![](../Attachments/photo.jpg)"));
        assert_eq!(txt("insp-bl-excerpt-1").as_deref(), Some("See ![Photo](Attachments/photo.jpg) below."));
        assert_eq!(txt("insp-val-dimensions").as_deref(), Some("640 × 480"));
        assert_eq!(txt("insp-val-format").as_deref(), Some("JPEG"));
        assert_eq!(txt("insp-val-path").as_deref(), Some("Attachments/photo.jpg"));
        assert_eq!(txt("insp-val-camera").as_deref(), Some("Fujifilm X100VI"));
        assert_eq!(txt("insp-val-taken").as_deref(), Some("2026-03-14 10:22"));
        assert!(els.iter().all(|e| e.key.as_deref() != Some("insp-copy-link") || e.exiting), "Copy link button removed from outline footer");
        assert!(els.iter().all(|e| e.key.as_deref() != Some("insp-reveal") || e.exiting), "Show file button removed from outline footer");
        assert!(els.iter().any(|e| e.key.as_deref() == Some("att-summary") && !e.exiting && e.path.contains("/outline/")));
        assert_eq!(
            rt.state.attachments_reveal_url().as_deref(),
            Some(format!("file://{}", att_dir.display()).as_str()),
        );

        // Selecting unlinked non-image `notes.txt` omits empty Dimensions/Camera/Taken keys automatically.
        rt.update(|s, tx| s.attachments_select("Attachments/notes.txt", tx));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let els_txt = rt.elements();
        assert!(els_txt.iter().all(|e| e.key.as_deref() != Some("insp-val-dimensions") || e.exiting));
        assert!(els_txt.iter().all(|e| e.key.as_deref() != Some("insp-val-camera") || e.exiting));
        assert!(els_txt.iter().all(|e| e.key.as_deref() != Some("insp-val-taken") || e.exiting));
        assert_eq!(
            els_txt.iter().find(|e| e.key.as_deref() == Some("insp-linked-header") && !e.exiting).and_then(|e| e.text.as_deref()),
            Some("LINKED FROM · 0"),
        );

        // Right-click menu on `photo.jpg` exposes `Copy link` & `Show in folder`; clicking `Copy link` toasts.
        rt.update(|s, tx| s.open_attachment_menu("Attachments/photo.jpg", (400.0, 260.0), tx));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let menu_els = rt.elements();
        assert!(menu_els.iter().any(|e| e.key.as_deref() == Some("menu-att-reveal") && !e.exiting));
        let copy_item = menu_els
            .iter()
            .find(|e| e.key.as_deref() == Some("menu-att-copy") && !e.exiting)
            .expect("menu-att-copy");
        rt.pointer_move(copy_item.rect[0] + 12.0, copy_item.rect[1] + 10.0);
        rt.pointer_down(copy_item.rect[0] + 12.0, copy_item.rect[1] + 10.0);
        rt.pointer_up(copy_item.rect[0] + 12.0, copy_item.rect[1] + 10.0);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.reader.toast.as_ref().map(|(m, _)| m.as_str()), Some("Copied Markdown link"));

        // Click `insp-bl-1` (`LongNote.md`) in Preview mode -> jumps to note and scrolls down to image line!
        let bl1 = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("insp-bl-1") && !e.exiting)
            .expect("insp-bl-1");
        rt.pointer_move(bl1.rect[0] + 20.0, bl1.rect[1] + 10.0);
        rt.pointer_down(bl1.rect[0] + 20.0, bl1.rect[1] + 10.0);
        rt.pointer_up(bl1.rect[0] + 20.0, bl1.rect[1] + 10.0);
        for _ in 0..25 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.active_tab_kind(), Some(TabKind::Note("LongNote.md".into())));
        let preview_scroll = rt.state.reader.scroll.get()[0];
        assert!(preview_scroll > 200.0, "Preview should scroll down to image line, got scroll={preview_scroll}");

        // Switch to Source mode, reopen Gallery, click `insp-bl-1` -> caret lands on exact image line!
        rt.update(|s, tx| {
            s.mode = crate::app::Mode::Source;
            s.open_attachments(tx);
            s.attachments.selected = Some("Attachments/photo.jpg".into());
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let bl1_src = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("insp-bl-1") && !e.exiting)
            .expect("insp-bl-1 in source");
        rt.pointer_move(bl1_src.rect[0] + 20.0, bl1_src.rect[1] + 10.0);
        rt.pointer_down(bl1_src.rect[0] + 20.0, bl1_src.rect[1] + 10.0);
        rt.pointer_up(bl1_src.rect[0] + 20.0, bl1_src.rect[1] + 10.0);
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.active_tab_kind(), Some(TabKind::Note("LongNote.md".into())));
        let caret = rt.state.edits.get("LongNote.md").expect("LongNote edit").focus;
        assert_eq!(md::line_col(rt.state.active_text(), caret).0, img_line, "Source caret lands on exact image line");

        // Switch to Map mode, reopen Gallery, click `insp-bl-1` -> Map selects the image line's node!
        rt.update(|s, tx| {
            s.mode = crate::app::Mode::Map;
            s.open_attachments(tx);
            s.attachments.selected = Some("Attachments/photo.jpg".into());
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let bl1_map = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("insp-bl-1") && !e.exiting)
            .expect("insp-bl-1 in map");
        rt.pointer_move(bl1_map.rect[0] + 20.0, bl1_map.rect[1] + 10.0);
        rt.pointer_down(bl1_map.rect[0] + 20.0, bl1_map.rect[1] + 10.0);
        rt.pointer_up(bl1_map.rect[0] + 20.0, bl1_map.rect[1] + 10.0);
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.active_tab_kind(), Some(TabKind::Note("LongNote.md".into())));
        let map_sel = rt.state.map_selected();
        let tree = rt.state.map_tree();
        assert!(
            tree.nodes[map_sel].own.contains(&img_line),
            "Map selected node {:?} should contain image line {img_line}",
            tree.nodes[map_sel].own,
        );

        // Toggle inspector closed & open via `toggle-right` on Gallery Tab.
        rt.update(|s, tx| s.open_attachments(tx));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt.update(|s, tx| s.toggle_right(tx));
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.state.attachments.inspector_open);
        assert!(rt.elements().into_iter().all(|e| e.key.as_deref() != Some("outline") || e.exiting));
        rt.update(|s, tx| s.toggle_right(tx));
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.attachments.inspector_open);
        assert!(rt.elements().into_iter().any(|e| e.key.as_deref() == Some("outline") && !e.exiting));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trash_notes_protect_attachments_from_unlinked_flag_and_cleanup() {
        let scanned = vec![
            ScannedAttachment { rel: "Attachments/live.png".into(), name: "live.png".into(), ext: "png".into(), is_image: true, size: 100, modified_ns: 1 },
            ScannedAttachment { rel: "Attachments/trashed-direct.png".into(), name: "trashed-direct.png".into(), ext: "png".into(), is_image: true, size: 100, modified_ns: 2 },
            ScannedAttachment { rel: "Attachments/trashed-sub.png".into(), name: "trashed-sub.png".into(), ext: "png".into(), is_image: true, size: 100, modified_ns: 3 },
            ScannedAttachment { rel: "Attachments/trashed-legacy.png".into(), name: "trashed-legacy.png".into(), ext: "png".into(), is_image: true, size: 100, modified_ns: 4 },
            ScannedAttachment { rel: "Attachments/trashed-wiki.png".into(), name: "trashed-wiki.png".into(), ext: "png".into(), is_image: true, size: 100, modified_ns: 5 },
            ScannedAttachment { rel: "Attachments/orphan.png".into(), name: "orphan.png".into(), ext: "png".into(), is_image: true, size: 120, modified_ns: 6 },
        ];
        let mut live = BTreeMap::new();
        live.insert("Home.md".into(), "![live](Attachments/live.png)\n".into());
        let trash_notes = vec![
            ("Deleted.md".to_string(), "![direct](Attachments/trashed-direct.png)\n".to_string()),
            ("Docs/Sub.md".to_string(), "![sub](../Attachments/trashed-sub.png)\n".to_string()),
            ("Legacy.md".to_string(), "![legacy](../../Attachments/trashed-legacy.png)\n".to_string()),
            ("Archive/Old.md".to_string(), "Embed ![[trashed-wiki.png]]\n".to_string()),
            ("Locked.md".to_string(), format!("{}\n![x](Attachments/orphan.png)\n", crate::lock::MAGIC)),
        ];

        let backlinks = compute_backlinks(&scanned, &live);
        let trash_refs = compute_trash_refs(&scanned, &trash_notes);
        let items: Vec<AttachmentItem> = scanned
            .iter()
            .map(|s| {
                AttachmentItem::from_scanned(
                    s,
                    backlinks.get(&s.rel).cloned().unwrap_or_default(),
                    trash_refs.get(&s.rel).copied().unwrap_or(0),
                )
            })
            .collect();
        let inv = AttachmentsInventory::from_items(items);

        assert_eq!(inv.unlinked_count, 1, "only orphan.png is unlinked: {:?}", inv.items);
        assert_eq!(inv.unlinked_bytes, 120);
        let by_name = |n: &str| inv.items.iter().find(|i| i.name == n).unwrap();
        assert!(!by_name("live.png").is_unlinked());
        assert!(!by_name("trashed-direct.png").is_unlinked());
        assert!(!by_name("trashed-sub.png").is_unlinked());
        assert!(!by_name("trashed-legacy.png").is_unlinked());
        assert!(!by_name("trashed-wiki.png").is_unlinked());
        assert_eq!(format_item_meta(by_name("trashed-direct.png")), "100 B · In trash");
        assert!(by_name("orphan.png").is_unlinked());
        assert_eq!(format_item_meta(by_name("orphan.png")), "120 B · Unlinked");
    }

    #[test]
    fn unlinked_badge_and_two_step_cleanup_in_gallery_and_settings_respect_trash() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-att-p03-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        let att_dir = vault.join("Attachments");
        std::fs::create_dir_all(&att_dir).unwrap();
        // SAFETY: caller holds `scroll_tests::ENV`.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }

        let png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
            0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
            0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
            0x42, 0x60, 0x82,
        ];
        std::fs::write(att_dir.join("live.png"), png).unwrap();
        std::fs::write(att_dir.join("trashed-ref.png"), png).unwrap();
        std::fs::write(att_dir.join("orphan-a.png"), png).unwrap();
        std::fs::write(att_dir.join("orphan-b.txt"), b"unused attachment payload").unwrap();
        std::fs::write(vault.join("Home.md"), "# Home\n\n![live](Attachments/live.png)\n").unwrap();
        std::fs::write(vault.join("TempNote.md"), "# Temp\n\n![trashed](Attachments/trashed-ref.png)\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_file("TempNote.md", None, tx);
            // Delete TempNote.md to `.trash/` — its attachment `trashed-ref.png` must stay protected!
            s.delete_note();
        });
        rt.state.writer.wait(Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(1.0, tx);
            s.open_attachments(tx);
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }

        // 1. Quiet `Unlinked` badge appears ONLY on truly unlinked tiles (never on live or trashed-ref).
        let els = rt.elements();
        assert!(els.iter().any(|e| e.key.as_deref() == Some("att-unlinked:Attachments|orphan-a.png") && !e.exiting));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("att-unlinked:Attachments|orphan-b.txt") && !e.exiting));
        assert!(els.iter().all(|e| e.key.as_deref() != Some("att-unlinked:Attachments|live.png") || e.exiting));
        assert!(els.iter().all(|e| e.key.as_deref() != Some("att-unlinked:Attachments|trashed-ref.png") || e.exiting));

        // Selecting trashed-ref.png shows Trash protection message in inspector.
        rt.update(|s, tx| s.attachments_select("Attachments/trashed-ref.png", tx));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let insp_empty = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("insp-linked-empty") && !e.exiting)
            .and_then(|e| e.text);
        assert_eq!(insp_empty.as_deref(), Some("Referenced by a note in Trash."));

        // 2. Switch to Unlinked filter -> action bar shows `"Clean unused attachments (2)"`.
        rt.update(|s, _| s.set_attachment_filter(AttachmentFilter::Unlinked));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("att-unlinked-bar") && !e.exiting));
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("att-clean-unlinked") && !e.exiting));
        assert_eq!(crate::focus::stop("att-clean-unlinked"), Some(crate::focus::Pane::Note));

        // 1st press arms confirmation without removing any file.
        rt.update(|s, tx| s.clean_unused_attachments_press(tx));
        assert!(rt.state.attachments.clean_armed());
        assert!(att_dir.join("orphan-a.png").is_file());
        assert!(att_dir.join("orphan-b.txt").is_file());

        // Armed state lapses automatically after ARMED_LAPSE_SECS.
        rt.update(|s, tx| {
            s.attachments.clean_armed_at = Some(Instant::now() - Duration::from_secs(crate::motion::ARMED_LAPSE_SECS + 1));
            assert!(s.poll_attachments(tx));
            assert!(!s.attachments.clean_armed());
        });

        // Re-arm and confirm -> sweeps ONLY orphan-a.png and orphan-b.txt to .trash/, protecting live & trashed-ref!
        rt.update(|s, tx| {
            s.clean_unused_attachments_press(tx);
            assert!(s.attachments.clean_armed());
            s.clean_unused_attachments_press(tx);
        });
        rt.state.writer.wait(Duration::from_secs(2));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(att_dir.join("live.png").is_file(), "live attachment untouched");
        assert!(att_dir.join("trashed-ref.png").is_file(), "trashed-note attachment untouched");
        assert!(!att_dir.join("orphan-a.png").exists(), "orphan-a moved to .trash/");
        assert!(!att_dir.join("orphan-b.txt").exists(), "orphan-b moved to .trash/");
        assert!(vault.join(".trash/Attachments - orphan-a.png").is_file());
        assert!(vault.join(".trash/Attachments - orphan-b.txt").is_file());
        assert!(rt.state.deleted.is_some(), "Undo toast armed after cleanup sweep");

        // Undo restores BOTH cleaned attachments back into Attachments/.
        rt.update(|s, tx| s.undo_delete(tx));
        rt.state.writer.wait(Duration::from_secs(2));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(att_dir.join("orphan-a.png").is_file(), "Undo restored orphan-a.png");
        assert!(att_dir.join("orphan-b.txt").is_file(), "Undo restored orphan-b.txt");

        // 3. Settings -> Files & links also exposes 2-step ArmedDestructive cleanup sweep.
        rt.update(|s, tx| {
            s.open_settings(tx);
            s.set_settings_sec(crate::app::Sec::Files);
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let btn1 = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("set-clean-attachments") && !e.exiting)
            .expect("Settings Files & links clean button");
        let (bx, by) = (btn1.rect[0] + btn1.rect[2] * 0.5, btn1.rect[1] + btn1.rect[3] * 0.5);
        // 1st click arms.
        rt.pointer_move(bx, by);
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.attachments.clean_armed());
        assert!(att_dir.join("orphan-a.png").is_file(), "1st click in Settings only arms");

        // 2nd click confirms and moves unused files to .trash/.
        let btn2 = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("set-clean-attachments") && !e.exiting)
            .expect("armed clean button in Settings");
        let (bx2, by2) = (btn2.rect[0] + btn2.rect[2] * 0.5, btn2.rect[1] + btn2.rect[3] * 0.5);
        rt.pointer_move(bx2, by2);
        rt.pointer_down(bx2, by2);
        rt.pointer_up(bx2, by2);
        rt.state.writer.wait(Duration::from_secs(2));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(att_dir.join("live.png").is_file());
        assert!(att_dir.join("trashed-ref.png").is_file());
        assert!(!att_dir.join("orphan-a.png").exists());
        assert!(!att_dir.join("orphan-b.txt").exists());

        // Restoring a cleaned attachment via Trash modal puts it back into Attachments/.
        rt.update(|s, tx| {
            s.poll(2.0, tx);
            s.restore_trash("Attachments - orphan-a.png", tx);
        });
        rt.state.writer.wait(Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(2.5, tx);
        });
        assert!(att_dir.join("orphan-a.png").is_file(), "Trash restore recovered orphan-a.png");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gallery_scrolls_vertically_with_wheel_and_updates_floating_thumb() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-att-scroll-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("notes");
        let att_dir = vault.join("Attachments");
        std::fs::create_dir_all(&att_dir).unwrap();
        for i in 0..32 {
            std::fs::write(att_dir.join(format!("item-{i:02}.txt")), format!("payload {i}")).unwrap();
        }
        std::fs::write(vault.join("Home.md"), "# Home\n").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 640.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_attachments(tx);
        });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }

        let scroll_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("attachments-scroll") && !e.exiting)
            .expect("attachments-scroll");
        let (cx, cy) = (scroll_el.rect[0] + scroll_el.rect[2] * 0.5, scroll_el.rect[1] + scroll_el.rect[3] * 0.5);
        rt.pointer_move(cx, cy);
        rt.wheel(cx, cy, -320.0);
        for _ in 0..12 {
            rt.frame(1.0 / 60.0);
        }
        let [offset, max, _, _] = rt.state.reader.scroll.get();
        assert!(max > 200.0, "32 tiles must overflow vertically with positive max scroll, got max={max}");
        assert!(offset > 50.0, "wheel scroll must move attachments-scroll vertically, got offset={offset} max={max}");
        let thumb_rect = rt.state.reader.thumb.get();
        assert!(thumb_rect[3] > 0.0, "floating scroll thumb must size to gallery scroll state: {thumb_rect:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gallery_supports_zen_mode_via_unified_layout_pipeline() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-att-zen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("notes");
        let att_dir = vault.join("Attachments");
        std::fs::create_dir_all(&att_dir).unwrap();
        std::fs::write(att_dir.join("alpha.txt"), "hello").unwrap();
        std::fs::write(att_dir.join("beta.txt"), "world").unwrap();
        std::fs::write(vault.join("Home.md"), "# Home\n").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_attachments(tx);
        });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }

        // Normal topbar exposes layout tools + global Zen & Inspector buttons through one pipeline.
        let els = rt.elements();
        assert!(els.iter().any(|e| e.key.as_deref() == Some("att-filter-btn") && !e.exiting));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("att-sort-btn") && !e.exiting));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("toggle-right") && !e.exiting));
        assert!(els.iter().all(|e| e.key.as_deref() != Some("modes") || e.exiting), "single-layout target omits layout switcher");
        let zen_btn = els
            .iter()
            .find(|e| e.key.as_deref() == Some("focus") && !e.exiting)
            .expect("Zen button in Attachments topbar");

        // Clicking Zen enters Zen mode: hides sidebar & inspector, shows floating zen-actions pill.
        rt.pointer_move(zen_btn.rect[0] + 10.0, zen_btn.rect[1] + 10.0);
        rt.pointer_down(zen_btn.rect[0] + 10.0, zen_btn.rect[1] + 10.0);
        rt.pointer_up(zen_btn.rect[0] + 10.0, zen_btn.rect[1] + 10.0);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.focus, "Attachments tab entered Zen mode");
        let zen_els = rt.elements();
        assert!(zen_els.iter().any(|e| e.key.as_deref() == Some("zen-actions") && !e.exiting), "Zen floating pill mounted");
        assert!(zen_els.iter().any(|e| e.key.as_deref() == Some("att-filter-btn") && !e.exiting), "Zen pill retains Filter button");
        assert!(zen_els.iter().any(|e| e.key.as_deref() == Some("att-sort-btn") && !e.exiting), "Zen pill retains Sort button");
        assert!(zen_els.iter().all(|e| e.key.as_deref() != Some("outline") || e.exiting), "Inspector hidden in Zen mode");
        let hint = zen_els
            .iter()
            .find(|e| !e.exiting && e.path.contains("/focus-hint/") && e.text.is_some())
            .and_then(|e| e.text.as_deref());
        assert_eq!(hint, Some("Esc to leave zen mode"), "Attachments Zen hint omits word count");

        // Verify Zen padding parity (left == top from window edge), 32 pt tile spacing, and
        // filename centered on the thumbnail's vertical axis.
        let k0 = thumb_key("Attachments/alpha.txt");
        let k1 = thumb_key("Attachments/beta.txt");
        let thumb0 = zen_els
            .iter()
            .find(|e| e.key.as_deref() == Some(k0.as_str()) && !e.exiting)
            .expect("first thumbnail");
        let thumb1 = zen_els
            .iter()
            .find(|e| e.key.as_deref() == Some(k1.as_str()) && !e.exiting)
            .expect("second thumbnail");
        let name0 = zen_els
            .iter()
            .find(|e| e.key.as_deref() == Some("att-name:0") && !e.exiting)
            .expect("first filename");
        assert!(
            (thumb0.rect[0] - thumb0.rect[1]).abs() < 1.0,
            "Zen left padding ({}) must match top edge distance ({})",
            thumb0.rect[0],
            thumb0.rect[1],
        );
        let h_gap = thumb1.rect[0] - (thumb0.rect[0] + thumb0.rect[2]);
        assert!(
            (h_gap - 32.0).abs() < 1.0,
            "horizontal gap ({h_gap}) must equal 32 pt",
        );
        let thumb_cx = thumb0.rect[0] + thumb0.rect[2] * 0.5;
        let name_cx = name0.rect[0] + name0.rect[2] * 0.5;
        assert!(
            (name_cx - thumb_cx).abs() < 1.5,
            "filename center X ({name_cx}) must align with thumbnail center X ({thumb_cx})",
        );

        // Pressing Esc leaves Zen mode cleanly.
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.state.focus, "Esc exits Zen mode on Attachments tab");
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("outline") && !e.exiting), "Inspector returns after leaving Zen");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gallery_find_and_help_sheet_work_via_unified_layout_pipeline() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-att-find-help-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("notes");
        let att_dir = vault.join("Attachments");
        std::fs::create_dir_all(&att_dir).unwrap();
        std::fs::write(att_dir.join("alpha-hero.png"), "a").unwrap();
        std::fs::write(att_dir.join("beta-chart.png"), "b").unwrap();
        std::fs::write(att_dir.join("gamma-hero.png"), "c").unwrap();
        std::fs::write(vault.join("Roadmap.md"), "# Roadmap\n\n![chart](Attachments/beta-chart.png)\n").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_attachments(tx);
        });
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }

        // Topbar exposes Find & Help buttons in Section 3 via LayoutSpec.
        let els = rt.elements();
        assert!(els.iter().any(|e| e.key.as_deref() == Some("find") && !e.exiting), "Find button present");
        assert!(els.iter().any(|e| e.key.as_deref() == Some("help") && !e.exiting), "Help button present");

        // Pressing `/` opens Find bar with "Find in attachments", matches 2 hero files, steps cleanly.
        rt.key(KeyEvent { key: Key::Text("/".into()), mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.reader.find.open, "`/` opens Find bar in Attachments");
        rt.update(|s, tx| {
            s.reader.find.q = rune::TextEdit::new("hero");
            s.find_changed(tx);
        });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.find_count(), 2, "two attachments match `hero`");
        assert_eq!(rt.state.attachments.selected.as_deref(), Some("Attachments/alpha-hero.png"));
        let count_txt = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("find-count") && !e.exiting)
            .and_then(|e| e.text);
        assert_eq!(count_txt.as_deref(), Some("1 / 2"));

        // Step to next match selects `gamma-hero.png`.
        rt.update(|s, tx| s.find_step(true, tx));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.attachments.selected.as_deref(), Some("Attachments/gamma-hero.png"));

        // Query matching a linking note name (`Roadmap`) finds `beta-chart.png`.
        rt.update(|s, tx| {
            s.reader.find.q = rune::TextEdit::new("Roadmap");
            s.find_changed(tx);
        });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.find_count(), 1);
        assert_eq!(rt.state.attachments.selected.as_deref(), Some("Attachments/beta-chart.png"));

        // Esc closes Find cleanly.
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.state.reader.find.open, "Esc closes Find bar");

        // Pressing `?` opens Help sheet directly on the Attachments layout tab.
        rt.key(KeyEvent { key: Key::Text("?".into()), mods: Mods { shift: true, ..Mods::default() } });
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            rt.state.help_search().map(|h| h.layout),
            Some(crate::layout::Layout::Folder(crate::layout::FolderLayout::Attachments)),
            "`?` opens Help directly on Attachments tab",
        );
        let help_els = rt.elements();
        assert!(help_els.iter().any(|e| e.key.as_deref() == Some("help-mode-attachments") && !e.exiting));
        assert!(help_els.iter().any(|e| e.key.as_deref() == Some("help-Browse") && !e.exiting));
        assert!(help_els.iter().any(|e| e.key.as_deref() == Some("help-Actions") && !e.exiting));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
