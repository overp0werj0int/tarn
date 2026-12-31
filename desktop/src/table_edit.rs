//! Tables in Edit mode (WR-231 to WR-236). The table stays drawn, and `ActiveBlock::cell` makes one
//! cell of it the live field. Every change goes through `writer::TableText`, so the note keeps a
//! GFM table with its pipes lined up.

use std::ops::Range;

use rune::{Key, KeyEvent, Mods, Tx};

use crate::app::App;
use crate::blocks::{self, Align};
use crate::keymap::Ctx;
use crate::sheet::line_bytes;
use crate::writer::{self, TableText};
use crate::wysiwym::{ActiveBlock, CaretPos, Cell, editable_ranges, utf8_diff};

/// A change to a table's rows or columns, made at the cell with the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableOp {
    RowAbove,
    RowBelow,
    /// A new last row.
    RowAdd,
    RowUp,
    RowDown,
    RowDelete,
    ColLeft,
    ColRight,
    /// A new last column.
    ColAdd,
    ColMoveLeft,
    ColMoveRight,
    ColDelete,
    /// Aligns the column, or clears the alignment it has already.
    Align(Align),
    Delete,
}

/// The key of a table's cell in the page, by the table's first line.
pub fn cell_key(line: usize, (row, col): (usize, usize)) -> String {
    format!("table-cell:{line}:{row}:{col}")
}

/// The key of the table's sideways scroll.
pub fn scroll_key(line: usize) -> String {
    format!("table-scroll:{line}")
}

impl ActiveBlock {
    /// The note's text with the cell's as edited. A cell is one line with no bare pipe, whatever
    /// was put in it.
    pub(crate) fn sync_cell(&mut self) -> String {
        let Some(cell) = self.cell.as_mut() else { return self.synced_text.clone() };
        let clean = writer::escape_cell(&self.edit.text);
        if clean != self.edit.text {
            let e = &mut self.edit;
            let at = |b: usize| writer::escape_cell(&e.text[..b.min(e.text.len())]).len();
            let sel = (at(e.anchor), at(e.focus));
            let (start, old_end, new_end) = utf8_diff(&e.text, &clean);
            e.undo_group(|e| {
                e.set_selection(start, old_end);
                e.insert(&clean[start..new_end]);
                e.set_selection(sel.0, sel.1);
            });
        }
        if self.synced_text.get(cell.at.clone()) == Some(clean.as_str()) {
            return self.synced_text.clone();
        }
        let r = line_bytes(&self.synced_text, &self.lines);
        let Some(mut table) = TableText::parse(&self.synced_text[r.clone()]) else { return self.synced_text.clone() };
        table.set(cell.row, cell.col, &clean);
        let (lines, at) = table.write((cell.row, cell.col));
        cell.at = r.start + at.start..r.start + at.end;
        format!("{}{lines}{}", &self.synced_text[..r.start], &self.synced_text[r.end..])
    }
}

/// The lines of the table of `text` at `line`, where Edit mode edits it by the cell. One inside a
/// quote, a callout or on a list item's own line is edited as Markdown with what is around it.
pub fn table_lines(doc: &blocks::Doc, text: &str, line: usize) -> Option<Range<usize>> {
    let lines = &blocks::find_table_at(&doc.blocks, line)?.0.lines;
    let slice = text.get(line_bytes(text, lines))?;
    let by_cell = crate::md::list_line(slice).is_none() && TableText::parse(slice).is_some() && editable_ranges(&doc.blocks).contains(lines);
    by_cell.then(|| lines.clone())
}

impl App {
    pub(crate) fn wysiwym_is_table(&self, lines: &Range<usize>) -> bool {
        self.table_lines(lines.start).is_some_and(|l| l == *lines)
    }

    /// The table cell the editing keys act in, on the page or in the edit sheet.
    pub(crate) fn target_cell(&self) -> Option<&Cell> {
        let view = if self.sheet_editing() {
            let sheet = crate::note_view::ViewId::Sheet;
            if self.sheet().is_some_and(|sh| sh.source) {
                return None;
            }
            if self.active_view == sheet { &self.wysiwym } else { &self.view_slots.get(&sheet)?.wysiwym }
        } else if self.editing_wysiwym() {
            &self.wysiwym
        } else {
            return None;
        };
        view.active.as_ref()?.cell.as_ref()
    }

    /// The rows, header and all, and the columns of the table that `target_cell` is in.
    pub(crate) fn table_size(&self) -> Option<(usize, usize)> {
        let sheet = self.view_slots.get(&crate::note_view::ViewId::Sheet).filter(|_| self.sheet_editing()).map(|v| &v.wysiwym);
        let ab = sheet.unwrap_or(&self.wysiwym).active.as_ref()?;
        ab.cell.as_ref()?;
        let table = TableText::parse(&ab.synced_text[line_bytes(&ab.synced_text, &ab.lines)])?;
        Some((table.rows(), table.cols()))
    }

    /// The active table's lines and text, with the cell that has the caret.
    fn table_here(&mut self) -> Option<(Range<usize>, TableText, (usize, usize))> {
        self.wysiwym_ensure_active();
        let ab = self.wysiwym.active.as_ref()?;
        let cell = ab.cell.as_ref()?;
        let table = TableText::parse(&ab.synced_text[line_bytes(&ab.synced_text, &ab.lines)])?;
        Some((ab.lines.clone(), table, (cell.row, cell.col)))
    }

    /// Makes `cell` of the table at `lines` the field.
    pub(crate) fn table_show(&mut self, lines: Range<usize>, cell: (usize, usize), caret: CaretPos, tx: &mut Tx) {
        self.wysiwym_commit_active();
        let Some(rel) = self.active.clone() else { return };
        let text = self.active_text().to_string();
        let slice = &text[line_bytes(&text, &lines)];
        match writer::table_cell_range(slice, cell) {
            Some(at) => {
                self.wysiwym_set_active_block(&rel, &text, lines, CaretPos::LocalByte(at.start));
                self.table_caret(caret, tx);
            }
            // The row is too short to have the cell yet.
            None => {
                if let Some(table) = TableText::parse(slice) {
                    self.table_write(lines, &table, cell, caret, tx);
                }
            }
        }
    }

    /// Makes `cell` of the table that was just written at the caret the field, in Edit mode.
    pub(crate) fn table_land(&mut self, cell: (usize, usize), tx: &mut Tx) {
        if !self.editing_wysiwym() {
            return;
        }
        self.wysiwym_commit_active();
        let line = self.active.as_ref().and_then(|rel| self.wysiwym.remembered_line.get(rel));
        // The caret is in `cell`, and a row of dashes is under the header.
        let above = if cell.0 == 0 { 0 } else { cell.0 + 1 };
        if let Some(lines) = line.and_then(|line| self.table_lines(line.checked_sub(above)?)) {
            self.table_show(lines, cell, CaretPos::Start, tx);
        }
    }

    /// Replaces the table at `lines` with `table` as one undo step, then makes `cell` the field.
    fn table_write(&mut self, lines: Range<usize>, table: &TableText, cell: (usize, usize), caret: CaretPos, tx: &mut Tx) {
        self.wysiwym_commit_active();
        let Some(rel) = self.active.clone() else { return };
        let r = line_bytes(self.active_text(), &lines);
        let (out, at) = table.write(cell);
        self.splice_note(&rel, r, &out);
        let rows = out.split('\n').count();
        let grown = rows as isize - lines.len() as isize;
        if grown != 0 {
            self.canvas_adjust_lifted_edit_range(grown);
        }
        let text = self.active_text().to_string();
        self.wysiwym_set_active_block(&rel, &text, lines.start..lines.start + rows, CaretPos::LocalByte(at.start));
        self.table_caret(caret, tx);
    }

    fn table_caret(&mut self, caret: CaretPos, tx: &mut Tx) {
        if let Some(ab) = self.wysiwym.active.as_mut() {
            let n = ab.edit.text.len();
            match caret {
                CaretPos::Start | CaretPos::TextStart => ab.edit.set_selection(0, 0),
                CaretPos::All => ab.edit.set_selection(0, n),
                _ => ab.edit.set_selection(n, n),
            }
            if let Some(cell) = &ab.cell {
                let line = ab.lines.start;
                let key = self.active_view.key(&cell_key(line, (cell.row, cell.col)));
                tx.scroll_into_view_in(self.active_view.key(&scroll_key(line)), key);
            }
        }
        self.ac_reset();
        self.focus_editor(tx);
    }

    /// A press on a drawn cell of the table at `line`: the caret goes where the pointer is.
    pub fn table_press(&mut self, line: usize, cell: (usize, usize), tx: &mut Tx) {
        let Some(lines) = self.table_lines(line) else { return };
        self.table_show(lines, cell, CaretPos::End, tx);
        if let Some(at) = tx.press_point() {
            self.wysiwym_aim(line, cell_key(line, cell), at.window_x, std::iter::once(at.window_y), true, tx);
        }
    }

    fn table_lines(&self, line: usize) -> Option<Range<usize>> {
        table_lines(&self.doc(), self.active_text(), line)
    }

    /// Opens the menu of `cell`'s row or column from its handle, with the caret in the cell.
    pub fn table_menu(&mut self, line: usize, cell: (usize, usize), of: crate::layer::MenuOf, at: (f32, f32), tx: &mut Tx) {
        let Some(lines) = self.table_lines(line) else { return };
        self.table_show(lines, cell, CaretPos::End, tx);
        self.open_menu(of, at, tx);
    }

    /// Runs `op` at the cell with the caret, or at `cell` of the table at `line`.
    pub fn table_op_at(&mut self, line: usize, cell: (usize, usize), op: TableOp, tx: &mut Tx) {
        let Some(lines) = self.table_lines(line) else { return };
        self.table_show(lines, cell, CaretPos::End, tx);
        self.table_op(op, tx);
    }

    pub fn table_op(&mut self, op: TableOp, tx: &mut Tx) {
        let Some((lines, mut t, (row, col))) = self.table_here() else { return };
        let mut to = (row, col);
        match op {
            TableOp::RowAbove => {
                to.0 = row.max(1);
                t.insert_row(to.0);
            }
            TableOp::RowBelow => {
                to.0 = row + 1;
                t.insert_row(to.0);
            }
            TableOp::RowAdd => {
                to = (t.rows(), 0);
                t.insert_row(to.0);
            }
            TableOp::RowUp | TableOp::RowDown => {
                to.0 = if op == TableOp::RowDown { row + 1 } else { row.saturating_sub(1) };
                if !t.swap_rows(row, to.0) {
                    return;
                }
            }
            TableOp::RowDelete if row > 0 => {
                t.remove_row(row);
                to.0 = row.min(t.rows() - 1);
            }
            TableOp::ColLeft => t.insert_col(col),
            TableOp::ColRight => {
                to.1 = col + 1;
                t.insert_col(to.1);
            }
            TableOp::ColAdd => {
                to = (0, t.cols());
                t.insert_col(to.1);
            }
            TableOp::ColMoveLeft | TableOp::ColMoveRight => {
                to.1 = if op == TableOp::ColMoveRight { col + 1 } else { col.saturating_sub(1) };
                if to.1 == col || !t.swap_cols(col, to.1) {
                    return;
                }
            }
            TableOp::ColDelete if t.cols() > 1 => {
                t.remove_col(col);
                to.1 = col.min(t.cols() - 1);
            }
            TableOp::Align(a) => t.set_align(col, if t.align(col) == a { Align::None } else { a }),
            // A table has a header and a column.
            TableOp::RowDelete | TableOp::ColDelete | TableOp::Delete => return self.table_delete(lines, tx),
        }
        self.table_write(lines, &t, to, CaretPos::End, tx);
    }

    /// Takes the table out and leaves the caret on an empty line in its place.
    fn table_delete(&mut self, lines: Range<usize>, tx: &mut Tx) {
        self.wysiwym_commit_active();
        let Some(rel) = self.active.clone() else { return };
        let r = line_bytes(self.active_text(), &lines);
        self.splice_note(&rel, r, "");
        self.canvas_adjust_lifted_edit_range(1 - lines.len() as isize);
        let text = self.active_text().to_string();
        self.wysiwym_set_active_block(&rel, &text, lines.start..lines.start + 1, CaretPos::Start);
        self.ac_reset();
        self.focus_editor(tx);
    }

    /// The keys a cell has of its own (WR-233). The rest are the field's and the writer's.
    pub(crate) fn table_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(ab) = self.wysiwym.active.as_ref().filter(|ab| ab.cell.is_some()) else { return false };
        self.wysiwym.table_hover = None;
        let e = &ab.edit;
        let (len, caret) = (e.text.len(), (e.anchor == e.focus).then_some(e.focus));
        let m = ev.mods;
        let plain = m == Mods::default();
        let shift = m == Mods { shift: true, ..Default::default() };
        match &ev.key {
            Key::Text(t) if t == "|" && m.ctrl == m.alt && !m.cmd && !m.logo => self.table_insert("\\|", tx),
            Key::Enter if shift => self.table_insert("<br>", tx),
            Key::Enter if plain => self.table_enter(tx),
            Key::Tab if plain || shift => {
                let Some((lines, mut t, at)) = self.table_here() else { return true };
                let rows = t.rows();
                let to = t.next_cell(at, shift);
                if t.rows() > rows {
                    self.table_write(lines, &t, to, CaretPos::All, tx);
                } else {
                    self.table_show(lines, to, CaretPos::All, tx);
                }
            }
            Key::Left if plain && caret == Some(0) => self.table_side(false, tx),
            Key::Right if plain && caret == Some(len) => self.table_side(true, tx),
            Key::Up | Key::Down if plain && caret.is_some() => {
                let down = ev.key == Key::Down;
                if tx.input_at_visual_edge(&self.vk("editor"), !down) == Some(false) {
                    return false;
                }
                self.table_line(down, tx);
            }
            Key::Backspace if caret == Some(0) => {
                if len == 0 {
                    self.table_backspace(tx);
                }
            }
            Key::Delete if caret == Some(len) => {}
            _ => return self.table_chord(ev, tx),
        }
        true
    }

    /// A chord of the keymap in a cell: the table's own, and none that makes a block.
    fn table_chord(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let ctx = if self.active_view == crate::note_view::ViewId::Sheet { Ctx::Sheet } else { Ctx::Writer };
        let ids: Vec<&str> = self.keymap.lookup(ctx, ev).iter().map(|a| a.id).collect();
        let op = ids.iter().find_map(|id| match *id {
            "writer.move-up" => Some(TableOp::RowUp),
            "writer.move-down" => Some(TableOp::RowDown),
            "table.row-below" => Some(TableOp::RowBelow),
            "table.row-delete" => Some(TableOp::RowDelete),
            "table.column-left" => Some(TableOp::ColMoveLeft),
            "table.column-right" => Some(TableOp::ColMoveRight),
            _ => None,
        });
        if let Some(op) = op {
            self.table_op(op, tx);
            return true;
        }
        ids.iter().any(|id| {
            id.starts_with("writer.heading-")
                || matches!(
                    *id,
                    "writer.plain-paragraph"
                        | "writer.numbered-list"
                        | "writer.bulleted-list"
                        | "writer.task-list"
                        | "writer.toggle-checkbox"
                        | "writer.blockquote"
                )
        })
    }

    fn table_insert(&mut self, text: &str, tx: &mut Tx) {
        self.target_edit().insert(text);
        self.target_changed(tx);
    }

    /// Enter: the cell below, on a new row under the last. An empty last row ends the table.
    fn table_enter(&mut self, tx: &mut Tx) {
        let Some((lines, mut t, (row, col))) = self.table_here() else { return };
        if row + 1 < t.rows() {
            return self.table_show(lines, (row + 1, col), CaretPos::End, tx);
        }
        if row > 0 && t.row_is_empty(row) {
            t.remove_row(row);
            self.table_write(lines.clone(), &t, (row - 1, col), CaretPos::End, tx);
            return self.wysiwym_split_after_block(lines.start..lines.end - 1, "\n\n", 1, tx);
        }
        t.insert_row(row + 1);
        self.table_write(lines, &t, (row + 1, col), CaretPos::End, tx);
    }

    /// Left at a cell's start or Right at its end: the next cell over, then the next block.
    fn table_side(&mut self, right: bool, tx: &mut Tx) {
        let Some((lines, t, (row, col))) = self.table_here() else { return };
        let i = row * t.cols() + col;
        let to = if right { i + 1 } else { i.wrapping_sub(1) };
        if to < t.rows() * t.cols() {
            let caret = if right { CaretPos::Start } else { CaretPos::End };
            self.table_show(lines, (to / t.cols(), to % t.cols()), caret, tx);
        } else {
            self.wysiwym_step_block(right, false, tx);
        }
    }

    /// Up from a cell's first line or Down from its last: the cell above or below, then the block.
    fn table_line(&mut self, down: bool, tx: &mut Tx) {
        let Some((lines, t, (row, col))) = self.table_here() else { return };
        let to = if down { row + 1 } else { row.wrapping_sub(1) };
        if to >= t.rows() {
            self.wysiwym_step_block(down, true, tx);
            return;
        }
        let from = tx.input_caret(&self.vk("editor"));
        let line = lines.start;
        self.table_show(lines, (to, col), CaretPos::End, tx);
        self.wysiwym_aim_past(line, cell_key(line, (to, col)), from, down, tx);
    }

    /// Backspace in an empty cell: the end of the cell before it. It takes out an empty row from
    /// the row's first cell, and an empty table from its own.
    fn table_backspace(&mut self, tx: &mut Tx) {
        let Some((lines, mut t, (row, col))) = self.table_here() else { return };
        if col == 0 && (0..t.rows()).all(|r| t.row_is_empty(r)) {
            return self.table_delete(lines, tx);
        }
        if (row, col) == (0, 0) {
            return;
        }
        let to = t.next_cell((row, col), true);
        if col == 0 && t.row_is_empty(row) {
            t.remove_row(row);
            self.table_write(lines, &t, to, CaretPos::End, tx);
        } else {
            self.table_show(lines, to, CaretPos::End, tx);
        }
    }

    /// Pastes `text` in a cell: rows and tabs fill the cells right of it and below it, and the
    /// table grows to hold them. Whether it was more than the text of one cell.
    pub(crate) fn table_paste(&mut self, text: &str, tx: &mut Tx) -> bool {
        if self.target_cell().is_none() {
            return false;
        }
        let Some(grid) = writer::table_grid(text) else {
            if !text.contains('|') {
                return false;
            }
            self.table_insert(&writer::escape_cell(text.trim_end()), tx);
            return true;
        };
        if self.sheet_editing() && self.active_view != crate::note_view::ViewId::Sheet {
            return self.in_sheet(|s| s.table_paste(text, tx)).unwrap_or(false);
        }
        let Some((lines, mut t, (row, col))) = self.table_here() else { return false };
        let mut last = (row, col);
        for (r, cells) in grid.iter().enumerate() {
            while t.rows() <= row + r {
                t.insert_row(t.rows());
            }
            for (c, cell) in cells.iter().enumerate() {
                while t.cols() <= col + c {
                    t.insert_col(t.cols());
                }
                last = (row + r, col + c);
                t.set(last.0, last.1, cell);
            }
        }
        self.table_write(lines, &t, last, CaretPos::End, tx);
        true
    }
}
