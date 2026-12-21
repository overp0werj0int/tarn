//! The keyboard help sheet's rows, per mode, and its search: which rows a query keeps, which
//! one is selected, and what Enter runs (RD-86 to RD-91, RD-105, WR-166, MAP-063).

use rune::{Key, KeyEvent, TextEdit, Tx};

use crate::app::{App, Mode};
use crate::keymap::{self, Overrides};
use crate::layout::{FolderLayout, Layout};

/// One row of the help sheet: what it does and the actions whose keys it shows.
pub struct Row {
    pub what: &'static str,
    pub ids: &'static [&'static str],
    /// Static chord specs for focus-scoped navigation hints (e.g. sidebar & Open shelf keys)
    /// that are not top-level keymap table entries: one list per action, its primary chord first.
    pub keys: &'static [&'static [&'static str]],
    /// Whether Enter or a click runs the row's first action. A range ("Heading 1 to 6") or a
    /// key that only acts in a field shows its keys and runs nothing.
    pub runs: bool,
}

pub type Group = (&'static str, &'static [Row]);

const fn h(what: &'static str, ids: &'static [&'static str]) -> Row {
    Row { what, ids, keys: &[], runs: true }
}

/// A row that lists keys and runs nothing.
const fn k(what: &'static str, ids: &'static [&'static str]) -> Row {
    Row { what, ids, keys: &[], runs: false }
}

/// A row that lists literal chord specs (e.g. sidebar/shelf list navigation) and runs nothing.
const fn s(what: &'static str, keys: &'static [&'static [&'static str]]) -> Row {
    Row { what, ids: &[], keys, runs: false }
}

/// Sidebar tree & Open shelf list navigation keys (shown in every mode's help).
const SIDEBAR: Group = (
    "Sidebar & tabs",
    &[
        s("Rename selected note or folder", &[&["F2"]]),
        s("Move selected note or tab to trash", &[&["Delete"]]),
        s("Reorder open tab up / down", &[&["Alt+Up"], &["Alt+Down"]]),
        s("Fold / unfold folder in tree", &[&["Left"], &["Right"]]),
        s("Row context menu", &[&["Shift+F10"]]),
    ],
);

/// The window's own keys, the same in every mode.
const APP: Group = (
    "App",
    &[
        h("Command palette", &["app.command-palette"]),
        h("Search all notes", &["app.search-notes"]),
        h("Sidebar", &["app.toggle-sidebar"]),
        h("Next / previous pane", &["app.next-pane", "app.previous-pane"]),
        h("Zen mode", &["app.focus-mode"]),
        h("Settings", &["app.settings"]),
        h("Insert an image", &["app.insert-image"]),
        h("Lock note / lock all", &["note.lock", "note.lock-all"]),
        h("Undo the delete", &["app.undo-delete"]),
        h("Quit", &["app.quit"]),
    ],
);

/// The reader's groups (RD-90), then the window's.
const READER: &[Group] = &[
    (
        "Read",
        &[
            h("Scroll", &["reader.scroll-down", "reader.scroll-up"]),
            h("Page down / up", &["reader.page-down", "reader.page-up"]),
            h("Top / bottom", &["reader.top", "reader.bottom"]),
            h("Sidebar", &["reader.toggle-sidebar"]),
            h("Outline", &["reader.toggle-outline", "app.toggle-outline"]),
            h("Readable / full width", &["reader.toggle-wide"]),
            h("Choose the layout", &["reader.layout"]),
            h("Fold / unfold section", &["reader.toggle-fold"]),
            h("Zoom text", &["app.zoom-in", "app.zoom-out", "app.zoom-reset"]),
            h("Source / edit / preview / map / board", &["app.mode-source", "app.mode-edit", "reader.mode-preview", "app.mode-preview", "reader.mode-map", "app.mode-map", "reader.mode-board"]),
            h("Zen / settings / image", &["reader.focus-mode", "reader.settings", "reader.insert-image"]),
        ],
    ),
    (
        "Find & copy",
        &[
            h("Find", &["reader.find"]),
            h("Next / previous match", &["reader.find-next", "reader.find-previous"]),
            h("Close find or clear the selection", &["reader.escape", "app.escape"]),
            k("Copy or edit a block", &["reader.block-menu"]),
            k("Copy the block under the mouse", &["reader.copy-block-under-pointer"]),
            h("Select all", &["reader.select-all"]),
            h("Copy the selection", &["reader.copy-selection"]),
            h("Copy the whole note", &["reader.copy-all"]),
        ],
    ),
    (
        "Edit",
        &[
            h("Edit the whole note", &["app.mode-source"]),
            k("Edit the block under the mouse", &["reader.edit-block"]),
            k("Edit its section", &["reader.edit-section"]),
            h("Undo / redo", &["reader.undo", "reader.redo"]),
            k("In the edit sheet: save to the file / cancel", &["sheet.save", "sheet.cancel"]),
        ],
    ),
    (
        "File",
        &[
            h("Open a note", &["app.quick-switcher"]),
            h("New note", &["app.new-note"]),
            h("Save now", &["reader.save", "app.save"]),
            h("Read from disk", &["reader.read-from-disk", "app.read-from-disk"]),
            h("Next / previous tab", &["app.next-tab", "app.previous-tab"]),
            h("Go back / forward", &["app.nav-back", "app.nav-forward"]),
            k("Switch tab 1 to 9", &["app.tab-1", "app.tab-9"]),
            h("Close / reopen tab", &["app.close-tab", "app.reopen-tab"]),
            h("This sheet", &["reader.help", "app.help"]),
        ],
    ),
    APP,
    SIDEBAR,
];

/// The writer's groups (WR-166), then the window's.
const WRITER: &[Group] = &[
    (
        "Write",
        &[
            h("Bold / italic", &["writer.bold", "writer.italic"]),
            h("Inline code / strikethrough", &["writer.inline-code", "writer.strikethrough"]),
            h("Link / note link", &["writer.link", "writer.wiki-link"]),
            h("Blockquote", &["writer.blockquote"]),
            k("Heading 1 to 6", &["writer.heading-1", "writer.heading-6"]),
            h("Plain paragraph", &["writer.plain-paragraph"]),
            h("Numbered / bulleted / task list", &["writer.numbered-list", "writer.bulleted-list", "writer.task-list"]),
            h("Toggle task", &["writer.toggle-checkbox"]),
            h("Move line up / down", &["writer.move-up", "writer.move-down"]),
            h("Indent / outdent", &["writer.indent", "writer.outdent"]),
            h("Continue a list or quote", &["writer.continue-block"]),
            h("Follow the link", &["writer.follow-link", "writer.follow-link-click"]),
        ],
    ),
    (
        "View",
        &[
            h("Source / edit / preview / map", &["app.mode-source", "app.mode-edit", "app.mode-preview", "app.mode-map"]),
            h("Find", &["writer.find"]),
            h("Find and replace", &["writer.replace"]),
            h("Next / previous match", &["writer.find-next", "writer.find-previous"]),
            h("Close find, else show the preview", &["writer.escape", "app.escape"]),
            h("Paragraph focus", &["writer.paragraph-focus"]),
            h("Typewriter scrolling", &["writer.typewriter"]),
            h("Next font", &["writer.next-font"]),
            h("Outline", &["app.toggle-outline"]),
            h("Zoom text", &["app.zoom-in", "app.zoom-out", "app.zoom-reset"]),
        ],
    ),
    (
        "File",
        &[
            h("Save", &["app.save"]),
            h("Read from disk", &["app.read-from-disk"]),
            h("New note", &["app.new-note"]),
            h("Open a note", &["app.quick-switcher"]),
            h("Next / previous tab", &["app.next-tab", "app.previous-tab"]),
            h("Go back / forward", &["app.nav-back", "app.nav-forward"]),
            k("Switch tab 1 to 9", &["app.tab-1", "app.tab-9"]),
            h("Close / reopen tab", &["app.close-tab", "app.reopen-tab"]),
            h("This sheet", &["app.help"]),
        ],
    ),
    APP,
    SIDEBAR,
];

/// The map's groups (MAP-063): its edits on the left, its views, files and the window's on the right.
const MAP: &[Group] = &[
    (
        "Navigate",
        &[
            h("Select left / right", &["map.left", "map.right"]),
            h("Select up / down", &["map.up", "map.down"]),
            h("Multi-select", &["map.select-left", "map.select-right", "map.select-up", "map.select-down", "map.toggle-select"]),
            h("Root", &["map.root"]),
            h("Page down / up", &["map.page-down", "map.page-up"]),
            h("Preview the node", &["map.preview"]),
            h("Fold / unfold", &["map.fold", "map.unfold"]),
            h("Fold or unfold", &["map.toggle-fold"]),
            h("Fold or unfold sub-branches", &["map.toggle-fold-recursive"]),
            h("Show branch only", &["map.branch-only"]),
            h("Unfold everything / fold to a level", &["map.expand-all", "map.collapse-to-level"]),
            h("Follow the node's link", &["map.follow-link"]),
        ],
    ),
    (
        "Edit",
        &[
            h("Edit the node / its branch", &["map.edit", "map.edit-subtree"]),
            k("Node menu", &["map.node-menu"]),
            h("Add a child / sibling / sibling before", &["map.add-child", "map.add-sibling", "map.add-sibling-before"]),
            h("Delete the branch", &["map.delete"]),
            h("Tick the task", &["map.toggle-task"]),
            h("Move the node", &["map.move-up", "map.move-down", "map.move-left", "map.move-right"]),
            h("Move node to heading", &["map.move-to-heading"]),
            h("Outdent", &["map.outdent"]),
            k("Heading 1 to 6", &["map.heading-1", "map.heading-6"]),
            h("Convert to paragraph / task / bullet / number", &["map.paragraph", "map.task", "map.bulleted", "map.numbered"]),
            h("Undo / redo", &["map.undo", "map.redo"]),
            h("Cut / copy node / branch", &["map.cut", "map.copy-node", "map.copy-subtree"]),
            h("Copy the whole note", &["map.copy-all"]),
            k("Paste as child / sibling", &["map.paste"]),
        ],
    ),
    (
        "Naming a node",
        &[
            k("Commit / new line", &["mapedit.commit", "mapedit.newline"]),
            k("Cancel", &["mapedit.cancel"]),
            k("Commit and add a child / outdent", &["mapedit.commit-add-child", "mapedit.commit-outdent"]),
            k("Bold / italic / inline code", &["writer.bold", "writer.italic", "writer.inline-code"]),
            k("Strikethrough / link / note link", &["writer.strikethrough", "writer.link", "writer.wiki-link"]),
            k("New node: paragraph", &["mapedit.paragraph"]),
            k("New node: heading 1 to 6", &["mapedit.heading-1", "mapedit.heading-6"]),
            k("New node: numbered / bulleted / task", &["mapedit.numbered", "mapedit.bulleted", "mapedit.task"]),
        ],
    ),
    (
        "Canvas",
        &[
            h("Fit the map", &["map.fit"]),
            h("Choose the layout", &["map.layout"]),
            h("Zoom in / out", &["map.zoom-in", "app.zoom-in", "map.zoom-out", "app.zoom-out"]),
            h("Zoom 100%", &["app.zoom-reset"]),
            h("Centre the node", &["map.center"]),
        ],
    ),
    (
        "Find & views",
        &[
            h("Find", &["map.find"]),
            h("Next / previous match", &["map.find-next", "map.find-previous"]),
            h("Close find or cancel drag", &["map.escape", "app.escape"]),
            h("Sidebar", &["map.toggle-sidebar"]),
            h("Outline", &["map.toggle-outline", "app.toggle-outline"]),
            h("Source / edit / preview / map / board", &["app.mode-source", "app.mode-edit", "map.mode-preview", "app.mode-preview", "map.mode-map", "app.mode-map", "map.mode-board"]),
            h("Zen / settings / image", &["map.focus-mode", "map.settings", "map.insert-image"]),
            h("This sheet", &["map.help", "app.help"]),
        ],
    ),
    (
        "File",
        &[
            h("Open a note", &["app.quick-switcher"]),
            h("New note", &["app.new-note"]),
            h("Save now", &["map.save", "app.save"]),
            h("Read from disk", &["map.read-from-disk", "app.read-from-disk"]),
            h("Next / previous tab", &["app.next-tab", "app.previous-tab"]),
            k("Switch tab 1 to 9", &["app.tab-1", "app.tab-9"]),
            h("Close / reopen tab", &["app.close-tab", "app.reopen-tab"]),
        ],
    ),
    APP,
    SIDEBAR,
];

/// The board's groups (BRD-029).
const BOARD: &[Group] = &[
    (
        "Navigate",
        &[
            h("Select left / right", &["board.left", "board.right"]),
            h("Select up / down", &["board.up", "board.down"]),
            h("Multi-select", &["board.select-left", "board.select-right", "board.select-up", "board.select-down", "board.toggle-select"]),
            h("Select down to column end", &["board.select-column-down"]),
            h("First / last column", &["board.home", "board.end"]),
            h("Page down / up", &["board.page-down", "board.page-up"]),
            h("Follow the card's link", &["board.follow-link"]),
        ],
    ),
    (
        "Edit",
        &[
            h("Move card up / down", &["board.move-up", "board.move-down"]),
            h("Move card or column left / right", &["board.move-left", "board.move-right"]),
            h("Move card to column", &["board.move-to-column"]),
            h("Edit card tags", &["board.tags"]),
            h("New task", &["board.new-task"]),
            h("Tick the task", &["board.toggle-task"]),
            h("Preview card or column", &["board.open"]),
            h("Edit card or column", &["board.edit"]),
            h("Fold / unfold", &["board.fold", "board.unfold"]),
            h("Fold or unfold", &["board.toggle-fold"]),
            k("Card menu", &["board.card-menu"]),
            h("Copy Markdown", &["board.copy"]),
            h("Copy the whole note", &["board.copy-all"]),
            h("Delete the card", &["board.delete"]),
            h("Undo / redo", &["board.undo", "board.redo"]),
        ],
    ),
    (
        "Find & views",
        &[
            h("Find", &["board.find"]),
            h("Choose the layout", &["board.layout"]),
            h("Next / previous match", &["board.find-next", "board.find-previous"]),
            h("Close find or cancel drag", &["board.escape", "app.escape"]),
            h("Sidebar", &["board.toggle-sidebar"]),
            h("Outline", &["board.toggle-outline", "app.toggle-outline"]),
            h("Source / edit / preview / map / board", &["app.mode-source", "app.mode-edit", "board.mode-preview", "app.mode-preview", "board.mode-map", "app.mode-map", "board.mode-board"]),
            h("Zen / settings / image", &["board.focus-mode", "board.settings", "board.insert-image"]),
            h("Zoom text", &["app.zoom-in", "app.zoom-out", "app.zoom-reset"]),
            h("This sheet", &["board.help", "app.help"]),
        ],
    ),
    (
        "File",
        &[
            h("Open a note", &["app.quick-switcher"]),
            h("New note", &["app.new-note"]),
            h("Save now", &["board.save", "app.save"]),
            h("Read from disk", &["board.read-from-disk", "app.read-from-disk"]),
            h("Next / previous tab", &["app.next-tab", "app.previous-tab"]),
            k("Switch tab 1 to 9", &["app.tab-1", "app.tab-9"]),
            h("Close / reopen tab", &["app.close-tab", "app.reopen-tab"]),
        ],
    ),
    APP,
    SIDEBAR,
];

/// Attachments gallery groups.
const ATTACHMENTS: &[Group] = &[
    (
        "Browse",
        &[
            s("Navigate grid", &[&["Left"], &["Right"], &["Up"], &["Down"]]),
            s("Page down / up", &[&["PageDown"], &["PageUp"]]),
            s("First / last item", &[&["Home"], &["End"]]),
            s("Preview image", &[&["Space"]]),
            s("Open linking note", &[&["Enter"]]),
            s("Find in attachments", &[&["Ctrl+F", "/"]]),
            s("Next / previous match", &[&["n", "F3"], &["N", "Shift+F3"]]),
            s("Close find or leave zen", &[&["Esc"]]),
        ],
    ),
    (
        "Actions",
        &[
            s("Copy Markdown link", &[&["Ctrl+C"]]),
            s("Move to trash", &[&["Delete", "Backspace"]]),
            s("Item context menu", &[&["Right-click", "Shift+F10"]]),
            h("Read from disk", &["app.read-from-disk"]),
            h("Inspector panel", &["app.toggle-outline"]),
            h("Next / previous tab", &["app.next-tab", "app.previous-tab"]),
            h("Close / reopen tab", &["app.close-tab", "app.reopen-tab"]),
            s("This sheet", &[&["?", "F1"]]),
        ],
    ),
    APP,
    SIDEBAR,
];

const CANVAS: &[Group] = &[
    (
        "Cards & notes",
        &[
            s("Step into note / edit card", &[&["Enter"]]),
            s("Peek note (hold + drag to pan)", &[&["Space"]]),
            s("Open note beside canvas", &[&["Ctrl+Enter"]]),
            s("Open note in tab", &[&["Ctrl+Shift+Enter"]]),
            s("Switch view (Source … Board)", &[&["1"], &["5"]]),
            s("Choose view & layout", &[&["l"]]),
            s("Heading depth (less / more)", &[&["-"], &["+"]]),
            s("Pull / lift onto canvas", &[&["p"], &["Shift+L"]]),
            s("Remove selected", &[&["Delete"], &["Backspace"]]),
        ],
    ),
    (
        "Tools & drawing",
        &[
            s("Select / Hand / Insert", &[&["v"], &["h"], &["i"]]),
            s("New note / Text card / Sticky", &[&["n"], &["t"], &["s"]]),
            s("Rect / Ellipse / Diamond", &[&["r"], &["o"], &["d"]]),
            s("Line / Multiline", &[&["l"], &["6"]]),
            s("Freehand pen / Draw to shape", &[&["p"], &["Alt+V"]]),
            s("Connect cards", &[&["c"]]),
            s("Edit line / polygon points", &[&["Ctrl+Enter"]]),
            s("Group / Ungroup", &[&["Ctrl+G"], &["Ctrl+Shift+G"]]),
            s("Copy / Paste cards or group", &[&["Ctrl+C"], &["Ctrl+V"]]),
        ],
    ),
    (
        "Navigate & play",
        &[
            s("Fit all cards", &[&["f"]]),
            s("Find across cards", &[&["Ctrl+F"]]),
            s("Play / stop story path", &[&["Ctrl+Shift+P"]]),
            s("Navigate / select objects", &[&["←", "→"], &["Shift+←", "Shift+→"]]),
            s("Move selected objects", &[&["Alt+←", "Alt+→"]]),
            s("Follow line / next card", &[&["Tab"]]),
            s("Undo / Redo", &[&["Ctrl+Z"], &["Ctrl+Shift+Z"]]),
            s("Step out / close", &[&["Esc"]]),
            s("This sheet", &[&["?", "F1"]]),
        ],
    ),
    APP,
    SIDEBAR,
];

/// A layout's groups, and how many of them make the left column on a wide window (WR-163).
pub fn groups_for(layout: Layout) -> (&'static [Group], usize) {
    match layout {
        Layout::File(Mode::Preview) => (READER, 3),
        Layout::File(Mode::Source | Mode::Edit) => (WRITER, 2),
        Layout::File(Mode::Map) => (MAP, 3),
        Layout::File(Mode::Board) => (BOARD, 2),
        Layout::Canvas => (CANVAS, 3),
        Layout::Folder(FolderLayout::Attachments) => (ATTACHMENTS, 2),
    }
}

/// A file mode's groups, and how many of them make the left column on a wide window (WR-163).
#[allow(dead_code)]
pub fn groups(mode: Mode) -> (&'static [Group], usize) {
    groups_for(Layout::File(mode))
}

/// Whether two ids are the ends of a numbered range (`app.tab-1`, `app.tab-9`).
pub fn is_range(a: &str, b: &str) -> bool {
    a.strip_suffix("-1").is_some_and(|stem| b.strip_prefix(stem).is_some_and(|n| matches!(n, "-6" | "-9")))
}

/// A chord as its spec (`Ctrl+F`) and its keycap label (`⌃ F`).
type Chord = (String, String);

/// Every user-facing chord of `id` from `km`, primary first (hiding internal shifted-key aliases
/// like `Ctrl+?`).
fn chord_pairs(km: &Overrides, id: &str) -> Vec<Chord> {
    km.chords(id).into_iter().filter(|s| !keymap::is_display_alias(s)).map(|s| (s.to_string(), keymap::label_of(s))).collect()
}

/// Every user-facing chord label of `id` from `km`, primary first.
pub fn chords(km: &Overrides, id: &str) -> Vec<String> {
    km.display_labels(id)
}

/// The actions a row shows keys for, in order, each with its chords, primary first. An action
/// merges into the one before it when both have the same name (`reader.save` and `app.save`),
/// and a chord an earlier action already showed is dropped.
fn row_actions(km: &Overrides, r: &Row) -> Vec<Vec<Chord>> {
    let mut groups: Vec<(Option<&'static str>, Vec<Chord>)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let fresh = |list: Vec<Chord>, seen: &mut Vec<String>| -> Vec<Chord> {
        list.into_iter()
            .filter(|(_, lbl)| {
                let new = !seen.contains(lbl);
                if new {
                    seen.push(lbl.clone());
                }
                new
            })
            .collect()
    };
    for &id in r.ids {
        let name = keymap::action(id).map(|a| a.name);
        let mut list = chord_pairs(km, id);
        if id == "map.node-menu" {
            list.retain(|(_, lbl)| *lbl != keymap::label_of("Shift+F10"));
            list.insert(0, ("Shift+F10".to_string(), keymap::label_of("Shift+F10")));
        }
        let list = fresh(list, &mut seen);
        if list.is_empty() {
            continue;
        }
        match groups.last_mut() {
            Some((last, chords)) if last.is_some() && *last == name => chords.extend(list),
            _ => groups.push((name, list)),
        }
    }
    let mut out: Vec<Vec<Chord>> = groups.into_iter().map(|(_, g)| g).collect();
    for keys in r.keys {
        let list = fresh(keys.iter().map(|k| ((*k).to_string(), keymap::label_of(k))).collect(), &mut seen);
        if !list.is_empty() {
            out.push(list);
        }
    }
    out
}

/// One visual token inside a help row's keycap column: either a compact `<kbd>` badge or a muted
/// separator (`/` between actions, or `–` for numbered ranges).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyToken {
    Kbd(String),
    Sep(&'static str),
}

/// A help row's keycaps: one chord per action, `/` between actions, and `–` between the ends of
/// a numbered range (`app.tab-1`..`app.tab-9`). Each action shows its primary chord, the first
/// the keymap lists, unless a word of the query `q` is one of its other chords: then that one,
/// so a row found by an alternate shows it. The others still act, and Settings lists them.
pub fn row_tokens(km: &Overrides, r: &Row, q: &str) -> Vec<KeyToken> {
    if r.ids.len() == 2 && is_range(r.ids[0], r.ids[1]) {
        let mut out = Vec::new();
        if let Some(a) = chords(km, r.ids[0]).into_iter().next() {
            out.push(KeyToken::Kbd(a));
        }
        out.push(KeyToken::Sep("\u{2013}"));
        if let Some(b) = chords(km, r.ids[1]).into_iter().next() {
            out.push(KeyToken::Kbd(b));
        }
        return out;
    }
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    let typed = |(spec, lbl): &&Chord| words.iter().any(|w| *w == spec.to_lowercase() || *w == lbl.to_lowercase());
    let mut out = Vec::new();
    for (i, chords) in row_actions(km, r).iter().enumerate() {
        if i > 0 {
            out.push(KeyToken::Sep("/"));
        }
        let (_, lbl) = chords.iter().find(typed).unwrap_or(&chords[0]);
        out.push(KeyToken::Kbd(lbl.clone()));
    }
    out
}

/// What runs when the row is picked: its first action that does something here.
pub fn action(r: &Row) -> Option<&'static keymap::Action> {
    r.runs.then(|| r.ids.iter().find(|id| crate::keys::handler(id).is_some()).and_then(|id| keymap::action(id))).flatten()
}

/// The groups the query keeps for `layout`, each with the rows whose words, keys or action names
/// hold every word of it; with no query, every row.
pub fn filter_for(km: &Overrides, layout: Layout, q: &str) -> Vec<(&'static str, Vec<&'static Row>)> {
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    groups_for(layout)
        .0
        .iter()
        .map(|(title, rows)| {
            let kept = rows
                .iter()
                .filter(|r| {
                    let hay = std::iter::once(r.what.to_string())
                        .chain(std::iter::once(title.to_string()))
                        .chain(r.ids.iter().flat_map(|id| {
                            keymap::action(id)
                                .map(|a| a.name.to_string())
                                .into_iter()
                                .chain(km.chords(id).into_iter().map(str::to_string))
                                .chain(chords(km, id))
                        }))
                        .chain(r.keys.iter().flat_map(|a| a.iter()).flat_map(|k| [(*k).to_string(), keymap::label_of(k)]))
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_lowercase();
                    words.iter().all(|w| hay.contains(w.as_str()))
                })
                .collect();
            (*title, kept)
        })
        .filter(|(_, rows): &(_, Vec<_>)| !rows.is_empty())
        .collect()
}

/// The groups the query keeps for a file mode.
#[allow(dead_code)]
pub fn filter(km: &Overrides, mode: Mode, q: &str) -> Vec<(&'static str, Vec<&'static Row>)> {
    filter_for(km, Layout::File(mode), q)
}

/// The rows Up and Down step through, in order: those that run something.
pub fn picks(found: &[(&'static str, Vec<&'static Row>)]) -> Vec<&'static Row> {
    found.iter().flat_map(|(_, rows)| rows.iter().copied()).filter(|r| action(r).is_some()).collect()
}

/// How many of the kept groups `found` make the left column of a two-column sheet. With no
/// query, the layout's own split (WR-163), so each group keeps its place. With one, the kept
/// groups flow from the top of the left column: all of them there while they fit in `room` rows
/// (a group's caption counts as one), else split where the two columns come out most even.
pub fn left_groups(layout: Layout, found: &[(&'static str, Vec<&'static Row>)], query: bool, room: usize) -> usize {
    if !query {
        let (all, left) = groups_for(layout);
        return found.iter().take_while(|(t, _)| all.iter().position(|(g, _)| g == t).is_some_and(|gi| gi < left)).count();
    }
    let rows: Vec<usize> = found.iter().map(|(_, r)| r.len() + 1).collect();
    let total: usize = rows.iter().sum();
    if total <= room {
        return found.len();
    }
    let mut best = (usize::MAX, 0);
    let mut left = 0;
    for split in 0..=rows.len() {
        let tallest = left.max(total - left);
        if tallest <= best.0 {
            best = (tallest, split);
        }
        if let Some(n) = rows.get(split) {
            left += n;
        }
    }
    best.1
}

/// The help sheet's search: its query, which layout's sheet it displays, and which runnable row is selected (if any).
pub struct Search {
    pub q: TextEdit,
    pub layout: Layout,
    pub idx: Option<usize>,
    /// Incremented whenever the active layout tab changes so the sheet slides between pages.
    pub slide_gen: u64,
    /// Horizontal slide direction (`+1` right-to-left, `-1` left-to-right, `0` no slide).
    pub slide_dir: i8,
}

impl Default for Search {
    fn default() -> Self {
        Self::for_layout(Layout::File(Mode::Preview))
    }
}

impl Search {
    pub fn for_layout(layout: Layout) -> Self {
        Self { q: TextEdit::default(), layout, idx: None, slide_gen: 0, slide_dir: 0 }
    }

    pub fn set_layout(&mut self, layout: Layout) {
        if self.layout == layout {
            return;
        }
        let order = |l: Layout| match l {
            Layout::File(Mode::Source) => 0u8,
            Layout::File(Mode::Edit) => 1,
            Layout::File(Mode::Preview) => 2,
            Layout::File(Mode::Map) => 3,
            Layout::File(Mode::Board) => 4,
            Layout::Canvas => 5,
            Layout::Folder(FolderLayout::Attachments) => 5,
        };
        self.slide_dir = if order(layout) > order(self.layout) { 1 } else { -1 };
        self.slide_gen += 1;
        self.layout = layout;
        self.idx = (!self.q.text.trim().is_empty()).then_some(0);
    }
}

impl App {
    pub fn help_search(&self) -> Option<&Search> {
        self.open_layers().find_map(|l| match l {
            crate::layer::Layer::Help(h) => Some(h),
            _ => None,
        })
    }

    pub fn help_search_mut(&mut self) -> Option<&mut Search> {
        self.layers.iter_mut().find_map(|o| match &mut o.layer {
            crate::layer::Layer::Help(h) => Some(h),
            _ => None,
        })
    }

    fn current_help_layout(&self) -> Layout {
        self.help_search()
            .map(|h| h.layout)
            .or_else(|| self.active_layout())
            .unwrap_or(Layout::File(self.mode))
    }

    /// Whether `r` can run from the help sheet's `help_layout` tab right now.
    pub fn help_row_runnable(&self, help_layout: Layout, r: &'static Row) -> bool {
        action(r).is_some_and(|a| {
            if a.ctx.contains(&keymap::Ctx::Global) {
                return true;
            }
            let active = self.active_layout();
            if Some(help_layout) == active {
                return true;
            }
            match help_layout {
                Layout::File(m) => {
                    self.has_active_note()
                        && !self.active_locked()
                        && !(m == Mode::Board && !self.active_is_kanban())
                }
                Layout::Canvas => !self.note_mode() && self.is_canvas_tab(),
                Layout::Folder(FolderLayout::Attachments) => !self.note_mode() && self.has_attachments_folder(),
            }
        })
    }

    fn help_picks(&self, layout: Layout, found: &[(&'static str, Vec<&'static Row>)]) -> Vec<&'static Row> {
        picks(found).into_iter().filter(|r| self.help_row_runnable(layout, r)).collect()
    }

    /// Runnable row indices split into the left and right columns of the two-column Help sheet,
    /// for `Left` and `Right`, which pick across them only with no query.
    fn help_column_picks(&self, layout: Layout, found: &[(&'static str, Vec<&'static Row>)]) -> (Vec<usize>, Vec<usize>) {
        let split = left_groups(layout, found, false, 0);
        let mut left = Vec::new();
        let mut right = Vec::new();
        let mut n = 0usize;
        for (gi, (_, rows)) in found.iter().enumerate() {
            for r in rows {
                if self.help_row_runnable(layout, r) {
                    if gi < split {
                        left.push(n);
                    } else {
                        right.push(n);
                    }
                    n += 1;
                }
            }
        }
        (left, right)
    }

    /// The rows the help's query keeps, and the selected one among those that run.
    pub fn help_found(&self) -> (Vec<(&'static str, Vec<&'static Row>)>, Option<&'static Row>) {
        let layout = self.current_help_layout();
        let (q, idx) = self.help_search().map_or(("", None), |h| (h.q.text.as_str(), h.idx));
        let found = filter_for(&self.keymap, layout, q);
        let pick = idx.and_then(|i| self.help_picks(layout, &found).get(i).copied());
        (found, pick)
    }

    /// Closes the help and runs the row's action, switching modes first when running a
    /// mode-specific shortcut from another mode's tab so there are no silent dead clicks.
    pub fn help_run(&mut self, r: &'static Row, tx: &mut Tx) {
        let Some(a) = action(r) else { return };
        let help_layout = self.current_help_layout();
        let active = self.active_layout();
        let cross_layout = Some(help_layout) != active && !a.ctx.contains(&keymap::Ctx::Global);
        if cross_layout {
            match help_layout {
                Layout::File(help_mode) => {
                    if !self.has_active_note() || self.active_locked() || (help_mode == Mode::Board && !self.active_is_kanban()) {
                        return;
                    }
                }
                Layout::Canvas => {
                    if self.note_mode() || !self.is_canvas_tab() {
                        return;
                    }
                }
                Layout::Folder(FolderLayout::Attachments) => {
                    if self.note_mode() || !self.has_attachments_folder() {
                        return;
                    }
                }
            }
        }
        self.close_layer(tx);
        if cross_layout {
            match help_layout {
                Layout::File(help_mode) => self.show_mode(help_mode, tx),
                Layout::Canvas => {}
                Layout::Folder(FolderLayout::Attachments) => self.open_attachments(tx),
            }
        }
        if crate::layer::toggles(a.id) != Some(crate::layer::Kind::Help) {
            crate::keys::handler(a.id).expect("action() found one")(self, tx);
        }
    }

    /// A key in the open help (KEY-88, RD-105): Up and Down pick a row, Enter runs it, Esc
    /// clears the query and then closes, and every other key that is not the sheet's own goes
    /// to the search field.
    pub fn help_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let chord = crate::focus::chord(ev);
        let query = self.help_search().is_some_and(|h| !h.q.text.is_empty());
        match ev.key {
            Key::Escape if query => {
                if let Some(h) = self.help_search_mut() {
                    h.q = TextEdit::new("");
                    h.idx = None;
                }
                return true;
            }
            Key::Up | Key::Down if !chord && !ev.mods.shift => {
                let layout = self.current_help_layout();
                let cur = self.help_search().and_then(|h| h.idx);
                if ev.key == Key::Up && cur.is_none() {
                    return self.scroll_help(Key::Up, tx);
                }
                let (found, _) = self.help_found();
                let n = self.help_picks(layout, &found).len();
                if let Some(h) = self.help_search_mut()
                    && n > 0
                {
                    let next = match (ev.key.clone(), h.idx) {
                        (Key::Down, None) => Some(0),
                        (Key::Down, Some(i)) => Some((i + 1).min(n - 1)),
                        (Key::Up, Some(0)) => None,
                        (Key::Up, Some(i)) => Some(i - 1),
                        _ => None,
                    };
                    h.idx = next;
                    if let Some(i) = next {
                        tx.scroll_into_view(row_key(i));
                    }
                }
                return true;
            }
            Key::Left | Key::Right if !chord && !ev.mods.shift && !query => {
                let layout = self.current_help_layout();
                let (found, _) = self.help_found();
                let (left_col, right_col) = self.help_column_picks(layout, &found);
                if !left_col.is_empty() && !right_col.is_empty()
                    && let Some(h) = self.help_search_mut()
                {
                    let next = match ev.key {
                        Key::Right => match h.idx {
                            None => Some(right_col[0]),
                            Some(cur) => {
                                if let Some(pos) = left_col.iter().position(|&i| i == cur) {
                                    Some(right_col[pos.min(right_col.len() - 1)])
                                } else {
                                    Some(cur)
                                }
                            }
                        },
                        Key::Left => match h.idx {
                            None => Some(left_col[0]),
                            Some(cur) => {
                                if let Some(pos) = right_col.iter().position(|&i| i == cur) {
                                    Some(left_col[pos.min(left_col.len() - 1)])
                                } else {
                                    Some(cur)
                                }
                            }
                        },
                        _ => h.idx,
                    };
                    h.idx = next;
                    if let Some(i) = next {
                        tx.scroll_into_view(row_key(i));
                    }
                    return true;
                }
            }
            Key::Enter if !chord => {
                if let (_, Some(r)) = self.help_found() {
                    self.help_run(r, tx);
                }
                return true;
            }
            Key::PageUp | Key::PageDown if !chord && !ev.mods.shift => return self.scroll_help(ev.key.clone(), tx),
            // With a query, Home and End move the caret in it.
            Key::Home | Key::End if !chord && !ev.mods.shift && !query => return self.scroll_help(ev.key.clone(), tx),
            _ => {}
        }
        let own = self.keymap.lookup(keymap::Ctx::Help, ev);
        // `?` closes while the query is empty; Esc, F1 and Ctrl+/ always close.
        let closes = own.iter().any(|a| a.id == "help.close") && (chord || matches!(ev.key, Key::Escape | Key::Function(_)) || (!query && ev.key == Key::Text("?".into())));
        if closes {
            self.close_layer(tx);
            return true;
        }
        false
    }
}

/// The key of the `i`th runnable row, which Up and Down scroll into view.
pub fn row_key(i: usize) -> String {
    format!("help-pick-{i}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{Ctx, Status, TABLE};

    /// Every key bound in a mode shows in that mode's help sheet.
    #[test]
    fn every_bound_key_shows_in_its_modes_help() {
        let modes: [(Mode, &[Ctx]); 5] = [
            (Mode::Preview, &[Ctx::Global, Ctx::Reader]),
            (Mode::Source, &[Ctx::Global, Ctx::Writer]),
            (Mode::Edit, &[Ctx::Global, Ctx::Writer]),
            (Mode::Map, &[Ctx::Global, Ctx::Map, Ctx::MapEdit]),
            (Mode::Board, &[Ctx::Global, Ctx::Board]),
        ];
        let mut missing = Vec::new();
        for (mode, ctxs) in modes {
            let shown: Vec<&str> = groups(mode).0.iter().flat_map(|(_, rows)| rows.iter().flat_map(|r| r.ids.iter().copied())).collect();
            let covers = |id: &str| {
                shown.contains(&id) || id.rsplit_once('-').is_some_and(|(stem, n)| n.parse::<u8>().is_ok() && shown.contains(&format!("{stem}-1").as_str()))
            };
            for a in TABLE.iter().filter(|a| a.ctx.iter().any(|c| ctxs.contains(c)) && !matches!(a.status, Status::Deferred | Status::Dropped)) {
                if !a.default_chords().is_empty() && !covers(a.id) {
                    missing.push(format!("{mode:?}: {} ({})", a.id, a.name));
                }
            }
        }
        assert!(missing.is_empty(), "keys missing from help:\n{}", missing.join("\n"));
    }

    /// A mode's sheet shows only keys that act in that mode: each action is bound in one of the
    /// contexts the mode's keys go through (the preview's edit sheet is opened from it).
    #[test]
    fn every_key_shown_acts_in_its_mode() {
        let modes: [(Mode, &[Ctx]); 5] = [
            (Mode::Preview, &[Ctx::Global, Ctx::Reader, Ctx::Sheet]),
            (Mode::Source, &[Ctx::Global, Ctx::Writer]),
            (Mode::Edit, &[Ctx::Global, Ctx::Writer]),
            (Mode::Map, &[Ctx::Global, Ctx::Map, Ctx::MapEdit]),
            (Mode::Board, &[Ctx::Global, Ctx::Board]),
        ];
        for (mode, ctxs) in modes {
            for (_, rows) in groups(mode).0 {
                for r in rows.iter() {
                    for id in r.ids {
                        let a = keymap::action(id).expect("an action");
                        assert!(a.ctx.iter().any(|c| ctxs.contains(c)), "{mode:?} shows {id}, which acts only in {:?}", a.ctx);
                        assert!(!matches!(a.status, Status::Deferred | Status::Dropped), "{mode:?} shows {id}, which is not built");
                    }
                }
            }
        }
    }

    /// Every id a row names is an action, and a row that runs has one that does something.
    #[test]
    fn every_row_names_real_actions() {
        for mode in [Mode::Preview, Mode::Source, Mode::Edit, Mode::Map, Mode::Board] {
            for (_, rows) in groups(mode).0 {
                for r in rows.iter() {
                    for id in r.ids {
                        assert!(keymap::action(id).is_some() || *id == "map.node-menu", "{id} is not an action");
                    }
                    assert!(!r.runs || action(r).is_some(), "{} runs nothing", r.what);
                }
            }
        }
    }

    #[test]
    fn a_query_keeps_rows_by_words_and_keys() {
        let km = Overrides::default();
        let found = filter(&km, Mode::Source, "bold");
        assert_eq!(found.iter().map(|(_, r)| r.iter().map(|r| r.what).collect::<Vec<_>>()).collect::<Vec<_>>(), [["Bold / italic"]]);
        let by_key = filter(&km, Mode::Source, "ctrl+shift+9");
        assert_eq!(by_key.iter().flat_map(|(_, r)| r.iter().map(|r| r.what)).collect::<Vec<_>>(), ["Numbered / bulleted / task list"]);
        // Secondary chords are searchable and visible too.
        let by_secondary = filter(&km, Mode::Preview, "down");
        assert!(by_secondary.iter().flat_map(|(_, r)| r.iter().map(|r| r.what)).any(|w| w == "Scroll"));
        let by_select_all = filter(&km, Mode::Preview, "ctrl+a");
        assert!(by_select_all.iter().flat_map(|(_, r)| r.iter().map(|r| r.what)).any(|w| w == "Select all"));
        let by_block_menu = filter(&km, Mode::Preview, "shift+f10");
        assert!(by_block_menu.iter().flat_map(|(_, r)| r.iter().map(|r| r.what)).any(|w| w == "Copy or edit a block"));
        assert_eq!(chords(&km, "reader.block-menu"), vec!["Right-click", "⇧ F10"]);
        assert!(filter(&km, Mode::Map, "zzz").is_empty());
    }

    /// With no query each group keeps its column; with one the kept groups start at the top-left,
    /// all in the left column while they fit, else split evenly in order.
    #[test]
    fn a_query_flows_groups_from_the_top_left() {
        let km = Overrides::default();
        let board = Layout::File(Mode::Board);
        let all = filter_for(&km, board, "");
        assert_eq!(left_groups(board, &all, false, 0), groups_for(board).1);
        let tab = filter_for(&km, board, "tab");
        let tab_rows: usize = tab.iter().map(|(_, r)| r.len() + 1).sum();
        assert!(tab.len() > 1 && groups_for(board).0.iter().position(|(t, _)| *t == tab[0].0).unwrap() >= groups_for(board).1);
        assert_eq!(left_groups(board, &tab, true, tab_rows), tab.len(), "matches that fit all sit in the left column");
        let split = left_groups(board, &tab, true, tab_rows - 1);
        assert!(split > 0 && split < tab.len(), "matches that overflow continue in the right column");
    }

    /// A row shows one chord per action, its primary one, `/` between actions; a query naming
    /// an alternate shows that one instead.
    #[test]
    fn row_tokens_show_one_chord_per_action() {
        let km = Overrides::default();
        let primary = keymap::label_of("Ctrl");
        let find_row = |layout: Layout, what: &str| -> &'static Row {
            groups_for(layout)
                .0
                .iter()
                .flat_map(|(_, rows)| rows.iter())
                .find(|r| r.what == what)
                .unwrap_or_else(|| panic!("row {what:?} not found in {layout:?}"))
        };
        let kbd = |k: &str| KeyToken::Kbd(k.to_string());
        let preview = Layout::File(Mode::Preview);
        let source = Layout::File(Mode::Source);
        let attachments = Layout::Folder(FolderLayout::Attachments);
        let ctrl = |k: &str| kbd(&format!("{primary} {k}"));
        let slash = KeyToken::Sep("/");

        assert_eq!(row_tokens(&km, find_row(preview, "Find"), ""), vec![ctrl("F")]);
        assert_eq!(row_tokens(&km, find_row(preview, "Find"), "/"), vec![kbd("/")]);
        assert_eq!(row_tokens(&km, find_row(preview, "Copy or edit a block"), ""), vec![kbd("Right-click")]);
        assert_eq!(row_tokens(&km, find_row(Layout::File(Mode::Map), "Delete the branch"), ""), vec![kbd("⌦")]);
        assert_eq!(row_tokens(&km, find_row(preview, "Sidebar"), ""), vec![kbd("B")]);
        // Same-name mode and global actions are one action.
        assert_eq!(row_tokens(&km, find_row(preview, "Save now"), ""), vec![kbd("S")]);
        assert_eq!(row_tokens(&km, find_row(preview, "This sheet"), ""), vec![kbd("?")]);
        assert_eq!(row_tokens(&km, find_row(preview, "Page down / up"), ""), vec![kbd("␣"), slash.clone(), kbd("⇧ ␣")]);
        assert_eq!(row_tokens(&km, find_row(preview, "Next / previous match"), ""), vec![kbd("N"), slash.clone(), kbd("⇧ N")]);
        assert_eq!(row_tokens(&km, find_row(preview, "Next / previous match"), "f3"), vec![kbd("F3"), slash.clone(), kbd("⇧ N")]);
        assert_eq!(row_tokens(&km, find_row(preview, "Source / edit / preview / map / board"), ""), vec![ctrl("E"), slash.clone(), ctrl("⇧ E"), slash.clone(), kbd("P"), slash.clone(), kbd("M"), slash.clone(), kbd("K")]);
        assert_eq!(row_tokens(&km, find_row(preview, "Next / previous tab"), ""), vec![ctrl("⇥"), slash.clone(), ctrl("⇧ ⇥")]);
        assert_eq!(row_tokens(&km, find_row(preview, "Switch tab 1 to 9"), ""), vec![ctrl("1"), KeyToken::Sep("\u{2013}"), ctrl("9")]);
        // Esc from reader.escape and app.escape shows once.
        assert_eq!(row_tokens(&km, find_row(preview, "Close find or clear the selection"), ""), vec![kbd("⎋")]);
        assert_eq!(row_tokens(&km, find_row(source, "Bold / italic"), ""), vec![ctrl("B"), slash.clone(), ctrl("I")]);
        // Static rows: one chord per action too, and an alternate found by the query shows.
        assert_eq!(row_tokens(&km, find_row(attachments, "Next / previous match"), ""), vec![kbd("N"), slash.clone(), kbd("⇧ N")]);
        assert_eq!(row_tokens(&km, find_row(attachments, "Move to trash"), "backspace"), vec![kbd("⌫")]);
        // Alternates stay findable.
        for (q, what) in [("f3", "Next / previous match"), ("ctrl+pagedown", "Next / previous tab"), ("f1", "This sheet")] {
            assert!(filter_for(&km, preview, q).iter().flat_map(|(_, r)| r.iter()).any(|r| r.what == what), "{q} finds {what}");
        }
    }
}
