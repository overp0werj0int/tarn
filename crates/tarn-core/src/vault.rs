//! A notes folder on disk: reading it, and a writer thread that keeps disk work off the UI thread.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Vault {
    pub name: String,
    pub path: PathBuf,
    /// Folders relative to the root, `/`-separated, including empty ones.
    pub folders: Vec<String>,
    /// Note path relative to the root (`Drafts/On slow software.md`) to its text. Private, so
    /// every write goes through `put` or `take`, which count it for search's index.
    files: BTreeMap<String, String>,
    /// Canvas path relative to the root (`Canvases/Launch film.canvas`) to its raw JSON text.
    canvases: BTreeMap<String, String>,
    /// Counts the writes to `canvases`: one for each `put_canvas` and `take_canvas`.
    canvas_writes: u64,
    /// Counts additions/removals of canvas paths.
    canvas_paths: u64,
    /// Counts the writes to `files`: one for each `put` and `take`.
    writes: u64,
    /// Counts the changes to which notes there are: a `put` of a new path, a `take` of one.
    paths: u64,
    /// Tells this vault from any other read in this run, so a cache of its notes is never
    /// taken for another's.
    id: u64,
    /// The `writes` count at the last write to each note.
    ver: std::collections::HashMap<String, u64>,
    /// How many times each note path was written (`put`), so `writes - write_count(active)` stays
    /// invariant while editing only `active`.
    note_writes: std::collections::HashMap<String, u64>,
    /// Creation order of each note (file birth time, else modification time), for lists the
    /// design keeps in the order notes were made, such as backlinks and Created sort (`P-SIDE-03`).
    pub born: std::collections::HashMap<String, u128>,
    /// Last modification time of each note (mtime, else birth time), cached on load/write/outside
    /// change so sidebar Modified sorting never touches the filesystem during render (`P-SIDE-03`).
    pub modified: std::collections::HashMap<String, u128>,
    /// Bumped whenever `born` changes, so `NoteSort::Created` caches invalidate cleanly.
    born_gen: u64,
    /// Bumped whenever `modified` changes, so `NoteSort::Modified` caches invalidate cleanly.
    modified_gen: u64,
    pub scope: Scope,
}

/// What an open vault holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// A notes folder in the list: every note under the root, remembered and synced.
    Folder,
    /// Note mode: one note opened as a file from outside the folders in the list (a file
    /// double-clicked in a file manager), rooted at its own folder. Only that note is read and
    /// watched; the folder is not scanned, listed, remembered or synced, and no note is added
    /// to it, renamed, moved or deleted.
    Note,
}

fn skip(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

fn meta_times(meta: Option<std::fs::Metadata>) -> (u128, u128) {
    let to_ns = |t: std::io::Result<std::time::SystemTime>| -> Option<u128> {
        t.ok().and_then(|w| w.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos())
    };
    let Some(m) = meta else { return (0, 0) };
    let mtime = to_ns(m.modified());
    let ctime = to_ns(m.created());
    let born = ctime.or(mtime).unwrap_or(0);
    let modified = mtime.or(ctime).unwrap_or(0);
    (born, modified)
}

/// Reads `(born, modified)` nanoseconds since epoch for `path`, falling back to `fallback` when
/// metadata cannot be read.
pub fn file_times(path: &Path, fallback: u128) -> (u128, u128) {
    match std::fs::metadata(path).ok() {
        Some(m) => {
            let (b, mod_t) = meta_times(Some(m));
            (if b > 0 { b } else { fallback }, if mod_t > 0 { mod_t } else { fallback })
        }
        None => (fallback, fallback),
    }
}

/// Reads every `.md` and `.canvas` file under `root`. Hidden folders (`.git`, `.trash`) stay out.
pub fn load(root: &Path) -> std::io::Result<Vault> {
    let mut files = BTreeMap::new();
    let mut canvases = BTreeMap::new();
    let mut born = std::collections::HashMap::new();
    let mut modified = std::collections::HashMap::new();
    let mut folders = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    let mut count = 0usize;
    while let Some((dir, rel)) = stack.pop() {
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(e) if rel.is_empty() => return Err(e),
            Err(_) => continue,
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if skip(&name) {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if ft.is_dir() {
                folders.push(child.clone());
                stack.push((entry.path(), child));
            } else if ft.is_file() && name.to_lowercase().ends_with(".md") {
                count += 1;
                if count > 20_000 {
                    continue;
                }
                if let Ok(t) = std::fs::read_to_string(entry.path()) {
                    let (born_ns, mod_ns) = meta_times(entry.metadata().ok());
                    born.insert(child.clone(), born_ns);
                    modified.insert(child.clone(), mod_ns);
                    files.insert(child, t.replace("\r\n", "\n"));
                }
            } else if ft.is_file() && crate::canvas::is_canvas(&name) {
                if let Ok(t) = std::fs::read_to_string(entry.path()) {
                    let (born_ns, mod_ns) = meta_times(entry.metadata().ok());
                    born.insert(child.clone(), born_ns);
                    modified.insert(child.clone(), mod_ns);
                    canvases.insert(child, t.replace("\r\n", "\n"));
                }
            }
        }
    }
    folders.sort();
    let name = root.file_name().map_or_else(|| root.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    Ok(Vault {
        name,
        path: root.to_path_buf(),
        folders,
        files,
        canvases,
        canvas_writes: 0,
        canvas_paths: 0,
        born,
        modified,
        born_gen: 0,
        modified_gen: 0,
        scope: Scope::Folder,
        id: next_id(),
        writes: 0,
        paths: 0,
        ver: Default::default(),
        note_writes: Default::default(),
    })
}

/// Reads one note for Note mode (`Scope::Note`): the vault's root is the note's folder and its
/// only note is the file.
pub fn load_one(file: &Path) -> std::io::Result<Vault> {
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a note file");
    let root = file.parent().ok_or_else(bad)?;
    let rel = file.file_name().ok_or_else(bad)?.to_string_lossy().into_owned();
    let text = std::fs::read_to_string(file)?.replace("\r\n", "\n");
    let (born_ns, mod_ns) = meta_times(std::fs::metadata(file).ok());
    let name = root.file_name().map_or_else(|| root.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    Ok(Vault {
        name,
        path: root.to_path_buf(),
        folders: Vec::new(),
        born: [(rel.clone(), born_ns)].into(),
        modified: [(rel.clone(), mod_ns)].into(),
        born_gen: 0,
        modified_gen: 0,
        files: [(rel, text)].into(),
        canvases: BTreeMap::new(),
        canvas_writes: 0,
        canvas_paths: 0,
        scope: Scope::Note,
        id: next_id(),
        writes: 0,
        paths: 0,
        ver: Default::default(),
        note_writes: Default::default(),
    })
}

fn next_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Vault {
    /// The notes, by path relative to the root, with their text.
    pub fn files(&self) -> &BTreeMap<String, String> {
        &self.files
    }

    /// The notes, taken out of the vault.
    pub fn into_files(self) -> BTreeMap<String, String> {
        self.files
    }

    /// Both notes and canvases, taken out of the vault.
    pub fn into_text_files(self) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
        (self.files, self.canvases)
    }

    /// The canvases, by path relative to the root (`Canvases/Launch film.canvas`), with their raw JSON.
    pub fn canvases(&self) -> &BTreeMap<String, String> {
        &self.canvases
    }

    /// Writes the canvas at `path`.
    pub fn put_canvas(&mut self, path: String, text: String) -> Option<String> {
        self.canvas_writes += 1;
        let prev = self.canvases.insert(path, text);
        if prev.is_none() {
            self.canvas_paths += 1;
        }
        prev
    }

    /// Takes the canvas at `path` out, with its raw JSON.
    pub fn take_canvas(&mut self, path: &str) -> Option<String> {
        self.canvas_writes += 1;
        let prev = self.canvases.remove(path);
        if prev.is_some() {
            self.canvas_paths += 1;
        }
        prev
    }

    /// Changes with every write to canvases.
    pub fn canvas_writes(&self) -> u64 {
        self.canvas_writes
    }

    /// Changes when a canvas is added or removed.
    pub fn canvas_paths(&self) -> u64 {
        self.canvas_paths
    }

    /// Writes the note at `path`.
    pub fn put(&mut self, path: String, text: String) {
        self.replace(path, text);
    }

    /// Replaces `path`'s text in the vault and returns its previous text without cloning.
    pub fn replace(&mut self, path: String, text: String) -> Option<String> {
        self.writes += 1;
        self.ver.insert(path.clone(), self.writes);
        *self.note_writes.entry(path.clone()).or_insert(0) += 1;
        let prev = self.files.insert(path, text);
        if prev.is_none() {
            self.paths += 1;
        }
        prev
    }

    /// Takes the note at `path` out, with its text.
    pub fn take(&mut self, path: &str) -> Option<String> {
        self.writes += 1;
        self.ver.remove(path);
        self.note_writes.remove(path);
        let text = self.files.remove(path);
        if text.is_some() {
            self.paths += 1;
        }
        text
    }

    /// This vault's own number: no other vault read in this run has it.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Changes with every write to the notes.
    pub fn writes(&self) -> u64 {
        self.writes
    }

    /// Changes whenever any note other than `path` is written, added, or removed; stays constant
    /// when only `path` is edited in place.
    pub fn other_writes(&self, path: &str) -> u64 {
        self.writes.saturating_sub(self.note_writes.get(path).copied().unwrap_or(0))
    }

    /// Changes when a note is added or taken out, and not when a note's text changes.
    pub fn paths(&self) -> u64 {
        self.paths
    }

    /// The `writes` count at the last write to the note at `path`: 0 for one read from disk and not
    /// written since.
    pub fn ver(&self, path: &str) -> u64 {
        self.ver.get(path).copied().unwrap_or(0)
    }

    /// Monotonic counter bumped whenever `born` changes.
    pub fn born_gen(&self) -> u64 {
        self.born_gen
    }

    /// Monotonic counter bumped whenever `modified` changes.
    pub fn modified_gen(&self) -> u64 {
        self.modified_gen
    }

    /// Records the creation timestamp for `path` (nanoseconds since epoch).
    pub fn set_born(&mut self, path: impl Into<String>, ns: u128) {
        self.born.insert(path.into(), ns);
        self.born_gen = self.born_gen.wrapping_add(1);
    }

    /// Records the modification timestamp for `path` (nanoseconds since epoch).
    pub fn set_modified(&mut self, path: impl Into<String>, ns: u128) {
        self.modified.insert(path.into(), ns);
        self.modified_gen = self.modified_gen.wrapping_add(1);
    }

    /// Preserves cached creation and modification timestamps across a rename or move.
    pub fn remap_times(&mut self, from: &str, to: &str) {
        if let Some(b) = self.born.remove(from) {
            self.born.insert(to.to_string(), b);
            self.born_gen = self.born_gen.wrapping_add(1);
        }
        if let Some(m) = self.modified.remove(from) {
            self.modified.insert(to.to_string(), m);
            self.modified_gen = self.modified_gen.wrapping_add(1);
        }
    }

    /// Drops cached timestamps for a removed note.
    pub fn remove_times(&mut self, path: &str) {
        if self.born.remove(path).is_some() {
            self.born_gen = self.born_gen.wrapping_add(1);
        }
        if self.modified.remove(path).is_some() {
            self.modified_gen = self.modified_gen.wrapping_add(1);
        }
    }

    /// A vault of `files` with no folder on disk, for tests.
    pub fn for_tests(files: BTreeMap<String, String>) -> Vault {
        Vault {
            name: "test".into(),
            path: PathBuf::new(),
            folders: Vec::new(),
            files,
            canvases: BTreeMap::new(),
            canvas_writes: 0,
            canvas_paths: 0,
            born: Default::default(),
            modified: Default::default(),
            born_gen: 0,
            modified_gen: 0,
            scope: Scope::Folder,
            id: next_id(),
            writes: 0,
            paths: 0,
            ver: Default::default(),
            note_writes: Default::default(),
        }
    }
}

pub fn count_notes(root: &Path) -> usize {
    let mut n = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if skip(&name) {
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() && name.to_lowercase().ends_with(".md") => n += 1,
                _ => {}
            }
        }
        if n > 99_999 {
            break;
        }
    }
    n
}

/// External plain-Markdown app whose vault config Tarn detected read-only on disk (`P-SIDE-04`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DetectedSource {
    Obsidian,
    Logseq,
}

impl DetectedSource {
    pub const fn label(self) -> &'static str {
        match self {
            DetectedSource::Obsidian => "Obsidian",
            DetectedSource::Logseq => "Logseq",
        }
    }
}

/// An existing Obsidian or Logseq vault directory discovered read-only on disk (`P-SIDE-04`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedVault {
    pub name: String,
    pub path: PathBuf,
    pub source: DetectedSource,
}

/// Safety cap for reading external JSON/EDN config files (never read large binary/DB files).
const MAX_EXTERNAL_CONFIG_BYTES: u64 = 1024 * 1024;

/// Discovers existing Obsidian and Logseq vaults strictly read-only from the current environment
/// (`HOME` / `USERPROFILE`, `XDG_CONFIG_HOME`, Windows `APPDATA`), excluding folders already known
/// to Tarn and deduplicating by canonical path (`P-SIDE-04`).
pub fn detect_existing_vaults(known: &[PathBuf]) -> Vec<DetectedVault> {
    let home = std::env::var_os("HOME")
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|s| !s.is_empty()))
        .map(PathBuf::from);
    let xdg_config = std::env::var_os("XDG_CONFIG_HOME").filter(|s| !s.is_empty()).map(PathBuf::from);
    #[cfg(target_os = "windows")]
    let appdata = std::env::var_os("APPDATA").filter(|s| !s.is_empty()).map(PathBuf::from);
    #[cfg(not(target_os = "windows"))]
    let appdata: Option<PathBuf> = None;
    detect_existing_vaults_in(home.as_deref(), xdg_config.as_deref(), appdata.as_deref(), known)
}

/// Pure, directory-parameterized vault discovery for Obsidian and Logseq (`P-SIDE-04`).
pub fn detect_existing_vaults_in(
    home: Option<&Path>,
    xdg_config: Option<&Path>,
    appdata: Option<&Path>,
    known: &[PathBuf],
) -> Vec<DetectedVault> {
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for k in known {
        seen.insert(std::fs::canonicalize(k).unwrap_or_else(|_| k.clone()));
    }

    let mut out = Vec::new();
    let mut push_valid = |out: &mut Vec<DetectedVault>, path: PathBuf, source: DetectedSource| {
        if !path.is_absolute() || !path.is_dir() || std::fs::read_dir(&path).is_err() {
            return;
        }
        let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !seen.insert(canon) {
            return;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        out.push(DetectedVault { name, path, source });
    };

    // 1. Obsidian: $XDG_CONFIG_HOME/obsidian/obsidian.json (fallback ~/.config/obsidian/obsidian.json),
    //    macOS ~/Library/Application Support/obsidian/obsidian.json, Windows %APPDATA%\obsidian\obsidian.json,
    //    and Linux Flatpak ~/.var/app/md.obsidian.Obsidian/config/obsidian/obsidian.json.
    let mut obs_configs = Vec::new();
    if let Some(xdg) = xdg_config {
        obs_configs.push(xdg.join("obsidian").join("obsidian.json"));
    } else if let Some(h) = home {
        obs_configs.push(h.join(".config").join("obsidian").join("obsidian.json"));
    }
    if let Some(h) = home {
        obs_configs.push(h.join("Library").join("Application Support").join("obsidian").join("obsidian.json"));
        obs_configs.push(h.join(".var").join("app").join("md.obsidian.Obsidian").join("config").join("obsidian").join("obsidian.json"));
    }
    if let Some(ad) = appdata {
        obs_configs.push(ad.join("obsidian").join("obsidian.json"));
    }
    let mut read_cfgs = std::collections::HashSet::new();
    for cfg in obs_configs {
        if !read_cfgs.insert(cfg.clone()) {
            continue;
        }
        if let Some(text) = read_small_file(&cfg) {
            for raw in parse_obsidian_json(&text) {
                if let Some(p) = expand_home_path(&raw, home) {
                    push_valid(&mut out, p, DetectedSource::Obsidian);
                }
            }
        }
    }

    // 2. Logseq: ~/.logseq/preferences.json, ~/.logseq/config/, and ~/.logseq/graphs/.
    if let Some(h) = home {
        let logseq_dir = h.join(".logseq");
        let mut logseq_candidates = Vec::new();
        if let Some(text) = read_small_file(&logseq_dir.join("preferences.json")) {
            logseq_candidates.extend(parse_logseq_json(&text, Some(h)));
        }
        collect_logseq_dir(&logseq_dir.join("config"), Some(h), false, &mut logseq_candidates);
        collect_logseq_dir(&logseq_dir.join("graphs"), Some(h), true, &mut logseq_candidates);

        let logseq_start = out.len();
        for p in logseq_candidates {
            push_valid(&mut out, p, DetectedSource::Logseq);
        }
        out[logseq_start..].sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });
    }

    out
}

fn read_small_file(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_EXTERNAL_CONFIG_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn expand_home_path(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
        return home.map(|h| h.join(rest));
    }
    Some(PathBuf::from(s))
}

fn parse_obsidian_json(text: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(vaults) = val.get("vaults").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let mut entries: Vec<(bool, u64, String)> = Vec::new();
    for v in vaults.values() {
        let Some(obj) = v.as_object() else { continue };
        let Some(path) = obj.get("path").and_then(|p| p.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let open = obj.get("open").and_then(|b| b.as_bool()).unwrap_or(false);
        let ts = obj.get("ts").and_then(|t| t.as_u64()).unwrap_or(0);
        entries.push((open, ts, path.to_string()));
    }
    entries.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.to_ascii_lowercase().cmp(&b.2.to_ascii_lowercase()))
            .then_with(|| a.2.cmp(&b.2))
    });
    entries.into_iter().map(|(_, _, p)| p).collect()
}

fn collect_logseq_dir(dir: &Path, home: Option<&Path>, check_graph_filenames: bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<(String, PathBuf)> = rd
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    for (name, path) in entries {
        let lower = name.to_ascii_lowercase();
        if check_graph_filenames && let Some(stem) = lower.strip_suffix(".transit").map(|_| &name[..name.len() - 8]) {
            if let Some(encoded) = stem.strip_prefix("logseq_local_")
                && let Some(p) = decode_logseq_graph_name(encoded, home)
            {
                out.push(p);
            }
            continue;
        }
        if lower.ends_with(".edn") {
            if check_graph_filenames
                && let Some(encoded) = name[..name.len() - 4].strip_prefix("logseq_local_")
                && let Some(p) = decode_logseq_graph_name(encoded, home)
            {
                out.push(p);
            }
            if let Some(text) = read_small_file(&path) {
                out.extend(parse_logseq_edn(&text, home));
            }
        } else if lower.ends_with(".json")
            && let Some(text) = read_small_file(&path)
        {
            out.extend(parse_logseq_json(&text, home));
        }
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn has_windows_drive(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
}

/// Resolves the encoded suffix of `logseq_local_<encoded>.transit` (both URL-encoded paths such as
/// `%2Fhome%2Fuser%2Fgraph` / `~%2Fgraph` and Logseq's `+`-separated desktop naming such as
/// `++home+user+graph` or `C++Users+user+graph`).
fn decode_logseq_graph_name(encoded: &str, home: Option<&Path>) -> Option<PathBuf> {
    let encoded = encoded.strip_prefix("logseq_local_").unwrap_or(encoded);
    let decoded = percent_decode(encoded);
    let s = decoded.trim();
    if s.is_empty() {
        return None;
    }
    if s.starts_with('/') || s.starts_with("~/") || s.starts_with("~\\") || has_windows_drive(s) {
        return expand_home_path(s, home);
    }
    if let Some(rest) = s.strip_prefix("++") {
        let candidate = format!("/{}", rest.replace('+', "/"));
        return expand_home_path(&candidate, home);
    }
    if let Some(rest) = s.strip_prefix('+') {
        let candidate = format!("/{}", rest.replace('+', "/"));
        return expand_home_path(&candidate, home);
    }
    let b = s.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && &s[1..3] == "++" {
        let candidate = format!("{}:/{}", &s[..1], s[3..].replace('+', "/"));
        return expand_home_path(&candidate, home);
    }
    expand_home_path(s, home)
}

fn parse_logseq_path_token(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix("logseq_local_") {
        decode_logseq_graph_name(rest, home)
    } else {
        expand_home_path(s, home)
    }
}

fn parse_logseq_json(text: &str, home: Option<&Path>) -> Vec<PathBuf> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(obj) = val.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    fn push_val(v: &serde_json::Value, home: Option<&Path>, out: &mut Vec<PathBuf>) {
        match v {
            serde_json::Value::String(s) => {
                if let Some(p) = parse_logseq_path_token(s, home) {
                    out.push(p);
                }
            }
            serde_json::Value::Object(m) => {
                for key in ["path", "graph-path", "url"] {
                    if let Some(s) = m.get(key).and_then(|x| x.as_str())
                        && let Some(p) = parse_logseq_path_token(s, home)
                    {
                        out.push(p);
                    }
                }
            }
            serde_json::Value::Array(arr) => {
                for item in arr {
                    push_val(item, home, out);
                }
            }
            _ => {}
        }
    }
    for key in ["local-graphs", "graph-paths", "externals", "recent", "path", "graph-path", "url"] {
        if let Some(v) = obj.get(key) {
            push_val(v, home, &mut out);
        }
    }
    out
}

/// Extracts local graph path strings from small Logseq `.edn` config files (`:path`, `:graph-path`,
/// `:url`, `:local-graphs [...]`, `:graph-paths [...]`, `:externals [...]`).
fn parse_logseq_edn(text: &str, home: Option<&Path>) -> Vec<PathBuf> {
    enum Tok {
        Key(String),
        Str(String),
        LBrack,
        RBrack,
        LBrace,
        RBrace,
        Other,
    }
    let bytes = text.as_bytes();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() || b == b',' {
            i += 1;
            continue;
        }
        if b == b';' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'[' {
            toks.push(Tok::LBrack);
            i += 1;
            continue;
        }
        if b == b']' {
            toks.push(Tok::RBrack);
            i += 1;
            continue;
        }
        if b == b'{' {
            toks.push(Tok::LBrace);
            i += 1;
            continue;
        }
        if b == b'}' {
            toks.push(Tok::RBrace);
            i += 1;
            continue;
        }
        if b == b'"' {
            i += 1;
            let mut s = String::new();
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'\\' && i + 1 < bytes.len() {
                    let next = bytes[i + 1];
                    match next {
                        b'n' => s.push('\n'),
                        b'r' => s.push('\r'),
                        b't' => s.push('\t'),
                        _ => s.push(next as char),
                    }
                    i += 2;
                    continue;
                }
                if c == b'"' {
                    i += 1;
                    break;
                }
                if let Some(ch) = text[i..].chars().next() {
                    s.push(ch);
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            toks.push(Tok::Str(s));
            continue;
        }
        if b == b':' {
            let start = i;
            i += 1;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'[' | b']' | b'{' | b'}' | b'(' | b')' | b'"' | b',' | b';')
            {
                i += 1;
            }
            toks.push(Tok::Key(text[start..i].to_string()));
            continue;
        }
        i += 1;
        toks.push(Tok::Other);
    }

    let mut out = Vec::new();
    let mut t = 0;
    while t < toks.len() {
        if let Tok::Key(k) = &toks[t] {
            match k.as_str() {
                ":path" | ":graph-path" | ":url" => {
                    if let Some(Tok::Str(s)) = toks.get(t + 1)
                        && let Some(p) = parse_logseq_path_token(s, home)
                    {
                        out.push(p);
                        t += 2;
                        continue;
                    }
                }
                ":local-graphs" | ":graph-paths" | ":externals" | ":recent" => {
                    if matches!(toks.get(t + 1), Some(Tok::LBrack)) {
                        let mut depth = 1usize;
                        let mut brace_depth = 0usize;
                        t += 2;
                        while t < toks.len() && depth > 0 {
                            match &toks[t] {
                                Tok::LBrack => depth += 1,
                                Tok::RBrack => depth -= 1,
                                Tok::LBrace => brace_depth += 1,
                                Tok::RBrace => brace_depth = brace_depth.saturating_sub(1),
                                Tok::Key(mk) if brace_depth > 0 && matches!(mk.as_str(), ":path" | ":graph-path" | ":url") => {
                                    if let Some(Tok::Str(s)) = toks.get(t + 1)
                                        && let Some(p) = parse_logseq_path_token(s, home)
                                    {
                                        out.push(p);
                                        t += 2;
                                        continue;
                                    }
                                }
                                Tok::Str(s) if brace_depth == 0 => {
                                    if let Some(p) = parse_logseq_path_token(s, home) {
                                        out.push(p);
                                    }
                                }
                                _ => {}
                            }
                            t += 1;
                        }
                        continue;
                    }
                }
                _ => {}
            }
        }
        t += 1;
    }
    out
}

/// A trashed note or folder inside `<vault>/.trash/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashEntry {
    /// Entry filename inside `.trash/`.
    pub name: String,
    /// Relative path inside the vault where restoring places it (before deduplication).
    pub original_rel: String,
    /// Whether this entry is a trashed directory.
    pub is_dir: bool,
    /// Last modification time (nanoseconds since epoch), for newest-first order.
    pub deleted_at: u128,
    /// Short content preview for trashed notes (empty for folders).
    pub snippet: String,
}

/// Maximum total bytes captured into memory when backing up a deleted `.trash/` entry for the
/// `4 s` inline draining `UndoRow` (`P-MOT-05`).
const MAX_TRASH_BACKUP_BYTES: usize = 4 * 1024 * 1024;

/// In-memory snapshot of a permanently deleted `.trash/` entry so clicking `Undo` on the `4 s`
/// inline draining `UndoRow` restores it cleanly back into `.trash/`.
#[derive(Clone, Debug)]
pub struct TrashBackup {
    pub trash_name: String,
    pub original_rel: String,
    pub deleted_at: u128,
    pub is_dir: bool,
    pub dirs: Vec<String>,
    pub files: Vec<(String, Vec<u8>)>,
}

/// Completed trash scan or recovery event sent from the `Writer` thread back to `App`.
#[derive(Clone, Debug)]
pub enum TrashEvent {
    Listed {
        root: PathBuf,
        entries: Vec<TrashEntry>,
    },
    Restored {
        root: PathBuf,
        trash_name: String,
        original_rel: String,
        dest_rel: String,
        is_dir: bool,
        label: String,
        files: Vec<(String, String, u128, u128)>,
        folders: Vec<String>,
        open_rel: Option<String>,
        entries: Vec<TrashEntry>,
    },
    ItemDeleted {
        root: PathBuf,
        trash_name: String,
        entries: Vec<TrashEntry>,
        backup: Option<TrashBackup>,
    },
    Emptied {
        root: PathBuf,
    },
}

const TRASH_META: &str = ".meta.json";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum TrashMetaEntry {
    Full { orig: String, deleted_at: u64 },
    Legacy(String),
}

impl TrashMetaEntry {
    fn orig(&self) -> &str {
        match self {
            TrashMetaEntry::Full { orig, .. } => orig,
            TrashMetaEntry::Legacy(s) => s,
        }
    }

    fn deleted_at(&self) -> Option<u128> {
        match self {
            TrashMetaEntry::Full { deleted_at, .. } if *deleted_at > 0 => Some(*deleted_at as u128),
            _ => None,
        }
    }
}

pub fn now_ns_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos().min(u64::MAX as u128) as u64)
}

/// Sanitizes a vault-relative path so restore never escapes the vault root.
pub fn sanitize_rel(raw: &str) -> String {
    let norm = raw.replace('\\', "/");
    let parts: Vec<&str> = norm
        .split('/')
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
        .collect();
    if parts.is_empty() {
        "Restored.md".to_string()
    } else {
        parts.join("/")
    }
}

pub fn read_trash_meta(root: &Path) -> BTreeMap<String, TrashMetaEntry> {
    let path = root.join(".trash").join(TRASH_META);
    let Ok(bytes) = std::fs::read(&path) else { return BTreeMap::new() };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn write_trash_meta(root: &Path, meta: &BTreeMap<String, TrashMetaEntry>) {
    let path = root.join(".trash").join(TRASH_META);
    if meta.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    if let Ok(bytes) = serde_json::to_vec(meta) {
        let _ = write_atomic(&path, &bytes);
    }
}

pub fn record_trash_meta(root: &Path, trash_name: &str, original_rel: &str) {
    let mut meta = read_trash_meta(root);
    meta.insert(
        trash_name.to_string(),
        TrashMetaEntry::Full { orig: sanitize_rel(original_rel), deleted_at: now_ns_epoch() },
    );
    write_trash_meta(root, &meta);
}

pub fn remove_trash_meta(root: &Path, trash_name: &str) {
    let mut meta = read_trash_meta(root);
    if meta.remove(trash_name).is_some() {
        write_trash_meta(root, &meta);
    }
}

/// Resolves the vault-relative restore path for a `.trash` entry: exact manifest lookup first,
/// else legacy fallback that only splits `" - "` prefixes matching an existing vault folder.
pub fn original_rel_from_trash(root: &Path, meta: &BTreeMap<String, TrashMetaEntry>, name: &str) -> String {
    if let Some(entry) = meta.get(name) {
        return sanitize_rel(entry.orig());
    }
    let parts: Vec<&str> = name.split(" - ").collect();
    if parts.len() > 1 {
        for split_at in (1..parts.len()).rev() {
            let dir_rel = sanitize_rel(&parts[..split_at].join("/"));
            if !dir_rel.is_empty() && root.join(&dir_rel).is_dir() {
                let tail = parts[split_at..].join(" - ");
                return sanitize_rel(&format!("{dir_rel}/{tail}"));
            }
        }
    }
    sanitize_rel(name)
}

/// Picks a non-colliding vault-relative destination path for restoring `original_rel` into `root`.
fn safe_restore_rel(root: &Path, original_rel: &str, is_dir: bool) -> String {
    let base = sanitize_rel(original_rel);
    if !root.join(&base).exists() {
        return base;
    }
    let (stem, ext) = if is_dir {
        (base.as_str(), None)
    } else {
        match base.rsplit_once('.') {
            Some((s, e)) if !e.contains('/') => (s, Some(e)),
            _ => (base.as_str(), None),
        }
    };
    let mut n = 2u32;
    loop {
        let next = match ext {
            Some(e) => format!("{stem} {n}.{e}"),
            None => format!("{stem} {n}"),
        };
        if !root.join(&next).exists() {
            return next;
        }
        n += 1;
    }
}

/// Lists trashed files and folders inside `<root>/.trash/`, newest first.
pub fn list_trash(root: &Path) -> Vec<TrashEntry> {
    let dir = root.join(".trash");
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let meta = read_trash_meta(root);
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        let is_dir = ft.is_dir();
        if !is_dir && !ft.is_file() {
            continue;
        }
        let deleted_at = meta.get(&name).and_then(TrashMetaEntry::deleted_at).unwrap_or_else(|| {
            entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().or_else(|_| m.created()).ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos())
        });
        let original_rel = original_rel_from_trash(root, &meta, &name);
        let snippet = if !is_dir && name.to_lowercase().ends_with(".md") {
            trash_note_snippet(&entry.path())
        } else if !is_dir && crate::canvas::is_canvas(&name) {
            "Canvas".to_string()
        } else {
            String::new()
        };
        out.push(TrashEntry { name, original_rel, is_dir, deleted_at, snippet });
    }
    out.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// Permanently removes entries inside `<root>/.trash/` whose `.meta.json` `deleted_at` timestamp
/// (or fallback filesystem modification/creation time) is at least `max_age_secs` older than
/// `now_secs`. Keeps `.trash/.meta.json` consistent and returns the number of entries removed.
pub fn purge_expired_trash(root: &Path, max_age_secs: u64, now_secs: u64) -> std::io::Result<usize> {
    if max_age_secs == 0 {
        return Ok(0);
    }
    let dir = root.join(".trash");
    let rd = match std::fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let max_age_ns = (max_age_secs as u128).saturating_mul(1_000_000_000);
    let now_ns = (now_secs as u128).saturating_mul(1_000_000_000);
    let mut meta = read_trash_meta(root);
    let mut meta_dirty = false;
    let mut purged = 0usize;
    let mut present = std::collections::HashSet::new();

    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        let is_dir = ft.is_dir();
        if !is_dir && !ft.is_file() {
            continue;
        }
        let deleted_at_ns = meta.get(&name).and_then(TrashMetaEntry::deleted_at).or_else(|| {
            entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().or_else(|_| m.created()).ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .filter(|&ns| ns > 0)
        });
        if let Some(ts_ns) = deleted_at_ns
            && now_ns.saturating_sub(ts_ns) >= max_age_ns
        {
            let target = entry.path();
            let removed = if is_dir { std::fs::remove_dir_all(&target) } else { std::fs::remove_file(&target) };
            if removed.is_ok() {
                purged += 1;
                if meta.remove(&name).is_some() {
                    meta_dirty = true;
                }
                continue;
            }
        }
        present.insert(name);
    }

    let before_len = meta.len();
    meta.retain(|k, _| present.contains(k));
    if meta.len() != before_len {
        meta_dirty = true;
    }
    if meta_dirty {
        write_trash_meta(root, &meta);
    }
    Ok(purged)
}

/// Scans `<root>/.trash/` recursively for `.md` files (both top-level trashed notes and notes
/// inside trashed folders) and returns `(original_rel, text)` pairs so attachment unlinked
/// detection never flags or cleans files still referenced by a trashed note (`P-ATT-03`).
///
/// Duplicate trashed versions (e.g. `Note.md` and `Note 2.md`) are all preserved rather than
/// deduplicated by `original_rel`, and non-UTF-8 or unreadable files are skipped safely.
pub fn scan_trash_notes(root: &Path) -> Vec<(String, String)> {
    let dir = root.join(".trash");
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let meta = read_trash_meta(root);
    let mut out = Vec::new();
    let mut count = 0usize;
    const MAX_FILES: usize = 20_000;

    for entry in rd.flatten() {
        if count >= MAX_FILES {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        let orig = original_rel_from_trash(root, &meta, &name);
        if ft.is_file() {
            if name.to_lowercase().ends_with(".md")
                && let Ok(text) = std::fs::read_to_string(entry.path())
            {
                count += 1;
                out.push((orig, text.replace("\r\n", "\n")));
            }
        } else if ft.is_dir() {
            let mut stack = vec![(entry.path(), orig)];
            while let Some((sub_dir, rel_dir)) = stack.pop() {
                if count >= MAX_FILES {
                    break;
                }
                let Ok(sub_rd) = std::fs::read_dir(&sub_dir) else { continue };
                for sub_entry in sub_rd.flatten() {
                    if count >= MAX_FILES {
                        break;
                    }
                    let sub_name = sub_entry.file_name().to_string_lossy().into_owned();
                    if skip(&sub_name) {
                        continue;
                    }
                    let Ok(sub_ft) = sub_entry.file_type() else { continue };
                    let child_rel = if rel_dir.is_empty() {
                        sub_name.clone()
                    } else {
                        format!("{rel_dir}/{sub_name}")
                    };
                    if sub_ft.is_dir() {
                        stack.push((sub_entry.path(), child_rel));
                    } else if sub_ft.is_file()
                        && sub_name.to_lowercase().ends_with(".md")
                        && let Ok(text) = std::fs::read_to_string(sub_entry.path())
                    {
                        count += 1;
                        out.push((child_rel, text.replace("\r\n", "\n")));
                    }
                }
            }
        }
    }
    out
}

fn trash_note_snippet(path: &Path) -> String {
    let Ok(raw) = std::fs::read_to_string(path) else { return String::new() };
    if crate::lock::is_locked(&raw) {
        return "Locked note".to_string();
    }
    let mut lines = raw.lines().peekable();
    if lines.peek().is_some_and(|l| l.trim() == "---") {
        lines.next();
        for l in lines.by_ref() {
            if l.trim() == "---" {
                break;
            }
        }
    }
    for l in lines {
        let t = l.trim().trim_start_matches(['#', '-', '*', '>', ' ']).trim();
        if !t.is_empty() {
            let mut s: String = t.chars().take(72).collect();
            if t.chars().count() > 72 {
                s.push('…');
            }
            return s;
        }
    }
    String::new()
}

/// Reads restored `.md` files and subfolders rooted at `root/dest_rel`.
fn collect_restored(root: &Path, dest_rel: &str, is_dir: bool) -> (Vec<(String, String, u128, u128)>, Vec<String>) {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    let dst = root.join(dest_rel);
    if !is_dir {
        let mut d = crate::md::dir(dest_rel).to_string();
        while !d.is_empty() {
            folders.push(d.clone());
            d = crate::md::dir(&d).to_string();
        }
        if (dest_rel.to_lowercase().ends_with(".md") || crate::canvas::is_canvas(dest_rel))
            && let Ok(t) = std::fs::read_to_string(&dst)
        {
            let (born_ns, mod_ns) = meta_times(std::fs::metadata(&dst).ok());
            files.push((dest_rel.to_string(), t.replace("\r\n", "\n"), born_ns, mod_ns));
        }
        return (files, folders);
    }
    let mut d = dest_rel.to_string();
    while !d.is_empty() {
        folders.push(d.clone());
        d = crate::md::dir(&d).to_string();
    }
    let mut stack = vec![(dst, dest_rel.to_string())];
    while let Some((dir, rel)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if skip(&name) {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            let child = format!("{rel}/{name}");
            if ft.is_dir() {
                folders.push(child.clone());
                stack.push((entry.path(), child));
            } else if ft.is_file()
                && (name.to_lowercase().ends_with(".md") || crate::canvas::is_canvas(&name))
                && let Ok(t) = std::fs::read_to_string(entry.path())
            {
                let (born_ns, mod_ns) = meta_times(entry.metadata().ok());
                files.push((child, t.replace("\r\n", "\n"), born_ns, mod_ns));
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    folders.sort();
    folders.dedup();
    (files, folders)
}

/// Short 12-hex SHA-256 content revision hash shared by MCP optimistic concurrency and
/// writer conflict checks.
pub fn content_rev(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(text.as_bytes());
    let mut out = String::with_capacity(12);
    for b in &hash[..6] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Reported by the `Writer` thread when an `Op::Write` guarded by `expect_rev` finds that the
/// file on disk was modified or removed outside Tarn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteConflict {
    pub root: PathBuf,
    pub rel: String,
    /// `Some(text)` when the file on disk has different content; `None` when it was removed.
    pub disk_text: Option<String>,
}

/// Where each deleted path went in `.trash`, by its old full path, for `Op::Restore`.
pub type Trash = std::collections::HashMap<PathBuf, PathBuf>;


pub fn restore_from_trash(root: &Path, trash_name: &str, trash: &mut Trash) -> std::io::Result<TrashEvent> {
    if trash_name.is_empty() || trash_name.contains('/') || trash_name.contains('\\') || trash_name == "." || trash_name == ".." {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid trash entry"));
    }
    let src = root.join(".trash").join(trash_name);
    if !src.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "it is no longer in .trash"));
    }
    let is_dir = src.is_dir();
    let meta = read_trash_meta(root);
    let original_rel = original_rel_from_trash(root, &meta, trash_name);
    let dest_rel = safe_restore_rel(root, &original_rel, is_dir);
    let dst = root.join(&dest_rel);
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::rename(&src, &dst)?;
    remove_trash_meta(root, trash_name);
    trash.retain(|_, v| v != &src);
    let (files, folders) = collect_restored(root, &dest_rel, is_dir);
    let open_rel = files.first().map(|(p, _, _, _)| p.clone());
    let label = if is_dir {
        dest_rel.rsplit('/').next().unwrap_or(&dest_rel).to_string()
    } else if crate::canvas::is_canvas(&dest_rel) {
        crate::canvas::canvas_name(&dest_rel).to_string()
    } else {
        crate::md::base(&dest_rel).to_string()
    };
    let entries = list_trash(root);
    Ok(TrashEvent::Restored {
        root: root.to_path_buf(),
        trash_name: trash_name.to_string(),
        original_rel,
        dest_rel,
        is_dir,
        label,
        files,
        folders,
        open_rel,
        entries,
    })
}

fn snapshot_trash_item(root: &Path, trash_name: &str) -> Option<TrashBackup> {
    let target = root.join(".trash").join(trash_name);
    if !target.exists() {
        return None;
    }
    let meta = read_trash_meta(root);
    let original_rel = original_rel_from_trash(root, &meta, trash_name);
    let deleted_at = meta
        .get(trash_name)
        .and_then(|e| e.deleted_at())
        .unwrap_or_else(|| now_ns_epoch() as u128);
    let is_dir = target.is_dir();
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    let mut total = 0usize;
    if is_dir {
        let mut stack = vec![(target.clone(), String::new())];
        while let Some((dir, rel)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { return None };
            for entry in rd.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                let child_rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
                if path.is_dir() {
                    dirs.push(child_rel.clone());
                    stack.push((path, child_rel));
                } else if path.is_file() {
                    let bytes = std::fs::read(&path).ok()?;
                    total = total.saturating_add(bytes.len());
                    if total > MAX_TRASH_BACKUP_BYTES {
                        return None;
                    }
                    files.push((child_rel, bytes));
                }
            }
        }
    } else if target.is_file() {
        let bytes = std::fs::read(&target).ok()?;
        if bytes.len() > MAX_TRASH_BACKUP_BYTES {
            return None;
        }
        files.push((String::new(), bytes));
    }
    Some(TrashBackup {
        trash_name: trash_name.to_string(),
        original_rel,
        deleted_at,
        is_dir,
        dirs,
        files,
    })
}

pub fn put_back_in_trash(root: &Path, backup: &TrashBackup) -> std::io::Result<Vec<TrashEntry>> {
    let trash_name = &backup.trash_name;
    if trash_name.is_empty() || trash_name.contains('/') || trash_name.contains('\\') || trash_name == "." || trash_name == ".." {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid trash entry"));
    }
    let dir = root.join(".trash");
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(trash_name);
    if backup.is_dir {
        std::fs::create_dir_all(&target)?;
        for sub in &backup.dirs {
            std::fs::create_dir_all(target.join(sub))?;
        }
        for (rel, bytes) in &backup.files {
            let p = target.join(rel);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent)?;
            }
            write_atomic(&p, bytes)?;
        }
    } else if let Some((_, bytes)) = backup.files.first() {
        write_atomic(&target, bytes)?;
    }
    let mut meta = read_trash_meta(root);
    meta.insert(
        trash_name.clone(),
        TrashMetaEntry::Full {
            orig: sanitize_rel(&backup.original_rel),
            deleted_at: backup.deleted_at.min(u64::MAX as u128) as u64,
        },
    );
    write_trash_meta(root, &meta);
    Ok(list_trash(root))
}

pub fn delete_trash_item(root: &Path, trash_name: &str, trash: &mut Trash) -> std::io::Result<(Vec<TrashEntry>, Option<TrashBackup>)> {
    if trash_name.is_empty() || trash_name.contains('/') || trash_name.contains('\\') || trash_name == "." || trash_name == ".." {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid trash entry"));
    }
    let backup = snapshot_trash_item(root, trash_name);
    let target = root.join(".trash").join(trash_name);
    if target.is_dir() {
        std::fs::remove_dir_all(&target)?;
    } else if target.exists() {
        std::fs::remove_file(&target)?;
    }
    remove_trash_meta(root, trash_name);
    trash.retain(|_, v| v != &target);
    Ok((list_trash(root), backup))
}

pub fn empty_trash_dir(root: &Path, trash: &mut Trash) -> std::io::Result<()> {
    let dir = root.join(".trash");
    if dir.exists() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                std::fs::remove_dir_all(path)?;
            } else {
                std::fs::remove_file(path)?;
            }
        }
    }
    trash.retain(|_, v| !v.starts_with(&dir));
    Ok(())
}

/// Writes a file through a hidden, unique temporary file next to it and an atomic rename, so a
/// reader never sees a partial write and concurrent writers never collide on the temp path.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let seq = NEXT_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{name}.{}.{seq}.tarn-tmp", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Writes a note atomically: a hidden temporary file next to it, then a rename.
pub fn write_note(root: &Path, rel: &str, text: &str) -> std::io::Result<()> {
    write_atomic(&root.join(rel), text.as_bytes())
}


/// Moves a note file `rel` inside `root` into `<root>/.trash/` with deduplication and
/// `.trash/.meta.json` path recording so Trash restore puts it back in its original folder.
pub fn trash_file(root: &Path, rel: &str) -> std::io::Result<PathBuf> {
    let src = root.join(rel);
    let name = rel.replace('/', " - ");
    let dst = match name.rsplit_once('.') {
        Some((stem, ext)) => free(&root.join(".trash"), &name, |n| format!("{stem} {n}.{ext}"))?,
        None => free(&root.join(".trash"), &name, |n| format!("{name} {n}"))?,
    };
    std::fs::rename(&src, &dst)?;
    if let Some(tn) = dst.file_name().map(|n| n.to_string_lossy().into_owned()) {
        record_trash_meta(root, &tn, rel);
    }
    Ok(dst)
}

/// Moves a batch of vault files into `<root>/.trash/` with one atomic `.meta.json` update,
/// skipping files already missing on disk while recording each moved path for Undo.
pub fn trash_files_batch(root: &Path, rels: &[String], trash: &mut Trash) -> std::io::Result<()> {
    if rels.is_empty() {
        return Ok(());
    }
    let mut meta = read_trash_meta(root);
    let mut meta_dirty = false;
    let deleted_at = now_ns_epoch();
    let trash_dir = root.join(".trash");
    for rel in rels {
        let src = root.join(rel);
        if !src.exists() {
            continue;
        }
        let name = rel.replace('/', " - ");
        let dst = match name.rsplit_once('.') {
            Some((stem, ext)) => free(&trash_dir, &name, |n| format!("{stem} {n}.{ext}"))?,
            None => free(&trash_dir, &name, |n| format!("{name} {n}"))?,
        };
        std::fs::rename(&src, &dst)?;
        if let Some(tn) = dst.file_name().map(|n| n.to_string_lossy().into_owned()) {
            meta.insert(tn, TrashMetaEntry::Full { orig: sanitize_rel(rel), deleted_at });
            meta_dirty = true;
        }
        trash.insert(src, dst);
    }
    if meta_dirty {
        write_trash_meta(root, &meta);
    }
    Ok(())
}

/// Restores a batch of files previously moved by [`trash_files_batch`] back to their vault paths,
/// updating `.trash/.meta.json` once at the end.
pub fn restore_files_batch(root: &Path, rels: &[String], trash: &mut Trash) -> std::io::Result<()> {
    if rels.is_empty() {
        return Ok(());
    }
    let mut meta = read_trash_meta(root);
    let mut meta_dirty = false;
    for rel in rels {
        let dst = root.join(rel);
        let Some(src) = trash.remove(&dst) else { continue };
        if dst.exists() || !src.exists() {
            continue;
        }
        if let Some(d) = dst.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::rename(&src, &dst)?;
        if let Some(tn) = src.file_name().map(|n| n.to_string_lossy().into_owned())
            && meta.remove(&tn).is_some()
        {
            meta_dirty = true;
        }
    }
    if meta_dirty {
        write_trash_meta(root, &meta);
    }
    Ok(())
}

/// A path in `.trash` (made if missing) named `name`, or `numbered(2)`, `numbered(3)` and on
/// while the name is taken.
pub fn free(trash: &Path, name: &str, numbered: impl Fn(u32) -> String) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(trash)?;
    let mut dst = trash.join(name);
    let mut n = 2;
    while dst.exists() {
        dst = trash.join(numbered(n));
        n += 1;
    }
    Ok(dst)
}


/// Maximum image size in bytes considered for sync and attachments (50 MiB).
pub const MAX_IMAGE_BYTES: u64 = 50 * 1024 * 1024;

/// Lists all image files under `root` as `/`-separated relative paths, skipping hidden folders and
/// `node_modules`.
pub fn list_images(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if skip(&name) {
                continue;
            }
            let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push((e.path(), child)),
                Ok(t) if t.is_file() && crate::md::is_image(&name) => out.push(child),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_concurrent_writes_leave_valid_files_and_no_tmp_leftovers() {
        let root = std::env::temp_dir().join(format!("tarn-atomic-conc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let target = root.join("Shared.md");
        let bodies: Vec<String> = (0..8).map(|i| format!("# Writer {i}\n{}\n", "line ".repeat(200))).collect();
        let handles: Vec<_> = bodies
            .iter()
            .cloned()
            .map(|body| {
                let path = target.clone();
                std::thread::spawn(move || {
                    for _ in 0..20 {
                        write_atomic(&path, body.as_bytes()).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let final_body = std::fs::read_to_string(&target).unwrap();
        assert!(bodies.contains(&final_body), "final file must equal one complete write, never torn");
        let stray_tmp = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("tarn-tmp"));
        assert!(!stray_tmp, "no .tarn-tmp files may remain");
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn purge_expired_trash_removes_old_files_and_folders_and_keeps_meta_consistent() {
        let root = std::env::temp_dir().join(format!("tarn-trash-expiry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let trash_dir = root.join(".trash");
        std::fs::create_dir_all(trash_dir.join("OldFolder")).unwrap();
        std::fs::write(trash_dir.join("OldFolder/Inner.md"), "# Old\n").unwrap();
        std::fs::write(trash_dir.join("Expired.md"), "# Expired\n").unwrap();
        std::fs::write(trash_dir.join("Fresh.md"), "# Fresh\n").unwrap();
        std::fs::write(trash_dir.join("Future.md"), "# Future\n").unwrap();

        let now_secs: u64 = 1_800_000_000;
        let day: u64 = 86_400;
        let ns = |s: u64| s * 1_000_000_000;
        let mut meta = BTreeMap::new();
        meta.insert("Expired.md".into(), TrashMetaEntry::Full { orig: "Expired.md".into(), deleted_at: ns(now_secs - 10 * day) });
        meta.insert("OldFolder".into(), TrashMetaEntry::Full { orig: "Archive/OldFolder".into(), deleted_at: ns(now_secs - 8 * day) });
        meta.insert("Fresh.md".into(), TrashMetaEntry::Full { orig: "Fresh.md".into(), deleted_at: ns(now_secs - 2 * day) });
        meta.insert("Future.md".into(), TrashMetaEntry::Full { orig: "Future.md".into(), deleted_at: ns(now_secs + day) });
        meta.insert("StaleMissing.md".into(), TrashMetaEntry::Full { orig: "StaleMissing.md".into(), deleted_at: ns(now_secs - day) });
        write_trash_meta(&root, &meta);

        // Off (`max_age_secs == 0`) deletes nothing.
        assert_eq!(purge_expired_trash(&root, 0, now_secs).unwrap(), 0);
        assert!(trash_dir.join("Expired.md").is_file());

        // 7-day expiry purges Expired.md (10d) and OldFolder (8d), preserves Fresh.md (2d) and Future.md.
        assert_eq!(purge_expired_trash(&root, 7 * day, now_secs).unwrap(), 2);
        assert!(!trash_dir.join("Expired.md").exists());
        assert!(!trash_dir.join("OldFolder").exists());
        assert!(trash_dir.join("Fresh.md").is_file());
        assert!(trash_dir.join("Future.md").is_file());

        let meta_after = read_trash_meta(&root);
        assert_eq!(meta_after.len(), 2, "stale and expired keys pruned: {meta_after:?}");
        assert!(meta_after.contains_key("Fresh.md"));
        assert!(meta_after.contains_key("Future.md"));

        // 1-day expiry later removes Fresh.md, leaving only Future.md; then advancing clock clears manifest.
        assert_eq!(purge_expired_trash(&root, day, now_secs).unwrap(), 1);
        assert!(!trash_dir.join("Fresh.md").exists());
        assert_eq!(purge_expired_trash(&root, day, now_secs + 3 * day).unwrap(), 1);
        assert!(!trash_dir.join("Future.md").exists());
        assert!(!trash_dir.join(TRASH_META).exists(), "empty manifest removed once all items expire");
        let _ = std::fs::remove_dir_all(&root);
    }


    /// P-SIDE-04: pure read-only discovery parses Obsidian (`obsidian.json` across XDG, fallback
    /// `~/.config`, macOS `Library/Application Support`, Windows `APPDATA`) and Logseq
    /// (`~/.logseq/graphs/*.transit` URL-encoded and `+`-encoded, `.edn`, `preferences.json`,
    /// `~/.logseq/config/`), ignores invalid JSON/missing/file paths, deduplicates canonical paths,
    /// and excludes already-known Tarn folders.
    #[test]
    fn detect_existing_vaults_parses_obsidian_and_logseq_read_only() {
        let root = std::env::temp_dir().join(format!("tarn-detect-vaults-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let xdg = root.join("xdg");
        let appdata = root.join("appdata");

        // Vault directories on disk.
        let obs_a = home.join("Vaults/Obsidian Work");
        let obs_b = home.join("Vaults/Obsidian Personal");
        let obs_mac = home.join("Vaults/MacVault");
        let obs_win = home.join("Vaults/WinVault");
        let known_dir = home.join("Vaults/AlreadyInTarn");
        let ls_url = home.join("Graphs/Logseq URL");
        let ls_plus = home.join("Graphs/LogseqPlus");
        let ls_pref = home.join("Graphs/LogseqPref");
        let ls_edn = home.join("Graphs/LogseqEdn");
        let not_a_dir = home.join("Vaults/JustAFile.md");
        for d in [&obs_a, &obs_b, &obs_mac, &obs_win, &known_dir, &ls_url, &ls_plus, &ls_pref, &ls_edn] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(&not_a_dir, "# not a dir\n").unwrap();

        // 1. Obsidian XDG config with open/ts ordering, non-existent, file, relative, and known paths.
        std::fs::create_dir_all(xdg.join("obsidian")).unwrap();
        std::fs::write(
            xdg.join("obsidian/obsidian.json"),
            serde_json::json!({
                "vaults": {
                    "b": { "path": obs_b.to_string_lossy(), "ts": 100, "open": false },
                    "a": { "path": obs_a.to_string_lossy(), "ts": 200, "open": true },
                    "missing": { "path": home.join("Vaults/DoesNotExist").to_string_lossy(), "ts": 999 },
                    "file": { "path": not_a_dir.to_string_lossy(), "ts": 999 },
                    "rel": { "path": "relative/path", "ts": 999 },
                    "known": { "path": known_dir.to_string_lossy(), "ts": 999 },
                    "dup": { "path": format!("{}/.", obs_a.to_string_lossy()), "ts": 50 },
                    "bad": "not-an-object"
                }
            })
            .to_string(),
        )
        .unwrap();

        // macOS and Windows Obsidian config paths.
        std::fs::create_dir_all(home.join("Library/Application Support/obsidian")).unwrap();
        std::fs::write(
            home.join("Library/Application Support/obsidian/obsidian.json"),
            serde_json::json!({ "vaults": { "m": { "path": "~/Vaults/MacVault", "ts": 50 } } }).to_string(),
        )
        .unwrap();
        std::fs::create_dir_all(appdata.join("obsidian")).unwrap();
        std::fs::write(
            appdata.join("obsidian/obsidian.json"),
            serde_json::json!({ "vaults": { "w": { "path": obs_win.to_string_lossy(), "ts": 40 } } }).to_string(),
        )
        .unwrap();

        // 2. Logseq configs: graphs/*.transit (URL-encoded + `+`-encoded), graphs/*.edn,
        //    preferences.json, and config/config.edn, plus duplicate of obs_a and corrupt JSON.
        let ls_graphs = home.join(".logseq/graphs");
        let ls_config = home.join(".logseq/config");
        std::fs::create_dir_all(&ls_graphs).unwrap();
        std::fs::create_dir_all(&ls_config).unwrap();

        let pct_url = ls_url
            .to_string_lossy()
            .replace('/', "%2F")
            .replace(' ', "%20");
        std::fs::write(ls_graphs.join(format!("logseq_local_{pct_url}.transit")), "not-read-binary").unwrap();

        let plus_encoded = format!(
            "++{}",
            ls_plus
                .to_string_lossy()
                .trim_start_matches('/')
                .replace('/', "+")
        );
        std::fs::write(ls_graphs.join(format!("logseq_local_{plus_encoded}.transit")), "not-read-binary").unwrap();

        std::fs::write(
            ls_graphs.join("custom.edn"),
            format!(
                ";; comment :path \"/should/ignore\"\n{{:path \"{}\" :name \"Ignored\"}}\n",
                ls_edn.to_string_lossy()
            ),
        )
        .unwrap();

        std::fs::write(
            home.join(".logseq/preferences.json"),
            serde_json::json!({
                "local-graphs": [
                    "~/Graphs/LogseqPref",
                    obs_a.to_string_lossy(),
                    home.join("Graphs/MissingGraph").to_string_lossy()
                ],
                "graph-paths": [{ "path": known_dir.to_string_lossy() }]
            })
            .to_string(),
        )
        .unwrap();

        std::fs::write(ls_config.join("broken.json"), "{invalid json").unwrap();

        let found = detect_existing_vaults_in(Some(&home), Some(&xdg), Some(&appdata), &[known_dir.clone()]);
        let summary: Vec<(&str, DetectedSource)> = found.iter().map(|v| (v.name.as_str(), v.source)).collect();
        assert_eq!(
            summary,
            vec![
                ("Obsidian Work", DetectedSource::Obsidian),
                ("Obsidian Personal", DetectedSource::Obsidian),
                ("MacVault", DetectedSource::Obsidian),
                ("WinVault", DetectedSource::Obsidian),
                ("Logseq URL", DetectedSource::Logseq),
                ("LogseqEdn", DetectedSource::Logseq),
                ("LogseqPlus", DetectedSource::Logseq),
                ("LogseqPref", DetectedSource::Logseq),
            ],
            "unexpected detected vaults: {found:#?}"
        );

        // Fallback to ~/.config/obsidian/obsidian.json when XDG_CONFIG_HOME is None.
        std::fs::create_dir_all(home.join(".config/obsidian")).unwrap();
        std::fs::write(home.join(".config/obsidian/obsidian.json"), "{broken json").unwrap();
        let fallback_broken = detect_existing_vaults_in(Some(&home), None, None, &[known_dir.clone()]);
        assert!(
            fallback_broken.iter().any(|v| v.name == "MacVault")
                && fallback_broken.iter().any(|v| v.name == "Logseq URL"),
            "invalid obsidian.json must not fail other sources: {fallback_broken:#?}"
        );

        // Verify read-only: no files were created inside any discovered vault directory.
        for d in [&obs_a, &obs_b, &ls_url, &ls_plus, &ls_pref, &ls_edn] {
            assert_eq!(std::fs::read_dir(d).unwrap().count(), 0, "discovery must not touch {}", d.display());
        }

        let _ = std::fs::remove_dir_all(&root);
    }


}
