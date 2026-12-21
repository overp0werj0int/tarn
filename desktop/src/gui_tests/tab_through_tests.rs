//! Behavior tests for the composite Tab-through model, unified highlight handoff, and consistent
//! topbar/footer button geometry (`Things to fix`).

use rune::{Key, KeyEvent, Mods, Runtime};

use crate::app::{App, Mode};
use crate::bench::DT;
use crate::gui_tests::scroll_tests::{ENV, vault};

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..10 {
        rt.frame(DT);
    }
}

fn send_key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("element {key:?} not found"))
        .rect
}

/// Full Tab-through cycle in Preview mode with Outline open:
/// - Header is 1 Tab stop (Left/Right navigate `toggle-left`, `vault-switcher`, `new-note`).
/// - Open tabs is 1 Tab stop (Up/Down navigate tabs).
/// - Vault tree is 1 Tab stop (Up/Down navigate files/folders).
/// - Search is 1 Tab stop (Down/Up navigate results when searching).
/// - Sidebar footer is 1 Tab stop (Left/Right navigate tags, trash, settings).
/// - Top bar file path (`crumb`) is 1 Tab stop (Left/Right move between copy and rename).
/// - Top bar actions (`right-zone`) is 1 Tab stop (Left/Right move across toolbar buttons).
/// - Preview tabs between sections (`preview-sec:*`), and Up/Down arrows scroll the page.
/// - Outline tabs between sections (`Contents` `ol-*`, `Linked from` `bl-*`), arrows inside each.
/// - Cycles cleanly back to `toggle-left`.
#[test]
fn tab_through_preview_full_cycle_and_arrows() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-preview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let long_body = (0..35).map(|i| format!("Line {i} of prose to make the page comfortably scrollable.\n")).collect::<String>();
    let main_md = format!("# Intro\n\n{long_body}\n## Second Section\n\nMore prose here.\n\n## Third Section\n\nClosing notes.\n");
    let mut rt = vault(
        &dir,
        &[
            ("sub/main.md", main_md.as_str()),
            ("alpha.md", "# Alpha\n\nLinks back to [[main]].\n"),
            ("beta.md", "# Beta\n\nAlso links to [[main]].\n"),
        ],
        crate::watch::EVERY,
    );
    rt.update(|s, tx| {
        s.open_file("alpha.md", None, tx);
        s.open_file("sub/main.md", None, tx);
        crate::commands::show(Mode::Preview)(s, tx);
        s.persist.left_open = true;
        s.persist.right_open = true;
    });
    settle(&mut rt);

    // Start at the first header button (`toggle-left`) and walk the entire Tab cycle.
    rt.update(|_, tx| tx.focus("toggle-left", true));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("toggle-left"));

    // 1. Header: 1 Tab stop; Right/Left move across `toggle-left`, `vault-switcher`, `side-search-btn`, `new-note`
    // and wrap, and Shift+Tab from inside it leaves it.
    for expected in ["vault-switcher", "side-search-btn", "new-note", "toggle-left", "vault-switcher"] {
        send_key(&mut rt, Key::Right, Mods::default());
        assert_eq!(focused(&rt).as_deref(), Some(expected), "Right arrow in the header steps to {expected}");
    }
    send_key(&mut rt, Key::Left, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("toggle-left"), "Left arrow in the header steps back to the toggle");
    send_key(&mut rt, Key::Right, Mods::default());
    send_key(&mut rt, Key::Tab, Mods { shift: true, ..Mods::default() });
    assert!(
        !matches!(focused(&rt).as_deref(), Some("toggle-left" | "vault-switcher" | "side-search-btn" | "new-note")),
        "Shift+Tab leaves the header, got {:?}",
        focused(&rt)
    );
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("vault-switcher"), "Tab comes back to the header control the arrows left");
    send_key(&mut rt, Key::Left, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("toggle-left"));

    // 2. Vault tree (1 Tab stop; Up/Down navigate inside; Folder mode has no sidebar Open shelf).
    send_key(&mut rt, Key::Tab, Mods::default());
    let tree_first = focused(&rt).unwrap_or_default();
    assert!(
        tree_first.starts_with("file:") || tree_first.starts_with("dir:"),
        "Tab leaves the header directly for Vault tree, got {tree_first:?}"
    );
    send_key(&mut rt, Key::Down, Mods::default());
    let tree_moved = focused(&rt).unwrap_or_default();
    assert_ne!(tree_moved, tree_first, "Down arrow moves inside Vault tree group");

    // 3. Sidebar footer (search starts collapsed under side-search-btn; Right arrow moves across Tags -> Trash -> Settings).
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("foot-tags"), "Tab 3: sidebar footer");
    send_key(&mut rt, Key::Right, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("foot-trash"), "Right arrow in footer reaches trash");
    send_key(&mut rt, Key::Right, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("foot-settings"), "Right arrow in footer reaches settings");

    // 4. Top bar file path (`crumb` is 1 Tab stop; Right arrow moves between copy, folder, rename),
    // followed directly in Tab order by `tabs-menu-btn`.
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("copy-path"), "Tab 4: file path copy button");
    send_key(&mut rt, Key::Right, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("crumb-folder"), "Right arrow moves to crumb folder");
    send_key(&mut rt, Key::Right, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("crumb-file"), "Right arrow moves to crumb rename");

    // Opening inline rename on `crumb-file` and pressing Tab commits rename and moves to the
    // next Tab stop (`tabs-menu-btn`), never leaving rename open or skipping to Preview.
    send_key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("rename"), "Enter on crumb-file starts inline rename");
    send_key(&mut rt, Key::Tab, Mods::default());
    assert!(rt.state.renaming.is_none(), "Tab from rename closes rename cleanly");
    assert_eq!(focused(&rt).as_deref(), Some("tabs-menu-btn"), "Tab from rename lands on tabs-menu-btn in Tab order");

    // Shift+Tab back to crumb, Tab directly to tabs-menu-btn, then Tab to topbar right-zone.
    send_key(&mut rt, Key::Tab, Mods { shift: true, ..Mods::default() });
    assert_eq!(focused(&rt).as_deref(), Some("copy-path"));
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("tabs-menu-btn"), "Tab from crumb lands on tabs-menu-btn");

    // 7. Top bar right-zone (1 big composite Tab stop; Right/Left arrows move across ALL buttons
    // including mode switches without activating any mode — Enter is for activation).
    send_key(&mut rt, Key::Tab, Mods::default());
    let bar_first = focused(&rt).unwrap_or_default();
    assert_eq!(bar_first, "copy-all", "Tab 8: topbar actions starts at first visible button");
    for expected in ["preview-layout", "wide", "mode-source", "mode-edit", "mode-preview", "mode-map", "find", "help", "focus", "toggle-right"] {
        send_key(&mut rt, Key::Right, Mods::default());
        assert_eq!(focused(&rt).as_deref(), Some(expected), "Right arrow steps to {expected}");
        assert_eq!(rt.state.mode, Mode::Preview, "Arrow onto {expected} must never switch mode");
    }
    for expected in ["focus", "help", "find", "mode-map", "mode-preview", "mode-edit", "mode-source"] {
        send_key(&mut rt, Key::Left, Mods::default());
        assert_eq!(focused(&rt).as_deref(), Some(expected), "Left arrow steps back to {expected}");
        assert_eq!(rt.state.mode, Mode::Preview, "Left arrow onto {expected} must never switch mode");
    }

    // 8. Preview: Tab steps between heading sections, Down arrow scrolls the page.
    send_key(&mut rt, Key::Tab, Mods::default());
    let sec0 = focused(&rt).unwrap_or_default();
    assert!(sec0.starts_with("preview-sec:"), "Tab 9: enters Preview at first section, got {sec0:?}");
    let scroll_y = |rt: &mut Runtime<App>| {
        let mut y = 0.0f32;
        rt.update_if(|s, _| {
            y = s.reader.scroll.get()[0];
            false
        });
        y
    };
    let scroll_before = scroll_y(&mut rt);
    send_key(&mut rt, Key::Down, Mods::default());
    let scroll_after = scroll_y(&mut rt);
    assert!(scroll_after > scroll_before, "Down arrow on Preview section scrolls page ({scroll_before} -> {scroll_after})");
    send_key(&mut rt, Key::Tab, Mods::default());
    let sec1 = focused(&rt).unwrap_or_default();
    assert!(sec1.starts_with("preview-sec:") && sec1 != sec0, "Tab advances to second Preview section: {sec0} -> {sec1}");
    send_key(&mut rt, Key::Tab, Mods::default());
    let sec2 = focused(&rt).unwrap_or_default();
    assert!(sec2.starts_with("preview-sec:") && sec2 != sec1, "Tab advances to third Preview section: {sec1} -> {sec2}");

    // 9. Outline: Tab enters filter button -> Tab enters Contents (arrows inside) -> Tab enters Linked from (arrows inside).
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("outline-filter-btn"), "Tab past last Preview section enters Outline filter button");
    send_key(&mut rt, Key::Tab, Mods::default());
    let ol0 = focused(&rt).unwrap_or_default();
    assert!(ol0.starts_with("ol-"), "Tab past Outline filter enters Outline Contents, got {ol0:?}");
    send_key(&mut rt, Key::Down, Mods::default());
    let ol1 = focused(&rt).unwrap_or_default();
    assert!(ol1.starts_with("ol-") && ol1 != ol0, "Down arrow steps inside Outline Contents: {ol0} -> {ol1}");

    send_key(&mut rt, Key::Tab, Mods::default());
    let bl0 = focused(&rt).unwrap_or_default();
    assert!(bl0.starts_with("bl-"), "Tab moves to Outline Linked from section, got {bl0:?}");
    send_key(&mut rt, Key::Down, Mods::default());
    let bl1 = focused(&rt).unwrap_or_default();
    assert!(bl1.starts_with("bl-") && bl1 != bl0, "Down arrow steps inside Linked from: {bl0} -> {bl1}");

    // 10. Cycle wraps cleanly back to `toggle-left`.
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("toggle-left"), "Tab wraps cleanly back to sidebar toggle");

    // 11. Pressing Enter on `mode-source` in topbar DOES activate Source mode (whereas arrows did not).
    rt.update(|_, tx| tx.focus("mode-source", true));
    settle(&mut rt);
    send_key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.mode, Mode::Source, "Enter on mode-source switches to Source mode");

    let _ = std::fs::remove_dir_all(&dir);
}
/// Kanban composite Tab-through:
/// Top bar -> Kanban header (Right/Left unfold/fold preamble) -> Kanban columns (arrows walk
/// columns, cards and a folded column's rail in row order, `]` opens the rail) -> Outline ->
/// cycles back to `toggle-left`.
#[test]
fn tab_through_kanban_header_columns_folded_and_outline() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-kanban-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let board_md = "\
---
kanban-plugin: board
---

# Sprint Board

Sprint scope notes that fold and unfold.

## Todo

- [ ] First task
- [ ] Second task

## Doing

- [ ] Active task

## Done

- [x] Finished task
";
    let mut rt = vault(&dir, &[("board.md", board_md)], crate::watch::EVERY);
    let done_id = {
        let mut id = 0u64;
        rt.update_if(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            s.persist.left_open = true;
            s.persist.right_open = true;
            let (t, model) = s.board_model();
            id = model.columns[2].key_id(&t);
            true
        });
        settle(&mut rt);
        id
    };
    // Fold the third column ("Done") to its rail.
    rt.update(|s, tx| s.board_toggle_fold_column(done_id, tx));
    settle(&mut rt);

    // Focus the topbar actions group and Tab into Kanban.
    rt.update(|_, tx| tx.focus("toggle-right", true));
    settle(&mut rt);

    // 1. Kanban header stop (`board-title-fold`): Right unfolds, Left folds.
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("board-title-fold"), "Tab enters Kanban header");
    send_key(&mut rt, Key::Right, Mods::default());
    let mut expanded = false;
    rt.update_if(|s, _| {
        expanded = s.board_header_expanded();
        false
    });
    assert!(expanded, "Right arrow on Kanban header unfolds preamble");
    send_key(&mut rt, Key::Left, Mods::default());
    rt.update_if(|s, _| {
        expanded = s.board_header_expanded();
        false
    });
    assert!(!expanded, "Left arrow on Kanban header folds preamble");
    send_key(&mut rt, Key::Text("]".into()), Mods::default());
    rt.update_if(|s, _| {
        expanded = s.board_header_expanded();
        false
    });
    assert!(expanded, "`]` on Kanban header unfolds preamble");
    send_key(&mut rt, Key::Text("[".into()), Mods::default());
    rt.update_if(|s, _| {
        expanded = s.board_header_expanded();
        false
    });
    assert!(!expanded, "`[` on Kanban header folds preamble");

    // 2. Columns stop (`board-columns`): Down walks the open column; Right walks on to the
    // Done rail, where Down has nothing to walk and `]` opens the column.
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("board-columns"), "Tab enters Kanban columns");
    for _ in 0..5 {
        send_key(&mut rt, Key::Down, Mods::default());
    }
    let mut sel_is_folded = false;
    rt.update_if(|s, _| {
        sel_is_folded = s.board_selected().is_some_and(|id| s.board_is_col_folded(id));
        false
    });
    assert!(!sel_is_folded, "Down arrow walks the open column");
    send_key(&mut rt, Key::Right, Mods::default());
    send_key(&mut rt, Key::Right, Mods::default());
    send_key(&mut rt, Key::Down, Mods::default());
    let mut on_rail = false;
    rt.update_if(|s, _| {
        on_rail = s.board_selected() == Some(done_id) && s.board_is_col_folded(done_id);
        false
    });
    assert!(on_rail, "Right walks onto the Done rail in row order, and Down stays on it");
    send_key(&mut rt, Key::Text("]".into()), Mods::default());
    settle(&mut rt);
    let mut opened = false;
    rt.update_if(|s, _| {
        opened = !s.board_is_col_folded(done_id) && s.board_selected() == Some(done_id);
        false
    });
    assert!(opened, "`]` on the rail opens the column and keeps it selected");
    assert_eq!(focused(&rt).as_deref(), Some("board-columns"));

    // 4. Outline filter button -> Outline Columns stop, then wrap to `toggle-left`.
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("outline-filter-btn"), "Tab moves from the columns into Outline filter button");
    send_key(&mut rt, Key::Tab, Mods::default());
    assert!(focused(&rt).is_some_and(|k| k.starts_with("ol-")), "Tab moves from Outline filter into Outline Columns");
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("toggle-left"), "Tab wraps back to sidebar toggle");

    let _ = std::fs::remove_dir_all(&dir);
}
/// Map and Source modes keep their special Tab behavior untouched.
#[test]
fn tab_in_map_and_source_stays_special() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-special-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rt = vault(&dir, &[("source.md", "- item\n"), ("map.md", "# Root\n\n## Child\n")], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);

    // Source mode: Tab indents/inserts inside editor rather than jumping focus away.
    rt.update(|s, tx| {
        s.open_file("source.md", None, tx);
        crate::commands::show(Mode::Source)(s, tx);
        s.cur_edit().set_selection(0, 0);
        s.focus_editor(tx);
    });
    settle(&mut rt);
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("editor"), "Tab keeps focus in Source editor");

    // Map mode: Tab adds a child node and enters inline editing.
    rt.update(|s, tx| {
        s.open_file("map.md", None, tx);
        crate::commands::show(Mode::Map)(s, tx);
        s.keys_to_note(tx);
    });
    settle(&mut rt);
    let before_focus = focused(&rt);
    let (before_nodes, editable) = {
        let mut out = (0, false);
        rt.update_if(|s, _| {
            out = (s.map_tree().nodes.len(), s.map_editable());
            false
        });
        out
    };
    send_key(&mut rt, Key::Tab, Mods::default());
    let after_focus = focused(&rt);
    let editing = {
        let mut e = false;
        rt.update_if(|s, _| {
            e = s.map_editing().is_some();
            false
        });
        e
    };
    assert!(
        editing,
        "Tab in Map opens inline editor (before_focus={before_focus:?}, after_focus={after_focus:?}, editable={editable}, before_nodes={before_nodes})"
    );
    for ch in ["N", "e", "w"] {
        send_key(&mut rt, Key::Text(ch.into()), Mods::default());
    }
    send_key(&mut rt, Key::Enter, Mods::default());
    let after_nodes = {
        let mut n = 0;
        rt.update_if(|s, _| {
            n = s.map_tree().nodes.len();
            false
        });
        n
    };
    assert!(after_nodes > before_nodes, "Enter commits the new child node in Map ({before_nodes} -> {after_nodes})");

    let _ = std::fs::remove_dir_all(&dir);
}
/// Topbar `+`, sidebar toggle, and sidebar footer buttons share identical `IconButtonSize::Bar`
/// (`24 × 24`) geometry, and `foot-trash` omits any numeric count badge even when trash is non-empty.
#[test]
fn topbar_plus_and_footer_buttons_are_uniform_and_trash_has_no_count() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-uniform-btns-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rt = vault(&dir, &[("a.md", "# A\n"), ("b.md", "# B\n")], crate::watch::EVERY);
    // Delete a note so `.trash/` is non-empty.
    rt.update(|s, _| s.delete_path("b.md"));
    settle(&mut rt);

    let toggle = rect(&rt, "toggle-left");
    let plus = rect(&rt, "new-note");
    let tags = rect(&rt, "foot-tags");
    let trash = rect(&rt, "foot-trash");
    let settings = rect(&rt, "foot-settings");
    for (name, r) in [
        ("toggle-left", toggle),
        ("new-note", plus),
        ("foot-tags", tags),
        ("foot-trash", trash),
        ("foot-settings", settings),
    ] {
        assert_eq!((r[2], r[3]), (24.0, 24.0), "{name} should be 24×24 IconButtonSize::Bar, got {r:?}");
    }
    let trash_texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.contains("/foot-trash/") && !e.exiting)
        .filter_map(|e| e.text)
        .collect();
    assert!(trash_texts.is_empty(), "foot-trash must not render a count badge: {trash_texts:?}");

    let _ = std::fs::remove_dir_all(&dir);
}
/// Double-clicking an open Kanban column header opens the whole column's preview miniwindow
/// (`card-sheet-preview`, `is_col = true`, `!editing`, `pick.lines == col.span`), matching
/// double-clicking a folded column, in both normal and swimlane layouts.
#[test]
fn board_column_header_double_click_opens_whole_column_preview_miniwindow() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-col-dblclick-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let board_md = "\
---
kanban-plugin: board
---

# Sprint

## Todo

- [ ] First task #ui
- [ ] Second task #ux

## Done

- [x] Shipped #ui
";
    let mut rt = vault(&dir, &[("board.md", board_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    let (todo_id, todo_span) = {
        let mut out = (0u64, 0..0);
        rt.update_if(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            s.persist.left_open = false;
            s.persist.right_open = false;
            let (t, model) = s.board_model();
            let h = model.columns[0].heading;
            out = (t.nodes[h].id, t.nodes[h].span.clone());
            true
        });
        settle(&mut rt);
        out
    };

    for swimlanes in [false, true] {
        rt.update(|s, tx| {
            if s.board_swimlanes() != swimlanes {
                s.board_toggle_swimlanes(tx);
            }
        });
        settle(&mut rt);

        let head_key = format!("board-head:{todo_id}");
        let r = rect(&rt, &head_key);
        let (x, y) = (r[0] + r[2] * 0.3, r[1] + r[3] * 0.5);
        // Double-click the open column header.
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(DT);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);

        assert!(
            rt.state.layer_is(crate::layer::Kind::Sheet),
            "double-clicking open column header (swimlanes={swimlanes}) must open mini window"
        );
        let (editing, lines, orig) = {
            let mut info = (true, 0..0, String::new());
            rt.update_if(|s, _| {
                if let Some(sh) = s.sheet() {
                    info = (sh.card.map_or(true, |c| c.editing), sh.pick.lines.clone(), sh.orig.clone());
                }
                false
            });
            info
        };
        assert!(!editing, "column header double-click opens Preview mode, not Edit (swimlanes={swimlanes})");
        assert_eq!(lines, todo_span, "column preview covers the entire column span (swimlanes={swimlanes})");
        assert!(orig.contains("First task") && orig.contains("Second task"), "column preview includes all column cards: {orig:?}");
        assert!(
            rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-preview")),
            "card-sheet-preview is rendered (swimlanes={swimlanes})"
        );
        assert!(
            rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains("First task"))),
            "column preview renders card content (swimlanes={swimlanes})"
        );

        // Esc closes the preview cleanly.
        send_key(&mut rt, Key::Escape, Mods::default());
        assert!(!rt.state.layer_is(crate::layer::Kind::Sheet), "Esc closes column preview");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
/// Tabbable minibars (`sheet-actions`, `lightbox-actions`, `map-zoom-hud`, `zen-actions`) share
/// the big top bar's composite toolbar spec: one Tab stop for the bar, Left/Right arrows move
/// across buttons without activating them, and Enter activates the focused button.
#[test]
fn minibars_support_arrow_navigation_matching_topbar_when_tabbed_into() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-minibar-arrows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let board_md = "\
---
kanban-plugin: board
---

# Board

## Todo

- [ ] Card with details

  Notes inside card.
";
    let map_md = "# Map\n\n![one](attachments/a.png) ![two](attachments/b.png)\n";
    let mut rt = vault(&dir, &[("board.md", board_md), ("map.md", map_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);

    // 1. Kanban column/card Preview MiniCard (`sheet-actions`: card-sheet-edit <-> sheet-btn-cancel).
    let todo_id = {
        let mut id = 0u64;
        rt.update_if(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            let (t, model) = s.board_model();
            id = model.columns[0].key_id(&t);
            s.board_open_column(id, false, tx);
            true
        });
        settle(&mut rt);
        id
    };
    let _ = todo_id;
    // In column preview, Tab visits the task checkbox (`marker`) in the preview body, then enters `sheet-actions`.
    send_key(&mut rt, Key::Tab, Mods::default());
    if focused(&rt).as_deref() == Some("marker") {
        send_key(&mut rt, Key::Tab, Mods::default());
    }
    assert_eq!(focused(&rt).as_deref(), Some("card-sheet-edit"), "Tab in column preview enters sheet-actions minibar");
    let bar_op = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sheet-actions")).unwrap().opacity;
    assert!(bar_op > 0.99, "sheet-actions reveals when focused via Tab (opacity={bar_op})");
    send_key(&mut rt, Key::Right, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("sheet-btn-cancel"), "Right arrow moves inside sheet-actions");
    assert!(rt.state.layer_is(crate::layer::Kind::Sheet), "Right arrow onto Close must not close the mini window");
    send_key(&mut rt, Key::Left, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("card-sheet-edit"), "Left arrow moves back inside sheet-actions");
    // Enter on card-sheet-edit activates Edit mode.
    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-editor")),
        "Enter on focused card-sheet-edit enters Edit mode"
    );
    send_key(&mut rt, Key::Escape, Mods::default());
    send_key(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet));

    // 2. Keyboard Help MiniCard (`sheet-actions`: help-customize <-> help-close).
    rt.update(|s, tx| s.toggle_help(tx));
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("help-customize", true));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("help-customize"));
    send_key(&mut rt, Key::Right, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("help-close"), "Right arrow moves inside Help minibar");
    send_key(&mut rt, Key::Left, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("help-customize"), "Left arrow moves back inside Help minibar");
    send_key(&mut rt, Key::Right, Mods::default());
    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(!rt.state.layer_is(crate::layer::Kind::Help), "Enter on help-close closes Help");

    // 3. Map Lightbox MiniCard (`lightbox-actions`: prev -> next -> open -> edit -> close).
    rt.update(|s, tx| {
        s.open_file("map.md", None, tx);
        crate::commands::show(Mode::Map)(s, tx);
        let t = s.map_tree();
        let gallery = t.nodes.iter().position(|n| matches!(n.kind, crate::map::NodeKind::Block(_))).expect("gallery node");
        assert!(s.open_lightbox(gallery, 0, tx), "open lightbox on gallery node");
    });
    settle(&mut rt);
    // Focus lightbox-prev via Tab (first stop in lightbox).
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("lightbox-prev"), "Tab enters lightbox-actions minibar");
    for expected in ["lightbox-next", "lightbox-open", "lightbox-edit", "lightbox-close"] {
        send_key(&mut rt, Key::Right, Mods::default());
        assert_eq!(focused(&rt).as_deref(), Some(expected), "Right arrow moves to {expected} in lightbox-actions");
    }
    // Verify stepping arrows inside the minibar did NOT advance the image index.
    let lb_idx = {
        let mut idx = 99usize;
        rt.update_if(|s, _| {
            if let Some(crate::layer::Layer::Lightbox(lb)) = s.layer() {
                idx = lb.index;
            }
            false
        });
        idx
    };
    assert_eq!(lb_idx, 0, "arrow navigation inside lightbox-actions must not step images");
    send_key(&mut rt, Key::Left, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("lightbox-edit"), "Left arrow moves back in lightbox-actions");
    send_key(&mut rt, Key::Escape, Mods::default());

    // 4. Map Zoom HUD (`map-zoom-hud`: zoom-out -> zoom-pct -> zoom-in -> zoom-reset -> zoom-fit).
    rt.update(|_, tx| tx.focus("zoom-out", true));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("zoom-out"));
    let zoom_before = rt.state.map_target_zoom();
    for expected in ["zoom-pct", "zoom-in", "zoom-reset", "zoom-fit"] {
        send_key(&mut rt, Key::Right, Mods::default());
        assert_eq!(focused(&rt).as_deref(), Some(expected), "Right arrow moves to {expected} in map-zoom-hud");
        assert!((rt.state.map_target_zoom() - zoom_before).abs() < 1e-4, "arrow in zoom HUD must not zoom");
    }
    send_key(&mut rt, Key::Left, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("zoom-reset"), "Left arrow moves back in map-zoom-hud");
    // Tab leaves the entire map-zoom-hud in ONE step (does not visit zoom-fit).
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_ne!(focused(&rt).as_deref(), Some("zoom-fit"), "Tab leaves map-zoom-hud as a single composite stop");

    // 5. Zen mode floating bar (`zen-actions`): Left/Right navigate without switching mode.
    rt.update(|s, tx| {
        crate::commands::show(Mode::Preview)(s, tx);
        s.toggle_focus(tx);
    });
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("copy-all", true));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("copy-all"));
    for expected in ["preview-layout", "wide", "mode-source", "mode-edit", "mode-preview", "mode-map"] {
        send_key(&mut rt, Key::Right, Mods::default());
        assert_eq!(focused(&rt).as_deref(), Some(expected), "Right arrow steps inside zen-actions to {expected}");
        assert_eq!(rt.state.mode, Mode::Preview, "arrow in zen-actions must not switch mode");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
/// Pasting an image works in the Kanban card mini editor (pasting inside the card, not at byte 0),
/// in the new-task mini editor, in card preview & directly on the board, in Preview & Map edit
/// sheets, in Preview mode with YAML front matter, and is refused on locked notes.
#[test]
fn image_pasting_works_in_kanban_mini_editor_and_all_other_modes() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-img-paste-all-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let png = include_bytes!("../../tests/cases/map/fixtures/small.png");

    let board_md = "\
---
kanban-plugin: board
---

# Sprint

## Todo

- [ ] First task
- [ ] Second task

## Done

- [x] Done task
";
    let preview_md = "\
---
title: Notes
---

# Heading

First paragraph.

Second paragraph.
";
    let map_md = "# Root\n\n## Branch\n\n- Leaf item\n";
    let source_md = "- [ ] Indented task\n  ";
    let mut rt = vault(
        &dir,
        &[
            ("board.md", board_md),
            ("preview.md", preview_md),
            ("map.md", map_md),
            ("source.md", source_md),
        ],
        crate::watch::EVERY,
    );
    rt.on_key = Some(crate::keys::on_key);

    // 1. Kanban Card Mini Edit Window: paste PNG inserts indented inside sheet-editor, NOT at top of file.
    let (card_id, col_id) = {
        let mut out = (0u64, 0u64);
        rt.update_if(|s, tx| {
            s.open_file("board.md", None, tx);
            crate::commands::show(Mode::Board)(s, tx);
            let (t, model) = s.board_model();
            out = (t.nodes[model.columns[0].cards[0].node].id, model.columns[0].key_id(&t));
            s.board_open_card(out.0, true, tx);
            true
        });
        settle(&mut rt);
        out
    };
    let mut pasted = false;
    rt.update(|s, tx| {
        pasted = s.paste_image(png, tx);
    });
    settle(&mut rt);
    assert!(pasted, "paste_image succeeds in Kanban card mini edit window");
    // Underlying note must NOT have been mutated before Save (so Save won't conflict!).
    assert_eq!(rt.state.active_text(), board_md, "underlying note untouched until mini-editor saves");
    let sheet_txt = rt.state.sheet().map(|sh| sh.edit.text.clone()).unwrap_or_default();
    assert!(
        sheet_txt.starts_with("- [ ] First task\n\n  ![Pasted image "),
        "image pasted indented inside card body in sheet editor, got: {sheet_txt:?}"
    );
    // Saving must succeed with zero conflict, keep YAML frontmatter intact at top, and render image inside card body.
    rt.update(|s, tx| s.sheet_save(tx));
    settle(&mut rt);
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet), "sheet_save closes direct edit sheet without conflict");
    assert_eq!(rt.state.mode, Mode::Board, "YAML frontmatter stayed intact so note remains in Board mode");
    let after_card_save = rt.state.active_text().to_string();
    assert!(after_card_save.starts_with("---\nkanban-plugin: board\n---"), "frontmatter untouched at top: {after_card_save:?}");
    assert!(
        after_card_save.contains("- [ ] First task\n\n  ![Pasted image "),
        "saved note has image inside First task card: {after_card_save:?}"
    );
    let has_body_img = {
        let doc = rt.state.doc();
        let t = rt.state.map_tree();
        let ni = t.nodes.iter().position(|n| n.label == "First task").unwrap();
        let body = crate::blocks::item_content_blocks(&doc.blocks, t.nodes[ni].own.start).unwrap_or(&[]);
        !body.is_empty()
    };
    assert!(has_body_img, "First task card's item_content_blocks includes the pasted image");

    // 2. Kanban New Task Mini Edit Window (the composer's Shift+Enter with nothing typed): paste
    // PNG goes into the new task editor.
    rt.update(|s, tx| s.open_new_card_sheet(col_id, tx));
    settle(&mut rt);
    rt.update(|s, tx| {
        s.target_edit().paste("New task with image");
        assert!(s.paste_image(png, tx));
        s.sheet_save(tx);
    });
    settle(&mut rt);
    assert!(
        rt.state.active_text().contains("- [ ] New task with image\n\n  ![Pasted image "),
        "new task saved with pasted image inside it: {:?}",
        rt.state.active_text()
    );

    // 3. Kanban Card Preview Mini Window (`card.editing == false`): paste PNG attaches directly to that card and refreshes preview.
    rt.update(|s, tx| {
        let (t, model) = s.board_model();
        let second_id = t.nodes[model.columns[0].cards[1].node].id;
        s.board_open_card(second_id, false, tx);
    });
    settle(&mut rt);
    rt.update(|s, tx| {
        assert!(s.paste_image(png, tx));
    });
    settle(&mut rt);
    assert!(
        rt.state.active_text().contains("- [ ] Second task\n\n  ![Pasted image "),
        "pasting in card preview attaches image inside Second task: {:?}",
        rt.state.active_text()
    );
    assert!(
        rt.state.sheet().is_some_and(|sh| sh.orig.contains("![Pasted image ")),
        "open card preview sheet refreshes to include pasted image"
    );
    rt.update(|s, tx| s.close_layer(tx));
    settle(&mut rt);
    let _ = card_id;

    // 4. Preview Edit Sheet: paste PNG goes into the edited block, not byte 0.
    rt.update(|s, tx| {
        s.open_file("preview.md", None, tx);
        crate::commands::show(Mode::Preview)(s, tx);
        let doc = s.doc();
        let second_para = doc.blocks.iter().find(|b| b.lines.start >= 7).unwrap().lines.start;
        s.open_sheet_at(Some(second_para), crate::sheet::Scope::Block, tx);
    });
    settle(&mut rt);
    rt.update(|s, tx| {
        let len = s.target_edit().text.len();
        s.target_edit().set_selection(len, len);
        assert!(s.paste_image(png, tx));
    });
    settle(&mut rt);
    assert_eq!(rt.state.active_text(), preview_md, "preview note untouched before edit sheet saves");
    rt.update(|s, tx| s.sheet_save(tx));
    settle(&mut rt);
    let after_prev_sheet = rt.state.active_text().to_string();
    assert!(after_prev_sheet.starts_with("---\ntitle: Notes\n---"), "preview frontmatter intact: {after_prev_sheet:?}");
    assert!(
        after_prev_sheet.contains("Second paragraph.\n![Pasted image "),
        "image pasted inside Second paragraph block: {after_prev_sheet:?}"
    );

    // 5. Preview mode directly (no sheet) with YAML front matter and caret at 0: never corrupts frontmatter.
    rt.update(|s, tx| {
        s.cur_edit().set_selection(0, 0);
        assert!(s.paste_image(png, tx));
    });
    settle(&mut rt);
    assert!(
        rt.state.active_text().starts_with("---\ntitle: Notes\n---\n"),
        "Preview image insert skips past YAML frontmatter: {:?}",
        rt.state.active_text()
    );

    // 6. Map Edit Sheet: paste PNG goes into sheet-editor, NOT behind the sheet into map_insert_images.
    rt.update(|s, tx| {
        s.open_file("map.md", None, tx);
        crate::commands::show(Mode::Map)(s, tx);
        s.open_sheet_lines(4..5, crate::sheet::Scope::Block, tx);
    });
    settle(&mut rt);
    rt.update(|s, tx| {
        let len = s.target_edit().text.len();
        s.target_edit().set_selection(len, len);
        assert!(s.paste_image(png, tx));
    });
    settle(&mut rt);
    assert_eq!(rt.state.active_text(), map_md, "map note untouched until Map edit sheet saves");
    rt.update(|s, tx| s.sheet_save(tx));
    settle(&mut rt);
    assert!(
        !rt.state.layer_is(crate::layer::Kind::Sheet),
        "Map edit sheet saves cleanly with no conflict"
    );
    assert!(
        rt.state.active_text().contains("- Leaf item\n![Pasted image "),
        "Map edit sheet saved pasted image into Leaf item: {:?}",
        rt.state.active_text()
    );

    // 7. Source mode on an indented line keeps indentation.
    rt.update(|s, tx| {
        s.open_file("source.md", None, tx);
        crate::commands::show(Mode::Source)(s, tx);
        let len = s.cur_edit().text.len();
        s.cur_edit().set_selection(len, len);
        assert!(s.paste_image(png, tx));
    });
    settle(&mut rt);
    assert!(
        rt.state.active_text().starts_with("- [ ] Indented task\n  ![Pasted image "),
        "Source mode preserves indentation on blank indented line: {:?}",
        rt.state.active_text()
    );

    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn board_swimlanes_fold_by_click_keyboard_nav_and_find() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-swimlanes-fold-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let board_md = "\
---
kanban-plugin: board
---

# Release Board

## Todo

- [ ] Fix shadow #ui
- [ ] Audit API #backend
- [ ] Unlabeled card

## Done

- [x] Ship board #ui
- [x] DB index #backend
";
    let mut rt = vault(&dir, &[("board.md", board_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);

    let (todo_id, ui_card_id, backend_card_id) = {
        let mut ids = (0u64, 0u64, 0u64);
        rt.update_if(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            s.board_toggle_swimlanes(tx);
            let (t, model) = s.board_model();
            let todo = &model.columns[0];
            ids.0 = todo.key_id(&t);
            ids.1 = t.nodes[todo.cards[0].node].id;
            ids.2 = t.nodes[todo.cards[1].node].id;
            s.board_select(ids.1);
            true
        });
        settle(&mut rt);
        ids
    };

    let click_at = |rt: &mut Runtime<App>, x: f32, y: f32| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    };

    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:ui")),
        "swimlane rows start unfolded"
    );
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:backend")),
        "backend swimlane starts unfolded"
    );

    // 0. Swimlane column headers share the exact same horizontal inset and width as cards below them.
    let head_r = rect(&rt, &format!("board-head:{todo_id}"));
    let card_r = rect(&rt, &format!("board-card:{backend_card_id}"));
    assert!(
        (head_r[0] - card_r[0]).abs() < 0.5 && (head_r[2] - card_r[2]).abs() < 0.5,
        "swimlane column header rect {head_r:?} must share x and width with cards {card_r:?}"
    );

    // 1. Clicking the fold chevron collapses the #ui swimlane and moves selection out to the column header.
    let fold_ui_rect = rect(&rt, "board-lane-fold:tag:ui");
    click_at(&mut rt, fold_ui_rect[0] + fold_ui_rect[2] * 0.5, fold_ui_rect[1] + fold_ui_rect[3] * 0.5);
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:ui")),
        "clicking chevron collapses #ui swimlane"
    );
    assert_eq!(
        rt.state.board_selected(),
        Some(todo_id),
        "folding the lane holding the selected card moves selection safely to the column header"
    );

    // 2. Vertical keyboard nav from the column header skips the folded #ui lane and lands on #backend.
    rt.update(|_, tx| tx.focus("note-keys", false));
    settle(&mut rt);
    send_key(&mut rt, Key::Down, Mods::default());
    assert_eq!(
        rt.state.board_selected(),
        Some(backend_card_id),
        "Down arrow skips cards inside folded #ui swimlane"
    );

    // 3. Clicking the lane label row unfolds #ui again.
    let label_ui_rect = rect(&rt, "board-lane-label:tag:ui");
    // Click near the right side of the label (tag chip / count area) to verify the whole label toggles.
    click_at(&mut rt, label_ui_rect[0] + label_ui_rect[2] - 8.0, label_ui_rect[1] + label_ui_rect[3] * 0.5);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:ui")),
        "clicking lane label unfolds #ui swimlane"
    );

    // 4. Keyboard Left/Right/Enter on a focused swimlane fold button folds and unfolds it.
    rt.update(|_, tx| tx.focus("board-lane-fold:tag:backend", true));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("board-lane-fold:tag:backend"));
    send_key(&mut rt, Key::Left, Mods::default());
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:backend")),
        "Left arrow on focused fold button collapses #backend swimlane"
    );
    send_key(&mut rt, Key::Right, Mods::default());
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:backend")),
        "Right arrow on focused fold button expands #backend swimlane"
    );
    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:backend")),
        "Enter on focused fold button toggles #backend swimlane folded"
    );
    send_key(&mut rt, Key::Text("]".into()), Mods::default());
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:backend")),
        "`]` on focused fold button expands #backend swimlane"
    );
    send_key(&mut rt, Key::Text("[".into()), Mods::default());
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:backend")),
        "`[` on focused fold button collapses #backend swimlane"
    );

    // 5. Board Find matching a card in a folded swimlane automatically unfolds that lane.
    rt.update(|s, tx| {
        s.board_select(ui_card_id);
        s.open_find(tx);
        s.reader.find.q.text = "Audit API".into();
        s.find_changed(tx);
    });
    settle(&mut rt);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("board-lane-row:tag:backend")),
        "Board Find unfolds a folded swimlane containing the matched card"
    );
    assert_eq!(rt.state.board_selected(), Some(backend_card_id), "Board Find selects the matched card");

    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn card_preview_and_main_preview_render_inline_images_inside_tight_cards() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-card-inline-img-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(dir.join("attachments"));
    let _ = std::fs::create_dir_all(dir.join("Boards"));
    let png: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x72, 0xB6, 0x0D,
        0x24, 0x00, 0x00, 0x00, 0x14, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
        0x1F, 0x04, 0x18, 0x19, 0x18, 0x18, 0xFE, 0x03, 0x00, 0x18, 0x1E, 0x03, 0x01, 0x62, 0x3D, 0x47,
        0x79, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    std::fs::write(dir.join("attachments/Shot 1.png"), png).unwrap();

    let board_md = "\
---
kanban-plugin: list
---

# Board

## Things to fix

- [ ] Constrain mindmap card size #ui
    ![Shot 1](../attachments/Shot%201.png)
(golden ratio rect card)
- [ ] Wiki embed card
    ![[Shot 1.png]]
";
    let mut rt = vault(&dir, &[("Boards/board.md", board_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);

    // 1. Open tight card with relative %20 image inside Board Card Preview mini-window.
    let (card1_id, card2_id) = {
        let mut ids = (0u64, 0u64);
        rt.update_if(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            let (t, model) = s.board_model();
            ids.0 = t.nodes[model.columns[0].cards[0].node].id;
            ids.1 = t.nodes[model.columns[0].cards[1].node].id;
            s.board_open_card(ids.0, false, tx);
            true
        });
        settle(&mut rt);
        ids
    };
    let _ = card1_id;
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-empty")),
        "tight card with inline image must not show empty preview placeholder"
    );
    let img_key = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("page-img:")))
        .and_then(|e| e.key);
    assert!(img_key.is_some(), "card preview renders clickable page-img for tight inline image");

    // Clicking the rendered image opens the lightbox.
    let img_rect = rect(&rt, img_key.as_deref().unwrap());
    rt.pointer_move(img_rect[0] + img_rect[2] * 0.5, img_rect[1] + img_rect[3] * 0.5);
    rt.pointer_down(img_rect[0] + img_rect[2] * 0.5, img_rect[1] + img_rect[3] * 0.5);
    rt.pointer_up(img_rect[0] + img_rect[2] * 0.5, img_rect[1] + img_rect[3] * 0.5);
    settle(&mut rt);
    assert!(rt.state.layer_is(crate::layer::Kind::Lightbox), "clicking image in card preview opens lightbox");
    send_key(&mut rt, Key::Escape, Mods::default());

    // 2. Tight card with wiki embed `![[Shot 1.png]]` also renders image in Card Preview.
    rt.update(|s, tx| s.board_open_card(card2_id, false, tx));
    settle(&mut rt);
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("page-img:"))),
        "tight card with wiki image embed renders page-img in card preview"
    );
    send_key(&mut rt, Key::Escape, Mods::default());

    // 3. Main Preview mode renders both tight-list inline images as real clickable images.
    rt.update(|s, tx| crate::commands::show(Mode::Preview)(s, tx));
    settle(&mut rt);
    let preview_imgs = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("page-img:")))
        .count();
    assert_eq!(preview_imgs, 2, "main preview renders both tight-list inline images");

    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn map_long_text_node_caps_to_golden_ratio_card_with_overflow_clip() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-map-golden-cap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let long_task = "Multiple selection for kanban cards with shift and arrows and ctrl+shift for single select deselect and mouse support, with drop support for a whole stack of cards on move with fast animation to stack. Columns should also be selectable for multiple column folding, unfolding, and rearrangement. In a similar vein, design multiple selection for map nodes to be moved together with area selection, keyboard navigation, drag preview ghosts, undo grouping, and visual polish across themes so every flow feels cohesive and crisp.";
    let md = format!(
        concat!(
            "# Root\n\n",
            "## Section\n\n",
            "- [ ] Short task\n",
            "- [ ] {}\n",
            "- [ ] Card with nested table\n\n",
            "  | ACTION | MOUSE | KEYBOARD |\n",
            "  | --- | --- | --- |\n",
            "  | Open mini window | Click card body | `Enter` |\n",
            "  | Edit card | Click Edit | `e` |\n",
            "  | Toggle check | Click box | `x` |\n",
            "  | Preview full card | Click card | `Space` |\n",
            "  | Reorder card | Drag card | `Alt+Arrows` |\n",
            "  | Navigate board | Click card | `h` `j` `k` `l` |\n",
            "  | Search | Titlebar | `Ctrl+F` |\n",
            "  | Fold | Click dot | `{{` / `}}` |\n\n",
            "## Feature Comparison Matrix (Typora vs Tarn)\n\n",
            "| PRIORITY | GAP | TYPORA | TARN TODAY |\n",
            "| --- | --- | --- | --- |\n",
            "| 1 | Export and print | PDF (theme, margins, headers, page breaks, bookmarks), HTML, image, Word, EPUB, LaTeX | none |\n",
            "| 2 | Find and replace | replace with regex capture groups | find only, literal |\n",
            "| 3 | Math | inline and block, MathJax 4, numbering, chemistry | none |\n",
            "| 4 | Diagrams | Mermaid, sequence, flowchart | code |\n",
            "| 5 | Small syntax | highlight, sub/superscript, emoji codes | literal |\n",
            "| 6 | Copy and paste | pasted HTML becomes Markdown | Markdown only |\n",
            "| 7 | Image sizing | img width and zoom factor | capped at column |\n",
            "| 8 | Recovery | unsaved-draft recovery | none |\n",
            "| 9 | Extra | another row past cap | faded |\n"
        ),
        long_task
    );
    let mut rt = vault(&dir, &[("note.md", md.as_str())], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    rt.update(|s, tx| {
        s.persist.left_open = false;
        s.persist.right_open = false;
        crate::commands::show(Mode::Map)(s, tx);
    });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("0".into()), mods: Mods::default() });
    settle(&mut rt);

    let (short_key, long_key, long_tail, nested_table_id, nested_table_card, tall_heading_key, tall_table_card) = {
        let t = rt.state.map_tree();
        let short_i = t.nodes.iter().position(|n| n.label == "Short task").unwrap();
        let long_i = t.nodes.iter().position(|n| n.label.starts_with("Multiple selection")).unwrap();
        let parent_i = t.nodes.iter().position(|n| n.label == "Card with nested table").unwrap();
        let nested_ti = t.nodes[parent_i].children[0];
        let tall_h = t.nodes.iter().position(|n| n.label == "Feature Comparison Matrix (Typora vs Tarn)").unwrap();
        let tall_ti = t.nodes[tall_h].children[0];
        let sk = format!("map-node:{}", t.nodes[short_i].own.start + 1);
        let lk = format!("map-node:{}", t.nodes[long_i].own.start + 1);
        let lt = lk.strip_prefix("map-node:").unwrap().to_string();
        let ntc = format!("map-card:{}", t.nodes[nested_ti].own.start + 1);
        let thk = format!("map-node:{}", t.nodes[tall_h].own.start + 1);
        let ttc = format!("map-card:{}", t.nodes[tall_ti].own.start + 1);
        (sk, lk, lt, t.nodes[nested_ti].id, ntc, thk, ttc)
    };
    let zoom = rt.state.map_target_zoom().max(0.01);
    let short_r = rect(&rt, &short_key);
    let long_r = rect(&rt, &long_key);
    let world_w = long_r[2] / zoom;
    let world_h = long_r[3] / zoom;
    let clip_r = rect(&rt, &format!("map-text-clip:{long_tail}"));
    let clip_w = clip_r[2] / zoom;
    let clip_h = clip_r[3] / zoom;
    assert!(
        clip_w <= 351.0 && clip_h <= 145.0,
        "long text clip world size ({clip_w}×{clip_h}) must cap to 7-line card bounds 350×140 (rect={clip_r:?}, zoom={zoom})"
    );
    assert!(
        world_w <= 390.0 && world_h <= 150.0,
        "long text node world size ({world_w}×{world_h}) must stay compact (rect={long_r:?}, zoom={zoom})"
    );
    assert!(
        long_r[2] / long_r[3] >= 2.0,
        "capped long text node should stay wide landscape (~2.5:1) (w={}, h={})",
        long_r[2],
        long_r[3]
    );
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(format!("map-text-clip:{long_tail}").as_str())),
        "overflowing long text node mounts map-text-clip"
    );
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(format!("map-text-more:{long_tail}").as_str())),
        "overflowing long text node mounts triple-dots overflow indicator"
    );
    let short_tail = short_key.strip_prefix("map-node:").unwrap();
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(format!("map-text-clip:{short_tail}").as_str())),
        "short text node ({short_r:?}) must not mount overflow clip"
    );
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(format!("map-text-more:{short_tail}").as_str())),
        "short text node ({short_r:?}) must not mount triple-dots overflow indicator"
    );
    // Unselected node hover highlight matches the symmetrical selection glass (`glass_rect`),
    // excluding the masked underline's `pad_b + line_room` on horizontal branch nodes.
    let hover_r = rect(&rt, &format!("map-hover:{short_tail}"));
    let expected_glass = {
        let t = rt.state.map_tree();
        let l = rt.state.map_laid();
        let idx = t.nodes.iter().position(|n| n.label == "Short task").expect("Short task node");
        let p = l.at[idx].expect("Short leaf placed");
        crate::map_layout::glass_rect(p, p.w, p.h, l.metrics.pad_b)
    };
    assert!(
        (hover_r[2] / zoom - expected_glass[2]).abs() < 1.5
            && (hover_r[3] / zoom - expected_glass[3]).abs() < 1.5,
        "map-hover ({hover_r:?}) must match glass_rect ({expected_glass:?}) at zoom {zoom}"
    );

    // A medium-long heading on a horizontal layout stays on a single line (wider than leaf wrap 350, <= 490).
    let head_r = rect(&rt, &tall_heading_key);
    let head_w = head_r[2] / zoom;
    let head_h = head_r[3] / zoom;
    assert!(
        head_w > 350.0 && head_h <= 36.0,
        "horizontal heading should stay single-line past leaf wrap (world {head_w}×{head_h}, rect={head_r:?}, zoom={zoom})"
    );

    // Tall 9-row table card and nested table card must both cap strictly to 7-line wide card bounds (350 × 140).
    for (label, card_key) in [("nested table", &nested_table_card), ("tall table", &tall_table_card)] {
        let cr = rect(&rt, card_key);
        let cw = cr[2] / zoom;
        let ch = cr[3] / zoom;
        assert!(
            cw <= 351.0 && ch <= 141.0,
            "{label} card world size ({cw}×{ch}) must cap to 350×140 card bounds (rect={cr:?}, zoom={zoom})"
        );
    }

    // Pressing Space on the nested table leaf inside a list item must render the table in card-sheet-preview (not empty!).
    rt.update(|s, _| {
        if let Some(v) = s.map_view_mut() {
            v.selected = nested_table_id;
        }
    });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-preview")),
        "Space on nested table leaf opens card-sheet-preview"
    );
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-empty")),
        "Space on nested table leaf must show the table, not the empty placeholder"
    );
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("r-7")),
        "Space preview of nested 8-row table renders all body rows (including r-7)"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn unified_board_and_map_keyboard_preview_edit_and_brace_folding() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-unified-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let board_md = "\
---
kanban-plugin: board
---

# Unified Board

## Todo

- [ ] Parent task
  - [ ] Nested subtask

## Done

- [x] Finished task
";
    let map_md = "\
# Root Map

## Branch Alpha

- [ ] Leaf task one
- [ ] Leaf task two

## Branch Beta

Paragraph leaf with details.
";
    let mut rt = vault(&dir, &[("board.md", board_md), ("map.md", map_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);

    let (todo_id, parent_id) = {
        let mut ids = (0u64, 0u64);
        rt.update_if(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            let (t, model) = s.board_model();
            ids.0 = model.columns[0].key_id(&t);
            ids.1 = t.nodes[model.columns[0].cards[0].node].id;
            s.board_select(ids.1);
            true
        });
        settle(&mut rt);
        ids
    };

    let space = || KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() };
    let bracket_open = || KeyEvent { key: Key::Text("[".into()), mods: Mods::default() };
    let bracket_close = || KeyEvent { key: Key::Text("]".into()), mods: Mods::default() };
    let brace_open = || KeyEvent { key: Key::Text("{".into()), mods: Mods { shift: true, ..Default::default() } };
    let brace_close = || KeyEvent { key: Key::Text("}".into()), mods: Mods { shift: true, ..Default::default() } };

    // --- 1. Board card: Space previews, Enter edits, ] unfolds subtasks, [ folds subtasks ---
    rt.key(space());
    settle(&mut rt);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-preview")),
        "Space on Kanban card opens mini-preview"
    );
    send_key(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet));

    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-editor")),
        "Enter on Kanban card opens mini-edit"
    );
    send_key(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet));

    rt.key(bracket_close());
    settle(&mut rt);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(format!("board-subs:{parent_id}").as_str())),
        "] unfolds subtasks on Kanban card"
    );
    rt.key(bracket_open());
    settle(&mut rt);
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(format!("board-subs:{parent_id}").as_str())),
        "[ folds subtasks on Kanban card"
    );

    // --- 2. Board open column header: Space previews whole column, Enter edits whole column, [ folds ---
    rt.update(|s, _| s.board_select(todo_id));
    settle(&mut rt);
    rt.key(space());
    settle(&mut rt);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-preview")),
        "Space on Kanban column header opens whole-column mini-preview"
    );
    send_key(&mut rt, Key::Escape, Mods::default());

    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-editor")),
        "Enter on Kanban column header opens whole-column mini-edit"
    );
    send_key(&mut rt, Key::Escape, Mods::default());

    rt.key(bracket_open());
    settle(&mut rt);
    assert!(rt.state.board_is_col_folded(todo_id), "[ folds open Kanban column");

    // The fold keeps the selection on the column, now its rail, where Up and Down have nothing
    // to walk.
    assert_eq!(rt.state.board_selected(), Some(todo_id), "[ keeps the folded column selected as its rail");
    send_key(&mut rt, Key::Down, Mods::default());
    send_key(&mut rt, Key::Up, Mods::default());
    assert_eq!(rt.state.board_selected(), Some(todo_id), "Up and Down stay on the rail");

    // --- 3. Board folded column: Space previews, Enter edits, ] unfolds ---
    rt.key(space());
    settle(&mut rt);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-preview")),
        "Space on folded Kanban column opens whole-column mini-preview"
    );
    send_key(&mut rt, Key::Escape, Mods::default());

    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-editor")),
        "Enter on folded Kanban column opens whole-column mini-edit"
    );
    send_key(&mut rt, Key::Escape, Mods::default());

    rt.key(bracket_close());
    settle(&mut rt);
    assert!(!rt.state.board_is_col_folded(todo_id), "] unfolds folded Kanban column");

    // Single-key `k` switches from Preview/Map to Kanban Board, while `h`/`j`/`l` do not navigate.
    rt.key(KeyEvent { key: Key::Text("p".into()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.mode, Mode::Preview, "p switches to Preview");
    rt.key(KeyEvent { key: Key::Text("k".into()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.mode, Mode::Board, "k switches from Preview to Kanban Board");
    rt.key(KeyEvent { key: Key::Text("m".into()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.mode, Mode::Map, "m switches to Map");
    rt.key(KeyEvent { key: Key::Text("k".into()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.mode, Mode::Board, "k switches from Map to Kanban Board");
    let before_hjkl = rt.state.board_selected();
    for ch in ["h", "j", "l"] {
        rt.key(KeyEvent { key: Key::Text(ch.into()), mods: Mods::default() });
        settle(&mut rt);
    }
    assert_eq!(rt.state.board_selected(), before_hjkl, "h/j/l vim keys no longer navigate the board");

    // --- 4. MindMap branch with leaves & leaf node: Space previews, Enter inline-edits, { / } fold/unfold ---
    let (branch_id, leaf_id) = {
        let mut ids = (0u64, 0u64);
        rt.update_if(|s, tx| {
            s.open_file("map.md", None, tx);
            crate::commands::show(Mode::Map)(s, tx);
            let t = s.map_tree();
            let bi = t.nodes.iter().position(|n| n.label == "Branch Alpha").unwrap();
            let li = t.nodes.iter().position(|n| n.label == "Leaf task one").unwrap();
            ids = (t.nodes[bi].id, t.nodes[li].id);
            if let Some(v) = s.map_view_mut() {
                v.selected = ids.0;
            }
            true
        });
        settle(&mut rt);
        ids
    };

    // Branch with leaves: Space opens mini-preview showing its leaves.
    rt.key(space());
    settle(&mut rt);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-preview")),
        "Space on MindMap branch opens mini-preview"
    );
    send_key(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet));

    // Branch with leaves: e starts in-place inline edit; Enter starts a new sibling node.
    rt.key(KeyEvent { key: Key::Text("e".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.state.map.inline.is_some() && rt.state.map_new_node().is_none(),
        "e on MindMap branch starts in-place inline edit on the existing node"
    );
    send_key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.map.inline.is_none());

    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(
        rt.state.map_new_node().is_some(),
        "Enter on MindMap branch adds a new sibling on the same level"
    );
    send_key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.map.inline.is_none());

    // Branch with leaves: [ folds, ] unfolds (explicit and idempotent); { collapses to level, } expands all.
    rt.key(bracket_open());
    settle(&mut rt);
    assert!(
        rt.state.map_view().is_some_and(|v| v.folds.whole(branch_id)),
        "[ folds selected MindMap branch"
    );
    rt.key(bracket_open());
    settle(&mut rt);
    assert!(
        rt.state.map_view().is_some_and(|v| v.folds.whole(branch_id)),
        "repeating [ keeps MindMap branch folded"
    );
    rt.key(bracket_close());
    settle(&mut rt);
    assert!(
        !rt.state.map_view().is_some_and(|v| v.folds.whole(branch_id)),
        "] unfolds selected MindMap branch"
    );
    rt.key(brace_open());
    settle(&mut rt);
    assert!(
        rt.state.map_view().is_some_and(|v| v.folds.whole(branch_id)),
        "{{ collapses map to level"
    );
    rt.key(brace_close());
    settle(&mut rt);
    assert!(
        !rt.state.map_view().is_some_and(|v| v.folds.whole(branch_id)),
        "}} expands all folded branches in map"
    );
    // Distinct f vs F on root: F folds sub-branches while keeping root open; f folds root itself.
    send_key(&mut rt, Key::Home, Mods::default());
    rt.key(KeyEvent { key: Key::Text("F".into()), mods: Mods { shift: true, ..Default::default() } });
    settle(&mut rt);
    assert!(
        rt.state.map_view().is_some_and(|v| v.folds.whole(branch_id) && !v.folds.whole(rt.state.map_tree().nodes[0].id)),
        "F folds sub-branches under root while keeping root open"
    );
    rt.key(KeyEvent { key: Key::Text("F".into()), mods: Mods { shift: true, ..Default::default() } });
    settle(&mut rt);
    assert!(
        !rt.state.map_view().is_some_and(|v| v.folds.whole(branch_id)),
        "second F unfolds sub-branches recursively"
    );

    // Leaf task node: Space opens mini-preview, x toggles task inside preview, Enter enters edit, Esc returns.
    rt.update(|s, _| {
        if let Some(v) = s.map_view_mut() {
            v.selected = leaf_id;
        }
    });
    settle(&mut rt);
    rt.key(space());
    settle(&mut rt);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("card-sheet-preview")),
        "Space on MindMap leaf node opens mini-preview"
    );
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.state.active_text().contains("- [x] Leaf task one"),
        "x inside Map leaf mini-preview toggles task on disk"
    );
    send_key(&mut rt, Key::Escape, Mods::default());

    // Leaf node: e opens in-place inline edit; Enter adds a sibling on the same level.
    rt.key(KeyEvent { key: Key::Text("e".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.state.map.inline.is_some() && rt.state.map_new_node().is_none(),
        "e on MindMap leaf starts in-place inline edit on the existing node"
    );
    send_key(&mut rt, Key::Escape, Mods::default());

    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(
        rt.state.map_new_node().is_some(),
        "Enter on MindMap leaf adds a new sibling on the same level"
    );
    send_key(&mut rt, Key::Escape, Mods::default());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn board_card_title_body_and_one_footer_row_with_tags_dots_and_marks() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-board-tag-footer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let vault = dir.join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(
        vault.join("Board.md"),
        concat!(
            "---\n",
            "kanban-plugin: list\n",
            "---\n\n",
            "# Sprint\n\n",
            "## Todo\n\n",
            "- [ ] #ui Fix #inline shadow #night\n",
            "\n",
            "  Details paragraph attached to this card.\n",
            "\n",
            "  ```rust\n",
            "  let x = 1;\n",
            "  ```\n",
            "  - [ ] Child subtask\n",
            "- [ ] Plain #mid task\n",
            "- [ ] Overflowing tags card #alpha #bravo #charlie #delta #echo #foxtrot #golf\n",
        ),
    )
    .unwrap();
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        std::env::set_var("XDG_STATE_HOME", dir.join("state"));
    }

    let app = crate::app::init();
    let mut rt = Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
    let (compound_id, plain_id, overflow_id) = {
        let mut ids = (0u64, 0u64, 0u64);
        rt.update_if(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_file("Board.md", None, tx);
            let t = s.map_tree();
            let b = crate::board::build(&t);
            ids = (
                t.nodes[b.columns[0].cards[0].node].id,
                t.nodes[b.columns[0].cards[1].node].id,
                t.nodes[b.columns[0].cards[2].node].id,
            );
            true
        });
        settle(&mut rt);
        ids
    };

    let els = rt.elements();
    let meta = els
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(format!("board-meta:{compound_id}").as_str()))
        .expect("compound card has a progress and marks side");
    let tags_row = els
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(format!("board-card-tags:{compound_id}").as_str()))
        .expect("compound card has tag row");
    let code_mark = els
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(format!("board-mark:{compound_id}:code").as_str()))
        .expect("compound card marks its code block");
    let body = els
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(format!("board-card-body:{compound_id}").as_str()))
        .expect("compound card shows its first paragraph as the body");
    let title = els
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(format!("board-card-title:{compound_id}").as_str()))
        .expect("compound card has a title");
    assert!(body.rect[1] >= title.rect[1] + title.rect[3] - 1.0, "body ({:?}) sits under the title ({:?})", body.rect, title.rect);
    assert!(
        !els.iter().any(|e| !e.exiting && e.key.as_deref() == Some(format!("board-body-mark:{compound_id}").as_str())),
        "a paragraph shown as the body is not marked again"
    );
    // One footer row: tags on the left, subtask progress and block marks on the right.
    let mid = |r: [f32; 4]| r[1] + r[3] / 2.0;
    assert!(
        (mid(meta.rect) - mid(tags_row.rect)).abs() <= 2.0 && meta.rect[0] >= tags_row.rect[0] + tags_row.rect[2] - 1.0,
        "subtask progress and marks ({:?}) sit right of the tags ({:?}) on one row",
        meta.rect,
        tags_row.rect
    );
    assert!(tags_row.rect[1] >= body.rect[1] + body.rect[3] - 1.0, "footer row ({:?}) sits under the body ({:?})", tags_row.rect, body.rect);
    assert!(
        code_mark.rect[0] >= meta.rect[0] - 1.0 && code_mark.rect[0] + code_mark.rect[2] <= meta.rect[0] + meta.rect[2] + 1.0,
        "the code mark ({:?}) sits in the footer's right side ({:?})",
        code_mark.rect,
        meta.rect
    );
    let tag0 = els
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(format!("board-card-tag:{compound_id}:0").as_str()))
        .expect("leading #ui tag in tag row");
    let tag1 = els
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(format!("board-card-tag:{compound_id}:1").as_str()))
        .expect("trailing #night tag in tag row");
    assert_eq!(tag0.label.as_deref(), Some("#ui"));
    assert_eq!(tag1.label.as_deref(), Some("#night"));
    assert!(
        !els.iter().any(|e| !e.exiting && e.key.as_deref() == Some(format!("board-card-tags-more:{compound_id}").as_str())),
        "non-overflowing tags show no +N badge"
    );

    // Plain card with only a mid-sentence tag has no tag row.
    assert!(
        !els.iter().any(|e| !e.exiting && e.key.as_deref() == Some(format!("board-card-tags:{plain_id}").as_str())),
        "mid-sentence tag stays in card text without creating a tag row"
    );

    // Overflowing tags collapse into a `+N` badge that fits cleanly inside the tags row.
    let ov_tags_row = els
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(format!("board-card-tags:{overflow_id}").as_str()))
        .expect("overflowing card has tags row");
    let more = els
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(format!("board-card-tags-more:{overflow_id}").as_str()))
        .expect("overflowing card shows +N tag indicator");
    assert!(
        more.label.as_deref().is_some_and(|l| l.contains("more tags:")),
        "+N badge has accessible label listing hidden tags: {:?}",
        more.label
    );
    assert!(
        more.rect[0] + more.rect[2] <= ov_tags_row.rect[0] + ov_tags_row.rect[2] + 1.0,
        "+N overflow badge ({:?}) fits inside tags row ({:?})",
        more.rect,
        ov_tags_row.rect
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zen_left_edge_hover_shows_floating_open_tabs_widget_capped_at_one_third() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-zen-open-tabs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let vault = dir.join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    for i in 1..=10 {
        std::fs::write(vault.join(format!("Note-{i:02}.md")), format!("# Note {i}\n\nBody {i}\n")).unwrap();
    }
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        std::env::set_var("XDG_STATE_HOME", dir.join("state"));
    }

    let app = crate::app::init();
    let mut rt = Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
    rt.on_key = Some(crate::keys::on_key);
    rt.poll = Some(|s, t, tx| s.poll(t, tx));
    rt.update_if(|s, tx| {
        s.open_vault(vault.clone(), tx);
        for i in 1..=10 {
            s.open_file(&format!("Note-{i:02}.md"), None, tx);
        }
        s.show_mode(Mode::Preview, tx);
        s.toggle_focus(tx);
        true
    });
    settle(&mut rt);
    assert!(rt.state.focus, "Zen mode is active");
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card")),
        "floating Open tabs card stays hidden before hovering left edge"
    );
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("sidebar")),
        "full sidebar stays hidden in Zen mode"
    );

    // Hot band starts below titlebar_h + 8 (y = 48); hovering top-left corner or below band does not open.
    let edge = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-edge"))
        .expect("zen-tabs-edge mounted in Zen mode");
    assert!((edge.rect[0] - 0.0).abs() < 0.5 && (edge.rect[2] - 14.0).abs() < 0.5, "14 pt hot band: {:?}", edge.rect);
    assert!((edge.rect[1] - 48.0).abs() < 0.5, "hot band anchored at titlebar_h + 8: {:?}", edge.rect);
    assert!(edge.rect[3] >= 140.0 && edge.rect[3] <= 360.0, "hot band clamped 140..360 pt: {:?}", edge.rect);

    // Hover left edge: must NOT open before 120 ms dwell.
    rt.pointer_move(4.0, 120.0);
    for _ in 0..4 {
        rt.frame(DT);
    }
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card")),
        "left edge panel must not open before 120 ms dwell"
    );
    // Wait past 120 ms dwell + slide animation.
    for _ in 0..16 {
        rt.frame(DT);
    }
    let card = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card"))
        .expect("hovering left edge for >= 120 ms in Zen mode reveals floating Open tabs widget");
    assert!(
        card.rect[3] <= 800.0 / 3.0 + 1.0,
        "floating Open tabs card height ({}) caps at one-third of window height",
        card.rect[3]
    );
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("sidebar")),
        "revealing Open tabs widget does not show the full sidebar"
    );

    // Move onto a tab row inside the floating widget and click to switch tabs in Zen mode.
    let target_tab = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("tab:Note-01.md"))
        .expect("tab:Note-01.md visible in floating Open tabs widget");
    let tx = target_tab.rect[0] + target_tab.rect[2] * 0.4;
    let ty = target_tab.rect[1] + target_tab.rect[3] * 0.5;
    rt.pointer_move(tx, ty);
    settle(&mut rt);
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card")),
        "moving pointer from left edge onto the card keeps it open"
    );
    rt.pointer_down(tx, ty);
    rt.pointer_up(tx, ty);
    settle(&mut rt);
    assert_eq!(rt.state.active.as_deref(), Some("Note-01.md"), "clicking tab switches note in Zen mode");
    assert!(rt.state.focus, "switching tabs from floating widget keeps Zen mode active");

    // Moving pointer away holds for 160 ms grace, then hides the floating Open tabs widget.
    rt.pointer_move(640.0, 400.0);
    for _ in 0..5 {
        rt.frame(DT);
    }
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card")),
        "leaving panel keeps it alive during 160 ms grace"
    );
    for _ in 0..16 {
        rt.frame(DT);
    }
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card")),
        "moving pointer away hides floating Open tabs widget after 160 ms grace"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn zen_edge_typing_lock_button_held_mutual_exclusion_focus_and_instant_esc() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-zen-hardened-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let vault = dir.join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(vault.join("Alpha.md"), "# Alpha\n\nBody text.\n").unwrap();
    std::fs::write(vault.join("Beta.md"), "# Beta\n\nSecond note.\n").unwrap();
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        std::env::set_var("XDG_STATE_HOME", dir.join("state"));
    }

    let app = crate::app::init();
    let mut rt = Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
    rt.on_key = Some(crate::keys::on_key);
    rt.poll = Some(|s, t, tx| s.poll(t, tx));
    rt.update_if(|s, tx| {
        s.open_vault(vault.clone(), tx);
        s.open_file("Beta.md", None, tx);
        s.open_file("Alpha.md", None, tx);
        s.show_mode(Mode::Source, tx);
        s.toggle_focus(tx);
        true
    });
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("editor"), "editor starts focused in Zen Source");

    // 1. Typing in the editor activates 600 ms typing lock: edge hover for 250 ms stays closed.
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    rt.frame(DT);
    rt.pointer_move(4.0, 140.0);
    for _ in 0..15 {
        rt.frame(DT);
    }
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card")),
        "600 ms typing lock blocks edge panel open even past 120 ms dwell"
    );

    // 2. Move out, wait past 600 ms typing lock, then drag across left edge with mouse button held: stays closed.
    rt.pointer_move(600.0, 300.0);
    for _ in 0..45 {
        rt.frame(DT);
    }
    rt.pointer_down(600.0, 300.0);
    rt.pointer_move(4.0, 140.0);
    for _ in 0..15 {
        rt.frame(DT);
    }
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card")),
        "holding mouse button down suppresses edge panel open"
    );
    rt.pointer_up(4.0, 140.0);
    rt.pointer_move(600.0, 300.0);
    rt.frame(DT);

    // 3. Clean hover >= 120 ms opens without stealing keyboard focus from the editor.
    rt.pointer_move(4.0, 140.0);
    for _ in 0..15 {
        rt.frame(DT);
    }
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card")),
        "clean dwell opens floating panel"
    );
    assert_eq!(focused(&rt).as_deref(), Some("editor"), "hover open never steals keyboard focus");

    // 4. Mutual exclusion: hovering top Zen bar (zen-actions) immediately closes left panel and shows pill.
    rt.pointer_move(640.0, 20.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    assert!(
        !rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card")),
        "hovering zen-actions closes left panel"
    );
    let pill = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("zen-actions")).expect("zen-actions");
    assert!(pill.opacity > 0.9, "zen-actions visible when hovered alone: {}", pill.opacity);

    // 5. Re-open left panel, click inside card header to take focus, then Esc closes immediately
    //    (P-MOT-01: no exiting ghost) while staying in Zen Source mode.
    rt.pointer_move(4.0, 140.0);
    for _ in 0..15 {
        rt.frame(DT);
    }
    let card = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("zen-tabs-card"))
        .expect("zen-tabs-card re-opened");
    let hx = card.rect[0] + 16.0;
    let hy = card.rect[1] + 16.0;
    rt.pointer_move(hx, hy);
    rt.pointer_down(hx, hy);
    rt.pointer_up(hx, hy);
    rt.frame(DT);
    assert!(
        focused(&rt).as_deref().is_some_and(|k| k.starts_with("tab:")),
        "clicking inside Zen edge panel takes keyboard focus: {:?}",
        focused(&rt)
    );

    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(DT);
    assert!(
        !rt.elements().iter().any(|e| e.key.as_deref() == Some("zen-tabs-wrap")),
        "Esc dismisses Zen edge panel immediately with no exiting animation (P-MOT-01)"
    );
    assert!(rt.state.focus && rt.state.mode == Mode::Source, "Esc closes Zen edge panel without leaving Zen or Source");
    assert_eq!(focused(&rt).as_deref(), Some("editor"), "Esc returns focus to editor");

    let _ = std::fs::remove_dir_all(&dir);
}

/// P-ZEN-04: Opacity-only chrome recession after 800 ms of active typing in Zen and Paragraph
/// Focus, zero layout jump, >12 px cumulative pointer wake, input blur & Esc wake, Settings
/// Appearance toggle, and zero-lag swap under reduced motion.
#[test]
fn zen_quiet_chrome_recession_layout_stability_wake_and_reduced_motion() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-zen-quiet-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let vault = dir.join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(vault.join("Alpha.md"), "# Alpha\n\nBody text.\n").unwrap();
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        std::env::set_var("XDG_STATE_HOME", dir.join("state"));
    }

    let rect_of = |rt: &Runtime<crate::app::App>, key: &str| -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing element {key}"))
            .rect
    };
    let op_of = |rt: &Runtime<crate::app::App>, key: &str| -> f32 {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing element {key}"))
            .opacity
    };
    let assert_rect_eq = |a: [f32; 4], b: [f32; 4], msg: &str| {
        for i in 0..4 {
            assert!((a[i] - b[i]).abs() < 0.01, "{msg}: {a:?} != {b:?}");
        }
    };

    let app = crate::app::init();
    let mut rt = Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
    rt.on_key = Some(crate::keys::on_key);
    rt.poll = Some(|s, t, tx| s.poll(t, tx));
    rt.update_if(|s, tx| {
        s.open_vault(vault.clone(), tx);
        s.open_file("Alpha.md", None, tx);
        s.show_mode(Mode::Source, tx);
        let n = s.active_text().len();
        s.cur_edit().set_selection(n, n);
        s.toggle_focus(tx);
        true
    });
    settle(&mut rt);
    rt.pointer_move(640.0, 400.0);
    rt.frame(DT);

    // 1. Before typing: progress is visible, while focus-hint stays hidden until top-bar hover.
    assert!(op_of(&rt, "focus-hint") < 0.01);
    assert!(op_of(&rt, "progress") > 0.99);
    let hint_r0 = rect_of(&rt, "focus-hint");
    let bar_r0 = rect_of(&rt, "titlebar");
    let ed_r0 = rect_of(&rt, "editor");

    // 2. Type actively: still visible before 800 ms, fades to 0% after 800 ms with zero layout jump.
    rt.key(KeyEvent { key: Key::Text("a".into()), mods: Mods::default() });
    for _ in 0..35 {
        rt.frame(DT); // ~583 ms < 800 ms
    }
    assert!(!rt.state.chrome_receded(), "must stay awake before 800 ms");
    assert!(op_of(&rt, "progress") > 0.99);

    rt.key(KeyEvent { key: Key::Text("b".into()), mods: Mods::default() });
    for _ in 0..45 {
        rt.frame(DT); // past 800 ms + spring settle
    }
    assert!(rt.state.chrome_receded(), "chrome recedes after 800 ms of active typing");
    assert!(op_of(&rt, "focus-hint") < 0.01, "focus-hint stays hidden: {}", op_of(&rt, "focus-hint"));
    assert!(op_of(&rt, "progress") < 0.01, "progress fades to 0%: {}", op_of(&rt, "progress"));
    assert_rect_eq(rect_of(&rt, "focus-hint"), hint_r0, "focus-hint rect unchanged");
    assert_rect_eq(rect_of(&rt, "titlebar"), bar_r0, "titlebar rect unchanged");
    assert_rect_eq(rect_of(&rt, "editor"), ed_r0, "editor rect unchanged");

    // 3. Resting-hand jitter <= 12 px stays receded; crossing > 12 px wakes cleanly.
    rt.pointer_move(645.0, 400.0); // +5 px
    rt.frame(DT);
    rt.pointer_move(645.0, 406.0); // +6 px = 11 px <= 12 px
    for _ in 0..10 {
        rt.frame(DT);
    }
    assert!(rt.state.chrome_receded(), "11 px jitter stays receded");
    assert!(op_of(&rt, "progress") < 0.01);

    rt.pointer_move(649.0, 406.0); // +4 px = 15 px > 12 px
    for _ in 0..45 {
        rt.frame(DT);
    }
    assert!(!rt.state.chrome_receded(), "> 12 px pointer move wakes chrome");
    assert!(op_of(&rt, "progress") > 0.99, "progress wakes back to 100%: {}", op_of(&rt, "progress"));

    // 4. Esc wakes receded chrome instantaneously while staying in Zen Source; second Esc goes to Preview.
    rt.key(KeyEvent { key: Key::Text("c".into()), mods: Mods::default() });
    for _ in 0..80 {
        rt.frame(DT);
    }
    assert!(rt.state.chrome_receded());
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(DT);
    assert!(!rt.state.chrome_receded(), "Esc wakes receded chrome");
    assert!(rt.state.focus && rt.state.mode == Mode::Source, "first Esc stays in Zen Source");
    assert!(op_of(&rt, "progress") > 0.99, "Esc wake snaps instantaneously with no fade lag: {}", op_of(&rt, "progress"));
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    for _ in 0..5 {
        rt.frame(DT);
    }
    assert!(rt.state.focus && rt.state.mode == Mode::Preview, "second Esc exits Source to Preview");

    // 5. Paragraph Focus outside Zen mode dims top & side chrome strictly via opacity with zero layout jump,
    //    and wakes on input blur.
    rt.update_if(|s, tx| {
        s.toggle_focus(tx); // leave Zen
        s.persist.left_open = true;
        s.persist.right_open = true;
        s.settings_mut().paragraph_focus = true;
        s.show_mode(Mode::Source, tx);
        let n = s.active_text().len();
        s.cur_edit().set_selection(n, n);
        s.focus_editor(tx);
        true
    });
    for _ in 0..45 {
        rt.frame(DT);
    }
    let pf_bar0 = rect_of(&rt, "titlebar");
    let pf_tb0 = rect_of(&rt, "toolbar");
    let pf_side0 = rect_of(&rt, "sidebar");
    let pf_out0 = rect_of(&rt, "outline");
    let pf_ed0 = rect_of(&rt, "editor");

    rt.key(KeyEvent { key: Key::Text("d".into()), mods: Mods::default() });
    for _ in 0..85 {
        rt.frame(DT);
    }
    assert!(rt.state.chrome_receded(), "Paragraph Focus recedes chrome after 800 ms");
    for key in ["titlebar", "left-zone", "toolbar", "sidebar", "outline", "progress"] {
        assert!(op_of(&rt, key) < 0.01, "Paragraph Focus dims {key} to 0%: {}", op_of(&rt, key));
    }
    assert_rect_eq(rect_of(&rt, "titlebar"), pf_bar0, "titlebar rect unchanged in Paragraph Focus");
    assert_rect_eq(rect_of(&rt, "toolbar"), pf_tb0, "toolbar rect unchanged in Paragraph Focus");
    assert_rect_eq(rect_of(&rt, "sidebar"), pf_side0, "sidebar rect unchanged in Paragraph Focus");
    assert_rect_eq(rect_of(&rt, "outline"), pf_out0, "outline rect unchanged in Paragraph Focus");
    assert_rect_eq(rect_of(&rt, "editor"), pf_ed0, "editor rect unchanged in Paragraph Focus");

    // Input blur wakes chrome cleanly.
    rt.update_if(|_, tx| {
        tx.blur();
        true
    });
    for _ in 0..45 {
        rt.frame(DT);
    }
    assert!(!rt.state.chrome_receded(), "input blur wakes receded chrome");
    assert!(op_of(&rt, "titlebar") > 0.99 && op_of(&rt, "sidebar") > 0.99);

    // Keyboard jump (`Ctrl+Shift+F` / open_search) from dimmed editor wakes chrome and focuses search.
    rt.update_if(|s, tx| {
        s.focus_editor(tx);
        true
    });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("g".into()), mods: Mods::default() });
    for _ in 0..85 {
        rt.frame(DT);
    }
    assert!(rt.state.chrome_receded());
    rt.update_if(|s, tx| {
        s.open_search(tx);
        true
    });
    rt.frame(DT);
    assert!(!rt.state.chrome_receded(), "open_search wakes receded chrome");
    assert_eq!(focused(&rt).as_deref(), Some("search"), "search takes focus even when sidebar was receded");
    assert!(op_of(&rt, "sidebar") > 0.99);

    // 6. Reduced motion swaps opacity cleanly in a single frame with zero fade lag.
    rt.set_system_reduced_motion(true);
    rt.update_if(|s, tx| {
        s.focus_editor(tx);
        true
    });
    settle(&mut rt);
    rt.pointer_move(640.0, 400.0);
    rt.frame(DT);
    rt.key(KeyEvent { key: Key::Text("e".into()), mods: Mods::default() });
    // Advance just past 800 ms (50 frames @ 16.67 ms = 833 ms) — opacity must already be exact 0.0, not mid-fade.
    for _ in 0..50 {
        rt.frame(DT);
    }
    assert!(rt.state.chrome_receded());
    assert_eq!(op_of(&rt, "titlebar"), 0.0, "reduced motion dims to 0.0 immediately with zero fade lag");
    // Deliberate pointer move > 12 px wakes to exact 1.0 on the very next frame.
    rt.pointer_move(660.0, 400.0);
    rt.frame(DT);
    assert!(!rt.state.chrome_receded());
    assert_eq!(op_of(&rt, "titlebar"), 1.0, "reduced motion wakes to 1.0 immediately with zero fade lag");
    rt.set_system_reduced_motion(false);

    // 7. Settings -> Appearance toggle disables chrome recession cleanly.
    rt.update_if(|s, tx| {
        s.open_settings(tx);
        tx.scroll_into_view_in("set-scroll", "quiet-typing-switch");
        true
    });
    settle(&mut rt);
    let sw = rect_of(&rt, "quiet-typing-switch");
    rt.pointer_move(sw[0] + sw[2] / 2.0, sw[1] + sw[3] / 2.0);
    rt.pointer_down(sw[0] + sw[2] / 2.0, sw[1] + sw[3] / 2.0);
    rt.pointer_up(sw[0] + sw[2] / 2.0, sw[1] + sw[3] / 2.0);
    settle(&mut rt);
    assert!(!rt.state.settings().quiet_while_typing, "Settings -> Appearance switch toggles quiet_while_typing off");
    rt.update_if(|s, tx| {
        s.close_layer(tx);
        s.focus_editor(tx);
        true
    });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("f".into()), mods: Mods::default() });
    for _ in 0..85 {
        rt.frame(DT);
    }
    assert!(!rt.state.chrome_receded(), "disabled toggle never dims chrome");
    assert!(op_of(&rt, "titlebar") > 0.99 && op_of(&rt, "toolbar") > 0.99);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn board_tag_picker_multiselect_tab_complete_split_sections_and_apply() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-board-tag-picker-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let board_md = concat!(
        "---\n",
        "kanban-plugin: list\n",
        "---\n\n",
        "# Sprint\n\n",
        "## Todo\n\n",
        "- [ ] Ship tag picker #ui\n",
        "- [ ] Another card #polish\n",
    );
    let other_md = "# Other note\n\nSome text #vaultonly #archive\n";
    let mut rt = vault(&dir, &[("Board.md", board_md), ("Other.md", other_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    rt.update_if(|s, tx| {
        crate::commands::show(Mode::Board)(s, tx);
        true
    });
    settle(&mut rt);

    // Press `t` to open tag multiselect on the selected first card ("Ship tag picker #ui").
    rt.key(KeyEvent { key: Key::Text("t".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.state.layer_is(crate::layer::Kind::TagPicker), "t opens TagPicker layer");
    let els = rt.elements();
    let card = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("tag-picker-card")).expect("tag-picker-card");
    let head = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("tag-picker-head")).expect("tag-picker-head");
    let board_sec = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("tag-sec-board")).expect("shows Board section");
    let all_sec = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("tag-sec-all")).expect("shows All notes section");
    let foot = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("tag-picker-foot")).expect("tag-picker-foot");
    assert!(
        board_sec.rect[1] >= head.rect[1] + head.rect[3] - 1.0 && foot.rect[1] >= all_sec.rect[1] + all_sec.rect[3] - 1.0,
        "tag picker sections must stack vertically inside dialog: head={:?} board={:?} all={:?} foot={:?}",
        head.rect,
        board_sec.rect,
        all_sec.rect,
        foot.rect
    );
    assert!(
        board_sec.rect[0] >= card.rect[0] && board_sec.rect[0] + board_sec.rect[2] <= card.rect[0] + card.rect[2] + 1.0,
        "tag picker rows must stay horizontally inside dialog card: card={:?} board={:?}",
        card.rect,
        board_sec.rect
    );
    assert_eq!(rt.state.tag_picker().unwrap().selected, vec!["ui"]);

    // Type "va", press Tab to autocomplete "vaultonly", press Enter to add it in the same pass.
    for ch in ["v", "a"] {
        rt.key(KeyEvent { key: Key::Text(ch.into()), mods: Mods::default() });
    }
    settle(&mut rt);
    send_key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(rt.state.tag_picker().unwrap().q.text, "vaultonly", "Tab completes highlighted tag");
    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.layer_is(crate::layer::Kind::TagPicker), "Enter on non-empty query keeps modal open for multi-add");
    assert!(rt.state.tag_picker().unwrap().q.text.is_empty(), "query clears after adding tag");
    assert_eq!(rt.state.tag_picker().unwrap().selected, vec!["ui", "vaultonly"]);

    // Add a brand-new tag in the exact same pass.
    for ch in ["n", "e", "w", "t", "a", "g"] {
        rt.key(KeyEvent { key: Key::Text(ch.into()), mods: Mods::default() });
    }
    settle(&mut rt);
    send_key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.tag_picker().unwrap().selected, vec!["ui", "vaultonly", "newtag"]);

    // Empty Enter applies all tags in one undo step and closes.
    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(!rt.state.layer_is(crate::layer::Kind::TagPicker), "Enter on empty query applies and closes");
    assert!(
        rt.state.active_text().contains("- [ ] Ship tag picker #ui #vaultonly #newtag"),
        "card updated with all newly added tags:\n{}",
        rt.state.active_text()
    );

    // One undo reverts all tags added in that pass.
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });
    assert!(
        rt.state.active_text().contains("- [ ] Ship tag picker #ui\n"),
        "single Ctrl+Z reverts the entire multi-tag edit:\n{}",
        rt.state.active_text()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn board_multi_select_cards_and_columns_keyboard_stack_drag_and_batch_actions() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-board-multiselect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let board_md = concat!(
        "---\n",
        "kanban-plugin: list\n",
        "---\n\n",
        "# Sprint\n\n",
        "## Todo\n\n",
        "- [ ] Card A\n",
        "  - [ ] Sub A1\n",
        "- [ ] Card B\n",
        "  - [ ] Sub B1\n",
        "- [ ] Card C\n\n",
        "## Doing\n\n",
        "- [ ] Active D\n\n",
        "## Done\n\n",
        "- [x] Shipped E\n",
    );
    let mut rt = vault(&dir, &[("Board.md", board_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    let has_key = |rt: &rune::Runtime<crate::app::App>, key: &str| {
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
    };
    let (todo_id, doing_id, card_a_id, card_b_id, card_c_id) = {
        let mut ids = (0u64, 0u64, 0u64, 0u64, 0u64);
        rt.update_if(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            let t = s.map_tree();
            let b = crate::board::build(&t);
            ids = (
                b.columns[0].key_id(&t),
                b.columns[1].key_id(&t),
                t.nodes[b.columns[0].cards[0].node].id,
                t.nodes[b.columns[0].cards[1].node].id,
                t.nodes[b.columns[0].cards[2].node].id,
            );
            true
        });
        settle(&mut rt);
        ids
    };

    // 1. Shift+Down marks BOTH outgoing (Card A) and incoming (Card B); second Shift+Down adds
    // Card C; Shift+Up contracts back to {Card A, Card B}.
    send_key(&mut rt, Key::Down, Mods { shift: true, ..Default::default() });
    assert!(has_key(&rt, "board-multi-bar"), "multi-selection shows floating batch action bar");
    assert!(
        has_key(&rt, &format!("board-multi-sel:{card_a_id}")),
        "outgoing card wears board-multi-sel mark"
    );
    assert!(
        has_key(&rt, &format!("board-multi-sel:{card_b_id}")),
        "incoming focused card ALSO wears board-multi-sel mark"
    );
    send_key(&mut rt, Key::Down, Mods { shift: true, ..Default::default() });
    assert!(has_key(&rt, &format!("board-multi-sel:{card_c_id}")), "Shift+Down adds Card C");
    send_key(&mut rt, Key::Up, Mods { shift: true, ..Default::default() });
    assert!(
        has_key(&rt, &format!("board-multi-sel:{card_a_id}"))
            && has_key(&rt, &format!("board-multi-sel:{card_b_id}"))
            && !has_key(&rt, &format!("board-multi-sel:{card_c_id}")),
        "Shift+Up contracts cleanly back to Card A and Card B"
    );

    // 1b. Preview (Space) and Edit (Enter/e/F2) are single-item only when 2+ cards are selected.
    rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet), "Space refused when 2+ cards selected");
    assert_eq!(rt.state.reader.toast.as_ref().map(|t| t.0.as_str()), Some("Preview works on a single item"));
    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet), "Enter refused when 2+ cards selected");
    assert_eq!(rt.state.reader.toast.as_ref().map(|t| t.0.as_str()), Some("Edit works on a single item"));
    rt.key(KeyEvent { key: Key::Text("e".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet), "e refused when 2+ cards selected");
    send_key(&mut rt, Key::Function(2), Mods::default());
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet), "F2 refused when 2+ cards selected");

    // 1c. Batch subtask unfold (`]` / `[` / `f`) on Card A + Card B does not hijack keyboard focus.
    assert_eq!(rt.state.board_selected(), Some(card_b_id));
    rt.key(KeyEvent { key: Key::Text("]".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.state.board_is_expanded(card_a_id) && rt.state.board_is_expanded(card_b_id),
        "] unfolds subtasks on all selected cards"
    );
    assert_eq!(rt.state.board_selected(), Some(card_b_id), "batch card unfold keeps keyboard focus");
    rt.key(KeyEvent { key: Key::Text("[".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        !rt.state.board_is_expanded(card_a_id) && !rt.state.board_is_expanded(card_b_id),
        "[ folds subtasks on all selected cards"
    );

    // 1d. Batch Alt+Down moves Card A + Card B together past Card C in one undo step.
    send_key(&mut rt, Key::Down, Mods { alt: true, ..Default::default() });
    let after_v = rt.state.active_text().to_string();
    assert!(
        after_v.find("- [ ] Card C").unwrap() < after_v.find("- [ ] Card A").unwrap()
            && after_v.find("- [ ] Card A").unwrap() < after_v.find("- [ ] Card B").unwrap(),
        "Alt+Down moves selected card block past Card C:\n{after_v}"
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // 1e. Batch `M` move-to-column moves BOTH Card A and Card B into Doing in one undo step,
    // clears multi-selection, and leaves keyboard outline on Card C in Todo (never focusing Doing).
    rt.key(KeyEvent { key: Key::Text("M".into()), mods: Mods { shift: true, ..Default::default() } });
    settle(&mut rt);
    assert!(has_key(&rt, "board-move-menu"), "M opens board-move-menu for multi-selected cards");
    rt.key(KeyEvent { key: Key::Text("1".into()), mods: Mods::default() });
    settle(&mut rt);
    let after_m = rt.state.active_text().to_string();
    let doing_sec_m = &after_m[after_m.find("## Doing").unwrap()..after_m.find("## Done").unwrap()];
    assert!(
        doing_sec_m.contains("- [ ] Card A") && doing_sec_m.contains("- [ ] Card B"),
        "M move-to-column moves all selected cards into Doing:\n{after_m}"
    );
    assert!(rt.state.board.multi_sel.is_empty(), "cross-column M clears multi-selection");
    assert!(!has_key(&rt, "board-multi-bar"), "multi-bar hides after cross-column M");
    assert_eq!(
        rt.state.board_selected(),
        Some(card_c_id),
        "outline moves to remaining Card C in source column instead of destination column"
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });
    // Re-select Card A + Card B for the remaining batch action checks.
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(card_a_id);
    });
    settle(&mut rt);
    send_key(&mut rt, Key::Down, Mods { shift: true, ..Default::default() });

    // 2. Batch tick (`x`) marks both Card A and Card B done in one undo step; Ctrl+Z reverts both.
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.state.active_text().contains("- [x] Card A") && rt.state.active_text().contains("- [x] Card B"),
        "x marks all selected cards done:\n{}",
        rt.state.active_text()
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });
    assert!(
        rt.state.active_text().contains("- [ ] Card A") && rt.state.active_text().contains("- [ ] Card B"),
        "single Ctrl+Z reverts batch tick"
    );

    // 3. Batch tag picker (`t`) adds `#batch` to both selected cards in one undo step.
    rt.key(KeyEvent { key: Key::Text("t".into()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.tag_picker().unwrap().targets.len(), 2, "t targets all selected cards");
    for ch in ["b", "a", "t", "c", "h"] {
        rt.key(KeyEvent { key: Key::Text(ch.into()), mods: Mods::default() });
    }
    send_key(&mut rt, Key::Enter, Mods::default());
    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(
        rt.state.active_text().contains("- [ ] Card A #batch") && rt.state.active_text().contains("- [ ] Card B #batch"),
        "tag picker applied #batch to both selected cards:\n{}",
        rt.state.active_text()
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // 4. Stacked mouse drag-and-drop: drag Card B (while Card A & B are selected) onto Doing column.
    let card_b_rect = {
        let b_id = rt.state.board_selected().unwrap();
        rect(&rt, &format!("board-card:{b_id}"))
    };
    let doing_rect = rect(&rt, &format!("board-col:{doing_id}"));
    let sx = card_b_rect[0] + card_b_rect[2] * 0.5;
    let sy = card_b_rect[1] + card_b_rect[3] * 0.5;
    let tx = doing_rect[0] + doing_rect[2] * 0.5;
    let ty = doing_rect[1] + doing_rect[3] * 0.85;
    rt.pointer_move(sx, sy);
    rt.pointer_down(sx, sy);
    rt.pointer_move(sx + 20.0, sy);
    settle(&mut rt);
    assert!(
        has_key(&rt, "board-drag-stack-badge"),
        "dragging multi-selected cards shows stacked deck badge (sel={:?}, multi={:?}, hold={:?})",
        rt.state.board_selected(),
        rt.state.board.multi_sel,
        rt.state.board.hold
    );
    rt.pointer_move(tx, ty);
    settle(&mut rt);
    rt.pointer_up(tx, ty);
    settle(&mut rt);
    let after_drop = rt.state.active_text().to_string();
    let doing_pos = after_drop.find("## Doing").unwrap();
    let done_pos = after_drop.find("## Done").unwrap();
    let doing_sec = &after_drop[doing_pos..done_pos];
    assert!(
        doing_sec.contains("- [ ] Card A") && doing_sec.contains("- [ ] Card B"),
        "dropping stacked drag moves both cards into Doing:\n{after_drop}"
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // 5. Multi-column selection: select Todo header + Shift+Right -> BOTH Todo & Doing wear
    // board-multi-sel:{id}; `[` folds BOTH columns.
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(todo_id);
    });
    settle(&mut rt);
    send_key(&mut rt, Key::Right, Mods { shift: true, ..Default::default() });
    assert!(
        has_key(&rt, &format!("board-multi-sel:{todo_id}")) && has_key(&rt, &format!("board-multi-sel:{doing_id}")),
        "Shift+Right on column header marks BOTH outgoing and incoming headers"
    );
    rt.key(KeyEvent { key: Key::Text("[".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.state.board_is_col_folded(todo_id) && rt.state.board_is_col_folded(doing_id),
        "[ with 2 columns selected folds BOTH columns together"
    );

    // From the first rail, Shift+Right across both rails in row order -> BOTH marked; `]`
    // unfolds BOTH.
    rt.update(|s, _| s.board_select(todo_id));
    settle(&mut rt);
    send_key(&mut rt, Key::Right, Mods { shift: true, ..Default::default() });
    assert!(
        has_key(&rt, &format!("board-multi-sel:{todo_id}")) && has_key(&rt, &format!("board-multi-sel:{doing_id}")),
        "Shift+Right across rails marks BOTH folded columns"
    );
    rt.key(KeyEvent { key: Key::Text("]".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        !rt.state.board_is_col_folded(todo_id) && !rt.state.board_is_col_folded(doing_id),
        "] with 2 folded columns selected unfolds BOTH columns together"
    );

    // 6. Multi-column rearrangement: select Todo + Doing and Alt+Right moves both after Done.
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(todo_id);
    });
    settle(&mut rt);
    send_key(&mut rt, Key::Right, Mods { shift: true, ..Default::default() });
    send_key(&mut rt, Key::Right, Mods { alt: true, ..Default::default() });
    let after_col_move = rt.state.active_text().to_string();
    assert!(
        after_col_move.find("## Done").unwrap() < after_col_move.find("## Todo").unwrap()
            && after_col_move.find("## Todo").unwrap() < after_col_move.find("## Doing").unwrap(),
        "Alt+Right moves both selected columns past Done preserving order:\n{after_col_move}"
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // 7. Canonical Focus vs Selection mouse gestures: Ctrl+Click, Shift+Click, Ctrl+Shift+Click,
    // Ctrl+Shift+Space, and detached batch ops.
    let (card_a_id, card_b_id, card_c_id, active_d_id) = {
        let (t, b) = rt.state.board_model();
        (
            t.nodes[b.columns[0].cards[0].node].id,
            t.nodes[b.columns[0].cards[1].node].id,
            t.nodes[b.columns[0].cards[2].node].id,
            t.nodes[b.columns[1].cards[0].node].id,
        )
    };
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(card_a_id);
    });
    settle(&mut rt);

    // 7a. Ctrl+Shift+Space visibly toggles focused Card A on and off.
    send_key(&mut rt, Key::Text(" ".into()), Mods { ctrl: true, cmd: true, shift: true, ..Default::default() });
    assert!(has_key(&rt, &format!("board-multi-sel:{card_a_id}")), "Ctrl+Shift+Space marks focused card");
    assert!(has_key(&rt, "board-multi-bar"), "1 selected card shows board-multi-bar");
    send_key(&mut rt, Key::Text(" ".into()), Mods { ctrl: true, cmd: true, shift: true, ..Default::default() });
    assert!(!has_key(&rt, &format!("board-multi-sel:{card_a_id}")), "second Ctrl+Shift+Space unmarks card");
    assert!(!has_key(&rt, "board-multi-bar"), "clearing last item hides board-multi-bar");

    // 7b. Ctrl+Click Card C from focus on Card A: toggles ONLY Card C WITHOUT moving focus and
    // WITHOUT silently including Card A!
    let card_c_rect = rect(&rt, &format!("board-card:{card_c_id}"));
    let cx = card_c_rect[0] + card_c_rect[2] * 0.5;
    let cy = card_c_rect[1] + card_c_rect[3] * 0.5;
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { ctrl: true, cmd: true, ..Default::default() }));
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    settle(&mut rt);
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet), "Ctrl+Click does not open card sheet");
    assert_eq!(rt.state.board_selected(), Some(card_a_id), "Ctrl+Click does NOT move keyboard focus");
    assert!(
        has_key(&rt, &format!("board-multi-sel:{card_c_id}")) && !has_key(&rt, &format!("board-multi-sel:{card_a_id}")),
        "Ctrl+Click marks ONLY clicked card, NOT unfocused outline card"
    );
    {
        let (t, b) = rt.state.board_model();
        let sel = rt.state.board_selected_cards(&t, &b);
        assert_eq!(sel.len(), 1, "only Card C is in explicit selection");
        assert_eq!(t.nodes[sel[0]].id, card_c_id);
    }
    // Detached `x` toggles ONLY Card C, NOT focused Card A!
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.state.active_text().contains("- [ ] Card A") && rt.state.active_text().contains("- [x] Card C"),
        "x operates on detached Ctrl+Click selection (Card C), not unrelated focus (Card A):\n{}",
        rt.state.active_text()
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // 7c. Shift+Click Card C from Card A replaces selection with {A, B, C} and moves focus to C.
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(card_a_id);
    });
    settle(&mut rt);
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: true, ..Default::default() }));
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    settle(&mut rt);
    assert_eq!(rt.state.board_selected(), Some(card_c_id), "Shift+Click moves focus to clicked card");
    assert!(
        has_key(&rt, &format!("board-multi-sel:{card_a_id}"))
            && has_key(&rt, &format!("board-multi-sel:{card_b_id}"))
            && has_key(&rt, &format!("board-multi-sel:{card_c_id}")),
        "Shift+Click marks entire range including both anchor and target"
    );
    {
        let (t, b) = rt.state.board_model();
        assert_eq!(rt.state.board_selected_cards(&t, &b).len(), 3, "Shift+Click range-selects Card A..=Card C");
    }

    // 7d. Ctrl+Shift+Click adds range without clearing existing items and without moving focus.
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(active_d_id);
    });
    settle(&mut rt);
    let card_a_rect = rect(&rt, &format!("board-card:{card_a_id}"));
    let ax = card_a_rect[0] + card_a_rect[2] * 0.5;
    let ay = card_a_rect[1] + card_a_rect[3] * 0.5;
    let active_d_rect = rect(&rt, &format!("board-card:{active_d_id}"));
    let dx = active_d_rect[0] + active_d_rect[2] * 0.5;
    let dy = active_d_rect[1] + active_d_rect[3] * 0.5;
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { ctrl: true, cmd: true, ..Default::default() }));
    rt.pointer_move(dx, dy);
    rt.pointer_down(dx, dy);
    rt.pointer_up(dx, dy);
    settle(&mut rt);
    rt.pointer_move(ax, ay);
    rt.pointer_down(ax, ay);
    rt.pointer_up(ax, ay);
    settle(&mut rt);
    // Now multi_sel = {Active D, Card A}, anchor = Card A, focus still Active D.
    // Ctrl+Shift+Click Card C adds Card A..=Card C keeping Active D and keeping focus on Active D.
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { ctrl: true, cmd: true, shift: true, ..Default::default() }));
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    settle(&mut rt);
    assert_eq!(rt.state.board_selected(), Some(active_d_id), "Ctrl+Shift+Click does NOT move keyboard focus");
    {
        let (t, b) = rt.state.board_model();
        assert_eq!(rt.state.board_selected_cards(&t, &b).len(), 4, "Ctrl+Shift+Click adds A..=C preserving Active D");
    }
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));

    // 7e. Right-click card menu on a card in multi_sel deletes all selected cards without losing selection.
    rt.update(|s, tx| s.board_card_menu(card_a_id, Some((100.0, 100.0)), tx));
    settle(&mut rt);
    assert_eq!(rt.state.board_selected(), Some(active_d_id), "right-click on multi-selected card preserves focus");
    let del_r = rect(&rt, "menu-board-delete");
    rt.pointer_move(del_r[0] + del_r[2] * 0.5, del_r[1] + del_r[3] * 0.5);
    rt.pointer_down(del_r[0] + del_r[2] * 0.5, del_r[1] + del_r[3] * 0.5);
    rt.pointer_up(del_r[0] + del_r[2] * 0.5, del_r[1] + del_r[3] * 0.5);
    settle(&mut rt);
    let after_ctx_del = rt.state.active_text().to_string();
    assert!(
        !after_ctx_del.contains("Card A")
            && !after_ctx_del.contains("Card B")
            && !after_ctx_del.contains("Card C")
            && !after_ctx_del.contains("Active D"),
        "right-click Delete removes all 4 multi-selected cards:\n{after_ctx_del}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn board_move_card_to_column_keeps_outline_in_source_column() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-board-move-focus-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let board_md = concat!(
        "---\n",
        "kanban-plugin: board\n",
        "---\n\n",
        "# Sprint\n\n",
        "## Todo\n\n",
        "- [ ] Card A\n",
        "  - [ ] Sub A1\n",
        "- [ ] Card B\n",
        "- [ ] Card C\n\n",
        "## Doing\n\n",
        "- [ ] Active D\n\n",
        "## Done\n\n",
        "- [x] Shipped E\n",
    );
    let mut rt = vault(&dir, &[("Board.md", board_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    let selected_label = |rt: &rune::Runtime<crate::app::App>| -> Option<String> {
        let t = rt.state.map_tree();
        rt.state.board_selected_index(&t).map(|i| t.nodes[i].label.clone())
    };
    let selected_col_label = |rt: &rune::Runtime<crate::app::App>| -> Option<String> {
        let (t, b) = rt.state.board_model();
        let i = rt.state.board_selected_index(&t)?;
        let ci = b.find_column(i).or_else(|| b.find_card_column(i))?;
        Some(t.nodes[b.columns[ci].heading].label.clone())
    };

    rt.update_if(|s, tx| {
        crate::commands::show(Mode::Board)(s, tx);
        true
    });
    settle(&mut rt);

    // Unfold Card A so we also verify moving a parent card with unfolded subtasks never focuses its own moved subtask.
    rt.key(KeyEvent { key: Key::Text("]".into()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(selected_label(&rt).as_deref(), Some("Card A"));

    // (a) Alt+Right on first card [A (unfolded Sub A1), B, C] -> outline moves to B in Todo.
    send_key(&mut rt, Key::Right, Mods { alt: true, ..Default::default() });
    assert_eq!(selected_label(&rt).as_deref(), Some("Card B"), "outline advances to next card B in source column");
    assert_eq!(selected_col_label(&rt).as_deref(), Some("Todo"), "outline stays in Todo, not Doing");

    // (b) Alt+Right on last card C of [B, C] -> outline falls back to B in Todo.
    send_key(&mut rt, Key::Down, Mods::default());
    assert_eq!(selected_label(&rt).as_deref(), Some("Card C"));
    send_key(&mut rt, Key::Right, Mods { alt: true, ..Default::default() });
    assert_eq!(selected_label(&rt).as_deref(), Some("Card B"), "moving last card C moves outline to previous card B");
    assert_eq!(selected_col_label(&rt).as_deref(), Some("Todo"), "outline stays in Todo");

    // (c) Alt+Right on sole remaining card [B] -> outline moves to source column header (Todo).
    send_key(&mut rt, Key::Right, Mods { alt: true, ..Default::default() });
    assert_eq!(selected_label(&rt).as_deref(), Some("Todo"), "emptying column moves outline to source column header");
    assert_eq!(selected_col_label(&rt).as_deref(), Some("Todo"), "outline stays on Todo header");

    // Undo all three moves to restore [A, B, C] in Todo.
    for _ in 0..3 {
        send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });
    }
    let (card_a_id, card_b_id, todo_id) = {
        let (t, b) = rt.state.board_model();
        (
            t.nodes[b.columns[0].cards[0].node].id,
            t.nodes[b.columns[0].cards[1].node].id,
            b.columns[0].key_id(&t),
        )
    };

    // (d) M quick-move picker moves single card to Done and moves outline to next remaining card in Todo (or header when empty).
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(card_a_id);
    });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("M".into()), mods: Mods { shift: true, ..Default::default() } });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("2".into()), mods: Mods::default() }); // Done
    settle(&mut rt);
    assert_eq!(selected_label(&rt).as_deref(), Some("Card B"), "M moves outline to next remaining card Card B in Todo");
    assert_eq!(selected_col_label(&rt).as_deref(), Some("Todo"), "M never focuses destination column Done");

    // Move remaining single card from Doing using M -> Doing becomes empty -> outline moves to Doing header.
    let active_d_id = {
        let (t, b) = rt.state.board_model();
        t.nodes[b.columns[1].cards[0].node].id
    };
    rt.update(|s, _| s.board_select(active_d_id));
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("M".into()), mods: Mods { shift: true, ..Default::default() } });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("2".into()), mods: Mods::default() }); // Done
    settle(&mut rt);
    assert_eq!(selected_label(&rt).as_deref(), Some("Doing"), "M emptying Doing moves outline to Doing header");

    // Undo the two M moves to restore [A, B, C] in Todo.
    for _ in 0..2 {
        send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });
    }

    // (e) Multi-selected cards moved with Alt+Right clear multi_sel and move outline to next remaining card (or header when all moved).
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(card_a_id);
    });
    settle(&mut rt);
    // Fold Card A so Shift+Down steps directly across top-level [Card A, Card B, Card C].
    rt.key(KeyEvent { key: Key::Text("[".into()), mods: Mods::default() });
    settle(&mut rt);
    send_key(&mut rt, Key::Down, Mods { shift: true, ..Default::default() }); // select A, B
    send_key(&mut rt, Key::Right, Mods { alt: true, ..Default::default() });
    assert!(rt.state.board.multi_sel.is_empty(), "Alt+Right multi-move clears multi_sel");
    assert_eq!(selected_label(&rt).as_deref(), Some("Card C"), "Alt+Right multi-move moves outline to remaining Card C");
    assert_eq!(selected_col_label(&rt).as_deref(), Some("Todo"));
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // Multi-select all 3 cards in Todo and move via M -> clears multi_sel and moves outline to Todo header.
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(card_a_id);
    });
    settle(&mut rt);
    send_key(&mut rt, Key::Down, Mods { shift: true, ..Default::default() });
    send_key(&mut rt, Key::Down, Mods { shift: true, ..Default::default() });
    rt.key(KeyEvent { key: Key::Text("M".into()), mods: Mods { shift: true, ..Default::default() } });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("1".into()), mods: Mods::default() }); // Doing
    settle(&mut rt);
    assert!(rt.state.board.multi_sel.is_empty(), "M multi-move clears multi_sel");
    assert_eq!(selected_label(&rt).as_deref(), Some("Todo"), "M emptying Todo moves outline to Todo header");
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // (f) Alt+Up/Alt+Down within same column and Alt+Right on column header still follow the moved item.
    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(card_b_id);
    });
    settle(&mut rt);
    send_key(&mut rt, Key::Down, Mods { alt: true, ..Default::default() });
    assert_eq!(selected_label(&rt).as_deref(), Some("Card B"), "Alt+Down keeps outline on moved Card B");
    send_key(&mut rt, Key::Up, Mods { alt: true, ..Default::default() });
    assert_eq!(selected_label(&rt).as_deref(), Some("Card B"), "Alt+Up keeps outline on moved Card B");

    rt.update(|s, _| {
        s.board_clear_multi();
        s.board_select(todo_id);
    });
    settle(&mut rt);
    send_key(&mut rt, Key::Right, Mods { alt: true, ..Default::default() });
    assert_eq!(selected_label(&rt).as_deref(), Some("Todo"), "Alt+Right on column header keeps outline on moved Todo column");
    let after_col = rt.state.active_text().to_string();
    assert!(
        after_col.find("## Doing").unwrap() < after_col.find("## Todo").unwrap(),
        "Todo column moved past Doing:\n{after_col}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn map_multi_select_keyboard_marquee_and_group_delete() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-map-multiselect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let map_md = concat!(
        "---\n",
        "markmap:\n",
        "  layout: right\n",
        "---\n\n",
        "# Root\n\n",
        "## Alpha\n\n",
        "- [ ] First task\n",
        "- [ ] Second task\n",
        "- [ ] Third task\n\n",
        "## Beta\n\n",
        "- [ ] Fourth task\n",
    );
    let mut rt = vault(&dir, &[("Map.md", map_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    let has_key = |rt: &rune::Runtime<crate::app::App>, key: &str| {
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
    };
    rt.update_if(|s, tx| {
        s.open_file("Map.md", None, tx);
        s.show_mode(Mode::Map, tx);
        true
    });
    settle(&mut rt);

    // 1. Shift+Down from First task to Second task marks BOTH outgoing and incoming nodes.
    send_key(&mut rt, Key::Right, Mods::default());
    send_key(&mut rt, Key::Right, Mods::default());
    let (first_id, second_id, third_id, alpha_id, beta_id) = {
        let t = rt.state.map_tree();
        (
            t.nodes.iter().find(|n| n.label == "First task").unwrap().id,
            t.nodes.iter().find(|n| n.label == "Second task").unwrap().id,
            t.nodes.iter().find(|n| n.label == "Third task").unwrap().id,
            t.nodes.iter().find(|n| n.label == "Alpha").unwrap().id,
            t.nodes.iter().find(|n| n.label == "Beta").unwrap().id,
        )
    };
    send_key(&mut rt, Key::Down, Mods { shift: true, ..Default::default() });
    assert!(has_key(&rt, "map-multi-bar"), "Map multi-selection shows floating map-multi-bar");
    assert!(
        has_key(&rt, &format!("map-multi-sel:{first_id}")) && has_key(&rt, &format!("map-multi-sel:{second_id}")),
        "Shift+Down marks BOTH outgoing First task and incoming Second task"
    );
    let t = rt.state.map_tree();
    assert_eq!(rt.state.map_selected_group(&t).len(), 2, "Shift+Down selects 2 sibling map nodes");

    // 1b. Preview (Space) and Edit (e/F2/E) refused with toast when 2+ nodes are selected.
    rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(!rt.state.layer_is(crate::layer::Kind::Sheet), "Map Space refused when 2+ nodes selected");
    assert_eq!(rt.state.reader.toast.as_ref().map(|t| t.0.as_str()), Some("Preview works on a single item"));
    rt.key(KeyEvent { key: Key::Text("e".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.state.map.inline.is_none(), "Map e refused when 2+ nodes selected");
    assert_eq!(rt.state.reader.toast.as_ref().map(|t| t.0.as_str()), Some("Edit works on a single item"));

    // 1c. Batch Alt+Down moves BOTH First task and Second task past Third task in one undo step.
    send_key(&mut rt, Key::Down, Mods { alt: true, ..Default::default() });
    let after_alt_down = rt.state.active_text().to_string();
    assert!(
        after_alt_down.find("- [ ] Third task").unwrap() < after_alt_down.find("- [ ] First task").unwrap()
            && after_alt_down.find("- [ ] First task").unwrap() < after_alt_down.find("- [ ] Second task").unwrap(),
        "Map Alt+Down moves both selected siblings past Third task:\n{after_alt_down}"
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // 1d. Batch `M` move-to-heading moves BOTH First task and Second task under Beta (# Root is 1, Beta is 2).
    rt.key(KeyEvent { key: Key::Text("M".into()), mods: Mods { shift: true, ..Default::default() } });
    settle(&mut rt);
    assert!(has_key(&rt, "map-move-menu"), "M opens map-move-menu for multi-selected nodes");
    rt.key(KeyEvent { key: Key::Text("2".into()), mods: Mods::default() });
    settle(&mut rt);
    let after_map_m = rt.state.active_text().to_string();
    let beta_sec_m = &after_map_m[after_map_m.find("## Beta").unwrap()..];
    assert!(
        beta_sec_m.contains("- [ ] First task") && beta_sec_m.contains("- [ ] Second task"),
        "Map M move-to-heading moves both selected nodes under Beta:\n{after_map_m}"
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // 1e. Batch fold (`[`/`]`) on Alpha + Beta folds and unfolds BOTH headings together.
    rt.update(|s, _| {
        s.map_clear_multi();
        if let Some(v) = s.map_view_mut() {
            v.selected = alpha_id;
            v.multi_sel.insert(alpha_id);
            v.multi_sel.insert(beta_id);
        }
    });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("[".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.state.map_view().unwrap().folds.whole(alpha_id) && rt.state.map_view().unwrap().folds.whole(beta_id),
        "Map [ folds both selected headings together"
    );
    rt.key(KeyEvent { key: Key::Text("]".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        !rt.state.map_view().unwrap().folds.whole(alpha_id) && !rt.state.map_view().unwrap().folds.whole(beta_id),
        "Map ] unfolds both selected headings together"
    );

    // 2. Batch Delete removes both nodes in one undo step; Ctrl+Z restores both.
    rt.update(|s, _| {
        s.map_clear_multi();
        if let Some(v) = s.map_view_mut() {
            v.selected = first_id;
        }
    });
    settle(&mut rt);
    send_key(&mut rt, Key::Down, Mods { shift: true, ..Default::default() });
    send_key(&mut rt, Key::Delete, Mods::default());
    assert!(
        !rt.state.active_text().contains("- [ ] First task")
            && !rt.state.active_text().contains("- [ ] Second task")
            && rt.state.active_text().contains("- [ ] Third task"),
        "Delete removes both selected map nodes:\n{}",
        rt.state.active_text()
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });
    assert!(
        rt.state.active_text().contains("- [ ] First task") && rt.state.active_text().contains("- [ ] Second task"),
        "single Ctrl+Z restores both deleted map nodes"
    );

    // 3. Esc clears multi-selection before leaving Map mode.
    send_key(&mut rt, Key::Down, Mods { shift: true, ..Default::default() });
    assert!(rt.state.map_selected_group(&rt.state.map_tree()).len() >= 2);
    send_key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.mode, Mode::Map, "Esc stays in Map mode when clearing multi-selection");
    assert_eq!(rt.state.map_selected_group(&rt.state.map_tree()).len(), 1, "Esc clears map multi-selection");

    // 3b. Ctrl+Shift+Space visibly toggles focused node on and off.
    let focused_before_toggle = rt.state.map_view().unwrap().selected;
    send_key(&mut rt, Key::Text(" ".into()), Mods { ctrl: true, cmd: true, shift: true, ..Default::default() });
    assert!(has_key(&rt, &format!("map-multi-sel:{focused_before_toggle}")), "Map Ctrl+Shift+Space marks focused node");
    assert!(has_key(&rt, "map-multi-bar"), "1 selected map node shows map-multi-bar");
    send_key(&mut rt, Key::Text(" ".into()), Mods { ctrl: true, cmd: true, shift: true, ..Default::default() });
    assert!(!has_key(&rt, &format!("map-multi-sel:{focused_before_toggle}")), "second Map Ctrl+Shift+Space unmarks node");
    assert!(!has_key(&rt, "map-multi-bar"), "clearing last map node hides map-multi-bar");

    // 3c. Ctrl+Click Third task from focus on Second task toggles ONLY Third task without moving
    // focus and without silently adding Second task; `x` toggles ONLY Third task!
    let (one_key, two_key, three_key, four_key, beta_key, fourth_id) = {
        let t = rt.state.map_tree();
        let one = t.nodes.iter().find(|n| n.label == "First task").unwrap();
        let two = t.nodes.iter().find(|n| n.label == "Second task").unwrap();
        let three = t.nodes.iter().find(|n| n.label == "Third task").unwrap();
        let four = t.nodes.iter().find(|n| n.label == "Fourth task").unwrap();
        let beta = t.nodes.iter().find(|n| n.label == "Beta").unwrap();
        (
            format!("map-node:{}", one.own.start + 1),
            format!("map-node:{}", two.own.start + 1),
            format!("map-node:{}", three.own.start + 1),
            format!("map-node:{}", four.own.start + 1),
            format!("map-node:{}", beta.own.start + 1),
            four.id,
        )
    };
    let before_ctrl_click = rt.state.map_view().unwrap().selected;
    let r_three = rect(&rt, &three_key);
    let tx3 = r_three[0] + 38.0;
    let ty3 = r_three[1] + r_three[3] * 0.5;
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { ctrl: true, cmd: true, ..Default::default() }));
    rt.pointer_move(tx3, ty3);
    rt.pointer_down(tx3, ty3);
    rt.pointer_up(tx3, ty3);
    settle(&mut rt);
    assert_eq!(rt.state.map_view().unwrap().selected, before_ctrl_click, "Map Ctrl+Click does NOT move keyboard focus");
    assert!(
        has_key(&rt, &format!("map-multi-sel:{third_id}")) && !has_key(&rt, &format!("map-multi-sel:{before_ctrl_click}")),
        "Map Ctrl+Click marks ONLY clicked node"
    );
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::default() });
    settle(&mut rt);
    assert!(
        rt.state.active_text().contains("- [ ] First task")
            && rt.state.active_text().contains("- [ ] Second task")
            && rt.state.active_text().contains("- [x] Third task"),
        "Map x toggles detached Ctrl+Click node only:\n{}",
        rt.state.active_text()
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });

    // 3d. Shift+Click (replace + move focus) and Ctrl+Shift+Click (additive without moving focus).
    rt.update(|s, _| {
        s.map_clear_multi();
        if let Some(v) = s.map_view_mut() {
            v.selected = first_id;
        }
    });
    settle(&mut rt);
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: true, ..Default::default() }));
    rt.pointer_move(tx3, ty3);
    rt.pointer_down(tx3, ty3);
    rt.pointer_up(tx3, ty3);
    settle(&mut rt);
    assert_eq!(rt.state.map_view().unwrap().selected, third_id, "Map Shift+Click moves focus to clicked node");
    assert_eq!(rt.state.map_selected_group(&rt.state.map_tree()).len(), 3, "Map Shift+Click selects sibling range First..=Third");

    let r_four = rect(&rt, &four_key);
    let tx4 = r_four[0] + 38.0;
    let ty4 = r_four[1] + r_four[3] * 0.5;
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { ctrl: true, cmd: true, shift: true, ..Default::default() }));
    rt.pointer_move(tx4, ty4);
    rt.pointer_down(tx4, ty4);
    rt.pointer_up(tx4, ty4);
    settle(&mut rt);
    assert_eq!(rt.state.map_view().unwrap().selected, third_id, "Map Ctrl+Shift+Click does NOT move focus");
    assert!(
        has_key(&rt, &format!("map-multi-sel:{fourth_id}"))
            && rt.state.map_selected_group(&rt.state.map_tree()).len() == 4,
        "Map Ctrl+Shift+Click adds Fourth task preserving existing selection"
    );
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    send_key(&mut rt, Key::Escape, Mods::default());

    // 4. Shift+Drag marquee area selection on empty canvas selects First task + Second task.
    let r_one = rect(&rt, &one_key);
    let r_two = rect(&rt, &two_key);
    let r_beta = rect(&rt, &beta_key);
    let mx0 = r_one[0] - 12.0;
    let my0 = r_one[1] - 12.0;
    let mx1 = r_one[0].max(r_two[0]) + r_one[2].max(r_two[2]) + 12.0;
    let my1 = r_two[1] + r_two[3] + 6.0;
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: true, ..Default::default() }));
    rt.pointer_move(mx0, my0);
    rt.pointer_down(mx0, my0);
    rt.pointer_move(mx1, my1);
    settle(&mut rt);
    assert!(has_key(&rt, "map-marquee"), "Shift+Drag renders live map-marquee selection box");
    rt.pointer_up(mx1, my1);
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    settle(&mut rt);
    {
        let t = rt.state.map_tree();
        let grp = rt.state.map_selected_group(&t);
        let labels: Vec<&str> = grp.iter().map(|&i| t.nodes[i].label.as_str()).collect();
        assert!(
            labels.contains(&"First task") && labels.contains(&"Second task"),
            "Shift+Drag marquee selected First task and Second task, got {labels:?}"
        );
    }

    // 5. Group drag-move: drag First task onto Beta; badge appears and both First + Second move under Beta.
    let ox = r_one[0] + 58.0;
    let oy = r_one[1] + r_one[3] * 0.5;
    let bx = r_beta[0] + r_beta[2] * 0.5;
    let by = r_beta[1] + r_beta[3] * 0.5;
    rt.pointer_move(ox, oy);
    rt.pointer_down(ox, oy);
    rt.pointer_move(ox + 20.0, oy + 20.0);
    settle(&mut rt);
    assert!(has_key(&rt, "map-drag-stack-badge"), "dragging multi-selected map nodes shows stack count badge");
    rt.pointer_move(bx, by);
    settle(&mut rt);
    rt.pointer_up(bx, by);
    settle(&mut rt);
    let after_move = rt.state.active_text().to_string();
    let beta_pos = after_move.find("## Beta").unwrap();
    let under_beta = &after_move[beta_pos..];
    assert!(
        under_beta.contains("- [ ] First task") && under_beta.contains("- [ ] Second task"),
        "group drag-move moved both First task and Second task under Beta:\n{after_move}"
    );
    send_key(&mut rt, Key::Command('z'), Mods { cmd: true, ..Default::default() });
    let after_undo = rt.state.active_text().to_string();
    let beta_pos = after_undo.find("## Beta").unwrap();
    assert!(
        !after_undo[beta_pos..].contains("- [ ] First task") && !after_undo[beta_pos..].contains("- [ ] Second task"),
        "single Ctrl+Z reverts group map drag-move:\n{after_undo}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Mode switch shortcuts (`p` Preview, `k` Board, `m` Map) are strictly one-directional, work
/// across non-typing stops (`preview-sec:*` and `board-columns` on a rail), and `Ctrl+Shift+K` is
/// unbound.
#[test]
fn mode_shortcuts_are_one_directional_across_stops_and_ctrl_shift_k_is_unbound() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-mode-shortcuts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let board_md = "\
---
kanban-plugin: board
---

# Sprint Board

## Todo

- [ ] First task

## Done

- [x] Finished task
";
    let mut rt = vault(&dir, &[("board.md", board_md)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);

    let ctrl_shift_k = Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), shift: true, ..Mods::default() };

    // (a) One-directional p, k, m across Preview, Map, and Board.
    rt.update(|s, tx| {
        crate::commands::show(Mode::Preview)(s, tx);
        s.keys_to_note(tx);
    });
    settle(&mut rt);
    assert_eq!(rt.state.mode, Mode::Preview);

    send_key(&mut rt, Key::Text("p".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Preview, "pressing p in Preview stays in Preview");
    send_key(&mut rt, Key::Text("k".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Board, "pressing k in Preview switches to Board");
    send_key(&mut rt, Key::Text("k".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Board, "pressing k twice stays in Board");
    send_key(&mut rt, Key::Text("m".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Map, "pressing m in Board switches to Map");
    send_key(&mut rt, Key::Text("m".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Map, "pressing m twice stays in Map");
    send_key(&mut rt, Key::Text("k".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Board, "pressing k in Map switches to Board");
    send_key(&mut rt, Key::Text("p".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Preview, "pressing p in Board switches to Preview");
    send_key(&mut rt, Key::Text("m".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Map, "pressing m in Preview switches to Map");
    send_key(&mut rt, Key::Text("p".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Preview, "pressing p in Map switches to Preview");
    send_key(&mut rt, Key::Text("p".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Preview, "pressing p twice stays in Preview");

    // (b) p, k, m work while focus is on `preview-sec:*`.
    let sec_key = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|k| k.starts_with("preview-sec:"))
        .expect("preview section stop");
    rt.update({
        let sec_key = sec_key.clone();
        move |_, tx| tx.focus(sec_key, true)
    });
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some(sec_key.as_str()));
    send_key(&mut rt, Key::Text("p".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Preview, "p on preview-sec:* stays in Preview");
    send_key(&mut rt, Key::Text("k".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Board, "k on preview-sec:* switches to Board");

    rt.update(|s, tx| crate::commands::show(Mode::Preview)(s, tx));
    settle(&mut rt);
    rt.update({
        let sec_key = sec_key.clone();
        move |_, tx| tx.focus(sec_key, true)
    });
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some(sec_key.as_str()));
    send_key(&mut rt, Key::Text("m".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Map, "m on preview-sec:* switches to Map");

    // (b) p, k, m work while focus is on `board-columns` with a rail selected.
    let done_id = {
        let mut id = 0u64;
        rt.update_if(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            let (t, model) = s.board_model();
            id = model.columns[1].key_id(&t);
            true
        });
        settle(&mut rt);
        id
    };
    rt.update(|s, tx| {
        s.board_select(done_id);
        s.board_toggle_fold_column(done_id, tx);
    });
    settle(&mut rt);

    rt.update(|_, tx| tx.focus("board-columns", true));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("board-columns"));
    assert_eq!(rt.state.board_selected(), Some(done_id), "the rail is selected");
    send_key(&mut rt, Key::Text("k".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Board, "k on a rail stays in Board");
    send_key(&mut rt, Key::Text("p".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Preview, "p on a rail switches to Preview");

    rt.update(|s, tx| crate::commands::show(Mode::Board)(s, tx));
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("board-columns", true));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("board-columns"));
    send_key(&mut rt, Key::Text("m".into()), Mods::default());
    assert_eq!(rt.state.mode, Mode::Map, "m on a rail switches to Map");

    // (c) Ctrl+Shift+K is unbound and does not switch modes from Source, Preview, Map, or Board.
    assert!(
        rt.state
            .keymap
            .lookup(crate::keymap::Ctx::Global, &KeyEvent { key: Key::Command('k'), mods: ctrl_shift_k })
            .is_empty(),
        "Ctrl+Shift+K has no global keymap binding"
    );
    for mode in [Mode::Source, Mode::Preview, Mode::Map, Mode::Board] {
        rt.update(|s, tx| {
            crate::commands::show(mode)(s, tx);
            if mode == Mode::Source {
                s.focus_editor(tx);
            } else {
                s.keys_to_note(tx);
            }
        });
        settle(&mut rt);
        assert_eq!(rt.state.mode, mode);
        send_key(&mut rt, Key::Command('k'), ctrl_shift_k);
        assert_eq!(rt.state.mode, mode, "Ctrl+Shift+K must not switch mode from {mode:?}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// Pressing `Down` through a tall scrollable column (beside a folded column's rail)
/// all the way to the last card and pressing `Down` again on the last card must never draw
/// `board-selection` visibly outside `board-col-scroll`'s vertical bounds during animated scrolling,
/// and must settle at full `opacity == 1.0` on both the first and last cards.
#[test]
fn board_down_to_last_card_keeps_selection_inside_column_bounds() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-board-scroll-sel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut board_md = String::from("---\nkanban-plugin: board\n---\n\n# Sprint\n\n## Tall Column\n\n");
    for i in 1..=14 {
        board_md.push_str(&format!("- [ ] Card {i:02} — scrollable task item\n"));
    }
    board_md.push_str("\n## Folded Side\n\n- [ ] Side task\n");

    let mut rt = vault(&dir, &[("board.md", board_md.as_str())], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    let (tall_id, first_id, last_id) = {
        let mut ids = (0u64, 0u64, 0u64);
        rt.update(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            let (t, model) = s.board_model();
            let side_id = model.columns[1].key_id(&t);
            ids = (
                model.columns[0].key_id(&t),
                t.nodes[model.columns[0].cards[0].node].id,
                t.nodes[model.columns[0].cards[13].node].id,
            );
            s.board_toggle_fold_column(side_id, tx);
            s.board_select(ids.1);
            s.keys_to_note(tx);
        });
        for _ in 0..30 {
            rt.frame(DT);
        }
        ids
    };
    let col_scroll_key = format!("board-col-scroll:{tall_id}");
    assert!(
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("board-folded-col:"))),
        "the folded column shows as its rail"
    );

    let assert_sel_in_bounds = |rt: &Runtime<App>, label: &str| {
        let cv = rect(rt, &col_scroll_key);
        if let Some(sel) = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("board-selection"))
            && sel.opacity > 0.0
        {
            assert!(
                sel.rect[1] >= cv[1] - 0.5 && sel.rect[1] + sel.rect[3] <= cv[1] + cv[3] + 0.5,
                "{label}: visible board-selection {:?} (opacity={}) escaped column viewport {:?}",
                sel.rect,
                sel.opacity,
                cv,
            );
        }
    };

    // First card settles at full opacity (not dimmed by edge fade).
    let first_op = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("board-selection"))
        .expect("board-selection on first card")
        .opacity;
    assert!((first_op - 1.0).abs() < 1e-3, "first card settles at opacity 1.0, got {first_op}");

    // Step Down all the way to the last card, checking every single 16 ms animation frame.
    for step in 1..=13 {
        rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
        for f in 0..24 {
            rt.frame(DT);
            assert_sel_in_bounds(&rt, &format!("Down step {step} frame {f}"));
        }
    }
    for f in 0..30 {
        rt.frame(DT);
        assert_sel_in_bounds(&rt, &format!("settle last frame {f}"));
    }
    assert_eq!(rt.state.board_selected(), Some(last_id), "reached the last card");
    let settled_last = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("board-selection"))
        .expect("board-selection on last card");
    assert!(
        (settled_last.opacity - 1.0).abs() < 1e-3,
        "last card settles at opacity 1.0, got {}",
        settled_last.opacity
    );

    // Pressing Down again while already on the last card must not kick the outline downward.
    rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    for f in 0..20 {
        rt.frame(DT);
        assert_sel_in_bounds(&rt, &format!("extra Down on last frame {f}"));
        let cur = rect(&rt, "board-selection");
        assert!(
            (cur[1] - settled_last.rect[1]).abs() < 0.25,
            "extra Down on last card frame {f} moved board-selection from {} to {}",
            settled_last.rect[1],
            cur[1]
        );
    }

    // Step Up back to the first card, checking every animation frame stays inside column bounds.
    for step in 1..=13 {
        rt.key(KeyEvent { key: Key::Up, mods: Mods::default() });
        for f in 0..24 {
            rt.frame(DT);
            assert_sel_in_bounds(&rt, &format!("Up step {step} frame {f}"));
        }
    }
    for f in 0..30 {
        rt.frame(DT);
        assert_sel_in_bounds(&rt, &format!("settle first frame {f}"));
    }
    assert_eq!(rt.state.board_selected(), Some(first_id), "returned to first card");
    let settled_first = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("board-selection"))
        .expect("board-selection back on first card");
    assert!(
        (settled_first.opacity - 1.0).abs() < 1e-3,
        "first card settles back at opacity 1.0, got {}",
        settled_first.opacity
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn multi_select_and_tall_column_edge_cases_behave_cleanly() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-review-edge-cases-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut board_md = String::from(concat!(
        "---\nkanban-plugin: board\n---\n\n",
        "# Sprint\n\n",
        "## Todo\n\n",
        "- [ ] Alpha\n",
        "- [ ] Beta\n",
        "- [ ] Gamma\n\n",
        "## Tall Dest\n\n",
    ));
    for i in 1..=16 {
        board_md.push_str(&format!("- [ ] Dest {i:02}\n"));
    }

    let mut rt = vault(&dir, &[("board.md", board_md.as_str())], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    let (todo_id, dest_id, alpha_id, beta_id) = {
        let mut ids = (0u64, 0u64, 0u64, 0u64);
        rt.update(|s, tx| {
            crate::commands::show(Mode::Board)(s, tx);
            let (t, model) = s.board_model();
            ids = (
                model.columns[0].key_id(&t),
                model.columns[1].key_id(&t),
                t.nodes[model.columns[0].cards[0].node].id,
                t.nodes[model.columns[0].cards[1].node].id,
            );
            s.board_select(ids.2);
            s.keys_to_note(tx);
        });
        settle(&mut rt);
        ids
    };

    // 1. Rapid double Ctrl+Click on Beta toggles it on then off without bouncing back on.
    let beta_r = rect(&rt, &format!("board-card:{beta_id}"));
    let (bx, by) = (beta_r[0] + beta_r[2] * 0.5, beta_r[1] + beta_r[3] * 0.5);
    let ctrl = Mods { ctrl: true, cmd: true, ..Default::default() };
    rt.physical_input(rune::PhysicalInput::Modifiers(ctrl));
    rt.pointer_move(bx, by);
    rt.pointer_down(bx, by);
    rt.pointer_up(bx, by);
    rt.frame(DT);
    assert!(rt.state.board.multi_sel.contains(&beta_id), "first Ctrl+Click selects Beta");
    rt.pointer_down(bx, by);
    rt.pointer_up(bx, by);
    rt.frame(DT);
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    assert!(!rt.state.board.multi_sel.contains(&beta_id), "second rapid Ctrl+Click unselects Beta without double-click bounce");
    assert_eq!(rt.state.board_selected(), Some(alpha_id), "Ctrl+Click never moved focus off Alpha");

    // 2. Single Ctrl+Clicked column folded clears multi_sel, and `]` on its rail unfolds it even
    // when an open card is in multi_sel.
    rt.update(|s, tx| {
        s.board.multi_sel.clear();
        s.board.multi_sel.insert(dest_id);
        s.board_toggle_fold_column(dest_id, tx);
    });
    settle(&mut rt);
    assert!(rt.state.board_is_col_folded(dest_id), "Dest column folded");
    assert!(rt.state.board.multi_sel.is_empty(), "folding single Ctrl+Clicked column clears multi_sel");

    rt.update(|s, tx| {
        s.board.multi_sel.insert(alpha_id);
        s.board_select(dest_id);
        tx.focus("board-columns", true);
    });
    settle(&mut rt);
    send_key(&mut rt, Key::Text("]".into()), Mods::default());
    assert!(!rt.state.board_is_col_folded(dest_id), "] on a rail unfolds the focused folded column despite card multi_sel");
    assert!(rt.state.board.multi_sel.is_empty(), "unfolding clears incompatible card multi_sel");

    // 3. Alt+Right moving Alpha into the off-screen bottom of Tall Dest cancels the settling overlay
    // instead of flying an unclipped card outside the column viewport.
    rt.update(|s, tx| {
        s.board_select(alpha_id);
        s.keys_to_note(tx);
    });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Right, mods: Mods { alt: true, ..Default::default() } });
    for _ in 0..8 {
        rt.frame(DT);
    }
    assert!(!rt.state.board.hold.active(), "off-screen destination in tall column cancels unclipped key-slide overlay");
    assert_eq!(rt.state.board_selected(), Some(beta_id), "focus stays on next card in source column");
    assert!(rt.state.board_model().1.columns[0].key_id(&rt.state.map_tree()) == todo_id);

    // 4. Map Shift+Down twice then Shift+Up contracts sibling selection cleanly, and rapid double
    // Ctrl+Click in Map does not bounce.
    send_key(&mut rt, Key::Text("m".into()), Mods::default());
    let (todo_node, c0, c1, c2) = {
        let t = rt.state.map_tree();
        let todo_i = t.find(todo_id).expect("Todo heading in map");
        let dest_i = t.find(dest_id).expect("Dest heading in map");
        let kids = &t.nodes[dest_i].children;
        (t.nodes[todo_i].id, t.nodes[kids[0]].id, t.nodes[kids[1]].id, t.nodes[kids[2]].id)
    };
    rt.update(|s, tx| {
        if let Some(v) = s.map_view_mut() {
            v.selected = c0;
        }
        s.keys_to_note(tx);
    });
    settle(&mut rt);
    let shift = Mods { shift: true, ..Default::default() };
    send_key(&mut rt, Key::Down, shift);
    send_key(&mut rt, Key::Down, shift);
    {
        let sel = &rt.state.map_view().expect("map view").multi_sel;
        assert_eq!(sel.len(), 3, "Shift+Down twice selects 3 siblings");
        assert!(sel.contains(&c0) && sel.contains(&c1) && sel.contains(&c2));
    }
    send_key(&mut rt, Key::Up, shift);
    {
        let sel = &rt.state.map_view().expect("map view").multi_sel;
        assert_eq!(sel.len(), 2, "Shift+Up contracts sibling selection back to 2");
        assert!(sel.contains(&c0) && sel.contains(&c1) && !sel.contains(&c2));
    }
    // Rapid double Ctrl+Click on Todo heading in Map toggles on then off without bouncing back on.
    rt.update(|s, tx| {
        s.map_clear_multi();
        if let Some(v) = s.map_view_mut() {
            v.selected = c0;
        }
        s.keys_to_note(tx);
    });
    settle(&mut rt);
    let todo_idx = rt.state.map_tree().find(todo_node).unwrap();
    rt.physical_input(rune::PhysicalInput::Modifiers(ctrl));
    rt.update(|s, tx| {
        s.map_click(todo_idx, false, tx);
        s.map_click(todo_idx, false, tx);
        s.map_click(todo_idx, true, tx);
    });
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    assert!(
        !rt.state.map_view().expect("map view").multi_sel.contains(&todo_node),
        "rapid double Ctrl+Click in Map unselects without double-click bounce"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
