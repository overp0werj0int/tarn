//! Command-line arguments, thin vault CLI, `tarn mcp`, and strictly validated `tarn://` deep links.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::{Value, json};

/// What the command line asks to open instead of the last folder.
#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    /// A folder, with the path inside it of a note to open and an optional heading/section anchor.
    Folder(PathBuf, Option<String>, Option<String>),
    /// A note in no known folder, opened in Note mode (`vault::Scope::Note`).
    Note(PathBuf),
}

const SCHEME: &str = "tarn://";

/// A strictly validated, navigation-only `tarn://open?doc=...&heading=...` URI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLink {
    pub doc: String,
    pub heading: Option<String>,
    pub vault: Option<String>,
}

static PENDING_START: OnceLock<Start> = OnceLock::new();

fn decode_query_value(raw: &str) -> Result<String, String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return Err("Incomplete percent-escape in tarn:// URI".into());
                }
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                let (Some(hi), Some(lo)) = (hi, lo) else {
                    return Err("Invalid percent-escape in tarn:// URI".into());
                };
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    let decoded = String::from_utf8(out).map_err(|_| "Invalid UTF-8 in tarn:// URI".to_string())?;
    if decoded.chars().any(char::is_control) {
        return Err("Control characters are not allowed in tarn:// URI".into());
    }
    Ok(decoded)
}

fn validate_doc_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Missing 'doc' parameter in tarn:// URI".into());
    }
    if trimmed.contains('\\') {
        return Err(format!("Backslashes are not allowed in doc path: {trimmed}"));
    }
    if trimmed.starts_with('/') {
        return Err(format!("Absolute paths are not allowed in tarn:// URI: {trimmed}"));
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("Drive-qualified paths are not allowed in tarn:// URI: {trimmed}"));
    }
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.starts_with('.') || seg == "node_modules" {
            return Err(format!("Unsafe doc path in tarn:// URI: {trimmed}"));
        }
    }
    Ok(if trimmed.to_lowercase().ends_with(".md") { trimmed.to_string() } else { format!("{trimmed}.md") })
}

/// Strictly parses a navigation-only `tarn://open?doc=...&heading=...` URI.
///
/// Rejects unknown hosts/actions, unknown or mutating query parameters, duplicate keys,
/// fragments, control characters, path traversal (`..`), absolute paths, backslashes,
/// hidden folders (`.git`, `.trash`), and `node_modules`.
pub fn parse_deep_link(raw: &str) -> Result<DeepLink, String> {
    let s = raw.trim();
    if s.chars().any(char::is_control) {
        return Err("Control characters are not allowed in tarn:// URI".into());
    }
    if !is_deep_link(s) {
        return Err("URI must start with tarn://".into());
    }
    let rest = &s[SCHEME.len()..];
    if rest.contains('#') {
        return Err("Fragments (#) are not allowed in tarn:// URI; use &heading=...".into());
    }
    let Some((action, query)) = rest.split_once('?') else {
        return Err("tarn:// URI must have the form tarn://open?doc=...".into());
    };
    // GIO, which opens links from a launcher entry, rewrites `open?` as `open/?`.
    if action.strip_suffix('/').unwrap_or(action) != "open" {
        return Err(format!("Unsupported tarn:// action '{action}'; only 'open' is allowed"));
    }
    if query.is_empty() {
        return Err("tarn://open requires a 'doc' parameter".into());
    }

    let mut doc: Option<String> = None;
    let mut heading: Option<String> = None;
    let mut vault: Option<String> = None;

    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            return Err(format!("Malformed query parameter in tarn:// URI: '{pair}'"));
        };
        let val = decode_query_value(v)?;
        match k {
            "doc" => {
                if doc.is_some() {
                    return Err("Duplicate 'doc' parameter in tarn:// URI".into());
                }
                doc = Some(validate_doc_path(&val)?);
            }
            "heading" => {
                if heading.is_some() {
                    return Err("Duplicate 'heading' parameter in tarn:// URI".into());
                }
                let h = val.trim().to_string();
                if h.len() > 512 {
                    return Err("Heading parameter is too long in tarn:// URI".into());
                }
                heading = (!h.is_empty()).then_some(h);
            }
            "vault" => {
                if vault.is_some() {
                    return Err("Duplicate 'vault' parameter in tarn:// URI".into());
                }
                let v = val.trim().to_string();
                if v.contains('\\') || v.split('/').any(|c| c == ".." || c.starts_with('.')) {
                    return Err(format!("Unsafe 'vault' parameter in tarn:// URI: {v}"));
                }
                vault = (!v.is_empty()).then_some(v);
            }
            other => {
                return Err(format!("Unsupported parameter '{other}' in navigation-only tarn:// URI"));
            }
        }
    }

    let Some(doc) = doc else {
        return Err("Missing required 'doc' parameter in tarn:// URI".into());
    };
    Ok(DeepLink { doc, heading, vault })
}

fn resolve_deep_link(link: &DeepLink, explicit_folder: Option<&Path>, known: &[PathBuf], last: Option<&Path>) -> Result<Start, String> {
    let vault_root = if let Some(dir) = explicit_folder {
        if !dir.is_dir() {
            return Err(format!("{} is not a folder", dir.display()));
        }
        if let Some(want) = &link.vault {
            let name_match = dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(want));
            let path_match = dir.to_string_lossy() == *want;
            if !name_match && !path_match {
                return Err(format!("Vault '{want}' does not match --folder {}", dir.display()));
            }
        }
        dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
    } else if let Some(want) = &link.vault {
        let mut candidates: Vec<PathBuf> = known.to_vec();
        if let Some(l) = last
            && !candidates.iter().any(|p| p == l)
        {
            candidates.push(l.to_path_buf());
        }
        let found = candidates.into_iter().find(|p| {
            p.is_dir()
                && (p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(want))
                    || p.to_string_lossy() == *want)
        });
        let Some(dir) = found else {
            return Err(format!("No known notes folder named '{want}'"));
        };
        dir.canonicalize().unwrap_or(dir)
    } else {
        let candidate = last
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| known.iter().find(|p| p.is_dir()).cloned());
        let Some(dir) = candidate else {
            return Err("No known notes folder found for tarn:// link; open a folder in Tarn or pass --folder".into());
        };
        dir.canonicalize().unwrap_or(dir)
    };

    Ok(Start::Folder(vault_root, Some(link.doc.clone()), link.heading.clone()))
}

fn is_deep_link(s: &str) -> bool {
    let t = s.trim();
    t.get(..SCHEME.len()).is_some_and(|p| p.eq_ignore_ascii_case(SCHEME))
}

/// Whether `--components` was passed to open the live native Rune component gallery (`P-ENG-08`).
pub fn wants_components() -> bool {
    rune::extra_args().iter().any(|a| a == "--components")
}

/// The folder or note named on the command line; `known` are the folders in the list.
pub fn start_target(known: &[PathBuf], last: Option<&Path>) -> Option<Start> {
    if let Some(pending) = PENDING_START.get() {
        return Some(pending.clone());
    }
    if rune::is_headless() {
        let env_folder = std::env::var_os("TARN_FOLDER").map(PathBuf::from);
        if let Some(uri) = rune::extra_args().iter().find(|a| is_deep_link(a)) {
            if let Ok(link) = parse_deep_link(uri)
                && let Ok(st) = resolve_deep_link(&link, env_folder.as_deref(), known, last)
            {
                return Some(st);
            }
            return None;
        }
        // `TARN_NOTE` names a note in that folder to open, for snapshots of one note.
        return env_folder.map(|p| Start::Folder(p, std::env::var("TARN_NOTE").ok(), std::env::var("TARN_HEADING").ok()));
    }
    if let Some(uri) = rune::extra_args().iter().find(|a| is_deep_link(a)) {
        let link = parse_deep_link(uri).ok()?;
        return resolve_deep_link(&link, None, known, last).ok();
    }
    let arg = rune::extra_args().iter().map(PathBuf::from).find(|p| p.exists())?.canonicalize().ok()?;
    target(arg, known)
}

/// A folder opens as itself. A note opens in the known folder that holds it, at any depth, or
/// else on its own. Any other file opens nothing.
fn target(arg: PathBuf, known: &[PathBuf]) -> Option<Start> {
    if arg.is_dir() {
        return Some(Start::Folder(arg, None, None));
    }
    if !arg.extension().is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")) {
        return None;
    }
    let home = known.iter().filter_map(|k| Some((k, arg.strip_prefix(k.canonicalize().ok()?).ok()?))).max_by_key(|(k, _)| k.components().count());
    Some(match home {
        Some((root, rel)) => {
            let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            Start::Folder(root.clone(), Some(rel), None)
        }
        None => Start::Note(arg),
    })
}

fn resolve_vault_folder(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(p) = explicit {
        if !p.is_dir() {
            return Err(format!("{} is not a folder", p.display()));
        }
        return Ok(p);
    }
    if let Some(p) = std::env::var_os("TARN_FOLDER").map(PathBuf::from)
        && p.is_dir()
    {
        return Ok(p);
    }
    let st = crate::store::load();
    if let Some(last) = st.last
        && last.is_dir()
    {
        return Ok(last);
    }
    if let Some(v) = st.vaults.into_iter().find(|v| v.path.is_dir()) {
        return Ok(v.path);
    }
    Err("No notes folder specified. Pass --folder <path> or open a folder in Tarn first.".into())
}

fn take_opt_val(args: &[String], i: &mut usize) -> Result<String, String> {
    let flag = args[*i].as_str();
    if let Some(v) = args.get(*i + 1) {
        *i += 1;
        Ok(v.clone())
    } else {
        Err(format!("Missing value for {flag}"))
    }
}

fn emit_tool_result(res: &Value, as_json: bool, plain_override: Option<String>) -> i32 {
    let is_err = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
    if is_err {
        if as_json {
            let payload = res.get("structuredContent").cloned().unwrap_or_else(|| {
                json!({ "error": res.pointer("/content/0/text").and_then(Value::as_str).unwrap_or("Tool failed") })
            });
            eprintln!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
        } else {
            let msg = res.pointer("/content/0/text").and_then(Value::as_str).unwrap_or("Tool failed");
            eprintln!("{msg}");
        }
        return 1;
    }
    if as_json {
        let payload = res.get("structuredContent").cloned().unwrap_or_else(|| {
            json!({ "text": res.pointer("/content/0/text").and_then(Value::as_str).unwrap_or("") })
        });
        println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
    } else if let Some(out) = plain_override {
        if !out.is_empty() {
            println!("{out}");
        }
    } else {
        let out = res.pointer("/content/0/text").and_then(Value::as_str).unwrap_or("");
        print!("{out}");
        if !out.is_empty() && !out.ends_with('\n') {
            println!();
        }
    }
    0
}

fn run_ls(args: &[String]) -> i32 {
    let mut folder: Option<PathBuf> = None;
    let mut as_json = false;
    let mut sub = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--folder" | "-f" => match take_opt_val(args, &mut i) {
                Ok(v) => folder = Some(PathBuf::from(v)),
                Err(e) => {
                    eprintln!("tarn ls: {e}");
                    return 2;
                }
            },
            "--json" => as_json = true,
            "-h" | "--help" => {
                println!("Usage: tarn ls [subfolder] [--folder <vault>] [--json]");
                return 0;
            }
            s if s.starts_with('-') => {
                eprintln!("tarn ls: unknown option {s}");
                return 2;
            }
            s => {
                if !sub.is_empty() {
                    eprintln!("tarn ls: unexpected argument {s}");
                    return 2;
                }
                sub = s.to_string();
            }
        }
        i += 1;
    }
    let root = match resolve_vault_folder(folder) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("tarn ls: {e}");
            return 2;
        }
    };
    let ctx = crate::mcp::cli_ctx(root);
    let res = crate::mcp::exec_tool(&ctx, "list_notes", &json!({ "folder": sub }));
    let plain = res
        .pointer("/structuredContent/notes")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"));
    emit_tool_result(&res, as_json, plain)
}

fn run_outline(args: &[String]) -> i32 {
    let mut folder: Option<PathBuf> = None;
    let mut as_json = false;
    let mut path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--folder" | "-f" => match take_opt_val(args, &mut i) {
                Ok(v) => folder = Some(PathBuf::from(v)),
                Err(e) => {
                    eprintln!("tarn outline: {e}");
                    return 2;
                }
            },
            "--json" => as_json = true,
            "-h" | "--help" => {
                println!("Usage: tarn outline <note> [--folder <vault>] [--json]");
                return 0;
            }
            s if s.starts_with('-') => {
                eprintln!("tarn outline: unknown option {s}");
                return 2;
            }
            s => {
                if path.is_some() {
                    eprintln!("tarn outline: unexpected argument {s}");
                    return 2;
                }
                path = Some(s.to_string());
            }
        }
        i += 1;
    }
    let Some(path) = path else {
        eprintln!("Usage: tarn outline <note> [--folder <vault>] [--json]");
        return 2;
    };
    let root = match resolve_vault_folder(folder) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("tarn outline: {e}");
            return 2;
        }
    };
    let ctx = crate::mcp::cli_ctx(root);
    let res = crate::mcp::exec_tool(&ctx, "outline_note", &json!({ "path": path }));
    emit_tool_result(&res, as_json, None)
}

fn run_read(args: &[String]) -> i32 {
    let mut folder: Option<PathBuf> = None;
    let mut as_json = false;
    let mut section: Option<String> = None;
    let mut path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--folder" | "-f" => match take_opt_val(args, &mut i) {
                Ok(v) => folder = Some(PathBuf::from(v)),
                Err(e) => {
                    eprintln!("tarn read: {e}");
                    return 2;
                }
            },
            "--section" | "--ref" | "-s" => match take_opt_val(args, &mut i) {
                Ok(v) => section = Some(v),
                Err(e) => {
                    eprintln!("tarn read: {e}");
                    return 2;
                }
            },
            "--json" => as_json = true,
            "-h" | "--help" => {
                println!("Usage: tarn read <note> [--section <ref>] [--folder <vault>] [--json]");
                return 0;
            }
            s if s.starts_with('-') => {
                eprintln!("tarn read: unknown option {s}");
                return 2;
            }
            s => {
                if path.is_some() {
                    eprintln!("tarn read: unexpected argument {s}");
                    return 2;
                }
                path = Some(s.to_string());
            }
        }
        i += 1;
    }
    let Some(path) = path else {
        eprintln!("Usage: tarn read <note> [--section <ref>] [--folder <vault>] [--json]");
        return 2;
    };
    let root = match resolve_vault_folder(folder) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("tarn read: {e}");
            return 2;
        }
    };
    let ctx = crate::mcp::cli_ctx(root);
    let mut payload = json!({ "path": path });
    if let Some(sec) = section {
        payload["section"] = json!(sec);
    }
    let res = crate::mcp::exec_tool(&ctx, "read_note", &payload);
    emit_tool_result(&res, as_json, None)
}

fn run_search(args: &[String]) -> i32 {
    let mut folder: Option<PathBuf> = None;
    let mut as_json = false;
    let mut terms: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--folder" | "-f" => match take_opt_val(args, &mut i) {
                Ok(v) => folder = Some(PathBuf::from(v)),
                Err(e) => {
                    eprintln!("tarn search: {e}");
                    return 2;
                }
            },
            "--json" => as_json = true,
            "-h" | "--help" => {
                println!("Usage: tarn search <query> [--folder <vault>] [--json]");
                return 0;
            }
            s if s.starts_with('-') => {
                eprintln!("tarn search: unknown option {s}");
                return 2;
            }
            s => terms.push(s.to_string()),
        }
        i += 1;
    }
    let query = terms.join(" ");
    if query.trim().is_empty() {
        eprintln!("Usage: tarn search <query> [--folder <vault>] [--json]");
        return 2;
    }
    let root = match resolve_vault_folder(folder) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("tarn search: {e}");
            return 2;
        }
    };
    let ctx = crate::mcp::cli_ctx(root);
    let res = crate::mcp::exec_tool(&ctx, "search_notes", &json!({ "query": query }));
    emit_tool_result(&res, as_json, None)
}

fn run_edit(args: &[String]) -> i32 {
    let mut folder: Option<PathBuf> = None;
    let mut as_json = false;
    let mut dry_run = false;
    let mut section: Option<String> = None;
    let mut expect_rev: Option<String> = None;
    let mut mode = String::from("replace");
    let mut content: Option<String> = None;
    let mut from_file: Option<PathBuf> = None;
    let mut use_stdin = false;
    let mut path: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--folder" | "-f" => match take_opt_val(args, &mut i) {
                Ok(v) => folder = Some(PathBuf::from(v)),
                Err(e) => {
                    eprintln!("tarn edit: {e}");
                    return 2;
                }
            },
            "--section" | "--ref" | "-s" => match take_opt_val(args, &mut i) {
                Ok(v) => section = Some(v),
                Err(e) => {
                    eprintln!("tarn edit: {e}");
                    return 2;
                }
            },
            "--expect-rev" => match take_opt_val(args, &mut i) {
                Ok(v) => expect_rev = Some(v),
                Err(e) => {
                    eprintln!("tarn edit: {e}");
                    return 2;
                }
            },
            "--mode" => match take_opt_val(args, &mut i) {
                Ok(v) if v == "replace" || v == "append" => mode = v,
                Ok(v) => {
                    eprintln!("tarn edit: --mode must be 'replace' or 'append', got '{v}'");
                    return 2;
                }
                Err(e) => {
                    eprintln!("tarn edit: {e}");
                    return 2;
                }
            },
            "--append" => mode = "append".into(),
            "--content" | "-c" => match take_opt_val(args, &mut i) {
                Ok(v) => content = Some(v),
                Err(e) => {
                    eprintln!("tarn edit: {e}");
                    return 2;
                }
            },
            "--file" => match take_opt_val(args, &mut i) {
                Ok(v) => from_file = Some(PathBuf::from(v)),
                Err(e) => {
                    eprintln!("tarn edit: {e}");
                    return 2;
                }
            },
            "--stdin" => use_stdin = true,
            "--dry-run" => dry_run = true,
            "--json" => as_json = true,
            "-h" | "--help" => {
                println!("Usage: tarn edit <note> [--content <text> | --file <path> | --stdin] [--section <ref>] [--mode replace|append] [--expect-rev <rev>] [--dry-run] [--folder <vault>] [--json]");
                return 0;
            }
            s if s.starts_with('-') => {
                eprintln!("tarn edit: unknown option {s}");
                return 2;
            }
            s => {
                if path.is_some() {
                    eprintln!("tarn edit: unexpected argument {s}");
                    return 2;
                }
                path = Some(s.to_string());
            }
        }
        i += 1;
    }

    let Some(path) = path else {
        eprintln!("Usage: tarn edit <note> [--content <text> | --file <path> | --stdin] [--section <ref>] [--expect-rev <rev>] [--dry-run] [--folder <vault>] [--json]");
        return 2;
    };
    let body = if let Some(c) = content {
        c
    } else if let Some(f) = from_file {
        match std::fs::read_to_string(&f) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("tarn edit: cannot read {}: {e}", f.display());
                return 1;
            }
        }
    } else if use_stdin || !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        let mut s = String::new();
        if let Err(e) = std::io::stdin().read_to_string(&mut s) {
            eprintln!("tarn edit: cannot read stdin: {e}");
            return 1;
        }
        s
    } else {
        eprintln!("tarn edit: pass --content <text>, --file <path>, or pipe content on stdin");
        return 2;
    };

    let root = match resolve_vault_folder(folder) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("tarn edit: {e}");
            return 2;
        }
    };
    let ctx = crate::mcp::cli_ctx(root);
    let mut payload = json!({
        "path": path,
        "content": body,
        "mode": mode,
        "dry_run": dry_run,
    });
    if let Some(sec) = section {
        payload["section"] = json!(sec);
    }
    if let Some(rev) = expect_rev {
        payload["expect_rev"] = json!(rev);
    }
    let res = crate::mcp::exec_tool(&ctx, "update_note", &payload);
    emit_tool_result(&res, as_json, None)
}

fn run_move(args: &[String]) -> i32 {
    let mut folder: Option<PathBuf> = None;
    let mut as_json = false;
    let mut dry_run = false;
    let mut expect_rev: Option<String> = None;
    let mut pos: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--folder" | "-f" => match take_opt_val(args, &mut i) {
                Ok(v) => folder = Some(PathBuf::from(v)),
                Err(e) => {
                    eprintln!("tarn move: {e}");
                    return 2;
                }
            },
            "--expect-rev" => match take_opt_val(args, &mut i) {
                Ok(v) => expect_rev = Some(v),
                Err(e) => {
                    eprintln!("tarn move: {e}");
                    return 2;
                }
            },
            "--dry-run" => dry_run = true,
            "--json" => as_json = true,
            "-h" | "--help" => {
                println!("Usage: tarn move <from> <to> [--expect-rev <rev>] [--dry-run] [--folder <vault>] [--json]");
                return 0;
            }
            s if s.starts_with('-') => {
                eprintln!("tarn move: unknown option {s}");
                return 2;
            }
            s => pos.push(s.to_string()),
        }
        i += 1;
    }
    if pos.len() != 2 {
        eprintln!("Usage: tarn move <from> <to> [--expect-rev <rev>] [--dry-run] [--folder <vault>] [--json]");
        return 2;
    }
    let root = match resolve_vault_folder(folder) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("tarn move: {e}");
            return 2;
        }
    };
    let ctx = crate::mcp::cli_ctx(root);
    let mut payload = json!({
        "path": pos[0],
        "to": pos[1],
        "dry_run": dry_run,
    });
    if let Some(rev) = expect_rev {
        payload["expect_rev"] = json!(rev);
    }
    let res = crate::mcp::exec_tool(&ctx, "move_note", &payload);
    emit_tool_result(&res, as_json, None)
}

enum OpenOutcome {
    Exit(i32),
    LaunchGui(Start),
}

fn run_open(args: &[String]) -> OpenOutcome {
    let mut folder: Option<PathBuf> = None;
    let mut heading: Option<String> = None;
    let mut dry_run = false;
    let mut as_json = false;
    let mut raw_target: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--folder" | "-f" => match take_opt_val(args, &mut i) {
                Ok(v) => folder = Some(PathBuf::from(v)),
                Err(e) => {
                    eprintln!("tarn open: {e}");
                    return OpenOutcome::Exit(2);
                }
            },
            "--heading" => match take_opt_val(args, &mut i) {
                Ok(v) => heading = (!v.trim().is_empty()).then_some(v.trim().to_string()),
                Err(e) => {
                    eprintln!("tarn open: {e}");
                    return OpenOutcome::Exit(2);
                }
            },
            "--dry-run" => dry_run = true,
            "--json" => as_json = true,
            "-h" | "--help" => {
                println!("Usage: tarn open <note | tarn://open?doc=...&heading=...> [--heading <heading>] [--folder <vault>] [--dry-run] [--json]");
                return OpenOutcome::Exit(0);
            }
            s if s.starts_with('-') => {
                eprintln!("tarn open: unknown option {s}");
                return OpenOutcome::Exit(2);
            }
            s => {
                if raw_target.is_some() {
                    eprintln!("tarn open: unexpected argument {s}");
                    return OpenOutcome::Exit(2);
                }
                raw_target = Some(s.to_string());
            }
        }
        i += 1;
    }

    let Some(raw_target) = raw_target else {
        eprintln!("Usage: tarn open <note | tarn://open?doc=...&heading=...> [--folder <vault>] [--dry-run] [--json]");
        return OpenOutcome::Exit(2);
    };

    let st = crate::store::load();
    let known: Vec<PathBuf> = st.vaults.iter().map(|v| v.path.clone()).collect();
    let resolved = if is_deep_link(&raw_target) {
        let link = match parse_deep_link(&raw_target) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("tarn open: {e}");
                return OpenOutcome::Exit(2);
            }
        };
        let env_folder = folder.or_else(|| std::env::var_os("TARN_FOLDER").map(PathBuf::from));
        match resolve_deep_link(&link, env_folder.as_deref(), &known, st.last.as_deref()) {
            Ok(mut s) => {
                if let Start::Folder(_, _, ref mut h) = s
                    && h.is_none()
                    && heading.is_some()
                {
                    *h = heading;
                }
                s
            }
            Err(e) => {
                eprintln!("tarn open: {e}");
                return OpenOutcome::Exit(1);
            }
        }
    } else {
        let as_path = PathBuf::from(&raw_target);
        if folder.is_none() && as_path.exists() {
            let canon = as_path.canonicalize().unwrap_or(as_path);
            match target(canon, &known) {
                Some(Start::Folder(dir, note, _)) => Start::Folder(dir, note, heading),
                Some(Start::Note(file)) => Start::Note(file),
                None => {
                    eprintln!("tarn open: {raw_target} is not a Markdown note or folder");
                    return OpenOutcome::Exit(2);
                }
            }
        } else {
            let doc = match validate_doc_path(&raw_target) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("tarn open: {e}");
                    return OpenOutcome::Exit(2);
                }
            };
            let root = match resolve_vault_folder(folder) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("tarn open: {e}");
                    return OpenOutcome::Exit(2);
                }
            };
            let canon = root.canonicalize().unwrap_or(root);
            Start::Folder(canon, Some(doc), heading)
        }
    };

    if dry_run {
        if as_json {
            let payload = match &resolved {
                Start::Folder(dir, note, heading) => json!({
                    "kind": "folder",
                    "folder": dir.to_string_lossy(),
                    "note": note,
                    "heading": heading,
                }),
                Start::Note(file) => json!({
                    "kind": "note",
                    "path": file.to_string_lossy(),
                }),
            };
            println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
        } else {
            match &resolved {
                Start::Folder(dir, note, heading) => {
                    let mut line = dir.display().to_string();
                    if let Some(n) = note {
                        line.push_str(&format!(" :: {n}"));
                    }
                    if let Some(h) = heading {
                        line.push_str(&format!(" #{h}"));
                    }
                    println!("{line}");
                }
                Start::Note(file) => println!("{}", file.display()),
            }
        }
        return OpenOutcome::Exit(0);
    }

    OpenOutcome::LaunchGui(resolved)
}

fn print_help() {
    println!(
        "Tarn, a plain editor for folders of Markdown files.\n\n\
Usage:\n  \
  tarn [folder | note.md | tarn://open?doc=...&heading=...]\n  \
  tarn ls [subfolder] [--folder <vault>] [--json]\n  \
  tarn outline <note> [--folder <vault>] [--json]\n  \
  tarn read <note> [--section <ref>] [--folder <vault>] [--json]\n  \
  tarn search <query> [--folder <vault>] [--json]\n  \
  tarn edit <note> [--content <text> | --file <path> | --stdin] [--section <ref>] [--mode replace|append] [--expect-rev <rev>] [--dry-run] [--folder <vault>] [--json]\n  \
  tarn move <from> <to> [--expect-rev <rev>] [--dry-run] [--folder <vault>] [--json]\n  \
  tarn canvas <ls|read|create|add|connect|export> [...] [--folder <vault>] [--json]\n  \
  tarn open <note | tarn://...> [--heading <heading>] [--folder <vault>] [--dry-run] [--json]\n  \
  tarn mcp --folder <path>    Serve a folder to AI apps over MCP (stdio)\n  \
  tarn --components           Open the live native Rune component gallery"
    );
}

/// Runs a CLI subcommand (`ls`, `outline`, `read`, `search`, `edit`, `move`, `open`, `mcp`).
/// Returns `true` when the command completed and no GUI window should open.
pub fn run_subcommand() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("mcp") => {
            let folder = args.iter().position(|a| a == "--folder").and_then(|i| args.get(i + 1)).map(PathBuf::from);
            let Some(folder) = folder else {
                eprintln!("Usage: tarn mcp --folder <path>");
                std::process::exit(2);
            };
            if !folder.is_dir() {
                eprintln!("tarn mcp: {} is not a folder", folder.display());
                std::process::exit(2);
            }
            if let Err(e) = crate::mcp::serve_stdio(folder) {
                eprintln!("tarn mcp: {e}");
                std::process::exit(1);
            }
            true
        }
        Some("ls") => {
            let code = run_ls(&args[1..]);
            if code != 0 {
                std::process::exit(code);
            }
            true
        }
        Some("outline") => {
            let code = run_outline(&args[1..]);
            if code != 0 {
                std::process::exit(code);
            }
            true
        }
        Some("read") => {
            let code = run_read(&args[1..]);
            if code != 0 {
                std::process::exit(code);
            }
            true
        }
        Some("search") => {
            let code = run_search(&args[1..]);
            if code != 0 {
                std::process::exit(code);
            }
            true
        }
        Some("edit") => {
            let code = run_edit(&args[1..]);
            if code != 0 {
                std::process::exit(code);
            }
            true
        }
        Some("move") => {
            let code = run_move(&args[1..]);
            if code != 0 {
                std::process::exit(code);
            }
            true
        }
        Some("canvas") => {
            let code = run_canvas(&args[1..]);
            if code != 0 {
                std::process::exit(code);
            }
            true
        }
        Some("open") => match run_open(&args[1..]) {
            OpenOutcome::Exit(code) => {
                if code != 0 {
                    std::process::exit(code);
                }
                true
            }
            OpenOutcome::LaunchGui(start) => {
                let _ = PENDING_START.set(start);
                false
            }
        },
        Some(first) if is_deep_link(first) => {
            let link = match parse_deep_link(first) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("tarn: {e}");
                    std::process::exit(2);
                }
            };
            let st = crate::store::load();
            let known: Vec<PathBuf> = st.vaults.iter().map(|v| v.path.clone()).collect();
            let env_folder = std::env::var_os("TARN_FOLDER").map(PathBuf::from);
            match resolve_deep_link(&link, env_folder.as_deref(), &known, st.last.as_deref()) {
                Ok(start) => {
                    let _ = PENDING_START.set(start);
                    false
                }
                Err(e) => {
                    eprintln!("tarn: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some("--help" | "-h" | "help") => {
            print_help();
            true
        }
        _ => false,
    }
}

fn run_canvas(args: &[String]) -> i32 {
    let sub = args.first().map(String::as_str);
    let rest = if args.is_empty() { &args[..] } else { &args[1..] };
    let mut folder: Option<PathBuf> = None;
    let mut as_json = false;
    let mut dry_run = false;
    let mut expect_rev: Option<String> = None;
    let mut file_arg: Option<String> = None;
    let mut text_arg: Option<String> = None;
    let mut view_arg: Option<String> = None;
    let mut layout_arg: Option<String> = None;
    let mut label_arg = String::new();
    let mut is_path = false;
    let mut dark = false;
    let mut x_arg: Option<f64> = None;
    let mut y_arg: Option<f64> = None;
    let mut pos: Vec<String> = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--folder" | "-f" => match take_opt_val(rest, &mut i) {
                Ok(v) => folder = Some(PathBuf::from(v)),
                Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
            },
            "--json" => as_json = true,
            "--dry-run" => dry_run = true,
            "--path" => is_path = true,
            "--dark" => dark = true,
            "--expect-rev" => match take_opt_val(rest, &mut i) {
                Ok(v) => expect_rev = Some(v),
                Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
            },
            "--file" => match take_opt_val(rest, &mut i) {
                Ok(v) => file_arg = Some(v),
                Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
            },
            "--text" => match take_opt_val(rest, &mut i) {
                Ok(v) => text_arg = Some(v),
                Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
            },
            "--view" => match take_opt_val(rest, &mut i) {
                Ok(v) => view_arg = Some(v),
                Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
            },
            "--layout" => match take_opt_val(rest, &mut i) {
                Ok(v) => layout_arg = Some(v),
                Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
            },
            "--label" => match take_opt_val(rest, &mut i) {
                Ok(v) => label_arg = v,
                Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
            },
            "--x" => match take_opt_val(rest, &mut i).and_then(|v| v.parse::<f64>().map_err(|_| "invalid --x".into())) {
                Ok(v) => x_arg = Some(v),
                Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
            },
            "--y" => match take_opt_val(rest, &mut i).and_then(|v| v.parse::<f64>().map_err(|_| "invalid --y".into())) {
                Ok(v) => y_arg = Some(v),
                Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
            },
            "-h" | "--help" => {
                println!("Usage: tarn canvas <ls|read|create|add|connect|export> [...] [--folder <vault>] [--json]");
                return 0;
            }
            s if s.starts_with('-') => {
                eprintln!("tarn canvas: unknown option {s}");
                return 2;
            }
            s => pos.push(s.to_string()),
        }
        i += 1;
    }
    let root = match resolve_vault_folder(folder) {
        Ok(r) => r,
        Err(e) => { eprintln!("tarn canvas: {e}"); return 2; }
    };
    let ctx = crate::mcp::cli_ctx(root.clone());
    match sub {
        Some("ls") | None => {
            let res = crate::mcp::exec_tool(&ctx, "list_canvases", &json!({}));
            emit_tool_result(&res, as_json, None)
        }
        Some("read") => {
            let Some(name) = pos.first() else {
                eprintln!("Usage: tarn canvas read <name> [--folder <vault>] [--json]");
                return 2;
            };
            let res = crate::mcp::exec_tool(&ctx, "read_canvas", &json!({ "path": name }));
            emit_tool_result(&res, as_json, None)
        }
        Some("create") => {
            let Some(name) = pos.first() else {
                eprintln!("Usage: tarn canvas create <name> [--folder <vault>] [--json] [--dry-run]");
                return 2;
            };
            let res = crate::mcp::exec_tool(&ctx, "create_canvas", &json!({ "name": name, "dry_run": dry_run }));
            emit_tool_result(&res, as_json, None)
        }
        Some("add") => {
            let Some(name) = pos.first() else {
                eprintln!("Usage: tarn canvas add <name> (--file <note.md> | --text <str>) [--x N --y N --view V --layout L]");
                return 2;
            };
            let mut node = serde_json::Map::new();
            if let Some(f) = file_arg {
                node.insert("type".into(), json!("file"));
                node.insert("file".into(), json!(f));
            } else if let Some(t) = text_arg {
                node.insert("type".into(), json!("text"));
                node.insert("text".into(), json!(t));
            } else {
                eprintln!("tarn canvas add: pass --file <note.md> or --text <str>");
                return 2;
            }
            if let Some(x) = x_arg { node.insert("x".into(), json!(x)); }
            if let Some(y) = y_arg { node.insert("y".into(), json!(y)); }
            if let Some(v) = view_arg { node.insert("view".into(), json!(v)); }
            if let Some(l) = layout_arg { node.insert("layout".into(), json!(l)); }
            let mut body = json!({ "path": name, "add_node": Value::Object(node), "dry_run": dry_run });
            if let Some(rev) = expect_rev {
                body["expect_rev"] = json!(rev);
            }
            let res = crate::mcp::exec_tool(&ctx, "update_canvas", &body);
            emit_tool_result(&res, as_json, None)
        }
        Some("connect") => {
            if pos.len() < 3 {
                eprintln!("Usage: tarn canvas connect <name> <from_id> <to_id> [--label L] [--path]");
                return 2;
            }
            let mut body = json!({
                "path": pos[0],
                "add_edge": { "from": pos[1], "to": pos[2], "label": label_arg, "path": is_path },
                "dry_run": dry_run,
            });
            if let Some(rev) = expect_rev {
                body["expect_rev"] = json!(rev);
            }
            let res = crate::mcp::exec_tool(&ctx, "update_canvas", &body);
            emit_tool_result(&res, as_json, None)
        }
        Some("export") => {
            if pos.len() < 2 {
                eprintln!("Usage: tarn canvas export <name> <out.png> [--dark] [--folder <vault>]");
                return 2;
            }
            let res = crate::mcp::exec_tool(&ctx, "read_canvas", &json!({ "path": pos[0] }));
            if res.get("isError").and_then(Value::as_bool).unwrap_or(false) {
                return emit_tool_result(&res, as_json, None);
            }
            let rel = res
                .pointer("/structuredContent/path")
                .and_then(Value::as_str)
                .unwrap_or(&pos[0])
                .to_string();
            let out_path = std::path::Path::new(&pos[1]);
            match crate::ui::canvas::render_canvas_to_png(&ctx.root, &rel, dark, out_path) {
                Ok((w, h)) => {
                    let bytes = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
                    if as_json {
                        println!("{}", json!({ "out": pos[1], "width": w, "height": h, "bytes": bytes }));
                    } else {
                        println!("Exported {} ({}x{}, {} bytes)", pos[1], w, h, bytes);
                    }
                    0
                }
                Err(e) => {
                    eprintln!("tarn canvas export: {e}");
                    1
                }
            }
        }
        Some(other) => {
            eprintln!("tarn canvas: unknown subcommand '{other}' (expected ls, read, create, add, connect, export)");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DeepLink, Start, parse_deep_link, resolve_deep_link, target};

    #[test]
    fn a_note_opens_in_its_known_folder_or_alone() {
        let dir = std::env::temp_dir().join(format!("tarn-cli-{}", std::process::id()));
        let (known, loose) = (dir.join("notes"), dir.join("loose"));
        std::fs::create_dir_all(known.join("Drafts")).unwrap();
        std::fs::create_dir_all(&loose).unwrap();
        for f in [known.join("Drafts/a.md"), loose.join("b.md"), loose.join("c.txt")] {
            std::fs::write(f, "x").unwrap();
        }
        let canon = |p: std::path::PathBuf| p.canonicalize().unwrap();
        let list = [known.clone()];
        assert_eq!(target(canon(known.join("Drafts/a.md")), &list), Some(Start::Folder(known.clone(), Some("Drafts/a.md".into()), None)), "a note in a known folder opens that folder, not its subfolder");
        assert_eq!(target(canon(loose.join("b.md")), &list), Some(Start::Note(canon(loose.join("b.md")))), "a note in no known folder opens alone");
        assert_eq!(target(canon(loose.join("c.txt")), &list), None, "another file opens nothing");
        assert_eq!(target(canon(loose.clone()), &list), Some(Start::Folder(canon(loose), None, None)), "a folder opens as itself");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deep_link_parser_accepts_navigation_only_and_rejects_unsafe_uris() {
        assert_eq!(
            parse_deep_link("tarn://open?doc=Drafts/My%20Plan.md&heading=Next+Steps").unwrap(),
            DeepLink { doc: "Drafts/My Plan.md".into(), heading: Some("Next Steps".into()), vault: None }
        );
        assert_eq!(
            parse_deep_link("tarn://open?doc=Drafts/Plan&vault=Notes").unwrap(),
            DeepLink { doc: "Drafts/Plan.md".into(), heading: None, vault: Some("Notes".into()) }
        );

        let rejected = [
            "http://open?doc=A.md",
            "tarn://delete?doc=A.md",
            "tarn://edit?doc=A.md",
            "tarn://exec?doc=A.md",
            "tarn://open",
            "tarn://open?",
            "tarn://open?heading=Goals",
            "tarn://open?doc=../etc/passwd",
            "tarn://open?doc=Drafts/%2e%2e/secret.md",
            "tarn://open?doc=/etc/passwd",
            "tarn://open?doc=C:/Windows/win.ini",
            "tarn://open?doc=Drafts\\Plan.md",
            "tarn://open?doc=.git/config",
            "tarn://open?doc=.trash/Note.md",
            "tarn://open?doc=node_modules/pkg.md",
            "tarn://open?doc=A.md&content=pwned",
            "tarn://open?doc=A.md&mode=replace",
            "tarn://open?doc=A.md&doc=B.md",
            "tarn://open?doc=A.md#frag",
            "tarn://open?doc=A%00.md",
        ];
        for uri in rejected {
            assert!(parse_deep_link(uri).is_err(), "expected rejection for {uri}");
        }
    }

    #[test]
    fn deep_link_resolves_against_known_vaults() {
        let dir = std::env::temp_dir().join(format!("tarn-cli-dl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let v1 = dir.join("Work");
        let v2 = dir.join("Personal");
        std::fs::create_dir_all(&v1).unwrap();
        std::fs::create_dir_all(&v2).unwrap();

        assert_eq!(parse_deep_link("tarn://open/?doc=A.md"), parse_deep_link("tarn://open?doc=A.md"));
        assert!(parse_deep_link("tarn://open//?doc=A.md").is_err());
        let link = parse_deep_link("tarn://open?doc=Plan.md&heading=Goals&vault=Personal").unwrap();
        let st = resolve_deep_link(&link, None, &[v1.clone(), v2.clone()], Some(&v1)).unwrap();
        assert_eq!(st, Start::Folder(v2.canonicalize().unwrap(), Some("Plan.md".into()), Some("Goals".into())));

        let unknown = parse_deep_link("tarn://open?doc=Plan.md&vault=/etc").unwrap();
        assert!(resolve_deep_link(&unknown, None, &[v1.clone()], Some(&v1)).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
