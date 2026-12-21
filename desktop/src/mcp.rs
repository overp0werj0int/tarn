//! A Model Context Protocol server for one notes folder.
//!
//! `tarn mcp --folder <path>` serves it over stdio, one JSON-RPC message per line. While the
//! app runs with the HTTP transport on, the same handler answers `POST /mcp` on 127.0.0.1.
//! Settings (tools, access, hidden folders) are read again for every call, so changes made in
//! the app apply at once.

use std::io::{BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::md;
use crate::store::{self, MCP_TOOLS, Mcp};

const PROTOCOL: &str = "2025-06-18";

pub struct Ctx {
    pub root: PathBuf,
    pub mcp: Mcp,
    pub update_links: bool,
}

fn tool_schema(id: &str) -> Value {
    let path = json!({ "type": "string", "description": "Note path relative to the folder, such as Drafts/Ideas.md" });
    let expect_rev = json!({
        "type": "string",
        "description": "Optional 12-hex content revision hash from read_note or outline_note; rejects the call with stale_rev if the note changed on disk"
    });
    let section = json!({
        "type": "string",
        "description": "Optional heading title, hierarchical section id (#3.1), or fingerprinted section ref (#3.1~k7f2)"
    });
    let section_ref = json!({
        "type": "string",
        "description": "Alias for section (e.g. #3.1~k7f2)"
    });
    let dry_run = json!({
        "type": "boolean",
        "description": "If true, compute and return a unified diff without modifying files on disk"
    });
    match id {
        "list_notes" => json!({ "type": "object", "properties": { "folder": { "type": "string", "description": "Only list notes in this folder" } } }),
        "outline_note" => json!({ "type": "object", "properties": { "path": path }, "required": ["path"] }),
        "read_note" => json!({ "type": "object", "properties": { "path": path, "section": section, "ref": section_ref }, "required": ["path"] }),
        "get_backlinks" => json!({ "type": "object", "properties": { "path": path }, "required": ["path"] }),
        "delete_note" => json!({ "type": "object", "properties": { "path": path, "expect_rev": expect_rev }, "required": ["path"] }),
        "search_notes" => json!({ "type": "object", "properties": { "query": { "type": "string", "description": "Text to find, or #tag" } }, "required": ["query"] }),
        "create_note" => json!({ "type": "object", "properties": { "path": path, "content": { "type": "string" } }, "required": ["path"] }),
        "update_note" => json!({ "type": "object", "properties": { "path": path, "content": { "type": "string" }, "mode": { "type": "string", "enum": ["replace", "append"] }, "section": section, "ref": section_ref, "expect_rev": expect_rev, "dry_run": dry_run }, "required": ["path", "content"] }),
        "rename_note" => json!({ "type": "object", "properties": { "path": path, "new_name": { "type": "string", "description": "The new file name, without a folder" }, "expect_rev": expect_rev, "dry_run": dry_run }, "required": ["path", "new_name"] }),
        "move_note" => json!({ "type": "object", "properties": { "path": path, "to": { "type": "string", "description": "Destination vault-relative note path (e.g. Archive/Plan.md) or destination folder ending with '/'" }, "expect_rev": expect_rev, "dry_run": dry_run }, "required": ["path", "to"] }),
        "list_canvases" => json!({ "type": "object", "properties": {} }),
        "read_canvas" => json!({ "type": "object", "properties": { "path": { "type": "string", "description": "Canvas name or vault-relative path (e.g. Board or Canvases/Board.canvas)" } }, "required": ["path"] }),
        "create_canvas" => json!({ "type": "object", "properties": { "name": { "type": "string", "description": "Canvas name (saved in Canvases/<name>.canvas)" }, "dry_run": dry_run }, "required": ["name"] }),
        "update_canvas" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Canvas name or Canvases/<name>.canvas" },
                "add_node": { "type": "object", "description": "Node to add ({type, file?, text?, x?, y?, width?, height?, view?, layout?, props?})" },
                "move_node": { "type": "object", "description": "Move/resize node ({id, x?, y?, width?, height?})" },
                "remove_node": { "type": "string", "description": "Node id to remove (also drops attached edges)" },
                "add_edge": { "type": "object", "description": "Edge to add ({from, to, label?, path?})" },
                "remove_edge": { "type": "string", "description": "Edge id to remove" },
                "expect_rev": expect_rev,
                "dry_run": dry_run
            },
            "required": ["path"]
        }),
        _ => json!({ "type": "object" }),
    }
}

fn visible(mcp: &Mcp, rel: &str) -> bool {
    let d = md::dir(rel);
    !mcp.hidden.iter().any(|h| if h.is_empty() { d.is_empty() } else { d == h || d.starts_with(&format!("{h}/")) })
}

/// A safe note path inside the folder: relative, no `..`, no dotfiles, no `node_modules`, ending in `.md`.
fn clean_path(p: &str) -> Result<String, String> {
    let p = p.trim().trim_start_matches("./").replace('\\', "/");
    if p.is_empty() || p.starts_with('/') || p.split('/').any(|c| c == ".." || c.is_empty() || c.starts_with('.') || c == "node_modules") {
        return Err(format!("Not a note path inside the folder: {p}"));
    }
    Ok(if p.to_lowercase().ends_with(".md") { p } else { format!("{p}.md") })
}

/// Resolves a canvas name or path safely inside `Canvases/*.canvas`.
fn clean_canvas_path(raw: &str) -> Result<String, String> {
    let p = raw.trim().trim_start_matches("./").replace('\\', "/");
    if p.is_empty() || p.starts_with('/') || p.split('/').any(|c| c == ".." || c.is_empty() || c.starts_with('.') || c == "node_modules") {
        return Err(format!("Not a safe canvas path: {p}"));
    }
    let with_dir = if p.starts_with(&format!("{}/", crate::canvas::CANVASES_DIR)) {
        p
    } else if !p.contains('/') {
        format!("{}/{p}", crate::canvas::CANVASES_DIR)
    } else {
        return Err(format!("Canvases must live in {}/: {p}", crate::canvas::CANVASES_DIR));
    };
    Ok(if crate::canvas::is_canvas(&with_dir) {
        with_dir
    } else {
        format!("{with_dir}.canvas")
    })
}

/// True if any path component from `root` through `rel` is a symlink (matches `vault::load`,
/// which skips symlinks via `DirEntry::file_type().is_file()`).
fn has_symlink_component(root: &Path, rel: &str) -> bool {
    let mut cur = root.to_path_buf();
    for part in rel.split('/') {
        cur.push(part);
        if std::fs::symlink_metadata(&cur).is_ok_and(|m| m.file_type().is_symlink()) {
            return true;
        }
    }
    false
}

fn text(t: impl Into<String>) -> Value {
    json!({ "content": [{ "type": "text", "text": t.into() }] })
}

fn text_structured(t: impl Into<String>, structured: Value) -> Value {
    json!({ "content": [{ "type": "text", "text": t.into() }], "structuredContent": structured })
}

fn fail(t: impl Into<String>) -> Value {
    json!({ "content": [{ "type": "text", "text": t.into() }], "isError": true })
}

fn stale_rev_error(path: &str, expected_rev: &str, current_rev: &str) -> Value {
    let payload = json!({
        "error": "stale_rev",
        "path": path,
        "expected_rev": expected_rev,
        "current_rev": current_rev,
        "message": format!("Note {path} changed on disk (expected rev {expected_rev}, current rev {current_rev}). Re-read the note and retry."),
    });
    json!({
        "content": [{ "type": "text", "text": payload.to_string() }],
        "structuredContent": payload,
        "isError": true,
    })
}

fn check_expect_rev(a: &Value, path: &str, content: &str) -> Result<String, Value> {
    let current_rev = crate::vault::content_rev(content);
    if let Some(v) = a.get("expect_rev")
        && !v.is_null()
    {
        let Some(expected) = v.as_str() else {
            return Err(fail("expect_rev must be a string"));
        };
        if expected != current_rev {
            return Err(stale_rev_error(path, expected, &current_rev));
        }
    }
    Ok(current_rev)
}

fn arg<'a>(a: &'a Value, k: &str) -> &'a str {
    a.get(k).and_then(Value::as_str).unwrap_or("")
}

fn section_arg<'a>(a: &'a Value) -> Option<&'a str> {
    a.get("section")
        .or_else(|| a.get("ref"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn bool_arg(a: &Value, k: &str) -> Result<bool, Value> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(fail(format!("{k} must be a boolean"))),
    }
}

fn stale_section_error(path: &str, selector: &str, expected: &str, current: &str, current_ref: &str, rev: &str) -> Value {
    let payload = json!({
        "error": "stale_section",
        "path": path,
        "section": selector,
        "expected_fingerprint": expected,
        "current_fingerprint": current,
        "current_ref": current_ref,
        "rev": rev,
        "message": format!("Section {selector} in {path} changed (expected ~{expected}, current {current_ref}). Re-read outline_note and retry."),
    });
    json!({
        "content": [{ "type": "text", "text": payload.to_string() }],
        "structuredContent": payload,
        "isError": true,
    })
}

fn resolve_section_or_err(path: &str, text: &str, rev: &str, sel: &str) -> Result<md::Section, Value> {
    md::resolve_section(text, sel).map_err(|e| match e {
        md::SectionError::NotFound(_) => fail(format!("No section matching '{sel}' in {path}")),
        md::SectionError::StaleFingerprint { section_ref, expected, current } => {
            stale_section_error(path, sel, &expected, &current, &section_ref, rev)
        }
    })
}

fn resolve_move_dest(root: &Path, from: &str, raw_to: &str) -> Result<String, String> {
    let trimmed = raw_to.trim().replace('\\', "/");
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return Err(format!("Not a note path inside the folder: {raw_to}"));
    }
    let trimmed = trimmed.strip_prefix("./").unwrap_or(&trimmed);
    let file_name = from.rsplit('/').next().unwrap_or(from);
    if let Some(dir_part) = trimmed.strip_suffix('/') {
        let dir_clean = dir_part.trim_end_matches('/');
        if dir_clean.is_empty() {
            return clean_path(file_name);
        }
        if dir_clean.split('/').any(|c| c == ".." || c.is_empty() || c.starts_with('.') || c == "node_modules") {
            return Err(format!("Not a folder path inside the folder: {raw_to}"));
        }
        return clean_path(&format!("{dir_clean}/{file_name}"));
    }
    if !trimmed.to_lowercase().ends_with(".md")
        && !trimmed.split('/').any(|c| c == ".." || c.is_empty() || c.starts_with('.') || c == "node_modules")
        && !has_symlink_component(root, trimmed)
        && std::fs::symlink_metadata(root.join(trimmed)).is_ok_and(|m| m.file_type().is_dir())
    {
        return clean_path(&format!("{trimmed}/{file_name}"));
    }
    clean_path(trimmed)
}

/// Builds a local CLI context for `root` (enforcing path/symlink/lock safety and link updates).
pub(crate) fn cli_ctx(root: PathBuf) -> Ctx {
    let p = store::load();
    let mut mcp = Mcp::default();
    mcp.access = "write".into();
    mcp.confirm = false;
    for (id, _, _) in MCP_TOOLS {
        mcp.tools.insert(id.to_string(), true);
    }
    Ctx { root, mcp, update_links: p.settings.update_links }
}

/// Executes a single tool call directly (shared by MCP JSON-RPC and the thin `tarn` CLI).
pub(crate) fn exec_tool(ctx: &Ctx, name: &str, a: &Value) -> Value {
    call(ctx, name, a)
}

fn read_single_note(ctx: &Ctx, raw_path: &str) -> Result<(String, String), Value> {
    let p = clean_path(raw_path).map_err(fail)?;
    if !visible(&ctx.mcp, &p) || has_symlink_component(&ctx.root, &p) {
        return Err(fail(format!("No note at {p}")));
    }
    let full = ctx.root.join(&p);
    let Ok(meta) = std::fs::symlink_metadata(&full) else {
        return Err(fail(format!("No note at {p}")));
    };
    if !meta.file_type().is_file() {
        return Err(fail(format!("No note at {p}")));
    }
    let text = std::fs::read_to_string(&full).map_err(|e| fail(format!("Cannot read {p}: {e}")))?;
    Ok((p, text.replace("\r\n", "\n")))
}

fn call(ctx: &Ctx, name: &str, a: &Value) -> Value {
    if !MCP_TOOLS.iter().any(|t| t.0 == name) || !ctx.mcp.allows(name) {
        return fail(format!("The tool {name} is turned off in Tarn's settings."));
    }
    // Single-note tools read or write only the target path without scanning the entire vault.
    match name {
        "outline_note" => {
            return match read_single_note(ctx, arg(a, "path")) {
                Ok((p, content)) => {
                    if crate::lock::is_locked(&content) {
                        return fail("Note is password-locked and cannot be read or modified via MCP");
                    }
                    let rev = crate::vault::content_rev(&content);
                    let secs = md::sections(&content);
                    let items: Vec<Value> = secs
                        .iter()
                        .map(|s| {
                            json!({
                                "ref": s.section_ref,
                                "id": s.id,
                                "fingerprint": s.fingerprint,
                                "level": s.level,
                                "title": s.title,
                                "line_start": s.line_start,
                                "line_end": s.line_end,
                            })
                        })
                        .collect();
                    let text_out = if secs.is_empty() {
                        format!("No headings in {p} (rev {rev})")
                    } else {
                        secs.iter()
                            .map(|s| {
                                let hashes = "#".repeat(s.level);
                                format!("{}  {} {} (L{}-L{})", s.section_ref, hashes, s.title, s.line_start, s.line_end)
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    text_structured(text_out, json!({ "path": p, "rev": rev, "sections": items }))
                }
                Err(e) => e,
            };
        }
        "read_note" => {
            return match read_single_note(ctx, arg(a, "path")) {
                Ok((p, content)) => {
                    if crate::lock::is_locked(&content) {
                        return fail("Note is password-locked and cannot be read or modified via MCP");
                    }
                    let rev = crate::vault::content_rev(&content);
                    if let Some(sel) = section_arg(a) {
                        let sec = match resolve_section_or_err(&p, &content, &rev, sel) {
                            Ok(s) => s,
                            Err(e) => return e,
                        };
                        let sec_text = content[sec.content_bytes.clone()].to_string();
                        return text_structured(
                            sec_text.clone(),
                            json!({
                                "path": p,
                                "content": sec_text,
                                "rev": rev,
                                "section_ref": sec.section_ref,
                                "id": sec.id,
                                "title": sec.title,
                                "level": sec.level,
                                "line_start": sec.line_start,
                                "line_end": sec.line_end,
                            }),
                        );
                    }
                    text_structured(content.clone(), json!({ "path": p, "content": content, "rev": rev }))
                }
                Err(e) => e,
            };
        }
        "create_note" => {
            let p = match clean_path(arg(a, "path")) {
                Ok(p) => p,
                Err(e) => return fail(e),
            };
            if !visible(&ctx.mcp, &p) {
                return fail(format!("Cannot create a note in a hidden folder: {p}"));
            }
            if has_symlink_component(&ctx.root, &p) {
                return fail(format!("Not a note path inside the folder: {p}"));
            }
            if std::fs::symlink_metadata(ctx.root.join(&p)).is_ok() {
                return fail(format!("A note already exists at {p}"));
            }
            let content = arg(a, "content").replace("\r\n", "\n");
            let rev = crate::vault::content_rev(&content);
            return crate::vault::write_note(&ctx.root, &p, &content).map_or_else(
                |e| fail(e.to_string()),
                |_| text_structured(format!("Created {p} (rev {rev})"), json!({ "path": p, "rev": rev })),
            );
        }
        "update_note" => {
            let dry_run = match bool_arg(a, "dry_run") {
                Ok(b) => b,
                Err(e) => return e,
            };
            return match read_single_note(ctx, arg(a, "path")) {
                Ok((p, old)) => {
                    if crate::lock::is_locked(&old) {
                        return fail("Note is password-locked and cannot be read or modified via MCP");
                    }
                    let old_rev = match check_expect_rev(a, &p, &old) {
                        Ok(r) => r,
                        Err(err) => return err,
                    };
                    let content = arg(a, "content").replace("\r\n", "\n");
                    let append = arg(a, "mode") == "append";
                    let (new, sec_id) = if let Some(sel) = section_arg(a) {
                        let sec = match resolve_section_or_err(&p, &old, &old_rev, sel) {
                            Ok(s) => s,
                            Err(e) => return e,
                        };
                        let spliced = md::splice_section(&old, &sec, &content, append);
                        (spliced, Some(sec.id))
                    } else if append {
                        let joined = if old.is_empty() || old.ends_with('\n') { format!("{old}{content}") } else { format!("{old}\n{content}") };
                        (joined, None)
                    } else {
                        (content, None)
                    };
                    let new_rev = crate::vault::content_rev(&new);
                    let new_section_ref = sec_id
                        .as_deref()
                        .and_then(|id| md::resolve_section(&new, id).ok())
                        .map(|s| s.section_ref);
                    if dry_run {
                        let diff = md::unified_diff(&p, &old, &new);
                        let summary = if diff.is_empty() { format!("No changes for {p} (dry_run)") } else { diff.clone() };
                        let mut structured = json!({
                            "path": p,
                            "dry_run": true,
                            "changed": old != new,
                            "rev": old_rev,
                            "new_rev": new_rev,
                            "diff": diff,
                        });
                        if let Some(sr) = new_section_ref {
                            structured["section_ref"] = json!(sr);
                        }
                        return text_structured(summary, structured);
                    }
                    crate::vault::write_note(&ctx.root, &p, &new).map_or_else(
                        |e| fail(e.to_string()),
                        |_| {
                            let mut structured = json!({ "path": p, "rev": new_rev });
                            if let Some(sr) = new_section_ref {
                                structured["section_ref"] = json!(sr);
                            }
                            text_structured(format!("Updated {p} (rev {new_rev})"), structured)
                        },
                    )
                }
                Err(e) => e,
            };
        }
        "delete_note" => {
            return match read_single_note(ctx, arg(a, "path")) {
                Ok((p, content)) => {
                    if crate::lock::is_locked(&content) {
                        return fail("Note is password-locked and cannot be deleted via MCP");
                    }
                    let rev = match check_expect_rev(a, &p, &content) {
                        Ok(r) => r,
                        Err(err) => return err,
                    };
                    crate::vault::trash_file(&ctx.root, &p).map_or_else(
                        |e| fail(e.to_string()),
                        |_| text_structured(format!("Moved {p} to the folder's .trash"), json!({ "path": p, "deleted": true, "rev": rev })),
                    )
                }
                Err(e) => e,
            };
        }
        _ => {}
    }
    let vault = match crate::vault::load(&ctx.root) {
        Ok(v) => v,
        Err(e) => return fail(format!("Cannot read the folder: {e}")),
    };
    let files: std::collections::BTreeMap<String, String> = vault.files().iter().filter(|(p, _)| visible(&ctx.mcp, p)).map(|(p, t)| (p.clone(), t.clone())).collect();
    let get = |p: &str| -> Result<String, Value> {
        let p = clean_path(p).map_err(fail)?;
        if files.contains_key(&p) { Ok(p) } else { Err(fail(format!("No note at {p}"))) }
    };
    match name {
        "list_notes" => {
            let f = arg(a, "folder").trim_matches('/');
            let list: Vec<&String> = files.keys().filter(|p| f.is_empty() || md::dir(p) == f || md::dir(p).starts_with(&format!("{f}/"))).collect();
            let folders: Vec<&String> = vault
                .folders
                .iter()
                .filter(|d| visible(&ctx.mcp, &format!("{d}/x.md")))
                .filter(|d| f.is_empty() || d.as_str() == f || d.starts_with(&format!("{f}/")))
                .collect();
            let payload = json!({ "notes": list, "folders": folders });
            text_structured(serde_json::to_string_pretty(&payload).unwrap_or_default(), payload)
        }
        "search_notes" => {
            let q = arg(a, "query").trim();
            if q.is_empty() {
                return fail("The query is empty.");
            }
            let mut out = String::new();
            let mut matches = Vec::new();
            for r in md::search(&files, q).iter().take(50) {
                out.push_str(&format!("{}\n", r.path));
                let lines: Vec<&str> = files[&r.path].split('\n').collect();
                let mut hits_json = Vec::new();
                for h in r.hits.iter().take(5) {
                    let snippet = lines.get(h.line).unwrap_or(&"").trim();
                    out.push_str(&format!("  {}: {}\n", h.line + 1, snippet));
                    hits_json.push(json!({ "line": h.line + 1, "col": h.col, "text": snippet }));
                }
                matches.push(json!({ "path": r.path, "name_hit": r.name_hit, "hits": hits_json }));
            }
            text_structured(
                if out.is_empty() { "No matches.".into() } else { out },
                json!({ "query": q, "matches": matches }),
            )
        }
        "get_backlinks" => match get(arg(a, "path")) {
            Ok(p) => {
                let b: Vec<String> = md::backlinks(&files, &p).into_iter().map(|(p, n)| format!("{p} ({n})")).collect();
                text(if b.is_empty() { "No notes link here.".into() } else { b.join("\n") })
            }
            Err(e) => e,
        },
        "rename_note" => {
            let dry_run = match bool_arg(a, "dry_run") {
                Ok(b) => b,
                Err(e) => return e,
            };
            match get(arg(a, "path")) {
                Ok(p) => {
                    if has_symlink_component(&ctx.root, &p) {
                        return fail(format!("No note at {p}"));
                    }
                    if crate::lock::is_locked(&files[&p]) {
                        return fail("Note is password-locked and cannot be renamed via MCP");
                    }
                    if let Err(err) = check_expect_rev(a, &p, &files[&p]) {
                        return err;
                    }
                    let name = md::clean_name(md::strip_md(arg(a, "new_name")));
                    if name.is_empty() {
                        return fail("The new name is empty.");
                    }
                    let np = md::join(md::dir(&p), &format!("{name}.md"));
                    if !visible(&ctx.mcp, &np) || has_symlink_component(&ctx.root, &np) {
                        return fail(format!("Cannot rename a note into a hidden folder: {np}"));
                    }
                    if std::fs::symlink_metadata(ctx.root.join(&np)).is_ok() {
                        return fail(format!("A note already exists at {np}"));
                    }
                    let mut rewrites: Vec<(String, String, String)> = Vec::new();
                    let mut final_text = files[&p].clone();
                    if ctx.update_links {
                        for (q, t) in &files {
                            if crate::lock::is_locked(t) {
                                continue;
                            }
                            let nt = md::rewrite_links(t, md::base(&p), &name);
                            if nt != *t {
                                let target = if *q == p { np.clone() } else { q.clone() };
                                if *q == p {
                                    final_text = nt.clone();
                                }
                                rewrites.push((target, t.clone(), nt));
                            }
                        }
                    }
                    let rev = crate::vault::content_rev(&final_text);
                    if dry_run {
                        let diff = rewrites
                            .iter()
                            .map(|(target, old_t, new_t)| md::unified_diff(target, old_t, new_t))
                            .filter(|d| !d.is_empty())
                            .collect::<Vec<_>>()
                            .join("\n");
                        let updated_files: Vec<&str> = rewrites.iter().map(|(t, _, _)| t.as_str()).collect();
                        let summary = if diff.is_empty() {
                            format!("Would rename {p} to {np} (dry_run). No links to update.")
                        } else {
                            format!("Would rename {p} to {np} (dry_run). Would update links in {} notes.\n{diff}", rewrites.len())
                        };
                        return text_structured(
                            summary,
                            json!({
                                "path": np,
                                "old_path": p,
                                "dry_run": true,
                                "updated_links": rewrites.len(),
                                "updated_files": updated_files,
                                "diff": diff,
                                "rev": rev,
                            }),
                        );
                    }
                    if let Err(e) = std::fs::rename(ctx.root.join(&p), ctx.root.join(&np)) {
                        return fail(e.to_string());
                    }
                    let mut changed = 0;
                    for (target, _, nt) in rewrites {
                        if crate::vault::write_note(&ctx.root, &target, &nt).is_ok() {
                            changed += 1;
                        }
                    }
                    text_structured(
                        format!("Renamed {p} to {np}. Updated links in {changed} notes. (rev {rev})"),
                        json!({ "path": np, "old_path": p, "updated_links": changed, "rev": rev }),
                    )
                }
                Err(e) => e,
            }
        }
        "move_note" => {
            let dry_run = match bool_arg(a, "dry_run") {
                Ok(b) => b,
                Err(e) => return e,
            };
            match get(arg(a, "path")) {
                Ok(from) => {
                    if has_symlink_component(&ctx.root, &from) {
                        return fail(format!("No note at {from}"));
                    }
                    if crate::lock::is_locked(&files[&from]) {
                        return fail("Note is password-locked and cannot be moved via MCP");
                    }
                    if let Err(err) = check_expect_rev(a, &from, &files[&from]) {
                        return err;
                    }
                    let to = match resolve_move_dest(&ctx.root, &from, arg(a, "to")) {
                        Ok(t) => t,
                        Err(e) => return fail(e),
                    };
                    if from == to {
                        return fail(format!("Source and destination paths are the same: {to}"));
                    }
                    if !visible(&ctx.mcp, &to) {
                        return fail(format!("Cannot move a note into a hidden folder: {to}"));
                    }
                    if has_symlink_component(&ctx.root, &to) {
                        return fail(format!("Not a note path inside the folder: {to}"));
                    }
                    if std::fs::symlink_metadata(ctx.root.join(&to)).is_ok() {
                        return fail(format!("A note already exists at {to}"));
                    }
                    let new_base_l = md::base(&to).to_lowercase();
                    let new_base_unique = !files
                        .keys()
                        .any(|k| k != &from && md::base(k).to_lowercase() == new_base_l);
                    let mut rewrites: Vec<(String, String, String)> = Vec::new();
                    let mut final_text = files[&from].clone();
                    if ctx.update_links {
                        for (q, t) in &files {
                            if crate::lock::is_locked(t) {
                                continue;
                            }
                            let nt = md::rewrite_links_for_move(t, &from, &to, new_base_unique);
                            if nt != *t {
                                let target = if *q == from { to.clone() } else { q.clone() };
                                if *q == from {
                                    final_text = nt.clone();
                                }
                                rewrites.push((target, t.clone(), nt));
                            }
                        }
                    }
                    let rev = crate::vault::content_rev(&final_text);
                    if dry_run {
                        let diff = rewrites
                            .iter()
                            .map(|(target, old_t, new_t)| md::unified_diff(target, old_t, new_t))
                            .filter(|d| !d.is_empty())
                            .collect::<Vec<_>>()
                            .join("\n");
                        let updated_files: Vec<&str> = rewrites.iter().map(|(t, _, _)| t.as_str()).collect();
                        let summary = if diff.is_empty() {
                            format!("Would move {from} to {to} (dry_run). No links to update.")
                        } else {
                            format!("Would move {from} to {to} (dry_run). Would update links in {} notes.\n{diff}", rewrites.len())
                        };
                        return text_structured(
                            summary,
                            json!({
                                "path": to,
                                "old_path": from,
                                "dry_run": true,
                                "updated_links": rewrites.len(),
                                "updated_files": updated_files,
                                "diff": diff,
                                "rev": rev,
                            }),
                        );
                    }
                    let dst = ctx.root.join(&to);
                    if let Some(parent) = dst.parent()
                        && let Err(e) = std::fs::create_dir_all(parent)
                    {
                        return fail(format!("Cannot create destination folder for {to}: {e}"));
                    }
                    if has_symlink_component(&ctx.root, &to) {
                        return fail(format!("Not a note path inside the folder: {to}"));
                    }
                    if let Err(e) = std::fs::rename(ctx.root.join(&from), &dst) {
                        return fail(e.to_string());
                    }
                    let mut changed = 0;
                    let mut updated_files = Vec::new();
                    for (target, _, nt) in rewrites {
                        if has_symlink_component(&ctx.root, &target) {
                            continue;
                        }
                        if crate::vault::write_note(&ctx.root, &target, &nt).is_ok() {
                            changed += 1;
                            updated_files.push(target);
                        }
                    }
                    // Stage 9 / S10: Update every parseable .canvas file referencing the moved note.
                    let locked_set: std::collections::HashSet<String> = files
                        .iter()
                        .filter(|(_, t)| crate::lock::is_locked(t))
                        .map(|(p, _)| if p == &from { to.clone() } else { p.clone() })
                        .collect();
                    for (cpath, craw) in vault.canvases() {
                        let Ok(mut cdoc) = crate::canvas::parse(craw) else { continue };
                        if cdoc.rewrite_file_refs(&from, &to) {
                            cdoc.strip_locked_note_text(|p| locked_set.contains(p));
                            let next_c = crate::canvas::serialize(&cdoc);
                            if crate::vault::write_note(&ctx.root, cpath, &next_c).is_ok() {
                                changed += 1;
                                updated_files.push(cpath.clone());
                            }
                        }
                    }
                    text_structured(
                        format!("Moved {from} to {to}. Updated links in {changed} notes. (rev {rev})"),
                        json!({
                            "path": to,
                            "old_path": from,
                            "updated_links": changed,
                            "updated_files": updated_files,
                            "rev": rev,
                        }),
                    )
                }
                Err(e) => e,
            }
        }
        "list_canvases" => {
            let mut list: Vec<Value> = Vec::new();
            let mut lines = Vec::new();
            for (rel, raw) in vault.canvases() {
                if !visible(&ctx.mcp, rel) {
                    continue;
                }
                let cname = crate::canvas::canvas_name(rel).to_string();
                match crate::canvas::parse(raw) {
                    Ok(doc) => {
                        lines.push(format!("{rel} ({} nodes, {} edges)", doc.nodes.len(), doc.edges.len()));
                        list.push(json!({
                            "path": rel,
                            "name": cname,
                            "nodes": doc.nodes.len(),
                            "edges": doc.edges.len(),
                            "rev": crate::vault::content_rev(raw),
                        }));
                    }
                    Err(err) => {
                        lines.push(format!("{rel} (parse error: {err})"));
                        list.push(json!({
                            "path": rel,
                            "name": cname,
                            "parse_error": err.to_string(),
                        }));
                    }
                }
            }
            text_structured(
                if lines.is_empty() { "No canvases.".into() } else { lines.join("\n") },
                json!({ "canvases": list }),
            )
        }
        "read_canvas" => {
            let rel = match clean_canvas_path(arg(a, "path")) {
                Ok(p) => p,
                Err(e) => return fail(e),
            };
            if !visible(&ctx.mcp, &rel) {
                return fail(format!("No canvas at {rel}"));
            }
            let Some(raw) = vault.canvases().get(&rel) else {
                return fail(format!("No canvas at {rel}"));
            };
            match crate::canvas::parse(raw) {
                Ok(mut doc) => {
                    doc.strip_locked_note_text(|p| vault.files().get(p).is_some_and(|t| crate::lock::is_locked(t)));
                    let clean_json = crate::canvas::serialize(&doc);
                    let parsed_val: Value = serde_json::from_str(&clean_json).unwrap_or_else(|_| json!({}));
                    let rev = crate::vault::content_rev(raw);
                    text_structured(clean_json, json!({ "path": rel, "rev": rev, "canvas": parsed_val }))
                }
                Err(err) => fail(format!("Cannot parse {rel} (read-only): {err}")),
            }
        }
        "create_canvas" => {
            let dry = match bool_arg(a, "dry_run") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let rel = match clean_canvas_path(arg(a, "name")) {
                Ok(p) => p,
                Err(e) => return fail(e),
            };
            if vault.canvases().contains_key(&rel) || ctx.root.join(&rel).exists() {
                return fail(format!("Canvas already exists: {rel}"));
            }
            if has_symlink_component(&ctx.root, &rel) {
                return fail(format!("Not a safe canvas path: {rel}"));
            }
            let doc = crate::canvas::CanvasDoc::empty();
            let serialized = crate::canvas::serialize(&doc);
            let rev = crate::vault::content_rev(&serialized);
            if dry {
                return text_structured(
                    format!("[dry run] Would create {rel}"),
                    json!({ "path": rel, "dry_run": true, "rev": rev }),
                );
            }
            if let Err(e) = crate::vault::write_note(&ctx.root, &rel, &serialized) {
                return fail(e.to_string());
            }
            text_structured(format!("Created {rel} (rev {rev})"), json!({ "path": rel, "rev": rev }))
        }
        "update_canvas" => {
            let dry = match bool_arg(a, "dry_run") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let rel = match clean_canvas_path(arg(a, "path")) {
                Ok(p) => p,
                Err(e) => return fail(e),
            };
            if !visible(&ctx.mcp, &rel) {
                return fail(format!("No canvas at {rel}"));
            }
            let Some(raw) = vault.canvases().get(&rel) else {
                return fail(format!("No canvas at {rel}"));
            };
            if let Err(e) = check_expect_rev(a, &rel, raw) {
                return e;
            }
            let mut doc = match crate::canvas::parse(raw) {
                Ok(d) => d,
                Err(err) => return fail(format!("Refusing to overwrite unparseable canvas {rel}: {err}")),
            };
            let mut summary_parts: Vec<String> = Vec::new();
            if let Some(add) = a.get("add_node").and_then(Value::as_object) {
                let kind = add.get("type").and_then(Value::as_str).unwrap_or("text").to_string();
                if !matches!(
                    kind.as_str(),
                    "file" | "text" | "group" | "shape" | "ink" | "scene" | "link" | "canvas" | "pile"
                ) {
                    return fail(format!(
                        "Unknown node type '{kind}' (expected file, text, group, shape, ink, scene, link, canvas, or pile)"
                    ));
                }
                let prefix = match kind.as_str() {
                    "file" => "n",
                    "group" => "g",
                    "shape" => "sh",
                    "scene" => "sc",
                    "canvas" => "c",
                    "pile" => "p",
                    "link" => "w",
                    _ => "t",
                };
                let id = add
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && !doc.nodes.iter().any(|n| n.id == *s))
                    .map(str::to_string)
                    .unwrap_or_else(|| doc.next_id(prefix));
                let file = match add.get("file").and_then(Value::as_str) {
                    Some(raw_f) => {
                        let cleaned = raw_f.trim().replace('\\', "/");
                        if cleaned.is_empty()
                            || cleaned.starts_with('/')
                            || cleaned.split('/').any(|seg| seg.is_empty() || seg == "." || seg == ".." || seg.starts_with('.'))
                        {
                            return fail(format!("Invalid file path '{raw_f}' (must stay inside the folder without hidden segments)"));
                        }
                        if has_symlink_component(&ctx.root, &cleaned) {
                            return fail(format!("Not a safe path inside the folder: {cleaned}"));
                        }
                        if kind == "file" && !ctx.root.join(&cleaned).is_file() {
                            return fail(format!("File not found in folder: {cleaned}"));
                        }
                        if kind == "canvas" && !vault.canvases().contains_key(&cleaned) {
                            return fail(format!("Canvas not found in folder: {cleaned}"));
                        }
                        Some(cleaned)
                    }
                    None => {
                        if kind == "file" || kind == "canvas" {
                            return fail(format!("add_node of type '{kind}' requires a 'file' path"));
                        }
                        None
                    }
                };
                let width = add.get("width").and_then(Value::as_f64).unwrap_or(if kind == "file" { 340.0 } else { 240.0 });
                let height = add.get("height").and_then(Value::as_f64).unwrap_or(if kind == "file" { 380.0 } else { 140.0 });
                if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0 || width > 50_000.0 || height > 50_000.0 {
                    return fail("add_node width and height must be finite numbers in 1..=50000");
                }
                let (default_x, default_y) = if doc.nodes.is_empty() {
                    (40.0, 60.0)
                } else {
                    let max_r = doc
                        .nodes
                        .iter()
                        .map(|n| n.x + n.width.max(40.0))
                        .fold(0.0f64, f64::max);
                    (max_r + 40.0, 60.0)
                };
                let x = add.get("x").and_then(Value::as_f64).unwrap_or(default_x);
                let y = add.get("y").and_then(Value::as_f64).unwrap_or(default_y);
                if !x.is_finite() || !y.is_finite() || x.abs() > 1_000_000.0 || y.abs() > 1_000_000.0 {
                    return fail("add_node x and y must be finite numbers within ±1000000");
                }
                let mut props = std::collections::BTreeMap::new();
                if let Some(pobj) = add.get("props").and_then(Value::as_object) {
                    for (k, v) in pobj {
                        props.insert(k.clone(), v.clone());
                    }
                }
                if let Some(t) = add.get("text").and_then(Value::as_str) {
                    props.insert("text".into(), Value::String(t.to_string()));
                }
                if let Some(v) = add.get("view") {
                    let Some(vs) = v.as_str() else {
                        return fail("add_node 'view' must be a string (source, edit, preview, map, or board)");
                    };
                    props.insert("view".into(), Value::String(vs.to_ascii_lowercase()));
                } else if kind == "file" && !props.contains_key("view") {
                    props.insert("view".into(), Value::String("preview".into()));
                }
                if let Some(l) = add.get("layout") {
                    let Some(ls) = l.as_str() else {
                        return fail("add_node 'layout' must be a string");
                    };
                    props.insert("layout".into(), Value::String(ls.to_ascii_lowercase()));
                }
                // Validate final `props.view` and `props.layout` whether passed top-level or inside `props` (`S11`).
                let resolved_view = match props.get("view") {
                    Some(Value::String(v)) => {
                        let vl = v.to_ascii_lowercase();
                        if !matches!(vl.as_str(), "source" | "edit" | "preview" | "map" | "board") {
                            return fail(format!("Invalid view '{v}' (expected source, edit, preview, map, or board)"));
                        }
                        props.insert("view".into(), Value::String(vl.clone()));
                        Some(vl)
                    }
                    Some(_) => return fail("props.view must be a string (source, edit, preview, map, or board)"),
                    None => None,
                };
                if let Some(lval) = props.get("layout").cloned() {
                    let Some(ls) = lval.as_str() else {
                        return fail("props.layout must be a string");
                    };
                    let ll = ls.trim().to_ascii_lowercase();
                    let ok = match resolved_view.as_deref() {
                        Some("preview") => crate::front_matter::PreviewLayout::parse(&ll).is_some(),
                        Some("map") => crate::map::Layout::from_word(&ll).is_some(),
                        Some("board") => crate::board::Layout::parse(&ll).is_some(),
                        Some("source" | "edit") => ll.is_empty(),
                        None => {
                            crate::front_matter::PreviewLayout::parse(&ll).is_some()
                                || crate::map::Layout::from_word(&ll).is_some()
                                || crate::board::Layout::parse(&ll).is_some()
                        }
                        _ => false,
                    };
                    if !ok {
                        return fail(format!(
                            "Invalid layout '{ls}' for view '{}'",
                            resolved_view.as_deref().unwrap_or("default")
                        ));
                    }
                    if ll.is_empty() {
                        props.remove("layout");
                    } else {
                        props.insert("layout".into(), Value::String(ll));
                    }
                }
                doc.nodes.push(crate::canvas::CanvasNode {
                    id: id.clone(),
                    kind,
                    file,
                    x,
                    y,
                    width,
                    height,
                    props,
                    extra: std::collections::BTreeMap::new(),
                });
                summary_parts.push(format!("added node {id}"));
            }
            if let Some(mv) = a.get("move_node").and_then(Value::as_object) {
                let Some(id) = mv.get("id").and_then(Value::as_str) else {
                    return fail("move_node requires 'id'");
                };
                if let Some(x) = mv.get("x").and_then(Value::as_f64)
                    && (!x.is_finite() || x.abs() > 1_000_000.0)
                {
                    return fail("move_node x must be a finite number within ±1000000");
                }
                if let Some(y) = mv.get("y").and_then(Value::as_f64)
                    && (!y.is_finite() || y.abs() > 1_000_000.0)
                {
                    return fail("move_node y must be a finite number within ±1000000");
                }
                if let Some(w) = mv.get("width").and_then(Value::as_f64)
                    && (!w.is_finite() || w < 1.0 || w > 50_000.0)
                {
                    return fail("move_node width must be a finite number in 1..=50000");
                }
                if let Some(h) = mv.get("height").and_then(Value::as_f64)
                    && (!h.is_finite() || h < 1.0 || h > 50_000.0)
                {
                    return fail("move_node height must be a finite number in 1..=50000");
                }
                let Some(node) = doc.nodes.iter_mut().find(|n| n.id == id) else {
                    return fail(format!("No node with id '{id}' in {rel}"));
                };
                if let Some(x) = mv.get("x").and_then(Value::as_f64) { node.x = x; }
                if let Some(y) = mv.get("y").and_then(Value::as_f64) { node.y = y; }
                if let Some(w) = mv.get("width").and_then(Value::as_f64) { node.width = w.max(28.0); }
                if let Some(h) = mv.get("height").and_then(Value::as_f64) { node.height = h.max(28.0); }
                summary_parts.push(format!("moved node {id}"));
            }
            if let Some(rid) = a.get("remove_node").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                let before_n = doc.nodes.len();
                doc.nodes.retain(|n| n.id != rid);
                if doc.nodes.len() == before_n {
                    return fail(format!("No node with id '{rid}' in {rel}"));
                }
                doc.edges.retain(|e| e.from != rid && e.to != rid);
                summary_parts.push(format!("removed node {rid}"));
            }
            if let Some(ae) = a.get("add_edge").and_then(Value::as_object) {
                let Some(from) = ae.get("from").and_then(Value::as_str) else {
                    return fail("add_edge requires 'from'");
                };
                let Some(to) = ae.get("to").and_then(Value::as_str) else {
                    return fail("add_edge requires 'to'");
                };
                if from == to {
                    return fail("add_edge cannot connect a node to itself");
                }
                if !doc.nodes.iter().any(|n| n.id == from) || !doc.nodes.iter().any(|n| n.id == to) {
                    return fail(format!("add_edge endpoints '{from}' -> '{to}' must exist in {rel}"));
                }
                let label = ae.get("label").and_then(Value::as_str).unwrap_or("");
                let is_path = ae.get("path").and_then(Value::as_bool).unwrap_or(false);
                if doc.edges.iter().any(|e| e.from == from && e.to == to) {
                    return fail(format!("Duplicate edge '{from}' -> '{to}' already exists in {rel}"));
                }
                let eid = doc.next_id("l");
                doc.edges.push(crate::canvas::CanvasEdge::new(eid.clone(), from, to, label, is_path));
                summary_parts.push(format!("added edge {eid}"));
            }
            if let Some(reid) = a.get("remove_edge").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                let before_e = doc.edges.len();
                doc.edges.retain(|e| e.id != reid);
                if doc.edges.len() == before_e {
                    return fail(format!("No edge with id '{reid}' in {rel}"));
                }
                summary_parts.push(format!("removed edge {reid}"));
            }
            if summary_parts.is_empty() {
                return fail("update_canvas requires at least one operation (add_node, move_node, remove_node, add_edge, remove_edge)");
            }
            doc.strip_locked_note_text(|p| vault.files().get(p).is_some_and(|t| crate::lock::is_locked(t)));
            let next = crate::canvas::serialize(&doc);
            let next_rev = crate::vault::content_rev(&next);
            let summary = summary_parts.join(", ");
            if dry {
                return text_structured(
                    format!("[dry run] Would update {rel}: {summary}"),
                    json!({ "path": rel, "dry_run": true, "summary": summary, "rev": next_rev }),
                );
            }
            if has_symlink_component(&ctx.root, &rel) {
                return fail(format!("Not a safe canvas path: {rel}"));
            }
            if let Err(e) = crate::vault::write_note(&ctx.root, &rel, &next) {
                return fail(e.to_string());
            }
            text_structured(
                format!("Updated {rel}: {summary} (rev {next_rev})"),
                json!({ "path": rel, "summary": summary, "rev": next_rev }),
            )
        }
        _ => fail("Unknown tool"),
    }
}

/// Answers one JSON-RPC message. Notifications get no answer.
pub fn handle(ctx: &Ctx, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let id = id?;
    let result = match method {
        "initialize" => {
            let v = msg.pointer("/params/protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL);
            json!({ "protocolVersion": v, "capabilities": { "tools": { "listChanged": false } }, "serverInfo": { "name": "tarn", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Notes are Markdown files. Link notes with [[Note name]] and tag them with #tag. Use outline_note to get fingerprinted section refs (#3.1~k7f2), pass section/ref to read_note or update_note, pass dry_run: true to preview unified diffs, use move_note to relocate notes with wiki-link rewrites, and pass rev as expect_rev to guard writes." })
        }
        "ping" => json!({}),
        "tools/list" => {
            let tools: Vec<Value> = MCP_TOOLS
                .iter()
                .filter(|t| ctx.mcp.allows(t.0))
                .map(|(id, desc, write)| json!({ "name": id, "description": desc, "inputSchema": tool_schema(id), "annotations": { "readOnlyHint": !write } }))
                .collect();
            json!({ "tools": tools })
        }
        "tools/call" => {
            let name = msg.pointer("/params/name").and_then(Value::as_str).unwrap_or("");
            let empty = json!({});
            let a = msg.pointer("/params/arguments").unwrap_or(&empty);
            call(ctx, name, a)
        }
        _ => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("Unknown method {method}") } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn ctx_for(root: &Path) -> Ctx {
    let p = store::load();
    Ctx { root: root.to_path_buf(), mcp: p.settings.mcp, update_links: p.settings.update_links }
}

/// `tarn mcp --folder <path>`: serves the folder over stdio until stdin closes.
pub fn serve_stdio(root: PathBuf) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let ctx = ctx_for(&root);
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => {
                let r: Vec<Value> = batch.iter().filter_map(|m| handle(&ctx, m)).collect();
                (!r.is_empty()).then_some(Value::Array(r))
            }
            Ok(msg) => handle(&ctx, &msg),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
        };
        if let Some(r) = reply {
            writeln!(out, "{r}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// What the HTTP server needs, shared with the app so changes apply at once.
#[derive(Clone, Debug, PartialEq)]
pub struct HttpCfg {
    pub root: PathBuf,
    pub mcp: Mcp,
    pub update_links: bool,
}

/// Recent HTTP MCP tool-call activity shared with the UI thread.
#[derive(Default)]
pub struct Activity {
    pub calls: AtomicU64,
    pub last: Mutex<Option<(String, i64)>>,
    pub waker: Mutex<Option<rune::Waker>>,
}

impl Activity {
    fn record(&self, msg: &Value) {
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let label = if method == "tools/call" {
            msg.pointer("/params/name").and_then(Value::as_str).unwrap_or("tool").to_string()
        } else if method == "initialize" || method == "tools/list" {
            method.to_string()
        } else {
            return;
        };
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        if let Ok(mut g) = self.last.lock() {
            *g = Some((label, now_ms));
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Ok(g) = self.waker.lock()
            && let Some(w) = g.as_ref()
        {
            w();
        }
    }
}

pub struct HttpServer {
    pub port: u16,
    pub cfg: Arc<Mutex<HttpCfg>>,
    pub activity: Arc<Activity>,
    stop: Arc<AtomicBool>,
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Unblock the listener's blocking `accept()` immediately.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

/// Serves `POST /mcp` on 127.0.0.1:`port` with the Streamable HTTP transport's JSON replies.
pub fn serve_http(port: u16, cfg: HttpCfg, waker: Option<rune::Waker>) -> std::io::Result<HttpServer> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let port = listener.local_addr()?.port();
    let cfg = Arc::new(Mutex::new(cfg));
    let activity = Arc::new(Activity::default());
    if let Ok(mut g) = activity.waker.lock() {
        *g = waker;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let (c2, a2, s2) = (cfg.clone(), activity.clone(), stop.clone());
    std::thread::Builder::new().name("tarn-mcp-http".into()).spawn(move || {
        while !s2.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    if s2.load(Ordering::SeqCst) {
                        break;
                    }
                    let c = c2.lock().map(|g| g.clone()).ok();
                    let a = a2.clone();
                    if let Some(c) = c {
                        std::thread::spawn(move || {
                            let _ = http_conn(stream, &c, &a);
                        });
                    }
                }
                Err(_) if s2.load(Ordering::SeqCst) => break,
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    })?;
    Ok(HttpServer { port, cfg, activity, stop })
}

fn http_conn(mut stream: TcpStream, cfg: &HttpCfg, activity: &Activity) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let header_end = loop {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 64 * 1024 {
            return respond(&mut stream, 431, "", "");
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut len = 0usize;
    let mut auth = String::new();
    let mut origin = String::new();
    for l in lines {
        let Some((k, v)) = l.split_once(':') else { continue };
        match k.trim().to_ascii_lowercase().as_str() {
            "content-length" => len = v.trim().parse().unwrap_or(0),
            "authorization" => auth = v.trim().to_string(),
            "origin" => origin = v.trim().to_string(),
            _ => {}
        }
    }
    if path.split('?').next() != Some("/mcp") {
        return respond(&mut stream, 404, "", "");
    }
    // Browsers may only reach the server from a local page.
    if !origin.is_empty() && !(origin.starts_with("http://127.0.0.1") || origin.starts_with("http://localhost")) {
        return respond(&mut stream, 403, "", "");
    }
    let token = auth.strip_prefix("Bearer ").unwrap_or("");
    if cfg.mcp.token.is_empty() || !constant_eq(token.as_bytes(), cfg.mcp.token.as_bytes()) {
        return respond(&mut stream, 401, "application/json", r#"{"error":"missing or wrong token"}"#);
    }
    if method != "POST" {
        return respond(&mut stream, 405, "", "");
    }
    if len > 8 * 1024 * 1024 {
        return respond(&mut stream, 413, "", "");
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < len {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    let ctx = Ctx { root: cfg.root.clone(), mcp: cfg.mcp.clone(), update_links: cfg.update_links };
    let reply = match serde_json::from_slice::<Value>(&body) {
        Ok(Value::Array(batch)) => {
            for m in &batch {
                activity.record(m);
            }
            let r: Vec<Value> = batch.iter().filter_map(|m| handle(&ctx, m)).collect();
            (!r.is_empty()).then_some(Value::Array(r))
        }
        Ok(m) => {
            activity.record(&m);
            handle(&ctx, &m)
        }
        Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })),
    };
    match reply {
        Some(r) => respond(&mut stream, 200, "application/json", &r.to_string()),
        None => respond(&mut stream, 202, "", ""),
    }
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn respond(s: &mut TcpStream, code: u16, ctype: &str, body: &str) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        202 => "Accepted",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let mut h = format!("HTTP/1.1 {code} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    if !ctype.is_empty() {
        h.push_str(&format!("Content-Type: {ctype}\r\n"));
    }
    h.push_str("\r\n");
    s.write_all(h.as_bytes())?;
    s.write_all(body.as_bytes())?;
    s.flush()?;
    let _ = s.shutdown(std::net::Shutdown::Write);
    // Drain unread request bytes until the peer closes (bounded) so rejecting early before reading
    // the body never triggers a Linux TCP RST (`ECONNRESET`) on the client.
    let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
    let mut drain = [0u8; 1024];
    let mut drained = 0usize;
    while drained < 64 * 1024 {
        match s.read(&mut drain) {
            Ok(0) | Err(_) => break,
            Ok(n) => drained += n,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(root: &Path) -> Ctx {
        let mut m = Mcp::default();
        m.access = "write".into();
        m.confirm = false;
        m.tools.insert("rename_note".into(), true);
        Ctx { root: root.to_path_buf(), mcp: m, update_links: true }
    }

    #[test]
    fn lists_reads_and_renames_with_link_updates() {
        let dir = std::env::temp_dir().join(format!("tarn-mcp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Docs")).unwrap();
        std::fs::write(dir.join("A.md"), "# A\n\nSee [[B]].").unwrap();
        std::fs::write(dir.join("Docs/B.md"), "# B").unwrap();
        let c = ctx(&dir);
        let init = handle(&c, &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "tarn");
        let list = handle(&c, &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).unwrap();
        assert!(list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "read_note"));
        let r = handle(&c, &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_note","arguments":{"path":"Docs/B"}}})).unwrap();
        assert_eq!(r["result"]["content"][0]["text"], "# B");
        let r = handle(&c, &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"rename_note","arguments":{"path":"Docs/B.md","new_name":"C"}}})).unwrap();
        assert!(r["result"].get("isError").is_none(), "{r}");
        assert_eq!(std::fs::read_to_string(dir.join("A.md")).unwrap(), "# A\n\nSee [[C]].");
        let bad = handle(&c, &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"read_note","arguments":{"path":"../etc/passwd"}}})).unwrap();
        assert_eq!(bad["result"]["isError"], true);
        assert!(handle(&c, &json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_needs_the_token_and_answers_json_rpc() {
        let dir = std::env::temp_dir().join(format!("tarn-mcp-http-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("A.md"), "# A").unwrap();
        let mcp = Mcp::default();
        let token = mcp.token.clone();
        let srv = serve_http(0, HttpCfg { root: dir.clone(), mcp, update_links: true }, None).unwrap();
        let post = |auth: &str| {
            let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
            let mut s = TcpStream::connect(("127.0.0.1", srv.port)).unwrap();
            write!(s, "POST /mcp HTTP/1.1\r\nHost: x\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        assert!(post("Bearer nope").starts_with("HTTP/1.1 401"));
        let ok = post(&format!("Bearer {token}"));
        assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
        assert!(ok.contains("read_note"));
        assert!(srv.activity.calls.load(Ordering::SeqCst) >= 1, "HTTP activity counter increments on valid calls");
        drop(srv);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_locked_notes_and_preserves_trash_metadata() {
        let dir = std::env::temp_dir().join(format!("tarn-mcp-lock-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Drafts")).unwrap();
        let key = crate::lock::new_key("secret-passphrase");
        let sealed = crate::lock::seal(&key, "# Private\nTop secret body.\n");
        std::fs::write(dir.join("Locked.md"), &sealed).unwrap();
        std::fs::write(dir.join("Drafts/2026 - Plan.md"), "# Plan\n").unwrap();
        let mut m = Mcp::default();
        m.access = "write".into();
        m.confirm = false;
        m.tools.insert("update_note".into(), true);
        m.tools.insert("rename_note".into(), true);
        m.tools.insert("delete_note".into(), true);
        let c = Ctx { root: dir.clone(), mcp: m, update_links: true };

        let r_read = handle(&c, &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"read_note","arguments":{"path":"Locked.md"}}})).unwrap();
        assert_eq!(r_read["result"]["isError"], true, "{r_read}");
        assert!(r_read["result"]["content"][0]["text"].as_str().unwrap_or("").contains("password-locked"));

        let r_upd = handle(&c, &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"update_note","arguments":{"path":"Locked.md","content":"overwrite","mode":"replace"}}})).unwrap();
        assert_eq!(r_upd["result"]["isError"], true, "{r_upd}");
        assert_eq!(std::fs::read_to_string(dir.join("Locked.md")).unwrap(), sealed, "ciphertext must remain untouched");

        let r_ren_lock = handle(&c, &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"rename_note","arguments":{"path":"Locked.md","new_name":"RenamedLocked"}}})).unwrap();
        assert_eq!(r_ren_lock["result"]["isError"], true, "{r_ren_lock}");
        assert!(r_ren_lock["result"]["content"][0]["text"].as_str().unwrap_or("").contains("password-locked"));
        assert!(dir.join("Locked.md").is_file());
        assert!(!dir.join("RenamedLocked.md").exists());

        let r_del_lock = handle(&c, &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"delete_note","arguments":{"path":"Locked.md"}}})).unwrap();
        assert_eq!(r_del_lock["result"]["isError"], true, "{r_del_lock}");
        assert!(dir.join("Locked.md").is_file());

        // Deleting a nested note via MCP records `.trash/.meta.json` and deduplicates repeated deletes.
        let r_del1 = handle(&c, &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"delete_note","arguments":{"path":"Drafts/2026 - Plan.md"}}})).unwrap();
        assert!(r_del1["result"].get("isError").is_none(), "{r_del1}");
        std::fs::write(dir.join("Drafts/2026 - Plan.md"), "# Plan v2\n").unwrap();
        let r_del2 = handle(&c, &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"delete_note","arguments":{"path":"Drafts/2026 - Plan.md"}}})).unwrap();
        assert!(r_del2["result"].get("isError").is_none(), "{r_del2}");

        let entries = crate::vault::list_trash(&dir);
        assert_eq!(entries.len(), 2, "both deleted copies must survive deduplicated in .trash");
        assert!(entries.iter().all(|e| e.original_rel == "Drafts/2026 - Plan.md"), "original_rel preserved via .meta.json: {entries:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_note_respects_hidden_folders_and_default_write_settings() {
        let dir = std::env::temp_dir().join(format!("tarn-mcp-hidden-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Secret")).unwrap();
        let mut m = Mcp::default();
        m.access = "write".into();
        m.hidden = vec!["Secret".into()];
        let c = Ctx { root: dir.clone(), mcp: m, update_links: true };

        let denied = handle(&c, &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"create_note","arguments":{"path":"Secret/Private.md","content":"nope"}}})).unwrap();
        assert_eq!(denied["result"]["isError"], true, "{denied}");
        assert!(!dir.join("Secret/Private.md").exists());

        let nested = handle(&c, &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"create_note","arguments":{"path":"Secret/Sub/Deep.md","content":"nope"}}})).unwrap();
        assert_eq!(nested["result"]["isError"], true, "{nested}");
        assert!(!dir.join("Secret/Sub/Deep.md").exists());

        let allowed = handle(&c, &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"create_note","arguments":{"path":"Public.md","content":"# Public"}}})).unwrap();
        assert!(allowed["result"].get("isError").is_none(), "{allowed}");
        assert_eq!(std::fs::read_to_string(dir.join("Public.md")).unwrap(), "# Public");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_symlinks_and_node_modules() {
        let base = std::env::temp_dir().join(format!("tarn-mcp-symlink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let vault = base.join("vault");
        let outside = base.join("outside");
        std::fs::create_dir_all(vault.join("node_modules")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let secret_file = outside.join("secret.md");
        std::fs::write(&secret_file, "TOP SECRET").unwrap();
        std::fs::write(vault.join("node_modules/pkg.md"), "PKG").unwrap();

        let mut m = Mcp::default();
        m.access = "write".into();
        m.confirm = false;
        m.tools.insert("update_note".into(), true);
        m.tools.insert("delete_note".into(), true);
        let c = Ctx { root: vault.clone(), mcp: m, update_links: true };

        // `node_modules` must be rejected across all single-note tools.
        for (id, tool, args) in [
            (1, "read_note", json!({"path": "node_modules/pkg.md"})),
            (2, "update_note", json!({"path": "node_modules/pkg.md", "content": "x"})),
            (3, "delete_note", json!({"path": "node_modules/pkg.md"})),
            (4, "create_note", json!({"path": "node_modules/new.md", "content": "x"})),
        ] {
            let r = handle(&c, &json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":tool,"arguments":args}})).unwrap();
            assert_eq!(r["result"]["isError"], true, "{tool} should refuse node_modules: {r}");
        }
        assert_eq!(std::fs::read_to_string(vault.join("node_modules/pkg.md")).unwrap(), "PKG");

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&secret_file, vault.join("Escape.md")).unwrap();
            symlink(&outside, vault.join("LinkedDir")).unwrap();

            for (id, tool, args) in [
                (10, "read_note", json!({"path": "Escape.md"})),
                (11, "update_note", json!({"path": "Escape.md", "content": "pwned"})),
                (12, "delete_note", json!({"path": "Escape.md"})),
                (13, "create_note", json!({"path": "Escape.md", "content": "pwned"})),
                (14, "read_note", json!({"path": "LinkedDir/secret.md"})),
                (15, "update_note", json!({"path": "LinkedDir/secret.md", "content": "pwned"})),
                (16, "delete_note", json!({"path": "LinkedDir/secret.md"})),
                (17, "create_note", json!({"path": "LinkedDir/new.md", "content": "pwned"})),
            ] {
                let r = handle(&c, &json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":tool,"arguments":args}})).unwrap();
                assert_eq!(r["result"]["isError"], true, "{tool} should refuse symlink: {r}");
            }
            assert_eq!(std::fs::read_to_string(&secret_file).unwrap(), "TOP SECRET");
            assert!(!outside.join("new.md").exists());
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rev_and_expect_rev_guard_updates_renames_and_deletes() {
        let dir = std::env::temp_dir().join(format!("tarn-mcp-rev-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Ref.md"), "See [[Plan]].\n").unwrap();

        let mut m = Mcp::default();
        m.access = "write".into();
        m.confirm = false;
        m.tools.insert("update_note".into(), true);
        m.tools.insert("rename_note".into(), true);
        m.tools.insert("delete_note".into(), true);
        let c = Ctx { root: dir.clone(), mcp: m, update_links: true };

        // Tool schemas advertise optional expect_rev on update_note, rename_note, delete_note.
        let list = handle(&c, &json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        for name in ["update_note", "rename_note", "delete_note"] {
            let t = tools.iter().find(|t| t["name"] == name).expect(name);
            assert!(t["inputSchema"]["properties"]["expect_rev"].is_object(), "{name} schema must include expect_rev");
        }

        // create_note writes atomically and returns a 12-hex rev.
        let r_create = handle(&c, &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"create_note","arguments":{"path":"Plan.md","content":"# Plan\nv1\n"}}})).unwrap();
        assert!(r_create["result"].get("isError").is_none(), "{r_create}");
        let rev1 = r_create["result"]["structuredContent"]["rev"].as_str().unwrap().to_string();
        assert_eq!(rev1.len(), 12);
        assert!(rev1.chars().all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase()));
        assert_eq!(rev1, crate::vault::content_rev("# Plan\nv1\n"));

        // read_note returns raw markdown in content[0].text and the same 12-hex rev in structuredContent.
        let r_read = handle(&c, &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_note","arguments":{"path":"Plan.md"}}})).unwrap();
        assert_eq!(r_read["result"]["content"][0]["text"], "# Plan\nv1\n");
        assert_eq!(r_read["result"]["structuredContent"]["rev"], rev1);

        // update_note succeeds with matching expect_rev and returns a new rev for chaining.
        let r_upd1 = handle(&c, &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"update_note","arguments":{"path":"Plan.md","content":"v2\n","mode":"append","expect_rev":rev1}}})).unwrap();
        assert!(r_upd1["result"].get("isError").is_none(), "{r_upd1}");
        let rev2 = r_upd1["result"]["structuredContent"]["rev"].as_str().unwrap().to_string();
        assert_ne!(rev2, rev1);
        assert_eq!(std::fs::read_to_string(dir.join("Plan.md")).unwrap(), "# Plan\nv1\nv2\n");

        // Stale expect_rev on update_note returns structured stale_rev error and leaves disk untouched.
        let r_stale = handle(&c, &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"update_note","arguments":{"path":"Plan.md","content":"clobber","mode":"replace","expect_rev":rev1}}})).unwrap();
        assert_eq!(r_stale["result"]["isError"], true, "{r_stale}");
        assert_eq!(r_stale["result"]["structuredContent"]["error"], "stale_rev");
        assert_eq!(r_stale["result"]["structuredContent"]["expected_rev"], rev1);
        assert_eq!(r_stale["result"]["structuredContent"]["current_rev"], rev2);
        let parsed_text: Value = serde_json::from_str(r_stale["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(parsed_text["error"], "stale_rev");
        assert_eq!(std::fs::read_to_string(dir.join("Plan.md")).unwrap(), "# Plan\nv1\nv2\n");

        // Stale expect_rev on rename_note fails without renaming or rewriting links.
        let r_ren_stale = handle(&c, &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"rename_note","arguments":{"path":"Plan.md","new_name":"Roadmap","expect_rev":rev1}}})).unwrap();
        assert_eq!(r_ren_stale["result"]["isError"], true);
        assert_eq!(r_ren_stale["result"]["structuredContent"]["error"], "stale_rev");
        assert!(dir.join("Plan.md").is_file());
        assert!(!dir.join("Roadmap.md").exists());
        assert_eq!(std::fs::read_to_string(dir.join("Ref.md")).unwrap(), "See [[Plan]].\n");

        // Matching expect_rev on rename_note succeeds, updates links atomically, and returns rev.
        let r_ren_ok = handle(&c, &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"rename_note","arguments":{"path":"Plan.md","new_name":"Roadmap","expect_rev":rev2}}})).unwrap();
        assert!(r_ren_ok["result"].get("isError").is_none(), "{r_ren_ok}");
        assert_eq!(r_ren_ok["result"]["structuredContent"]["rev"], rev2);
        assert!(dir.join("Roadmap.md").is_file());
        assert_eq!(std::fs::read_to_string(dir.join("Ref.md")).unwrap(), "See [[Roadmap]].\n");

        // Stale expect_rev on delete_note fails without trashing the file.
        let r_del_stale = handle(&c, &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"delete_note","arguments":{"path":"Roadmap.md","expect_rev":rev1}}})).unwrap();
        assert_eq!(r_del_stale["result"]["isError"], true);
        assert_eq!(r_del_stale["result"]["structuredContent"]["error"], "stale_rev");
        assert!(dir.join("Roadmap.md").is_file());

        // Matching expect_rev on delete_note moves the file to .trash.
        let r_del_ok = handle(&c, &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"delete_note","arguments":{"path":"Roadmap.md","expect_rev":rev2}}})).unwrap();
        assert!(r_del_ok["result"].get("isError").is_none(), "{r_del_ok}");
        assert!(!dir.join("Roadmap.md").exists());

        // No temporary .tarn-tmp files remain in the vault directory.
        let stray_tmp = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("tarn-tmp"));
        assert!(!stray_tmp, "no .tarn-tmp leftovers should remain");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn outline_section_read_update_and_dry_run_work_with_fingerprints() {
        let dir = std::env::temp_dir().join(format!("tarn-mcp-sections-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let initial = "# Spec\nOverview text.\n\n## Goals\n- Fast\n- Plain\n\n### Details\nOld details.\n\n## Risks\nNone yet.\n";
        std::fs::write(dir.join("Spec.md"), initial).unwrap();
        let c = ctx(&dir);

        // outline_note returns heading hierarchy with fingerprinted refs and line ranges.
        let r_out = handle(&c, &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"outline_note","arguments":{"path":"Spec.md"}}})).unwrap();
        assert!(r_out["result"].get("isError").is_none(), "{r_out}");
        let rev1 = r_out["result"]["structuredContent"]["rev"].as_str().unwrap().to_string();
        let secs = r_out["result"]["structuredContent"]["sections"].as_array().unwrap();
        assert_eq!(secs.len(), 4);
        assert_eq!(secs[0]["id"], "#1");
        assert_eq!(secs[1]["id"], "#1.1");
        assert_eq!(secs[2]["id"], "#1.1.1");
        assert_eq!(secs[3]["id"], "#1.2");
        let details_ref = secs[2]["ref"].as_str().unwrap().to_string();
        assert!(details_ref.starts_with("#1.1.1~") && details_ref.len() == "#1.1.1~".len() + 4);

        // read_note with fingerprinted section ref returns only that section.
        let r_sec = handle(&c, &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"read_note","arguments":{"path":"Spec.md","section":details_ref}}})).unwrap();
        assert!(r_sec["result"].get("isError").is_none(), "{r_sec}");
        assert_eq!(r_sec["result"]["content"][0]["text"], "### Details\nOld details.");
        assert_eq!(r_sec["result"]["structuredContent"]["section_ref"], details_ref);
        assert_eq!(r_sec["result"]["structuredContent"]["rev"], rev1);

        // read_note with mismatched fingerprint fails with stale_section.
        let r_bad_fp = handle(&c, &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_note","arguments":{"path":"Spec.md","ref":"#1.1.1~zzzz"}}})).unwrap();
        assert_eq!(r_bad_fp["result"]["isError"], true);
        assert_eq!(r_bad_fp["result"]["structuredContent"]["error"], "stale_section");

        // update_note with dry_run: true returns unified diff and leaves disk untouched.
        let r_dry = handle(&c, &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"update_note","arguments":{"path":"Spec.md","section":details_ref,"content":"### Details\nNew details.","expect_rev":rev1,"dry_run":true}}})).unwrap();
        assert!(r_dry["result"].get("isError").is_none(), "{r_dry}");
        assert_eq!(r_dry["result"]["structuredContent"]["dry_run"], true);
        assert_eq!(r_dry["result"]["structuredContent"]["changed"], true);
        let diff = r_dry["result"]["structuredContent"]["diff"].as_str().unwrap();
        assert!(diff.contains("--- a/Spec.md") && diff.contains("-Old details.") && diff.contains("+New details."), "{diff}");
        assert_eq!(std::fs::read_to_string(dir.join("Spec.md")).unwrap(), initial, "dry_run must not modify disk");

        // Real section update replaces only that section and preserves surrounding sections.
        let r_upd = handle(&c, &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"update_note","arguments":{"path":"Spec.md","section":details_ref,"content":"### Details\nNew details.","expect_rev":rev1}}})).unwrap();
        assert!(r_upd["result"].get("isError").is_none(), "{r_upd}");
        let on_disk = std::fs::read_to_string(dir.join("Spec.md")).unwrap();
        assert!(on_disk.contains("### Details\nNew details.\n\n## Risks\nNone yet.\n"), "{on_disk}");
        assert!(on_disk.contains("# Spec\nOverview text.\n\n## Goals\n- Fast\n- Plain\n\n"));

        // Reusing the old fingerprinted section ref now fails with stale_section.
        let r_stale_sec = handle(&c, &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"update_note","arguments":{"path":"Spec.md","section":details_ref,"content":"### Details\nClobber"}}})).unwrap();
        assert_eq!(r_stale_sec["result"]["isError"], true);
        assert_eq!(r_stale_sec["result"]["structuredContent"]["error"], "stale_section");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_note_rewrites_wikilinks_supports_dry_run_and_guards_locked_and_hidden() {
        let dir = std::env::temp_dir().join(format!("tarn-mcp-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Drafts")).unwrap();
        std::fs::create_dir_all(dir.join("Secret")).unwrap();
        let plan_text = "# Plan\n\n## Goals\nShip.\n";
        std::fs::write(dir.join("Drafts/Plan.md"), plan_text).unwrap();
        std::fs::write(dir.join("Index.md"), "See [[Drafts/Plan#Goals|goals]] and [[Plan]].\n").unwrap();
        let key = crate::lock::new_key("pass");
        std::fs::write(dir.join("Locked.md"), crate::lock::seal(&key, "# Secret\n")).unwrap();

        let mut c = ctx(&dir);
        c.mcp.hidden = vec!["Secret".into()];
        let rev = crate::vault::content_rev(plan_text);

        // Refuses locked note on outline_note and move_note.
        let r_lock_out = handle(&c, &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"outline_note","arguments":{"path":"Locked.md"}}})).unwrap();
        assert_eq!(r_lock_out["result"]["isError"], true);
        let r_lock_mv = handle(&c, &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"move_note","arguments":{"path":"Locked.md","to":"Archive/Locked.md"}}})).unwrap();
        assert_eq!(r_lock_mv["result"]["isError"], true);
        assert!(dir.join("Locked.md").is_file());

        // Refuses hidden folder and traversal paths.
        for (id, to) in [(3, "Secret/Plan.md"), (4, "../Outside.md"), (5, "/etc/evil.md"), (6, ".git/Plan.md")] {
            let r = handle(&c, &json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"move_note","arguments":{"path":"Drafts/Plan.md","to":to}}})).unwrap();
            assert_eq!(r["result"]["isError"], true, "should refuse destination {to}: {r}");
        }

        // Refuses stale expect_rev.
        let r_stale = handle(&c, &json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"move_note","arguments":{"path":"Drafts/Plan.md","to":"Archive/Roadmap.md","expect_rev":"000000000000"}}})).unwrap();
        assert_eq!(r_stale["result"]["isError"], true);
        assert_eq!(r_stale["result"]["structuredContent"]["error"], "stale_rev");

        // dry_run previews unified diff without moving or writing.
        let r_dry = handle(&c, &json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"move_note","arguments":{"path":"Drafts/Plan.md","to":"Archive/Roadmap.md","expect_rev":rev,"dry_run":true}}})).unwrap();
        assert!(r_dry["result"].get("isError").is_none(), "{r_dry}");
        assert_eq!(r_dry["result"]["structuredContent"]["dry_run"], true);
        assert_eq!(r_dry["result"]["structuredContent"]["updated_links"], 1);
        let diff = r_dry["result"]["structuredContent"]["diff"].as_str().unwrap();
        assert!(diff.contains("[[Archive/Roadmap#Goals|goals]]") && diff.contains("[[Roadmap]]"), "{diff}");
        assert!(dir.join("Drafts/Plan.md").is_file() && !dir.join("Archive/Roadmap.md").exists());
        assert_eq!(std::fs::read_to_string(dir.join("Index.md")).unwrap(), "See [[Drafts/Plan#Goals|goals]] and [[Plan]].\n");

        // Real move creates parent dirs, relocates file, and rewrites wikilinks atomically.
        let r_mv = handle(&c, &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"move_note","arguments":{"path":"Drafts/Plan.md","to":"Archive/Roadmap.md","expect_rev":rev}}})).unwrap();
        assert!(r_mv["result"].get("isError").is_none(), "{r_mv}");
        assert!(!dir.join("Drafts/Plan.md").exists());
        assert_eq!(std::fs::read_to_string(dir.join("Archive/Roadmap.md")).unwrap(), plan_text);
        assert_eq!(
            std::fs::read_to_string(dir.join("Index.md")).unwrap(),
            "See [[Archive/Roadmap#Goals|goals]] and [[Roadmap]].\n"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
