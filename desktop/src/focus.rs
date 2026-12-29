//! The keyboard's focus (FOCUS): one rule for every place the keyboard can rest.
//!
//! The keyboard is on the note (the editor in the writer, the reader in preview) or on a
//! stop: a row of a side list, a sidebar or toolbar button, a panel tab, the search field.
//! Stops live in three panes, left to right: the sidebar, the note (its toolbar) and the
//! outline. Every stop keeps the same rules:
//!
//! - A focused stop owns the plain keys. Its own keys act (Space, Enter, the arrows, a letter
//!   that jumps to a row), then Esc and F6. The key that shows or hides the stop's pane hides
//!   it, as a layer's own key closes the layer. Every other plain key is dropped: none reaches
//!   the reader or the writer behind it. A shortcut with Ctrl, Alt or the logo key acts as it
//!   would with the keyboard on the note (`chord`), except that a text field keeps the
//!   writer's chords at the caret from the note (`field`). The editor's own chords, which its
//!   text field handles, go on to the editor (`edit_chord`).
//! - Esc gives the keyboard back to the note (`App::keys_to_note`). In search it first
//!   clears the query to the field (`App::search_escape`).
//! - When the element that holds focus goes away, for any reason (its pane hides, zen mode,
//!   its row is gone, a rename ends, find closes, its tab closes), the keyboard goes to the
//!   note, or from a search result to the field. Every stop and every pane carries
//!   `focus_return(NOTE)` (`ui::focus`), and NOTE
//!   keys the editor's box in the writer and the reader's keyboard anchor elsewhere. Find,
//!   the search field's Esc and a closed tab call `App::keys_to_note` themselves.
//! - F6 and Shift+F6 move between the panes that show: the sidebar's stop (`sidebar_stop`), the note,
//!   the outline's current heading, ahead of Rune's own landmark cycle (`keys::on_key_capture`).
//!   Tab moves inside a pane and on to the next. Into the
//!   writer, Tab and F6 alike leave the caret where it was, in view (`tab_into_note`).
//!
//! Rune would hand focus that loses its element to the next control in the old tree. In the
//! reader that is a paragraph with links, focused with no link in it: it reads as nothing
//! focused, yet Rune presses it on Space and Enter, so they did nothing. `focus_return` asks
//! for the note before that fallback runs.

use rune::{Key, KeyEvent, Tx};

use crate::app::{App, Mode, Screen};

/// Key of the lock panel's password field.
pub const UNLOCK_PASS: &str = "unlock-pass";

/// The key of the element the keyboard goes back to: the editor's box in the writer, else the
/// reader's keyboard anchor (`ui::focus::note_anchor`).
pub const NOTE: &str = "note-keys";

/// The panes F6 moves between, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Sidebar,
    Note,
    Outline,
}

/// Every stop, by the start of its element's key, and its pane. The stops' builders use these
/// keys, and a test checks that every focusable element in the panes is here.
pub const STOPS: &[(&str, Pane)] = &[
    ("tab:", Pane::Sidebar),
    ("toc:", Pane::Sidebar),
    ("note:", Pane::Sidebar),
    ("label-", Pane::Sidebar),
    ("notes-sort", Pane::Sidebar),
    ("pin:", Pane::Sidebar),
    ("vault-switcher", Pane::Sidebar),
    ("side-search-btn", Pane::Sidebar),
    ("new-note", Pane::Sidebar),
    ("new-canvas", Pane::Sidebar),
    ("canvas:", Pane::Sidebar),
    ("empty-", Pane::Sidebar),
    ("new-folder", Pane::Sidebar),
    ("rename-folder", Pane::Sidebar),
    ("file:", Pane::Sidebar),
    ("dir:", Pane::Sidebar),
    ("trash:", Pane::Note),
    ("trash-", Pane::Note),
    ("search", Pane::Sidebar),
    ("res-", Pane::Sidebar),
    ("foot-", Pane::Sidebar),
    ("side-sync", Pane::Sidebar),
    ("side-undo-", Pane::Sidebar),
    ("fmt-", Pane::Note),
    ("hint-", Pane::Note),
    ("map-pill:", Pane::Note),
    ("map-fold:", Pane::Note),
    ("page-fold:", Pane::Note),
    ("fm-tag:", Pane::Note),
    ("fm-grid-tag:", Pane::Note),
    ("fm-link:", Pane::Note),
    ("fm-copy:", Pane::Note),
    ("preview-sec:", Pane::Note),
    ("block-edit:", Pane::Note),
    ("copy-code:", Pane::Note),
    ("copy-diff:", Pane::Note),
    ("code-expand:", Pane::Note),
    ("code-wrap:", Pane::Note),
    ("table-copy:", Pane::Note),
    ("table-expand:", Pane::Note),
    ("details-toggle:", Pane::Note),
    ("mermaid-toggle:", Pane::Note),
    ("mermaid-expand:", Pane::Note),
    ("page-img:", Pane::Note),
    ("bloom-", Pane::Note),
    ("canvas-fmt-", Pane::Note),
    ("sel-bar-", Pane::Note),
    ("board-lane-fold:", Pane::Note),
    ("board-undo-", Pane::Note),
    ("att-", Pane::Note),
    ("outline-filter", Pane::Outline),
    ("ol-", Pane::Outline),
    ("bl-", Pane::Outline),
    ("insp-", Pane::Outline),
];

/// Exact keys of focusable titlebar, Find bar, Board, and empty-state buttons that follow the Note
/// pane's stop rule (never prefix-matching text fields like `find-input` or dialog controls
/// like `help-close`, `KBDA11Y`).
const NOTE_BUTTONS: &[&str] = &[
    "toggle-left",
    "copy-path",
    "crumb-folder",
    "crumb-file",
    "tabs-menu-btn",
    "note-mode-pill",
    "crumb-lock",
    "find",
    "copy-all",
    "wide",
    "paragraph-focus",
    "typewriter",
    "next-font",
    "mode-menu-btn",
    "layout-menu-btn",
    "board-add-column",
    "board-filter-done",
    "board-swimlanes",
    "board-tags-btn",
    "board-title-fold",
    "board-columns",
    "map-fit",
    "map-props",
    "zoom-out",
    "zoom-pct",
    "zoom-reset",
    "zoom-in",
    "zoom-fit",
    "focus",
    "toggle-right",
    "find-prev",
    "find-next",
    "find-close",
    "find-case",
    "find-word",
    "find-regex",
    "find-replace-toggle",
    "replace-one",
    "replace-all",
    "conflict-diff",
    "conflict-use-disk",
    "conflict-keep-mine",
    "conflict-discard-local",
    "conflict-open-orig",
    "conflict-open-conflict",
    "conflict-keep-this",
    "conflict-discard",
    "first-note",
    "board-empty-add",
    "fm-toggle",
    "fm-add",
    "anchor",
    "marker",
];

/// Exact keys of focusable buttons living in the right Outline / Inspector panel (exact match
/// avoids prefix-matching modal dialog keys like `help-search` or `help-close`).
const OUTLINE_BUTTONS: &[&str] = &["help"];

/// The text fields on the page, outside the note: the search field, find's, the note's name
/// and a new folder's. While one has focus its own keys edit it, and the writer's chords at
/// the caret (`at_caret`) do nothing; the window's shortcuts still act. The palette's,
/// Settings' and the lock dialog's fields sit in layers, which take only the window's keys.
pub const FIELDS: &[&str] = &["search", "outline-filter", "find-input", "replace-input", "rename", "new-folder", "rename-folder", crate::map_app::FIELD, crate::map_app::ZOOM_FIELD, crate::board_app::NEW_COL_FIELD, crate::board_app::COMPOSER_FIELD];

/// Strips a mounted-view key prefix (`"cv:<id>:"`, `"peek:"`, `"beside:"`) so focus rules
/// (`field`, `is_text_input`, `stop`) treat stepped-in canvas cards identically to `Primary`.
pub fn strip_view_prefix(key: &str) -> &str {
    if let Some(rest) = key.strip_prefix("cv:")
        && let Some((_, tail)) = rest.split_once(':')
    {
        return tail;
    }
    if let Some(rest) = key.strip_prefix("peek:") {
        return rest;
    }
    if let Some(rest) = key.strip_prefix("beside:") {
        return rest;
    }
    key
}

/// Whether the element keyed `key` is one of the page's text fields.
pub fn field(key: &str) -> bool {
    let base = strip_view_prefix(key);
    FIELDS.contains(&base)
        || key.starts_with("canvas-text-edit:")
        || key.starts_with("canvas-edge-edit:")
        || key.starts_with("canvas-group-edit:")
        || (base == "editor" && base != key)
        || base.starts_with("wysiwym-edit:")
}

/// Whether `key` is any text input across the page, editor, or modals (so pointer hover on
/// another chrome control never steals the typing caret).
pub fn is_text_input(key: &str) -> bool {
    let base = strip_view_prefix(key);
    field(key)
        || matches!(
            base,
            "editor"
                | "sheet-edit"
                | "sheet-editor"
                | "map-field"
                | "zoom-edit"
                | "pal-input"
                | "help-search"
                | "keys-search"
                | "pass"
                | "lock-pass"
                | "lock-confirm"
                | "unlock-pass"
                | "welcome-folder"
                | "sync-key"
        )
        || base.starts_with("cfg-")
        || base.starts_with("sync-")
        || base.ends_with("-input")
        || base.ends_with("-pass")
}

/// An action that works on the note's text at its caret: the edits the writer shares with the
/// edit sheet (a format, a heading, indent, a list's Enter) and following the link there.
pub fn at_caret(a: &crate::keymap::Action) -> bool {
    a.ctx.contains(&crate::keymap::Ctx::Sheet) || a.id == "writer.follow-link"
}

/// The pane of the stop keyed `key`, or None when `key` is not a stop (the editor, a link in
/// the reader, a layer's control).
pub fn stop(key: &str) -> Option<Pane> {
    let base = strip_view_prefix(key);
    if NOTE_BUTTONS.contains(&base) {
        return Some(Pane::Note);
    }
    if OUTLINE_BUTTONS.contains(&base) {
        return Some(Pane::Outline);
    }
    STOPS.iter().find(|(start, _)| base.starts_with(start)).map(|&(_, pane)| pane)
}

/// The pane that holds the keyboard: a stop's, else the note's.
fn pane_now(tx: &Tx) -> Pane {
    tx.focused().and_then(stop).unwrap_or(Pane::Note)
}

/// Whether the keyboard is on the note with nothing else focused: nothing has focus, or the
/// reader's anchor has.
pub fn on_note(tx: &Tx) -> bool {
    match tx.focused() {
        None | Some(NOTE) | Some("canvas-stage") => true,
        Some(k) => {
            (k.starts_with("cv:") || k.starts_with("peek:") || k.starts_with("beside:"))
                && matches!(strip_view_prefix(k), NOTE | "board-columns" | "map-canvas" | "preview" | "editor")
        }
    }
}

/// A shortcut with Ctrl, Alt or the logo key. It reaches past a focused stop and acts as it
/// would with the keyboard on the note; plain keys stay the stop's.
pub fn chord(ev: &KeyEvent) -> bool {
    let m = ev.mods;
    m.cmd || m.ctrl || m.alt || m.logo
}

/// The editor's own chords: undo, redo, select all and the clipboard's. Its text field acts on
/// them, so they reach the writer only while the editor has focus (`App::edit_chord_to_note`).
pub fn edit_chord(ev: &KeyEvent) -> bool {
    let m = ev.mods;
    let Key::Command(c) = ev.key else { return false };
    (m.cmd || m.ctrl) && !m.alt && !m.logo && matches!((c.to_ascii_lowercase(), m.shift), ('a' | 'c' | 'x' | 'v' | 'y', false) | ('z', _))
}

/// The actions that show and hide a pane.
fn toggles(pane: Pane, id: &str) -> bool {
    match pane {
        Pane::Sidebar => matches!(id, "app.toggle-sidebar" | "reader.toggle-sidebar" | "map.toggle-sidebar" | "board.toggle-sidebar"),
        Pane::Outline => matches!(id, "app.toggle-outline" | "reader.toggle-outline" | "map.toggle-outline" | "board.toggle-outline"),
        Pane::Note => false,
    }
}

impl App {
    /// A key while the stop keyed `key` has focus, before the window's shortcuts: Some when
    /// the stop's rule decides it, None when the window's shortcuts take it on.
    pub(crate) fn stop_key(&mut self, pane: Pane, ev: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if chord(ev) {
            return self.edit_chord_to_note(ev, tx).then_some(true);
        }
        Some(match ev.key {
            Key::Escape => {
                if self.active_view != crate::note_view::ViewId::Primary {
                    if !self.dismiss_bloom(tx) {
                        self.keys_to_note(tx);
                    }
                    return Some(true);
                }
                if tx.focused().is_some_and(|k| k == "search-clear" || k == "empty-clear-search") && self.search_escape(tx) {
                    return Some(true);
                }
                if self.is_canvas_tab() {
                    if self.canvas.peek.is_some() {
                        self.canvas_close_peek(tx);
                        return Some(true);
                    }
                    if tx.focused().is_some_and(|k| k.starts_with("canvas-fmt-")) {
                        self.canvas_esc(tx);
                        self.keys_to_note(tx);
                        return Some(true);
                    }
                }
                if !self.esc_takes_notice() && !self.dismiss_bloom(tx) {
                    self.dismiss_selection_bar(tx);
                    self.keys_to_note(tx);
                }
                true
            }
            // F6 is a window shortcut; Shift+F10 and the Menu key open the stop's menu in Rune.
            Key::Function(_) | Key::ContextMenu => return None,
            _ => {
                self.pane_toggle_key(pane, ev, tx);
                true
            }
        })
    }

    /// The editor's own chord (`edit_chord`) from a stop that is not a text field, in the
    /// writer: the light layers close, the editor takes the keyboard and the chord acts there,
    /// as Ctrl+B does from a row. A text field keeps the chord for itself.
    pub(crate) fn edit_chord_to_note(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.writing_note() || !edit_chord(ev) || tx.focused().is_some_and(field) {
            return false;
        }
        self.close_layers(tx);
        self.focus_editor(tx);
        tx.send_key(ev.clone());
        true
    }

    /// Tab from the formatting toolbar, or Shift+Tab from the docked outline's first list, into
    /// the writer: the editor takes the keyboard with its caret where it was, as F6 gives it.
    /// Rune's Tab would scroll the whole editor into view, and the caret with it off screen.
    pub(crate) fn tab_into_note(&mut self, from: Pane, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.key != Key::Tab || chord(ev) || !self.writing_note() {
            return false;
        }
        let shift = ev.mods.shift;
        let into = match from {
            Pane::Note => !shift,
            Pane::Outline => shift && self.docked().1 && tx.focused().is_some_and(|k| k != "help" && (k == "outline-filter" || k == "outline-filter-btn" || k.starts_with("ol-") || !self.outline_stop().starts_with("ol-"))),
            Pane::Sidebar => false,
        };
        if into {
            self.focus_editor(tx);
        }
        into
    }

    /// The key that shows or hides `pane`, pressed while the keyboard is in it: it hides the
    /// pane, ahead of a list's letters.
    pub(crate) fn pane_toggle_key(&mut self, pane: Pane, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.layer().is_some() {
            return false;
        }
        let ctxs = crate::keys::page_stack(self);
        let Some(a) = ctxs.iter().flat_map(|c| self.keymap.lookup(*c, ev)).find(|a| toggles(pane, a.id)) else { return false };
        let Some(run) = crate::keys::handler(a.id) else { return false };
        run(self, tx);
        true
    }

    /// F6, or Shift+F6 when `back`: the keyboard moves to the next pane that shows, left to
    /// right, round to the first.
    pub(crate) fn step_pane(&mut self, back: bool, tx: &mut Tx) {
        let (left, right) = self.docked();
        let panes: Vec<Pane> = [(Pane::Sidebar, left), (Pane::Note, true), (Pane::Outline, right)].into_iter().filter(|p| p.1).map(|p| p.0).collect();
        let here = panes.iter().position(|&p| p == pane_now(tx)).unwrap_or(1.min(panes.len() - 1));
        let n = panes.len();
        let to = panes[if back { (here + n - 1) % n } else { (here + 1) % n }];
        match to {
            Pane::Note => self.keys_to_note(tx),
            Pane::Sidebar => {
                self.wake_quiet_typing(true);
                tx.focus(self.sidebar_stop(), true);
            }
            Pane::Outline => {
                self.wake_quiet_typing(true);
                tx.focus(self.outline_stop(), true);
            }
        }
    }

    /// Whether the sidebar and the outline are docked beside the page, where F6 reaches them.
    /// A drawer is a layer, which holds the keyboard itself.
    pub(crate) fn docked(&self) -> (bool, bool) {
        let w = self.view_w.get();
        let vault = self.screen == Screen::Vault;
        let layout = self.active_layout();
        let zen = vault && self.focus && layout.is_some_and(|l| l.spec().supports_zen);
        let left = vault && self.persist.left_open && !zen && w >= crate::app::SIDEBAR_DOCK_W;
        let right = vault
            && !zen
            && w >= crate::app::OUTLINE_DOCK_W
            && layout.is_some_and(|l| {
                self.layout_right_open(l)
                    && match l {
                        crate::layout::Layout::File(_) => true,
                        crate::layout::Layout::Canvas => true,
                        crate::layout::Layout::Folder(crate::layout::FolderLayout::Attachments) => {
                            self.attachments_selected_item().is_some_and(|i| !i.backlinks.is_empty())
                        }
                        crate::layout::Layout::Folder(crate::layout::FolderLayout::Trash) => false,
                    }
            });
        (left, right)
    }

    /// Where F6 puts the keyboard in the sidebar (SB-97): the filled result while search
    /// shows, else the active tab while the shelf shows (SB-125), else the tree's current row,
    /// else the tree, else the search field. A folded section shows none of its rows.
    pub(crate) fn sidebar_stop(&self) -> String {
        use crate::sidebar::Section;
        if self.note_mode() {
            let shown = self.shelved().or_else(|| self.shelf().into_iter().next());
            return shown.map_or_else(|| "open-notes".into(), |t| t.key());
        }
        if let Some(r) = self.results() {
            return self
                .res_focus
                .clone()
                .filter(|k| r.rows().any(|row| row.key() == *k))
                .or_else(|| r.first().map(|row| row.key()))
                .unwrap_or_else(|| "search".into());
        }
        let folded = self.side_folded();
        if let Some(t) = self.shelved().filter(|_| self.shelf_shows() && folded != Some(Section::Shelf)) {
            return t.key();
        }
        self.tree_stop().unwrap_or_else(|| if self.search_active() { "search".into() } else { "side-search-btn".into() })
    }

    /// The tree's stop: its current row, the open note's, while the note's folders are open,
    /// else the tree itself. None while the vault is folded or holds nothing.
    pub(crate) fn tree_stop(&self) -> Option<String> {
        if self.side_folded() == Some(crate::sidebar::Section::Vault) {
            return None;
        }
        let shows = |path: &str| {
            let dir = crate::md::dir(path);
            dir.is_empty() || dir.split('/').scan(String::new(), |at, part| {
                if !at.is_empty() {
                    at.push('/');
                }
                at.push_str(part);
                Some(at.clone())
            }).all(|d| self.expanded.contains(&d))
        };
        match self.active.as_deref() {
            Some(a) if a == crate::attachments::ATTACHMENTS_TAB && self.has_attachments_folder() => {
                Some(crate::folders::row_key("dir", crate::images::ATTACHMENTS))
            }
            Some(a) if a == crate::trash::TRASH_TAB => {
                Some(crate::folders::row_key("dir", crate::folders::TRASH_DIR))
            }
            Some(a) if crate::canvas::is_canvas(a) && self.canvases().contains_key(a) && shows(a) => {
                Some(crate::folders::row_key("canvas", a))
            }
            Some(a) if self.files().contains_key(a) && shows(a) => Some(crate::folders::row_key("file", a)),
            _ if !self.files().is_empty()
                || self.vault.as_ref().is_some_and(|v| !v.folders.is_empty() || !v.canvases().is_empty()) =>
            {
                Some("tree".into())
            }
            _ => None,
        }
    }

    /// Where F6 puts the keyboard in the outline/inspector: on the Gallery Tab, the first backlink
    /// row; on a note, the heading being read or written (or active Kanban column in Board mode),
    /// else the first visible row, else the filter field.
    fn outline_stop(&self) -> String {
        if matches!(
            self.active_layout(),
            Some(crate::layout::Layout::Folder(crate::layout::FolderLayout::Attachments))
        ) {
            return "insp-bl-0".into();
        }
        if matches!(self.active_layout(), Some(crate::layout::Layout::Canvas)) {
            return "canvas-show-drawn".into();
        }
        let doc = self.active_text();
        let heads = crate::md::headings(doc);
        if self.mode == Mode::Board && self.active_is_kanban() {
            let cols = self.outline_board_columns(&heads);
            let cur = cols.iter().position(|c| c.active).or((!cols.is_empty()).then_some(0));
            return match cur {
                Some(n) => format!("ol-{}", cols[n].head_idx),
                None => if self.outline_filter_active() { "outline-filter".into() } else { "outline-filter-btn".into() },
            };
        }
        let rows = self.outline_rows(&heads);
        let filtering = !self.outline_query.text.trim().is_empty();
        let cur = self
            .reader
            .map
            .borrow()
            .outline
            .marked
            .filter(|&n| n < rows.len())
            .or_else(|| match self.mode {
                Mode::Source | Mode::Edit => {
                    let caret = if self.mode == Mode::Edit {
                        self.wysiwym_caret_global().map_or(0, |(_, f)| f.min(doc.len()))
                    } else {
                        self.active.as_ref().and_then(|a| self.edits.get(a)).map_or(0, |e| e.focus.min(doc.len()))
                    };
                    let (line, _) = crate::md::line_col(doc, caret);
                    if filtering {
                        let owner = (0..heads.len()).rfind(|&i| heads[i].level <= 4 && heads[i].line <= line)?;
                        rows.iter().position(|r| r.head_idx == owner)
                    } else {
                        rows.iter().rposition(|r| r.line <= line)
                    }
                }
                Mode::Map => self.map_heading_line(4).and_then(|l| {
                    if filtering {
                        rows.iter().position(|r| r.line == l)
                    } else {
                        rows.iter().rposition(|r| r.line <= l)
                    }
                }),
                Mode::Preview | Mode::Board => None,
            });
        match cur.or((!rows.is_empty()).then_some(0)) {
            Some(n) => format!("ol-{}", rows[n].head_idx),
            None => if self.outline_filter_active() { "outline-filter".into() } else { "outline-filter-btn".into() },
        }
    }
}
