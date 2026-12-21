//! Canvas file format (`Canvases/<name>.canvas`): JSON with one object per line in a steady order,
//! preserving unknown keys and unknown node types across saves.
//!
//! Never writes the body text of a locked note into a canvas file.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::ops::Range;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Folder inside a vault where canvases live.
pub const CANVASES_DIR: &str = "Canvases";

/// Current canvas file format version.
pub const VERSION: u32 = 1;

/// Returns true when `path` ends with `.canvas` (case-insensitive, UTF-8 safe).
pub fn is_canvas(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 7 && b[b.len() - 7..].eq_ignore_ascii_case(b".canvas")
}

/// Returns true when `path` ends with `.pdf` (case-insensitive, UTF-8 safe).
pub fn is_pdf(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 4 && b[b.len() - 4..].eq_ignore_ascii_case(b".pdf")
}

/// Strips a trailing `.canvas` suffix (case-insensitive) if present.
pub fn strip_canvas(path: &str) -> &str {
    if is_canvas(path) {
        path.get(..path.len() - 7).unwrap_or(path)
    } else {
        path
    }
}

/// Display name of a canvas path: filename without its folder and without `.canvas`.
pub fn canvas_name(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    strip_canvas(name)
}

/// Parse error carrying the 1-based line and column that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasParseError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl fmt::Display for CanvasParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Line {}, column {}: {}", self.line, self.column, self.message)
    }
}

impl std::error::Error for CanvasParseError {}

/// Reference to a lifted or linked block inside a Markdown note, remembered by its heading and
/// content fingerprint with nothing written into the note itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockRef {
    pub under: String,
    pub kind: String,
    pub hash: String,
    pub nth: usize,
}

/// One node on a canvas. Plain fields are shared across node types; kind-specific data lives in
/// `props`; any unknown plain keys survive in `extra`.
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasNode {
    pub id: String,
    pub kind: String,
    pub file: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub props: BTreeMap<String, Value>,
    pub extra: BTreeMap<String, Value>,
}

impl CanvasNode {
    /// Creates a new note (`type: "file"`) node with optional view and layout props.
    pub fn file(id: impl Into<String>, file: impl Into<String>, x: f64, y: f64, width: f64, height: f64, view: &str, layout: Option<&str>) -> Self {
        let mut props = BTreeMap::new();
        props.insert("view".into(), Value::String(view.into()));
        if let Some(l) = layout {
            props.insert("layout".into(), Value::String(l.into()));
        }
        Self {
            id: id.into(),
            kind: "file".into(),
            file: Some(file.into()),
            x,
            y,
            width,
            height,
            props,
            extra: BTreeMap::new(),
        }
    }

    /// Creates a new text card (`type: "text"`).
    pub fn text_card(id: impl Into<String>, text: impl Into<String>, x: f64, y: f64, width: f64, height: f64) -> Self {
        let mut props = BTreeMap::new();
        props.insert("text".into(), Value::String(text.into()));
        Self {
            id: id.into(),
            kind: "text".into(),
            file: None,
            x,
            y,
            width,
            height,
            props,
            extra: BTreeMap::new(),
        }
    }

    /// Returns a string property from `props`.
    pub fn prop_str(&self, key: &str) -> Option<&str> {
        self.props.get(key).and_then(Value::as_str)
    }

    /// Returns a boolean property from `props`.
    pub fn prop_bool(&self, key: &str) -> Option<bool> {
        self.props.get(key).and_then(Value::as_bool)
    }

    /// Returns a numeric property from `props` as `f64`.
    pub fn prop_f64(&self, key: &str) -> Option<f64> {
        self.props.get(key).and_then(Value::as_f64)
    }

    /// Returns the lifted block references in `props["blocks"]`, if any.
    pub fn blocks(&self) -> Option<Vec<BlockRef>> {
        let val = self.props.get("blocks")?;
        serde_json::from_value(val.clone()).ok()
    }

    /// Returns the group member ids in `props["members"]`, if any.
    pub fn members(&self) -> Vec<String> {
        self.props
            .get("members")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }
}

/// One directed line connecting two nodes (or blocks inside them).
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub label: String,
    pub props: BTreeMap<String, Value>,
    pub extra: BTreeMap<String, Value>,
}

impl CanvasEdge {
    pub fn new(id: impl Into<String>, from: impl Into<String>, to: impl Into<String>, label: impl Into<String>, is_path: bool) -> Self {
        let mut props = BTreeMap::new();
        if is_path {
            props.insert("path".into(), Value::Bool(true));
        }
        Self {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            label: label.into(),
            props,
            extra: BTreeMap::new(),
        }
    }

    pub fn is_path(&self) -> bool {
        self.props.get("path").and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn from_block(&self) -> Option<BlockRef> {
        self.props.get("fromBlock").and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub fn to_block(&self) -> Option<BlockRef> {
        self.props.get("toBlock").and_then(|v| serde_json::from_value(v.clone()).ok())
    }
}

/// Parsed representation of a `.canvas` file.
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasDoc {
    pub version: u32,
    pub nodes: Vec<CanvasNode>,
    pub edges: Vec<CanvasEdge>,
    pub extra: BTreeMap<String, Value>,
}

impl Default for CanvasDoc {
    fn default() -> Self {
        Self::empty()
    }
}

impl CanvasDoc {
    pub fn empty() -> Self {
        Self {
            version: VERSION,
            nodes: Vec::new(),
            edges: Vec::new(),
            extra: BTreeMap::new(),
        }
    }

    /// Generates a short unique node id with prefix `p` (e.g. `"n"`, `"t"`, `"g"`, `"l"`).
    pub fn next_id(&self, prefix: &str) -> String {
        let mut n = 1usize;
        loop {
            let cand = format!("{prefix}{n}");
            let used = self.nodes.iter().any(|x| x.id == cand) || self.edges.iter().any(|e| e.id == cand);
            if !used {
                return cand;
            }
            n += 1;
        }
    }

    /// Updates file references across nodes when a note, attachment, canvas, or folder is renamed
    /// or moved. Returns true if anything changed.
    pub fn rewrite_file_refs(&mut self, old_path: &str, new_path: &str) -> bool {
        if old_path == new_path {
            return false;
        }
        let mut changed = false;
        for node in &mut self.nodes {
            if node.file.as_deref() == Some(old_path) {
                node.file = Some(new_path.to_string());
                changed = true;
            }
            if node.kind == "canvas"
                && node.prop_str("canvas") == Some(old_path)
            {
                node.props.insert("canvas".into(), Value::String(new_path.to_string()));
                changed = true;
            }
            if node.kind == "scene"
                && node.prop_str("image") == Some(old_path)
            {
                node.props.insert("image".into(), Value::String(new_path.to_string()));
                changed = true;
            }
        }
        changed
    }

    /// Updates folder references (such as `pile` nodes watching a folder) when a folder is renamed.
    pub fn rewrite_folder_refs(&mut self, old_folder: &str, new_folder: &str) -> bool {
        if old_folder == new_folder || old_folder.is_empty() {
            return false;
        }
        let pre = format!("{old_folder}/");
        let mut changed = false;
        for node in &mut self.nodes {
            if let Some(f) = node.file.clone()
                && let Some(rest) = f.strip_prefix(&pre)
            {
                node.file = Some(format!("{new_folder}/{rest}"));
                changed = true;
            }
            if node.kind == "pile"
                && let Some(folder) = node.prop_str("folder").map(str::to_string)
            {
                if folder == old_folder {
                    node.props.insert("folder".into(), Value::String(new_folder.to_string()));
                    changed = true;
                } else if let Some(rest) = folder.strip_prefix(&pre) {
                    node.props.insert("folder".into(), Value::String(format!("{new_folder}/{rest}")));
                    changed = true;
                }
            }
        }
        changed
    }

    /// Ensures no locked note's body text or heading titles are stored inside the canvas file.
    /// Plaintext fields (`text`, `snippet`, `preview`, `body`, `excerpt`) are removed, while
    /// lifted `blocks` and edge `fromBlock`/`toBlock` references keep their opaque `(kind, hash, nth)`
    /// identity with `"under"` scrubbed to `""` so a lifted card of a locked note never degenerates
    /// into a whole-note card (`S13`).
    pub fn strip_locked_note_text(&mut self, is_locked: impl Fn(&str) -> bool) -> bool {
        fn scrub_block_ref(v: &mut Value) -> bool {
            let Some(obj) = v.as_object_mut() else { return false };
            if let Some(under) = obj.get_mut("under")
                && under.as_str().is_some_and(|s| !s.is_empty())
            {
                *under = Value::String(String::new());
                return true;
            }
            false
        }
        let mut changed = false;
        for node in &mut self.nodes {
            if node.kind == "file"
                && let Some(file) = node.file.as_deref()
                && is_locked(file)
            {
                for forbidden in ["text", "snippet", "preview", "body", "excerpt"] {
                    if node.props.remove(forbidden).is_some() {
                        changed = true;
                    }
                    if node.extra.remove(forbidden).is_some() {
                        changed = true;
                    }
                }
                if let Some(Value::Array(arr)) = node.props.get_mut("blocks") {
                    for item in arr.iter_mut() {
                        if scrub_block_ref(item) {
                            changed = true;
                        }
                    }
                }
                if node.extra.remove("blocks").is_some() {
                    changed = true;
                }
            }
        }
        // Scrub heading text (`under`) inside block references on edges touching a locked note.
        let locked_ids: std::collections::HashSet<&str> = self
            .nodes
            .iter()
            .filter(|n| n.kind == "file" && n.file.as_deref().is_some_and(&is_locked))
            .map(|n| n.id.as_str())
            .collect();
        if !locked_ids.is_empty() {
            for edge in &mut self.edges {
                if locked_ids.contains(edge.from.as_str())
                    && let Some(v) = edge.props.get_mut("fromBlock")
                    && scrub_block_ref(v)
                {
                    changed = true;
                }
                if locked_ids.contains(edge.to.as_str())
                    && let Some(v) = edge.props.get_mut("toBlock")
                    && scrub_block_ref(v)
                {
                    changed = true;
                }
            }
        }
        changed
    }
}

#[derive(Deserialize)]
struct RawDoc {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    nodes: Vec<RawNode>,
    #[serde(default)]
    edges: Vec<RawEdge>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

fn default_version() -> u32 {
    VERSION
}

#[derive(Deserialize)]
struct RawNode {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    x: f64,
    #[serde(default)]
    y: f64,
    #[serde(default)]
    width: f64,
    #[serde(default)]
    height: f64,
    #[serde(default)]
    props: BTreeMap<String, Value>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct RawEdge {
    id: String,
    from: String,
    to: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    props: BTreeMap<String, Value>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

/// Parses a `.canvas` JSON document. Returns a `CanvasParseError` with the 1-based failing line
/// and column whenever the input is not valid canvas JSON.
pub fn parse(raw: &str) -> Result<CanvasDoc, CanvasParseError> {
    let raw_doc: RawDoc = serde_json::from_str(raw).map_err(|e| CanvasParseError {
        line: e.line().max(1),
        column: e.column().max(1),
        message: e.to_string(),
    })?;
    Ok(CanvasDoc {
        version: raw_doc.version,
        nodes: raw_doc
            .nodes
            .into_iter()
            .map(|n| CanvasNode {
                id: n.id,
                kind: n.kind,
                file: n.file,
                x: sanitize_num(n.x),
                y: sanitize_num(n.y),
                width: sanitize_num(n.width),
                height: sanitize_num(n.height),
                props: n.props,
                extra: n.extra,
            })
            .collect(),
        edges: raw_doc
            .edges
            .into_iter()
            .map(|e| CanvasEdge {
                id: e.id,
                from: e.from,
                to: e.to,
                label: e.label,
                props: e.props,
                extra: e.extra,
            })
            .collect(),
        extra: raw_doc.extra,
    })
}

fn sanitize_num(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

fn format_num(out: &mut String, v: f64) {
    let v = sanitize_num(v);
    let rounded = (v * 100.0).round() / 100.0;
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    if rounded.fract() == 0.0 && rounded.abs() < (i64::MAX as f64) {
        use std::fmt::Write;
        let _ = write!(out, "{}", rounded as i64);
    } else {
        let s = serde_json::to_string(&rounded).unwrap_or_else(|_| "0".into());
        out.push_str(&s);
    }
}

fn write_json_str(out: &mut String, s: &str) {
    out.push_str(&serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()));
}

fn write_value_compact(out: &mut String, v: &Value) {
    // serde_json::Map uses BTreeMap by default, so serializing a Value produces steady sorted keys.
    out.push_str(&serde_json::to_string(v).unwrap_or_else(|_| "null".into()));
}

fn write_props(out: &mut String, props: &BTreeMap<String, Value>) {
    let mut map = Map::new();
    for (k, v) in props {
        map.insert(k.clone(), v.clone());
    }
    write_value_compact(out, &Value::Object(map));
}

fn write_node_line(out: &mut String, n: &CanvasNode) {
    out.push('{');
    out.push_str("\"id\":");
    write_json_str(out, &n.id);
    out.push_str(",\"type\":");
    write_json_str(out, &n.kind);
    if let Some(file) = &n.file {
        out.push_str(",\"file\":");
        write_json_str(out, file);
    }
    out.push_str(",\"x\":");
    format_num(out, n.x);
    out.push_str(",\"y\":");
    format_num(out, n.y);
    out.push_str(",\"width\":");
    format_num(out, n.width);
    out.push_str(",\"height\":");
    format_num(out, n.height);
    if !n.props.is_empty() {
        out.push_str(",\"props\":");
        write_props(out, &n.props);
    }
    for (k, v) in &n.extra {
        out.push(',');
        write_json_str(out, k);
        out.push(':');
        write_value_compact(out, v);
    }
    out.push('}');
}

fn write_edge_line(out: &mut String, e: &CanvasEdge) {
    out.push('{');
    out.push_str("\"id\":");
    write_json_str(out, &e.id);
    out.push_str(",\"from\":");
    write_json_str(out, &e.from);
    out.push_str(",\"to\":");
    write_json_str(out, &e.to);
    out.push_str(",\"label\":");
    write_json_str(out, &e.label);
    if !e.props.is_empty() {
        out.push_str(",\"props\":");
        write_props(out, &e.props);
    }
    for (k, v) in &e.extra {
        out.push(',');
        write_json_str(out, k);
        out.push(':');
        write_value_compact(out, v);
    }
    out.push('}');
}

/// Serializes `doc` into steady one-object-per-line JSON so moving one card is a one-line diff.
pub fn serialize(doc: &CanvasDoc) -> String {
    let mut out = String::with_capacity(128 + doc.nodes.len() * 120 + doc.edges.len() * 80);
    out.push_str("{\n");
    out.push_str(&format!(" \"version\": {},\n", doc.version));
    if doc.nodes.is_empty() {
        out.push_str(" \"nodes\": [],\n");
    } else {
        out.push_str(" \"nodes\": [\n");
        for (i, n) in doc.nodes.iter().enumerate() {
            out.push_str("  ");
            write_node_line(&mut out, n);
            if i + 1 < doc.nodes.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str(" ],\n");
    }
    let has_extra = !doc.extra.is_empty();
    if doc.edges.is_empty() {
        out.push_str(if has_extra { " \"edges\": [],\n" } else { " \"edges\": []\n" });
    } else {
        out.push_str(" \"edges\": [\n");
        for (i, e) in doc.edges.iter().enumerate() {
            out.push_str("  ");
            write_edge_line(&mut out, e);
            if i + 1 < doc.edges.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str(if has_extra { " ],\n" } else { " ]\n" });
    }
    for (idx, (k, v)) in doc.extra.iter().enumerate() {
        out.push(' ');
        write_json_str(&mut out, k);
        out.push_str(": ");
        write_value_compact(&mut out, v);
        if idx + 1 < doc.extra.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("}\n");
    out
}

/// One liftable block or heading section inside a Markdown note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedBlock {
    pub block_ref: BlockRef,
    /// Exact 0-based source line range of this block.
    pub lines: Range<usize>,
    /// For a heading, its entire section up to the next heading of equal or higher level;
    /// for all other blocks, identical to `lines`.
    pub section_lines: Range<usize>,
    /// Short plain-text excerpt for placeholders and pickers.
    pub excerpt: String,
    /// Raw Markdown text of `section_lines`.
    pub raw: String,
}

/// Outcome of resolving a `BlockRef` against a note's current Markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedBlock {
    Exact(IndexedBlock),
    /// The line was rewritten elsewhere: never guess silently; offer candidates under the same
    /// heading first so the user can re-pick explicitly.
    Changed { candidates: Vec<IndexedBlock> },
}

/// Short 4-hex-char deterministic content fingerprint for a lifted block (`SPEC.md` format).
pub fn block_hash(text: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    let mut prev_ws = true;
    for b in text.trim().bytes() {
        let is_ws = b.is_ascii_whitespace();
        if is_ws {
            if prev_ws {
                continue;
            }
            h ^= b' ' as u32;
            h = h.wrapping_mul(0x0100_0193);
            prev_ws = true;
        } else {
            h ^= b as u32;
            h = h.wrapping_mul(0x0100_0193);
            prev_ws = false;
        }
    }
    format!("{:04x}", (h ^ (h >> 16)) & 0xffff)
}

fn strip_heading_prefix(line: &str) -> Option<(usize, &str)> {
    let t = line.trim_start();
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) && t.as_bytes().get(hashes).is_some_and(|&b| b == b' ' || b == b'\t') {
        Some((hashes, t[hashes..].trim().trim_end_matches('#').trim()))
    } else {
        None
    }
}

fn strip_list_prefix(line: &str) -> Option<&str> {
    let t = line.trim_start();
    if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
        let rest = rest.trim_start();
        if let Some(task) = rest.strip_prefix("[ ] ").or_else(|| rest.strip_prefix("[x] ")).or_else(|| rest.strip_prefix("[X] ")) {
            return Some(task.trim());
        }
        return Some(rest.trim());
    }
    let digits = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && t[digits..].starts_with(". ") {
        return Some(t[digits + 2..].trim());
    }
    None
}

fn make_excerpt(s: &str, max_chars: usize) -> String {
    let clean: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (i, ch) in clean.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// Scans `markdown` into liftable blocks (headings with full section ranges, list items,
/// paragraphs, blockquotes, fenced code blocks) without touching the note itself.
pub fn index_note_blocks(markdown: &str) -> Vec<IndexedBlock> {
    let lines: Vec<&str> = markdown.lines().collect();
    let n = lines.len();
    let mut i = 0usize;

    // Skip YAML front matter if present.
    if n > 0 && lines[0].trim() == "---" {
        if let Some(end) = (1..n).find(|&j| lines[j].trim() == "---" || lines[j].trim() == "...") {
            i = end + 1;
        }
    }

    struct RawBlock {
        under: String,
        kind: &'static str,
        heading_level: Option<usize>,
        lines: Range<usize>,
        norm_text: String,
    }

    let mut raw_blocks: Vec<RawBlock> = Vec::new();
    let mut current_heading = String::new();

    while i < n {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if let Some((lvl, title)) = strip_heading_prefix(line) {
            let under = current_heading.clone();
            raw_blocks.push(RawBlock {
                under,
                kind: "heading",
                heading_level: Some(lvl),
                lines: i..i + 1,
                norm_text: title.to_string(),
            });
            current_heading = title.to_string();
            i += 1;
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fence = if trimmed.starts_with("```") { "```" } else { "~~~" };
            let start = i;
            i += 1;
            while i < n && !lines[i].trim_start().starts_with(fence) {
                i += 1;
            }
            if i < n {
                i += 1;
            }
            let body = lines[start..i].join("\n");
            raw_blocks.push(RawBlock {
                under: current_heading.clone(),
                kind: "code",
                heading_level: None,
                lines: start..i,
                norm_text: body,
            });
            continue;
        }
        if let Some(item_text) = strip_list_prefix(line) {
            let start = i;
            let base_indent = line.len() - line.trim_start().len();
            i += 1;
            while i < n {
                let nl = lines[i];
                if nl.trim().is_empty()
                    || strip_heading_prefix(nl).is_some()
                    || strip_list_prefix(nl).is_some()
                    || nl.trim_start().starts_with("```")
                    || nl.trim_start().starts_with('>')
                {
                    break;
                }
                let ind = nl.len() - nl.trim_start().len();
                if ind > base_indent {
                    i += 1;
                } else {
                    break;
                }
            }
            raw_blocks.push(RawBlock {
                under: current_heading.clone(),
                kind: "item",
                heading_level: None,
                lines: start..i,
                norm_text: item_text.to_string(),
            });
            continue;
        }
        if trimmed.starts_with('>') {
            let start = i;
            i += 1;
            while i < n && lines[i].trim_start().starts_with('>') {
                i += 1;
            }
            let body = lines[start..i]
                .iter()
                .map(|l| l.trim_start().trim_start_matches('>').trim())
                .collect::<Vec<_>>()
                .join(" ");
            raw_blocks.push(RawBlock {
                under: current_heading.clone(),
                kind: "quote",
                heading_level: None,
                lines: start..i,
                norm_text: body,
            });
            continue;
        }
        // Paragraph block.
        let start = i;
        i += 1;
        while i < n {
            let nl = lines[i];
            let nt = nl.trim();
            if nt.is_empty()
                || strip_heading_prefix(nl).is_some()
                || strip_list_prefix(nl).is_some()
                || nt.starts_with("```")
                || nt.starts_with("~~~")
                || nt.starts_with('>')
            {
                break;
            }
            i += 1;
        }
        let body = lines[start..i].iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
        raw_blocks.push(RawBlock {
            under: current_heading.clone(),
            kind: "para",
            heading_level: None,
            lines: start..i,
            norm_text: body,
        });
    }

    // Compute section end lines for headings and nth counts for duplicate fingerprints.
    let mut counts: HashMap<(String, &'static str, String), usize> = HashMap::new();
    let mut out = Vec::with_capacity(raw_blocks.len());
    for (idx, rb) in raw_blocks.iter().enumerate() {
        let section_end = if let Some(lvl) = rb.heading_level {
            let mut end = n;
            for next in &raw_blocks[idx + 1..] {
                if let Some(nlvl) = next.heading_level
                    && nlvl <= lvl
                {
                    end = next.lines.start;
                    break;
                }
            }
            while end > rb.lines.end && lines[end - 1].trim().is_empty() {
                end -= 1;
            }
            end
        } else {
            rb.lines.end
        };
        let hash = block_hash(&rb.norm_text);
        let key = (rb.under.clone(), rb.kind, hash.clone());
        let nth = *counts.get(&key).unwrap_or(&0);
        counts.insert(key, nth + 1);
        let section_lines = rb.lines.start..section_end;
        let raw = lines[section_lines.clone()].join("\n");
        let excerpt = make_excerpt(&rb.norm_text, 44);
        out.push(IndexedBlock {
            block_ref: BlockRef {
                under: rb.under.clone(),
                kind: rb.kind.to_string(),
                hash,
                nth,
            },
            lines: rb.lines.clone(),
            section_lines,
            excerpt,
            raw,
        });
    }
    out
}

/// Resolves a `BlockRef` against `markdown` without adding IDs or comments to the note.
/// Never guesses silently: when `bref.under` is non-empty, only an exact `(under, kind, hash, nth)`
/// match resolves automatically — if the heading was renamed/removed or the line was rewritten,
/// returns `Changed` so the user explicitly chooses (`M9`). When `bref.under` is empty (top-level
/// block or locked-note scrubbed heading), a unique `(kind, hash)` match resolves cleanly.
pub fn resolve_block_ref(markdown: &str, bref: &BlockRef) -> ResolvedBlock {
    let blocks = index_note_blocks(markdown);
    if let Some(exact) = blocks.iter().find(|b| b.block_ref == *bref) {
        return ResolvedBlock::Exact(exact.clone());
    }
    if bref.under.is_empty() {
        let hash_matches: Vec<&IndexedBlock> = blocks
            .iter()
            .filter(|b| b.block_ref.kind == bref.kind && b.block_ref.hash == bref.hash)
            .collect();
        if hash_matches.len() == 1 {
            return ResolvedBlock::Exact(hash_matches[0].clone());
        }
    }
    // Otherwise: rewritten or heading changed — rank exact hash/same-heading/same-kind first for
    // explicit user re-pick.
    let mut candidates = blocks;
    candidates.sort_by_key(|b| {
        let same_hash = b.block_ref.kind == bref.kind && b.block_ref.hash == bref.hash;
        let same_under = !bref.under.is_empty() && b.block_ref.under == bref.under;
        let same_kind = b.block_ref.kind == bref.kind;
        (!same_hash, !same_under, !same_kind, b.lines.start)
    });
    ResolvedBlock::Changed { candidates }
}

/// Replaces 0-based `range` of lines in `markdown` with `replacement`, preserving trailing newline.
pub fn replace_note_lines(markdown: &str, range: Range<usize>, replacement: &str) -> String {
    let trailing_nl = markdown.ends_with('\n');
    let mut lines: Vec<String> = markdown.lines().map(str::to_string).collect();
    let start = range.start.min(lines.len());
    let end = range.end.min(lines.len()).max(start);
    let rep_lines: Vec<String> = if replacement.is_empty() {
        Vec::new()
    } else {
        replacement.lines().map(str::to_string).collect()
    };
    lines.splice(start..end, rep_lines);
    let mut out = lines.join("\n");
    if trailing_nl && !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Removes `range` of lines from `src_markdown` and appends them cleanly to `dst_markdown`.
/// Returns `(new_src, new_dst, moved_raw)`.
pub fn move_note_lines(src_markdown: &str, range: Range<usize>, dst_markdown: &str) -> (String, String, String) {
    let src_lines: Vec<&str> = src_markdown.lines().collect();
    let start = range.start.min(src_lines.len());
    let end = range.end.min(src_lines.len()).max(start);
    let moved_raw = src_lines[start..end].join("\n");
    let new_src = replace_note_lines(src_markdown, start..end, "");
    let mut new_dst = dst_markdown.trim_end_matches('\n').to_string();
    if !new_dst.is_empty() && !moved_raw.is_empty() {
        new_dst.push_str("\n\n");
    }
    new_dst.push_str(&moved_raw);
    if !new_dst.is_empty() {
        new_dst.push('\n');
    }
    (new_src, new_dst, moved_raw)
}

/// Counts PDF pages by scanning `/Type /Page` markers directly from PDF bytes without external deps.
pub fn scan_pdf_page_count(bytes: &[u8]) -> Option<usize> {
    if !bytes.starts_with(b"%PDF-") {
        return None;
    }
    let mut count = 0usize;
    let needle = b"/Type";
    let mut i = 0;
    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let mut j = i + needle.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if bytes[j..].starts_with(b"/Page")
                && !bytes.get(j + 5).is_some_and(|b| b.is_ascii_alphanumeric())
            {
                count += 1;
                i = j + 5;
                continue;
            }
        }
        i += 1;
    }
    (count > 0).then_some(count)
}
