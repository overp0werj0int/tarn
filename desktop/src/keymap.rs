//! The keymap: every key the app answers, as a single unified table from a context and a chord
//! to a named action (`docs/reader-writer/behavior/keymap.md`, decision 0003), with user
//! overrides persisted in `~/.config/tarn/keybindings.json`.
//!
//! Chords are written as the spec writes them ("Ctrl+Shift+B", "j", "G", "g g", "Space"), so
//! the table reads against the spec line by line, and a test checks that they agree. What each
//! action does is `keys::handler`; an action with no handler yet falls through.

use std::collections::BTreeMap;

use rune::{Key, KeyEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ctx {
    Global,
    Reader,
    Writer,
    Sheet,
    Find,
    Palette,
    Field,
    Help,
    Rewrite,
    Map,
    MapEdit,
    Board,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    In,
    Adapted,
    Tarn,
    Deferred,
    Dropped,
}

pub struct Action {
    /// The KEY item in the spec, which the spec test reads.
    #[cfg_attr(not(test), allow(dead_code))]
    pub item: u16,
    pub id: &'static str,
    /// How Settings and the help sheets name it.
    pub name: &'static str,
    pub ctx: &'static [Ctx],
    pub status: Status,
    pub chords: &'static [&'static str],
    /// macOS default chords when they differ from `chords` (e.g. `Cmd+Shift+]` / `[` tab cycling).
    pub macos_chords: Option<&'static [&'static str]>,
    /// Two actions may share a chord in one context only when both have guards and the guards
    /// exclude each other. The conflict test reads it; the feature checks the condition.
    #[cfg_attr(not(test), allow(dead_code))]
    pub guard: Option<&'static str>,
}

impl Action {
    /// Default chords for the requested platform (`macos` vs Linux/Windows).
    pub const fn chords_for(&self, macos: bool) -> &'static [&'static str] {
        if macos {
            match self.macos_chords {
                Some(c) => c,
                None => self.chords,
            }
        } else {
            self.chords
        }
    }

    /// Default chords for the current target platform.
    pub const fn default_chords(&self) -> &'static [&'static str] {
        self.chords_for(cfg!(target_os = "macos"))
    }
}

const fn a(item: u16, id: &'static str, name: &'static str, ctx: &'static [Ctx], status: Status, chords: &'static [&'static str]) -> Action {
    Action { item, id, name, ctx, status, chords, macos_chords: None, guard: None }
}

use Ctx::*;
use Status::*;

const W: &[Ctx] = &[Writer, Sheet];
const WM: &[Ctx] = &[Writer, Sheet, MapEdit];
const M: &[Ctx] = &[Map];
const ME: &[Ctx] = &[MapEdit];
const B: &[Ctx] = &[Board];

pub const TABLE: &[Action] = &[
    // Global.
    a(8, "app.command-palette", "Command palette", &[Global], Adapted, &["Ctrl+K"]),
    a(9, "app.quick-switcher", "Quick switcher", &[Global], Adapted, &["Ctrl+Shift+O"]),
    a(10, "app.search-notes", "Search all notes", &[Global], Adapted, &["Ctrl+Shift+F"]),
    a(11, "app.toggle-sidebar", "Toggle sidebar", &[Global], Adapted, &["Ctrl+Shift+B"]),
    a(12, "app.toggle-outline", "Toggle outline", &[Global], Adapted, &["Ctrl+O"]),
    a(13, "app.mode-source", "Source mode", &[Global], Adapted, &["Ctrl+E"]),
    a(261, "app.mode-edit", "Edit mode", &[Global], Tarn, &["Ctrl+Shift+E"]),
    a(160, "app.mode-preview", "Preview mode", &[Global], Adapted, &["Ctrl+P"]),
    a(102, "app.mode-map", "Map mode", &[Global], Adapted, &["Ctrl+M"]),
    a(195, "app.mode-board", "Board mode", &[Global], Dropped, &[]),
    a(14, "app.settings", "Settings", &[Global], Tarn, &["Ctrl+,"]),
    a(15, "app.focus-mode", "Zen mode", &[Global], Tarn, &["Ctrl+."]),
    a(16, "app.new-note", "New note", &[Global], Tarn, &["Ctrl+N"]),
    a(17, "app.quit", "Quit", &[Global], Tarn, &["Ctrl+Q"]),
    a(18, "app.insert-image", "Insert an image", &[Global], Tarn, &["Ctrl+Shift+I"]),
    a(19, "app.save", "Save now", &[Global], In, &["Ctrl+S"]),
    a(20, "app.close-tab", "Close tab", &[Global], In, &["Ctrl+W"]),
    a(161, "app.reopen-tab", "Reopen closed tab", &[Global], Tarn, &["Ctrl+Shift+T"]),
    a(39, "app.read-from-disk", "Read from disk", &[Global], Adapted, &["Ctrl+R"]),
    a(21, "app.zoom-in", "Zoom in", &[Global], Adapted, &["Ctrl+=", "Ctrl++"]),
    a(22, "app.zoom-out", "Zoom out", &[Global], Adapted, &["Ctrl+-"]),
    a(40, "app.zoom-reset", "Reset zoom", &[Global], Adapted, &["Ctrl+0"]),
    a(66, "app.help", "Keyboard help", &[Global], Adapted, &["Ctrl+/", "Ctrl+?", "F1"]),
    a(23, "app.escape", "Close or leave", &[Global], Tarn, &["Esc"]),
    a(94, "app.undo-delete", "Undo the delete", &[Global], Tarn, &["Ctrl+Shift+R"]),
    a(96, "app.next-pane", "Next pane", &[Global], Tarn, &["F6"]),
    a(97, "app.previous-pane", "Previous pane", &[Global], Tarn, &["Shift+F6"]),
    a(99, "app.tab-1", "Tab 1", &[Global], Tarn, &["Ctrl+1"]),
    a(99, "app.tab-2", "Tab 2", &[Global], Tarn, &["Ctrl+2"]),
    a(99, "app.tab-3", "Tab 3", &[Global], Tarn, &["Ctrl+3"]),
    a(99, "app.tab-4", "Tab 4", &[Global], Tarn, &["Ctrl+4"]),
    a(99, "app.tab-5", "Tab 5", &[Global], Tarn, &["Ctrl+5"]),
    a(99, "app.tab-6", "Tab 6", &[Global], Tarn, &["Ctrl+6"]),
    a(99, "app.tab-7", "Tab 7", &[Global], Tarn, &["Ctrl+7"]),
    a(99, "app.tab-8", "Tab 8", &[Global], Tarn, &["Ctrl+8"]),
    a(99, "app.tab-9", "Tab 9", &[Global], Tarn, &["Ctrl+9"]),
    Action {
        macos_chords: Some(&["Ctrl+Tab", "Ctrl+PageDown", "Ctrl+Shift+]"]),
        ..a(100, "app.next-tab", "Next tab", &[Global], Tarn, &["Ctrl+Tab", "Ctrl+PageDown"])
    },
    Action {
        macos_chords: Some(&["Ctrl+Shift+Tab", "Ctrl+PageUp", "Ctrl+Shift+["]),
        ..a(101, "app.previous-tab", "Previous tab", &[Global], Tarn, &["Ctrl+Shift+Tab", "Ctrl+PageUp"])
    },
    a(186, "app.nav-back", "Go back", &[Reader, Writer], Tarn, &["Alt+Left"]),
    a(187, "app.nav-forward", "Go forward", &[Reader, Writer], Tarn, &["Alt+Right"]),
    a(188, "note.lock", "Lock or lock now", &[Global], Tarn, &["Ctrl+Alt+L"]),
    a(189, "note.lock-all", "Lock all notes", &[Global], Tarn, &["Ctrl+Alt+Shift+L"]),
    // Reader.
    a(24, "reader.scroll-down", "Scroll down", &[Reader], In, &["Down"]),
    a(25, "reader.scroll-up", "Scroll up", &[Reader], In, &["Up"]),
    a(26, "reader.page-down", "Page down", &[Reader], In, &["Space", "PageDown"]),
    a(27, "reader.page-up", "Page up", &[Reader], In, &["Shift+Space", "PageUp"]),
    a(28, "reader.top", "Top of the note", &[Reader], In, &["g g", "Home"]),
    a(29, "reader.bottom", "End of the note", &[Reader], In, &["G", "End"]),
    a(162, "reader.toggle-sidebar", "Toggle sidebar", &[Reader], Adapted, &["b", "B", "Ctrl+B"]),
    a(30, "reader.toggle-outline", "Toggle outline", &[Reader], In, &["o", "O"]),
    a(31, "reader.toggle-wide", "Readable or full width", &[Reader], In, &["w", "W"]),
    a(163, "reader.mode-preview", "Preview mode", &[Reader], Adapted, &["p"]),
    a(164, "reader.mode-map", "Map mode", &[Reader], Adapted, &["m"]),
    a(243, "reader.mode-board", "Board mode", &[Reader], Adapted, &["k"]),
    a(165, "reader.read-from-disk", "Read from disk", &[Reader], Adapted, &["r"]),
    a(166, "reader.focus-mode", "Zen mode", &[Reader], Adapted, &["z", "."]),
    a(167, "reader.settings", "Settings", &[Reader], Adapted, &[","]),
    a(168, "reader.save", "Save now", &[Reader], Adapted, &["s"]),
    a(169, "reader.insert-image", "Insert an image", &[Reader], Adapted, &["i"]),
    a(32, "reader.find", "Find", &[Reader], In, &["Ctrl+F", "/"]),
    Action { guard: Some("a find query exists"), ..a(33, "reader.find-next", "Next match", &[Reader], Adapted, &["n", "F3", "Ctrl+G"]) },
    a(34, "reader.find-previous", "Previous match", &[Reader], Adapted, &["N", "Shift+F3", "Ctrl+Shift+G"]),
    a(35, "reader.copy-selection", "Copy the selection", &[Reader], In, &["Ctrl+C"]),
    a(36, "reader.copy-block-under-pointer", "Copy the block's Markdown", &[Reader], In, &["Ctrl+Shift+C"]),
    a(257, "reader.select-all", "Select all", &[Reader], Tarn, &["Ctrl+A"]),
    a(37, "reader.copy-all", "Copy the whole note", &[Reader], In, &["Ctrl+Shift+A"]),
    a(38, "reader.block-menu", "Copy or edit a block", &[Reader], Adapted, &["Right-click", "Shift+F10"]),
    a(41, "reader.edit-block", "Edit this block", &[Reader], In, &["e"]),
    a(42, "reader.edit-section", "Edit this section", &[Reader], In, &["E"]),
    a(184, "reader.undo", "Undo", &[Reader], Tarn, &["Ctrl+Z"]),
    a(185, "reader.redo", "Redo", &[Reader], Tarn, &["Ctrl+Shift+Z", "Ctrl+Y"]),
    Action {
        macos_chords: Some(&["Ctrl+Alt+["]),
        ..a(194, "reader.toggle-fold", "Fold or unfold section", &[Reader], Tarn, &["Ctrl+Shift+["])
    },
    a(43, "reader.help", "Keyboard help", &[Reader], Adapted, &["?"]),
    a(263, "reader.layout", "Preview layout", &[Reader], Tarn, &["L"]),
    a(44, "reader.close-tab", "Close tab", &[Reader], Dropped, &[]),
    a(45, "reader.escape", "Close find or clear the selection", &[Reader], Adapted, &["Esc"]),
    a(46, "reader.versions", "Versions", &[Reader], Deferred, &["v", "V"]),
    a(47, "reader.fold", "Fold unchanged text", &[Reader], Deferred, &["f", "F"]),
    Action { guard: Some("changes mode with no find query"), ..a(48, "reader.next-change", "Next change", &[Reader], Deferred, &["n"]) },
    a(49, "reader.previous-change", "Previous change", &[Reader], Deferred, &["P"]),
    // Writer, and the sheet, whose editor is the writer's.
    a(50, "writer.bold", "Bold", WM, In, &["Ctrl+B"]),
    a(51, "writer.italic", "Italic", WM, In, &["Ctrl+I"]),
    a(52, "writer.inline-code", "Inline code", WM, Adapted, &["Ctrl+Shift+C"]),
    a(53, "writer.strikethrough", "Strikethrough", WM, In, &["Ctrl+Shift+X"]),
    a(54, "writer.link", "Link", WM, Adapted, &["Ctrl+L"]),
    a(170, "writer.wiki-link", "Note link", WM, Tarn, &["Ctrl+Shift+L"]),
    a(171, "writer.blockquote", "Blockquote", W, Tarn, &["Ctrl+Shift+Q"]),
    a(172, "writer.toggle-checkbox", "Toggle task", W, Tarn, &["Ctrl+Shift+Enter"]),
    a(173, "writer.move-up", "Move line up", W, Tarn, &["Alt+Up"]),
    a(174, "writer.move-down", "Move line down", W, Tarn, &["Alt+Down"]),
    a(55, "writer.heading-1", "Heading 1", W, Adapted, &["Ctrl+Alt+1"]),
    a(55, "writer.heading-2", "Heading 2", W, Adapted, &["Ctrl+Alt+2"]),
    a(55, "writer.heading-3", "Heading 3", W, Adapted, &["Ctrl+Alt+3"]),
    a(55, "writer.heading-4", "Heading 4", W, Adapted, &["Ctrl+Alt+4"]),
    a(55, "writer.heading-5", "Heading 5", W, Adapted, &["Ctrl+Alt+5"]),
    a(55, "writer.heading-6", "Heading 6", W, Adapted, &["Ctrl+Alt+6"]),
    a(56, "writer.plain-paragraph", "Plain paragraph", W, Adapted, &["Ctrl+Alt+0"]),
    a(152, "writer.numbered-list", "Numbered list", W, Tarn, &["Ctrl+Shift+7"]),
    a(153, "writer.bulleted-list", "Bulleted list", W, Tarn, &["Ctrl+Shift+8"]),
    a(154, "writer.task-list", "Task list", W, Tarn, &["Ctrl+Shift+9"]),
    a(57, "writer.indent", "Indent", W, In, &["Tab"]),
    a(58, "writer.outdent", "Outdent", W, Adapted, &["Shift+Tab"]),
    a(59, "writer.continue-block", "Continue a list or quote", W, In, &["Enter"]),
    a(60, "writer.follow-link", "Follow the link at the caret", &[Writer], Tarn, &["Ctrl+Enter"]),
    a(61, "writer.follow-link-click", "Follow a link", &[Writer], Tarn, &["Ctrl+click"]),
    a(62, "writer.find", "Find", &[Writer], In, &["Ctrl+F"]),
    a(183, "writer.replace", "Find and replace", &[Writer], Tarn, &["Ctrl+H"]),
    a(63, "writer.find-next", "Next match", &[Writer], In, &["Ctrl+G", "F3"]),
    a(64, "writer.find-previous", "Previous match", &[Writer], Adapted, &["Ctrl+Shift+G", "Shift+F3"]),
    a(65, "writer.recent-notes", "Recent notes", &[Writer], Dropped, &[]),
    a(67, "writer.paragraph-focus", "Paragraph focus", &[Writer], Adapted, &["Ctrl+Shift+D"]),
    a(68, "writer.typewriter", "Typewriter scrolling", &[Writer], Adapted, &["F9"]),
    a(69, "writer.next-font", "Next font", &[Writer], In, &["Ctrl+Shift+M"]),
    a(70, "writer.escape", "Close a menu, help or find, else show the preview", &[Writer], In, &["Esc"]),
    a(71, "writer.spelling", "Spell checking", &[Writer], Deferred, &["F7"]),
    a(72, "writer.rewrite", "Rewrite", W, Deferred, &["Ctrl+J"]),
    a(73, "writer.rewrite-section", "Rewrite the section", W, Deferred, &["Ctrl+Shift+J"]),
    a(74, "writer.save-as", "Save as", &[Writer], Dropped, &[]),
    // Sheet.
    a(75, "sheet.save", "Save the sheet", &[Sheet], In, &["Ctrl+Enter", "Ctrl+S"]),
    a(76, "sheet.cancel", "Close the sheet", &[Sheet], In, &["Esc"]),
    // Find.
    a(77, "find.next", "Next match", &[Find], In, &["Enter"]),
    a(78, "find.previous", "Previous match", &[Find], In, &["Shift+Enter"]),
    a(79, "find.close", "Close find", &[Find], In, &["Esc"]),
    a(80, "find.select-all", "Select the query", &[Find], In, &["Ctrl+F"]),
    // Palette.
    a(81, "palette.next", "Next row", &[Palette], Tarn, &["Down"]),
    a(82, "palette.previous", "Previous row", &[Palette], Tarn, &["Up"]),
    a(83, "palette.run", "Open or run", &[Palette], Tarn, &["Enter"]),
    a(84, "palette.back-to-notes", "Back to notes", &[Palette], Dropped, &[]),
    a(85, "palette.close", "Close the palette", &[Palette], Tarn, &["Esc"]),
    // Field.
    a(86, "field.submit", "Submit", &[Field], Tarn, &["Enter"]),
    a(87, "field.cancel", "Cancel", &[Field], Tarn, &["Esc"]),
    a(258, "field.submit-open", "Submit and open", &[Field], Tarn, &["Shift+Enter"]),
    // Help.
    a(88, "help.close", "Close help", &[Help], Adapted, &["Esc", "?", "F1", "Ctrl+/", "Ctrl+?"]),
    // Rewrite.
    a(89, "rewrite.send", "Send", &[Rewrite], Deferred, &["Enter"]),
    a(90, "rewrite.close", "Close", &[Rewrite], Deferred, &["Esc"]),
    a(91, "rewrite.earlier", "Earlier rewrite", &[Rewrite], Deferred, &["Alt+Up"]),
    a(92, "rewrite.later", "Later rewrite", &[Rewrite], Deferred, &["Alt+Down"]),
    a(93, "rewrite.recall", "Earlier instructions", &[Rewrite], Deferred, &["Up", "Down"]),
    // Map, and its inline text input.
    a(103, "map.left", "Select left", M, Adapted, &["Left"]),
    a(104, "map.right", "Select right", M, Adapted, &["Right"]),
    a(105, "map.up", "Select up", M, Adapted, &["Up"]),
    a(106, "map.down", "Select down", M, Adapted, &["Down"]),
    a(252, "map.select-left", "Extend selection left", M, Adapted, &["Shift+Left"]),
    a(253, "map.select-right", "Extend selection right", M, Adapted, &["Shift+Right"]),
    a(254, "map.select-up", "Extend selection up", M, Adapted, &["Shift+Up"]),
    a(255, "map.select-down", "Extend selection down", M, Adapted, &["Shift+Down"]),
    a(256, "map.toggle-select", "Toggle node in selection", M, Adapted, &["Ctrl+Shift+Space"]),
    a(107, "map.root", "Root node", M, Adapted, &["Home", "g g"]),
    a(233, "map.page-down", "Page down", M, Adapted, &["PageDown"]),
    a(234, "map.page-up", "Page up", M, Adapted, &["PageUp"]),
    a(108, "map.edit", "Edit the node", M, Adapted, &["F2", "e"]),
    a(238, "map.preview", "Preview the node", M, Adapted, &["Space"]),
    a(109, "map.edit-subtree", "Edit the branch", M, Adapted, &["E"]),
    a(110, "map.add-child", "Add a child", M, Adapted, &["Tab"]),
    a(111, "map.add-sibling", "Add a sibling", M, Adapted, &["Enter"]),
    a(112, "map.add-sibling-before", "Add a sibling before", M, Adapted, &["Shift+Enter"]),
    a(113, "map.delete", "Delete the branch", M, Adapted, &["Delete", "Backspace"]),
    a(239, "map.fold", "Fold", M, Adapted, &["["]),
    a(240, "map.unfold", "Unfold", M, Adapted, &["]"]),
    a(114, "map.toggle-fold", "Fold or unfold", M, Adapted, &["f"]),
    a(115, "map.toggle-fold-recursive", "Fold or unfold sub-branches", M, Adapted, &["F"]),
    a(262, "map.branch-only", "Show branch only", M, Tarn, &["Ctrl+;"]),
    a(116, "map.toggle-task", "Tick the task", M, Adapted, &["x"]),
    a(117, "map.expand-all", "Unfold everything", M, Adapted, &["}"]),
    a(118, "map.collapse-to-level", "Fold to a level", M, Adapted, &["{"]),
    a(119, "map.fit", "Fit the map", M, Adapted, &["0", "1", "Shift+1"]),
    a(120, "map.zoom-reset", "Zoom 100%", M, Dropped, &[]),
    a(121, "map.center", "Centre the node", M, Adapted, &["c"]),
    a(122, "map.zoom-in", "Zoom in", M, Adapted, &["+", "="]),
    a(123, "map.zoom-out", "Zoom out", M, Adapted, &["-"]),
    a(124, "map.move-up", "Move up", M, Adapted, &["Alt+Up"]),
    a(125, "map.move-down", "Move down", M, Adapted, &["Alt+Down"]),
    a(126, "map.outdent", "Outdent", M, Adapted, &["Shift+Tab"]),
    a(127, "map.move-right", "Move right", M, Adapted, &["Alt+Right"]),
    a(237, "map.move-to-heading", "Move node to heading", M, Adapted, &["M"]),
    a(159, "map.layout", "Map layout", M, Tarn, &["L"]),
    a(158, "map.move-left", "Move left", M, Adapted, &["Alt+Left"]),
    a(128, "map.heading-1", "Heading 1", M, Adapted, &["Ctrl+Alt+1"]),
    a(128, "map.heading-2", "Heading 2", M, Adapted, &["Ctrl+Alt+2"]),
    a(128, "map.heading-3", "Heading 3", M, Adapted, &["Ctrl+Alt+3"]),
    a(128, "map.heading-4", "Heading 4", M, Adapted, &["Ctrl+Alt+4"]),
    a(128, "map.heading-5", "Heading 5", M, Adapted, &["Ctrl+Alt+5"]),
    a(128, "map.heading-6", "Heading 6", M, Adapted, &["Ctrl+Alt+6"]),
    a(190, "map.paragraph", "Convert to paragraph", M, Tarn, &["Ctrl+Alt+0"]),
    a(191, "map.task", "Convert to task", M, Tarn, &["Ctrl+Shift+7"]),
    a(192, "map.bulleted", "Convert to bulleted list", M, Tarn, &["Ctrl+Shift+8"]),
    a(193, "map.numbered", "Convert to numbered list", M, Tarn, &["Ctrl+Shift+9"]),
    a(129, "map.follow-link", "Follow the node's link", M, Adapted, &["Ctrl+Enter"]),
    a(130, "map.find", "Find", M, Adapted, &["Ctrl+F", "/"]),
    a(131, "map.find-next", "Next match", M, Adapted, &["n", "F3", "Ctrl+G"]),
    a(132, "map.find-previous", "Previous match", M, Adapted, &["N", "Shift+F3", "Ctrl+Shift+G"]),
    a(133, "map.undo", "Undo", M, Adapted, &["Ctrl+Z"]),
    a(134, "map.redo", "Redo", M, Adapted, &["Ctrl+Shift+Z", "Ctrl+Y"]),
    a(175, "map.cut", "Cut the branch", M, Tarn, &["Ctrl+X"]),
    a(135, "map.copy-node", "Copy the node's Markdown", M, Adapted, &["Ctrl+C"]),
    a(136, "map.copy-subtree", "Copy the branch's Markdown", M, Adapted, &["Ctrl+Shift+C"]),
    a(137, "map.copy-all", "Copy the whole note", M, Adapted, &["Ctrl+Shift+A"]),
    a(138, "map.paste", "Paste", M, Adapted, &["Ctrl+V"]),
    a(176, "map.toggle-sidebar", "Toggle sidebar", M, Adapted, &["b", "B", "Ctrl+B"]),
    a(140, "map.toggle-outline", "Toggle outline", M, Adapted, &["o", "O"]),
    a(177, "map.mode-preview", "Preview mode", M, Adapted, &["p"]),
    a(178, "map.mode-map", "Map mode", M, Adapted, &["m"]),
    a(244, "map.mode-board", "Board mode", M, Adapted, &["k"]),
    a(139, "map.read-from-disk", "Read from disk", M, Adapted, &["r"]),
    a(179, "map.focus-mode", "Zen mode", M, Adapted, &["z", "."]),
    a(180, "map.settings", "Settings", M, Adapted, &[","]),
    a(181, "map.save", "Save now", M, Adapted, &["s"]),
    a(182, "map.insert-image", "Insert an image", M, Adapted, &["i"]),
    a(141, "map.close-tab", "Close tab", M, Dropped, &[]),
    a(142, "map.help", "Keyboard help", M, Adapted, &["?"]),
    a(143, "map.escape", "Close find or cancel drag", M, Adapted, &["Esc"]),
    a(144, "map.node-menu", "Node menu", M, Adapted, &["Right-click"]),
    a(145, "mapedit.commit", "Commit the edit", ME, Adapted, &["Enter"]),
    a(146, "mapedit.newline", "New line", ME, Adapted, &["Shift+Enter"]),
    a(147, "mapedit.cancel", "Cancel the edit", ME, Adapted, &["Esc"]),
    a(148, "mapedit.commit-add-child", "Commit and add a child", ME, Adapted, &["Tab"]),
    a(149, "mapedit.commit-outdent", "Commit and outdent", ME, Adapted, &["Shift+Tab"]),
    a(150, "mapedit.paragraph", "New node as a paragraph", ME, Adapted, &["Ctrl+Alt+0"]),
    a(151, "mapedit.heading-1", "New node as heading 1", ME, Adapted, &["Ctrl+Alt+1"]),
    a(151, "mapedit.heading-2", "New node as heading 2", ME, Adapted, &["Ctrl+Alt+2"]),
    a(151, "mapedit.heading-3", "New node as heading 3", ME, Adapted, &["Ctrl+Alt+3"]),
    a(151, "mapedit.heading-4", "New node as heading 4", ME, Adapted, &["Ctrl+Alt+4"]),
    a(151, "mapedit.heading-5", "New node as heading 5", ME, Adapted, &["Ctrl+Alt+5"]),
    a(151, "mapedit.heading-6", "New node as heading 6", ME, Adapted, &["Ctrl+Alt+6"]),
    a(155, "mapedit.numbered", "New node as a numbered item", ME, Tarn, &["Ctrl+Shift+7"]),
    a(156, "mapedit.bulleted", "New node as a bulleted item", ME, Tarn, &["Ctrl+Shift+8"]),
    a(157, "mapedit.task", "New node as a task", ME, Tarn, &["Ctrl+Shift+9"]),
    // Board.
    a(196, "board.left", "Select left", B, Adapted, &["Left"]),
    a(197, "board.right", "Select right", B, Adapted, &["Right"]),
    a(198, "board.up", "Select up", B, Adapted, &["Up"]),
    a(199, "board.down", "Select down", B, Adapted, &["Down"]),
    a(247, "board.select-left", "Extend selection left", B, Adapted, &["Shift+Left"]),
    a(248, "board.select-right", "Extend selection right", B, Adapted, &["Shift+Right"]),
    a(249, "board.select-up", "Extend selection up", B, Adapted, &["Shift+Up"]),
    a(250, "board.select-down", "Extend selection down", B, Adapted, &["Shift+Down"]),
    a(251, "board.toggle-select", "Toggle item in selection", B, Adapted, &["Ctrl+Shift+Space"]),
    a(260, "board.select-column-down", "Select down to column end", B, Tarn, &["Ctrl+A"]),
    a(200, "board.home", "First column", B, Adapted, &["Home"]),
    a(230, "board.end", "Last column", B, Adapted, &["End"]),
    a(231, "board.page-down", "Page down", B, Adapted, &["PageDown"]),
    a(232, "board.page-up", "Page up", B, Adapted, &["PageUp"]),
    a(201, "board.move-up", "Move card up", B, Adapted, &["Alt+Up"]),
    a(202, "board.move-down", "Move card down", B, Adapted, &["Alt+Down"]),
    a(203, "board.move-left", "Move left", B, Adapted, &["Alt+Left"]),
    a(204, "board.move-right", "Move right", B, Adapted, &["Alt+Right"]),
    a(205, "board.toggle-task", "Tick the task", B, Adapted, &["x"]),
    a(206, "board.edit", "Edit card or column", B, Adapted, &["Enter", "e", "F2"]),
    a(218, "board.open", "Preview card or column", B, Adapted, &["Space"]),
    a(235, "board.new-task", "New task", B, Adapted, &["c"]),
    a(236, "board.move-to-column", "Move card to column", B, Adapted, &["M"]),
    a(259, "board.layout", "Board layout", B, Tarn, &["L"]),
    a(246, "board.tags", "Edit card tags", B, Adapted, &["t"]),
    a(241, "board.fold", "Fold", B, Adapted, &["["]),
    a(242, "board.unfold", "Unfold", B, Adapted, &["]"]),
    a(219, "board.toggle-fold", "Fold or unfold", B, Adapted, &["f"]),
    a(207, "board.delete", "Delete the card", B, Adapted, &["Delete", "Backspace"]),
    a(208, "board.copy", "Copy Markdown", B, Adapted, &["Ctrl+C"]),
    a(209, "board.undo", "Undo", B, Adapted, &["Ctrl+Z"]),
    a(210, "board.redo", "Redo", B, Adapted, &["Ctrl+Shift+Z", "Ctrl+Y"]),
    a(211, "board.follow-link", "Follow the card's link", B, Adapted, &["Ctrl+Enter"]),
    a(212, "board.card-menu", "Card menu", B, Adapted, &["Right-click"]),
    a(213, "board.find", "Find", B, Adapted, &["Ctrl+F", "/"]),
    a(214, "board.find-next", "Next match", B, Adapted, &["n", "F3", "Ctrl+G"]),
    a(215, "board.find-previous", "Previous match", B, Adapted, &["N", "Shift+F3", "Ctrl+Shift+G"]),
    a(216, "board.help", "Keyboard help", B, Adapted, &["?"]),
    a(217, "board.escape", "Close find or cancel drag", B, Adapted, &["Esc"]),
    a(220, "board.toggle-sidebar", "Toggle sidebar", B, Adapted, &["b", "B", "Ctrl+B"]),
    a(221, "board.toggle-outline", "Toggle outline", B, Adapted, &["o", "O"]),
    a(222, "board.mode-preview", "Preview mode", B, Adapted, &["p"]),
    a(223, "board.mode-map", "Map mode", B, Adapted, &["m"]),
    a(245, "board.mode-board", "Board mode", B, Adapted, &["k"]),
    a(224, "board.read-from-disk", "Read from disk", B, Adapted, &["r"]),
    a(225, "board.focus-mode", "Zen mode", B, Adapted, &["z", "."]),
    a(226, "board.settings", "Settings", B, Adapted, &[","]),
    a(227, "board.save", "Save now", B, Adapted, &["s"]),
    a(228, "board.insert-image", "Insert an image", B, Adapted, &["i"]),
    a(229, "board.copy-all", "Copy the whole note", B, Adapted, &["Ctrl+Shift+A"]),
];

pub fn action(id: &str) -> Option<&'static Action> {
    TABLE.iter().find(|a| a.id == id)
}

/// User keybinding overrides loaded from `~/.config/tarn/keybindings.json`.
/// Actions absent from `bindings` use their default chords in `TABLE`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overrides {
    pub bindings: BTreeMap<String, Vec<String>>,
    /// Monotonic revision bumped on every change, for cache keys.
    pub rev: u64,
}

impl Overrides {
    pub fn from_raw(raw: BTreeMap<String, Vec<String>>) -> Self {
        let mut bindings = BTreeMap::new();
        for (id, chords) in raw {
            let Some(act) = action(&id) else { continue };
            if matches!(act.status, Deferred | Dropped) {
                continue;
            }
            let valid: Vec<String> = chords.into_iter().filter(|s| parse(s).is_some()).collect();
            let def: Vec<String> = act.default_chords().iter().map(|s| (*s).to_string()).collect();
            if valid != def {
                bindings.insert(id, valid);
            }
        }
        Overrides { bindings, rev: 0 }
    }

    pub fn load() -> Self {
        Self::from_raw(crate::store::load_keybindings())
    }

    pub fn save(&self) -> std::io::Result<()> {
        crate::store::save_keybindings(&self.bindings)
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    pub fn is_custom(&self, id: &str) -> bool {
        self.bindings.contains_key(id)
    }

    /// Effective chord specs for `a`: user override if set, else `a.default_chords()`.
    pub fn action_chords<'a>(&'a self, a: &'static Action) -> Vec<&'a str> {
        match self.bindings.get(a.id) {
            Some(v) => v.iter().map(String::as_str).collect(),
            None => a.default_chords().to_vec(),
        }
    }

    /// Effective chord specs for action `id`.
    pub fn chords<'a>(&'a self, id: &str) -> Vec<&'a str> {
        action(id).map_or_else(Vec::new, |a| self.action_chords(a))
    }

    pub fn set(&mut self, id: &str, chords: Vec<String>) {
        let Some(act) = action(id) else { return };
        let valid: Vec<String> = chords.into_iter().filter(|s| parse(s).is_some()).collect();
        let def: Vec<String> = act.default_chords().iter().map(|s| (*s).to_string()).collect();
        if valid == def {
            self.bindings.remove(id);
        } else {
            self.bindings.insert(id.to_string(), valid);
        }
        self.rev += 1;
    }

    pub fn reset(&mut self, id: &str) {
        if self.bindings.remove(id).is_some() {
            self.rev += 1;
        }
    }

    pub fn reset_all(&mut self) {
        if !self.bindings.is_empty() {
            self.bindings.clear();
            self.rev += 1;
        }
    }

    /// Returns a conflicting action if binding `id` to `spec` would collide in any context
    /// `id` belongs to or shadow/be shadowed by Global.
    pub fn conflict(&self, id: &str, spec: &str) -> Option<&'static Action> {
        let target = action(id)?;
        let seq = parse(spec)?;
        let is_esc = seq.len() == 1 && seq[0].key == K::Esc;
        for other in TABLE.iter().filter(|o| o.id != id && !matches!(o.status, Deferred | Dropped)) {
            let shares_ctx = target.ctx.iter().any(|c| other.ctx.contains(c));
            let shadows = !is_esc
                && ((target.ctx.contains(&Global) && other.ctx.iter().any(|c| falls_to_global(*c)))
                    || (other.ctx.contains(&Global) && target.ctx.iter().any(|c| falls_to_global(*c))));
            if !shares_ctx && !shadows {
                continue;
            }
            if shares_ctx && target.guard.is_some() && other.guard.is_some() && target.guard != other.guard {
                continue;
            }
            if self.action_chords(other).iter().filter_map(|s| parse(s)).any(|o_seq| o_seq == seq) {
                return Some(other);
            }
        }
        None
    }

    /// The action `ev` runs in `ctx`, for chords of a single step.
    pub fn lookup(&self, ctx: Ctx, ev: &KeyEvent) -> Vec<&'static Action> {
        TABLE
            .iter()
            .filter(|a| a.ctx.contains(&ctx) && !matches!(a.status, Deferred | Dropped))
            .filter(|a| self.action_chords(a).iter().filter_map(|s| parse(s)).any(|seq| seq.len() == 1 && matches(&seq[0], ev)))
            .collect()
    }

    /// The actions whose two-key chord is `first` then `ev` in `ctx` (`g g`, RD-23).
    pub fn lookup_seq(&self, ctx: Ctx, first: &KeyEvent, ev: &KeyEvent) -> Vec<&'static Action> {
        TABLE
            .iter()
            .filter(|a| a.ctx.contains(&ctx) && !matches!(a.status, Deferred | Dropped))
            .filter(|a| self.action_chords(a).iter().filter_map(|s| parse(s)).any(|seq| seq.len() == 2 && matches(&seq[0], first) && matches(&seq[1], ev)))
            .collect()
    }

    /// Whether `ev` starts a two-key chord in `ctx`.
    pub fn starts_seq(&self, ctx: Ctx, ev: &KeyEvent) -> bool {
        TABLE
            .iter()
            .filter(|a| a.ctx.contains(&ctx) && !matches!(a.status, Deferred | Dropped))
            .any(|a| self.action_chords(a).iter().filter_map(|s| parse(s)).any(|seq| seq.len() == 2 && matches(&seq[0], ev)))
    }

    /// The first user-facing chord of `id`, labelled, or "" when it has none.
    pub fn label(&self, id: &str) -> String {
        self.chords(id).into_iter().find(|s| !is_display_alias(s)).map(label_of).unwrap_or_default()
    }

    /// A control's tooltip: its plain action name with no keycaps (shortcuts live in menus,
    /// Keyboard Help, Settings → Shortcuts, and the Command Palette).
    pub fn tip(&self, name: &str, _id: &str) -> String {
        name.to_string()
    }

    /// Every user-facing chord of `id`, labelled individually (hiding internal shifted-key
    /// aliases like `Ctrl+?`).
    pub fn display_labels(&self, id: &str) -> Vec<String> {
        self.chords(id).into_iter().filter(|s| !is_display_alias(s)).map(label_of).collect()
    }
}

fn falls_to_global(ctx: Ctx) -> bool {
    matches!(ctx, Reader | Writer | Find | Palette | Field | Map | MapEdit | Board)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum K {
    /// A character, lowercase for letters.
    Char(char),
    Enter,
    Tab,
    Esc,
    Space,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}

/// One key with its modifiers. Ctrl is Cmd on macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: K,
}

/// A chord as the spec writes it, or None for a mouse gesture. "G" is Shift+g, and "Ctrl++"
/// ends in the "+" key. A sequence ("g g") gives one chord per step.
pub fn parse(spec: &str) -> Option<Vec<Chord>> {
    if spec.contains("click") {
        return None;
    }
    spec.split(' ').map(parse_one).collect()
}

fn parse_one(s: &str) -> Option<Chord> {
    let (mods, key) = match s.strip_suffix("++") {
        Some(m) => (m, "+"),
        None if s.len() > 1 && s.contains('+') => s.rsplit_once('+')?,
        None => ("", s),
    };
    let mut c = Chord { ctrl: false, shift: false, alt: false, key: K::Space };
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        match m {
            "Ctrl" => c.ctrl = true,
            "Shift" => c.shift = true,
            "Alt" => c.alt = true,
            _ => return None,
        }
    }
    c.key = match key {
        "Enter" => K::Enter,
        "Tab" => K::Tab,
        "Esc" => K::Esc,
        "Space" => K::Space,
        "Backspace" => K::Backspace,
        "Delete" => K::Delete,
        "Up" => K::Up,
        "Down" => K::Down,
        "Left" => K::Left,
        "Right" => K::Right,
        "Home" => K::Home,
        "End" => K::End,
        "PageUp" => K::PageUp,
        "PageDown" => K::PageDown,
        f if f.len() > 1 && f.starts_with('F') => K::F(f[1..].parse().ok()?),
        ch => {
            let mut it = ch.chars();
            let (ch, None) = (it.next()?, it.next()) else { return None };
            // A plain capital is the letter typed with Shift; with Ctrl the spec writes
            // letters as capitals and says Shift outright.
            if ch.is_ascii_uppercase() && !c.ctrl {
                c.shift = true;
            }
            K::Char(ch.to_ascii_lowercase())
        }
    };
    Some(c)
}

fn named(key: &Key) -> Option<K> {
    Some(match key {
        Key::Enter => K::Enter,
        Key::Tab => K::Tab,
        Key::Escape => K::Esc,
        Key::Backspace => K::Backspace,
        Key::Delete => K::Delete,
        Key::Up => K::Up,
        Key::Down => K::Down,
        Key::Left => K::Left,
        Key::Right => K::Right,
        Key::Home => K::Home,
        Key::End => K::End,
        Key::PageUp => K::PageUp,
        Key::PageDown => K::PageDown,
        Key::Function(n) => K::F(*n),
        Key::Text(t) if t == " " => K::Space,
        Key::Command(' ') => K::Space,
        _ => return None,
    })
}

/// US-layout shifted number-row symbol back to its digit, so `Ctrl+Shift+7` matches both
/// `Key::Command('7')` (scripts/some layouts) and `Key::Command('&')` (live US keyboard).
fn unshift_digit(ch: char) -> Option<char> {
    Some(match ch {
        ')' => '0',
        '!' => '1',
        '@' => '2',
        '#' => '3',
        '$' => '4',
        '%' => '5',
        '^' => '6',
        '&' => '7',
        '*' => '8',
        '(' => '9',
        _ => return None,
    })
}

/// US-layout shifted punctuation back to its base key, so `Ctrl+Shift+[` / `Ctrl+Shift+]`
/// match both `Key::Command('[')` / `Key::Command(']')` and live US `Key::Command('{')` /
/// `Key::Command('}')`.
fn unshift_symbol(ch: char) -> Option<char> {
    Some(match ch {
        '{' => '[',
        '}' => ']',
        '_' => '-',
        '+' => '=',
        '|' => '\\',
        ':' => ';',
        '"' => '\'',
        '<' => ',',
        '>' => '.',
        '?' => '/',
        '~' => '`',
        _ => return None,
    })
}

/// Whether `ev` is `c`, by KEY-03's rules.
pub fn matches(c: &Chord, ev: &KeyEvent) -> bool {
    matches_for(c, ev, cfg!(target_os = "macos"))
}

fn matches_for(c: &Chord, ev: &KeyEvent, macos: bool) -> bool {
    let m = ev.mods;
    // Alt never joins a chord that does not name it, so AltGr types text.
    if m.alt != c.alt || (m.logo && !macos) {
        return false;
    }
    let macos_phys_ctrl = macos && matches!(c.key, K::Tab | K::PageUp | K::PageDown);
    let ctrl_ok = if c.ctrl {
        m.cmd || (macos_phys_ctrl && m.ctrl && !m.cmd)
    } else {
        !m.cmd && !(macos && m.ctrl)
    };
    if !ctrl_ok {
        return false;
    }
    match c.key {
        K::Char(want) => {
            // Rune delivers AltGr-produced characters on Windows as `Key::Text` with `ctrl+alt`.
            // Never fire a `Ctrl+...` command on `Key::Text` so AltGr can type `# [ ] { } | ~ \`.
            let got = match &ev.key {
                Key::Command(ch) => *ch,
                Key::Text(t) if !c.ctrl && t.chars().count() == 1 => t.chars().next().unwrap_or(' '),
                _ => return false,
            };
            if want.is_ascii_alphanumeric() {
                if c.ctrl {
                    if m.shift != c.shift {
                        return false;
                    }
                    if want.is_ascii_digit() && c.shift {
                        got == want || unshift_digit(got) == Some(want)
                    } else {
                        got.to_ascii_lowercase() == want
                    }
                } else {
                    // The character typed: "G" is Shift+g; "Shift+1" matches '1' or '!'.
                    if want.is_ascii_digit() && c.shift {
                        m.shift && (got == want || unshift_digit(got) == Some(want))
                    } else {
                        got == if c.shift { want.to_ascii_uppercase() } else { want }
                    }
                }
            } else if c.ctrl && c.shift {
                m.shift && (got == want || unshift_symbol(got) == Some(want))
            } else {
                // A symbol is the character the key types, whatever Shift did to get it.
                got == want
            }
        }
        k => named(&ev.key) == Some(k) && m.shift == c.shift,
    }
}

/// Formats a live `KeyEvent` as a canonical keymap spec string for the Settings keybinding
/// recorder, or None for bare modifier presses or unsupported keys.
pub fn format_event(ev: &KeyEvent) -> Option<String> {
    let m = ev.mods;
    if m.logo && !cfg!(target_os = "macos") {
        return None;
    }
    let ctrl = m.cmd || (cfg!(target_os = "macos") && m.ctrl && matches!(ev.key, Key::Tab | Key::PageUp | Key::PageDown));
    let mut parts: Vec<String> = Vec::new();
    if ctrl {
        parts.push("Ctrl".into());
    }
    if m.alt {
        parts.push("Alt".into());
    }
    if let Some(k) = named(&ev.key) {
        if m.shift {
            parts.push("Shift".into());
        }
        let name = match k {
            K::Enter => "Enter".into(),
            K::Tab => "Tab".into(),
            K::Esc => "Esc".into(),
            K::Space => "Space".into(),
            K::Backspace => "Backspace".into(),
            K::Delete => "Delete".into(),
            K::Up => "Up".into(),
            K::Down => "Down".into(),
            K::Left => "Left".into(),
            K::Right => "Right".into(),
            K::Home => "Home".into(),
            K::End => "End".into(),
            K::PageUp => "PageUp".into(),
            K::PageDown => "PageDown".into(),
            K::F(n) => format!("F{n}"),
            K::Char(_) => return None,
        };
        parts.push(name);
        return Some(parts.join("+"));
    }
    let raw = match &ev.key {
        Key::Command(ch) => *ch,
        Key::Text(t) if t.chars().count() == 1 => t.chars().next()?,
        _ => return None,
    };
    if raw.is_control() {
        return None;
    }
    if ctrl {
        if m.shift {
            if let Some(d) = unshift_digit(raw) {
                parts.push("Shift".into());
                parts.push(d.to_string());
                return Some(parts.join("+"));
            }
            if raw.is_ascii_alphanumeric() {
                parts.push("Shift".into());
                parts.push(raw.to_ascii_uppercase().to_string());
                return Some(parts.join("+"));
            }
            if matches!(raw, '[' | ']' | '{' | '}') {
                let base = unshift_symbol(raw).unwrap_or(raw);
                parts.push("Shift".into());
                parts.push(base.to_string());
                return Some(parts.join("+"));
            }
        }
        let key_str = if raw.is_ascii_alphabetic() { raw.to_ascii_uppercase().to_string() } else { raw.to_string() };
        parts.push(key_str);
        return Some(parts.join("+"));
    }
    if m.alt {
        if m.shift {
            parts.push("Shift".into());
        }
        parts.push(raw.to_ascii_uppercase().to_string());
        return Some(parts.join("+"));
    }
    // Plain character: keep capitals ("G") and symbols ("?", "/"), and normalize Shift+digit ("Shift+1").
    if m.shift && let Some(d) = unshift_digit(raw) {
        return Some(format!("Shift+{d}"));
    }
    Some(raw.to_string())
}

/// Default-table label for places with no `App` (such as the sample vault note).
pub fn default_label(id: &str) -> String {
    action(id)
        .and_then(|a| a.default_chords().iter().find(|s| !is_display_alias(s)).copied())
        .map(label_of)
        .unwrap_or_default()
}

/// Formats a single chord token (modifier or special key) into its key-font symbol.
fn key_symbol(part: &str) -> &str {
    match part {
        "Ctrl" => if cfg!(target_os = "macos") { "\u{2318}" } else { "\u{2303}" },
        "Alt" => "\u{2325}",
        "Shift" => "\u{21E7}",
        "Enter" => "\u{23CE}",
        "Tab" => "\u{21E5}",
        "Esc" => "\u{238B}",
        "Space" => "\u{2423}",
        "Backspace" => "\u{232B}",
        "Delete" => "\u{2326}",
        "Up" => "\u{2191}",
        "Down" => "\u{2193}",
        "Left" => "\u{2190}",
        "Right" => "\u{2192}",
        "Home" => "\u{2196}",
        "End" => "\u{2198}",
        "PageUp" => "\u{21DE}",
        "PageDown" => "\u{21DF}",
        other => other,
    }
}

/// Formats one chord (`"Ctrl+Shift+K"`, `"Ctrl++"`, `"Alt+Up"`, `"Enter"`, `"Ctrl+click"`,
/// `"b"` -> `"B"`, `"B"` -> `"⇧ B"`, `"g"` -> `"G"`, `"G"` -> `"⇧ G"`) using key-font symbols
/// separated by spaces with no `+` joiner. All single-letter keycaps display as uppercase, and
/// any shifted letter displays the Shift symbol (`⇧`) explicitly.
fn label_one(step: &str) -> String {
    if step == "Right-click" {
        return step.to_string();
    }
    let (mods, key) = match step.strip_suffix("++") {
        Some(m) => (m, "+"),
        None if step.len() > 1 && step.contains('+') => step.rsplit_once('+').unwrap_or(("", step)),
        None => ("", step),
    };
    let mut parts: Vec<String> = mods
        .split('+')
        .filter(|m| !m.is_empty())
        .map(|m| key_symbol(m).to_string())
        .collect();
    if key.len() == 1 {
        let b = key.as_bytes()[0];
        if b.is_ascii_uppercase() && parts.is_empty() {
            parts.push(key_symbol("Shift").to_string());
            parts.push((b as char).to_string());
            return parts.join(" ");
        }
        if b.is_ascii_lowercase() {
            parts.push((b.to_ascii_uppercase() as char).to_string());
            return parts.join(" ");
        }
    }
    parts.push(key_symbol(key).to_string());
    parts.join(" ")
}

/// A chord's user-facing keycap label: replaces modifiers and special keys with their key-font
/// symbols and separates tokens with spaces instead of `+` (e.g. `"⌃ ⇧ K"`, `"⌥ ↑"`, `"⎋"`, `"⏎"`).
pub fn label_of(spec: &str) -> String {
    if spec.is_empty() {
        return String::new();
    }
    spec.split(' ').filter(|s| !s.is_empty()).map(label_one).collect::<Vec<_>>().join(" ")
}

/// A platform-formatted primary-modifier chord label for a built-in editing key (e.g. `'x'` ->
/// `"Ctrl+X"` on Linux/Windows, `"⌘X"` on macOS) (`TYPOPOLISH`).
pub fn cmd_label(ch: char) -> String {
    label_of(&format!("Ctrl+{}", ch.to_ascii_uppercase()))
}

/// Internal shifted-key aliases kept for key matching (`Ctrl+?` for `Ctrl+Shift+/`) that
/// should not clutter displayed shortcut lists.
pub fn is_display_alias(spec: &str) -> bool {
    spec == "Ctrl+?"
}

/// Reserved text-field keys that KEY-06 leaves to Rune in text-editing contexts.
pub fn is_reserved_field_key(ctx: Ctx, spec: &str) -> bool {
    if !matches!(ctx, Writer | Sheet | MapEdit | Find | Palette | Field) {
        return false;
    }
    let Some(seq) = parse(spec) else { return false };
    const FIELD_KEYS: &[&str] = &[
        "Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown",
        "Backspace", "Delete", "Ctrl+A", "Ctrl+C", "Ctrl+X", "Ctrl+V",
        "Ctrl+Z", "Ctrl+Shift+Z", "Ctrl+Y",
    ];
    FIELD_KEYS.iter().filter_map(|s| parse(s)).any(|f| f == seq)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;
    use std::collections::HashMap;

    fn ev(key: Key, ctrl: bool, shift: bool) -> KeyEvent {
        KeyEvent { key, mods: Mods { cmd: ctrl, ctrl: ctrl && !cfg!(target_os = "macos"), shift, ..Default::default() } }
    }

    fn ev_alt(key: Key, ctrl: bool, alt: bool, shift: bool) -> KeyEvent {
        KeyEvent { key, mods: Mods { cmd: ctrl, ctrl: ctrl && !cfg!(target_os = "macos"), alt, shift, ..Default::default() } }
    }

    fn ids(km: &Overrides, ctx: Ctx, e: &KeyEvent) -> Vec<&'static str> {
        km.lookup(ctx, e).iter().map(|a| a.id).collect()
    }

    fn live(a: &Action) -> bool {
        !matches!(a.status, Dropped)
    }

    fn by_chord(macos: bool) -> HashMap<(Ctx, Vec<Chord>), Vec<&'static Action>> {
        let mut m: HashMap<(Ctx, Vec<Chord>), Vec<&'static Action>> = HashMap::new();
        for a in TABLE.iter().filter(|a| live(a)) {
            for s in a.chords_for(macos) {
                let Some(seq) = parse(s) else { continue };
                for c in a.ctx {
                    m.entry((*c, seq.clone())).or_default().push(a);
                }
            }
        }
        m
    }

    #[test]
    fn every_chord_parses() {
        for macos in [false, true] {
            for a in TABLE {
                for s in a.chords_for(macos) {
                    assert!(parse(s).is_some() || s.contains("click"), "{} {s}", a.id);
                }
            }
        }
        assert_eq!(parse("G"), Some(vec![Chord { ctrl: false, shift: true, alt: false, key: K::Char('g') }]));
        assert_eq!(parse("Ctrl++").unwrap()[0].key, K::Char('+'));
        assert_eq!(parse("g g").unwrap().len(), 2);
        assert_eq!(parse("Shift+F3").unwrap()[0], Chord { ctrl: false, shift: true, alt: false, key: K::F(3) });
        assert_eq!(parse("Shift+1").unwrap()[0], Chord { ctrl: false, shift: true, alt: false, key: K::Char('1') });
    }

    /// Checks: no context binds one chord to two actions, unless both have guards that differ.
    #[test]
    fn no_chord_does_two_things() {
        for macos in [false, true] {
            for ((ctx, seq), acts) in by_chord(macos) {
                if acts.len() > 1 {
                    let guarded = acts.iter().all(|a| a.guard.is_some()) && acts[0].guard != acts[1].guard;
                    assert!(guarded && acts.len() == 2, "macos={macos} {ctx:?} {seq:?}: {:?}", acts.iter().map(|a| a.id).collect::<Vec<_>>());
                }
            }
        }
    }

    /// Checks: every live action has a chord, apart from mouse-only and dropped ones.
    #[test]
    fn every_action_has_a_chord() {
        for macos in [false, true] {
            for a in TABLE.iter().filter(|a| live(a)) {
                assert!(!a.chords_for(macos).is_empty(), "macos={macos} {} has no chord", a.id);
            }
        }
    }

    /// Checks: no chord in a context that falls through to global shadows a global chord.
    #[test]
    fn no_context_shadows_a_global_chord() {
        for macos in [false, true] {
            let m = by_chord(macos);
            for ((ctx, seq), acts) in &m {
                if !falls_to_global(*ctx) || seq[0].key == K::Esc {
                    continue;
                }
                assert!(!m.contains_key(&(Global, seq.clone())), "macos={macos} {ctx:?} {} shadows a global chord", acts[0].id);
            }
        }
    }

    /// Checks: the writer, sheet, map edit, find, palette and field contexts leave the text-field
    /// keys to Rune (KEY-06), apart from the palette's Up and Down.
    #[test]
    fn text_field_keys_stay_with_the_field() {
        for macos in [false, true] {
            for a in TABLE.iter().filter(|a| live(a)) {
                for &ctx in a.ctx {
                    for &s in a.chords_for(macos) {
                        if is_reserved_field_key(ctx, s) {
                            assert!(matches!(a.id, "palette.next" | "palette.previous"), "macos={macos} {} takes a field key {s}", a.id);
                        }
                    }
                }
            }
        }
    }

    /// Checks: the table agrees with `docs/reader-writer/behavior/keymap.md`.
    #[test]
    fn the_table_agrees_with_the_spec() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/reader-writer/behavior/keymap.md");
        let spec = std::fs::read_to_string(path).unwrap();
        let mut seen = 0;
        for line in spec.lines().filter(|l| l.starts_with("- **KEY-")) {
            let item: u16 = line.strip_prefix("- **KEY-").unwrap().split_once("**").unwrap().0.parse().unwrap();
            let Some((_, after_ctx)) = line.split_once("): ") else { continue };
            let Some(before_ctx) = line.split_once("): ").map(|x| x.0) else { continue };
            if !before_ctx.contains('(') {
                continue;
            }
            seen += 1;
            let chords_part = after_ctx.split_once(". ").map_or(after_ctx, |x| x.0);
            let ticks = |s: &str| -> Vec<String> { s.split('`').skip(1).step_by(2).map(String::from).collect() };
            let ctxs: Vec<&str> = before_ctx.rsplit_once('(').unwrap().1.split(", ").collect();
            let status = line.split_once("** [").unwrap().1.split(&[']', ':'][..]).next().unwrap();
            let acts: Vec<&Action> = TABLE.iter().filter(|a| a.item == item).collect();
            assert!(!acts.is_empty(), "KEY-{item} is not in the table");
            if item == 55 || item == 128 || item == 151 {
                assert_eq!(acts.len(), 6);
                for (i, a) in acts.iter().enumerate() {
                    assert_eq!(a.chords, &[format!("Ctrl+Alt+{}", i + 1).as_str()][..]);
                }
                continue;
            }
            if item == 99 {
                assert_eq!(acts.len(), 9);
                for (i, a) in acts.iter().enumerate() {
                    assert_eq!(a.chords, &[format!("Ctrl+{}", i + 1).as_str()][..]);
                }
                continue;
            }
            let a = acts[0];
            assert_eq!(ticks(chords_part), a.chords.to_vec(), "KEY-{item} chords");
            let names: Vec<String> = a.ctx.iter().map(|c| format!("{c:?}").to_lowercase()).collect();
            assert_eq!(ctxs, names, "KEY-{item} contexts");
            let want = match a.status {
                In => "in",
                Adapted => "adapted",
                Tarn => "tarn",
                Deferred => "deferred",
                Dropped => "dropped",
            };
            assert_eq!(status, want, "KEY-{item} status");
        }
        let items: std::collections::HashSet<u16> = TABLE.iter().map(|a| a.item).collect();
        assert_eq!(items.len(), seen, "the table has no item the spec lacks (table={} spec={seen})", items.len());
    }

    #[test]
    fn key_03_chords_and_input_fixes() {
        let km = Overrides::default();
        assert_eq!(ids(&km, Global, &ev(Key::Command('k'), true, false)), ["app.command-palette"]);
        assert_eq!(ids(&km, Writer, &ev(Key::Command('l'), true, false)), ["writer.link"]);
        assert_eq!(ids(&km, Writer, &ev(Key::Command('l'), true, true)), ["writer.wiki-link"]);
        assert_eq!(ids(&km, Global, &ev(Key::Command('+'), true, true)), ["app.zoom-in"]);
        assert_eq!(ids(&km, Global, &ev(Key::Command('='), true, false)), ["app.zoom-in"]);
        assert_eq!(ids(&km, Global, &ev(Key::Command('/'), true, false)), ["app.help"]);
        assert_eq!(ids(&km, Global, &ev(Key::Command('?'), true, true)), ["app.help"]);
        assert_eq!(ids(&km, Reader, &ev(Key::Text("G".into()), false, true)), ["reader.bottom"]);
        assert_eq!(ids(&km, Reader, &ev(Key::Text("?".into()), false, true)), ["reader.help"]);
        assert_eq!(ids(&km, Reader, &ev(Key::Text(" ".into()), false, true)), ["reader.page-up"]);
        assert_eq!(ids(&km, Reader, &ev(Key::Command('a'), true, false)), ["reader.select-all"]);
        assert_eq!(ids(&km, Reader, &ev(Key::Command('a'), true, true)), ["reader.copy-all"]);
        assert_eq!(ids(&km, Board, &ev(Key::Command('a'), true, false)), ["board.select-column-down"]);
        assert_eq!(ids(&km, Board, &ev(Key::Command('a'), true, true)), ["board.copy-all"]);
        assert_eq!(ids(&km, Reader, &ev(Key::Function(10), false, true)), ["reader.block-menu"]);
        // AltGr on Windows arrives as Key::Text with ctrl+alt: must never fire Ctrl+Alt+digit.
        assert!(ids(&km, Writer, &ev_alt(Key::Text("1".into()), true, true, false)).is_empty(), "AltGr text never fires Ctrl+Alt+1");
        assert_eq!(ids(&km, Writer, &ev_alt(Key::Command('1'), true, true, false)), ["writer.heading-1"]);
        // Shifted digits match both '7'/'8'/'9' and '&'/'*'/'('.
        assert_eq!(ids(&km, Writer, &ev(Key::Command('7'), true, true)), ["writer.numbered-list"]);
        assert_eq!(ids(&km, Writer, &ev(Key::Command('&'), true, true)), ["writer.numbered-list"]);
        assert_eq!(ids(&km, Writer, &ev(Key::Command('*'), true, true)), ["writer.bulleted-list"]);
        assert_eq!(ids(&km, Writer, &ev(Key::Command('('), true, true)), ["writer.task-list"]);
        // Map Shift+1 Fit matches both '1' and '!'.
        assert_eq!(ids(&km, Map, &ev(Key::Text("!".into()), false, true)), ["map.fit"]);
        assert_eq!(ids(&km, Map, &ev(Key::Text("1".into()), false, false)), ["map.fit"]);
        assert_eq!(ids(&km, Map, &ev(Key::Text("0".into()), false, false)), ["map.fit"]);
    }

    #[test]
    fn overrides_set_conflict_and_reset() {
        let mut km = Overrides::default();
        assert_eq!(km.conflict("app.command-palette", "Ctrl+B").map(|a| a.id), Some("reader.toggle-sidebar"));
        assert!(km.conflict("app.command-palette", "Ctrl+Shift+P").is_none());
        km.set("app.command-palette", vec!["Ctrl+Shift+P".into()]);
        assert!(km.is_custom("app.command-palette"));
        assert_eq!(ids(&km, Global, &ev(Key::Command('p'), true, true)), ["app.command-palette"]);
        assert!(ids(&km, Global, &ev(Key::Command('k'), true, false)).is_empty());
        km.reset("app.command-palette");
        assert!(!km.is_custom("app.command-palette"));
        assert_eq!(ids(&km, Global, &ev(Key::Command('k'), true, false)), ["app.command-palette"]);
    }

    #[test]
    fn tab_cycling_aliases_cross_platform_and_macos() {
        let lookup_for = |macos: bool, ctx: Ctx, e: &KeyEvent| -> Vec<&'static str> {
            TABLE
                .iter()
                .filter(|a| a.ctx.contains(&ctx) && !matches!(a.status, Deferred | Dropped))
                .filter(|a| a.chords_for(macos).iter().filter_map(|s| parse(s)).any(|seq| seq.len() == 1 && matches_for(&seq[0], e, macos)))
                .map(|a| a.id)
                .collect()
        };

        // Linux / Windows: Ctrl+PageDown / Ctrl+PageUp cycle tabs; Ctrl+Shift+[ folds in Reader.
        let lin_ctrl = Mods { cmd: true, ctrl: true, ..Default::default() };
        let lin_ctrl_shift = Mods { cmd: true, ctrl: true, shift: true, ..Default::default() };
        assert_eq!(lookup_for(false, Global, &KeyEvent { key: Key::PageDown, mods: lin_ctrl }), ["app.next-tab"]);
        assert_eq!(lookup_for(false, Global, &KeyEvent { key: Key::PageUp, mods: lin_ctrl }), ["app.previous-tab"]);
        assert!(lookup_for(false, Global, &KeyEvent { key: Key::PageDown, mods: lin_ctrl_shift }).is_empty());
        assert!(lookup_for(false, Reader, &KeyEvent { key: Key::PageDown, mods: lin_ctrl }).is_empty());
        assert!(lookup_for(false, Global, &KeyEvent { key: Key::Command(']'), mods: lin_ctrl_shift }).is_empty());
        assert!(lookup_for(false, Global, &KeyEvent { key: Key::Command('['), mods: lin_ctrl_shift }).is_empty());
        assert_eq!(lookup_for(false, Reader, &KeyEvent { key: Key::Command('['), mods: lin_ctrl_shift }), ["reader.toggle-fold"]);
        assert_eq!(lookup_for(false, Reader, &KeyEvent { key: Key::Command('{'), mods: lin_ctrl_shift }), ["reader.toggle-fold"]);
        assert!(lookup_for(false, Reader, &KeyEvent { key: Key::Command('['), mods: lin_ctrl }).is_empty());

        // macOS: physical Ctrl+PageDown/PageUp and Cmd+Shift+]/[ cycle tabs; Cmd+Alt+[ folds in Reader.
        let mac_phys_ctrl = Mods { ctrl: true, ..Default::default() };
        let mac_cmd = Mods { cmd: true, ..Default::default() };
        let mac_cmd_shift = Mods { cmd: true, shift: true, ..Default::default() };
        let mac_cmd_alt = Mods { cmd: true, alt: true, ..Default::default() };
        let mac_ctrl_shift = Mods { ctrl: true, shift: true, ..Default::default() };
        assert_eq!(lookup_for(true, Global, &KeyEvent { key: Key::PageDown, mods: mac_phys_ctrl }), ["app.next-tab"]);
        assert_eq!(lookup_for(true, Global, &KeyEvent { key: Key::PageUp, mods: mac_phys_ctrl }), ["app.previous-tab"]);
        assert!(lookup_for(true, Reader, &KeyEvent { key: Key::PageDown, mods: mac_phys_ctrl }).is_empty(), "physical Ctrl+PageDown never fires reader.page-down on macOS");
        assert!(lookup_for(true, Writer, &KeyEvent { key: Key::Tab, mods: mac_phys_ctrl }).is_empty(), "physical Ctrl+Tab never fires writer.indent on macOS");
        assert_eq!(lookup_for(true, Global, &KeyEvent { key: Key::Command(']'), mods: mac_cmd_shift }), ["app.next-tab"]);
        assert_eq!(lookup_for(true, Global, &KeyEvent { key: Key::Command('}'), mods: mac_cmd_shift }), ["app.next-tab"]);
        assert_eq!(lookup_for(true, Global, &KeyEvent { key: Key::Command('['), mods: mac_cmd_shift }), ["app.previous-tab"]);
        assert_eq!(lookup_for(true, Global, &KeyEvent { key: Key::Command('{'), mods: mac_cmd_shift }), ["app.previous-tab"]);
        assert!(lookup_for(true, Reader, &KeyEvent { key: Key::Command('['), mods: mac_cmd_shift }).is_empty(), "Cmd+Shift+[ does not shadow previous-tab in Reader on macOS");
        assert_eq!(lookup_for(true, Reader, &KeyEvent { key: Key::Command('['), mods: mac_cmd_alt }), ["reader.toggle-fold"]);
        assert!(lookup_for(true, Global, &KeyEvent { key: Key::Command(']'), mods: mac_cmd }).is_empty());
        assert!(lookup_for(true, Global, &KeyEvent { key: Key::Command(']'), mods: mac_ctrl_shift }).is_empty());
    }

    #[test]
    fn format_event_round_trips() {
        assert_eq!(format_event(&ev(Key::Command('k'), true, false)).as_deref(), Some("Ctrl+K"));
        assert_eq!(format_event(&ev(Key::Command('&'), true, true)).as_deref(), Some("Ctrl+Shift+7"));
        assert_eq!(format_event(&ev_alt(Key::Command('1'), true, true, false)).as_deref(), Some("Ctrl+Alt+1"));
        assert_eq!(format_event(&ev(Key::PageDown, true, false)).as_deref(), Some("Ctrl+PageDown"));
        assert_eq!(format_event(&ev(Key::PageUp, true, false)).as_deref(), Some("Ctrl+PageUp"));
        assert_eq!(format_event(&ev(Key::Command('['), true, true)).as_deref(), Some("Ctrl+Shift+["));
        assert_eq!(format_event(&ev(Key::Command('{'), true, true)).as_deref(), Some("Ctrl+Shift+["));
        assert_eq!(format_event(&ev(Key::Command(']'), true, true)).as_deref(), Some("Ctrl+Shift+]"));
        assert_eq!(format_event(&ev(Key::Command('}'), true, true)).as_deref(), Some("Ctrl+Shift+]"));
        assert_eq!(format_event(&ev(Key::Function(9), false, false)).as_deref(), Some("F9"));
        assert_eq!(format_event(&ev(Key::Text("b".into()), false, false)).as_deref(), Some("b"));
        assert_eq!(format_event(&ev(Key::Text("G".into()), false, true)).as_deref(), Some("G"));
        assert_eq!(format_event(&ev(Key::Text("!".into()), false, true)).as_deref(), Some("Shift+1"));
    }

    #[test]
    fn label_of_uses_key_symbols_and_spaces() {
        let primary = if cfg!(target_os = "macos") { "⌘" } else { "⌃" };
        assert_eq!(label_of("Ctrl+Shift+K"), format!("{primary} ⇧ K"));
        assert_eq!(label_of("Ctrl+Alt+Shift+L"), format!("{primary} ⌥ ⇧ L"));
        assert_eq!(label_of("Ctrl++"), format!("{primary} +"));
        assert_eq!(label_of("Ctrl+Enter"), format!("{primary} ⏎"));
        assert_eq!(label_of("Alt+Up"), "⌥ ↑");
        assert_eq!(label_of("Shift+Tab"), "⇧ ⇥");
        assert_eq!(label_of("Shift+Space"), "⇧ ␣");
        assert_eq!(label_of("Shift+F10"), "⇧ F10");
        assert_eq!(label_of("Esc"), "⎋");
        assert_eq!(label_of("Backspace"), "⌫");
        assert_eq!(label_of("Delete"), "⌦");
        assert_eq!(label_of("Home"), "↖");
        assert_eq!(label_of("End"), "↘");
        assert_eq!(label_of("PageUp"), "⇞");
        assert_eq!(label_of("PageDown"), "⇟");
        assert_eq!(label_of("g g"), "G G");
        assert_eq!(label_of("b"), "B");
        assert_eq!(label_of("B"), "⇧ B");
        assert_eq!(label_of("G"), "⇧ G");
        assert_eq!(label_of("M"), "⇧ M");
        assert_eq!(label_of("Ctrl+b"), format!("{primary} B"));
        assert_eq!(label_of("Ctrl+B"), format!("{primary} B"));
        assert_eq!(label_of("Shift+b"), "⇧ B");
        assert_eq!(label_of("Ctrl+click"), format!("{primary} click"));
        assert_eq!(label_of("Right-click"), "Right-click");
    }
}
