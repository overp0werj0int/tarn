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
