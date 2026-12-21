//! Watches the open folder, or a note opened on its own, for changes made by other apps (an
//! editor, a sync tool, the MCP server) by checking file times every 1.5 s (`EVERY`) on its own
//! thread.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// What changed on disk since the last look: new or changed notes with their text, and
/// removed notes.
#[derive(Default, Debug)]
pub struct Changes {
    pub changed: Vec<(String, String)>,
    pub removed: Vec<String>,
    pub attachments_changed: bool,
}

pub struct Watcher {
    pub inbox: Arc<Mutex<Changes>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// The time and size of each note under `root`, or of only the notes `only` names.
fn snapshot(root: &Path, only: Option<&[String]>) -> BTreeMap<String, (SystemTime, u64)> {
    let mut out = BTreeMap::new();
    if let Some(only) = only {
        for rel in only {
            if let Ok(m) = std::fs::metadata(root.join(rel)) {
                out.insert(rel.clone(), (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()));
            }
        }
        return out;
    }
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                stack.push((e.path(), child));
            } else if (name.len() >= 3 && name.as_bytes()[name.len() - 3..].eq_ignore_ascii_case(b".md"))
                || crate::canvas::is_canvas(&name)
            {
                out.insert(child, (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()));
            }
        }
        if out.len() > 20_000 {
            break;
        }
    }
    out
}

/// Lightweight fingerprint of files inside `<root>/Attachments/` and `.md` files inside
/// `<root>/.trash/` so external additions or removals refresh an open Attachments Gallery Tab and
/// its trash-safe unlinked status live.
fn attachments_stamp(root: &Path) -> BTreeMap<String, (SystemTime, u64)> {
    let mut out = BTreeMap::new();
    let base = root.join(crate::images::ATTACHMENTS);
    if base.is_dir() {
        let mut stack = vec![(base, String::new())];
        while let Some((dir, rel)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name == "node_modules" {
                    continue;
                }
                let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
                let Ok(m) = e.metadata() else { continue };
                if m.is_dir() {
                    stack.push((e.path(), child));
                } else if m.is_file() {
                    out.insert(child, (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()));
                }
            }
        }
    }
    let trash_dir = root.join(".trash");
    if trash_dir.is_dir() {
        let mut stack = vec![(trash_dir, ".trash".to_string())];
        while let Some((dir, rel)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name == "node_modules" {
                    continue;
                }
                let child = format!("{rel}/{name}");
                let Ok(m) = e.metadata() else { continue };
                if m.is_dir() {
                    stack.push((e.path(), child));
                } else if m.is_file() && name.len() >= 3 && name.as_bytes()[name.len() - 3..].eq_ignore_ascii_case(b".md") {
                    out.insert(child, (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()));
                }
            }
        }
    }
    out
}

/// How often the watcher looks at the folder.
pub const EVERY: Duration = Duration::from_millis(1500);

/// Watches every note under `root`, or with `only`, just those notes.
pub fn start(root: PathBuf, only: Option<Vec<String>>, waker: Option<rune::Waker>, every: Duration) -> Watcher {
    let inbox: Arc<Mutex<Changes>> = Arc::default();
    let stop = Arc::new(AtomicBool::new(false));
    let (inbox2, stop2) = (inbox.clone(), stop.clone());
    let _ = std::thread::Builder::new().name("tarn-watch".into()).spawn(move || {
        let mut last = snapshot(&root, only.as_deref());
        let mut last_att = if only.is_none() { attachments_stamp(&root) } else { BTreeMap::new() };
        while !stop2.load(Ordering::SeqCst) {
            std::thread::sleep(every);
            if stop2.load(Ordering::SeqCst) {
                break;
            }
            let now = snapshot(&root, only.as_deref());
            let now_att = if only.is_none() { attachments_stamp(&root) } else { BTreeMap::new() };
            let att_changed = now_att != last_att;
            if now == last && !att_changed {
                continue;
            }
            let mut c = Changes { attachments_changed: att_changed, ..Changes::default() };
            for (rel, meta) in &now {
                if last.get(rel) != Some(meta)
                    && let Ok(t) = std::fs::read_to_string(root.join(rel))
                {
                    c.changed.push((rel.clone(), t.replace("\r\n", "\n")));
                }
            }
            c.removed = last.keys().filter(|k| !now.contains_key(*k)).cloned().collect();
            last = now;
            last_att = now_att;
            if c.changed.is_empty() && c.removed.is_empty() && !c.attachments_changed {
                continue;
            }
            if let Ok(mut b) = inbox2.lock() {
                b.changed.extend(c.changed);
                b.removed.extend(c.removed);
                b.attachments_changed |= c.attachments_changed;
            }
            if let Some(w) = &waker {
                w();
            }
        }
    });
    Watcher { inbox, stop }
}

/// Watches the Omarchy theme for switches when Omarchy is present on this desktop. The flag
/// turns on, and the app wakes, when the theme's files change.
pub fn watch_theme(waker: rune::Waker) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    if crate::theme::omarchy_dir().is_none() {
        return flag;
    }
    let f2 = flag.clone();
    let _ = std::thread::Builder::new().name("tarn-theme".into()).spawn(move || {
        let stamp = || {
            let d = crate::theme::omarchy_dir()?;
            let generation = d.parent().map(|p| p.join("theme.generation"));
            let m = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
            Some((generation.as_deref().and_then(m), m(&d.join("colors.toml")), d))
        };
        let mut last = stamp();
        loop {
            std::thread::sleep(EVERY);
            let now = stamp();
            if now != last {
                last = now;
                f2.store(true, Ordering::SeqCst);
                waker();
            }
        }
    });
    flag
}

#[cfg(test)]
mod tests {
    #[test]
    fn reports_outside_edits_and_removals() {
        let dir = std::env::temp_dir().join(format!("tarn-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Sub")).unwrap();
        std::fs::write(dir.join("A.md"), "one").unwrap();
        std::fs::write(dir.join("Sub/B.md"), "two").unwrap();
        let w = super::start(dir.clone(), None, None, super::EVERY);
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(dir.join("A.md"), "one, edited elsewhere").unwrap();
        std::fs::remove_file(dir.join("Sub/B.md")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2200));
        let c = std::mem::take(&mut *w.inbox.lock().unwrap());
        assert_eq!(c.changed, vec![("A.md".to_string(), "one, edited elsewhere".to_string())]);
        assert_eq!(c.removed, vec!["Sub/B.md".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_lone_note_is_watched_alone() {
        let dir = std::env::temp_dir().join(format!("tarn-watch-lone-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for f in ["a.md", "b.md", "sub/c.md"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let all = super::snapshot(&dir, None);
        assert_eq!(all.keys().cloned().collect::<Vec<_>>(), ["a.md", "b.md", "sub/c.md"]);
        let one = super::snapshot(&dir, Some(&["a.md".to_string()]));
        assert_eq!(one.keys().cloned().collect::<Vec<_>>(), ["a.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
