//! What Tarn keeps between runs: settings, known folders and each folder's open tabs.
//! It lives in the user's config folder as `state.json`, never inside a notes folder.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

fn yes() -> bool {
    true
}

/// Reading and writing line-height density (`P-MD-08`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineHeight {
    Compact,
    #[default]
    Default,
    Relaxed,
}

impl LineHeight {
    pub const fn label(self) -> &'static str {
        match self {
            LineHeight::Compact => "Compact",
            LineHeight::Default => "Default",
            LineHeight::Relaxed => "Relaxed",
        }
    }

    /// Preview prose leading factor (`PAGE-11`: `1.6` at Default).
    pub const fn preview_lead(self) -> f32 {
        match self {
            LineHeight::Compact => 1.4,
            LineHeight::Default => 1.6,
            LineHeight::Relaxed => 1.85,
        }
    }

    /// Source editor line-height multiplier over the 1.3 em base (`WR-07`: `1.55` at Default).
    pub const fn source_mult(self) -> f32 {
        match self {
            LineHeight::Compact => 1.35,
            LineHeight::Default => 1.55,
            LineHeight::Relaxed => 1.80,
        }
    }
}

/// Phosphor icon weight/style for UI chrome (`Settings -> Appearance`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconStyle {
    #[default]
    Regular,
    Bold,
    Fill,
    Duotone,
}

impl IconStyle {
    pub const ALL: [IconStyle; 4] = [IconStyle::Regular, IconStyle::Bold, IconStyle::Fill, IconStyle::Duotone];

    pub const fn label(self) -> &'static str {
        match self {
            IconStyle::Regular => "Regular",
            IconStyle::Bold => "Bold",
            IconStyle::Fill => "Fill",
            IconStyle::Duotone => "Duotone",
        }
    }
}

/// Icon tinting mode for UI chrome (`Settings -> Appearance`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconColor {
    #[default]
    Neutral,
    Accent,
    Theme,
}

impl IconColor {
    pub const ALL: [IconColor; 3] = [IconColor::Neutral, IconColor::Accent, IconColor::Theme];

    pub const fn label(self) -> &'static str {
        match self {
            IconColor::Neutral => "Neutral",
            IconColor::Accent => "Accent",
            IconColor::Theme => "Theme",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// light, dark or system.
    pub theme: String,
    /// The theme for light mode. None picks Paper, or Omarchy's theme under "Match system".
    pub light_theme: Option<String>,
    /// The theme for dark mode. None picks Ink, or Omarchy's theme under "Match system".
    pub dark_theme: Option<String>,
    /// `#rrggbb`, or empty for the theme's own accent.
    pub accent: String,
    /// The source-mode font: an id in `theme::EDITOR_FONTS`, or `"system:<Family>"`.
    pub font: String,
    /// The body size in px, 9 to 32.
    pub size: u32,
    /// Reading and writing line-height step (`Compact`, `Default`, `Relaxed`; `P-MD-08`).
    pub line_height: LineHeight,
    pub width: String,
    /// The preview's prose font: an id in `theme::PROSE_FONTS`, or `"system:<Family>"`.
    pub preview_font: String,
    /// Code in both modes, an id in `theme::CODE_FONTS`.
    pub code_font: String,
    pub spellcheck: bool,
    pub continue_lists: bool,
    /// Lines outside the paragraph being written fade (WR-79).
    pub paragraph_focus: bool,
    /// Dim non-focused chrome and hints to 0% opacity after 800 ms of active typing in zen mode
    /// or paragraph focus (`P-ZEN-04`).
    pub quiet_while_typing: bool,
    /// Render a soft inner accent edge glow on selection outlines; off keeps outlines crisp.
    pub outline_blur: bool,
    /// Render canvas shapes and drawn lines in a subtle hand-drawn style instead of crisp vectors.
    pub canvas_sketchy: bool,
    /// Phosphor icon weight/style used across UI chrome (`regular`, `bold`, `fill`, `duotone`).
    pub icon_style: IconStyle,
    /// Icon tinting mode (`neutral`, `accent`, or `theme` semantic palette).
    pub icon_color: IconColor,
    /// The caret line stays at the middle of the view (WR-85).
    pub typewriter_scroll: bool,
    /// The formatting toolbar above the note, in source mode.
    pub toolbar: bool,
    pub update_links: bool,
    /// Minutes of inactivity before unlocked notes automatically re-lock (`0` = Off).
    pub auto_lock_mins: u32,
    /// Days to keep items in `.trash/` before automatic purge (`0` = Off, `7`, `14`, `30`).
    pub trash_expiry_days: u16,
    /// The sidebar's and menus' family, with no row in Settings (SB-07): `inter`, Inter Variable
    /// (default; older `"quattro"` values upgrade automatically), or `mono`, the system's monospace.
    pub panel_font: String,
    pub sync: Sync,
    pub mcp: Mcp,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            // omarky follows the Omarchy theme, and the system's mode elsewhere.
            theme: "system".into(),
            light_theme: None,
            dark_theme: None,
            accent: String::new(),
            font: "quattro".into(),
            size: SIZE_DEFAULT,
            line_height: LineHeight::Default,
            width: "readable".into(),
            preview_font: "quattro".into(),
            code_font: "ia-mono".into(),
            spellcheck: false,
            continue_lists: true,
            paragraph_focus: false,
            quiet_while_typing: true,
            outline_blur: false,
            canvas_sketchy: false,
            icon_style: IconStyle::Regular,
            icon_color: IconColor::Neutral,
            typewriter_scroll: false,
            toolbar: true,
            update_links: true,
            auto_lock_mins: 15,
            trash_expiry_days: 0,
            panel_font: "inter".into(),
            sync: Sync::default(),
            mcp: Mcp::default(),
        }
    }
}

impl Settings {
    /// Automatic Trash expiry window in seconds, or `None` when disabled (`0`).
    pub fn trash_expiry_secs(&self) -> Option<u64> {
        (self.trash_expiry_days > 0).then(|| self.trash_expiry_days as u64 * 86_400)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Sync {
    pub provider: String,
    /// Provider id to field key to value.
    pub cfg: BTreeMap<String, BTreeMap<String, String>>,
    pub when: String,
    pub encrypt: bool,
    pub pass: String,
    /// The last "Test connection" passed with these settings.
    pub connected: bool,
    /// When the last sync finished, in milliseconds since 1970.
    pub last_sync: Option<i64>,
    /// The remote folder of each notes folder, by its path. A notes folder without one uses
    /// `tarn/<folder name>/`, so two notes folders never share a remote folder by accident.
    pub folders: BTreeMap<String, String>,
}

impl Default for Sync {
    fn default() -> Self {
        Sync { provider: "none".into(), cfg: BTreeMap::new(), when: "save".into(), encrypt: false, pass: String::new(), connected: false, last_sync: None, folders: BTreeMap::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Mcp {
    pub enabled: bool,
    pub transport: String,
    pub port: String,
    pub access: String,
    pub confirm: bool,
    /// Folders apps cannot see. An empty string is the folder root.
    pub hidden: Vec<String>,
    pub token: String,
    pub tools: BTreeMap<String, bool>,
}

pub const MCP_TOOLS: [(&str, &str, bool); 14] = [
    ("list_notes", "List notes and folders", false),
    ("outline_note", "List headings and section refs for a note", false),
    ("read_note", "Read a note or section as Markdown", false),
    ("search_notes", "Full-text and tag search", false),
    ("get_backlinks", "Find notes that link to a note", false),
    ("create_note", "Create a new note", true),
    ("update_note", "Replace or append to a note or section", true),
    ("rename_note", "Rename a note and update links", true),
    ("move_note", "Move a note and rewrite wiki links", true),
    ("delete_note", "Move a note to the trash", true),
    ("list_canvases", "List canvases in Canvases/", false),
    ("read_canvas", "Read a canvas file as structured JSON", false),
    ("create_canvas", "Create a new empty canvas", true),
    ("update_canvas", "Add, move, remove, or connect items on a canvas", true),
];

impl Default for Mcp {
    fn default() -> Self {
        let on = [
            "list_notes",
            "outline_note",
            "read_note",
            "search_notes",
            "get_backlinks",
            "create_note",
            "update_note",
            "move_note",
            "list_canvases",
            "read_canvas",
            "create_canvas",
            "update_canvas",
        ];
        Mcp {
            enabled: false,
            transport: "stdio".into(),
            port: "3917".into(),
            access: "read".into(),
            confirm: false,
            hidden: Vec::new(),
            token: new_token(),
            tools: MCP_TOOLS.iter().map(|(id, _, _)| (id.to_string(), on.contains(id))).collect(),
        }
    }
}

impl Mcp {
    /// Whether a connected app may call `tool`, given the access level.
    pub fn allows(&self, tool: &str) -> bool {
        let write = MCP_TOOLS.iter().find(|t| t.0 == tool).is_some_and(|t| t.2);
        (!write || self.access == "write") && self.tools.get(tool).copied().unwrap_or(false)
    }
}

/// A random `qk_` token, 28 characters from an unambiguous alphabet.
pub fn new_token() -> String {
    let a = b"abcdefghijkmnopqrstuvwxyz23456789";
    let mut bytes = [0u8; 28];
    if getrandom::getrandom(&mut bytes).is_err() {
        let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64)
            ^ std::process::id() as u64;
        for b in &mut bytes {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = seed as u8;
        }
    }
    let mut t = String::from("qk_");
    for b in bytes {
        t.push(a[b as usize % a.len()] as char);
    }
    t
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct VaultRef {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<String>,
    pub active: Option<String>,
    pub recent: Vec<String>,
    pub expanded: Vec<String>,
    /// Explicit per-note mode overrides (so kanban notes without saved state auto-enter Board).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub note_modes: BTreeMap<String, String>,
    /// Pinned note paths for this folder, in pin order (`P-SIDE-03`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<String>,
    /// Sidebar note sort order for this folder (`P-SIDE-03`).
    #[serde(default, skip_serializing_if = "crate::sidebar::NoteSort::is_default")]
    pub sort: crate::sidebar::NoteSort,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Persist {
    pub vaults: Vec<VaultRef>,
    /// The folder open when Tarn quit. None opens the welcome screen.
    pub last: Option<PathBuf>,
    pub sessions: BTreeMap<String, Session>,
    pub mode: String,
    /// The linear mode `Ctrl+M` leaves the map for, when `mode` is the map (KEY-102).
    pub back: String,
    #[serde(default = "yes")]
    pub left_open: bool,
    #[serde(default = "yes")]
    pub right_open: bool,
    pub settings: Settings,
    /// Set once the sample folder exists, so deleting it does not bring it back.
    pub seeded: bool,
    /// The sidebar's fold and handle, once for every folder (SB-46, SB-47).
    pub sidebar: crate::sidebar::Layout,
    /// Remembered last view & layout for newly placed canvas notes (`m3`).
    #[serde(default)]
    pub canvas_last_view: Option<String>,
    #[serde(default)]
    pub canvas_last_layout: Option<String>,
    /// Whether the bottom-left Canvas Overview minimap is visible.
    #[serde(default = "yes")]
    pub canvas_minimap: bool,
    /// True when loaded from an existing `state.json` on disk (not fresh default state).
    #[serde(skip)]
    pub loaded_from_disk: bool,
}

impl Default for Persist {
    fn default() -> Self {
        Persist {
            vaults: Vec::new(),
            last: None,
            sessions: BTreeMap::new(),
            mode: "source".into(),
            back: "source".into(),
            left_open: true,
            // omarky opens with its outline closed.
            right_open: false,
            settings: Settings::default(),
            seeded: false,
            sidebar: crate::sidebar::Layout::default(),
            canvas_last_view: None,
            canvas_last_layout: None,
            canvas_minimap: true,
            loaded_from_disk: false,
        }
    }
}

pub fn dirs() -> Option<rune::dirs::AppDirs> {
    rune::dirs::AppDirs::new("tarn")
}

/// Carries the settings over from the app's former name, Quire: copies the old config folder's
/// files into Tarn's, once. The old folder stays, so an old install keeps working.
pub fn migrate_legacy_config() {
    if std::env::var_os("TARN_STATE").is_some() {
        return;
    }
    let Some(dirs) = dirs() else { return };
    let new = dirs.config();
    if let Err(e) = migrate_config(&new.with_file_name("quire"), new) {
        eprintln!("tarn: could not bring over the Quire settings: {e}");
    }
}

/// `state.json` is written last, so a copy that stopped part way runs again.
fn migrate_config(old: &std::path::Path, new: &std::path::Path) -> std::io::Result<()> {
    if new.join("state.json").exists() {
        return Ok(());
    }
    let Ok(bytes) = std::fs::read(old.join("state.json")) else { return Ok(()) };
    let mut st: Persist = serde_json::from_slice(&bytes)?;
    // The default remote folder was `quire/<name>/`. Pin it for the folders Quire knew, so
    // they keep syncing with the notes they already have in the bucket.
    if st.settings.sync.provider != "none" {
        for v in &st.vaults {
            let prefix = st.settings.sync.folders.entry(v.path.to_string_lossy().into_owned()).or_default();
            if prefix.trim().is_empty() {
                *prefix = format!("quire/{}/", v.name);
            }
        }
    }
    std::fs::create_dir_all(new.join("sync"))?;
    // The last-sync records, without which the first sync keeps both versions of a changed note.
    if let Ok(records) = std::fs::read_dir(old.join("sync")) {
        for r in records {
            let r = r?;
            std::fs::copy(r.path(), new.join("sync").join(r.file_name()))?;
        }
    }
    if old.join("keybindings.json").exists() {
        std::fs::copy(old.join("keybindings.json"), new.join("keybindings.json"))?;
    }
    write_state(&new.join("state.json"), &st)
}

/// Application data directory (`$XDG_DATA_HOME/tarn` on Linux, respecting `HOME`).
pub fn data_dir() -> Option<PathBuf> {
    dirs().map(|d| d.data().to_path_buf())
}

fn state_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TARN_STATE") {
        return Some(PathBuf::from(p));
    }
    dirs().map(|d| d.config().join("state.json"))
}

pub fn keybindings_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("TARN_KEYMAP") {
        return Some(PathBuf::from(p));
    }
    if let Ok(p) = std::env::var("TARN_STATE") {
        let p = PathBuf::from(p);
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("tarn");
        return Some(p.with_file_name(format!("{stem}.keybindings.json")));
    }
    dirs().map(|d| d.config().join("keybindings.json"))
}

pub fn load_keybindings() -> BTreeMap<String, Vec<String>> {
    let Some(p) = keybindings_path() else { return BTreeMap::new() };
    std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_keybindings(bindings: &BTreeMap<String, Vec<String>>) -> std::io::Result<()> {
    let Some(path) = keybindings_path() else { return Ok(()) };
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(bindings).unwrap_or_default())?;
    std::fs::rename(&tmp, &path)
}

pub const SIZE_MIN: u32 = 9;
pub const SIZE_MAX: u32 = 32;
pub const SIZE_DEFAULT: u32 = 14;

/// omarky's zoom ladder: round(14.4 × z) for z from 0.6 to 2.2 in steps of 0.1.
const ZOOM_LADDER: [u32; 17] = [9, 10, 12, 13, 14, 16, 17, 19, 20, 22, 23, 24, 26, 27, 29, 30, 32];

/// The next size on the zoom ladder above (`up`) or below the current one. A size set off
/// the ladder in Settings joins it here.
pub fn zoom_step(size: u32, up: bool) -> u32 {
    if up {
        ZOOM_LADDER.iter().copied().find(|&z| z > size).unwrap_or(SIZE_MAX)
    } else {
        ZOOM_LADDER.iter().rev().copied().find(|&z| z < size).unwrap_or(SIZE_MIN)
    }
}

pub fn load() -> Persist {
    let Some(p) = state_path() else { return Persist::default() };
    let Ok(bytes) = std::fs::read(&p) else { return Persist::default() };
    let mut st: Persist = match serde_json::from_slice(&bytes) {
        Ok(st) => st,
        Err(_) => return Persist::default(),
    };
    st.settings.size = st.settings.size.clamp(SIZE_MIN, SIZE_MAX);
    st.loaded_from_disk = true;
    st
}

/// Writes the state file atomically, readable only by the user (it can hold sync keys).
pub fn save(p: &Persist) -> std::io::Result<()> {
    let Some(path) = state_path() else { return Ok(()) };
    write_state(&path, p)
}

fn write_state(path: &std::path::Path, p: &Persist) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(p).unwrap_or_default())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path)
}

/// `~/Documents`, or the XDG documents folder on Linux.
pub fn documents_dir() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    if cfg!(target_os = "linux")
        && let Ok(conf) = std::fs::read_to_string(home.join(".config/user-dirs.dirs"))
    {
        for line in conf.lines() {
            if let Some(v) = line.strip_prefix("XDG_DOCUMENTS_DIR=") {
                let v = v.trim_matches('"').replace("$HOME", &home.to_string_lossy());
                if !v.is_empty() {
                    return PathBuf::from(v);
                }
            }
        }
    }
    home.join("Documents")
}

/// A path with the home folder written as `~`.
pub fn tilde(p: &std::path::Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home {
        Some(h) if !h.as_os_str().is_empty() && p.starts_with(&h) => {
            let rest = p.strip_prefix(&h).unwrap_or(p);
            if rest.as_os_str().is_empty() { "~".into() } else { format!("~/{}", rest.to_string_lossy()) }
        }
        _ => p.to_string_lossy().into_owned(),
    }
}
