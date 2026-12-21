//! Pure per-note disk synchronization and external-conflict state machine.
//!
//! Decouples autosave scheduling, in-flight `Writer` FIFO operations, and asynchronous `Watcher`
//! filesystem polls so Tarn's own writes (including delayed or out-of-order watcher echoes while
//! the user keeps typing) NEVER trigger false "Changed on disk" conflicts or revert newer local
//! edits, while genuine external edits or deletions on dirty notes always pause autosave and
//! surface a conflict.

use std::collections::{BTreeSet, HashMap, VecDeque};

use crate::vault::content_rev;

/// Maximum number of unconsumed self-written revs retained per note for watcher echo suppression.
const MAX_OWN_REVS: usize = 32;

/// An external on-disk change detected while a note had unsaved local edits in Tarn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalConflict {
    Modified { disk_text: String },
    Deleted,
}

/// A checked write operation planned by [`DiskSyncTracker::prepare_flush`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedWrite {
    pub rel: String,
    pub expect_rev: Option<String>,
    pub written_rev: String,
}

/// Action the host app should take after [`DiskSyncTracker::on_watcher_changed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatcherChangeAction {
    /// Watcher delivered an echo of Tarn's own write or matching text; ignore it.
    Ignore { conflict_cleared: bool },
    /// Note was clean and changed externally on disk; ingest `text` into the vault/editor.
    IngestExternal { text: String },
    /// Note had unsaved local edits or in-flight writes and changed externally; autosave paused.
    Conflict,
}

/// Action the host app should take after [`DiskSyncTracker::on_watcher_removed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatcherRemoveAction {
    /// Note had unsaved local edits or in-flight writes and was deleted externally; autosave paused.
    Conflict,
    /// Note was clean and deleted externally; remove it from the open vault and tabs.
    RemoveNote,
}

/// Result of [`DiskSyncTracker::on_write_conflict`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteConflictEffect {
    /// Local and on-disk text already agree; any prior conflict was cleared.
    Cleared,
    /// Unchanged (no conflict transition).
    Unchanged,
    /// Genuine external conflict detected; autosave paused and banner should show.
    Conflicted,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct NoteState {
    dirty: bool,
    /// Last rev confirmed to exist on disk (from load, external ingest, or `Writer` ack).
    confirmed_rev: Option<String>,
    /// FIFO queue of writes dispatched to the background `Writer` thread awaiting acknowledgement.
    /// Each entry is `(expect_rev, written_rev)`.
    in_flight: VecDeque<(Option<String>, String)>,
    /// FIFO queue of self-written revs not yet superseded by a `Watcher` observation.
    just_written: VecDeque<String>,
    /// Active unresolved conflict pausing autosave for this note.
    conflict: Option<ExternalConflict>,
}

impl NoteState {
    fn record_just_written(&mut self, rev: String) {
        if self.just_written.back().is_some_and(|last| last == &rev) {
            return;
        }
        self.just_written.push_back(rev);
        while self.just_written.len() > MAX_OWN_REVS {
            self.just_written.pop_front();
        }
    }

    /// Consumes `rev` (and any older self-writes superseded by it) if `rev` is in `just_written`.
    fn consume_just_written(&mut self, rev: &str) -> bool {
        if let Some(pos) = self.just_written.iter().position(|r| r == rev) {
            for _ in 0..=pos {
                self.just_written.pop_front();
            }
            true
        } else {
            false
        }
    }

    fn has_in_flight_target(&self, rev: &str) -> bool {
        self.in_flight.iter().any(|(_, target)| target == rev)
    }

    fn expected_disk_rev_for_next_write(&self) -> Option<String> {
        self.in_flight
            .back()
            .map(|(_, target)| target.clone())
            .or_else(|| self.confirmed_rev.clone())
    }

    fn pop_in_flight_matching(&mut self, rev: &str) {
        if let Some(pos) = self.in_flight.iter().position(|(_, target)| target == rev) {
            self.in_flight.remove(pos);
        } else {
            self.in_flight.pop_front();
        }
    }
}

/// Vault-wide per-note disk sync state machine.
#[derive(Clone, Debug, Default)]
pub struct DiskSyncTracker {
    notes: HashMap<String, NoteState>,
}

impl DiskSyncTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets all tracked notes from an initial vault load (`rel -> normalized_text`).
    pub fn reset_from_vault<'a>(&mut self, files: impl IntoIterator<Item = (&'a String, &'a String)>) {
        self.notes.clear();
        for (rel, text) in files {
            let rev = content_rev(text);
            self.notes.insert(
                rel.clone(),
                NoteState {
                    dirty: false,
                    confirmed_rev: Some(rev),
                    in_flight: VecDeque::new(),
                    just_written: VecDeque::new(),
                    conflict: None,
                },
            );
        }
    }

    /// Seeds or refreshes a single note known to match `text` on disk (e.g., trash restore,
    /// undo-delete, or external ingestion).
    pub fn seed_from_disk(&mut self, rel: &str, text: &str) {
        let rev = content_rev(text);
        self.notes.insert(
            rel.to_string(),
            NoteState {
                dirty: false,
                confirmed_rev: Some(rev),
                in_flight: VecDeque::new(),
                just_written: VecDeque::new(),
                conflict: None,
            },
        );
    }

    /// Marks `rel` as having unsaved local edits.
    pub fn mark_dirty(&mut self, rel: &str) {
        self.notes.entry(rel.to_string()).or_default().dirty = true;
    }

    /// Clears the dirty flag on `rel` without changing disk rev or conflict state.
    pub fn clear_dirty(&mut self, rel: &str) {
        if let Some(st) = self.notes.get_mut(rel) {
            st.dirty = false;
        }
    }

    pub fn is_dirty(&self, rel: &str) -> bool {
        self.notes.get(rel).is_some_and(|st| st.dirty)
    }

    pub fn has_any_dirty(&self) -> bool {
        self.notes.values().any(|st| st.dirty)
    }

    pub fn dirty_paths(&self) -> BTreeSet<String> {
        self.notes
            .iter()
            .filter_map(|(rel, st)| st.dirty.then(|| rel.clone()))
            .collect()
    }

    pub fn conflict(&self, rel: &str) -> Option<&ExternalConflict> {
        self.notes.get(rel).and_then(|st| st.conflict.as_ref())
    }

    pub fn has_conflict(&self, rel: &str) -> bool {
        self.conflict(rel).is_some()
    }

    pub fn has_any_conflict(&self) -> bool {
        self.notes.values().any(|st| st.conflict.is_some())
    }

    #[allow(dead_code)]
    pub fn confirmed_rev(&self, rel: &str) -> Option<&str> {
        self.notes.get(rel).and_then(|st| st.confirmed_rev.as_deref())
    }

    /// Plans checked `Op::Write` operations for every dirty note that is not paused by a conflict.
    ///
    /// Notes whose current text already matches the latest confirmed or in-flight rev are cleared
    /// without emitting a redundant disk write.
    pub fn prepare_flush<'a, F>(&mut self, mut get_text: F) -> Vec<PlannedWrite>
    where
        F: FnMut(&str) -> Option<&'a str>,
    {
        let dirty_rels: Vec<String> = self
            .notes
            .iter()
            .filter_map(|(rel, st)| (st.dirty && st.conflict.is_none()).then(|| rel.clone()))
            .collect();
        let mut out = Vec::with_capacity(dirty_rels.len());
        for rel in dirty_rels {
            let Some(text) = get_text(&rel) else {
                if let Some(st) = self.notes.get_mut(&rel) {
                    st.dirty = false;
                }
                continue;
            };
            let next_rev = content_rev(text);
            let st = self.notes.entry(rel.clone()).or_default();
            let expect_rev = st.expected_disk_rev_for_next_write();
            st.dirty = false;
            if expect_rev.as_deref() == Some(next_rev.as_str()) {
                continue;
            }
            st.in_flight.push_back((expect_rev.clone(), next_rev.clone()));
            out.push(PlannedWrite { rel, expect_rev, written_rev: next_rev });
        }
        out
    }

    /// Records an unconditional write sent to `Writer` (`expect_rev: None`), such as `Keep mine`,
    /// sync apply, or undo-overwrite.
    pub fn record_unconditional_write(&mut self, rel: &str, text: &str) {
        let rev = content_rev(text);
        let st = self.notes.entry(rel.to_string()).or_default();
        st.dirty = false;
        st.conflict = None;
        st.in_flight.push_back((None, rev));
    }

    /// Background `Writer` confirmed that `written_rev` was written atomically to disk.
    pub fn on_write_ok(&mut self, rel: &str, written_rev: &str) {
        let st = self.notes.entry(rel.to_string()).or_default();
        st.pop_in_flight_matching(written_rev);
        st.confirmed_rev = Some(written_rev.to_string());
        st.record_just_written(written_rev.to_string());
    }

    /// Background `Writer` encountered a non-conflict I/O error; keep the note dirty without
    /// advancing `confirmed_rev`.
    pub fn on_write_failed(&mut self, rel: &str, written_rev: &str) {
        if let Some(st) = self.notes.get_mut(rel) {
            st.pop_in_flight_matching(written_rev);
            st.dirty = true;
        }
    }

    /// Background `Writer` refused a checked write because the file on disk did not match
    /// `expect_rev`.
    pub fn on_write_conflict(
        &mut self,
        rel: &str,
        attempted_rev: &str,
        disk_text: Option<String>,
        local_text: Option<&str>,
    ) -> WriteConflictEffect {
        let st = self.notes.entry(rel.to_string()).or_default();
        st.pop_in_flight_matching(attempted_rev);
        st.just_written.clear();
        match disk_text {
            Some(disk_text) => {
                let rev = content_rev(&disk_text);
                st.confirmed_rev = Some(rev);
                if local_text == Some(disk_text.as_str()) {
                    let had = st.conflict.take().is_some();
                    if st.in_flight.is_empty() {
                        st.dirty = false;
                    }
                    if had { WriteConflictEffect::Cleared } else { WriteConflictEffect::Unchanged }
                } else {
                    st.dirty = true;
                    st.conflict = Some(ExternalConflict::Modified { disk_text });
                    WriteConflictEffect::Conflicted
                }
            }
            None => {
                st.confirmed_rev = None;
                st.dirty = true;
                st.conflict = Some(ExternalConflict::Deleted);
                WriteConflictEffect::Conflicted
            }
        }
    }

    /// Processes a file-change observation from the polling `Watcher`.
    pub fn on_watcher_changed(
        &mut self,
        rel: &str,
        disk_text: String,
        local_text: Option<&str>,
    ) -> WatcherChangeAction {
        let rev = content_rev(&disk_text);

        // 1. Disk matches our exact current in-memory text: ignore (and clear any conflict if an
        //    external change brought disk back to match our local buffer). Never rewind
        //    `confirmed_rev` backward on a delayed echo of an earlier self-write.
        if local_text == Some(disk_text.as_str()) {
            let st = self.notes.entry(rel.to_string()).or_default();
            let was_own_echo = st.consume_just_written(&rev) || st.has_in_flight_target(&rev);
            let conflict_cleared = st.conflict.take().is_some();
            if conflict_cleared || (!was_own_echo && st.confirmed_rev.is_none()) {
                st.confirmed_rev = Some(rev);
            }
            if conflict_cleared && st.in_flight.is_empty() {
                st.dirty = false;
            }
            return WatcherChangeAction::Ignore { conflict_cleared };
        }

        if let Some(st) = self.notes.get_mut(rel) {
            // 2. Echo of one of Tarn's own writes (including an earlier autosave echoed while
            //    the user kept typing or while a newer write is in flight): consume and ignore!
            if st.consume_just_written(&rev) || st.has_in_flight_target(&rev) {
                return WatcherChangeAction::Ignore { conflict_cleared: false };
            }

            // 3. Disk content equals the last confirmed disk rev (e.g., mtime-only `touch` while
            //    user has unsaved edits in memory): not an external content change.
            if st.confirmed_rev.as_deref() == Some(rev.as_str()) {
                return WatcherChangeAction::Ignore { conflict_cleared: false };
            }

            // 4. Truly external content change on disk.
            st.confirmed_rev = Some(rev);
            st.just_written.clear();
            if st.dirty || !st.in_flight.is_empty() || st.conflict.is_some() {
                st.dirty = true;
                st.conflict = Some(ExternalConflict::Modified { disk_text });
                return WatcherChangeAction::Conflict;
            }
            return WatcherChangeAction::IngestExternal { text: disk_text };
        }

        // 5. Brand-new external note not yet tracked in memory.
        self.notes.insert(
            rel.to_string(),
            NoteState {
                dirty: false,
                confirmed_rev: Some(rev),
                in_flight: VecDeque::new(),
                just_written: VecDeque::new(),
                conflict: None,
            },
        );
        WatcherChangeAction::IngestExternal { text: disk_text }
    }

    /// Processes a file-removal observation from the polling `Watcher`.
    pub fn on_watcher_removed(&mut self, rel: &str) -> WatcherRemoveAction {
        if let Some(st) = self.notes.get_mut(rel)
            && (st.dirty || !st.in_flight.is_empty() || st.conflict.is_some())
        {
            st.confirmed_rev = None;
            st.just_written.clear();
            st.dirty = true;
            st.conflict = Some(ExternalConflict::Deleted);
            return WatcherRemoveAction::Conflict;
        }
        self.notes.remove(rel);
        WatcherRemoveAction::RemoveNote
    }

    /// User clicked "Use disk": clears conflict and dirty state, adopting the external version.
    pub fn resolve_use_disk(&mut self, rel: &str) -> Option<ExternalConflict> {
        let st = self.notes.get_mut(rel)?;
        let conf = st.conflict.take()?;
        st.dirty = false;
        st.in_flight.clear();
        st.just_written.clear();
        match &conf {
            ExternalConflict::Modified { disk_text } => {
                st.confirmed_rev = Some(content_rev(disk_text));
            }
            ExternalConflict::Deleted => {
                st.confirmed_rev = None;
            }
        }
        Some(conf)
    }

    /// User clicked "Close tab" on an externally deleted dirty note: removes all state.
    pub fn resolve_accept_delete(&mut self, rel: &str) {
        self.notes.remove(rel);
    }

    /// Removes all tracked state for `rel` (delete / folder delete).
    pub fn remove(&mut self, rel: &str) {
        self.notes.remove(rel);
    }

    /// Remaps tracked state when a note is renamed or moved.
    pub fn remap_path(&mut self, from: &str, to: &str) {
        if let Some(st) = self.notes.remove(from) {
            self.notes.insert(to.to_string(), st);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_across_autosave_and_watcher_echo_never_triggers_false_conflict() {
        let mut sm = DiskSyncTracker::new();
        sm.seed_from_disk("tarn.md", "T0");

        // User types T1, autosave fires.
        sm.mark_dirty("tarn.md");
        let writes = sm.prepare_flush(|_| Some("T1"));
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].expect_rev.as_deref(), Some(content_rev("T0").as_str()));

        // Writer writes T1 to disk and acks.
        sm.on_write_ok("tarn.md", &writes[0].written_rev);

        // User immediately keeps typing T2 (now dirty again).
        sm.mark_dirty("tarn.md");

        // 1.5s polling Watcher wakes up and echoes our OWN autosave T1 while local text is T2!
        let act = sm.on_watcher_changed("tarn.md", "T1".into(), Some("T2"));
        assert_eq!(act, WatcherChangeAction::Ignore { conflict_cleared: false });
        assert!(!sm.has_conflict("tarn.md"), "own autosave echo must NEVER cause conflict");
        assert!(sm.is_dirty("tarn.md"), "T2 must stay dirty for next autosave");

        // Next autosave writes T2 expecting H(T1) cleanly.
        let writes2 = sm.prepare_flush(|_| Some("T2"));
        assert_eq!(writes2.len(), 1);
        assert_eq!(writes2[0].expect_rev.as_deref(), Some(content_rev("T1").as_str()));
        sm.on_write_ok("tarn.md", &writes2[0].written_rev);
        assert!(!sm.is_dirty("tarn.md"));
    }

    #[test]
    fn rapid_double_autosave_with_late_watcher_echo_never_reverts_or_conflicts() {
        let mut sm = DiskSyncTracker::new();
        sm.seed_from_disk("note.md", "T0");

        // Save #1 (T1) queued.
        sm.mark_dirty("note.md");
        let w1 = sm.prepare_flush(|_| Some("T1"));
        assert_eq!(w1.len(), 1);

        // Save #2 (T2) queued BEFORE Write #1 acks (FIFO chaining uses H(T1) as expect_rev!).
        sm.mark_dirty("note.md");
        let w2 = sm.prepare_flush(|_| Some("T2"));
        assert_eq!(w2.len(), 1);
        assert_eq!(w2[0].expect_rev.as_deref(), Some(content_rev("T1").as_str()));

        // Both writes land on disk.
        sm.on_write_ok("note.md", &w1[0].written_rev);
        sm.on_write_ok("note.md", &w2[0].written_rev);

        // Delayed watcher delivers T1 while note is clean at T2: MUST NOT revert to T1!
        let act1 = sm.on_watcher_changed("note.md", "T1".into(), Some("T2"));
        assert_eq!(act1, WatcherChangeAction::Ignore { conflict_cleared: false });
        assert!(!sm.has_conflict("note.md"));

        // Watcher delivers T2: consumes remaining echo.
        let act2 = sm.on_watcher_changed("note.md", "T2".into(), Some("T2"));
        assert_eq!(act2, WatcherChangeAction::Ignore { conflict_cleared: false });

        // Later, an external `git checkout` reverts disk from T2 back to T1 while clean:
        // because T1 and T2 echoes were already consumed, this genuine external revert IS detected!
        let act3 = sm.on_watcher_changed("note.md", "T1".into(), Some("T2"));
        assert_eq!(act3, WatcherChangeAction::IngestExternal { text: "T1".into() });
    }

    #[test]
    fn new_note_created_in_memory_and_edited_across_first_save_never_conflicts() {
        let mut sm = DiskSyncTracker::new();
        sm.mark_dirty("Untitled.md");
        let w1 = sm.prepare_flush(|_| Some("first draft"));
        assert_eq!(w1.len(), 1);
        assert_eq!(w1[0].expect_rev, None, "brand-new note writes unconditionally on first save");
        sm.on_write_ok("Untitled.md", &w1[0].written_rev);

        sm.mark_dirty("Untitled.md");
        let act = sm.on_watcher_changed("Untitled.md", "first draft".into(), Some("first draft + more"));
        assert_eq!(act, WatcherChangeAction::Ignore { conflict_cleared: false });
        assert!(!sm.has_conflict("Untitled.md"));
    }

    #[test]
    fn mtime_only_touch_while_dirty_never_triggers_conflict() {
        let mut sm = DiskSyncTracker::new();
        sm.seed_from_disk("a.md", "base");
        sm.mark_dirty("a.md");
        // External tool touches mtime without changing bytes.
        let act = sm.on_watcher_changed("a.md", "base".into(), Some("local edit"));
        assert_eq!(act, WatcherChangeAction::Ignore { conflict_cleared: false });
        assert!(!sm.has_conflict("a.md"));
    }

    #[test]
    fn undo_back_to_disk_rev_skips_redundant_write() {
        let mut sm = DiskSyncTracker::new();
        sm.seed_from_disk("a.md", "base");
        sm.mark_dirty("a.md");
        let writes = sm.prepare_flush(|_| Some("base"));
        assert!(writes.is_empty(), "text matching disk rev needs no redundant write");
        assert!(!sm.is_dirty("a.md"));
    }

    #[test]
    fn genuine_external_edit_on_dirty_note_pauses_autosave_until_resolved() {
        let mut sm = DiskSyncTracker::new();
        sm.seed_from_disk("a.md", "T0");
        sm.mark_dirty("a.md");

        // External app edits disk to E1 before autosave fires.
        let act = sm.on_watcher_changed("a.md", "E1".into(), Some("T1"));
        assert_eq!(act, WatcherChangeAction::Conflict);
        assert_eq!(sm.conflict("a.md"), Some(&ExternalConflict::Modified { disk_text: "E1".into() }));

        // Autosave stays paused while conflicted.
        assert!(sm.prepare_flush(|_| Some("T1")).is_empty());
        assert!(sm.is_dirty("a.md"));

        // Keep mine clears conflict and schedules unconditional write.
        sm.record_unconditional_write("a.md", "T1");
        assert!(!sm.has_conflict("a.md"));
        assert!(!sm.is_dirty("a.md"));
    }

    #[test]
    fn writer_conflict_and_transient_io_failure_preserve_invariants() {
        let mut sm = DiskSyncTracker::new();
        sm.seed_from_disk("a.md", "T0");
        sm.mark_dirty("a.md");
        let w1 = sm.prepare_flush(|_| Some("T1"));
        assert_eq!(w1.len(), 1);

        // Transient I/O failure rolls back dirty without advancing confirmed_rev.
        sm.on_write_failed("a.md", &w1[0].written_rev);
        assert!(sm.is_dirty("a.md"));
        assert_eq!(sm.confirmed_rev("a.md"), Some(content_rev("T0").as_str()));

        // Retry flush still expects H(T0).
        let w2 = sm.prepare_flush(|_| Some("T1"));
        assert_eq!(w2[0].expect_rev.as_deref(), Some(content_rev("T0").as_str()));

        // Writer hits real external edit E1 on disk.
        let eff = sm.on_write_conflict("a.md", &w2[0].written_rev, Some("E1".into()), Some("T1"));
        assert_eq!(eff, WriteConflictEffect::Conflicted);
        assert!(sm.is_dirty("a.md"));
        assert_eq!(sm.confirmed_rev("a.md"), Some(content_rev("E1").as_str()));

        // Use disk resolves cleanly.
        let conf = sm.resolve_use_disk("a.md");
        assert_eq!(conf, Some(ExternalConflict::Modified { disk_text: "E1".into() }));
        assert!(!sm.is_dirty("a.md"));
        assert!(!sm.has_conflict("a.md"));
    }

    #[test]
    fn exhaustive_randomized_typing_autosave_and_watcher_interleavings_never_false_conflict() {
        // Deterministic xorshift64* simulation of 2,000 interleaved local edits, autosaves,
        // Writer FIFO completions, and delayed/batched Watcher polls with ZERO external editors.
        // Invariant: without an external writer, a conflict MUST NEVER occur and Watcher MUST
        // NEVER emit IngestExternal (reverting local edits).
        let mut seed: u64 = 0x51a7_e001_cafe_babe;
        let mut next_u64 = || {
            seed ^= seed >> 12;
            seed ^= seed << 25;
            seed ^= seed >> 27;
            seed.wrapping_mul(0x2545_f491_4f6c_1dd1)
        };

        let mut sm = DiskSyncTracker::new();
        let mut local = "v0".to_string();
        let mut disk = "v0".to_string();
        let mut writer_queue: VecDeque<(Option<String>, String, String)> = VecDeque::new();
        let mut watcher_pending: VecDeque<String> = VecDeque::new();
        let mut ver = 0u64;
        sm.seed_from_disk("note.md", &local);

        let mut log: VecDeque<String> = VecDeque::new();
        for step in 0..2000 {
            let mut rec = |msg: String| {
                log.push_back(format!("#{step}: {msg}"));
                if log.len() > 25 {
                    log.pop_front();
                }
            };
            match next_u64() % 5 {
                0 | 1 => {
                    // Local edit (including occasional undo back to previous text).
                    if next_u64() % 8 == 0 {
                        local = disk.clone();
                    } else {
                        ver += 1;
                        local = format!("v{ver}");
                    }
                    sm.mark_dirty("note.md");
                    rec(format!("edit local={local}"));
                }
                2 => {
                    // Autosave flush.
                    let planned = sm.prepare_flush(|_| Some(local.as_str()));
                    for pw in planned {
                        rec(format!("flush exp={:?} -> {} ({local})", pw.expect_rev, pw.written_rev));
                        writer_queue.push_back((pw.expect_rev, pw.written_rev, local.clone()));
                    }
                }
                3 => {
                    // Background Writer executes one queued op.
                    if let Some((expect_rev, written_rev, text)) = writer_queue.pop_front() {
                        if let Some(exp) = expect_rev {
                            assert_eq!(content_rev(&disk), exp, "Writer FIFO expect_rev must always match disk when no external editor ran");
                        }
                        disk = text.clone();
                        sm.on_write_ok("note.md", &written_rev);
                        // Watcher may observe this disk state now (or coalesce with a later one).
                        let pushed = next_u64() % 3 != 0;
                        if pushed {
                            watcher_pending.push_back(disk.clone());
                        }
                        rec(format!("write_ok disk={disk} ({written_rev}) pushed={pushed}"));
                    }
                }
                _ => {
                    // Watcher delivers an observed disk snapshot (or an mtime-only re-read of current disk).
                    let from_q = watcher_pending.pop_front();
                    let observed = from_q.clone().unwrap_or_else(|| disk.clone());
                    let before = format!("{:?}", sm.notes.get("note.md"));
                    let act = sm.on_watcher_changed("note.md", observed.clone(), Some(local.as_str()));
                    rec(format!("watch observed={observed} (from_q={}) -> {act:?}", from_q.is_some()));
                    assert!(
                        matches!(act, WatcherChangeAction::Ignore { .. }),
                        "step {step}: got {act:?} observed={observed:?} local={local:?} disk={disk:?} before={before}\nrecent:\n{}",
                        log.iter().cloned().collect::<Vec<_>>().join("\n"),
                    );
                    assert!(!sm.has_conflict("note.md"));
                }
            }
        }
        // Final drain must leave local == disk with zero conflicts.
        for pw in sm.prepare_flush(|_| Some(local.as_str())) {
            writer_queue.push_back((pw.expect_rev, pw.written_rev, local.clone()));
        }
        while let Some((expect_rev, written_rev, text)) = writer_queue.pop_front() {
            if let Some(exp) = expect_rev {
                assert_eq!(content_rev(&disk), exp);
            }
            disk = text;
            sm.on_write_ok("note.md", &written_rev);
        }
        assert_eq!(local, disk);
        assert!(!sm.has_conflict("note.md"));
        assert!(!sm.is_dirty("note.md"));
    }
}
