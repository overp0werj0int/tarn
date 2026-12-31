//! The edit sheet (`docs/reader-writer/behavior/edit-sheet.md`, phase 8): `e` and `E` in the
//! reader open one block, or its section, over the page, and save it back through Tarn's own
//! save path; the board and the map open their cards the same way. The view is `ui/sheet.rs`.
//!
//! The sheet's text is a draft: `App` reads and writes it by a path of its own (`draft_path`), as
//! it does a note, so Tarn's Edit view (`ViewId::Sheet`) runs on it unchanged and no file is
//! touched until the sheet saves. Ctrl+E shows the same draft as Markdown source.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use rune::{TextEdit, Tx};

use crate::app::{App, Mode};
use crate::layer::Layer;
use crate::blocks::{Doc, Kind};
use crate::note_view::{NoteViewSpec, ViewId, ViewSlot};

/// The editor's element key.
pub const EDITOR: &str = "sheet-editor";
/// A second Esc within this closes a changed sheet (SHEET-038).
pub const DISCARD: f64 = 2.0;
pub const CHANGED: &str = "The file changed while you were editing. Copy your text and open it again.";
pub const GONE: &str = "The note was deleted or moved. Copy your text.";
const DISCARD_ASK: &str = "Press again to discard your edit";
/// The Edit view's mark over the blocks the sheet was opened for.
pub const FOCUS_TOP: &str = "sheet-focus-top";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    Block,
    Section,
}

/// What a sheet edits: source lines, and those of them it was opened for. The rest are the
/// blocks on either side, which edit too but stand back (SHEET-008).
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub lines: Range<usize>,
    pub focus: Range<usize>,
}

impl Pick {
    /// `lines` with nothing on either side.
    fn alone(lines: Range<usize>) -> Self {
        Pick { focus: lines.clone(), lines }
    }

    /// `focus` with the block before it and the block after it. A rule has no text to edit, so
    /// the block past it comes too; that also keeps a draft from starting with a `---` that would
    /// read as front matter. With no block before, the draft starts where the note does.
    fn with_neighbours(doc: &Doc, focus: Range<usize>) -> Self {
        let text = |b: &&crate::blocks::Block| !matches!(b.kind, Kind::Rule);
        let above = doc.blocks.iter().filter(|b| b.lines.end <= focus.start);
        let below = doc.blocks.iter().filter(|b| b.lines.start >= focus.end);
        // By line, as the footnotes block comes last wherever its lines are.
        let start = above.filter(text).max_by_key(|b| b.lines.end).map_or(0, |b| b.lines.start);
        let end = below
            .clone()
            .filter(text)
            .min_by_key(|b| b.lines.start)
            .or_else(|| below.max_by_key(|b| b.lines.end))
            .map_or(focus.end, |b| b.lines.end);
        Pick { lines: start..end, focus }
    }
}

/// The range for blocks `first..=last` (SHEET-007 to SHEET-011). When a text selection spans
/// multiple blocks, `Scope::Block` covers every block from `first` through `last`, and
/// `Scope::Section` from `first`'s section through the end of `last`'s section.
pub fn pick_range(doc: &Doc, first: usize, last: usize, scope: Scope) -> Option<Pick> {
    let (first, last) = (first.min(last), first.max(last));
    let a = doc.blocks.get(first)?;
    let z = doc.blocks.get(last)?;
    if scope == Scope::Block {
        return Some(Pick::with_neighbours(doc, a.lines.start..z.lines.end));
    }
    let section_of = |i: usize| -> Option<Range<usize>> {
        let b = doc.blocks.get(i)?;
        // Not the last block's: footnotes are drawn last wherever their lines are.
        let end_all = doc.blocks.iter().map(|b| b.lines.end).max().unwrap_or(0);
        let hs = &doc.headings;
        // The nearest heading at or above the block's first line.
        let Some(h) = hs.iter().rposition(|h| h.line <= b.lines.start) else {
            // Before the first heading, or no headings at all (SHEET-010).
            return Some(0..hs.first().map_or(end_all, |head| head.line));
        };
        let level = hs[h].level;
        let next = hs[h + 1..].iter().find(|n| n.level <= level);
        Some(hs[h].line..next.map_or(end_all, |n| n.line))
    };
    let mut lines = section_of(first)?;
    if last > first {
        lines.end = lines.end.max(section_of(last)?.end);
    }
    Some(Pick::with_neighbours(doc, lines))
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

/// Where the blocks a sheet was opened for are in its draft, as `text` had them.
struct Focus {
    text: String,
    at: Range<usize>,
}

impl Focus {
    /// Moves along with the edit that made the draft `now`: what is typed at either end of the
    /// blocks is part of them.
    fn follow(&mut self, now: &str) {
        if self.text == now {
            return;
        }
        let (a, old, new) = crate::wysiwym::utf8_diff(&self.text, now);
        let moved = |at: usize| at + new - old;
        let start = if self.at.start <= a { self.at.start } else if self.at.start >= old { moved(self.at.start) } else { a };
        let end = if self.at.end < a { self.at.end } else if self.at.end >= old { moved(self.at.end) } else { new };
        self.at = start..end.max(start);
        self.text = now.to_string();
    }
}

/// Where the blocks a sheet was opened for are drawn, from `top` to `end`, in a text that is
/// `all` tall from `start`, so the card is as tall as they need and opens on them (SHEET-019).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub start: f32,
    pub top: f32,
    pub end: f32,
    pub all: f32,
}

/// An open sheet.
pub struct Sheet {
    /// The note it edits.
    pub rel: String,
    pub scope: Scope,
    pub pick: Pick,
    /// The part of the draft the sheet was opened for, when blocks around it are in it too.
    focus: Option<RefCell<Focus>>,
    pub place: Cell<Place>,
    /// When it opened. Until the reader does something after that, the scroll area holds the
    /// place it opened at (`App::sheet_placed`); a scroll by hand clears it.
    pub opened: Rc<Cell<Option<f64>>>,
    /// The note's text when the sheet opened; a save checks it is still the same (SHEET-044).
    pub base: String,
    /// What the editor opened with, so Esc knows whether anything changed (SHEET-037).
    pub orig: String,
    /// The draft: the whole text a save writes back, less `indent`.
    pub edit: TextEdit,
    /// Markdown source, instead of Tarn's Edit view on the draft (SHEET-051).
    pub source: bool,
    /// What every line of the opened source starts with, for an item nested in a list. The draft
    /// goes without it, or it would read as a code block.
    pub indent: String,
    /// Counts the draft's changes, for the caches keyed by a note's text.
    ver: u64,
    /// When Esc armed a discard, paired with the text snapshot at arm time (SHEET-038).
    pub armed: Option<(f64, String)>,
    /// Present when opened from a Board task card: supports Preview <-> Edit toggle in the header.
    pub card: Option<CardView>,
    /// Live scroll state of `sheet-scroll` / `card-sheet-preview` for smooth keyboard paging.
    pub scroll: Rc<Cell<crate::reader::HelpScroll>>,
    /// Where the card mini window's column pill is drawn, which its Move to picker hangs under.
    pub pill: rune::Live<[f32; 4]>,
    /// Mounted view scope active when this sheet opened (`Primary` for the main window).
    pub view_scope: crate::note_view::ViewScope,
}

/// Marks the path of a sheet's draft; no file's path holds it.
const DRAFT: char = '\0';

/// The path the draft of a sheet on `rel` goes by: in the same folder, so its images and links
/// resolve as the note's do.
fn draft_path(rel: &str) -> String {
    let at = rel.rfind('/').map_or(0, |i| i + 1);
    format!("{}{DRAFT}{}", &rel[..at], &rel[at..])
}

/// The spaces and tabs every line with text in `text` starts with, when its first line has some.
fn shared_indent(text: &str) -> &str {
    let first = text.split('\n').next().unwrap_or("");
    let indent = &first[..first.len() - first.trim_start_matches([' ', '\t']).len()];
    let shared = first.len() > indent.len() && text.split('\n').all(|ln| ln.is_empty() || ln.starts_with(indent));
    if shared { indent } else { "" }
}

impl Sheet {
    fn new(rel: String, scope: Scope, pick: Pick, base: String, text: &str, view_scope: crate::note_view::ViewScope) -> Self {
        let mut sh = Sheet {
            rel,
            scope,
            pick,
            focus: None,
            place: Cell::default(),
            opened: Rc::default(),
            base,
            orig: String::new(),
            edit: TextEdit::new(""),
            source: false,
            indent: String::new(),
            ver: 0,
            armed: None,
            card: None,
            scroll: Rc::new(Cell::new(crate::reader::HelpScroll::default())),
            pill: rune::Live::new([0.0; 4]),
            view_scope,
        };
        sh.load(text);
        sh
    }

    /// Takes `text`, source lines of the note, as the draft it opens with.
    fn load(&mut self, text: &str) {
        // Only an item on its own can read as code for its indent.
        let indent = if self.pick.lines == self.pick.focus { shared_indent(text) } else { "" };
        self.orig = text.split('\n').map(|ln| ln.strip_prefix(indent).unwrap_or(ln)).collect::<Vec<_>>().join("\n");
        self.indent = indent.to_string();
        self.edit = TextEdit::new(self.orig.clone());
        self.ver += 1;
        self.source = false;
        self.armed = None;
        let Pick { lines, focus } = &self.pick;
        self.focus = (lines != focus).then(|| {
            let at = line_bytes(&self.orig, &(focus.start - lines.start..focus.end - lines.start));
            RefCell::new(Focus { text: self.orig.clone(), at })
        });
    }

    /// The bytes of the draft the sheet was opened for, wherever edits have moved them; None when
    /// that is all of it.
    pub fn focus(&self) -> Option<Range<usize>> {
        let mut focus = self.focus.as_ref()?.borrow_mut();
        focus.follow(&self.edit.text);
        Some(focus.at.clone())
    }

    /// `focus` as lines of the draft.
    pub fn focus_lines(&self) -> Option<Range<usize>> {
        let at = self.focus()?;
        let line = |b: usize| crate::md::line_col(&self.edit.text, b).0;
        Some(line(at.start)..line(at.end) + 1)
    }

    /// The bytes Ctrl+A stops at with the caret at byte `at`: the blocks the sheet was opened for,
    /// or the neighbour the caret is in, so typing over them never takes a block along that the
    /// reader did not mean.
    fn part(&self, at: usize) -> Range<usize> {
        let text = self.edit.text.as_str();
        match self.focus() {
            Some(f) if at < f.start => 0..text[..f.start].trim_end_matches('\n').len(),
            Some(f) if at > f.end => text.len() - text[f.end..].trim_start_matches('\n').len()..text.len(),
            Some(f) => f,
            None => 0..text.len(),
        }
    }

    /// What Copy takes when a save is refused: the blocks the sheet was opened for, or the whole
    /// draft once a block beside them has changed too.
    fn copy_text(&self) -> &str {
        let text = self.edit.text.as_str();
        let Some(at) = self.focus() else { return text };
        let lines = self.pick.focus.start - self.pick.lines.start..self.pick.focus.end - self.pick.lines.start;
        let was = line_bytes(&self.orig, &lines);
        let same = text[..at.start] == self.orig[..was.start] && text[at.end..] == self.orig[was.end..];
        if same { &text[at] } else { text }
    }

    /// The draft as source lines of the note. The Edit view leaves blank lines after a block it
    /// opened and nothing was typed in; they are not the note's.
    fn source_text(&self) -> String {
        let mut text = self.edit.text.as_str();
        if !self.source && !self.orig.ends_with('\n') {
            while let Some((head, last)) = text.rsplit_once('\n') {
                if !last.trim().is_empty() {
                    break;
                }
                text = head;
            }
        }
        text.split('\n').map(|ln| if ln.is_empty() { String::new() } else { format!("{}{ln}", self.indent) }).collect::<Vec<_>>().join("\n")
    }

    /// The Edit view of the draft, `size` wide and high.
    pub fn edit_view(&self, size: [f32; 2]) -> NoteViewSpec {
        NoteViewSpec::sheet(draft_path(&self.rel), size)
    }
}

impl App {
    /// The open sheet's draft and its version, when `rel` is the draft's path.
    pub(crate) fn draft_text(&self, rel: &str) -> Option<(&str, u64)> {
        let sh = rel.contains(DRAFT).then(|| self.sheet()).flatten()?;
        (rel == draft_path(&sh.rel)).then_some((sh.edit.text.as_str(), sh.ver))
    }

    /// Gives the open sheet's draft the text `text`. False when `rel` is not the draft's path.
    pub(crate) fn set_draft(&mut self, rel: &str, text: &str) -> bool {
        if self.draft_text(rel).is_none() {
            return false;
        }
        if let Some(sh) = self.sheet_mut()
            && sh.edit.text != text
        {
            sh.edit.replace_text(text.to_string());
            sh.ver += 1;
        }
        true
    }

    /// Runs `f` in the sheet's Edit view, when a sheet is open.
    pub(crate) fn in_sheet<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if self.active_view == ViewId::Sheet {
            return Some(f(self));
        }
        let scope = self.sheet()?.edit_view([600.0, 400.0]).scope();
        Some(self.in_view(&scope, f))
    }

    /// The sheet's Edit view starts on the draft as it is, its undo history kept, with the caret
    /// at byte `at`.
    fn sheet_mount_edit(&mut self, at: usize) {
        let Some(sh) = self.sheet_mut() else { return };
        sh.source = false;
        let edit = (draft_path(&sh.rel), sh.edit.clone());
        self.view_slots.insert(ViewId::Sheet, ViewSlot { source_edit: Some(edit), ..Default::default() });
        self.in_sheet(|s| s.wysiwym_place(at));
        self.ac_reset();
    }

    /// Ctrl+E and Ctrl+Shift+E in the sheet: the draft as Markdown source, or in the Edit view
    /// (SHEET-051). The caret and the undo history go along.
    pub fn sheet_show_source(&mut self, source: bool, tx: &mut Tx) {
        if !self.sheet_editing() || self.sheet().is_none_or(|sh| sh.source == source) {
            return;
        }
        if source {
            let caret = self.in_sheet(|s| {
                s.wysiwym_commit_active();
                s.wysiwym_caret_global()
            });
            let edit = self.view_slots.remove(&ViewId::Sheet).and_then(|slot| slot.source_edit);
            let Some(sh) = self.sheet_mut() else { return };
            if let Some((_, e)) = edit.filter(|(_, e)| e.text == sh.edit.text) {
                sh.edit = e;
            }
            if let Some((a, f)) = caret.flatten() {
                sh.edit.set_selection(a, f);
            }
            sh.source = true;
            self.ac_reset();
        } else {
            let at = self.sheet().map_or(0, |sh| sh.edit.focus);
            self.sheet_mount_edit(at);
        }
        crate::motion::land_if_keyed(tx);
        tx.focus(EDITOR, false);
    }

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
                .unwrap_or_else(|| Pick::alone(lines))
        } else {
            Pick::alone(lines)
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
        let base = self.active_text().to_string();
        let pick = Pick::alone(lines);
        let text = base[line_bytes(&base, &pick.lines)].to_string();
        let mut sh = Sheet::new(rel, Scope::Block, pick, base, &text, self.current_view_scope());
        sh.card = Some(CardView { node, editing, return_to_preview: false, new_in_column: None });
        self.reader.pending = None;
        self.ac_reset();
        self.open_layer(Layer::Sheet(Box::new(sh)), tx);
        tx.clear_text_selection();
        if editing {
            self.sheet_mount_edit(usize::MAX);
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
        sh.ver += 1;
        self.sheet_mount_edit(end);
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
        let base = self.active_text().to_string();
        let at = t.nodes[hi].own.end;
        let pick = Pick::alone(at..at);
        let mut sh = Sheet::new(rel, Scope::Block, pick, base, SEED, self.current_view_scope());
        sh.card = Some(CardView { node: col_heading, editing: true, return_to_preview: false, new_in_column: Some(col_heading) });
        self.reader.pending = None;
        self.ac_reset();
        self.open_layer(Layer::Sheet(Box::new(sh)), tx);
        self.sheet_mount_edit(SEED.len());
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
        let text = base[line_bytes(&base, &lines)].to_string();
        if let Some(sh) = self.sheet_mut() {
            sh.pick = Pick::alone(lines);
            sh.base = base;
            sh.load(&text);
            sh.scroll.set(crate::reader::HelpScroll::default());
            if let Some(c) = sh.card.as_mut() {
                c.editing = true;
                c.return_to_preview = true;
            }
        }
        tx.clear_text_selection();
        self.sheet_mount_edit(usize::MAX);
        tx.focus(EDITOR, false);
    }

    /// After change `s` turned map `old` into `t`: a card mini window in Preview follows its node,
    /// and takes the note's new text, so it shows the card as it now is and Edit opens on it.
    pub(crate) fn sheet_follow(&mut self, old: &crate::map::Tree, t: &crate::map::Tree, s: &crate::map::Splice) {
        let Some(id) = self.sheet().and_then(|sh| sh.card).filter(|c| !c.editing).map(|c| c.node) else { return };
        let Some(id) = crate::map::follow(old, t, s, id) else { return };
        let text = self.active_text().to_string();
        let Some(sh) = self.sheet_mut() else { return };
        if let Some(c) = sh.card.as_mut() {
            c.node = id;
        }
        if let Some(i) = t.find(id) {
            sh.pick = Pick::alone(t.nodes[i].span.clone());
            let lines = line_bytes(&text, &sh.pick.lines);
            sh.load(&text[lines]);
        }
        sh.base = text;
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
        let base = self.active_text().to_string();
        let text = base[line_bytes(&base, &pick.lines)].to_string();
        let sh = Sheet::new(rel, scope, pick, base, &text, self.current_view_scope());
        sh.opened.set(Some(self.now.get()));
        let start = sh.focus().map_or(0, |at| at.start);
        let at = start + crate::writer::text_start(&sh.orig[start..]);
        self.reader.pending = None;
        self.ac_reset();
        self.open_layer(Layer::Sheet(Box::new(sh)), tx);
        self.sheet_mount_edit(at);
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
        let changed = now.as_deref() != Some(sh.base.as_str());
        if gone || changed {
            self.notice = Some(if gone { GONE } else { CHANGED }.into());
            self.notice_open = None;
            return;
        }
        self.sheet_settle_notice();
        self.sheet_drop_empty(tx);
        let Some(sh) = self.sheet_mut() else { return };
        let (lines, r) = (sh.pick.lines.clone(), line_bytes(&sh.base, &sh.pick.lines));
        let unchanged = sh.edit.text == sh.orig;
        let with = sh.source_text();
        if let Some(card) = card {
            if card.new_in_column.is_none() && unchanged {
                if card.return_to_preview {
                    sh.card = Some(CardView { editing: false, ..card });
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
                    let next_text = new_text[line_bytes(&new_text, &next_lines)].to_string();
                    if let Some(sh) = self.sheet_mut() {
                        sh.pick = Pick::alone(next_lines);
                        sh.base = new_text;
                        sh.load(&next_text);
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
        use rune::Key;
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
            let spring = if matches!(key, Key::Home | Key::End) { crate::motion::SCROLL_JUMP } else { crate::motion::SCROLL_STEP };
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
                    sh.card = Some(CardView { node: card.node, editing: false, return_to_preview: false, new_in_column: None });
                    self.sheet_settle_notice();
                    tx.focus("card-sheet-focus", false);
                } else {
                    self.close_layer(tx);
                    if view_scope.is_primary() {
                        self.keys_to_note(tx);
                    }
                }
            } else {
                self.sheet_arm(tx);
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
            self.sheet_arm(tx);
        }
    }

    /// The first Esc on a changed sheet: the next one discards, and the toast says so for as long
    /// as it would (SHEET-038).
    fn sheet_arm(&mut self, tx: &mut Tx) {
        let now = self.now.get();
        let Some(sh) = self.sheet_mut() else { return };
        sh.armed = Some((now, sh.edit.text.clone()));
        self.toast(DISCARD_ASK, tx);
        if let Some((_, at)) = self.reader.toast.as_mut() {
            *at += DISCARD - crate::reader::TOAST;
        }
        tx.wake_after(std::time::Duration::from_secs_f64(DISCARD + 0.05));
    }

    /// The last save was refused, and the notice still says why (SHEET-047).
    pub(crate) fn sheet_refused(&self) -> bool {
        self.notice.as_deref().is_some_and(|n| n == CHANGED || n == GONE)
    }

    /// Takes down what the pills say of a sheet that saved, closed or gave way to another.
    pub(crate) fn sheet_settle_notice(&mut self) {
        if self.sheet_refused() {
            self.dismiss_notice();
        }
        self.reader.toast.take_if(|(msg, _)| msg == DISCARD_ASK);
    }

    /// A block the Edit view opened with Enter and nothing was typed in is not the note's.
    fn sheet_drop_empty(&mut self, tx: &mut Tx) {
        if self.sheet().is_some_and(|sh| !sh.source && sh.edit.text != sh.orig)
            && self.target_cell().is_none()
            && self.sheet_field_ref().is_some_and(|e| e.text.is_empty())
        {
            self.in_sheet(|s| s.wysiwym_backspace_at_start(tx));
        }
    }

    /// The sheet's blocks were laid out. The card takes its height from them, and until the
    /// reader moves, the scroll area keeps the picked one where it opened.
    pub(crate) fn sheet_placed(&mut self, set: impl FnOnce(&mut Place), tx: &mut Tx) {
        let peek = self.sheet_peek();
        let Some(sh) = self.sheet() else { return };
        let mut place = sh.place.get();
        set(&mut place);
        if place == sh.place.replace(place) {
            tx.live_only();
        } else if sh.opened.get().is_some_and(|at| self.last_activity.get() <= at) {
            tx.scroll_key_to(FOCUS_TOP, peek);
        }
    }

    /// How much of a neighbour shows beside the picked blocks: about three lines (SHEET-023).
    pub(crate) fn sheet_peek(&self) -> f32 {
        crate::page::r(self.settings().size as f32 * 1.6 * 3.0)
    }

    /// Copies the sheet's text to the clipboard, when a save was refused.
    pub fn sheet_copy(&mut self, tx: &mut Tx) {
        let Some(txt) = self.sheet().map(|sh| sh.copy_text().to_string()) else { return };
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

    /// The field the keyboard is in: the source field, or the Edit view's block. An edit hook can
    /// still run in the frame the sheet closes; that last edit lands in a scratch field.
    pub fn sheet_field(&mut self) -> &mut TextEdit {
        if self.sheet().is_some_and(|sh| !sh.source) {
            self.in_sheet(|s| s.wysiwym_ensure_active());
        }
        if self.sheet_field_ref().is_none() {
            return self.field("sheet-closed", String::new);
        }
        if self.sheet().is_some_and(|sh| sh.source) {
            return &mut self.sheet_mut().expect("checked above").edit;
        }
        let view = if self.active_view == ViewId::Sheet { &mut self.wysiwym } else { &mut self.view_slots.get_mut(&ViewId::Sheet).expect("checked above").wysiwym };
        &mut view.active.as_mut().expect("checked above").edit
    }

    pub(crate) fn sheet_field_ref(&self) -> Option<&TextEdit> {
        let sh = self.sheet()?;
        if sh.source {
            return Some(&sh.edit);
        }
        let view = if self.active_view == ViewId::Sheet { &self.wysiwym } else { &self.view_slots.get(&ViewId::Sheet)?.wysiwym };
        view.active.as_ref().map(|ab| &ab.edit)
    }

    /// The app changed `sheet_field`'s text: the draft takes it.
    pub(crate) fn sheet_field_changed(&mut self, tx: &mut Tx) {
        if self.sheet().is_some_and(|sh| !sh.source) {
            self.in_sheet(|s| s.wysiwym_sync_from_edit(tx));
        }
    }

    /// Ctrl+E and Ctrl+Shift+E, or the keys set for Source and Edit mode, switch the sheet's editor
    /// as they do a note's (SHEET-051). Ctrl+E in the source goes back to the Edit view.
    pub(crate) fn sheet_mode_key(&mut self, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        if !self.sheet_editing() {
            return false;
        }
        let hit = self.keymap.lookup(crate::keymap::Ctx::Global, ev);
        let to_source = match hit.iter().map(|a| a.id).find(|id| matches!(*id, "app.mode-source" | "app.mode-edit")) {
            Some("app.mode-source") => self.sheet().is_some_and(|sh| !sh.source),
            Some(_) => false,
            None => return false,
        };
        self.sheet_show_source(to_source, tx);
        true
    }

    /// Ctrl+End and Ctrl+Home: the caret to the draft's end or start.
    pub(crate) fn sheet_caret_to_end(&mut self, end: bool, tx: &mut Tx) {
        let Some(sh) = self.sheet_mut() else { return };
        let at = if end { sh.edit.text.len() } else { 0 };
        if sh.source {
            sh.edit.set_selection(at, at);
            return;
        }
        self.in_sheet(|s| {
            s.wysiwym_commit_active();
            s.wysiwym_place(at);
        });
        self.ac_reset();
        tx.focus(EDITOR, false);
    }

    /// `Sheet::part` at the caret of the Edit view, as lines.
    fn sheet_part_lines(&mut self) -> Option<Range<usize>> {
        let (_, at) = self.in_sheet(|s| s.wysiwym_caret_global()).flatten()?;
        let sh = self.sheet()?;
        let part = sh.part(at);
        let line = |b: usize| crate::md::line_col(&sh.edit.text, b).0;
        Some(line(part.start)..line(part.end) + 1)
    }

    /// Once nothing is selected, the blocks a second Ctrl+A made one are apart again.
    pub(crate) fn sheet_settle_selection(&mut self) {
        if let Some(lines) = self.sheet_part_lines() {
            self.in_sheet(|s| s.wysiwym_settle(&lines));
        }
    }

    /// Ctrl+A: in the Edit view Rune selects the block, and the second press all of the part it is
    /// in; in the source the part at once (SHEET-051).
    pub(crate) fn sheet_select_all(&mut self, tx: &mut Tx) -> bool {
        if let Some(sh) = self.sheet_mut().filter(|sh| sh.source) {
            let part = sh.part(sh.edit.focus);
            sh.edit.set_selection(part.start, part.end);
            return true;
        }
        let Some(lines) = self.sheet_part_lines() else { return false };
        let all = self.in_sheet(|s| s.wysiwym_select_text(lines)).unwrap_or(false);
        if all {
            self.ac_reset();
            tx.focus(EDITOR, false);
        }
        all
    }

    /// A press under the last block of the Edit view puts the caret at its end.
    pub(crate) fn sheet_press_below(&mut self, tx: &mut Tx) {
        self.touch_activity();
        self.in_sheet(|s| s.wysiwym_activate_trailing(tx));
    }

    /// A paste into the sheet's editor, as the note the sheet edits.
    pub(crate) fn sheet_paste(&mut self, content: &rune::ClipboardContent, tx: &mut Tx) -> bool {
        let Some(scope) = self.sheet().map(|sh| sh.view_scope.clone()) else { return false };
        self.in_view(&scope, |s| s.paste_content(content, tx))
    }
}
