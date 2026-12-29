//! The edit sheet (`docs/reader-writer/behavior/edit-sheet.md`, phase 8): `e` and `E` in the
//! reader open one block, or its section, as source lines in the writer's editor over the
//! page, and save them back through Tarn's own save path. The view is `ui/sheet.rs`.

use std::ops::Range;
use std::rc::Rc;

use rune::{TextEdit, Tx};

use crate::app::{App, Mode};
use crate::layer::Layer;
use crate::blocks::Doc;

/// The editor's element key.
pub const EDITOR: &str = "sheet-editor";
/// A second Esc within this closes a changed sheet (SHEET-038).
pub const DISCARD: f64 = 2.0;
pub const CHANGED: &str = "The file changed while you were editing. Copy your text and open it again.";
pub const GONE: &str = "The note was deleted or moved. Copy your text.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    Block,
    Section,
}

/// What a sheet edits: source lines, and the blocks shown faint on either side, by index.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub lines: Range<usize>,
    pub before: Option<usize>,
    pub after: Option<usize>,
}

/// The range for blocks `first..=last` (SHEET-007 to SHEET-011). When a text selection spans
/// multiple blocks, `Scope::Block` edits every block from `first` through `last` (with the
/// neighbours outside that span as context), and `Scope::Section` covers from `first`'s section
/// through the end of `last`'s section.
pub fn pick_range(doc: &Doc, first: usize, last: usize, scope: Scope) -> Option<Pick> {
    let (first, last) = (first.min(last), first.max(last));
    let a = doc.blocks.get(first)?;
    let z = doc.blocks.get(last)?;
    if scope == Scope::Block {
        return Some(Pick {
            lines: a.lines.start..z.lines.end,
            before: first.checked_sub(1),
            after: (last + 1 < doc.blocks.len()).then_some(last + 1),
        });
    }
    let section_of = |i: usize| -> Option<Pick> {
        let b = doc.blocks.get(i)?;
        let end_all = doc.blocks.last().map_or(0, |b| b.lines.end);
        let hs = &doc.headings;
        // The nearest heading at or above the block's first line.
        let Some(h) = hs.iter().rposition(|h| h.line <= b.lines.start) else {
            // Before the first heading, or no headings at all (SHEET-010).
            return Some(match hs.first() {
                Some(head) => Pick { lines: 0..head.line, before: None, after: Some(head.index) },
                None => Pick { lines: 0..end_all, before: None, after: None },
            });
        };
        let level = hs[h].level;
        let next = hs[h + 1..].iter().find(|n| n.level <= level);
        Some(Pick {
            lines: hs[h].line..next.map_or(end_all, |n| n.line),
            before: h.checked_sub(1).map(|p| hs[p].index),
            after: next.map(|n| n.index),
        })
    };
    let mut p = section_of(first)?;
    if last > first {
        let tail = section_of(last)?;
        if tail.lines.end > p.lines.end {
            p.lines.end = tail.lines.end;
            p.after = tail.after;
        }
    }
    Some(p)
}

/// The bytes of `text` that lines `lines` occupy, without the newline after the last.
pub fn line_bytes(text: &str, lines: &Range<usize>) -> Range<usize> {
    // Line k ends at the k-th newline (from 0), or at the end of the text.
    let end = |k: usize| text.match_indices('\n').nth(k).map_or(text.len(), |(i, _)| i);
    let a = if lines.start == 0 { 0 } else { (end(lines.start - 1) + 1).min(text.len()) };
    let b = if lines.end == 0 { a } else { end(lines.end - 1) };
    a..b.max(a)
}

/// Card mini-window state when the sheet is opened on a Board task card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardView {
    pub node: crate::map::NodeId,
    pub editing: bool,
    /// True when Edit mode was entered from Preview mode (`Enter`/click -> Edit), so `Esc` and
    /// `Save` return to Preview; false when opened directly in Edit mode (`e`/`F2`/menu), so
    /// `Esc` and `Save` return straight to the board.
    pub return_to_preview: bool,
    /// When `Some(col_heading_id)`, this mini-editor creates a brand-new task card under that
    /// column heading on save (leaving disk untouched if cancelled).
    pub new_in_column: Option<crate::map::NodeId>,
}

/// An open sheet.
pub struct Sheet {
    /// The note it edits.
    pub rel: String,
    pub scope: Scope,
    pub pick: Pick,
    /// The note's blocks when the sheet opened, which the context boxes draw from, so a change
    /// underneath does not swap the neighbours shown (SHEET-008).
    pub doc: Rc<Doc>,
    /// The note's text when the sheet opened; a save checks it is still the same (SHEET-044).
    pub base: String,
    /// What the editor opened with, so Esc knows whether anything changed (SHEET-037).
    pub orig: String,
    pub edit: TextEdit,
    /// Why the last save was refused, shown in place of the key row (SHEET-047).
    pub problem: Option<&'static str>,
    /// When Esc armed a discard, paired with the text snapshot at arm time (SHEET-038).
    pub armed: Option<(f64, String)>,
    /// Present when opened from a Board task card: supports Preview <-> Edit toggle in the header.
    pub card: Option<CardView>,
    /// Live scroll state of `sheet-scroll` / `card-sheet-preview` for smooth keyboard paging.
    pub scroll: Rc<std::cell::Cell<crate::reader::HelpScroll>>,
    /// Where the card mini window's column pill is drawn, which its Move to picker hangs under.
    pub pill: rune::Live<[f32; 4]>,
    /// Mounted view scope active when this sheet opened (`Primary` for the main window).
    pub view_scope: crate::note_view::ViewScope,
}

impl App {
    /// `e` and `E` (SHEET-001 to SHEET-003, SHEET-013).
    pub fn open_sheet(&mut self, scope: Scope, tx: &mut Tx) {
        self.open_sheet_at(None, scope, tx);
    }

    /// Opens the edit sheet on the block at `at` (from a right-click menu), else the selected
    /// block(s), else the hovered or top visible block.
    pub fn open_sheet_at(&mut self, at: Option<usize>, scope: Scope, tx: &mut Tx) {
        let Some(rel) = self.active.clone() else { return };
        if self.mode != Mode::Preview || self.note_locked(&rel) {
            return;
        }
        let doc = self.doc();
        let Some((first, last)) = at.and_then(|l| doc.blocks.iter().position(|b| b.lines.start == l).map(|i| (i, i))).or_else(|| self.sheet_blocks(&doc, tx)) else {
            return;
        };
        let Some(pick) = pick_range(&doc, first, last, scope) else { return };
        self.show_sheet(pick, scope, tx);
    }

    /// The sheet on source lines `lines` of the note shown, from the map or lightbox (MAP-020).
    pub fn open_sheet_lines(&mut self, lines: Range<usize>, scope: Scope, tx: &mut Tx) {
        if !matches!(self.mode, Mode::Map | Mode::Preview | Mode::Board) || self.active_locked() {
            return;
        }
        let pick = if self.mode == Mode::Preview {
            let doc = self.doc();
            doc.blocks
                .iter()
                .position(|b| b.lines.start == lines.start)
                .and_then(|i| pick_range(&doc, i, i, scope))
                .unwrap_or(Pick { lines, before: None, after: None })
        } else {
            Pick { lines, before: None, after: None }
        };
        self.show_sheet(pick, scope, tx);
    }

    /// Opens the card/node mini window on `node` covering `lines`, starting in either Preview mode
    /// (`editing = false`) or Edit mode (`editing = true`). Works in both Board and Map modes.
    pub fn open_card_sheet(&mut self, node: crate::map::NodeId, lines: Range<usize>, editing: bool, tx: &mut Tx) {
        let allowed = match self.mode {
            Mode::Board => self.board_editable(),
            Mode::Map => !self.active_locked(),
            _ => false,
        };
        if !allowed {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let doc = self.doc();
        let base = self.active_text().to_string();
        let pick = Pick { lines, before: None, after: None };
        let orig = base[line_bytes(&base, &pick.lines)].to_string();
        let mut edit = TextEdit::new(orig.clone());
        let end = orig.len();
        edit.set_selection(end, end);
        self.reader.pending = None;
        self.ac_reset();
        self.open_layer(
            Layer::Sheet(Box::new(Sheet {
                rel,
                scope: Scope::Block,
                pick,
                doc,
                base,
                orig,
                edit,
                problem: None,
                armed: None,
                card: Some(CardView { node, editing, return_to_preview: false, new_in_column: None }),
                scroll: Rc::new(std::cell::Cell::new(crate::reader::HelpScroll::default())),
                pill: rune::Live::new([0.0; 4]),
                view_scope: self.current_view_scope(),
            })),
            tx,
        );
        tx.clear_text_selection();
        if editing {
            tx.focus(EDITOR, false);
        } else {
            tx.focus("card-sheet-focus", false);
        }
    }

    /// Positions the caret on a freshly indented body line under a newly created Kanban task card
    /// (after composer `Shift+Enter`), keeping `orig` in sync so immediate `Esc` discards cleanly.
    pub(crate) fn sheet_seed_task_body(&mut self) {
        let Some(sh) = self.sheet_mut() else { return };
        let first_line = sh.orig.lines().next().unwrap_or("");
        let indent = crate::writer::task_body_indent(first_line).unwrap_or_else(|| "  ".to_string());
        let seeded = format!("{}\n{indent}", sh.orig);
        let end = seeded.len();
        sh.orig = seeded.clone();
        sh.edit = TextEdit::new(seeded);
        sh.edit.set_selection(end, end);
    }

    /// Opens the Board card mini editor seeded with `"- [ ] "` and the caret positioned right
    /// after `"- [ ] "` so typing immediately names a new task in column `col_heading`.
    pub fn open_new_card_sheet(&mut self, col_heading: crate::map::NodeId, tx: &mut Tx) {
        if !self.board_editable() {
            return;
        }
        let Some(rel) = self.active.clone() else { return };
        let t = self.map_tree();
        let Some(hi) = t.find(col_heading) else { return };
        if !crate::board::is_heading(&t, hi) {
            return;
        }
        const SEED: &str = "- [ ] ";
        let doc = self.doc();
        let base = self.active_text().to_string();
        let at = t.nodes[hi].own.end;
        let pick = Pick { lines: at..at, before: None, after: None };
        let orig = SEED.to_string();
        let mut edit = TextEdit::new(orig.clone());
        edit.set_selection(SEED.len(), SEED.len());
        self.reader.pending = None;
        self.ac_reset();
        self.open_layer(
            Layer::Sheet(Box::new(Sheet {
                rel,
                scope: Scope::Block,
                pick,
                doc,
                base,
                orig,
                edit,
                problem: None,
                armed: None,
                card: Some(CardView {
                    node: col_heading,
                    editing: true,
                    return_to_preview: false,
                    new_in_column: Some(col_heading),
                }),
                scroll: Rc::new(std::cell::Cell::new(crate::reader::HelpScroll::default())),
                pill: rune::Live::new([0.0; 4]),
                view_scope: self.current_view_scope(),
            })),
            tx,
        );
        tx.clear_text_selection();
        tx.focus(EDITOR, false);
    }

    /// Switches an open Board card mini window from Preview mode into Edit mode, snapshotting the
    /// live node lines so conflict checks and undo stay exact.
    pub fn sheet_enter_edit(&mut self, tx: &mut Tx) {
        let Some(view_scope) = self.sheet().map(|sh| sh.view_scope.clone()) else { return };
        self.in_view(&view_scope, |s| s.sheet_enter_edit_inner(tx));
    }

    fn sheet_enter_edit_inner(&mut self, tx: &mut Tx) {
        let Some(node_id) = self.sheet().and_then(|sh| sh.card.filter(|c| !c.editing).map(|c| c.node)) else {
            return;
        };
        let t = self.map_tree();
        let Some(i) = t.find(node_id) else {
            self.close_layer(tx);
            return;
        };
        let lines = t.nodes[i].span.clone();
        let base = self.active_text().to_string();
        let orig = base[line_bytes(&base, &lines)].to_string();
        let mut edit = TextEdit::new(orig.clone());
        let end = orig.len();
        edit.set_selection(end, end);
        let doc = self.doc();
        if let Some(sh) = self.sheet_mut() {
            sh.pick.lines = lines;
            sh.doc = doc;
            sh.base = base;
            sh.orig = orig;
            sh.edit = edit;
            sh.problem = None;
            sh.armed = None;
            sh.scroll.set(crate::reader::HelpScroll::default());
            if let Some(c) = sh.card.as_mut() {
                c.editing = true;
                c.return_to_preview = true;
            }
        }
        tx.clear_text_selection();
        self.ac_reset();
        tx.focus(EDITOR, false);
    }

    /// After change `s` turned map `old` into `t`: a card mini window in Preview follows its node,
    /// and takes the note's new text, so it shows the card as it now is and Edit opens on it.
    pub(crate) fn sheet_follow(&mut self, old: &crate::map::Tree, t: &crate::map::Tree, s: &crate::map::Splice) {
        let Some(id) = self.sheet().and_then(|sh| sh.card).filter(|c| !c.editing).map(|c| c.node) else { return };
        let Some(id) = crate::map::follow(old, t, s, id) else { return };
        let text = self.active_text().to_string();
        let doc = self.doc();
        let Some(sh) = self.sheet_mut() else { return };
        if let Some(c) = sh.card.as_mut() {
            c.node = id;
        }
        if let Some(i) = t.find(id) {
            sh.pick.lines = t.nodes[i].span.clone();
            sh.orig = text[line_bytes(&text, &sh.pick.lines)].to_string();
            sh.edit = TextEdit::new(sh.orig.clone());
        }
        sh.base = text;
        sh.doc = doc;
    }

    /// The task card or task node a card mini window in Preview shows: what its column pill,
    /// tags and their keys act on (BRD-027).
    fn sheet_task(&self) -> Option<crate::map::NodeId> {
        let card = self.sheet()?.card.filter(|c| !c.editing && c.new_in_column.is_none())?;
        let t = self.map_tree();
        crate::board::is_task(&t, t.find(card.node)?).then_some(card.node)
    }

    /// The column pill, or `board.move-to-column` in the card mini window: the Move to picker
    /// for its card, under the pill and over the window, which stays open (BRD-027). On the map
    /// it is the heading picker for a task node.
    pub fn sheet_move_menu(&mut self, tx: &mut Tx) {
        let Some(view_scope) = self.sheet().map(|sh| sh.view_scope.clone()) else { return };
        self.in_view(&view_scope, |s| {
            let Some(id) = s.sheet_task() else { return };
            let r = s.sheet().map_or([0.0; 4], |sh| sh.pill.get());
            let at = (r[0], r[1] + r[3] + crate::ui::tokens::space::PX_4);
            match s.mode {
                Mode::Board => s.board_open_move_menu(id, at, tx),
                Mode::Map => s.map_open_move_menu(id, at, tx),
                _ => {}
            }
        });
    }

    /// The `Tag` button, or `board.tags` in the card mini window: the Tag Picker for its card,
    /// over the window, which shows the tags it sets once it closes (BRD-027).
    pub fn sheet_tag_picker(&mut self, tx: &mut Tx) {
        let Some(view_scope) = self.sheet().map(|sh| sh.view_scope.clone()) else { return };
        self.in_view(&view_scope, |s| {
            if s.mode != Mode::Board {
                return;
            }
            if let Some(id) = s.sheet_task() {
                let by_keys = tx.by_keys();
                s.board_open_tag_picker_for(vec![id], tx);
                // Opened by keys, the field shows the keyboard is there, so the window's control
                // that opened it shows its ring again when the keyboard comes back.
                if by_keys {
                    tx.focus("tag-picker-input", true);
                }
            }
        });
    }

    fn show_sheet(&mut self, pick: Pick, scope: Scope, tx: &mut Tx) {
        let Some(rel) = self.active.clone() else { return };
        let doc = self.doc();
        let base = self.active_text().to_string();
        let orig = base[line_bytes(&base, &pick.lines)].to_string();
        let mut edit = TextEdit::new(orig.clone());
        edit.set_selection(0, 0);
        self.reader.pending = None;
        self.ac_reset();
        self.open_layer(
            Layer::Sheet(Box::new(Sheet {
                rel,
                scope,
                pick,
                doc,
                base,
                orig,
                edit,
                problem: None,
                armed: None,
                card: None,
                scroll: Rc::new(std::cell::Cell::new(crate::reader::HelpScroll::default())),
                pill: rune::Live::new([0.0; 4]),
                view_scope: self.current_view_scope(),
            })),
            tx,
        );
        tx.clear_text_selection();
        tx.focus(EDITOR, false);
    }

    /// The block(s) holding the active text selection, else the block under the pointer, else the
    /// top one (SHEET-002).
    fn sheet_blocks(&self, doc: &Doc, tx: &Tx) -> Option<(usize, usize)> {
        if let Some(span) = self.selected_block_span(doc, tx) {
            return Some(span);
        }
        if let Some(l) = self.reader.hover
            && let Some(i) = doc.blocks.iter().position(|b| b.lines.start == l)
        {
            return Some((i, i));
        }
        Some(self.top()).filter(|&i| i < doc.blocks.len()).map(|i| (i, i))
    }

    /// Ctrl+Enter and Ctrl+S (SHEET-033, SHEET-044 to SHEET-048). For a Board card mini window,
    /// saves through the exact `map_replace` + `flush_notes` path and returns to Preview mode on
    /// the updated card.
    pub fn sheet_save(&mut self, tx: &mut Tx) {
        let Some(view_scope) = self.sheet().map(|sh| sh.view_scope.clone()) else { return };
        self.in_view(&view_scope, |s| s.sheet_save_inner(tx));
    }

    fn sheet_save_inner(&mut self, tx: &mut Tx) {
        let Some((rel, card)) = self.sheet().map(|sh| (sh.rel.clone(), sh.card)) else { return };
        if card.is_some_and(|c| !c.editing) {
            return;
        }
        let gone = !self.files().contains_key(&rel)
            || (self.active_view == crate::note_view::ViewId::Primary && !self.tabs.contains(&rel));
        let now = self.note_text(&rel).map(str::to_string);
        let Some(sh) = self.sheet_mut() else { return };
        if gone {
            sh.problem = Some(GONE);
            return;
        }
        if now.as_deref() != Some(sh.base.as_str()) {
            sh.problem = Some(CHANGED);
            return;
        }
        let (lines, r) = (sh.pick.lines.clone(), line_bytes(&sh.base, &sh.pick.lines));
        let with = sh.edit.text.clone();
        if let Some(card) = card {
            if card.new_in_column.is_none() && with == sh.orig {
                if card.return_to_preview {
                    sh.card = Some(CardView { editing: false, ..card });
                    sh.problem = None;
                    sh.armed = None;
                    tx.focus("card-sheet-focus", false);
                } else {
                    self.close_layer(tx);
                    self.keys_to_note(tx);
                }
                return;
            }
            if let Some(col_id) = card.new_in_column {
                if with.trim().is_empty() {
                    self.close_layer(tx);
                    self.keys_to_note(tx);
                    return;
                }
                let old_tree = self.map_tree();
                let old_text = self.active_text().to_string();
                let Some(col_idx) = old_tree.find(col_id) else {
                    self.close_layer(tx);
                    return;
                };
                let Some(splice) = crate::board::new_task_splice(&old_text, &old_tree, col_idx, &with) else {
                    self.close_layer(tx);
                    return;
                };
                let focus_line = splice.focus.unwrap_or(splice.lines.start);
                self.board_apply(&old_tree, &splice, tx);
                self.flush_notes();
                let new_tree = self.map_tree();
                self.toast("Saved", tx);
                let at = new_tree.at_line(focus_line);
                if crate::board::is_task(&new_tree, at) {
                    self.board_select(new_tree.nodes[at].id);
                }
                self.close_layer(tx);
                self.keys_to_note(tx);
                return;
            }
            let old_tree = self.map_tree();
            let old_text = self.active_text().to_string();
            let splice = crate::map::Splice {
                focus: Some(lines.start),
                lines: lines.clone(),
                with: with.split('\n').map(str::to_string).collect(),
                moved: None,
            };
            if self.mode == Mode::Board {
                self.board_apply(&old_tree, &splice, tx);
            } else {
                self.map_apply_splice(&old_tree, &splice);
            }
            self.flush_notes();
            let new_text = self.active_text().to_string();
            let new_tree = self.map_tree();
            let diff = crate::map::diff(&old_text, &new_text);
            self.toast("Saved", tx);
            if !matches!(self.mode, Mode::Board | Mode::Map) {
                self.close_layer(tx);
                return;
            }
            let next_node = crate::map::follow(&old_tree, &new_tree, &diff, card.node)
                .and_then(|id| new_tree.find(id))
                .or_else(|| {
                    let at = new_tree.at_line(lines.start);
                    let ok = if self.mode == Mode::Board {
                        crate::board::is_task(&new_tree, at) || crate::board::is_heading(&new_tree, at)
                    } else {
                        at < new_tree.nodes.len()
                    };
                    ok.then_some(at)
                });
            let valid = next_node.is_some_and(|ni| {
                if self.mode == Mode::Board {
                    crate::board::is_task(&new_tree, ni) || crate::board::is_heading(&new_tree, ni)
                } else {
                    ni < new_tree.nodes.len()
                }
            });
            if let Some(ni) = next_node
                && valid
            {
                let next_id = new_tree.nodes[ni].id;
                if self.mode == Mode::Board {
                    self.board_select(next_id);
                } else if let Some(v) = self.map_view_mut() {
                    v.selected = next_id;
                }
                if card.return_to_preview {
                    let next_lines = new_tree.nodes[ni].span.clone();
                    let next_orig = new_text[line_bytes(&new_text, &next_lines)].to_string();
                    let doc = self.doc();
                    if let Some(sh) = self.sheet_mut() {
                        sh.pick.lines = next_lines;
                        sh.doc = doc;
                        sh.base = new_text;
                        sh.orig = next_orig.clone();
                        sh.edit = TextEdit::new(next_orig);
                        sh.problem = None;
                        sh.armed = None;
                        sh.card = Some(CardView { node: next_id, editing: false, return_to_preview: false, new_in_column: None });
                    }
                    tx.focus("card-sheet-focus", false);
                } else {
                    self.close_layer(tx);
                    self.keys_to_note(tx);
                }
            } else {
                self.close_layer(tx);
                self.keys_to_note(tx);
            }
            return;
        }
        self.close_layer(tx);
        // One step in the note's source history (edit-sheet.md, open questions).
        if matches!(self.mode, Mode::Map | Mode::Board) && self.active.as_deref() == Some(rel.as_str()) {
            self.map_replace(lines, &with, tx);
        } else if self.mode == Mode::Preview && self.active.as_deref() == Some(rel.as_str()) {
            let old_doc = self.doc();
            let old_keys = self.snapshot_row_keys(&old_doc);
            self.splice_note(&rel, r, &with);
            let new_end = lines.start + with.split('\n').count();
            self.reconcile_preview_keys(&old_doc, &old_keys, Some((lines.clone(), lines.start..new_end)), tx);
        } else {
            self.splice_note(&rel, r, &with);
        }
        // Written at once, so "Saved" is true by the time anyone looks (open questions).
        self.flush_notes();
        self.toast("Saved", tx);
        if matches!(self.mode, Mode::Map | Mode::Board) {
            self.keys_to_note(tx);
        } else {
            tx.blur();
        }
    }

    /// Smoothly scrolls the open sheet (`sheet-scroll` or `card-sheet-preview`) for `Up`, `Down`,
    /// `PageUp`, `PageDown`, `Home`, and `End`.
    pub fn scroll_sheet(&mut self, key: rune::Key, live_only: bool, tx: &mut Tx) -> bool {
        use rune::{Key, Spring};
        let Some((scroll_key, scroll_cell)) = self.sheet().map(|sh| {
            let k = if sh.card.is_some_and(|c| !c.editing) { "card-sheet-preview" } else { "sheet-scroll" };
            (k, sh.scroll.clone())
        }) else {
            return false;
        };
        let mut st = scroll_cell.get();
        let [_, max, vh, _] = st.pos;
        if max <= 0.5 {
            if live_only {
                tx.live_only();
            }
            return matches!(key, Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End);
        }
        let now = tx.clock();
        let line = crate::reader::line_step(self.b());
        let page = if vh > 0.0 { crate::reader::page_step(self.b(), vh) } else { 240.0 };
        let raw = match key {
            Key::Down => st.step_from(line, now) + line,
            Key::Up => (st.step_from(-line, now) - line).max(0.0),
            Key::PageDown => st.step_from(page, now) + page,
            Key::PageUp => (st.step_from(-page, now) - page).max(0.0),
            Key::Home => 0.0,
            Key::End => max,
            _ => return false,
        };
        let to = raw.clamp(0.0, max);
        st.glide = Some((to, now));
        scroll_cell.set(st);
        if crate::motion::reduced() {
            tx.scroll_to_instant(scroll_key, 0.0, to);
        } else {
            let spring = if matches!(key, Key::Home | Key::End) { Spring::new(0.24, 0.0) } else { Spring::new(0.16, 0.0) };
            tx.scroll_to_with(scroll_key, 0.0, to, spring);
        }
        if live_only {
            tx.live_only();
        }
        true
    }

    /// Esc (SHEET-037 to SHEET-039): closes a preview card mini window or unchanged sheet; in a
    /// card mini window's Edit mode, discards (after arming if dirty) back to Preview when entered
    /// from Preview, or straight back to the board when opened directly in Edit mode.
    pub fn sheet_escape(&mut self, tx: &mut Tx) {
        let now = self.now.get();
        let Some(view_scope) = self.sheet().map(|sh| sh.view_scope.clone()) else { return };
        let Some(sh) = self.sheet_mut() else { return };
        if let Some(card) = sh.card {
            if !card.editing {
                self.close_layer(tx);
                if view_scope.is_primary() {
                    self.keys_to_note(tx);
                }
                return;
            }
            let armed = sh.armed.as_ref().is_some_and(|(at, txt)| now - *at < DISCARD && *txt == sh.edit.text);
            if sh.edit.text == sh.orig || armed {
                if card.return_to_preview {
                    sh.edit = TextEdit::new(sh.orig.clone());
                    sh.armed = None;
                    sh.problem = None;
                    sh.card = Some(CardView { node: card.node, editing: false, return_to_preview: false, new_in_column: None });
                    tx.focus("card-sheet-focus", false);
                } else {
                    self.close_layer(tx);
                    if view_scope.is_primary() {
                        self.keys_to_note(tx);
                    }
                }
            } else {
                sh.armed = Some((now, sh.edit.text.clone()));
                tx.wake_after(std::time::Duration::from_secs_f64(DISCARD + 0.05));
            }
            return;
        }
        let armed = sh.armed.as_ref().is_some_and(|(at, txt)| now - *at < DISCARD && *txt == sh.edit.text);
        if sh.edit.text == sh.orig || armed {
            self.close_layer(tx);
            if view_scope.is_primary() {
                tx.blur();
            }
        } else {
            sh.armed = Some((now, sh.edit.text.clone()));
            tx.wake_after(std::time::Duration::from_secs_f64(DISCARD + 0.05));
        }
    }

    /// Copies the sheet's current text to the clipboard (used from the conflict/deleted error row).
    pub fn sheet_copy(&mut self, tx: &mut Tx) {
        let Some(txt) = self.sheet().map(|sh| sh.edit.text.clone()) else { return };
        tx.copy(txt);
        self.toast("Copied", tx);
    }

    /// The armed discard lapses (SHEET-038). True when it did.
    pub(crate) fn expire_sheet(&mut self, t: f64) -> bool {
        match self.sheet_mut() {
            Some(sh) if sh.armed.as_ref().is_some_and(|(at, _)| t - *at >= DISCARD) => {
                sh.armed = None;
                true
            }
            _ => false,
        }
    }

    /// The editor the writer's editing keys act on: the sheet's while it is open.
    pub fn sheet_edit(&mut self) -> Option<&mut TextEdit> {
        self.sheet_mut().map(|s| &mut s.edit)
    }

    /// The sheet's field, for its edit hook, which can still run in the frame the sheet
    /// closes; that last edit lands in a scratch field.
    pub fn sheet_field(&mut self) -> &mut TextEdit {
        if self.sheet().is_some() {
            return self.sheet_edit().expect("checked above");
        }
        self.field("sheet-closed", String::new)
    }
}
