//! Desktop writer thread (`Writer`, `Op`), sample-folder writer, and re-exports of
//! UI-free vault helpers from `tarn_core::vault`.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

pub use tarn_core::vault::*;

#[derive(Debug)]
pub enum Op {
    Write { root: PathBuf, rel: String, text: String, expect_rev: Option<String> },
    Rename { root: PathBuf, from: String, to: String },
    /// Moves a note to `.trash`.
    Delete { root: PathBuf, rel: String },
    /// Moves multiple files (such as unused attachments) to `.trash` in one batch, recording
    /// every original relative path in `.trash/.meta.json` for recovery (`P-ATT-03`).
    DeleteBatch { root: PathBuf, rels: Vec<String> },
    /// Writes a file that is not a note, such as an image from sync.
    WriteBytes { root: PathBuf, rel: String, bytes: Vec<u8> },
    /// Moves a folder, with every file in it, to `.trash`.
    DeleteFolder { root: PathBuf, rel: String },
    /// Moves the note or folder that the last `Delete` or `DeleteFolder` of `rel` put in
    /// `.trash` back to `rel`. It fails if something else is at `rel` by then.
    Restore { root: PathBuf, rel: String },
    /// Restores multiple files moved by `DeleteBatch` back to their original paths for Undo.
    RestoreBatch { root: PathBuf, rels: Vec<String> },
    /// Scans `<root>/.trash/` off the UI thread and posts `TrashEvent::Listed`.
    ListTrash { root: PathBuf },
    /// Restores a named entry from `<root>/.trash/` back into the vault and posts `TrashEvent::Restored`.
    RestoreTrash { root: PathBuf, trash_name: String },
    /// Permanently removes a single named entry inside `<root>/.trash/` and posts `TrashEvent::ItemDeleted`.
    DeleteTrashItem { root: PathBuf, trash_name: String },
    /// Recreates a recently deleted `.trash/` entry from its `4 s` inline Undo backup and posts
    /// `TrashEvent::Listed` (`P-MOT-05`).
    PutBackInTrash { root: PathBuf, backup: TrashBackup },
    /// Permanently removes every entry inside `<root>/.trash/` and posts `TrashEvent::Emptied`.
    EmptyTrash { root: PathBuf },
    /// Permanently removes `.trash/` entries older than `max_age_secs` off the UI thread and posts
    /// `TrashEvent::Listed` with the remaining entries (`P-ENG-05`).
    PurgeExpiredTrash { root: PathBuf, max_age_secs: u64 },
    Mkdir { root: PathBuf, rel: String },
    SaveState(Box<crate::store::Persist>),
    /// Answers once every operation sent before it is done.
    Barrier(std::sync::mpsc::Sender<()>),
    /// Saves a sync's base record after the sync's writes. If any operation failed after
    /// `failures_before`, it deletes the record, so the next sync keeps both texts of a note
    /// instead of taking the old one for an edit.
    SaveSyncBase { path: PathBuf, bytes: Vec<u8>, failures_before: usize },
}

/// Outcome reported back to the UI thread after `tarn-writer` handles an [`Op::Write`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    /// Atomic write succeeded; `rev` is the 12-hex content rev now on disk.
    Written { root: PathBuf, rel: String, rev: String },
    /// Checked write was refused because on-disk content diverged from `expect_rev`.
    Conflict { root: PathBuf, rel: String, attempted_rev: String, disk_text: Option<String> },
    /// Non-conflict OS I/O error while reading or writing.
    Failed { root: PathBuf, rel: String, rev: String },
}

/// Disk work runs on this thread in the order it was sent. Errors land in `errors`.
#[derive(Clone)]
pub struct Writer {
    tx: Sender<Op>,
    pub errors: Arc<Mutex<Vec<String>>>,
    pub trash_events: Arc<Mutex<Vec<TrashEvent>>>,
    pub write_outcomes: Arc<Mutex<Vec<WriteOutcome>>>,
    waker: Arc<Mutex<Option<rune::Waker>>>,
    /// How many operations failed since the start. It only goes up.
    pub failed: Arc<std::sync::atomic::AtomicUsize>,
}

impl Writer {
    pub fn start(waker: Option<rune::Waker>) -> Writer {
        let (tx, rx) = channel::<Op>();
        let errors: Arc<Mutex<Vec<String>>> = Arc::default();
        let errs = errors.clone();
        let trash_events: Arc<Mutex<Vec<TrashEvent>>> = Arc::default();
        let tev = trash_events.clone();
        let write_outcomes: Arc<Mutex<Vec<WriteOutcome>>> = Arc::default();
        let wout = write_outcomes.clone();
        let waker_slot: Arc<Mutex<Option<rune::Waker>>> = Arc::new(Mutex::new(waker));
        let waker_bg = waker_slot.clone();
        let failed: Arc<std::sync::atomic::AtomicUsize> = Arc::default();
        let failed2 = failed.clone();
        let wake = move || {
            if let Ok(guard) = waker_bg.lock()
                && let Some(w) = guard.as_ref()
            {
                w();
            }
        };
        std::thread::Builder::new()
            .name("tarn-writer".into())
            .spawn(move || {
                let mut trash = Trash::new();
                while let Ok(op) = rx.recv() {
                    if let Op::Barrier(done) = &op {
                        let _ = done.send(());
                        continue;
                    }
                    if let Op::Write { root, rel, text, expect_rev } = &op {
                        let p = root.join(rel);
                        let written_rev = content_rev(text);
                        if let Some(expected) = expect_rev {
                            match std::fs::read_to_string(&p) {
                                Ok(raw) => {
                                    let disk_text = raw.replace("\r\n", "\n");
                                    if content_rev(&disk_text) != *expected {
                                        if let Ok(mut q) = wout.lock() {
                                            q.push(WriteOutcome::Conflict {
                                                root: root.clone(),
                                                rel: rel.clone(),
                                                attempted_rev: written_rev,
                                                disk_text: Some(disk_text),
                                            });
                                        }
                                        wake();
                                        continue;
                                    }
                                }
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                                    if let Ok(mut q) = wout.lock() {
                                        q.push(WriteOutcome::Conflict {
                                            root: root.clone(),
                                            rel: rel.clone(),
                                            attempted_rev: written_rev,
                                            disk_text: None,
                                        });
                                    }
                                    wake();
                                    continue;
                                }
                                Err(e) => {
                                    failed2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                    if let Ok(mut v) = errs.lock() {
                                        v.push(format!("Could not save {rel}: {e}"));
                                    }
                                    if let Ok(mut q) = wout.lock() {
                                        q.push(WriteOutcome::Failed {
                                            root: root.clone(),
                                            rel: rel.clone(),
                                            rev: written_rev,
                                        });
                                    }
                                    wake();
                                    continue;
                                }
                            }
                        }
                        match write_atomic(&p, text.as_bytes()) {
                            Ok(()) => {
                                if let Ok(mut q) = wout.lock() {
                                    q.push(WriteOutcome::Written {
                                        root: root.clone(),
                                        rel: rel.clone(),
                                        rev: written_rev,
                                    });
                                }
                            }
                            Err(e) => {
                                failed2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                if let Ok(mut v) = errs.lock() {
                                    v.push(format!("Could not save {rel}: {e}"));
                                }
                                if let Ok(mut q) = wout.lock() {
                                    q.push(WriteOutcome::Failed {
                                        root: root.clone(),
                                        rel: rel.clone(),
                                        rev: written_rev,
                                    });
                                }
                                wake();
                            }
                        }
                        continue;
                    }
                    if let Op::SaveSyncBase { path, bytes, failures_before } = &op {
                        let r = if failed2.load(std::sync::atomic::Ordering::SeqCst) > *failures_before {
                            std::fs::remove_file(path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
                        } else {
                            write_atomic(path, bytes)
                        };
                        if let Err(e) = r {
                            eprintln!("tarn: could not save the sync record: {e}");
                        }
                        continue;
                    }
                    if let Op::ListTrash { root } = &op {
                        let entries = list_trash(root);
                        if let Ok(mut q) = tev.lock() {
                            q.push(TrashEvent::Listed { root: root.clone(), entries });
                        }
                        wake();
                        continue;
                    }
                    if let Op::RestoreTrash { root, trash_name } = &op {
                        match restore_from_trash(root, trash_name, &mut trash) {
                            Ok(ev) => {
                                if let Ok(mut q) = tev.lock() {
                                    q.push(ev);
                                }
                                wake();
                            }
                            Err(e) => {
                                failed2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                if let Ok(mut v) = errs.lock() {
                                    v.push(format!("Could not restore {trash_name}: {e}"));
                                }
                                wake();
                            }
                        }
                        continue;
                    }
                    if let Op::DeleteTrashItem { root, trash_name } = &op {
                        match delete_trash_item(root, trash_name, &mut trash) {
                            Ok((entries, backup)) => {
                                if let Ok(mut q) = tev.lock() {
                                    q.push(TrashEvent::ItemDeleted {
                                        root: root.clone(),
                                        trash_name: trash_name.clone(),
                                        entries,
                                        backup,
                                    });
                                }
                                wake();
                            }
                            Err(e) => {
                                failed2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                if let Ok(mut v) = errs.lock() {
                                    v.push(format!("Could not delete {trash_name}: {e}"));
                                }
                                wake();
                            }
                        }
                        continue;
                    }
                    if let Op::PutBackInTrash { root, backup } = &op {
                        match put_back_in_trash(root, backup) {
                            Ok(entries) => {
                                if let Ok(mut q) = tev.lock() {
                                    q.push(TrashEvent::Listed { root: root.clone(), entries });
                                }
                                wake();
                            }
                            Err(e) => {
                                failed2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                if let Ok(mut v) = errs.lock() {
                                    v.push(format!("Could not restore {} to trash: {e}", backup.trash_name));
                                }
                                wake();
                            }
                        }
                        continue;
                    }
                    if let Op::EmptyTrash { root } = &op {
                        match empty_trash_dir(root, &mut trash) {
                            Ok(()) => {
                                if let Ok(mut q) = tev.lock() {
                                    q.push(TrashEvent::Emptied { root: root.clone() });
                                }
                                wake();
                            }
                            Err(e) => {
                                failed2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                if let Ok(mut v) = errs.lock() {
                                    v.push(format!("Could not empty trash: {e}"));
                                }
                                wake();
                            }
                        }
                        continue;
                    }
                    if let Op::PurgeExpiredTrash { root, max_age_secs } = &op {
                        let now_secs = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0, |d| d.as_secs());
                        if let Err(e) = purge_expired_trash(root, *max_age_secs, now_secs) {
                            failed2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            if let Ok(mut v) = errs.lock() {
                                v.push(format!("Could not expire old trash items: {e}"));
                            }
                        }
                        trash.retain(|_, v| v.exists());
                        let entries = list_trash(root);
                        if let Ok(mut q) = tev.lock() {
                            q.push(TrashEvent::Listed { root: root.clone(), entries });
                        }
                        wake();
                        continue;
                    }
                    if let Err(e) = apply(&op, &mut trash) {
                        failed2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let what = match &op {
                            Op::Write { rel, .. } | Op::WriteBytes { rel, .. } | Op::Delete { rel, .. } | Op::DeleteFolder { rel, .. } | Op::Mkdir { rel, .. } => format!("save {rel}"),
                            Op::DeleteBatch { .. } => "move unused attachments to trash".into(),
                            Op::Restore { rel, .. } => format!("put back {rel}"),
                            Op::RestoreBatch { .. } => "put back cleaned attachments".into(),
                            Op::Rename { from, .. } => format!("save {from}"),
                            Op::SaveState(_) => "save settings".into(),
                            Op::Barrier(_)
                            | Op::SaveSyncBase { .. }
                            | Op::ListTrash { .. }
                            | Op::RestoreTrash { .. }
                            | Op::DeleteTrashItem { .. }
                            | Op::PutBackInTrash { .. }
                            | Op::EmptyTrash { .. }
                            | Op::PurgeExpiredTrash { .. } => "save".into(),
                        };
                        if let Ok(mut v) = errs.lock() {
                            v.push(format!("Could not {what}: {e}"));
                        }
                        wake();
                    }
                }
            })
            .ok();
        Writer { tx, errors, trash_events, write_outcomes, waker: waker_slot, failed }
    }

    pub fn set_waker(&self, w: rune::Waker) {
        if let Ok(mut slot) = self.waker.lock() {
            *slot = Some(w);
        }
    }

    pub fn send(&self, op: Op) {
        let _ = self.tx.send(op);
    }
}


impl Writer {
    /// Waits, up to `max`, until every operation sent so far is done.
    pub fn wait(&self, max: std::time::Duration) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.send(Op::Barrier(tx));
        let _ = rx.recv_timeout(max);
    }

    /// A barrier for another thread to wait on.
    pub fn barrier(&self) -> std::sync::mpsc::Receiver<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.send(Op::Barrier(tx));
        rx
    }
}


fn apply(op: &Op, trash: &mut Trash) -> std::io::Result<()> {
    match op {
        Op::Write { root, rel, text, .. } => write_atomic(&root.join(rel), text.as_bytes()),
        Op::Rename { root, from, to } => {
            let dst = root.join(to);
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::rename(root.join(from), dst)
        }
        Op::WriteBytes { root, rel, bytes } => write_atomic(&root.join(rel), bytes),
        Op::Delete { root, rel } => {
            // Move the file to `.trash` inside the folder, so it can come back.
            let src = root.join(rel);
            let dst = trash_file(root, rel)?;
            trash.insert(src, dst);
            Ok(())
        }
        Op::DeleteBatch { root, rels } => trash_files_batch(root, rels, trash),
        Op::DeleteFolder { root, rel } => {
            let src = root.join(rel);
            if !src.is_dir() {
                return Ok(());
            }
            let name = rel.replace('/', " - ");
            let dst = free(&root.join(".trash"), &name, |n| format!("{name} {n}"))?;
            std::fs::rename(&src, &dst)?;
            if let Some(tn) = dst.file_name().map(|n| n.to_string_lossy().into_owned()) {
                record_trash_meta(root, &tn, rel);
            }
            trash.insert(src, dst);
            Ok(())
        }
        Op::Restore { root, rel } => {
            let dst = root.join(rel);
            let Some(src) = trash.remove(&dst) else {
                return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "it is not in .trash"));
            };
            if dst.exists() {
                return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "something else has its name"));
            }
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::rename(&src, dst)?;
            if let Some(tn) = src.file_name().map(|n| n.to_string_lossy().into_owned()) {
                remove_trash_meta(root, &tn);
            }
            Ok(())
        }
        Op::RestoreBatch { root, rels } => restore_files_batch(root, rels, trash),
        Op::Mkdir { root, rel } => std::fs::create_dir_all(root.join(rel)),
        Op::SaveState(p) => crate::store::save(p),
        Op::Barrier(_)
        | Op::SaveSyncBase { .. }
        | Op::ListTrash { .. }
        | Op::RestoreTrash { .. }
        | Op::DeleteTrashItem { .. }
        | Op::PutBackInTrash { .. }
        | Op::EmptyTrash { .. }
        | Op::PurgeExpiredTrash { .. } => Ok(()),
    }
}


/// Writes the sample notes, canvases, and attachments into `root`, replacing files with the same names.
pub fn write_sample(root: &Path) -> std::io::Result<()> {
    for f in crate::sample::FOLDERS {
        std::fs::create_dir_all(root.join(f))?;
    }
    for (rel, bytes) in crate::sample::assets() {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _ = std::fs::remove_file(&p);
        std::fs::write(&p, bytes)?;
    }
    // Files keep the order they were made in (some lists follow it). File times tick in
    // steps of a few milliseconds, so leave a gap between the notes.
    for (rel, text) in crate::sample::files() {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _ = std::fs::remove_file(&p);
        std::fs::write(&p, text)?;
        std::thread::sleep(std::time::Duration::from_millis(6));
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn a_deleted_folder_moves_to_the_trash_with_its_files() {
        let root = std::env::temp_dir().join(format!("tarn-delfolder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for p in ["Drafts/Old/A.md", "Drafts/Old/img.png"] {
            std::fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
            std::fs::write(root.join(p), "x").unwrap();
        }
        let mut trash = Trash::new();
        let mut del = |rel: &str| apply(&Op::DeleteFolder { root: root.clone(), rel: rel.into() }, &mut trash).unwrap();
        del("Drafts/Old");
        assert!(root.join(".trash/Drafts - Old/A.md").is_file());
        assert!(root.join(".trash/Drafts - Old/img.png").is_file(), "files that are not notes move too");
        assert!(!root.join("Drafts/Old").exists());
        // A second folder with the same path gets a number.
        std::fs::create_dir_all(root.join("Drafts/Old")).unwrap();
        del("Drafts/Old");
        assert!(root.join(".trash/Drafts - Old 2").is_dir());
        // A folder that is not on disk is no error.
        del("Missing");
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn a_restore_puts_back_what_the_last_delete_moved() {
        let root = std::env::temp_dir().join(format!("tarn-restore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut trash = Trash::new();
        let mut run = |op: Op| apply(&op, &mut trash);
        let (r, rel) = (root.clone(), String::from("Drafts/A.md"));
        // Two notes of the same name were deleted. The second went to "Drafts - A 2.md".
        for text in ["one", "two"] {
            std::fs::create_dir_all(root.join("Drafts")).unwrap();
            std::fs::write(root.join(&rel), text).unwrap();
            run(Op::Delete { root: r.clone(), rel: rel.clone() }).unwrap();
        }
        std::fs::remove_dir(root.join("Drafts")).unwrap();
        run(Op::Restore { root: r.clone(), rel: rel.clone() }).unwrap();
        assert_eq!(std::fs::read_to_string(root.join(&rel)).unwrap(), "two", "the last delete comes back, folder and all");
        assert!(root.join(".trash/Drafts - A.md").is_file(), "the older one stays in the trash");
        // A restore never replaces a file that took the name, and asks only once.
        run(Op::Delete { root: r.clone(), rel: rel.clone() }).unwrap();
        std::fs::write(root.join(&rel), "new").unwrap();
        assert!(run(Op::Restore { root: r.clone(), rel: rel.clone() }).is_err());
        assert_eq!(std::fs::read_to_string(root.join(&rel)).unwrap(), "new");
        assert!(run(Op::Restore { root: r.clone(), rel: rel.clone() }).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn trash_list_restore_and_empty_round_trip() {
        let root = std::env::temp_dir().join(format!("tarn-trash-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Drafts")).unwrap();
        std::fs::write(root.join("Drafts/Idea.md"), "# Idea\n").unwrap();
        let mut trash = Trash::new();
        apply(&Op::Delete { root: root.clone(), rel: "Drafts/Idea.md".into() }, &mut trash).unwrap();
        let entries = list_trash(&root);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Drafts - Idea.md");
        assert_eq!(entries[0].original_rel, "Drafts/Idea.md");
        assert!(!entries[0].is_dir);

        // Restoring into an empty slot restores the original path; colliding path deduplicates.
        std::fs::write(root.join("Drafts/Idea.md"), "# New\n").unwrap();
        let ev = restore_from_trash(&root, "Drafts - Idea.md", &mut trash).unwrap();
        match ev {
            TrashEvent::Restored { files, entries, .. } => {
                assert_eq!(files.len(), 1);
                assert_eq!(files[0].0, "Drafts/Idea 2.md");
                assert!(entries.is_empty());
            }
            other => panic!("unexpected event: {other:?}"),
        }
        assert_eq!(std::fs::read_to_string(root.join("Drafts/Idea 2.md")).unwrap(), "# Idea\n");

        // Deleting again and emptying trash clears `.trash`.
        apply(&Op::Delete { root: root.clone(), rel: "Drafts/Idea 2.md".into() }, &mut trash).unwrap();
        assert_eq!(list_trash(&root).len(), 1);
        empty_trash_dir(&root, &mut trash).unwrap();
        assert!(list_trash(&root).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn trash_preserves_dash_filenames_and_nested_paths() {
        let root = std::env::temp_dir().join(format!("tarn-trash-dash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Sub")).unwrap();
        std::fs::create_dir_all(root.join("Folder/Sub")).unwrap();
        std::fs::write(root.join("2026 - Plan.md"), "# Root Plan\n").unwrap();
        std::fs::write(root.join("Sub/2026 - Plan.md"), "# Sub Plan\n").unwrap();
        std::fs::write(root.join("Folder/Sub/Note.md"), "# Deep Note\n").unwrap();

        let mut trash = Trash::new();
        apply(&Op::Delete { root: root.clone(), rel: "2026 - Plan.md".into() }, &mut trash).unwrap();
        apply(&Op::Delete { root: root.clone(), rel: "Sub/2026 - Plan.md".into() }, &mut trash).unwrap();
        apply(&Op::Delete { root: root.clone(), rel: "Folder/Sub/Note.md".into() }, &mut trash).unwrap();

        let entries = list_trash(&root);
        assert_eq!(entries.len(), 3, ".meta.json must stay hidden from trash listing");
        let root_e = entries.iter().find(|e| e.original_rel == "2026 - Plan.md").expect("root dash entry");
        let sub_e = entries.iter().find(|e| e.original_rel == "Sub/2026 - Plan.md").expect("nested dash entry");
        let deep_e = entries.iter().find(|e| e.original_rel == "Folder/Sub/Note.md").expect("deep nested entry");

        // Restore root dash note -> stays at root, never creates `2026/Plan.md`.
        let ev1 = restore_from_trash(&root, &root_e.name, &mut trash).unwrap();
        assert!(matches!(ev1, TrashEvent::Restored { ref original_rel, .. } if original_rel == "2026 - Plan.md"));
        assert!(root.join("2026 - Plan.md").is_file());
        assert!(!root.join("2026/Plan.md").exists());

        // Restore nested dash note with collision -> `Sub/2026 - Plan 2.md`.
        std::fs::write(root.join("Sub/2026 - Plan.md"), "# Occupied\n").unwrap();
        let ev2 = restore_from_trash(&root, &sub_e.name, &mut trash).unwrap();
        match ev2 {
            TrashEvent::Restored { original_rel, files, .. } => {
                assert_eq!(original_rel, "Sub/2026 - Plan.md");
                assert_eq!(files[0].0, "Sub/2026 - Plan 2.md");
            }
            other => panic!("unexpected event: {other:?}"),
        }
        assert_eq!(std::fs::read_to_string(root.join("Sub/2026 - Plan 2.md")).unwrap(), "# Sub Plan\n");

        // Restore deep nested note even after its parent folder was removed.
        std::fs::remove_dir_all(root.join("Folder")).unwrap();
        restore_from_trash(&root, &deep_e.name, &mut trash).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("Folder/Sub/Note.md")).unwrap(), "# Deep Note\n");
        assert!(!root.join(".trash/.meta.json").exists(), "empty manifest is removed");

        // Legacy entry without manifest: keep root ' - ' intact if prefix folder does not exist.
        std::fs::write(root.join(".trash/2026 - Legacy.md"), "# Legacy\n").unwrap();
        let legacy = list_trash(&root);
        assert_eq!(legacy[0].original_rel, "2026 - Legacy.md");
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn trash_restore_clears_stale_undo_toast() {
        let root = std::env::temp_dir().join(format!("tarn-trash-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("2026 - Plan.md"), "# Plan\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("2026 - Plan.md", None, tx);
            s.delete_note();
            assert!(s.deleted.is_some(), "delete sets 6s Undo toast");
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(1.0, tx);
            let trash_name = s.trash_entries.first().expect("entry in trash").name.clone();
            s.restore_trash(&trash_name, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(1.5, tx);
            assert!(s.deleted.is_none(), "Trash restore must clear stale Undo toast");
            assert!(s.files().contains_key("2026 - Plan.md"));
        });
        assert!(root.join("2026 - Plan.md").is_file());
        assert!(!root.join("2026/Plan.md").exists());
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn nav_back_and_forward_history() {
        let root = std::env::temp_dir().join(format!("tarn-nav-hist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Alpha.md"), "# Alpha\n").unwrap();
        std::fs::write(root.join("Beta.md"), "# Beta\n").unwrap();
        std::fs::write(root.join("Gamma.md"), "# Gamma\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("Alpha.md", None, tx);
            s.open_file("Beta.md", None, tx);
            s.open_file("Gamma.md", None, tx);
            assert_eq!(s.active.as_deref(), Some("Gamma.md"));
            assert_eq!(s.nav_back, vec!["Alpha.md", "Beta.md"]);
            assert!(s.nav_fwd.is_empty());

            s.nav_back(tx);
            assert_eq!(s.active.as_deref(), Some("Beta.md"));
            assert_eq!(s.nav_fwd, vec!["Gamma.md"]);

            s.nav_back(tx);
            assert_eq!(s.active.as_deref(), Some("Alpha.md"));
            assert_eq!(s.nav_fwd, vec!["Gamma.md", "Beta.md"]);

            s.nav_forward(tx);
            assert_eq!(s.active.as_deref(), Some("Beta.md"));

            // Navigating to a fresh note clears forward history.
            s.open_file("Alpha.md", None, tx);
            assert!(s.nav_fwd.is_empty());
        });
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn trash_per_item_delete_and_multi_restore_stays_open() {
        let root = std::env::temp_dir().join(format!("tarn-trash-c45-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("One.md"), "# First Heading\nBody preview line.\n").unwrap();
        std::fs::write(root.join("Two.md"), "# Second Heading\nAnother preview.\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("One.md", None, tx);
            s.delete_note();
            s.open_file("Two.md", None, tx);
            s.delete_note();
            s.open_trash(tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(1.0, tx);
            assert_eq!(s.trash_entries.len(), 2);
            let one = s.trash_entries.iter().find(|e| e.original_rel == "One.md").expect("One in trash");
            assert!(one.snippet.contains("First Heading"), "snippet: {:?}", one.snippet);
            assert!(one.deleted_at > 0);
            let one_name = one.name.clone();
            s.restore_trash(&one_name, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(1.5, tx);
            assert!(s.files().contains_key("One.md"));
            assert_eq!(s.trash_entries.len(), 1);
            assert!(matches!(s.layer(), Some(crate::layer::Layer::Trash(_))), "modal stays open while items remain");

            // 2-click per-item permanent delete of Two.md.
            let two_name = s.trash_entries[0].name.clone();
            s.delete_trash_item_press(&two_name, tx);
            assert!(matches!(s.layer(), Some(crate::layer::Layer::Trash(m)) if m.armed_delete.as_deref() == Some(two_name.as_str())));
            s.delete_trash_item_press(&two_name, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(2.0, tx);
            assert!(s.trash_entries.is_empty());
        });
        assert!(!root.join(".trash/.meta.json").exists(), "manifest cleaned up after last item deleted");
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn keep_conflict_version_supports_full_undo_recovery() {
        let root = std::env::temp_dir().join(format!("tarn-conflict-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Beta.md"), "# Original Beta\nOriginal body.\n").unwrap();
        std::fs::write(root.join("Beta (conflict Laptop).md"), "# Laptop Beta\nConflict body.\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("Beta (conflict Laptop).md", None, tx);
            s.keep_conflict_version("Beta (conflict Laptop).md", "Beta.md", tx);
            assert_eq!(s.note_text("Beta.md"), Some("# Laptop Beta\nConflict body.\n"));
            assert!(!s.files().contains_key("Beta (conflict Laptop).md"));
            assert!(s.deleted.is_some(), "Undo toast must remain active after Keep this version");
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        assert_eq!(std::fs::read_to_string(root.join("Beta.md")).unwrap(), "# Laptop Beta\nConflict body.\n");
        assert!(!root.join("Beta (conflict Laptop).md").exists());

        rt.update(|s, tx| {
            s.undo_delete(tx);
            assert_eq!(s.note_text("Beta.md"), Some("# Original Beta\nOriginal body.\n"));
            assert_eq!(s.note_text("Beta (conflict Laptop).md"), Some("# Laptop Beta\nConflict body.\n"));
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        assert_eq!(std::fs::read_to_string(root.join("Beta.md")).unwrap(), "# Original Beta\nOriginal body.\n");
        assert_eq!(std::fs::read_to_string(root.join("Beta (conflict Laptop).md")).unwrap(), "# Laptop Beta\nConflict body.\n");
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn trash_records_true_deletion_timestamp_and_reads_legacy_meta() {
        let root = std::env::temp_dir().join(format!("tarn-trash-ts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Drafts")).unwrap();
        std::fs::write(root.join("Drafts/Old.md"), "# Old\n").unwrap();

        let before = now_ns_epoch();
        let mut trash = Trash::new();
        apply(&Op::Delete { root: root.clone(), rel: "Drafts/Old.md".into() }, &mut trash).unwrap();
        let after = now_ns_epoch();

        let entries = list_trash(&root);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].original_rel, "Drafts/Old.md");
        assert!(entries[0].deleted_at >= before as u128 && entries[0].deleted_at <= after as u128, "true deletion timestamp must be recorded in .meta.json");

        // Legacy string-only .meta.json entries remain readable alongside new object entries.
        std::fs::write(root.join(".trash/Legacy.md"), "# Legacy\n").unwrap();
        std::fs::write(root.join(".trash/.meta.json"), r#"{"Legacy.md":"Archive/Legacy.md"}"#).unwrap();
        let meta = read_trash_meta(&root);
        assert_eq!(original_rel_from_trash(&root, &meta, "Legacy.md"), "Archive/Legacy.md");
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn dirty_open_tab_surfaces_conflict_banner_instead_of_clobbering_mcp_edit() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-dirty-conflict-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("notes");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Notes.md"), "# Notes\nInitial line.\n").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("Notes.md", None, tx);
            // User edits the note locally so it becomes dirty with autosave pending at t + 0.5.
            s.set_text("Notes.md", "# Notes\nUser local edit.\n".into());
            assert!(s.disk_sync.is_dirty("Notes.md"));
        });

        // Before the 0.5s autosave fires, an MCP agent updates Notes.md on disk.
        let mut m = crate::store::Mcp::default();
        m.access = "write".into();
        m.confirm = false;
        m.tools.insert("update_note".into(), true);
        let ctx = crate::mcp::Ctx { root: root.clone(), mcp: m, update_links: true };
        let read_res = crate::mcp::handle(
            &ctx,
            &serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"read_note","arguments":{"path":"Notes.md"}}}),
        )
        .unwrap();
        let disk_rev = read_res["result"]["structuredContent"]["rev"].as_str().unwrap().to_string();
        let upd_res = crate::mcp::handle(
            &ctx,
            &serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"update_note","arguments":{"path":"Notes.md","content":"# Notes\nAgent edit on disk.\n","mode":"replace","expect_rev":disk_rev}}}),
        )
        .unwrap();
        assert!(upd_res["result"].get("isError").is_none(), "{upd_res}");

        // Now Tarn's 0.5s autosave fires BEFORE the 1.5s watcher has even polled.
        rt.update(|s, tx| {
            s.poll(1.0, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        // The Writer thread must refuse to overwrite the agent's edit and report a WriteConflict.
        assert_eq!(std::fs::read_to_string(root.join("Notes.md")).unwrap(), "# Notes\nAgent edit on disk.\n", "autosave must not clobber agent edit");

        rt.update(|s, tx| {
            assert!(s.poll(1.1, tx), "poll picks up WriteConflict");
            assert_eq!(
                s.disk_sync.conflict("Notes.md"),
                Some(&crate::app::ExternalConflict::Modified { disk_text: "# Notes\nAgent edit on disk.\n".into() }),
            );
            assert!(s.disk_sync.is_dirty("Notes.md"));
            // Further local edits while conflicted must stay paused and never clobber disk.
            s.set_text("Notes.md", "# Notes\nUser local edit 2.\n".into());
            s.poll(2.0, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        assert_eq!(std::fs::read_to_string(root.join("Notes.md")).unwrap(), "# Notes\nAgent edit on disk.\n", "autosave remains paused while conflict is unresolved");

        // Render UI and verify conflict banner + diff view mount cleanly.
        rt.frame(1.0 / 60.0);
        assert!(rt.find("conflict-banner").is_some(), "external conflict banner must render");
        assert!(rt.find("conflict-use-disk").is_some(), "Use disk button must render");
        assert!(rt.find("conflict-keep-mine").is_some(), "Keep mine button must render");
        assert!(rt.find("conflict-diff").is_some(), "Compare button must render");

        rt.update(|s, _| s.toggle_conflict_diff());
        rt.frame(1.0 / 60.0);
        assert!(rt.find("conflict-diff-view").is_some(), "inline diff view must render when toggled");

        // Choosing "Use disk" loads the agent's version and clears the conflict banner.
        rt.update(|s, tx| s.resolve_external_use_disk("Notes.md", tx));
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.disk_sync.has_any_conflict());
        assert!(!rt.state.disk_sync.is_dirty("Notes.md"));
        assert_eq!(rt.state.note_text("Notes.md"), Some("# Notes\nAgent edit on disk.\n"));
        assert!(rt.find("conflict-banner").is_none());

        // Now test "Keep mine" after a second dirty-tab conflict.
        rt.update(|s, _| s.set_text("Notes.md", "# Notes\nUser final edit.\n".into()));
        std::fs::write(root.join("Notes.md"), "# Notes\nAgent second edit.\n").unwrap();
        rt.update(|s, tx| {
            s.poll(3.0, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(3.1, tx);
            assert!(s.disk_sync.has_conflict("Notes.md"));
            s.resolve_external_keep_mine("Notes.md", tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        assert_eq!(std::fs::read_to_string(root.join("Notes.md")).unwrap(), "# Notes\nUser final edit.\n");
        assert!(!rt.state.disk_sync.has_any_conflict());

        // Test external deletion while dirty -> pauses autosave, Close tab resolves cleanly.
        rt.update(|s, _| s.set_text("Notes.md", "# Notes\nUnsaved before external delete.\n".into()));
        std::fs::remove_file(root.join("Notes.md")).unwrap();
        rt.update(|s, tx| {
            s.poll(4.0, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(4.1, tx);
            assert_eq!(s.disk_sync.conflict("Notes.md"), Some(&crate::app::ExternalConflict::Deleted));
        });
        assert!(!root.join("Notes.md").exists(), "autosave must not resurrect deleted file without user choice");
        rt.frame(1.0 / 60.0);
        assert!(rt.find("conflict-discard-local").is_some(), "Close tab button must render on external delete");
        rt.update(|s, tx| s.resolve_external_accept_delete("Notes.md", tx));
        assert!(!rt.state.disk_sync.has_any_conflict());
        assert!(!rt.state.files().contains_key("Notes.md"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn continuous_typing_across_autosave_and_watcher_echo_never_shows_conflict_banner() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-autosave-echo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("notes");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Draft.md"), "# Draft\nStart.\n").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let mut app = crate::app::init();
        app.watch_every = std::time::Duration::from_millis(60);
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("Draft.md", None, tx);
            // Edit 1 -> autosave due at 0.5
            s.set_text("Draft.md", "# Draft\nEdit 1.\n".into());
            s.poll(1.0, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        // Edit 2 arrives BEFORE the watcher delivers the echo of Edit 1.
        rt.update(|s, tx| {
            s.poll(1.1, tx);
            s.set_text("Draft.md", "# Draft\nEdit 1 and Edit 2.\n".into());
        });
        // Simulate the watcher delivering Tarn's own autosave ("Edit 1.") while Edit 2 is dirty.
        if let Some(w) = &rt.state.watcher {
            w.inbox.lock().unwrap().changed.push(("Draft.md".into(), "# Draft\nEdit 1.\n".into()));
        }
        rt.update(|s, tx| {
            s.poll(1.2, tx);
            assert!(!s.disk_sync.has_conflict("Draft.md"), "watcher echo of own autosave must NOT trigger conflict");
            assert!(s.disk_sync.is_dirty("Draft.md"), "Edit 2 stays dirty");
            // Next autosave persists Edit 2 cleanly.
            s.poll(2.0, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(2.1, tx);
            assert!(!s.disk_sync.has_conflict("Draft.md"));
            assert!(!s.disk_sync.is_dirty("Draft.md"));
        });
        assert_eq!(std::fs::read_to_string(root.join("Draft.md")).unwrap(), "# Draft\nEdit 1 and Edit 2.\n");
        rt.frame(1.0 / 60.0);
        assert!(rt.find("conflict-banner").is_none(), "conflict banner must never appear during normal typing");

        let _ = std::fs::remove_dir_all(&dir);
    }


    #[test]
    fn scan_trash_notes_reconstructs_nested_and_duplicate_paths() {
        let root = std::env::temp_dir().join(format!("tarn-scan-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Docs")).unwrap();
        std::fs::create_dir_all(root.join("Archive/Sub")).unwrap();
        std::fs::write(root.join("Docs/Plan.md"), "![v1](../attachments/v1.png)\n").unwrap();

        let mut trash = Trash::new();
        apply(&Op::Delete { root: root.clone(), rel: "Docs/Plan.md".into() }, &mut trash).unwrap();
        std::fs::write(root.join("Docs/Plan.md"), "![v2](../attachments/v2.png)\n").unwrap();
        apply(&Op::Delete { root: root.clone(), rel: "Docs/Plan.md".into() }, &mut trash).unwrap();
        std::fs::write(root.join("Archive/Sub/Deep.md"), "![deep](../../attachments/deep.png)\n").unwrap();
        apply(&Op::DeleteFolder { root: root.clone(), rel: "Archive".into() }, &mut trash).unwrap();
        // Non-UTF-8 file inside .trash must be skipped cleanly without panicking.
        std::fs::write(root.join(".trash/corrupt.md"), [0xFFu8, 0xFE, 0x00]).unwrap();

        let scanned = scan_trash_notes(&root);
        assert!(scanned.iter().any(|(p, t)| p == "Docs/Plan.md" && t.contains("v1.png")), "v1 trashed copy preserved: {scanned:?}");
        assert!(scanned.iter().any(|(p, t)| p == "Docs/Plan.md" && t.contains("v2.png")), "v2 trashed copy preserved: {scanned:?}");
        assert!(scanned.iter().any(|(p, t)| p == "Archive/Sub/Deep.md" && t.contains("deep.png")), "nested trashed folder note preserved: {scanned:?}");
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn delete_batch_and_restore_batch_round_trip_with_meta() {
        let root = std::env::temp_dir().join(format!("tarn-batch-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("attachments")).unwrap();
        std::fs::write(root.join("attachments/a.png"), b"png-a").unwrap();
        std::fs::write(root.join("attachments/b.pdf"), b"pdf-b").unwrap();

        let mut trash = Trash::new();
        let rels = vec![
            "attachments/a.png".to_string(),
            "attachments/b.pdf".to_string(),
            "attachments/missing.png".to_string(),
        ];
        apply(&Op::DeleteBatch { root: root.clone(), rels: rels.clone() }, &mut trash).unwrap();
        assert!(!root.join("attachments/a.png").exists());
        assert!(!root.join("attachments/b.pdf").exists());
        let listed = list_trash(&root);
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().any(|e| e.original_rel == "attachments/a.png"));
        assert!(listed.iter().any(|e| e.original_rel == "attachments/b.pdf"));

        apply(&Op::RestoreBatch { root: root.clone(), rels }, &mut trash).unwrap();
        assert_eq!(std::fs::read(root.join("attachments/a.png")).unwrap(), b"png-a");
        assert_eq!(std::fs::read(root.join("attachments/b.pdf")).unwrap(), b"pdf-b");
        assert!(list_trash(&root).is_empty());
        assert!(!root.join(".trash/.meta.json").exists(), "empty manifest cleaned up");
        let _ = std::fs::remove_dir_all(&root);
    }


    #[test]
    fn writer_purge_expired_trash_and_non_destructive_sample_restore() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let work = std::env::temp_dir().join(format!("tarn-eng05-flow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        let home = work.join("home");
        let docs = home.join("Documents");
        let vault_root = work.join("vault");
        std::fs::create_dir_all(docs.join(crate::sample::NAME)).unwrap();
        std::fs::create_dir_all(vault_root.join(".trash")).unwrap();
        std::fs::write(docs.join(crate::sample::NAME).join("Welcome.md"), "# User edited Field Notes\nKeep this!\n").unwrap();
        std::fs::write(vault_root.join("Home.md"), "# Home\n").unwrap();
        std::fs::write(vault_root.join(".trash/Old.md"), "# Old\n").unwrap();
        std::fs::write(vault_root.join(".trash/New.md"), "# New\n").unwrap();
        let mut meta = BTreeMap::new();
        meta.insert("Old.md".into(), TrashMetaEntry::Full { orig: "Old.md".into(), deleted_at: 1_000_000_000 });
        meta.insert("New.md".into(), TrashMetaEntry::Full { orig: "New.md".into(), deleted_at: now_ns_epoch() });
        write_trash_meta(&vault_root, &meta);

        let prev_home = std::env::var_os("HOME");
        let prev_cfg = std::env::var_os("XDG_CONFIG_HOME");
        let prev_data = std::env::var_os("XDG_DATA_HOME");
        // SAFETY: guarded by ENV lock.
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
            std::env::set_var("XDG_DATA_HOME", home.join(".local/share"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(vault_root.clone(), tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(0.5, tx);
            assert_eq!(s.trash_entries.len(), 2, "default Off preserves both trashed notes");
            s.set_trash_expiry_days(7);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(1.0, tx);
            assert_eq!(s.trash_entries.len(), 1, "enabling 7d expiry purges Old.md");
            assert_eq!(s.trash_entries[0].original_rel, "New.md");
            assert!(!vault_root.join(".trash/Old.md").exists());
            assert!(vault_root.join(".trash/New.md").is_file());

            // Non-destructive sample restore: creates Field Notes (sample), then (sample 2).
            s.reset_sample(tx);
            assert_eq!(s.vault.as_ref().unwrap().path, docs.join("Field Notes (sample)"));
            s.reset_sample(tx);
            assert_eq!(s.vault.as_ref().unwrap().path, docs.join("Field Notes (sample 2)"));
        });
        assert_eq!(
            std::fs::read_to_string(docs.join(crate::sample::NAME).join("Welcome.md")).unwrap(),
            "# User edited Field Notes\nKeep this!\n",
            "existing Field Notes edits must never be overwritten",
        );
        assert!(docs.join("Field Notes (sample)/Welcome.md").is_file());
        assert!(docs.join("Field Notes (sample 2)/Welcome.md").is_file());

        unsafe {
            match prev_home { Some(v) => std::env::set_var("HOME", v), None => std::env::remove_var("HOME") }
            match prev_cfg { Some(v) => std::env::set_var("XDG_CONFIG_HOME", v), None => std::env::remove_var("XDG_CONFIG_HOME") }
            match prev_data { Some(v) => std::env::set_var("XDG_DATA_HOME", v), None => std::env::remove_var("XDG_DATA_HOME") }
        }
        let _ = std::fs::remove_dir_all(&work);
    }


    /// P-MOT-05: Trash Restore and per-item Delete each insert an in-place `4 s` inline draining
    /// `UndoRow` in `Layer::Trash` whose Undo action cleanly reverses the restore or puts the
    /// deleted entry back into `.trash/`.
    #[test]
    fn trash_inline_undo_reverses_restore_and_permanent_delete() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-trash-inline-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("notes");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("One.md"), "# One\nBody one.\n").unwrap();
        std::fs::write(root.join("Two.md"), "# Two\nBody two.\n").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(root.clone(), tx);
            s.open_file("One.md", None, tx);
            s.delete_note();
            s.open_file("Two.md", None, tx);
            s.delete_note();
            s.open_trash(tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));

        // 1. Restore One.md -> inline UndoRow appears in slot -> Undo moves One.md back to .trash/
        rt.update(|s, tx| {
            s.poll(1.0, tx);
            let one_name = s.trash_entries.iter().find(|e| e.original_rel == "One.md").unwrap().name.clone();
            s.restore_trash(&one_name, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        let mut restore_undo_id = 0u64;
        rt.update(|s, tx| {
            s.poll(1.2, tx);
            assert!(s.files().contains_key("One.md"));
            let Some(crate::layer::Layer::Trash(m)) = s.layer() else { panic!("Trash modal should remain open") };
            assert_eq!(m.undo_rows.len(), 1);
            restore_undo_id = m.undo_rows[0].id;
            s.undo_trash_row(restore_undo_id, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(1.4, tx);
            assert!(!s.files().contains_key("One.md"), "Undo on Trash Restore should move One.md back to .trash");
            assert_eq!(s.trash_entries.len(), 2, "Both One.md and Two.md should be back in .trash");
        });

        // 2. Permanently delete Two.md (2-step arm) -> inline UndoRow appears -> Undo puts Two.md back in .trash/
        rt.update(|s, tx| {
            let two_name = s.trash_entries.iter().find(|e| e.original_rel == "Two.md").unwrap().name.clone();
            s.delete_trash_item_press(&two_name, tx);
            s.delete_trash_item_press(&two_name, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(1.6, tx);
            assert_eq!(s.trash_entries.len(), 1);
            let Some(crate::layer::Layer::Trash(m)) = s.layer() else { panic!("Trash modal should stay open") };
            assert_eq!(m.undo_rows.len(), 1, "Permanent delete should insert an inline UndoRow");
            let del_undo_id = m.undo_rows[0].id;
            s.undo_trash_row(del_undo_id, tx);
        });
        rt.state.writer.wait(std::time::Duration::from_secs(2));
        rt.update(|s, tx| {
            s.poll(1.8, tx);
            assert_eq!(s.trash_entries.len(), 2, "Undo on Trash Delete should recreate Two.md in .trash");
            assert!(s.trash_entries.iter().any(|e| e.original_rel == "Two.md"));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }


    /// P-SIDE-04: Welcome screen caches detected vaults on visit, hides the section when empty,
    /// renders canonical `choice_card` rows with source badge and reassurance subtitle when found,
    /// opens them in place on click without modifying Markdown files, and updates when forgotten.
    #[test]
    fn welcome_detected_vaults_render_and_open_in_place() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let work = std::env::temp_dir().join(format!("tarn-wel-detect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        let home = work.join("home");
        let cfg = home.join(".config");
        let data = home.join(".local/share");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::create_dir_all(&data).unwrap();

        let prev_home = std::env::var_os("HOME");
        let prev_cfg = std::env::var_os("XDG_CONFIG_HOME");
        let prev_data = std::env::var_os("XDG_DATA_HOME");
        let prev_state = std::env::var_os("TARN_STATE");
        // SAFETY: guarded by `scroll_tests::ENV`.
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::set_var("XDG_CONFIG_HOME", &cfg);
            std::env::set_var("XDG_DATA_HOME", &data);
            std::env::set_var("TARN_STATE", work.join("state.json"));
        }

        let settle = |rt: &mut rune::Runtime<crate::app::App>| {
            for _ in 0..20 {
                rt.frame(1.0 / 60.0);
            }
        };

        // 1. Empty home: no detected-vaults section rendered on Welcome.
        let mut rt = rune::Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| s.go_welcome(tx));
        settle(&mut rt);
        assert!(rt.state.detected_vaults.is_empty());
        assert!(rt.find("detected-vaults").is_none(), "no detected section when nothing exists");

        // 2. Add an Obsidian vault and a Logseq graph under isolated HOME.
        let obs_dir = home.join("ObsidianVault");
        let ls_dir = home.join("LogseqGraph");
        std::fs::create_dir_all(&obs_dir).unwrap();
        std::fs::create_dir_all(&ls_dir).unwrap();
        let obs_note = "# Obsidian Note\nKept untouched.\n";
        std::fs::write(obs_dir.join("Welcome.md"), obs_note).unwrap();
        std::fs::write(ls_dir.join("Daily.md"), "# Daily\nLogseq entry.\n").unwrap();

        std::fs::create_dir_all(cfg.join("obsidian")).unwrap();
        std::fs::write(
            cfg.join("obsidian/obsidian.json"),
            serde_json::json!({ "vaults": { "v1": { "path": obs_dir.to_string_lossy(), "open": true, "ts": 100 } } }).to_string(),
        )
        .unwrap();
        std::fs::create_dir_all(home.join(".logseq/graphs")).unwrap();
        std::fs::write(
            home.join(".logseq/graphs/logseq_local_~%2FLogseqGraph.transit"),
            "",
        )
        .unwrap();

        rt.update(|s, tx| s.go_welcome(tx));
        settle(&mut rt);
        assert_eq!(rt.state.detected_vaults.len(), 2);
        let els = rt.elements();
        assert!(els.iter().any(|e| e.key.as_deref() == Some("detected-vaults")));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("detected-0") && e.focusable));
        assert!(els.iter().any(|e| e.key.as_deref() == Some("detected-1") && e.focusable));
        assert!(els.iter().any(|e| e.text.as_deref() == Some("Open in place — keeps plain Markdown untouched")));

        // 3. Click `detected-0`: opens ObsidianVault in place without modifying files.
        let (x, y) = rt.find("detected-0").expect("detected-0");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(rt.state.screen, crate::app::Screen::Vault);
        assert_eq!(rt.state.vault.as_ref().unwrap().name, "ObsidianVault");
        assert!(rt.state.files().contains_key("Welcome.md"));
        assert_eq!(std::fs::read_to_string(obs_dir.join("Welcome.md")).unwrap(), obs_note);
        assert_eq!(std::fs::read_dir(&obs_dir).unwrap().count(), 1, "no metadata written into ObsidianVault");

        // 4. Return to Welcome: ObsidianVault is now in recents and excluded from detected_vaults.
        rt.update(|s, tx| s.go_welcome(tx));
        settle(&mut rt);
        assert_eq!(rt.state.detected_vaults.len(), 1);
        assert_eq!(rt.state.detected_vaults[0].name, "LogseqGraph");

        // 5. Forget ObsidianVault: it reappears in detected_vaults.
        rt.update(|s, tx| s.forget_vault(&obs_dir, tx));
        settle(&mut rt);
        assert_eq!(rt.state.detected_vaults.len(), 2);

        unsafe {
            match prev_home { Some(v) => std::env::set_var("HOME", v), None => std::env::remove_var("HOME") }
            match prev_cfg { Some(v) => std::env::set_var("XDG_CONFIG_HOME", v), None => std::env::remove_var("XDG_CONFIG_HOME") }
            match prev_data { Some(v) => std::env::set_var("XDG_DATA_HOME", v), None => std::env::remove_var("XDG_DATA_HOME") }
            match prev_state { Some(v) => std::env::set_var("TARN_STATE", v), None => std::env::remove_var("TARN_STATE") }
        }
        let _ = std::fs::remove_dir_all(&work);
    }

}
