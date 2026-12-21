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
