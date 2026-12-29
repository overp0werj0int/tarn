//! Typora-style WYSIWYM live editing controller (`Mode::Edit`).
//!
//! The note's canonical Markdown lives in `App.edits[rel]` and `Vault` at all times.
//! In `Mode::Edit`, non-active Markdown blocks render via `ui::preview` with all raw syntax
//! concealed, while the single active block mounts a live prose-styled `text_input` ("editor")
//! in-place. Keystrokes write through immediately to the vault for live autosave, word count,
//! outline sync, and Find, while consolidating cleanly into `App.edits[rel]`'s shared undo
//! history on block transitions or mode switches so `Ctrl+Z` / `Ctrl+Y` work byte-exact across
//! blocks and across Source / Edit / Preview / Map / Board.

use std::collections::HashMap;
use std::ops::Range;

use rune::{TextEdit, Tx};

use crate::app::{App, Mode};
use crate::blocks::{Block, Kind};
use crate::md;
use crate::sheet::line_bytes;

/// Flattens `blocks` into the source-ordered leaf editable line ranges used by `Mode::Edit`
/// (WYSIWYM). Top-level and nested lists decompose into each item's individual child blocks so
/// editing a single task, paragraph, table, or callout inside a list never converts the entire
/// surrounding list to raw source.
pub(crate) fn editable_ranges(blocks: &[Block]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    collect_editable_ranges(blocks, &mut out);
    out
}

fn collect_editable_ranges(blocks: &[Block], out: &mut Vec<Range<usize>>) {
    for bl in blocks {
        match &bl.kind {
            Kind::List(l) => {
                for it in &l.items {
                    if it.blocks.is_empty() {
                        out.push(it.line..(it.line + 1));
                    } else {
                        for (ci, child) in it.blocks.iter().enumerate() {
                            if ci == 0 && child.lines.start > it.line {
                                if matches!(child.kind, Kind::List(_)) {
                                    out.push(it.line..child.lines.start);
                                    collect_editable_ranges(std::slice::from_ref(child), out);
                                } else {
                                    out.push(it.line..child.lines.end);
                                }
                            } else {
                                collect_editable_ranges(std::slice::from_ref(child), out);
                            }
                        }
                    }
                }
            }
            _ => out.push(bl.lines.clone()),
        }
    }
}

/// Where to place the caret when activating a block in `Mode::Edit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaretPos {
    Start,
    End,
    EndOfFirstLine,
    LocalByte(usize),
}

/// The single active inline-edited Markdown block in `Mode::Edit`.
pub struct ActiveBlock {
    /// Vault-relative path of the note being edited.
    pub rel: String,
    /// 0-based exclusive source line range in the note currently owned by `edit`.
    pub lines: Range<usize>,
    /// Inline `TextEdit` holding the raw Markdown of `lines`.
    pub edit: TextEdit,
    /// Full note text as of the last sync with `Vault`, used to detect external mutations
    /// (undo/redo, disk reload, task toggle) and to splice subsequent edits accurately.
    pub synced_text: String,
    /// Full note text when this active block session began, used to record one clean
    /// `undo_group` step into `App.edits[rel]` on commit.
    pub base_text: String,
    /// True after at least one edit inside this active block not yet committed to `App.edits[rel]`.
    pub dirty_in_block: bool,
}

/// Controller state for `Mode::Edit`, owned by `App`.
#[derive(Default)]
pub struct WysiwymState {
    pub active: Option<ActiveBlock>,
    /// Last edited 0-based source line per note path so tab/mode switches restore place.
    pub remembered_line: HashMap<String, usize>,
    /// Last edited global byte offset per note path so re-entering an Edit card lands on the
    /// exact line and caret inside multi-line blocks such as lists (`F4`).
    pub remembered_byte: HashMap<String, usize>,
    /// Snapshot of the note text that `remembered_byte` was measured against so edits made in
    /// other views or from outside shift `remembered_byte` through `utf8_diff` (`N1`).
    pub remembered_text: HashMap<String, String>,
    /// Mode active immediately before entering `Mode::Edit` for each note, so pressing `Esc`
    /// returns to that prior mode instead of unconditionally jumping to Preview.
    pub return_mode: HashMap<String, Mode>,
}

/// Computes a UTF-8-safe minimal diff `(start, old_end, new_end)` between `old` and `new`
/// such that `&old[..start] == &new[..start]` and `&old[old_end..] == &new[new_end..]`.
pub(crate) fn utf8_diff(old: &str, new: &str) -> (usize, usize, usize) {
    let (ob, nb) = (old.as_bytes(), new.as_bytes());
    let max_pref = ob.len().min(nb.len());
    let mut pref = 0;
    while pref < max_pref && ob[pref] == nb[pref] {
        pref += 1;
    }
    while pref > 0 && (!old.is_char_boundary(pref) || !new.is_char_boundary(pref)) {
        pref -= 1;
    }
    let max_suff = (ob.len() - pref).min(nb.len() - pref);
    let mut suff = 0;
    while suff < max_suff && ob[ob.len() - 1 - suff] == nb[nb.len() - 1 - suff] {
        suff += 1;
    }
    while suff > 0 && (!old.is_char_boundary(ob.len() - suff) || !new.is_char_boundary(nb.len() - suff)) {
        suff -= 1;
    }
    (pref, ob.len() - suff, nb.len() - suff)
}

fn clamp_caret(text: &str, pos: CaretPos) -> usize {
    match pos {
        CaretPos::Start => 0,
        CaretPos::End => text.len(),
        CaretPos::EndOfFirstLine => text.find('\n').unwrap_or(text.len()),
        CaretPos::LocalByte(mut b) => {
            b = b.min(text.len());
            while b > 0 && !text.is_char_boundary(b) {
                b -= 1;
            }
            b
        }
    }
}

fn line_count_of_slice(s: &str) -> usize {
    s.split('\n').count().max(1)
}

/// True when `text` has caret `focus` on its first visual/source line (no `\n` before `focus`).
pub(crate) fn caret_on_first_line(text: &str, focus: usize) -> bool {
    let f = focus.min(text.len());
    !text[..f].contains('\n')
}

/// True when `text` has caret `focus` on its last source line (no `\n` after `focus`).
pub(crate) fn caret_on_last_line(text: &str, focus: usize) -> bool {
    let f = focus.min(text.len());
    !text[f..].contains('\n')
}

/// Returns true when the active block text starts with an unclosed or fenced code block.
fn is_fenced_block(text: &str) -> bool {
    let first = text.lines().next().unwrap_or("").trim_start();
    first.starts_with("```") || first.starts_with("~~~")
}

impl App {
    /// True when the active tab is in `Mode::Edit` on an unlocked note.
    pub(crate) fn editing_wysiwym(&self) -> bool {
        self.screen == crate::app::Screen::Vault
            && self.mode == Mode::Edit
            && self.has_active_note()
            && !self.active_locked()
    }

    /// Active block's source line range in `view` (`None` = `Primary`) when valid.
    pub(crate) fn wysiwym_active_lines_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<Range<usize>> {
        if view.is_none() && !self.editing_wysiwym() {
            return None;
        }
        let active = self.note_of(view)?;
        if self.is_locked(active) {
            return None;
        }
        let ab = self.wysiwym_of(view).active.as_ref()?;
        (ab.rel == active && ab.synced_text == self.text_of(view)).then(|| ab.lines.clone())
    }

    /// Active block's source line range when valid for the current note and text.
    pub(crate) fn wysiwym_active_lines(&self) -> Option<Range<usize>> {
        self.wysiwym_active_lines_of(None)
    }

    /// Reference to the active block's `TextEdit` in `view` (`None` = `Primary`) when valid.
    pub(crate) fn wysiwym_active_edit_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<&TextEdit> {
        if view.is_none() && !self.editing_wysiwym() {
            return None;
        }
        let active = self.note_of(view)?;
        if self.is_locked(active) {
            return None;
        }
        let ab = self.wysiwym_of(view).active.as_ref()?;
        (ab.rel == active && ab.synced_text == self.text_of(view)).then_some(&ab.edit)
    }

    /// Reference to the active block's `TextEdit` when valid for the current note.
    pub(crate) fn wysiwym_active_edit(&self) -> Option<&TextEdit> {
        self.wysiwym_active_edit_of(None)
    }

    /// Global byte `(anchor, focus)` inside `active_text()` for the active WYSIWYM block.
    pub(crate) fn wysiwym_caret_global(&self) -> Option<(usize, usize)> {
        let active = self.active.as_deref()?;
        let ab = self.wysiwym.active.as_ref()?;
        if ab.rel != active {
            return None;
        }
        let text = self.active_text();
        let base = line_bytes(text, &ab.lines).start;
        let a = (base + ab.edit.anchor.min(ab.edit.text.len())).min(text.len());
        let f = (base + ab.edit.focus.min(ab.edit.text.len())).min(text.len());
        Some((a, f))
    }

    /// Commits any pending inline block edits as one byte-exact `undo_group` step on
    /// `App.edits[rel]` and synchronizes `App.edits[rel]`'s caret to the global position.
    pub fn wysiwym_commit_active(&mut self) {
        let Some(ab) = self.wysiwym.active.as_mut() else {
            return;
        };
        let rel = ab.rel.clone();
        let dirty = ab.dirty_in_block;
        let base_text = ab.base_text.clone();
        let synced_text = ab.synced_text.clone();
        let lines = ab.lines.clone();
        let local_anchor = ab.edit.anchor.min(ab.edit.text.len());
        let local_focus = ab.edit.focus.min(ab.edit.text.len());
        let text_len = synced_text.len();
        let block_start = line_bytes(&synced_text, &lines).start;
        let global_anchor = (block_start + local_anchor).min(text_len);
        let global_focus = (block_start + local_focus).min(text_len);
        let caret_line = md::line_col(&synced_text, global_focus).0;
        self.wysiwym.remembered_line.insert(rel.clone(), caret_line);
        self.wysiwym.remembered_byte.insert(rel.clone(), global_focus);
        self.wysiwym.remembered_text.insert(rel.clone(), synced_text.clone());

        if self.note_text(&rel).is_some() {
            self.ensure_edit_of(&rel);
            if let Some(e) = self.edits.get_mut(&rel) {
                if dirty && synced_text != base_text {
                    if e.text != base_text {
                        e.replace_text(base_text.clone());
                    }
                    let (start, old_end, new_end) = utf8_diff(&base_text, &synced_text);
                    let inserted = &synced_text[start..new_end];
                    e.undo_group(|ed| {
                        ed.set_selection(start, old_end);
                        ed.insert(inserted);
                    });
                } else if e.text != synced_text {
                    // External change already updated the note; don't overwrite it.
                    if let Some(ab) = self.wysiwym.active.as_mut() {
                        ab.dirty_in_block = false;
                    }
                    return;
                }
                e.set_selection(global_anchor, global_focus);
            }
        }
        if let Some(ab) = self.wysiwym.active.as_mut() {
            ab.base_text = ab.synced_text.clone();
            ab.dirty_in_block = false;
        }
    }

    /// Ensures `wysiwym.active` is populated and consistent with the active note's current text.
    /// Does not require a `Tx`; used before reading or mutating the active block.
    pub fn wysiwym_ensure_active(&mut self) {
        if !self.editing_wysiwym() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let text = self.active_text().to_string();
        let valid = self.wysiwym.active.as_ref().is_some_and(|ab| ab.rel == rel && ab.synced_text == text);
        if valid {
            return;
        }
        // If switching away from another note with dirty edits, commit it first.
        if self.wysiwym.active.as_ref().is_some_and(|ab| ab.rel != rel && ab.dirty_in_block) {
            self.wysiwym_commit_active();
        }
        let mut target_line = self
            .wysiwym
            .remembered_line
            .get(&rel)
            .copied()
            .unwrap_or(0);
        let mut target_byte = self.wysiwym.remembered_byte.get(&rel).copied();
        if let Some(lim) = self.canvas_lifted_edit_range() {
            if target_line < lim.start || target_line >= lim.end {
                target_line = lim.start;
            }
            let r = line_bytes(&text, &lim);
            if target_byte.is_some_and(|b| b < r.start || b > r.end) {
                target_byte = Some(r.end);
            }
        }
        let (mut lines, caret) = self.wysiwym_pick_block_for_line(target_line, target_byte, true);
        if let Some(lim) = self.canvas_lifted_edit_range() {
            let ls = lines.start.max(lim.start);
            let le = lines.end.min(lim.end).max(ls + 1);
            lines = ls..le;
        }
        self.wysiwym_set_active_block(&rel, &text, lines, caret);
    }

    /// Selects the leaf editable block range and caret position for `line` in `self.doc()`.
    fn wysiwym_pick_block_for_line(&self, line: usize, global_byte: Option<usize>, skip_front_matter: bool) -> (Range<usize>, CaretPos) {
        let doc = self.doc();
        let text = self.active_text();
        let ranges = editable_ranges(&doc.blocks);
        if ranges.is_empty() {
            return (0..1, CaretPos::Start);
        }
        let mut idx = ranges
            .iter()
            .position(|r| r.start <= line && line < r.end)
            .or_else(|| ranges.iter().rposition(|r| r.start <= line))
            .unwrap_or(0);
        if skip_front_matter
            && line == 0
            && global_byte.is_none()
            && idx == 0
            && matches!(doc.blocks.first().map(|b| &b.kind), Some(Kind::FrontMatter { .. }))
            && ranges.len() > 1
        {
            idx = 1;
        }
        let lines = ranges[idx].clone();
        let caret = match global_byte {
            Some(gb) => {
                let start = line_bytes(text, &lines).start;
                CaretPos::LocalByte(gb.saturating_sub(start))
            }
            None => CaretPos::EndOfFirstLine,
        };
        (lines, caret)
    }

    fn wysiwym_set_active_block(&mut self, rel: &str, text: &str, lines: Range<usize>, caret: CaretPos) {
        let slice = if text.is_empty() {
            String::new()
        } else {
            let r = line_bytes(text, &lines);
            text[r].to_string()
        };
        let pos = clamp_caret(&slice, caret);
        let mut edit = TextEdit::new(slice);
        edit.set_selection(pos, pos);
        edit.focused = true;
        let global_pos = if text.is_empty() {
            0
        } else {
            (line_bytes(text, &lines).start + pos).min(text.len())
        };
        let caret_line = md::line_col(text, global_pos).0;
        self.wysiwym.remembered_line.insert(rel.to_string(), caret_line);
        self.wysiwym.remembered_byte.insert(rel.to_string(), global_pos);
        self.wysiwym.remembered_text.insert(rel.to_string(), text.to_string());
        self.wysiwym.active = Some(ActiveBlock {
            rel: rel.to_string(),
            lines,
            edit,
            synced_text: text.to_string(),
            base_text: text.to_string(),
            dirty_in_block: false,
        });
    }

    /// Activates the block at source `lines` in `Mode::Edit`, committing any previous block first.
    pub fn wysiwym_activate_block(&mut self, lines: Range<usize>, caret: CaretPos, tx: &mut Tx) {
        if !self.editing_wysiwym() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        // Clicking the already-active block keeps its edit state and focuses it.
        if self.wysiwym.active.as_ref().is_some_and(|ab| ab.rel == rel && ab.lines == lines && ab.synced_text == self.active_text()) {
            self.focus_editor(tx);
            return;
        }
        self.wysiwym_commit_active();
        let text = self.active_text().to_string();
        self.wysiwym_set_active_block(&rel, &text, lines, caret);
        self.ac_reset();
        self.focus_editor(tx);
    }

    /// Enters `Mode::Edit` positioned at `line` (and optional exact `global_byte`), activating
    /// the enclosing block, landing scroll there, and focusing the inline editor.
    pub fn wysiwym_enter_at(&mut self, line: usize, global_byte: Option<usize>, tx: &mut Tx) {
        if !self.has_active_note() || self.active_locked() {
            self.keys_to_note(tx);
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let text = self.active_text().to_string();
        let (lines, caret) = self.wysiwym_pick_block_for_line(line, global_byte, true);
        let doc = self.doc();
        let block_idx = doc
            .blocks
            .iter()
            .position(|b| b.lines.start <= lines.start && lines.start < b.lines.end)
            .unwrap_or(0);
        self.wysiwym_set_active_block(&rel, &text, lines, caret);
        self.ac_reset();
        if block_idx == 0 {
            tx.scroll_to_instant(crate::reader::SCROLL, 0.0, 0.0);
        } else {
            self.land(block_idx, false, tx);
        }
        self.focus_editor(tx);
    }

    /// Jumps to 0-based `line` in `Mode::Edit` (from Outline, anchor link, or search result),
    /// activating the target block and scrolling it cleanly into view.
    pub fn wysiwym_jump(&mut self, line: usize, tx: &mut Tx) {
        if !self.editing_wysiwym() {
            return;
        }
        self.wysiwym_commit_active();
        let Some(rel) = self.active.clone() else { return };
        let text = self.active_text().to_string();
        let (lines, _) = self.wysiwym_pick_block_for_line(line, None, false);
        let doc = self.doc();
        let block_idx = doc
            .blocks
            .iter()
            .position(|b| b.lines.start <= lines.start && lines.start < b.lines.end)
            .unwrap_or(0);
        self.wysiwym_set_active_block(&rel, &text, lines, CaretPos::Start);
        self.ac_reset();
        if block_idx == 0 {
            tx.scroll_to_instant(crate::reader::SCROLL, 0.0, 0.0);
        } else {
            self.land(block_idx, false, tx);
        }
        self.focus_editor(tx);
    }

    /// Clicking empty canvas below the last block focuses the last block at its end (or activates
    /// the empty note editor). When confined to a lifted card's line range (`N2`), stays inside
    /// the lifted range instead of jumping to the end of the whole note.
    pub fn wysiwym_activate_trailing(&mut self, tx: &mut Tx) {
        if !self.editing_wysiwym() {
            return;
        }
        let doc = self.doc();
        let ranges = editable_ranges(&doc.blocks);
        if let Some(lim) = self.canvas_lifted_edit_range() {
            let lines = ranges
                .iter()
                .rev()
                .find(|r| r.start < lim.end && lim.start < r.end)
                .map(|r| {
                    let ls = r.start.max(lim.start);
                    let le = r.end.min(lim.end).max(ls + 1);
                    ls..le
                })
                .unwrap_or(lim);
            if self.wysiwym_active_lines().as_ref() == Some(&lines) {
                if let Some(ab) = self.wysiwym.active.as_mut() {
                    let n = ab.edit.text.len();
                    ab.edit.set_selection(n, n);
                }
                self.focus_editor(tx);
            } else {
                self.wysiwym_activate_block(lines, CaretPos::End, tx);
            }
            return;
        }
        let Some(last) = ranges.last() else {
            self.wysiwym_activate_block(0..1, CaretPos::End, tx);
            return;
        };
        let lines = last.clone();
        if self.wysiwym_active_lines().as_ref() == Some(&lines) {
            if let Some(ab) = self.wysiwym.active.as_mut() {
                let n = ab.edit.text.len();
                ab.edit.set_selection(n, n);
            }
            self.focus_editor(tx);
        } else {
            self.wysiwym_activate_block(lines, CaretPos::End, tx);
        }
    }

    /// Mutable access to the active block's `TextEdit` for `scope`, used by `on_edit`.
    pub fn wysiwym_cur_edit_of(&mut self, scope: &crate::note_view::ViewScope) -> &mut TextEdit {
        match scope {
            crate::note_view::ViewScope::Primary => self.wysiwym_cur_edit(),
            crate::note_view::ViewScope::Mounted { id, .. } => {
                self.in_view(scope, |s| s.wysiwym_ensure_active());
                let slot = self.view_slots.entry(id.clone()).or_default();
                if let Some(ab) = slot.wysiwym.active.as_mut() {
                    return &mut ab.edit;
                }
                &mut slot.map.spare
            }
        }
    }

    /// Mutable access to the active block's `TextEdit` for Rune's `on_edit` hook.
    pub fn wysiwym_cur_edit(&mut self) -> &mut TextEdit {
        self.wysiwym_ensure_active();
        if self.wysiwym.active.is_some() {
            return &mut self.wysiwym.active.as_mut().expect("checked is_some").edit;
        }
        self.cur_edit()
    }

    /// Live write-through: splices the active block's `TextEdit` text into `Vault` / `unlocked`,
    /// marks dirty for autosave, updates word count/outline/autocomplete, and preserves
    /// `App.edits[rel]`'s undo stack cleanly until commit.
    pub fn wysiwym_sync_from_edit(&mut self, tx: &mut Tx) {
        self.touch_activity();
        self.wstate.follow = true;
        let writing_with_foot = self.writing() && self.foot_shows();
        let typewriter = self.settings().typewriter_scroll;
        self.reader.reveal.on_editor_edit(writing_with_foot, typewriter);

        let Some(rel) = self.active.clone() else { return };
        let Some(ab) = self.wysiwym.active.as_mut() else { return };
        if ab.rel != rel {
            return;
        }
        let new_note_text = if ab.synced_text.is_empty() {
            ab.edit.text.clone()
        } else {
            let r = line_bytes(&ab.synced_text, &ab.lines);
            format!("{}{}{}", &ab.synced_text[..r.start], ab.edit.text, &ab.synced_text[r.end..])
        };
        let old_len = ab.lines.end.saturating_sub(ab.lines.start);
        let new_len = line_count_of_slice(&ab.edit.text);
        ab.lines = ab.lines.start..(ab.lines.start + new_len);
        let delta = new_len as isize - old_len as isize;
        let changed = new_note_text != ab.synced_text;
        ab.synced_text = new_note_text.clone();
        if changed {
            ab.dirty_in_block = true;
        }
        let line_start = ab.lines.start;
        self.wysiwym.remembered_line.insert(rel.clone(), line_start);
        if delta != 0 {
            self.canvas_adjust_lifted_edit_range(delta);
        }

        if changed {
            if self.unlocked.contains_key(&rel) {
                self.store_unlocked(&rel, new_note_text.clone());
            } else if !self.note_locked(&rel) {
                let old_key = self.active_text_key().to_owned();
                let old_text = self.vault.as_mut().and_then(|v| {
                    let prev = v.replace(rel.clone(), new_note_text.clone());
                    v.set_modified(rel.clone(), crate::app::now_ns());
                    prev
                });
                if self.vault.is_some() {
                    self.mark_dirty(&rel);
                }
                if let Some(old_text) = old_text {
                    let new_key = self.active_text_key().to_owned();
                    self.on_single_line_edit(old_key, new_key, &old_text, self.active_text());
                }
                self.board_enforce_kanban(None);
            }
            if self.active_view == crate::note_view::ViewId::Primary {
                self.sync_note_text_across_views(&rel, None, &new_note_text, Some(&crate::note_view::ViewId::Primary), false);
            }
        }
        if let Some(ab) = self.wysiwym.active.as_ref() {
            let block_start = line_bytes(&ab.synced_text, &ab.lines).start;
            let gf = (block_start + ab.edit.focus.min(ab.edit.text.len())).min(ab.synced_text.len());
            let cl = md::line_col(&ab.synced_text, gf).0;
            let r = ab.rel.clone();
            let snap = ab.synced_text.clone();
            self.wysiwym.remembered_line.insert(r.clone(), cl);
            self.wysiwym.remembered_byte.insert(r.clone(), gf);
            self.wysiwym.remembered_text.insert(r, snap);
        }
        self.ac_after_edit();
        self.quiet_record_typing(tx);
    }

    /// Moves live editing to the previous (`down == false`) or next (`down == true`) rendered block.
    /// Returns `true` when focus transitioned to a neighbouring block.
    pub fn wysiwym_step_block(&mut self, down: bool, tx: &mut Tx) -> bool {
        if !self.editing_wysiwym() {
            return false;
        }
        let confine = self.canvas_lifted_edit_range();
        self.wysiwym_commit_active();
        let Some(cur_lines) = self.wysiwym_active_lines() else {
            return false;
        };
        let doc = self.doc();
        let ranges = editable_ranges(&doc.blocks);
        if ranges.is_empty() {
            return false;
        }
        if let Some(lim) = confine {
            let allowed: Vec<Range<usize>> = ranges
                .iter()
                .filter(|r| r.start < lim.end && lim.start < r.end)
                .map(|r| r.start.max(lim.start)..r.end.min(lim.end))
                .filter(|r| r.start < r.end)
                .collect();
            if allowed.is_empty() {
                return true;
            }
            let cur_idx = allowed
                .iter()
                .position(|r| r.start <= cur_lines.start && cur_lines.start < r.end)
                .or_else(|| allowed.iter().rposition(|r| r.start <= cur_lines.start))
                .unwrap_or(0);
            let next_idx = if down {
                if cur_idx + 1 >= allowed.len() {
                    return true;
                }
                cur_idx + 1
            } else {
                if cur_idx == 0 {
                    return true;
                }
                cur_idx - 1
            };
            let next_lines = allowed[next_idx].clone();
            let caret = if down { CaretPos::Start } else { CaretPos::End };
            let Some(rel) = self.active.clone() else { return true };
            let text = self.active_text().to_string();
            self.wysiwym_set_active_block(&rel, &text, next_lines, caret);
            self.ac_reset();
            self.focus_editor(tx);
            return true;
        }
        let cur_idx = ranges
            .iter()
            .position(|r| r.start <= cur_lines.start && cur_lines.start < r.end)
            .or_else(|| ranges.iter().rposition(|r| r.start <= cur_lines.start))
            .unwrap_or(0);
        let next_idx = if down {
            if cur_idx + 1 >= ranges.len() {
                return false;
            }
            cur_idx + 1
        } else {
            if cur_idx == 0 {
                return false;
            }
            cur_idx - 1
        };
        let next_lines = ranges[next_idx].clone();
        let caret = if down { CaretPos::Start } else { CaretPos::End };
        let Some(rel) = self.active.clone() else { return false };
        let text = self.active_text().to_string();
        self.wysiwym_set_active_block(&rel, &text, next_lines, caret);
        self.ac_reset();
        self.focus_editor(tx);
        true
    }

    /// Typora-style `Enter` inside the active block:
    /// - Continues lists/quotes/tables via `writer::enter`
    /// - Splits an ATX heading at line end into a fresh paragraph block below (so the heading
    ///   immediately renders formatted above while typing continues cleanly below)
    /// - Splits a plain paragraph when pressing `Enter` on an empty trailing line
    pub fn wysiwym_enter(&mut self, tx: &mut Tx) -> bool {
        if !self.editing_wysiwym() {
            return false;
        }
        self.wysiwym_ensure_active();
        let Some(ab) = self.wysiwym.active.as_ref() else {
            return false;
        };
        let block_text = ab.edit.text.clone();
        let (anchor, focus) = (ab.edit.anchor, ab.edit.focus);
        let block_lines = ab.lines.clone();

        // N2/N3: When editing a lifted card, never insert a blank line before the card's first
        // line (`Home` + `Enter` at byte 0 of `lim.start`), which would shift the lifted block out
        // of `lim.start` and detach or rebind the card.
        if let Some(lim) = self.canvas_lifted_edit_range()
            && anchor == 0
            && focus == 0
            && block_lines.start <= lim.start
        {
            return true;
        }

        // 1. Lists, quotes, and GFM tables keep standard writer Enter continuation.
        if let Some(ed) = crate::writer::enter(&block_text, anchor, focus) {
            self.apply_edit(ed, tx);
            return true;
        }

        // 2. Inside a fenced code block, Enter inserts a normal newline without splitting.
        if is_fenced_block(&block_text) {
            return false;
        }

        // 3. Collapsed caret at the end of a single-line ATX heading -> create a new paragraph
        //    block right below so the heading renders cleanly immediately.
        if anchor == focus
            && focus == block_text.len()
            && !block_text.contains('\n')
            && crate::writer::atx(&block_text).is_some()
        {
            self.wysiwym_split_after_block(block_lines, "\n\n", 1, tx);
            return true;
        }

        // 4. Collapsed caret on an already-blank trailing line (Enter twice in a paragraph) ->
        //    commit the paragraph above and open a fresh active block below.
        if anchor == focus && focus == block_text.len() && block_text.ends_with('\n') && !block_text.trim().is_empty() {
            let trimmed = block_text.trim_end_matches('\n').to_string();
            if let Some(ab) = self.wysiwym.active.as_mut() {
                ab.edit.replace_text(trimmed);
            }
            self.wysiwym_sync_from_edit(tx);
            let updated_lines = self.wysiwym.active.as_ref().map(|a| a.lines.clone()).unwrap_or(block_lines);
            self.wysiwym_split_after_block(updated_lines, "\n\n", 1, tx);
            return true;
        }

        false
    }

    fn wysiwym_split_after_block(&mut self, lines: Range<usize>, sep: &str, new_line_offset: usize, tx: &mut Tx) {
        self.wysiwym_commit_active();
        let Some(rel) = self.active.clone() else { return };
        let text = self.active_text().to_string();
        let r = line_bytes(&text, &lines);
        self.splice_note(&rel, r.end..r.end, sep);
        let added = sep.bytes().filter(|&b| b == b'\n').count() as isize;
        if added != 0 {
            self.canvas_adjust_lifted_edit_range(added);
        }
        let updated = self.active_text().to_string();
        let new_start = lines.end + new_line_offset;
        self.wysiwym_set_active_block(&rel, &updated, new_start..(new_start + 1), CaretPos::Start);
        self.ac_reset();
        self.focus_editor(tx);
    }

    /// Typora-style `Backspace` at byte 0 of the active block:
    /// deletes an empty block or merges with the previous block in one shared undo step.
    pub fn wysiwym_backspace_at_start(&mut self, tx: &mut Tx) -> bool {
        if !self.editing_wysiwym() {
            return false;
        }
        let Some(ab) = self.wysiwym.active.as_ref() else {
            return false;
        };
        if ab.edit.anchor != 0 || ab.edit.focus != 0 {
            return false;
        }
        let cur_lines = ab.lines.clone();
        let cur_empty = ab.edit.text.is_empty();
        // N2/N3: In a lifted-card edit session, never merge across the top boundary into hidden
        // blocks outside the card.
        let confine = self.canvas_lifted_edit_range();
        if let Some(ref lim) = confine
            && cur_lines.start <= lim.start
        {
            return true;
        }
        if cur_lines.start == 0 {
            return false;
        }
        self.wysiwym_commit_active();
        let Some(rel) = self.active.clone() else { return false };
        let text = self.active_text().to_string();
        let doc = self.doc();
        let prev_lines = editable_ranges(&doc.blocks)
            .into_iter()
            .rev()
            .find(|r| r.end <= cur_lines.start && confine.as_ref().is_none_or(|lim| r.start >= lim.start));
        let Some(prev_lines) = prev_lines else {
            return confine.is_some();
        };
        let before_total = text.lines().count() as isize;
        let prev_r = line_bytes(&text, &prev_lines);
        let cur_r = line_bytes(&text, &cur_lines);
        if cur_empty {
            // Remove the separator and empty line, landing at the end of the previous block.
            let del_end = cur_r.end.min(text.len());
            self.splice_note(&rel, prev_r.end..del_end, "");
            let updated = self.active_text().to_string();
            let delta = updated.lines().count() as isize - before_total;
            if delta != 0 {
                self.canvas_adjust_lifted_edit_range(delta);
            }
            let (lines, _) = self.wysiwym_pick_block_for_line(prev_lines.start, None, false);
            self.wysiwym_set_active_block(&rel, &updated, lines, CaretPos::End);
        } else {
            // Merge current block text onto the end of the previous block (deleting blank lines).
            let join_local = prev_r.len();
            self.splice_note(&rel, prev_r.end..cur_r.start, "");
            let updated = self.active_text().to_string();
            let delta = updated.lines().count() as isize - before_total;
            if delta != 0 {
                self.canvas_adjust_lifted_edit_range(delta);
            }
            let (lines, _) = self.wysiwym_pick_block_for_line(prev_lines.start, None, false);
            self.wysiwym_set_active_block(&rel, &updated, lines, CaretPos::LocalByte(join_local));
        }
        self.ac_reset();
        self.focus_editor(tx);
        true
    }

    /// Unified Undo (`redo = false`) and Redo (`redo = true`) in `Mode::Edit`:
    /// uses the active block's local coalesced history first, then seamlessly falls through to
    /// `App.edits[rel]`'s cross-block/cross-mode undo stack.
    pub fn wysiwym_undo(&mut self, redo: bool, tx: &mut Tx) -> bool {
        if !self.editing_wysiwym() {
            return false;
        }
        self.wysiwym_ensure_active();
        let has_local = self.wysiwym.active.as_ref().is_some_and(|ab| {
            let (u, r) = ab.edit.history_len();
            if redo { r > 0 } else { u > 0 }
        });
        if has_local {
            if let Some(ab) = self.wysiwym.active.as_mut() {
                if redo {
                    ab.edit.redo();
                } else {
                    ab.edit.undo();
                }
            }
            self.wysiwym_sync_from_edit(tx);
            self.focus_editor(tx);
            return true;
        }
        self.wysiwym_commit_active();
        if self.undo_note(redo).is_some() {
            let Some(rel) = self.active.clone() else { return true };
            let text = self.active_text().to_string();
            let focus = self.edits.get(&rel).map_or(0, |e| e.focus.min(text.len()));
            let line = md::line_col(&text, focus).0;
            let (lines, caret) = self.wysiwym_pick_block_for_line(line, Some(focus), false);
            self.wysiwym_set_active_block(&rel, &text, lines, caret);
            self.ac_reset();
            self.focus_editor(tx);
            return true;
        }
        true
    }

    /// Remaps remembered/active WYSIWYM state when a note is renamed.
    pub(crate) fn wysiwym_remap_path(&mut self, from: &str, to: &str) {
        if let Some(ab) = self.wysiwym.active.as_mut()
            && ab.rel == from
        {
            ab.rel = to.to_string();
        }
        if let Some(line) = self.wysiwym.remembered_line.remove(from) {
            self.wysiwym.remembered_line.insert(to.to_string(), line);
        }
        if let Some(byte) = self.wysiwym.remembered_byte.remove(from) {
            self.wysiwym.remembered_byte.insert(to.to_string(), byte);
        }
        if let Some(txt) = self.wysiwym.remembered_text.remove(from) {
            self.wysiwym.remembered_text.insert(to.to_string(), txt);
        }
        if let Some(m) = self.wysiwym.return_mode.remove(from) {
            self.wysiwym.return_mode.insert(to.to_string(), m);
        }
    }

    /// Clears active WYSIWYM state when switching vaults or dropping tabs.
    pub(crate) fn wysiwym_clear(&mut self) {
        self.wysiwym.active = None;
        self.wysiwym.remembered_line.clear();
        self.wysiwym.remembered_byte.clear();
        self.wysiwym.remembered_text.clear();
        self.wysiwym.return_mode.clear();
    }
}
