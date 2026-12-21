//! The layer rule (`crate::layer`), run as a matrix: every overlay, opened as a user opens
//! it, against every input that the rule says what to do with.
use crate::app::{App, Mode};
use rune::{Key, KeyEvent, Mods, Runtime};

const DT: f64 = 1.0 / 60.0;

struct Overlay {
    name: &'static str,
    /// Opened over the reader, not the writer.
    preview: bool,
    /// The window it needs: a drawer needs one too narrow to dock it.
    size: (f32, f32),
    /// A menu or a drawer: a window shortcut closes it and acts, and a change of mode
    /// closes it.
    light: bool,
    /// The row that has the keyboard again after Esc, for a menu the keyboard opened on
    /// it; `None` gives it back to the note.
    back: Option<&'static str>,
    open: fn(&mut Runtime<App>),
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        rt.frame(DT);
    }
}

fn key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

/// The shortcut modifier, as Rune sends it: Cmd on macOS, Ctrl (which sets `cmd` too)
/// elsewhere.
fn ctrl(shift: bool) -> Mods {
    Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), shift, ..Mods::default() }
}

fn press(rt: &mut Runtime<App>, at: (f32, f32), secondary: bool) {
    rt.pointer_move(at.0, at.1);
    rt.frame(DT);
    if secondary {
        rt.secondary_down(at.0, at.1);
        rt.secondary_up(at.0, at.1);
    } else {
        rt.pointer_down(at.0, at.1);
        rt.pointer_up(at.0, at.1);
    }
    settle(rt);
}

fn press_key(rt: &mut Runtime<App>, el: &str, secondary: bool) {
    let at = rt.find(el).unwrap_or_else(|| panic!("no {el}"));
    press(rt, at, secondary);
}

fn overlays() -> Vec<Overlay> {
    let wide = (960.0, 600.0);
    let narrow = (640.0, 480.0);
    vec![
        Overlay { name: "palette", preview: false, size: wide, light: false, back: None, open: |rt| key(rt, Key::Command('k'), ctrl(false)) },
        Overlay { name: "settings", preview: false, size: wide, light: false, back: None, open: |rt| key(rt, Key::Command(','), ctrl(false)) },
        Overlay { name: "lock dialog", preview: false, size: wide, light: false, back: None, open: |rt| press_key(rt, "fmt-lock", false) },
        Overlay { name: "help", preview: true, size: wide, light: false, back: None, open: |rt| key(rt, Key::Text("?".into()), Mods { shift: true, ..Mods::default() }) },
        Overlay { name: "outline drawer", preview: false, size: narrow, light: true, back: None, open: |rt| press_key(rt, "toggle-right", false) },
        Overlay { name: "sidebar drawer", preview: false, size: narrow, light: true, back: None, open: |rt| press_key(rt, "toggle-left", false) },
        Overlay {
            name: "preview menu",
            preview: true,
            size: wide,
            light: true,
            back: None,
            open: |rt| {
                let block = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("block")).expect("a block").rect;
                press(rt, (block[0] + 20.0, block[1] + block[3] / 2.0), true);
            },
        },
        Overlay { name: "row menu", preview: false, size: wide, light: true, back: None, open: |rt| press_key(rt, "file:note.md", true) },
        Overlay {
            name: "editor menu",
            preview: false,
            size: wide,
            light: true,
            back: None,
            open: |rt| {
                let ([x, y, _, _], _) = rt.presented("editor").expect("the editor");
                press(rt, (x + 40.0, y + 40.0), true);
            },
        },
        Overlay { name: "row menu by keys", preview: false, size: wide, light: true, back: Some("file:note.md"), open: |rt| row_menu_by_keys(rt) },
        Overlay { name: "row menu by keys in preview", preview: true, size: wide, light: true, back: Some("file:note.md"), open: |rt| row_menu_by_keys(rt) },
        Overlay { name: "folder menu", preview: false, size: wide, light: true, back: None, open: |rt| press_key(rt, "label-vault", true) },
    ]
}

/// The note's row in the tree takes the keyboard, as the arrows put it there, and
/// Shift+F10 opens its menu.
fn row_menu_by_keys(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus("file:note.md", true));
    settle(rt);
    key(rt, Key::Function(10), Mods { shift: true, ..Mods::default() });
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

/// What a case looks at after its input.
struct Seen {
    layers: usize,
    text: String,
    mode: Mode,
    palette: bool,
    settings: bool,
    find: bool,
    editor_focused: bool,
    page_y: f32,
}

fn seen(rt: &mut Runtime<App>) -> Seen {
    let mut s0 = None;
    rt.update_if(|s, _| {
        s0 = Some((s.open_layers().count(), s.active_text().to_string(), s.mode, s.pal().is_some(), s.layer_is(crate::layer::Kind::Settings), s.reader.find.open));
        false
    });
    let (layers, text, mode, palette, settings, find) = s0.unwrap();
    let editor_focused = rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("editor"));
    let page_y = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("doc-col")).map_or(f32::NAN, |e| e.rect[1]);
    Seen { layers, text, mode, palette, settings, find, editor_focused, page_y }
}

const NOTE: &str = "# Head\n\nFirst paragraph.\n\nSecond paragraph.\n\nThird paragraph.\n";

/// A fresh window on the note, in preview or with the caret at the top of the writer.
fn window(dir: &std::path::Path, preview: bool, size: (f32, f32)) -> Runtime<App> {
    let text = format!("{NOTE}{}", "More text to scroll by.\n\n".repeat(80));
    let mode = if preview { Mode::Preview } else { Mode::Source };
    let (mut rt, _) = crate::bench::open(dir, &text, mode);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport(size, 1.0);
    settle(&mut rt);
    if !preview {
        rt.update(|s, tx| {
            s.cur_edit().set_selection(0, 0);
            s.focus_editor(tx);
        });
        settle(&mut rt);
    }
    rt
}

/// A fresh window with the overlay open, and what it showed then.
fn opened(dir: &std::path::Path, o: &Overlay) -> (Runtime<App>, Seen) {
    let mut rt = window(dir, o.preview, o.size);
    (o.open)(&mut rt);
    let before = seen(&mut rt);
    assert_eq!(before.layers, 1, "{}: opened", o.name);
    (rt, before)
}

#[test]
fn every_overlay_follows_the_layer_rule() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-layer-matrix-{}", std::process::id()));
    type Input = (&'static str, fn(&mut Runtime<App>));
    let inputs: [Input; 7] = [
        ("typing", |rt| {
            for c in ["Q", "Q", "Q"] {
                key(rt, Key::Text(c.into()), Mods::default());
            }
        }),
        ("Esc", |rt| key(rt, Key::Escape, Mods::default())),
        ("Ctrl+K", |rt| key(rt, Key::Command('k'), ctrl(false))),
        ("Ctrl+,", |rt| key(rt, Key::Command(','), ctrl(false))),
        ("Ctrl+F", |rt| key(rt, Key::Command('f'), ctrl(false))),
        ("mode switch", |rt| {
            let mut preview = false;
            rt.update_if(|s, _| {
                preview = s.mode == Mode::Preview;
                false
            });
            key(rt, Key::Command(if preview { 'e' } else { 'p' }), ctrl(false));
        }),
        ("arrows and the wheel", |rt| {
            for _ in 0..4 {
                key(rt, Key::Down, Mods::default());
            }
            rt.wheel(300.0, 300.0, -500.0);
            settle(rt);
        }),
    ];
    let mut fails = Vec::new();
    for o in overlays() {
        for (input, run) in &inputs {
            let (mut rt, before) = opened(&dir, &o);
            run(&mut rt);
            let after = seen(&mut rt);
            let case = format!("{} + {input}", o.name);
            let mut fail = |why: &str| fails.push(format!("{case}: {why}"));
            if after.text != before.text {
                fail("the note changed");
            }
            if after.layers > 1 || (after.layers == 1 && after.find) {
                fail("two layers up");
            }
            match *input {
                "Esc" => {
                    if after.layers != 0 {
                        fail("still open");
                    } else if let Some(row) = o.back {
                        if focused(&rt).as_deref() != Some(row) {
                            fail("the row does not have the keyboard back");
                        }
                    } else if !o.preview && !after.editor_focused {
                        fail("the editor does not have the keyboard back");
                    }
                }
                "Ctrl+K" | "Ctrl+," | "Ctrl+F" if o.light => {
                    let acted = match *input {
                        "Ctrl+K" => after.palette,
                        "Ctrl+," => after.settings,
                        _ => after.find,
                    };
                    if !acted {
                        fail("the shortcut did nothing");
                    }
                }
                "mode switch" if o.light => {
                    if after.layers != 0 || after.mode == before.mode {
                        fail("a mode switch should close it and switch");
                    }
                }
                "arrows and the wheel" => {
                    if after.layers == 1 && (after.page_y - before.page_y).abs() > 0.5 {
                        fail("the note behind moved");
                    }
                }
                _ => {}
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(fails.is_empty(), "{} failed:\n{}", fails.len(), fails.join("\n"));
}
/// The reader's single keys reach the reader however preview was entered and whatever
/// layer just closed over it: no control outside the page took the keyboard on the way.
#[test]
fn the_readers_keys_reach_the_reader() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-reader-keys-{}", std::process::id()));
    type Way = (&'static str, fn(&mut Runtime<App>));
    let ways: [Way; 10] = [
        ("Ctrl+P", |rt| key(rt, Key::Command('p'), ctrl(false))),
        ("the Preview button", |rt| press_key(rt, "mode-preview", false)),
        ("Esc", |rt| key(rt, Key::Escape, Mods::default())),
        ("Ctrl+P, the palette, Esc", |rt| {
            key(rt, Key::Command('p'), ctrl(false));
            key(rt, Key::Command('k'), ctrl(false));
            key(rt, Key::Escape, Mods::default());
        }),
        ("Ctrl+P, Settings, Esc", |rt| {
            key(rt, Key::Command('p'), ctrl(false));
            key(rt, Key::Command(','), ctrl(false));
            key(rt, Key::Escape, Mods::default());
        }),
        ("Ctrl+P, help, Esc", |rt| {
            key(rt, Key::Command('p'), ctrl(false));
            key(rt, Key::Text("?".into()), Mods { shift: true, ..Mods::default() });
            key(rt, Key::Escape, Mods::default());
        }),
        ("Ctrl+P, a block menu, Esc", |rt| {
            key(rt, Key::Command('p'), ctrl(false));
            let block = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("block")).expect("a block").rect;
            press(rt, (block[0] + 20.0, block[1] + block[3] / 2.0), true);
            key(rt, Key::Escape, Mods::default());
        }),
        ("Ctrl+P, a block menu by Shift+F10, Esc", |rt| {
            key(rt, Key::Command('p'), ctrl(false));
            key(rt, Key::Function(10), Mods { shift: true, ..Mods::default() });
            key(rt, Key::Escape, Mods::default());
        }),
        ("Ctrl+P, the folder menu by a click, Esc", |rt| {
            key(rt, Key::Command('p'), ctrl(false));
            press_key(rt, "label-vault", true);
            key(rt, Key::Escape, Mods::default());
        }),
        ("Ctrl+P, the folder menu by a click, a press outside", |rt| {
            key(rt, Key::Command('p'), ctrl(false));
            press_key(rt, "label-vault", true);
            press(rt, (700.0, 300.0), false);
        }),
    ];
    let keys: [(&str, Key, bool); 4] = [("Space", Key::Text(" ".into()), true), ("Down", Key::Down, true), ("Enter", Key::Enter, false), ("n", Key::Text("n".into()), false)];
    let mut fails = Vec::new();
    for (way, enter) in &ways {
        for (name, k, scrolls) in &keys {
            let mut rt = window(&dir, false, (960.0, 600.0));
            enter(&mut rt);
            let before = seen(&mut rt);
            let case = format!("{way}, then {name}");
            if before.mode != Mode::Preview || before.layers != 0 {
                fails.push(format!("{case}: not in preview with nothing open"));
                continue;
            }
            key(&mut rt, k.clone(), Mods::default());
            let after = seen(&mut rt);
            if after.layers != 0 {
                fails.push(format!("{case}: opened a layer"));
            } else if after.mode != Mode::Preview {
                fails.push(format!("{case}: left preview"));
            } else if *scrolls && after.page_y > before.page_y - 5.0 {
                fails.push(format!("{case}: the page did not scroll"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(fails.is_empty(), "{} failed:\n{}", fails.len(), fails.join("\n"));
}

/// Find and the layers: opening any layer closes find and keeps its query, and as the
/// layer closes the keyboard goes back to the note, with the caret at the match and
/// nothing selected in the writer.
#[test]
fn a_layer_closes_find_and_gives_the_note_back() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-layer-find-{}", std::process::id()));
    let mut fails = Vec::new();
    // Help opens on a plain key, which find's field takes.
    for o in overlays().into_iter().filter(|o| o.name != "help") {
        let mut rt = window(&dir, o.preview, o.size);
        key(&mut rt, Key::Command('f'), ctrl(false));
        for c in ["p", "a", "r", "a"] {
            key(&mut rt, Key::Text(c.into()), Mods::default());
        }
        let start = seen(&mut rt);
        let mut fail = |why: &str| fails.push(format!("{}: {why}", o.name));
        if !start.find {
            fail("find did not open");
            continue;
        }
        (o.open)(&mut rt);
        let over = seen(&mut rt);
        if over.layers != 1 || over.find {
            fail("find stayed open beside the layer");
        }
        key(&mut rt, Key::Escape, Mods::default());
        let back = seen(&mut rt);
        if back.layers != 0 || back.find {
            fail("Esc left a layer or find open");
            continue;
        }
        if o.preview {
            key(&mut rt, Key::Text(" ".into()), Mods::default());
            if seen(&mut rt).page_y > back.page_y - 5.0 {
                fail("Space did not reach the reader");
            }
        } else {
            for c in ["Z", "Z"] {
                key(&mut rt, Key::Text(c.into()), Mods::default());
            }
            let typed = seen(&mut rt).text;
            if typed.replace("ZZ", "") != start.text {
                fail("typing replaced text");
            } else if !typed.contains("ZZ") {
                fail("typing went nowhere");
            } else if o.name != "editor menu" && !typed.contains("ZZpara") {
                fail(&format!("typing did not land at the match ({:?})", typed.lines().nth(2).unwrap_or("")));
            }
        }
        key(&mut rt, Key::Command('f'), ctrl(false));
        let mut q = String::new();
        rt.update_if(|s, _| {
            q = s.reader.find.q.text.clone();
            false
        });
        if q != "para" {
            fail(&format!("Ctrl+F brought back {q:?}, not the query"));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(fails.is_empty(), "{} failed:\n{}", fails.len(), fails.join("\n"));
}

/// The delete-folder confirmation answers the keyboard as a dialog does: focus starts on
/// Cancel with its ring, Tab moves between the two buttons, Enter or Space presses the
/// focused one, Esc cancels.
#[test]
fn the_delete_folder_confirmation_works_from_the_keyboard() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-layer-confirm-{}", std::process::id()));
    let focused = |rt: &Runtime<App>| rt.elements().into_iter().find(|e| e.focused).map(|e| (e.key.unwrap_or_default(), e.focus_visible));
    let state = |rt: &mut Runtime<App>| {
        let mut out = (0, 0);
        rt.update_if(|s, _| {
            out = (s.open_layers().count(), s.notes_in("Journal").len());
            false
        });
        out
    };
    let tab = |rt: &mut Runtime<App>| key(rt, Key::Tab, Mods::default());
    let cases: [(&str, fn(&mut Runtime<App>), bool); 4] = [
        ("Esc", |rt| key(rt, Key::Escape, Mods::default()), false),
        ("Enter on Cancel", |rt| key(rt, Key::Enter, Mods::default()), false),
        ("Tab, Space on Delete", |rt| {
            key(rt, Key::Tab, Mods::default());
            key(rt, Key::Text(" ".into()), Mods::default());
        }, true),
        ("Tab, Enter on Delete", |rt| {
            key(rt, Key::Tab, Mods::default());
            key(rt, Key::Enter, Mods::default());
        }, true),
    ];
    for (i, (name, answer, deletes)) in cases.into_iter().enumerate() {
        let mut rt = window(&dir, false, (960.0, 600.0));
        let root = dir.join("notes");
        std::fs::create_dir_all(root.join("Journal")).unwrap();
        std::fs::write(root.join("Journal/day.md"), "A day.\n").unwrap();
        rt.update(move |s, tx| s.open_vault(root, tx));
        settle(&mut rt);
        press_key(&mut rt, "dir:Journal", true);
        press_key(&mut rt, "tm-3", false);
        assert_eq!(state(&mut rt), (1, 1), "{name}: the confirmation is open");
        if i == 0 {
            assert_eq!(focused(&rt), Some(("tm-cancel".into(), true)), "focus starts on Cancel, with its ring");
            tab(&mut rt);
            assert_eq!(focused(&rt).map(|f| f.0), Some("tm-delete".into()), "Tab moves to Delete");
            tab(&mut rt);
            assert_eq!(focused(&rt).map(|f| f.0), Some("tm-cancel".into()), "and back to Cancel");
        }
        answer(&mut rt);
        assert_eq!(state(&mut rt), (0, if deletes { 0 } else { 1 }), "{name}: closed, and the folder {}", if deletes { "deleted" } else { "kept" });
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The cases one layer over another, or a layer and something passing, used to miss: a
/// shortcut over a menu inside a drawer, a resize under a menu, a layer opened during a
/// drag, and one layer replacing another.
#[test]
fn nested_and_passing_cases_follow_the_layer_rule() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-layer-nested-{}", std::process::id()));
    let state = |rt: &mut Runtime<App>| {
        let mut out = (0, false);
        rt.update_if(|s, _| {
            out = (s.open_layers().count(), s.reader.find.open);
            false
        });
        out
    };
    let mut fails: Vec<&str> = Vec::new();

    let mut rt = window(&dir, false, (640.0, 480.0));
    press_key(&mut rt, "toggle-left", false);
    press_key(&mut rt, "file:note.md", true);
    assert_eq!(state(&mut rt).0, 2, "a row's menu over the sidebar's drawer");
    key(&mut rt, Key::Command('f'), ctrl(false));
    if state(&mut rt) != (0, true) {
        fails.push("Ctrl+F over a menu in a drawer closes both and opens find");
    }

    let mut rt = window(&dir, true, (960.0, 600.0));
    let block = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("block")).expect("a block").rect;
    press(&mut rt, (block[0] + 20.0, block[1] + block[3] / 2.0), true);
    assert_eq!(state(&mut rt).0, 1, "the block menu is open");
    rt.set_viewport((560.0, 600.0), 1.0);
    settle(&mut rt);
    if state(&mut rt).0 != 0 {
        fails.push("a resize closes a menu");
    }

    let mut rt = window(&dir, false, (960.0, 600.0));
    let (x, y) = rt.find("file:note.md").expect("the note's row");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for i in 1..=6 {
        rt.pointer_move(x + 8.0 * i as f32, y + 6.0 * i as f32);
        rt.frame(DT);
    }
    assert!(rt.find("drag-ghost").is_some(), "the note is being dragged");
    key(&mut rt, Key::Command(','), ctrl(false));
    key(&mut rt, Key::Escape, Mods::default());
    rt.pointer_up(x + 48.0, y + 36.0);
    settle(&mut rt);
    if rt.find("drag-ghost").is_some() {
        fails.push("opening Settings ends a drag: no ghost after it closes");
    }

    let mut rt = window(&dir, false, (960.0, 600.0));
    key(&mut rt, Key::Command('k'), ctrl(false));
    assert!(rt.find("palette-frame").is_some(), "the palette is open");
    rt.key(KeyEvent { key: Key::Command(','), mods: ctrl(false) });
    rt.frame(DT);
    let both = rt.presented("palette-frame").is_some_and(|(_, o)| o > 0.0) && rt.presented("settings-frame").is_some();
    if both {
        fails.push("the palette leaves at once as Settings replaces it");
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(fails.is_empty(), "{} failed:\n{}", fails.len(), fails.join("\n"));
}

/// In preview the Menu key or Shift+F10 opens the block menu from the keyboard: for the
/// block under the pointer, else the block at the top of the view, below its first line,
/// with its first item marked.
#[test]
fn the_block_menu_opens_from_the_keyboard() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-layer-blockkey-{}", std::process::id()));
    let menu = |rt: &mut Runtime<App>| {
        let mut out = None;
        rt.update_if(|s, _| {
            out = s.menu().and_then(|m| match m.of {
                crate::layer::MenuOf::Block(line) => Some(line),
                _ => None,
            });
            false
        });
        out
    };
    let mut rt = window(&dir, true, (960.0, 600.0));
    key(&mut rt, Key::Function(10), Mods { shift: true, ..Mods::default() });
    assert_eq!(menu(&mut rt), Some(0), "Shift+F10 opens the top block's menu");
    let marked = rt.elements().into_iter().find(|e| e.focused).map(|e| (e.key.unwrap_or_default(), e.focus_visible));
    assert_eq!(marked, Some(("tm-0".into(), true)), "its first item is marked");
    let ([_, y, _, _], _) = rt.presented("block-menu").expect("the block menu");
    let head = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("block")).expect("a block").rect;
    assert!(y > head[1] && y < head[1] + 80.0, "below the block's first line: menu at {y}, block {head:?}");
    key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(menu(&mut rt), None, "Esc closes it");

    let third = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("block")).nth(2).expect("a third block").rect;
    rt.pointer_move(third[0] + 20.0, third[1] + third[3] / 2.0);
    settle(&mut rt);
    key(&mut rt, Key::ContextMenu, Mods::default());
    assert_eq!(menu(&mut rt), Some(4), "the Menu key opens the menu of the block under the pointer");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every list in the side panels works from the keyboard by one rule (TREE): Tab enters
/// it at its current row, the arrows move, Enter acts, Shift+F10 opens a row's menu and
/// Esc gives the keyboard back to the note. A click on a row leaves the keyboard where it
/// was.
/// SB-71: the results follow the notes. A note that gains the query while it shows comes
/// into them, and leaves them when it loses it, with no new search.
#[test]
fn the_results_follow_a_saved_note() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-follow-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Note\n\nalpha\n", Mode::Source);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, _| s.query = rune::TextEdit::new("zebra"));
    settle(&mut rt);
    let rows = |rt: &Runtime<App>| rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("res-")).collect::<Vec<_>>();
    assert!(rows(&rt).is_empty(), "nothing matches yet: {:?}", rows(&rt));
    rt.update(|s, _| s.set_text("note.md", "# Note\n\nalpha zebra\n".into()));
    settle(&mut rt);
    assert_eq!(rows(&rt), ["res-text:note.md"], "the edited note comes into the results");
    rt.update(|s, _| s.set_text("note.md", "# Note\n\nalpha\n".into()));
    settle(&mut rt);
    // The row that leaves goes with the list's leave motion, a few frames later.
    for _ in 0..60 {
        rt.frame(DT);
    }
    assert!(rows(&rt).is_empty(), "and leaves them: {:?}", rows(&rt));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the search tests read: the query, the open note, the mode and whether a drawer is
/// open.
fn search_state(rt: &mut Runtime<App>) -> (String, String, Mode, bool) {
    let mut out = None;
    rt.update_if(|s, _| {
        out = Some((s.query.text.clone(), s.active.clone().unwrap_or_default(), s.mode, s.open_layers().next().is_some()));
        false
    });
    out.unwrap()
}

/// Types `q` into the sidebar's search field, with the keyboard there.
fn search_for(rt: &mut Runtime<App>, q: &str) {
    rt.update(|s, tx| s.open_search(tx));
    settle(rt);
    key(rt, Key::Text(q.into()), Mods::default());
}

/// Opens the sidebar's drawer at 640 wide.
fn sidebar_drawer(rt: &mut Runtime<App>) {
    rt.set_viewport((640.0, 480.0), 1.0);
    settle(rt);
    rt.update(|s, tx| s.open_layer(crate::layer::Layer::Drawer(crate::app::Drawer::Sidebar), tx));
    settle(rt);
}

/// DESIGN §3: search reads every note once, then again only the notes that change. With
/// results showing, 100 frames lower nothing more, and typing in the writer lowers the one
/// note typed in.
#[test]
fn an_edit_relowers_only_its_note() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-relower-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Source);
    let lowered = |rt: &mut Runtime<App>| {
        let mut n = 0;
        rt.update_if(|s, _| {
            n = s.search.borrow().lowered();
            false
        });
        n
    };
    rt.update(|s, _| s.query = rune::TextEdit::new("e"));
    settle(&mut rt);
    let first = lowered(&mut rt);
    assert_eq!(first, 3, "the first search lowers each note once");
    for _ in 0..100 {
        rt.frame(DT);
    }
    assert_eq!(lowered(&mut rt), first, "frames lower nothing");
    rt.update(|s, tx| s.focus_editor(tx));
    settle(&mut rt);
    for c in ["a", "b", "c"] {
        text_key(&mut rt, c);
        for _ in 0..10 {
            rt.frame(DT);
        }
    }
    assert_eq!(lowered(&mut rt), first + 3, "each keystroke in the note lowers that note alone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-66, SB-69, SB-122: Enter in the field opens the filled row, the first, in the
/// current mode with the keyboard in the note; in the drawer it closes the drawer. With no
/// match Enter does nothing.
#[test]
fn enter_opens_the_filled_result() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-enter-result-{}", std::process::id()));
    for (mode, drawer) in [(Mode::Source, false), (Mode::Preview, false), (Mode::Source, true)] {
        let mut rt = garden(&dir, mode);
        if drawer {
            sidebar_drawer(&mut rt);
        }
        search_for(&mut rt, "b");
        let mut first = String::new();
        rt.update_if(|s, _| {
            first = s.results().and_then(|r| r.first().and_then(|row| row.note().map(str::to_string))).unwrap_or_default();
            false
        });
        assert_eq!(first, "Box/b.md", "{mode:?}: the name match comes first");
        key(&mut rt, Key::Enter, Mods::default());
        glide(&mut rt);
        let (query, active, now, layer) = search_state(&mut rt);
        assert_eq!((query.as_str(), active.as_str(), now, layer), ("b", "Box/b.md", mode, false), "{mode:?} drawer {drawer}: Enter opens the first result and the results stay");
        let want = if mode == Mode::Source { "editor" } else { crate::focus::NOTE };
        assert!(focused(&rt).is_none_or(|k| k == want) && (mode == Mode::Preview || focused(&rt).is_some()), "{mode:?} drawer {drawer}: with the keyboard in the note: {:?}", focused(&rt));
    }
    let mut rt = garden(&dir, Mode::Source);
    search_for(&mut rt, "zzzq");
    key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(search_state(&mut rt).1, "note.md", "Enter with no match opens nothing");
    assert_eq!(focused(&rt).as_deref(), Some("search"), "and the field keeps the keyboard");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-89, SB-92: in the field the first Esc clears the query and the field keeps the
/// keyboard; the next gives the note the keyboard, or in the drawer closes the drawer.
#[test]
fn esc_clears_then_leaves() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-esc-search-{}", std::process::id()));
    for drawer in [false, true] {
        let mut rt = garden(&dir, Mode::Source);
        if drawer {
            sidebar_drawer(&mut rt);
        }
        search_for(&mut rt, "kept");
        key(&mut rt, Key::Escape, Mods::default());
        let (query, .., layer) = search_state(&mut rt);
        assert_eq!((query.as_str(), layer), ("", drawer), "drawer {drawer}: the first Esc clears the query, and the drawer stays");
        assert_eq!(focused(&rt).as_deref(), Some("search"), "drawer {drawer}: the field keeps the keyboard");
        assert!(rt.find("tree").is_some() && rt.find("results").is_none(), "drawer {drawer}: the lists are back");
        key(&mut rt, Key::Escape, Mods::default());
        assert!(!search_state(&mut rt).3, "drawer {drawer}: the next Esc leaves no drawer");
        assert_eq!(focused(&rt).as_deref(), Some("editor"), "drawer {drawer}: and the note has the keyboard");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-90, SB-94: Esc on a result row, with or without Shift, clears the search and puts
/// the keyboard in the empty field with its ring, docked or in the drawer, where the
/// drawer stays.
#[test]
fn esc_on_a_result_clears_to_the_field() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-esc-result-{}", std::process::id()));
    for (drawer, m) in [(false, Mods::default()), (true, Mods::default()), (false, Mods { shift: true, ..Mods::default() })] {
        let mut rt = garden(&dir, Mode::Preview);
        if drawer {
            sidebar_drawer(&mut rt);
        }
        search_for(&mut rt, "kept");
        key(&mut rt, Key::Down, Mods::default());
        assert!(focused(&rt).is_some_and(|k| k.starts_with("res-")), "Down puts the keyboard on a result: {:?}", focused(&rt));
        key(&mut rt, Key::Escape, m);
        let (query, .., layer) = search_state(&mut rt);
        assert_eq!((query.as_str(), layer), ("", drawer), "drawer {drawer} {m:?}: Esc on a row clears the search, and the drawer stays");
        let ring = rt.elements().into_iter().find(|e| e.focused).is_some_and(|e| e.focus_visible);
        assert!(focused(&rt).as_deref() == Some("search") && ring, "drawer {drawer} {m:?}: the field has the keyboard with its ring: {:?}", focused(&rt));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-11, SB-100: Ctrl+Shift+F puts the keyboard in the search field from the note in
/// both modes, showing a hidden sidebar first, and selects the text already there.
#[test]
fn ctrl_slash_focuses_search() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-ctrl-slash-{}", std::process::id()));
    let chords = [(Key::Command('f'), ctrl(true))];
    for mode in [Mode::Source, Mode::Preview] {
        for (k, m) in chords.clone() {
            let mut rt = garden(&dir, mode);
            rt.update(|s, tx| {
                s.persist.left_open = false;
                s.query = rune::TextEdit::new("old");
                s.keys_to_note(tx);
            });
            settle(&mut rt);
            key(&mut rt, k.clone(), m);
            let mut got = (false, 0, 0);
            rt.update_if(|s, _| {
                got = (s.persist.left_open, s.query.anchor.min(s.query.focus), s.query.anchor.max(s.query.focus));
                false
            });
            assert_eq!(focused(&rt).as_deref(), Some("search"), "{mode:?} {k:?}: the field has the keyboard");
            assert_eq!(got, (true, 0, 3), "{mode:?} {k:?}: the sidebar shows and the old text is selected");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-101, SB-102: F1 and Ctrl+/ open and close help in both modes; `?` still opens the
/// reader's.
#[test]
fn f1_opens_help() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-f1-{}", std::process::id()));
    let help = |rt: &mut Runtime<App>| {
        let mut on = false;
        rt.update_if(|s, _| {
            on = s.layer_is(crate::layer::Kind::Help);
            false
        });
        on
    };
    for mode in [Mode::Source, Mode::Preview] {
        let mut rt = garden(&dir, mode);
        rt.update(|s, tx| s.keys_to_note(tx));
        settle(&mut rt);
        key(&mut rt, Key::Function(1), Mods::default());
        assert!(help(&mut rt), "{mode:?}: F1 opens help");
        key(&mut rt, Key::Command('/'), ctrl(false));
        assert!(!help(&mut rt), "{mode:?}: Ctrl+/ closes help");
        key(&mut rt, Key::Command('/'), ctrl(false));
        assert!(help(&mut rt), "{mode:?}: Ctrl+/ opens help");
        key(&mut rt, Key::Function(1), Mods::default());
        assert!(!help(&mut rt), "{mode:?}: F1 closes it");
        if mode == Mode::Source {
            assert_eq!(focused(&rt).as_deref(), Some("editor"), "the writer has the keyboard again");
        } else {
            text_key(&mut rt, "?");
            assert!(help(&mut rt), "? still opens the reader's help");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_sidebar_lists_work_from_the_keyboard() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-lists-{}", std::process::id()));
    let garden = |mode: Mode| {
        let (mut rt, _) = crate::bench::open(&dir, &format!("{NOTE}\n## Second\n\n{}### Third\n\nEnd. #kept\n", "More text to scroll by.\n\n".repeat(80)), mode);
        let root = dir.join("notes");
        std::fs::create_dir_all(root.join("Box")).unwrap();
        std::fs::write(root.join("Box/a.md"), "# A\n\nSee [[note]]. #kept\n").unwrap();
        std::fs::write(root.join("Box/b.md"), "# B\n").unwrap();
        std::fs::write(root.join("c.md"), "# C\n\nparagraph #kept\n").unwrap();
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.update(move |s, tx| {
            s.open_vault(root, tx);
            s.open_file("note.md", None, tx);
            s.mode = mode;
            s.persist.right_open = true;
            s.focus_editor(tx);
        });
        settle(&mut rt);
        rt
    };
    let down = |rt: &mut Runtime<App>, k: Key| key(rt, k, Mods::default());
    // Tab from where focus is until a row of the list `of` has it.
    let tab_to = |rt: &mut Runtime<App>, of: fn(&str) -> bool| {
        for _ in 0..120 {
            down(rt, Key::Tab);
            if let Some(k) = focused(rt).filter(|k| of(k)) {
                return k;
            }
        }
        panic!("Tab never reached the list: focus on {:?}", focused(rt));
    };
    let state = |rt: &mut Runtime<App>| {
        let mut out = None;
        rt.update_if(|s, _| {
            out = Some((s.active.clone().unwrap_or_default(), s.mode, s.expanded.contains("Box"), s.query.text.clone(), s.open_layers().count()));
            false
        });
        out.unwrap()
    };
    let ring = |rt: &Runtime<App>| rt.elements().into_iter().find(|e| e.focused).is_some_and(|e| e.focus_visible);

    // The tree, in preview: Tab lands on the open note's row with the focus ring.
    let mut rt = garden(Mode::Preview);
    assert_eq!(tab_to(&mut rt, |k| k.starts_with("file:") || k.starts_with("dir:")), "file:note.md", "Tab enters the tree at the open note");
    assert!(ring(&rt), "the focused row shows the focus ring");
    down(&mut rt, Key::Home);
    assert_eq!(focused(&rt).as_deref(), Some("dir:Box"), "Home goes to the first row");
    down(&mut rt, Key::Right);
    assert!(state(&mut rt).2, "Right opens a closed folder");
    down(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("file:Box|a.md"), "Right moves into an open folder");
    down(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some("file:Box|b.md"), "Down moves to the next row");
    down(&mut rt, Key::Left);
    assert_eq!(focused(&rt).as_deref(), Some("dir:Box"), "Left moves to the row's folder");
    down(&mut rt, Key::Left);
    assert!(!state(&mut rt).2, "Left closes an open folder");
    down(&mut rt, Key::End);
    assert_eq!(focused(&rt).as_deref(), Some("file:note.md"), "End goes to the last row");
    down(&mut rt, Key::Up);
    assert_eq!(focused(&rt).as_deref(), Some("file:c.md"), "Up moves to the row before");
    key(&mut rt, Key::Function(10), Mods { shift: true, ..Mods::default() });
    let row = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("file:c.md")).expect("the row").rect;
    let ([mx, my, _, _], _) = rt.presented("tree-menu").expect("Shift+F10 opens the row's menu");
    assert!((mx - row[0]).abs() < 1.0 && my >= row[1] + row[3] && my < row[1] + row[3] + 6.0, "the menu opens under the row: {mx},{my} for {row:?}");
    assert_eq!(focused(&rt).as_deref(), Some("tm-0"), "its first item is marked");
    down(&mut rt, Key::Escape);
    assert_eq!(focused(&rt).as_deref(), Some("file:c.md"), "Esc closes the menu and the row has the keyboard again");
    down(&mut rt, Key::Enter);
    let (active, mode, ..) = state(&mut rt);
    assert_eq!((active.as_str(), mode), ("c.md", Mode::Preview), "Enter opens the note");
    assert!(matches!(focused(&rt).as_deref(), None | Some(crate::focus::NOTE)), "and the reader has the keyboard: {:?}", focused(&rt));

    // The top bar's open tabs dropdown: focusing `tabs-menu-btn` and pressing Enter opens
    // `tabs-menu` on the active tab, Up and Enter switch to the other note, and Esc closes it.
    rt.update(|_, tx| tx.focus("tabs-menu-btn", true));
    settle(&mut rt);
    down(&mut rt, Key::Enter);
    assert_eq!(focused(&rt).as_deref(), Some("tabs-item:tab:c.md"), "Enter opens tabs-menu on the active tab");
    down(&mut rt, Key::Up);
    down(&mut rt, Key::Enter);
    assert_eq!(state(&mut rt).0, "note.md", "Up and Enter open the other note");
    assert!(matches!(focused(&rt).as_deref(), None | Some(crate::focus::NOTE)), "and the reader has the keyboard: {:?}", focused(&rt));

    // Esc from the tabs dropdown closes it and returns focus.
    rt.update(|_, tx| tx.focus("tabs-menu-btn", true));
    settle(&mut rt);
    down(&mut rt, Key::Enter);
    down(&mut rt, Key::Escape);
    assert_eq!(focused(&rt).as_deref(), Some("tabs-menu-btn"), "Esc closes tabs-menu and returns focus to the button");
    down(&mut rt, Key::Escape);
    assert!(matches!(focused(&rt).as_deref(), None | Some(crate::focus::NOTE)), "Esc gives the keyboard back to the reader: {:?}", focused(&rt));

    // The outline's headings and backlinks. Tabbing through Preview's sections lands near the
    // end of the note, so End moves to the last heading and Home + Enter jumps back to the top.
    let heads = tab_to(&mut rt, |k| k.starts_with("ol-"));
    down(&mut rt, Key::End);
    assert_ne!(focused(&rt), Some(heads), "End moves through the headings");
    down(&mut rt, Key::Home);
    let top = seen(&mut rt).page_y;
    down(&mut rt, Key::Enter);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(matches!(focused(&rt).as_deref(), None | Some(crate::focus::NOTE)), "Enter jumps to the heading and gives the reader the keyboard: {:?}", focused(&rt));
    assert!((seen(&mut rt).page_y - top).abs() > 100.0, "the page moved to the heading");
    tab_to(&mut rt, |k| k.starts_with("bl-"));
    down(&mut rt, Key::Enter);
    assert_eq!(state(&mut rt).0, "Box/a.md", "Enter on a backlink opens its note");

    // The tags: Enter on a tag lists its notes, the keyboard follows to the first, and Enter
    // on one opens it in the current mode with the keyboard in the note.
    rt.update(|s, _| s.query = rune::TextEdit::new("#kep"));
    settle(&mut rt);
    assert_eq!(tab_to(&mut rt, |k| k.starts_with("res-tag:")), "res-tag:kept");
    key(&mut rt, Key::Function(10), Mods { shift: true, ..Mods::default() });
    assert_eq!(state(&mut rt).4, 0, "Shift+F10 on a tag result row opens nothing");
    down(&mut rt, Key::Enter);
    let (.., query, _) = state(&mut rt);
    assert_eq!(query, "#kept", "Enter on a tag searches for it");
    assert_eq!(focused(&rt).as_deref(), Some("res-tagged:Box|a.md"), "the keyboard goes to its first note");
    down(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some("res-tagged:c.md"), "Down moves through its notes");
    down(&mut rt, Key::Enter);
    let (active, mode, ..) = state(&mut rt);
    assert_eq!((active.as_str(), mode), ("c.md", Mode::Preview), "a result opens in the current mode");
    assert!(matches!(focused(&rt).as_deref(), None | Some(crate::focus::NOTE)), "with the keyboard in the reader: {:?}", focused(&rt));

    // Clearing search returns to the vault tree (no Folder-mode Open shelf).
    rt.update(|s, _| {
        s.mode = Mode::Preview;
        s.query = rune::TextEdit::new("");
    });
    settle(&mut rt);
    assert!(rt.presented("shelf").is_none(), "Folder mode has no sidebar Open shelf");

    // A click on a row leaves the keyboard where it was: with the editor in the writer,
    // with the reader in preview.
    for mode in [Mode::Source, Mode::Preview] {
        let mut rt = garden(mode);
        rt.update(|s, tx| s.open_file("Box/b.md", None, tx));
        settle(&mut rt);
        press_key(&mut rt, "file:c.md", false);
        press_key(&mut rt, "dir:Box", false);
        let want = if mode == Mode::Source { "editor" } else { crate::focus::NOTE };
        assert!(focused(&rt).is_none_or(|k| k == want) && (mode == Mode::Preview || focused(&rt).is_some()), "{mode:?}: a click on a row keeps the keyboard with the note: {:?}", focused(&rt));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// While a toast shows, in both modes, the page's colour runs from the note area's foot to
/// above the pill, so no line of the note reads behind or beside it (RD-104).
#[test]
fn a_toast_sits_on_the_page_colour() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toast-band-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    for mode in [Mode::Source, Mode::Preview] {
        let (mut rt, _) = crate::bench::open(&dir, &"A line of the note.\n\n".repeat(200), mode);
        rt.set_viewport((1280.0, 800.0), 1.0);
        settle(&mut rt);
        assert_eq!(rect(&rt, "toast-band"), None, "{mode:?}: no band without a toast");
        rt.update(|s, tx| s.toast("Copied", tx));
        settle(&mut rt);
        let band = rect(&rt, "toast-band").unwrap_or_else(|| panic!("{mode:?}: a band under the toast"));
        let pill = rect(&rt, "toast").expect("the toast shows");
        let sheet = rect(&rt, "sheet").expect("the note area");
        assert_eq!(band[1] + band[3], sheet[1] + sheet[3], "{mode:?}: the band reaches the note area's foot");
        assert!(band[0] <= sheet[0] && band[0] + band[2] >= sheet[0] + sheet[2], "{mode:?}: the band spans the note area: {band:?} {sheet:?}");
        // Its 32 px fade ends 16 px above the pill, so the pill sits on solid page colour.
        assert!(band[1] + 32.0 <= pill[1] - 16.0, "{mode:?}: band {band:?}, pill {pill:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A toast and the notice centre in the part of the note area no drawer covers, at least
/// 12 px clear of the drawer's edge and of the window's, on either side, while the toast's
/// band keeps the note area's full width (RD-98, RD-104).
#[test]
fn foot_pills_stay_clear_of_a_drawer() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-foot-pills-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    for (drawer, toggle) in [("sidebar-over", "toggle-left"), ("outline-over", "toggle-right")] {
        let mut rt = garden(&dir, Mode::Preview);
        rt.set_viewport((640.0, 800.0), 1.0);
        settle(&mut rt);
        rt.update(|s, tx| {
            s.toast("Copied the whole note", tx);
            s.notice = Some("A folder named Docs is already there.".into());
        });
        press_key(&mut rt, toggle, false);
        glide(&mut rt);
        let d = rect(&rt, drawer).unwrap_or_else(|| panic!("the {drawer} is open"));
        let (from, to) = if drawer == "sidebar-over" { (d[0] + d[2], 640.0) } else { (0.0, d[0]) };
        for k in ["toast", "notice"] {
            let r = rect(&rt, k).unwrap_or_else(|| panic!("{drawer}: the {k} shows"));
            assert!(r[0] >= from + 12.0 && r[0] + r[2] <= to - 12.0, "{drawer}: the {k} {r:?} sits in x {from} to {to}, 12 px clear");
            assert!((r[0] + r[2] / 2.0 - (from + to) / 2.0).abs() < 1.0, "{drawer}: the {k} {r:?} centres in x {from} to {to}");
        }
        let band = rect(&rt, "toast-band").expect("the toast's band");
        assert!(band[0] <= 0.5 && band[0] + band[2] >= 639.5, "{drawer}: the band keeps the full width: {band:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// As the room narrows, with either drawer open or none, the toast with Undo gives up its
/// parts in one order: the key hint, then the name's end down to eight letters and "…",
/// then the name. Its text never runs under Undo or out of the pill, and Undo shows whole
/// (UNDON).
#[test]
fn the_undo_toast_never_runs_under_its_button() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-undo-fit-{}", std::process::id()));
    let long = "On slow software and the long wait for it";
    for drawer in [None, Some(("sidebar-over", "toggle-left")), Some(("outline-over", "toggle-right"))] {
        // What shows at each room: the room is not the window's width, as a docked sidebar
        // takes part of it.
        let mut stages = Vec::new();
        for w in [1280.0, 760.0, 700.0, 640.0, 600.0, 580.0, 560.0, 540.0, 520.0] {
            let mut rt = garden(&dir, Mode::Preview);
            rt.set_viewport((w, 600.0), 1.0);
            settle(&mut rt);
            rt.update(|s, tx| {
                s.delete_note();
                s.deleted.as_mut().expect("a delete to undo").name = long.into();
                s.open_file("Box/a.md", None, tx);
            });
            settle(&mut rt);
            if let Some((over, toggle)) = drawer {
                // Wide enough, the panel docks and no drawer opens.
                if w >= if over == "sidebar-over" { crate::app::SIDEBAR_DOCK_W } else { crate::app::OUTLINE_DOCK_W } {
                    continue;
                }
                press_key(&mut rt, toggle, false);
                glide(&mut rt);
                assert!(rt.find(over).is_some(), "{w}: the {over} is open");
            }
            let els = rt.elements();
            let pill = els.iter().find(|e| e.key.as_deref() == Some("toast") && !e.exiting).expect("the toast shows").rect;
            let undo = els.iter().find(|e| e.key.as_deref() == Some("toast-undo") && !e.exiting).expect("Undo shows");
            let texts: Vec<_> = els.iter().filter(|e| e.path.contains("/toast/") && !e.path.contains("toast-undo") && e.text.is_some()).collect();
            let undo_text = els.iter().find(|e| e.path.starts_with(&undo.path) && e.text.as_deref() == Some("Undo")).expect("Undo's text");
            assert!(undo_text.rect[0] >= undo.rect[0] && undo_text.rect[0] + undo_text.rect[2] <= undo.rect[0] + undo.rect[2], "{w} {drawer:?}: Undo shows whole");
            for t in &texts {
                let r = t.rect;
                assert!(r[0] + r[2] <= undo.rect[0] + 0.5, "{w} {drawer:?}: {:?} runs under Undo {:?}", t.text, undo.rect);
                assert!(r[0] >= pill[0] && r[0] + r[2] <= pill[0] + pill[2], "{w} {drawer:?}: {:?} runs out of the pill {pill:?}", t.text);
            }
            let shown: Vec<&str> = texts.iter().filter_map(|e| e.text.as_deref()).collect();
            let hint = els
                .iter()
                .any(|e| e.path.starts_with(&undo.path) && (e.key.as_deref() == Some("cap-0") || e.text.as_deref().is_some_and(|t| t.contains("Ctrl"))));
            let stage = match shown.as_slice() {
                ["Moved ", n, " to the trash"] if *n == long => if hint { 0 } else { 1 },
                ["Moved ", n, " to the trash"] => {
                    let kept = n.strip_suffix('…').unwrap_or_else(|| panic!("{w} {drawer:?}: a cut name ends in …: {n}"));
                    assert!(long.starts_with(kept) && kept.chars().count() >= 8, "{w} {drawer:?}: the name keeps its first eight letters: {n}");
                    2
                }
                ["Moved to the trash"] => 3,
                other => panic!("{w} {drawer:?}: the toast reads {other:?}"),
            };
            let room = els.iter().find(|e| e.key.as_deref() == Some("toast-row")).expect("the toast's row").rect[2] - 32.0;
            stages.push((room, stage, w));
        }
        stages.sort_by(|a, b| b.0.total_cmp(&a.0));
        for pair in stages.windows(2) {
            assert!(pair[1].1 >= pair[0].1, "{drawer:?}: a narrower room gives back a part it had given up: {pair:?}");
        }
        if drawer.is_some_and(|d| d.0 == "sidebar-over") {
            assert!(stages.iter().any(|s| s.2 == 520.0 && s.1 == 3), "at 520 with the sidebar's drawer the toast reads \"Moved to the trash\": {stages:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The notice is a pill in the toast's family (NOTCOV, PILL): on one line the toast's 30 pt
/// with round ends, as wide as its text and "Dismiss" need; a long one wraps in the room
/// with 15 pt corners. The toast band sits behind it, alone or stacked over a toast, and
/// the line being typed stays above the band.
#[test]
fn the_notice_is_a_pill_over_the_band() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-notice-pill-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| (e.rect, e.radius));
    let short = "A folder named Docs is already there.";
    let long = "A folder named An exceptionally long folder name reserved for duplicate detection An exceptionally long folder name reserved for duplicate detection is already there.";
    for mode in [Mode::Source, Mode::Preview] {
        for (w, msg) in [(1280.0, short), (1280.0, long), (640.0, short), (640.0, long)] {
            let mut rt = garden(&dir, mode);
            rt.set_viewport((w, 800.0), 1.0);
            rt.update(|s, _| s.notice = Some(msg.into()));
            settle(&mut rt);
            let ((n, radius), (x, _)) = (rect(&rt, "notice").expect("the notice shows"), rect(&rt, "notice-x").expect("its dismiss"));
            let main = rect(&rt, "doc-area").expect("the note area").0;
            assert!(n[0] >= main[0] + 16.0 - 0.5 && n[0] + n[2] <= main[0] + main[2] - 16.0 + 0.5, "{mode:?} {w}: the notice {n:?} stays in its room {main:?}");
            assert_eq!(x[3], 24.0, "{mode:?} {w}: dismiss takes a 24 pt press");
            assert!(x[0] + x[2] <= n[0] + n[2] && x[1] >= n[1] + 3.0, "{mode:?} {w}: dismiss {x:?} sits in the pill {n:?}");
            if msg == short {
                assert_eq!(n[3], 30.0, "{mode:?} {w}: one line is the toast's height");
                assert!(radius >= 15.0, "{mode:?} {w}: with round ends: {radius}");
                let t = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(short)).expect("the message");
                assert!(n[2] - t.rect[2] - x[2] <= 24.5, "{mode:?} {w}: as wide as its text and dismiss: {n:?}");
            } else {
                assert!(n[3] > 30.0, "{mode:?} {w}: a long message wraps: {n:?}");
                assert_eq!(radius, 15.0, "{mode:?} {w}: wrapped, its corners are half the one-line height");
            }
            let (band, _) = rect(&rt, "toast-band").unwrap_or_else(|| panic!("{mode:?} {w}: the band shows behind the notice"));
            assert_eq!(band[1] + 32.0 + 16.0, n[1], "{mode:?} {w}: the band is solid from 16 pt above the notice");
            rt.update(|s, tx| s.toast("Saved", tx));
            glide(&mut rt);
            let ((t, _), (n, _), (band, _)) = (rect(&rt, "toast").unwrap(), rect(&rt, "notice").unwrap(), rect(&rt, "toast-band").unwrap());
            assert_eq!(n[1] + n[3] + 8.0, t[1], "{mode:?} {w}: the notice stacks 8 pt above the toast");
            assert_eq!(band[1] + 32.0 + 16.0, n[1], "{mode:?} {w}: the band covers the stack");
        }
    }
    // In the writer the line being typed stays above the band behind a wrapped notice.
    let (mut rt, _) = crate::bench::open(&dir, &"A line of the note.\n\n".repeat(200), Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.focus_editor(tx));
    settle(&mut rt);
    key(&mut rt, Key::End, ctrl(false));
    rt.update(|s, _| s.notice = Some(long.into()));
    glide(&mut rt);
    for c in ["Z", "Z", "Z"] {
        key(&mut rt, Key::Text(c.into()), Mods::default());
    }
    glide(&mut rt);
    let (band, _) = rect(&rt, "toast-band").expect("the band");
    let (caret, _) = rect(&rt, "caret-at").expect("the caret");
    assert!(caret[1] + caret[3] <= band[1], "the line being typed clears the band: caret {caret:?}, band {band:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Esc dismisses a showing notice first, before find, zen and the switch of mode, and the
/// keyboard stays where it was; an open layer still takes Esc before it (NDIS).
#[test]
fn esc_dismisses_the_notice_first() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-notice-esc-{}", std::process::id()));
    let notice = |rt: &mut Runtime<App>| {
        rt.update(|s, _| s.notice = Some("A folder named Docs is already there.".into()));
        settle(rt);
    };
    let up = |rt: &mut Runtime<App>| {
        let mut on = false;
        rt.update_if(|s, _| {
            on = s.notice.is_some();
            false
        });
        on
    };
    for mode in [Mode::Source, Mode::Preview] {
        let mut rt = garden_shelf(&dir, mode);
        if mode == Mode::Source {
            rt.update(|s, tx| s.focus_editor(tx));
            settle(&mut rt);
        }
        let before = focused(&rt);
        notice(&mut rt);
        key(&mut rt, Key::Escape, Mods::default());
        settle(&mut rt);
        assert!(!up(&mut rt), "{mode:?}: Esc dismisses the notice");
        let mut now = mode;
        rt.update_if(|s, _| {
            now = s.mode;
            false
        });
        assert_eq!(now, mode, "{mode:?}: and leaves the mode alone");
        assert_eq!(focused(&rt), before, "{mode:?}: the keyboard stays where it was");
        // Before find: the first Esc takes the notice, the second closes find.
        key(&mut rt, Key::Command('f'), ctrl(false));
        settle(&mut rt);
        notice(&mut rt);
        key(&mut rt, Key::Escape, Mods::default());
        settle(&mut rt);
        let find_open = |rt: &mut Runtime<App>| {
            let mut open = false;
            rt.update_if(|s, _| {
                open = s.reader.find.open;
                false
            });
            open
        };
        assert!(!up(&mut rt) && find_open(&mut rt), "{mode:?}: Esc takes the notice before find");
        key(&mut rt, Key::Escape, Mods::default());
        settle(&mut rt);
        assert!(!find_open(&mut rt), "{mode:?}: the next Esc closes find");
        // Before zen mode.
        rt.update(|s, _| s.focus = true);
        notice(&mut rt);
        key(&mut rt, Key::Escape, Mods::default());
        settle(&mut rt);
        let mut zen = false;
        rt.update_if(|s, _| {
            zen = s.focus;
            false
        });
        assert!(!up(&mut rt) && zen, "{mode:?}: Esc takes the notice before zen mode");
        rt.update(|s, _| s.focus = false);
        // An open layer takes Esc first.
        notice(&mut rt);
        key(&mut rt, Key::Command('k'), ctrl(false));
        settle(&mut rt);
        assert!(rt.find("pal-input").is_some(), "{mode:?}: the palette opened");
        key(&mut rt, Key::Escape, Mods::default());
        settle(&mut rt);
        assert!(up(&mut rt) && rt.find("pal-input").is_none(), "{mode:?}: the palette takes Esc before the notice");
    }
    // One rule wherever the keyboard is on the page: the first Esc takes the notice and the
    // stop or field keeps the keyboard; the next Esc does what Esc does there.
    let places: [(&str, fn(&mut Runtime<App>)); 5] = [
        ("the search field", |rt| rt.update(|s, tx| s.open_search(tx))),
        ("the note's name", |rt| rt.update(|s, tx| s.start_rename(tx))),
        ("a new folder's name", |rt| rt.update(|s, tx| s.start_new_folder("", tx))),
        ("a tree row", |rt| rt.update(|_, tx| tx.focus("file:note.md", true))),
        ("a sidebar button", |rt| rt.update(|_, tx| tx.focus("notes-sort", true))),
    ];
    for (place, go) in places {
        let mut rt = garden_shelf(&dir, Mode::Source);
        rt.update(|s, tx| s.focus_editor(tx));
        settle(&mut rt);
        go(&mut rt);
        settle(&mut rt);
        let at = focused(&rt);
        assert!(at.is_some() && at.as_deref() != Some("editor"), "{place}: has the keyboard: {at:?}");
        notice(&mut rt);
        key(&mut rt, Key::Escape, Mods::default());
        settle(&mut rt);
        assert!(!up(&mut rt), "{place}: the first Esc dismisses the notice");
        assert_eq!(focused(&rt), at, "{place}: and keeps the keyboard");
        key(&mut rt, Key::Escape, Mods::default());
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("editor"), "{place}: the next Esc gives the note the keys");
    }
    // A click on Dismiss leaves the keyboard in the note.
    let mut rt = garden_shelf(&dir, Mode::Source);
    rt.update(|s, tx| s.focus_editor(tx));
    settle(&mut rt);
    notice(&mut rt);
    let r = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("notice-x")).expect("Dismiss").rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    assert!(!up(&mut rt), "a click on Dismiss dismisses the notice");
    assert_eq!(focused(&rt).as_deref(), Some("editor"), "and leaves the keyboard in the note");
    // The same with the keyboard in the search field.
    rt.update(|s, tx| s.open_search(tx));
    settle(&mut rt);
    notice(&mut rt);
    let r = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("notice-x")).expect("Dismiss").rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    assert!(!up(&mut rt), "a click on Dismiss dismisses the notice from the search field");
    assert_eq!(focused(&rt).as_deref(), Some("search"), "and leaves the keyboard in the search field");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Esc with Shift, Ctrl or Alt in the search field, find's field and the note does what Esc
/// does there: it dismisses a showing notice, then gives the keyboard to the note (SHESC).
/// The field gives up the keyboard on any Esc, so a modifier must not leave it nowhere.
#[test]
fn esc_with_a_modifier_is_esc_in_a_field() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-mod-esc-{}", std::process::id()));
    let notice = |rt: &mut Runtime<App>| {
        rt.update(|s, _| s.notice = Some("A folder named Docs is already there.".into()));
        settle(rt);
    };
    let state = |rt: &mut Runtime<App>| {
        let mut seen = (false, false, Mode::Source);
        rt.update_if(|s, _| {
            seen = (s.notice.is_some(), s.reader.find.open, s.mode);
            false
        });
        seen
    };
    let shift = Mods { shift: true, ..Mods::default() };
    let alt = Mods { alt: true, ..Mods::default() };
    for mode in [Mode::Source, Mode::Preview] {
        let note = if mode == Mode::Source { "editor" } else { "note-keys" };
        for m in [shift, ctrl(false), alt] {
            let mut rt = garden(&dir, mode);
            if mode == Mode::Source {
                rt.update(|s, tx| s.focus_editor(tx));
                settle(&mut rt);
            }
            rt.update(|s, tx| s.open_search(tx));
            settle(&mut rt);
            notice(&mut rt);
            key(&mut rt, Key::Escape, m);
            assert!(!state(&mut rt).0, "{mode:?} {m:?}: Esc in the search field dismisses the notice");
            assert_eq!(focused(&rt).as_deref(), Some("search"), "{mode:?} {m:?}: and the search field keeps the keyboard");
            key(&mut rt, Key::Escape, m);
            assert_eq!(focused(&rt).as_deref(), Some(note), "{mode:?} {m:?}: the next Esc gives the note the keyboard");
            key(&mut rt, Key::Command('f'), ctrl(false));
            notice(&mut rt);
            key(&mut rt, Key::Escape, m);
            assert_eq!(state(&mut rt), (false, true, mode), "{mode:?} {m:?}: Esc in find's field dismisses the notice and keeps find");
            assert_eq!(focused(&rt).as_deref(), Some("find-input"), "{mode:?} {m:?}: and find's field keeps the keyboard");
            key(&mut rt, Key::Escape, m);
            assert_eq!(state(&mut rt), (false, false, mode), "{mode:?} {m:?}: the next Esc closes find");
            assert_eq!(focused(&rt).as_deref(), Some(note), "{mode:?} {m:?}: and gives the note the keyboard");
            if mode == Mode::Source {
                notice(&mut rt);
                key(&mut rt, Key::Escape, m);
                assert_eq!(state(&mut rt), (false, false, mode), "{m:?}: Esc in the note dismisses the notice first");
                assert_eq!(focused(&rt).as_deref(), Some("editor"), "{m:?}: and the note keeps the keyboard");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// MODESC2: Esc with Shift, Ctrl or Alt does what plain Esc does wherever Esc does
/// something: the Search drawer's field, a backlink, a result in the drawer, the outline, a sidebar
/// row, a panel tab, the name and new folder fields, the palette. Each place is set up
/// afresh for each key, and what is open, where the keyboard is and what is being named
/// after it must match plain Esc's.
#[test]
fn esc_with_a_modifier_is_esc_everywhere() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-modesc2-{}", std::process::id()));
    type Setup = fn(&mut Runtime<App>);
    let places: [(&str, Mode, Setup); 10] = [
        ("the Search drawer's field", Mode::Source, |rt| {
            rt.set_viewport((640.0, 480.0), 1.0);
            settle(rt);
            rt.update(|s, tx| s.focus_editor(tx));
            key(rt, Key::Command('f'), ctrl(true));
            key(rt, Key::Text("text".into()), Mods::default());
        }),
        ("a backlink", Mode::Preview, |rt| {
            rt.update(|_, tx| tx.focus("bl-0", true));
            settle(rt);
        }),
        ("the outline", Mode::Preview, |rt| {
            rt.update(|_, tx| tx.focus("ol-1", true));
            settle(rt);
        }),
        ("a result in the drawer", Mode::Source, |rt| {
            rt.set_viewport((640.0, 480.0), 1.0);
            settle(rt);
            rt.update(|s, tx| {
                s.query = rune::TextEdit::new("#");
                s.open_layer(crate::layer::Layer::Drawer(crate::app::Drawer::Sidebar), tx);
            });
            settle(rt);
            rt.update(|_, tx| tx.focus("res-tag:kept", true));
            settle(rt);
        }),
        ("a sidebar row", Mode::Source, |rt| {
            rt.update(|s, tx| tx.focus(s.sidebar_stop(), true));
            settle(rt);
        }),
        ("a sidebar button", Mode::Preview, |rt| {
            rt.update(|_, tx| tx.focus("notes-sort", true));
            settle(rt);
        }),
        ("the tags button in the drawer", Mode::Preview, |rt| {
            rt.set_viewport((640.0, 480.0), 1.0);
            settle(rt);
            rt.update(|s, tx| s.open_layer(crate::layer::Layer::Drawer(crate::app::Drawer::Sidebar), tx));
            settle(rt);
            rt.update(|_, tx| tx.focus("foot-tags", true));
            settle(rt);
        }),
        ("the name field", Mode::Source, |rt| {
            rt.update(|s, tx| s.start_rename(tx));
            settle(rt);
        }),
        ("the new folder's field", Mode::Source, |rt| {
            rt.update(|s, tx| s.start_new_folder("", tx));
            settle(rt);
        }),
        ("the palette", Mode::Source, |rt| {
            rt.update(|s, tx| s.open_palette(crate::app::PalMode::Files, tx));
            settle(rt);
        }),
    ];
    let state = |rt: &mut Runtime<App>| {
        let mut seen = String::new();
        rt.update_if(|s, _| {
            let layers: Vec<_> = s.open_layers().map(crate::layer::Layer::kind).collect();
            seen = format!("layers {layers:?}, naming {} {}, find {}, {:?}, query {:?}", s.renaming.is_some(), s.new_folder.is_some(), s.reader.find.open, s.mode, s.query.text);
            false
        });
        (seen, focused(rt))
    };
    let shift = Mods { shift: true, ..Mods::default() };
    let alt = Mods { alt: true, ..Mods::default() };
    for (place, mode, setup) in places {
        let mut want = None;
        for m in [Mods::default(), shift, ctrl(false), alt] {
            let mut rt = garden_shelf(&dir, mode);
            setup(&mut rt);
            let before = state(&mut rt);
            assert!(before.1.as_deref().is_some_and(|k| k != "editor" && k != "note-keys"), "{place}: the setup puts the keyboard there: {before:?}");
            key(&mut rt, Key::Escape, m);
            let after = state(&mut rt);
            match &want {
                None => {
                    assert_ne!(before, after, "{place}: Esc does something there");
                    want = Some(after);
                }
                Some(w) => assert_eq!(&after, w, "{place}: Esc with {m:?} does what Esc does"),
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// DRESC: in a drawer the first Esc dismisses a showing message and the keyboard stays where
/// it was in the drawer; the next Esc closes the drawer. From a row, a panel tab, the Search
/// field and the outline's drawer, at 640 wide. A modal layer still takes Esc first: over
/// the palette, Esc closes the palette and the message stays.
#[test]
fn in_a_drawer_esc_takes_the_message_first() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-dresc-{}", std::process::id()));
    use crate::app::Drawer;
    let state = |rt: &mut Runtime<App>| {
        let mut seen = (false, vec![]);
        rt.update_if(|s, _| {
            seen = (s.notice.is_some(), s.open_layers().map(crate::layer::Layer::kind).collect::<Vec<_>>());
            false
        });
        seen
    };
    let places: [(&str, Drawer, Option<&str>); 6] = [
        ("a row", Drawer::Sidebar, Some("file:note.md")),
        ("a button", Drawer::Sidebar, Some("foot-settings")),
        ("a sidebar sort button", Drawer::Sidebar, Some("notes-sort")),
        ("the Search field", Drawer::Sidebar, Some("search")),
        ("the drawer itself", Drawer::Sidebar, None),
        ("the outline's drawer", Drawer::Outline, Some("ol-1")),
    ];
    // Esc with Shift, Ctrl or Alt is Esc from every one of them too.
    let first = [Mods::default(), Mods { shift: true, ..Mods::default() }, Mods { cmd: true, ..Mods::default() }, Mods { alt: true, ..Mods::default() }];
    for ((place, drawer, at), esc) in places.into_iter().flat_map(|p| first.map(|m| (p, m))) {
        let place = format!("{place}, Esc with {esc:?}");
        let mut rt = garden_shelf(&dir, Mode::Source);
        rt.set_viewport((640.0, 800.0), 1.0);
        settle(&mut rt);
        rt.update(|s, tx| s.open_layer(crate::layer::Layer::Drawer(drawer), tx));
        settle(&mut rt);
        if let Some(k) = at {
            if k == "search" {
                rt.update(|s, tx| s.open_search(tx));
                settle(&mut rt);
            }
            rt.update(|_, tx| tx.focus(k, true));
            settle(&mut rt);
        }
        let held = focused(&rt);
        assert!(at.is_none() || held.as_deref() == at, "{place}: the setup puts the keyboard there: {held:?}");
        rt.update(|s, _| s.notice = Some("A folder named Docs is already there.".into()));
        settle(&mut rt);
        let open = crate::layer::Kind::Drawer(drawer);
        assert_eq!(state(&mut rt), (true, vec![open]), "{place}: the message shows over the open drawer");
        key(&mut rt, Key::Escape, esc);
        assert_eq!(state(&mut rt), (false, vec![open]), "{place}: the first Esc dismisses the message and the drawer stays");
        assert_eq!(focused(&rt), held, "{place}: and the keyboard stays where it was");
        key(&mut rt, Key::Escape, Mods::default());
        assert_eq!(state(&mut rt), (false, vec![]), "{place}: the next Esc closes the drawer");
    }
    // The palette is no drawer: it takes Esc before the message.
    let mut rt = garden_shelf(&dir, Mode::Source);
    rt.update(|s, tx| s.open_palette(crate::app::PalMode::Files, tx));
    settle(&mut rt);
    rt.update(|s, _| s.notice = Some("A folder named Docs is already there.".into()));
    settle(&mut rt);
    key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(state(&mut rt), (true, vec![]), "Esc closes the palette and leaves the message");
    let _ = std::fs::remove_dir_all(&dir);
}

/// MODESC: on the note in preview, Esc with Shift, Ctrl or Alt runs the reader's Esc order
/// as Esc does: a showing notice goes, then find closes, then zen ends, staying in preview.
#[test]
fn esc_with_a_modifier_is_esc_on_the_reader_note() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-modesc-{}", std::process::id()));
    let state = |rt: &mut Runtime<App>| {
        let mut seen = (false, false, false, Mode::Source);
        rt.update_if(|s, _| {
            seen = (s.notice.is_some(), s.reader.find.open, s.focus, s.mode);
            false
        });
        seen
    };
    for m in [Mods { shift: true, ..Mods::default() }, ctrl(false), Mods { alt: true, ..Mods::default() }] {
        let mut rt = garden(&dir, Mode::Preview);
        key(&mut rt, Key::Command('f'), ctrl(false));
        rt.update(|s, tx| {
            s.notice = Some("A folder named Docs is already there.".into());
            s.focus = true;
            s.keys_to_note(tx);
        });
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("note-keys"), "{m:?}: the note has the keyboard");
        key(&mut rt, Key::Escape, m);
        assert_eq!(state(&mut rt), (false, true, true, Mode::Preview), "{m:?}: Esc dismisses the notice first");
        key(&mut rt, Key::Escape, m);
        assert_eq!(state(&mut rt), (false, false, true, Mode::Preview), "{m:?}: then closes find");
        key(&mut rt, Key::Escape, m);
        assert_eq!(state(&mut rt), (false, false, false, Mode::Preview), "{m:?}: then leaves zen");
        key(&mut rt, Key::Escape, m);
        assert_eq!(state(&mut rt), (false, false, false, Mode::Preview), "{m:?}: and stays in preview");
        assert_eq!(focused(&rt).as_deref(), Some("note-keys"), "{m:?}: keeping note focus");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A long name being typed in the title bar stays in the title's room: the field stops at
/// the room less ".md", the name scrolls inside it, and the caret and ".md" stay in view, at
/// 640 and 1280, in both modes. A short name keeps its own small field (RENFIT).
#[test]
fn a_long_name_stays_in_the_title_bar() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-rename-fit-{}", std::process::id()));
    let el = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).unwrap_or_else(|| panic!("no {k}"));
    let long = "A very long name for a note that keeps going and going on and on past every edge there is";
    for mode in [Mode::Source, Mode::Preview] {
        for w in [640.0, 1280.0] {
            let mut rt = garden(&dir, mode);
            rt.set_viewport((w, 800.0), 1.0);
            rt.update(|s, tx| s.start_rename(tx));
            settle(&mut rt);
            key(&mut rt, Key::Text("A".into()), Mods::default());
            settle(&mut rt);
            let short = el(&rt, "rename-box").rect;
            for c in long.chars().skip(1) {
                key(&mut rt, Key::Text(c.to_string()), Mods::default());
            }
            settle(&mut rt);
            let (title, field) = (el(&rt, "title").rect, el(&rt, "rename"));
            let room = title[0] + title[2];
            assert!(rt.elements().into_iter().all(|e| e.text.as_deref() != Some(".md") || e.rect[1] >= 40.0), "rename crumb omits .md");
            assert_eq!(field.text.as_deref(), Some(long), "{mode:?} {w}: the name was typed");
            assert!(el(&rt, "rename-box").rect[0] + el(&rt, "rename-box").rect[2] <= room, "{mode:?} {w}: the field stays in the title's room, to x {room}");
            let caret = field.caret.expect("the field's caret");
            assert!(caret[0] >= field.rect[0] && caret[0] + caret[2] <= field.rect[0] + field.rect[2], "{mode:?} {w}: the caret {caret:?} shows in the field {:?}", field.rect);
            assert!((short[2] - (56.0 + 18.0)).abs() < 0.1, "{mode:?} {w}: a one-letter name keeps the field's least width: {short:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// In Folder mode the Open shelf and resize handle are omitted from the sidebar, and `label-vault`
/// is a plain non-folding caption row while `tabs-menu-btn` lives beside the top-bar file name.
#[test]
fn folder_mode_sidebar_omits_shelf_fold_and_handle() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-label-fold-{}", std::process::id()));
    let expanded = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).and_then(|e| e.expanded);
    let mut rt = garden_shelf(&dir, Mode::Preview);
    assert!(rt.find("shelf").is_none(), "Folder mode omits the Open shelf");
    assert!(rt.find("label-shelf").is_none(), "Folder mode omits label-shelf");
    assert!(rt.find("handle").is_none(), "Folder mode omits the split handle");
    assert_eq!(expanded(&rt, "label-vault"), None, "label-vault does not fold in Folder mode");
    assert!(rt.find("tabs-menu-btn").is_some(), "top bar mounts tabs-menu-btn");
    // Even if state.json had a stored fold, Folder mode never collapses the vault tree.
    rt.update(|s, _| s.persist.sidebar.folded = Some(crate::sidebar::Section::Vault));
    settle(&mut rt);
    assert!(rt.find("tree").is_some(), "vault tree stays visible in Folder mode");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The shelf tabs from top to bottom as drawn (Note mode), once the ones that moved have glided to their places.
fn tab_order(rt: &mut Runtime<App>) -> Vec<String> {
    for _ in 0..40 {
        rt.frame(DT);
    }
    let mut tabs: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("tab:") || k.starts_with("note:")))
        .collect();
    tabs.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    tabs.into_iter().filter_map(|e| e.key).collect()
}

/// `garden` with three Folder-mode tabs (`note.md`, `Box/a.md`, `Box/b.md`) and `active` shown.
fn three_tabs(dir: &std::path::Path, active: &'static str) -> Runtime<App> {
    let mut rt = garden(dir, Mode::Preview);
    rt.update(move |s, tx| {
        s.open_file("Box/a.md", None, tx);
        s.open_file("Box/b.md", None, tx);
        s.open_file(active, None, tx);
    });
    settle(&mut rt);
    rt
}

/// Note-mode runtime with the Open shelf visible in the sidebar, opening `files` (`(rel_path, body)`)
/// in order and activating index `active`. Returns `(rt, row_keys, canonical_paths)`.
fn note_shelf(
    dir: &std::path::Path,
    files: &[(&str, &str)],
    active: usize,
    mode: Mode,
) -> (Runtime<App>, Vec<String>, Vec<std::path::PathBuf>) {
    let _ = std::fs::remove_dir_all(dir);
    let loose = dir.join("loose");
    std::fs::create_dir_all(&loose).unwrap();
    let mut paths = Vec::new();
    for (rel, body) in files {
        let p = loose.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, body).unwrap();
        paths.push(p.canonicalize().unwrap());
    }
    // SAFETY: callers hold `crate::scroll_tests::ENV`.
    unsafe {
        std::env::set_var("HOME", dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        std::env::set_var("XDG_STATE_HOME", dir.join("state"));
    }
    let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
    rt.on_key = Some(crate::keys::on_key);
    rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
    let ps = paths.clone();
    rt.update(move |s, tx| {
        assert!(s.start_note(&ps[0]));
        for p in &ps[1..] {
            s.open_note(p);
        }
        s.open_note(&ps[active]);
        s.mode = mode;
        s.toggle_focus(tx);
        s.toggle_left(tx);
    });
    for _ in 0..30 {
        rt.frame(DT);
    }
    let keys = paths.iter().map(|p| crate::folders::row_key("note", &p.to_string_lossy())).collect();
    (rt, keys, paths)
}

fn note_shelf_three(dir: &std::path::Path, active: usize) -> (Runtime<App>, Vec<String>, Vec<std::path::PathBuf>) {
    note_shelf(
        dir,
        &[("note.md", "# Note\n"), ("Box/a.md", "# A\n"), ("Box/b.md", "# B\n")],
        active,
        Mode::Preview,
    )
}

fn note_sectioned(dir: &std::path::Path, mode: Mode, active: usize) -> (Runtime<App>, Vec<String>, Vec<std::path::PathBuf>) {
    note_shelf(
        dir,
        &[("note.md", "# Head\n\nBody.\n"), ("Box/many.md", SECTIONS), ("Box/none.md", "## Only an H2\n\nText.\n")],
        active,
        mode,
    )
}

fn notes_and_active(rt: &mut Runtime<App>) -> (Vec<std::path::PathBuf>, Option<std::path::PathBuf>) {
    let mut out = None;
    rt.update_if(|s, _| {
        out = Some((s.notes.clone(), s.note_path()));
        false
    });
    out.unwrap()
}

fn rect_of(rt: &Runtime<App>, k: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect).unwrap_or_else(|| panic!("no {k}"))
}

/// Drags the tab keyed `tab` by `dy` in six steps; Esc before the release when `esc`.
fn drag_tab(rt: &mut Runtime<App>, tab: &str, dx: f32, dy: f32, esc: bool) {
    let r = rect_of(rt, tab);
    let (x, y) = (r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for i in 1..=6 {
        rt.pointer_move(x + dx * i as f32 / 6.0, y + dy * i as f32 / 6.0);
        rt.frame(DT);
    }
    if esc {
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(DT);
    }
    rt.pointer_up(x + dx, y + dy);
    for _ in 0..30 {
        rt.frame(DT);
    }
}

fn tabs_and_active(rt: &mut Runtime<App>) -> (Vec<String>, Option<String>) {
    let mut out = None;
    rt.update_if(|s, _| {
        out = Some((s.tabs.clone(), s.active.clone()));
        false
    });
    out.unwrap()
}

/// SB-21: in Note mode, a tab dragged down two places, or up past the top, lands there, and the
/// active tab and the keyboard stay as they were. A press that does not move is a click.
#[test]
fn a_dragged_tab_moves() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-drag-{}", std::process::id()));
    let (mut rt, k, p) = note_shelf_three(&dir, 1);
    assert_eq!(tab_order(&mut rt), [k[0].clone(), k[1].clone(), k[2].clone()]);
    rt.update(|_, tx| tx.focus(crate::focus::NOTE, false));
    settle(&mut rt);
    let before = focused(&rt);
    drag_tab(&mut rt, &k[0], 0.0, 82.0, false);
    assert_eq!(tab_order(&mut rt), [k[1].clone(), k[2].clone(), k[0].clone()], "down two places");
    assert_eq!(notes_and_active(&mut rt), (vec![p[1].clone(), p[2].clone(), p[0].clone()], Some(p[1].clone())), "order updated, active stays");
    assert_eq!(focused(&rt), before, "the keyboard stays where it was");
    drag_tab(&mut rt, &k[2], 0.0, -500.0, false);
    assert_eq!(tab_order(&mut rt), [k[2].clone(), k[1].clone(), k[0].clone()], "up past the top: first");
    drag_tab(&mut rt, &k[0], 0.0, 2.0, false);
    assert_eq!(tab_order(&mut rt), [k[2].clone(), k[1].clone(), k[0].clone()], "a press that does not move moves nothing");
    assert_eq!(notes_and_active(&mut rt).1, Some(p[0].clone()), "it is a click: the tab is shown");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-21: while it is lifted the tab follows the pointer and the tabs it passes step aside;
/// Esc puts it back, and the release that follows moves nothing.
#[test]
fn esc_puts_a_lifted_tab_back() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-esc-{}", std::process::id()));
    let (mut rt, k, _) = note_shelf_three(&dir, 0);
    let (a, b) = (rect_of(&rt, &k[1]), rect_of(&rt, &k[0]));
    let (x, y) = (b[0] + 40.0, b[1] + b[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for i in 1..=6 {
        rt.pointer_move(x, y + 45.0 * i as f32 / 6.0);
        rt.frame(DT);
    }
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!((rect_of(&rt, &k[0])[1] - (b[1] + 45.0)).abs() < 0.5, "the lifted tab follows the pointer");
    assert!((rect_of(&rt, &k[1])[1] - b[1]).abs() < 0.5, "the tab it passed stepped up into its place: {:?} from {a:?}", rect_of(&rt, &k[1]));
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.pointer_up(x, y + 45.0);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert_eq!(tab_order(&mut rt), [k[0].clone(), k[1].clone(), k[2].clone()], "Esc put it back");
    assert_eq!((rect_of(&rt, &k[0]), rect_of(&rt, &k[1])), (b, a), "both in their places");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-85: Alt+Down and Alt+Up move the focused tab a place, the keyboard stays on it, and
/// at an end it stays put.
#[test]
fn alt_arrows_move_a_tab() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-alt-{}", std::process::id()));
    let (mut rt, k, p) = note_shelf_three(&dir, 2);
    let alt = Mods { alt: true, ..Mods::default() };
    let k0 = k[0].clone();
    rt.update(move |_, tx| tx.focus(k0, true));
    settle(&mut rt);
    key(&mut rt, Key::Down, alt);
    assert_eq!(tab_order(&mut rt), [k[1].clone(), k[0].clone(), k[2].clone()], "Alt+Down moves it down a place");
    assert_eq!(focused(&rt).as_deref(), Some(k[0].as_str()), "the keyboard stays on it");
    key(&mut rt, Key::Up, alt);
    key(&mut rt, Key::Up, alt);
    assert_eq!(tab_order(&mut rt), [k[0].clone(), k[1].clone(), k[2].clone()], "Alt+Up moves it back, and stops at the top");
    assert_eq!(focused(&rt).as_deref(), Some(k[0].as_str()));
    assert_eq!(notes_and_active(&mut rt).1, Some(p[2].clone()), "the active tab stays");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-86, SB-20: Delete or Backspace on a focused tab closes it, and the keyboard goes to the
/// tab that takes its place: the one above, or below for the first. Closing the active tab
/// shows the one above.
#[test]
fn delete_closes_the_focused_tab() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-delete-{}", std::process::id()));
    let (mut rt, k, p) = note_shelf_three(&dir, 2);
    let k1 = k[1].clone();
    rt.update(move |_, tx| tx.focus(k1, true));
    settle(&mut rt);
    key(&mut rt, Key::Delete, Mods::default());
    assert_eq!(tab_order(&mut rt), [k[0].clone(), k[2].clone()]);
    assert_eq!(focused(&rt).as_deref(), Some(k[0].as_str()), "the keyboard goes to the tab above");
    assert_eq!(notes_and_active(&mut rt).1, Some(p[2].clone()), "closing another tab leaves the active one");
    let k2 = k[2].clone();
    rt.update(move |_, tx| tx.focus(k2, true));
    settle(&mut rt);
    key(&mut rt, Key::Backspace, Mods::default());
    assert_eq!(notes_and_active(&mut rt), (vec![p[0].clone()], Some(p[0].clone())), "the active tab closed: the one above shows");
    assert_eq!(focused(&rt).as_deref(), Some(k[0].as_str()), "Note-mode shelf stays open with focus on remaining tab");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-20: closing the active tab by its "×" or a middle click shows the tab above it, or the
/// one below when it was first.
#[test]
fn a_closed_tab_hands_over_to_the_one_above() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-close-{}", std::process::id()));
    let (mut rt, k, p) = note_shelf_three(&dir, 1);
    let close = |rt: &mut Runtime<App>, tab: &str| {
        let x = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("x") && e.path.split('/').any(|s| s == tab)).expect("its close button").rect;
        press(rt, (x[0] + x[2] / 2.0, x[1] + x[3] / 2.0), false);
    };
    rt.update(|_, tx| tx.focus(crate::focus::NOTE, false));
    settle(&mut rt);
    close(&mut rt, &k[1]);
    assert_eq!(notes_and_active(&mut rt), (vec![p[0].clone(), p[2].clone()], Some(p[0].clone())), "the tab above shows");
    assert_eq!(focused(&rt).as_deref(), Some(crate::focus::NOTE), "the keyboard in the closed note goes to the one shown");
    let k2 = k[2].clone();
    rt.update(move |_, tx| tx.focus(k2, false));
    settle(&mut rt);
    let t = rect_of(&rt, &k[0]);
    rt.pointer_move(t[0] + 40.0, t[1] + 10.0);
    rt.button_down(t[0] + 40.0, t[1] + 10.0, rune::PointerButton::Middle);
    rt.button_up(t[0] + 40.0, t[1] + 10.0, rune::PointerButton::Middle);
    settle(&mut rt);
    assert_eq!(notes_and_active(&mut rt), (vec![p[2].clone()], Some(p[2].clone())), "the first closed by a middle click: the one below shows");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-24: when the active tab changes in Note mode, the shelf scrolls just far enough to show it.
#[test]
fn the_shelf_scrolls_to_the_active_tab() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-scroll-{}", std::process::id()));
    let mut specs: Vec<(String, &'static str)> = vec![("note.md".into(), "# N\n")];
    for i in 1..=14 {
        specs.push((format!("n{i}.md"), "# N\n"));
    }
    let refs: Vec<(&str, &str)> = specs.iter().map(|(a, b)| (a.as_str(), *b)).collect();
    let (mut rt, k, p) = note_shelf(&dir, &refs, 0, Mode::Preview);
    rt.set_viewport((1280.0, 420.0), 1.0);
    let last = p[specs.len() - 1].clone();
    rt.update(move |s, _| { s.open_note(&last); });
    for _ in 0..40 {
        rt.frame(DT);
    }
    let shows = |rt: &Runtime<App>, tab: &str| {
        let (scroll, r) = (rect_of(rt, "shelf-scroll"), rect_of(rt, tab));
        r[1] >= scroll[1] - 0.5 && r[1] + r[3] <= scroll[1] + scroll[3] + 0.5
    };
    assert!(!shows(&rt, &k[0]), "more tabs than fit: the first is out of view");
    assert!(shows(&rt, &k[specs.len() - 1]), "the last opened shows");
    let p0 = p[0].clone();
    rt.update(move |s, _| { s.open_note(&p0); });
    for _ in 0..40 {
        rt.frame(DT);
    }
    assert!(shows(&rt, &k[0]), "the shelf scrolled up to it");
    let p8 = p[8].clone();
    rt.update(move |s, _| { s.open_note(&p8); });
    for _ in 0..40 {
        rt.frame(DT);
    }
    assert!(shows(&rt, &k[8]), "and down to a tab below");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The open folder's root.
fn dir_root(s: &App) -> std::path::PathBuf {
    s.vault.as_ref().map(|v| v.path.clone()).expect("a folder")
}

/// SB-115, SB-130: deleting the active note closes its tab by SB-20's rule, and Undo puts the
/// tab back at its place, active again.
#[test]
fn undo_puts_a_tab_back_at_its_place() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-undo-{}", std::process::id()));
    let mut rt = three_tabs(&dir, "Box/a.md");
    rt.update(|s, _| s.delete_note());
    settle(&mut rt);
    rt.update(|s, _| s.writer.wait(std::time::Duration::from_secs(5)));
    assert_eq!(tabs_and_active(&mut rt), (vec!["note.md".into(), "Box/b.md".into()], Some("note.md".into())), "the tab above shows");
    rt.update(|s, tx| s.undo_delete(tx));
    settle(&mut rt);
    rt.update(|s, _| s.writer.wait(std::time::Duration::from_secs(5)));
    assert_eq!(tabs_and_active(&mut rt), (vec!["note.md".into(), "Box/a.md".into(), "Box/b.md".into()], Some("Box/a.md".into())), "back in its place and shown");
    let _ = std::fs::remove_dir_all(&dir);
}

/// In Folder mode the top-bar open tabs dropdown formats each tab like the breadcrumb (`dir / name.md`),
/// disambiguating same-named notes by their folder and keeping long names cleanly left of the close button.
#[test]
fn a_tab_shows_its_name_over_its_folder() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-names-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Preview);
    let deep = "Quarterly planning/for every team/across every region";
    let long = "A moderately long but perfectly normal note title about planning";
    let root = dir.join("notes");
    for p in ["Box/note.md".to_string(), format!("{deep}/{long}.md")] {
        std::fs::create_dir_all(root.join(&p).parent().unwrap()).unwrap();
        std::fs::write(root.join(&p), "# N\n").unwrap();
    }
    let open = format!("{deep}/{long}.md");
    rt.update(move |s, tx| {
        s.open_vault(dir_root(s), tx);
        s.open_file("note.md", None, tx);
        s.open_file("Box/note.md", None, tx);
        s.open_file(&open, None, tx);
        s.open_menu(crate::layer::MenuOf::OpenTabs, (120.0, 44.0), tx);
    });
    settle(&mut rt);
    let texts = |rt: &Runtime<App>, item: &str| -> Vec<(String, [f32; 4])> {
        let mut out: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.path.split('/').any(|s| s == item))
            .filter_map(|e| e.text.map(|t| (t, e.rect)))
            .collect();
        out.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        out
    };
    let words = |rt: &Runtime<App>, item: &str| texts(rt, item).into_iter().map(|(t, _)| t).collect::<Vec<_>>();
    assert_eq!(words(&rt, "tabs-item:tab:note.md"), ["note"], "root note formatted like top bar without .md");
    assert_eq!(words(&rt, "tabs-item:tab:Box|note.md"), ["Box", "/", "note"], "nested note disambiguated by folder without .md");
    let raw_key = crate::folders::row_key("tab", &format!("{deep}/{long}.md"));
    let item_key = format!("tabs-item:{raw_key}");
    let close_key = format!("tabs-close:{raw_key}");
    let tab = rect_of(&rt, &item_key);
    let x = rect_of(&rt, &close_key);
    let parts = texts(&rt, &item_key);
    assert_eq!(parts.len(), 3, "folder, slash, name: {parts:?}");
    for (t, r) in &parts {
        assert!(r[0] >= tab[0] && r[0] + r[2] <= x[0] + 0.5, "'{t}' {r:?} stays left of the close button {x:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A note with three H1s, a Setext heading and an H1 in a code block, which neither counts.
const SECTIONS: &str = "# One\n\nText.\n\n```\n# Not a heading\n```\n\nSetext\n======\n\n# Two\n\n## Under two\n\nText.\n\n# Three\n\nEnd.\n";

/// The count a tab's caption ends with, if any.
fn sections_of(rt: &Runtime<App>, tab: &str) -> Option<String> {
    let all = rt.elements();
    let sec = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some("sections") && e.path.split('/').any(|s| s == tab))?;
    if let Some(t) = &sec.text {
        return Some(t.clone());
    }
    let mut parts: Vec<_> = all.iter().filter(|e| !e.exiting && e.text.is_some() && e.path.starts_with(&sec.path) && e.path != sec.path).collect();
    parts.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    Some(parts.into_iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join(" "))
}

/// SB-17, SB-27: in Note mode the active tab's caption counts its note's H1s, "1 section" for one
/// and nothing for none. A Setext heading and an H1 in a code block do not count, and no other
/// tab has the count.
#[test]
fn the_active_tab_counts_its_sections() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-count-{}", std::process::id()));
    let (mut rt, k, p) = note_sectioned(&dir, Mode::Preview, 1);
    assert_eq!(sections_of(&rt, &k[1]).as_deref(), Some("· 3 sections"));
    assert_eq!((sections_of(&rt, &k[0]), sections_of(&rt, &k[2])), (None, None), "no other tab has a count");
    let p0 = p[0].clone();
    rt.update(move |s, _| { s.open_note(&p0); });
    settle(&mut rt);
    assert_eq!(sections_of(&rt, &k[0]).as_deref(), Some("· 1 section"));
    assert_eq!(sections_of(&rt, &k[1]), None);
    let p2 = p[2].clone();
    rt.update(move |s, _| { s.open_note(&p2); });
    settle(&mut rt);
    assert_eq!(sections_of(&rt, &k[2]), None, "a note with no H1 has no count");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The outline's entries under the active tab, top to bottom, by their text.
fn entries(rt: &Runtime<App>) -> Vec<String> {
    let all = rt.elements();
    let mut rows: Vec<_> = all.iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("toc:"))).collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows.into_iter().filter_map(|r| all.iter().find(|e| e.text.is_some() && e.path.starts_with(&r.path) && e.path != r.path).and_then(|e| e.text.clone())).collect()
}

/// Clicks the middle of the element keyed `k`, left of any button it holds.
fn click(rt: &mut Runtime<App>, k: &str) {
    let r = rect_of(rt, k);
    press(rt, (r[0] + 30.0, r[1] + r[3] / 2.0), false);
}

/// SB-25, SB-26, SB-27, SB-30: in Note mode every tab starts folded; a click on the active tab
/// folds its H1s out under it, indented beside a guide line, and the next folds them back.
#[test]
fn the_active_tab_folds_its_outline_out() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-fold-{}", std::process::id()));
    let (mut rt, k, _) = note_sectioned(&dir, Mode::Preview, 1);
    assert!(entries(&rt).is_empty(), "the outline starts folded");
    let before = focused(&rt);
    click(&mut rt, &k[1]);
    assert_eq!(entries(&rt), ["One", "Two", "Three"], "its H1s, in order");
    assert_eq!(focused(&rt), before, "the keyboard stays where it was");
    let (tab, toc, first) = (rect_of(&rt, &k[1]), rect_of(&rt, "toc"), rect_of(&rt, "toc:0"));
    assert!(toc[1] >= tab[1] + tab[3] && toc[1] - (tab[1] + tab[3]) <= 5.0, "right under its tab: {toc:?} under {tab:?}");
    assert!((toc[0] + 0.5 - 20.0).abs() < 0.5, "its guide on the icon axis, 20 pt from the sidebar's edge: {toc:?}, tab {tab:?}");
    assert!(first[0] - 5.0 > toc[0] + 1.0, "the entry's 5 pt focus ring clears the 1 pt guide line: entry {first:?}, toc {toc:?}");
    assert!(first[3] >= 24.0, "an entry is a pointer target: {first:?}");
    assert!(rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("toc:"))).all(|e| e.fill.a == 0.0), "no entry is filled");
    let next = rect_of(&rt, &k[2]);
    assert!(next[1] >= toc[1] + toc[3], "the next tab moved down under it");
    click(&mut rt, &k[1]);
    assert!(entries(&rt).is_empty(), "the next click folds it back");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-26: a click on another tab only switches to it and folds the outline that was out;
/// back on the first tab it is folded still. Closing the tab folds it too.
#[test]
fn switching_tabs_folds_the_outline() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-switch-{}", std::process::id()));
    let (mut rt, k, p) = note_sectioned(&dir, Mode::Preview, 1);
    click(&mut rt, &k[1]);
    assert_eq!(entries(&rt).len(), 3);
    click(&mut rt, &k[0]);
    assert!(entries(&rt).is_empty(), "the other tab shows, its outline folded");
    click(&mut rt, &k[1]);
    assert!(entries(&rt).is_empty(), "a click back only switches: the outline stays folded");
    click(&mut rt, &k[1]);
    assert_eq!(entries(&rt).len(), 3);
    let p1 = p[1].clone();
    let p1b = p[1].clone();
    rt.update(move |s, _| s.close_note(&p1));
    settle(&mut rt);
    rt.update(move |s, _| { s.open_note(&p1b); });
    settle(&mut rt);
    assert!(entries(&rt).is_empty(), "closed and opened again: folded");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-22: a drag that lifts a tab folds the outline back, and a tab lifted from under it stays
/// under the pointer as the tabs above close up.
#[test]
fn a_lift_folds_the_outline() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-lift-{}", std::process::id()));
    let (mut rt, k, _) = note_sectioned(&dir, Mode::Preview, 1);
    click(&mut rt, &k[1]);
    assert_eq!(entries(&rt).len(), 3);
    let b = rect_of(&rt, &k[2]);
    let (x, y) = (b[0] + 40.0, b[1] + b[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for i in 1..=6 {
        rt.pointer_move(x, y - 30.0 * i as f32 / 6.0);
        rt.frame(DT);
    }
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(entries(&rt).is_empty(), "the lift folded the outline");
    let held = rect_of(&rt, &k[2]);
    assert!((held[1] - (b[1] - 30.0)).abs() < 0.5, "the lifted tab stays under the pointer: at {} for {}", held[1], b[1] - 30.0);
    rt.pointer_up(x, y - 30.0);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert_eq!(tab_order(&mut rt), [k[0].clone(), k[1].clone(), k[2].clone()], "30 points up over the folded shelf: its own place");
    assert!(entries(&rt).is_empty(), "the drop leaves the outline folded");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-29, VER-32: in preview the entry of the section at the view's top is in the accent, none
/// above the first H1, and it follows a wheel scroll through its live colour with no view run.
#[test]
fn the_current_entry_follows_the_scroll() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-follow-{}", std::process::id()));
    let long = format!("Before.\n\n# One\n\n{}# Two\n\n{}# Three\n\n{}", "Text to scroll by.\n\n".repeat(30), "More.\n\n".repeat(30), "End.\n\n".repeat(30));
    let (mut rt, k, _) = note_shelf(&dir, &[("Box/long.md", &long)], 0, Mode::Preview);
    rt.update(|s, _| s.persist.right_open = false);
    glide(&mut rt);
    let lit = |rt: &mut Runtime<App>| {
        let mut out = (None, vec![]);
        rt.update_if(|s, _| {
            let map = s.reader.map.borrow();
            out = (map.shelf.marked, map.shelf.marks.iter().map(|m| m.ink.get() == m.on[1]).collect());
            false
        });
        out
    };
    click(&mut rt, &k[0]);
    assert_eq!(lit(&mut rt), (None, vec![false, false, false]), "above the first H1 no entry is marked");
    click(&mut rt, &k[0]);
    let (x, y) = rt.find(crate::reader::SCROLL).expect("the page");
    rt.pointer_move(x, y);
    rt.frame(DT);
    for _ in 0..2 {
        rt.wheel(x, y, -120.0);
        rt.frame(DT);
    }
    click(&mut rt, &k[0]);
    rt.pointer_move(x, y);
    glide(&mut rt);
    assert_eq!(lit(&mut rt), (Some(0), vec![true, false, false]), "in the first section, its entry is in the accent");
    // Debug builds otherwise force one extra view commit every 0.25 s (`LIVE_ONLY_CHECK`) to
    // audit `Tx::live_only` handlers.
    rt.check_live_only(false);
    let views = crate::ui::VIEWS.with(|n| n.get());
    let mut seen = vec![Some(0)];
    for _ in 0..62 {
        rt.wheel(x, y, -120.0);
        rt.frame(DT);
        let (m, inks) = lit(&mut rt);
        assert_eq!(inks.iter().filter(|&&i| i).count(), m.map_or(0, |_| 1), "one entry in the accent, the marked one: {m:?} {inks:?}");
        if seen.last() != Some(&m) {
            seen.push(m);
        }
    }
    assert_eq!(seen, [Some(0), Some(1), Some(2)], "the mark walked down the sections");
    assert_eq!(crate::ui::VIEWS.with(|n| n.get()), views, "with no view run from the very first wheel step");
    assert!(rt.live_only_warnings().is_empty(), "no stale live-only warnings: {:?}", rt.live_only_warnings());
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-27: a note with no H1 has no outline, and a click on its active tab does nothing.
#[test]
fn a_note_with_no_h1_has_no_outline() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-none-{}", std::process::id()));
    let (mut rt, k, _) = note_sectioned(&dir, Mode::Preview, 2);
    let before = state(&mut rt);
    click(&mut rt, &k[2]);
    assert!(entries(&rt).is_empty(), "no outline");
    assert_eq!(state(&mut rt), before, "the click changed nothing");
    click(&mut rt, &k[0]);
    click(&mut rt, &k[0]);
    assert_eq!(entries(&rt), ["Head"], "a note with one H1 has a one-line outline");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-133: a locked note's tab has no count and no outline while it is locked.
#[test]
fn a_locked_note_has_no_outline() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-locked-{}", std::process::id()));
    let sealed = crate::lock::seal(&crate::lock::new_key("pw"), SECTIONS);
    let (mut rt, k, _) = note_shelf(&dir, &[("Box/sealed.md", &sealed)], 0, Mode::Preview);
    assert_eq!(sections_of(&rt, &k[0]), None, "no count");
    click(&mut rt, &k[0]);
    assert!(entries(&rt).is_empty(), "and a click folds nothing out");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-120: in Note mode the active tab counts its sections, and a click folds its outline out
/// and back.
#[test]
fn note_mode_folds_the_outline_out() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-note-mode-{}", std::process::id()));
    let (mut rt, k, _) = note_shelf(&dir, &[("many.md", SECTIONS)], 0, Mode::Preview);
    assert_eq!(sections_of(&rt, &k[0]).as_deref(), Some("· 3 sections"), "its caption counts the H1s");
    assert!(entries(&rt).is_empty(), "the outline starts folded");
    click(&mut rt, &k[0]);
    assert_eq!(entries(&rt), ["One", "Two", "Three"], "a click on the tab folds its outline out");
    click(&mut rt, &k[0]);
    assert!(entries(&rt).is_empty(), "and the next folds it back");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-82, SB-83, SB-84: Right on the active tab folds its outline out and Left folds it back,
/// with the keyboard staying on the tab; Right on another tab does nothing. Up and Down walk
/// the tabs and the entries between them, Left on an entry goes to its tab, Enter or Space
/// on the active tab folds, and Enter on an entry jumps and gives the note the keyboard. Esc
/// on an entry gives the note the keyboard, as on a tab.
#[test]
fn keys_walk_and_fold_the_outline() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-keys-{}", std::process::id()));
    let none = Mods::default();
    let (mut rt, k, _) = note_sectioned(&dir, Mode::Preview, 1);
    let k0 = k[0].clone();
    rt.update(move |_, tx| tx.focus(k0, true));
    settle(&mut rt);
    key(&mut rt, Key::Right, none);
    assert!(entries(&rt).is_empty(), "Right on another tab folds nothing out");
    assert_eq!(focused(&rt).as_deref(), Some(k[0].as_str()));
    key(&mut rt, Key::Down, none);
    assert_eq!(focused(&rt).as_deref(), Some(k[1].as_str()));
    key(&mut rt, Key::Right, none);
    assert_eq!(entries(&rt), ["One", "Two", "Three"], "Right folds the outline out");
    assert_eq!(focused(&rt).as_deref(), Some(k[1].as_str()), "and the keyboard stays on the tab");
    let mut walk = vec![];
    for _ in 0..4 {
        key(&mut rt, Key::Down, none);
        walk.push(focused(&rt).unwrap_or_default());
    }
    assert_eq!(walk, ["toc:0", "toc:1", "toc:2", k[2].as_str()], "Down walks the entries, then the next tab");
    key(&mut rt, Key::Up, none);
    assert_eq!(focused(&rt).as_deref(), Some("toc:2"), "Up walks back into them");
    key(&mut rt, Key::Left, none);
    assert_eq!(focused(&rt).as_deref(), Some(k[1].as_str()), "Left on an entry goes to its tab");
    assert_eq!(entries(&rt).len(), 3, "and leaves the outline out");
    key(&mut rt, Key::Left, none);
    assert!(entries(&rt).is_empty(), "Left on the tab folds it back");
    assert_eq!(focused(&rt).as_deref(), Some(k[1].as_str()));
    key(&mut rt, Key::Down, none);
    assert_eq!(focused(&rt).as_deref(), Some(k[2].as_str()), "folded, Down skips to the next tab");
    key(&mut rt, Key::Up, none);
    key(&mut rt, Key::Enter, none);
    assert_eq!(entries(&rt).len(), 3, "Enter on the active tab folds out");
    assert_eq!(focused(&rt).as_deref(), Some(k[1].as_str()), "and the keyboard stays");
    key(&mut rt, Key::Text(" ".into()), none);
    assert!(entries(&rt).is_empty(), "Space folds back");
    key(&mut rt, Key::Right, none);
    key(&mut rt, Key::Down, none);
    key(&mut rt, Key::Escape, none);
    assert!(matches!(focused(&rt).as_deref(), None | Some(crate::focus::NOTE)), "Esc on an entry gives the note the keyboard: {:?}", focused(&rt));
    let _ = std::fs::remove_dir_all(&dir);
    let (mut rt, k, _) = note_sectioned(&dir, Mode::Source, 1);
    click(&mut rt, &k[1]);
    rt.update(|_, tx| tx.focus("toc:2", true));
    settle(&mut rt);
    key(&mut rt, Key::Enter, none);
    let mut caret = (0, 0);
    rt.update_if(|s, _| {
        let at = s.active.as_ref().and_then(|a| s.edits.get(a)).map_or(0, |e| e.focus);
        caret = crate::md::line_col(s.active_text(), at);
        false
    });
    assert_eq!(caret.0, SECTIONS.split('\n').position(|l| l == "# Three").unwrap(), "Enter on an entry jumps to its heading");
    assert_eq!(focused(&rt).as_deref(), Some("editor"), "and gives the note the keyboard");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-28: a click on an entry scrolls the note to its heading, in both modes: the reader's
/// top block is the heading's, and the writer's caret goes to its line.
#[test]
fn an_entry_jumps_to_its_heading() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toc-jump-{}", std::process::id()));
    let long = format!("# One\n\n{}# Two\n\n{}# Three\n\n{}", "Text to scroll by.\n\n".repeat(60), "More.\n\n".repeat(60), "End.\n\n".repeat(60));
    let (mut rt, k, _) = note_shelf(&dir, &[("Box/long.md", &long)], 0, Mode::Preview);
    glide(&mut rt);
    click(&mut rt, &k[0]);
    let line = |t: &str| long.split('\n').position(|l| l == t).unwrap();
    let offset = |rt: &mut Runtime<App>| {
        for _ in 0..120 {
            rt.frame(DT);
        }
        let mut y = 0.0;
        rt.update_if(|s, _| {
            y = s.reader.scroll.get()[0];
            false
        });
        y
    };
    // Each from the top of a page already laid out, so both land by the same map.
    click(&mut rt, "toc:2");
    offset(&mut rt);
    rt.update(|s, tx| s.jump(0, tx));
    offset(&mut rt);
    click(&mut rt, "toc:2");
    let by_entry = offset(&mut rt);
    rt.update(|s, tx| s.jump(0, tx));
    offset(&mut rt);
    let l3 = line("# Three");
    rt.update(move |s, tx| s.jump(l3, tx));
    let by_jump = offset(&mut rt);
    assert!(by_entry > 1000.0 && (by_entry - by_jump).abs() < 1.0, "the reader goes where the outline panel's jump goes: {by_entry} and {by_jump}");
    rt.update(|s, tx| s.switch_mode(tx));
    glide(&mut rt);
    click(&mut rt, "toc:1");
    let mut caret = (0, 0);
    rt.update_if(|s, _| {
        let at = s.active.as_ref().and_then(|a| s.edits.get(a)).map_or(0, |e| e.focus);
        caret = crate::md::line_col(s.active_text(), at);
        false
    });
    assert_eq!(caret.0, line("# Two"), "the writer's caret goes to the heading");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The tree's rows, top to bottom, by key, once rows that moved have come to rest.
fn tree_rows(rt: &mut Runtime<App>) -> Vec<String> {
    for _ in 0..40 {
        rt.frame(DT);
    }
    let mut rows: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("dir:") || k.starts_with("file:"))).collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows.into_iter().filter_map(|e| e.key).collect()
}

/// The count a folder row shows.
fn count_of(rt: &Runtime<App>, folder: &str) -> String {
    let row = crate::folders::row_key("dir", folder);
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("count") && e.path.split('/').any(|s| s == row)).and_then(|e| e.text).unwrap_or_else(|| panic!("no count on {row}"))
}

/// SB-54: at the root and in each folder, the subfolders come first and then the notes,
/// each by name ignoring case.
#[test]
fn subfolders_come_first() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tree-order-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Preview);
    let root = dir.join("notes");
    for p in ["zeta.md", "alpha/x.md", "Box/Inner/c.md", "Box/apple.md"] {
        std::fs::create_dir_all(root.join(p).parent().unwrap()).unwrap();
        std::fs::write(root.join(p), "# N\n").unwrap();
    }
    rt.update(|s, tx| {
        s.open_vault(dir_root(s), tx);
        s.expanded.extend(["alpha".to_string(), "Box".to_string(), "Box/Inner".to_string()]);
    });
    settle(&mut rt);
    assert_eq!(
        tree_rows(&mut rt),
        ["dir:alpha", "file:alpha|x.md", "dir:Box", "dir:Box|Inner", "file:Box|Inner|c.md", "file:Box|a.md", "file:Box|apple.md", "file:Box|b.md", "file:note.md", "file:zeta.md"]
    );
    assert_eq!([count_of(&rt, "alpha"), count_of(&rt, "Box"), count_of(&rt, "Box/Inner")], ["1", "4", "1"], "a folder counts its subfolders' notes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-51, SB-52: a folder's count follows its notes: a note made in it, moved into it or
/// deleted from it changes the number at once.
#[test]
fn folder_counts_follow_the_notes() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tree-counts-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Preview);
    assert_eq!(count_of(&rt, "Box"), "2");
    rt.update(|s, tx| s.new_note_in(Some("Box"), Some("fresh"), tx));
    settle(&mut rt);
    assert_eq!(count_of(&rt, "Box"), "3", "a note made in the folder");
    rt.update(|s, tx| s.move_note("note.md", "Box", tx));
    settle(&mut rt);
    assert_eq!(count_of(&rt, "Box"), "4", "a note moved into it");
    rt.update(|s, _| s.delete_path("Box/a.md"));
    settle(&mut rt);
    assert_eq!(count_of(&rt, "Box"), "3", "a note deleted from it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The rectangle of the element keyed `k` inside the tree row keyed `row`.
fn rect_in(rt: &Runtime<App>, row: &str, k: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(k) && e.path.split('/').any(|s| s == row)).map(|e| e.rect)
}

/// The rectangles of the guide lines in the tree row keyed `row`, left to right.
fn guides_in(rt: &Runtime<App>, row: &str) -> Vec<[f32; 4]> {
    let mut g: Vec<[f32; 4]> = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("guide")) && e.path.split('/').any(|s| s == row)).map(|e| e.rect).collect();
    g.sort_by(|a, b| a[0].total_cmp(&b[0]));
    g
}

/// `garden` with a second level: Box holds Inner, which holds c.md, both open.
fn two_levels(dir: &std::path::Path) -> Runtime<App> {
    let mut rt = garden(dir, Mode::Preview);
    std::fs::create_dir_all(dir.join("notes/Box/Inner")).unwrap();
    std::fs::write(dir.join("notes/Box/Inner/c.md"), "# C\n").unwrap();
    rt.update(|s, tx| {
        s.open_vault(dir_root(s), tx);
        s.expanded.extend(["Box".to_string(), "Box/Inner".to_string()]);
    });
    for _ in 0..40 {
        rt.frame(DT);
    }
    rt
}

/// SB-49, SB-50: each level steps in 16 pt from the rows' text edge. A folder's icon is
/// 14 pt with its name 6 pt after it; a note's name starts where a folder's icon starts at
/// its level. An open folder's guide is 1 pt at its icon's centre and runs from under its
/// row to its last row, through the gaps between rows.
#[test]
fn the_tree_steps_in_a_level_at_a_time() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tree-steps-{}", std::process::id()));
    let rt = two_levels(&dir);
    let x = |row: &str, k: &str| rect_in(&rt, row, k).unwrap_or_else(|| panic!("no {k} in {row}"));
    let text_x = |row: &str| rt.elements().into_iter().find(|e| e.text.is_some() && e.key.is_none() && e.path.split('/').any(|s| s == row)).unwrap_or_else(|| panic!("no name in {row}")).rect[0];
    assert_eq!(x("dir:Box", "folder-open"), [13.0, x("dir:Box", "folder-open")[1], 14.0, 14.0], "a root folder's icon centred on the icon axis, 20 pt in");
    assert_eq!(x("dir:Box|Inner", "folder-open")[0], 33.0, "one level in: 20 pt");
    assert_eq!(text_x("dir:Box"), 36.0, "a folder's name in the name column");
    assert_eq!(text_x("dir:Box|Inner"), 56.0);
    assert_eq!(text_x("file:note.md"), 16.0, "a note at the root starts at the text edge");
    assert_eq!(text_x("file:Box|a.md"), 36.0, "a note in Box under Box's name");
    assert_eq!(text_x("file:Box|Inner|c.md"), 56.0, "two levels in, under Inner's name");
    let row = |k: &str| rect_of(&rt, k);
    assert!(guides_in(&rt, "dir:Box").is_empty() && guides_in(&rt, "file:note.md").is_empty(), "root rows have no guide");
    let inner = guides_in(&rt, "dir:Box|Inner");
    assert_eq!(inner.len(), 1);
    assert_eq!(inner[0][0], 19.5, "Box's guide at its icon's centre");
    assert_eq!((inner[0][1], inner[0][1] + inner[0][3]), (row("dir:Box|Inner")[1], row("file:Box|Inner|c.md")[1]), "through the gap to the next row");
    let c = guides_in(&rt, "file:Box|Inner|c.md");
    assert_eq!(c.iter().map(|g| g[0]).collect::<Vec<_>>(), [19.5, 39.5], "a row two levels in has both guides");
    assert_eq!(c[1][1] + c[1][3], row("file:Box|Inner|c.md")[1] + crate::ui::tokens::size::CONTROL_PANEL, "Inner's guide ends with its last row");
    let b = guides_in(&rt, "file:Box|b.md");
    assert_eq!((b.len(), b[0][1] + b[0][3]), (1, row("file:Box|b.md")[1] + crate::ui::tokens::size::CONTROL_PANEL), "Box's guide ends with its last row");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-129: past eight levels deep a folder name is cut cleanly and never runs into or pushes
/// its count out of the sidebar.
#[test]
fn a_deep_tree_cuts_names_clear_of_the_count() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tree-deep-{}", std::process::id()));
    let parts: Vec<String> = (1..=10).map(|i| format!("Level{i}LongName")).collect();
    let deep_path = format!("{}/Deep note.md", parts.join("/"));
    let mut rt = garden(&dir, Mode::Preview);
    let full = dir.join("notes").join(&deep_path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, "# Deep\n").unwrap();
    rt.update(|s, tx| {
        s.open_vault(dir_root(s), tx);
        let mut rel = String::new();
        for p in &parts {
            if !rel.is_empty() {
                rel.push('/');
            }
            rel.push_str(p);
            s.expanded.insert(rel.clone());
        }
    });
    settle(&mut rt);
    let side_right = rect_of(&rt, "sidebar")[2] - 1.0;
    let mut rel = String::new();
    for p in &parts {
        if !rel.is_empty() {
            rel.push('/');
        }
        rel.push_str(p);
        let k = crate::folders::row_key("dir", &rel);
        let row_r = rect_of(&rt, &k);
        let count_r = rect_in(&rt, &k, "count").unwrap_or_else(|| panic!("no count in {k}"));
        let add_r = rect_in(&rt, &k, "add").unwrap_or_else(|| panic!("no add in {k}"));
        let head_r = rect_in(&rt, &k, "head").unwrap_or_else(|| panic!("no head in {k}"));
        assert!(count_r[0] + count_r[2] <= side_right - 8.0 + 0.5, "{k} count {count_r:?} stays inside the sidebar");
        assert!(add_r[0] + add_r[2] <= row_r[0] + row_r[2] + 0.5, "{k} add {add_r:?} stays inside row {row_r:?}");
        assert!(head_r[0] + head_r[2] <= add_r[0] + 0.5, "{k} clipped head {head_r:?} stops before count/add {add_r:?}");
        let name_r = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(p.as_str()) && e.path.split('/').any(|s| s == k)).expect("folder name").rect;
        assert!(name_r[2] == 0.0 || name_r[0] + name_r[2] <= add_r[0] + 0.5, "{k} name {name_r:?} stops before count/add {add_r:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// DEEPINDENT: startup TARN_FOLDER + TARN_NOTE expands every ancestor folder and caps
/// indentation so 12-level nested rows stay readable (>= 48 pt) with guides clear of text.
#[test]
fn deep_startup_note_expands_ancestors_and_stays_readable() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-deepindent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let vault_dir = dir.join("vault");
    let rel = (1..=12).map(|i| format!("d{i:02}")).collect::<Vec<_>>().join("/") + "/Leaf.md";
    let full = vault_dir.join(&rel);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, "# Deep Leaf\n\nBody text.\n").unwrap();
    // SAFETY: ENV lock held.
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    }
    let mut app = crate::app::init();
    app.open_startup(&vault_dir, Some(&rel));
    let mut rt = Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
    settle(&mut rt);
    let leaf_key = crate::folders::row_key("file", &rel);
    assert!(rt.find(&leaf_key).is_some(), "startup note's ancestors are expanded and leaf row shows");
    let leaf_text = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Leaf") && e.path.split('/').any(|s| s == leaf_key)).expect("Leaf label");
    let room = 239.0 - leaf_text.rect[0];
    assert!(room >= 48.0 && leaf_text.rect[2] >= 20.0, "deep leaf keeps readable room: rect={:?}, room={room}", leaf_text.rect);
    for g in guides_in(&rt, &leaf_key) {
        assert!(g[0] + g[2] < leaf_text.rect[0], "guide {g:?} stays left of label {:?}", leaf_text.rect);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// DEEPFIX: restoring a saved session with `expanded: []` keeps folders collapsed (SB-134),
/// while opening the sidebar drawer on a deep expanded startup note scrolls it into view.
#[test]
fn deep_fix_preserves_collapsed_restore_and_scrolls_drawer() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-deepfix-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let vault_dir = dir.join("vault");
    let rel = (1..=12).map(|i| format!("d{i:02}")).collect::<Vec<_>>().join("/") + "/Leaf.md";
    let full = vault_dir.join(&rel);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(&full, "# Deep Leaf\n\nBody.\n").unwrap();
    let cfg = dir.join("cfg");
    let tarn_cfg = cfg.join("tarn");
    std::fs::create_dir_all(&tarn_cfg).unwrap();
    let state_json = serde_json::json!({
        "seeded": true,
        "last": vault_dir.to_string_lossy(),
        "sessions": {
            vault_dir.to_string_lossy().to_string(): {
                "tabs": [rel],
                "active": rel,
                "recent": [rel],
                "expanded": []
            }
        }
    });
    std::fs::write(tarn_cfg.join("state.json"), state_json.to_string()).unwrap();
    // SAFETY: ENV lock held.
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", &cfg);
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        std::env::remove_var("TARN_FOLDER");
        std::env::remove_var("TARN_NOTE");
        std::env::remove_var("TARN_STATE");
    }
    let leaf_key = crate::folders::row_key("file", &rel);
    // 1. Ordinary session restore keeps saved `expanded: []` collapsed.
    let app_restore = crate::app::init();
    let mut rt_restore = Runtime::new(app_restore, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
    rt_restore.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
    settle(&mut rt_restore);
    assert!(rt_restore.find("dir:d01").is_some(), "top folder d01 shows");
    assert!(rt_restore.find("dir:d01|d02").is_none(), "saved collapsed d01 stays collapsed");
    assert!(rt_restore.find(&leaf_key).is_none(), "deep leaf stays hidden when saved expanded is empty");
    // 2. Explicit startup note expands ancestors and scrolls into view in short 520x400 and 640x480 drawers.
    for (vw, vh) in [(520.0, 400.0), (640.0, 480.0)] {
        let mut app = crate::app::init();
        app.open_startup(&vault_dir, Some(&rel));
        let mut rt = Runtime::new(app, crate::ui::view, (vw, vh), rune::Env { system_dark: false, scale: 1.0 });
        rt.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
        rt.on_key = Some(crate::keys::on_key);
        settle(&mut rt);
        rt.key(KeyEvent { key: Key::Command('b'), mods: Mods { cmd: true, ctrl: true, shift: true, ..Mods::default() } });
        settle(&mut rt);
        let port = rect_of(&rt, "side-scroll");
        let leaf = rect_of(&rt, &leaf_key);
        assert!(
            leaf[1] >= port[1] - 1.0 && leaf[1] + leaf[3] <= port[1] + port[3] + 1.0,
            "at {vw}x{vh}, deep leaf {leaf:?} must sit inside side-scroll {port:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-49: a click on a folder's row opens or closes it, and its icon turns with it.
#[test]
fn a_click_opens_a_folder_and_turns_its_icon() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tree-click-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Preview);
    assert!(rect_in(&rt, "dir:Box", "folder-open").is_some() && tree_rows(&mut rt).contains(&"file:Box|a.md".to_string()), "Box is open");
    let r = rect_of(&rt, "dir:Box");
    press(&mut rt, (r[0] + 60.0, r[1] + 14.0), false);
    assert!(rect_in(&rt, "dir:Box", "folder-shut").is_some(), "a click closes it: the icon is shut");
    assert_eq!(tree_rows(&mut rt), ["dir:Box", "file:note.md"], "its notes are hidden");
    press(&mut rt, (r[0] + 60.0, r[1] + 14.0), false);
    assert!(rect_in(&rt, "dir:Box", "folder-open").is_some(), "and opens it again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The opacity of the element keyed `k` inside the tree row keyed `row`.
fn opacity_in(rt: &Runtime<App>, row: &str, k: &str) -> f32 {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(k) && e.path.split('/').any(|s| s == row)).map(|e| e.opacity).unwrap_or_else(|| panic!("no {k} in {row}"))
}

/// SB-51, SB-53, SB-08: a folder's count shows at rest; under the pointer a "+" in a 24 pt
/// target takes its place, ending where the count ends. A click on it makes a note in the
/// folder, opened in a tab, and leaves the folder open.
#[test]
fn a_folder_shows_plus_on_hover() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tree-plus-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Preview);
    rt.pointer_move(700.0, 400.0);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(opacity_in(&rt, "dir:Box", "count") > 0.99 && opacity_in(&rt, "dir:Box", "add") < 0.01, "at rest the count, no +");
    let row = rect_of(&rt, "dir:Box");
    rt.pointer_move(row[0] + 60.0, row[1] + 14.0);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(opacity_in(&rt, "dir:Box", "count") < 0.01 && opacity_in(&rt, "dir:Box", "add") > 0.99, "under the pointer the + and no count");
    let add = rect_in(&rt, "dir:Box", "add").unwrap();
    let count = rect_in(&rt, "dir:Box", "count").unwrap();
    assert_eq!((add[2], add[3]), (24.0, 24.0), "a 24 pt target");
    assert_eq!(add[0] + add[2], row[0] + row[2], "at the row's end, on the axis of the bars' right buttons");
    assert!((count[0] + count[2] - (add[0] + add[2] - 6.75)).abs() < 0.5, "the count ends where the + stroke ends: {count:?} {add:?}");
    let before = dir.join("notes/Box").read_dir().unwrap().count();
    press(&mut rt, (add[0] + 12.0, add[1] + 12.0), false);
    settle(&mut rt);
    rt.update(|s, tx| s.cancel_rename(tx));
    for _ in 0..40 {
        rt.frame(DT);
    }
    let mut state = None;
    rt.update_if(|s, _| {
        state = Some((s.active.clone().unwrap_or_default(), s.expanded.contains("Box"), s.files().keys().filter(|p| p.starts_with("Box/")).count()));
        false
    });
    let (active, open, notes) = state.unwrap();
    assert!(active.starts_with("Box/"), "the new note is in Box and shown: {active}");
    assert!(open, "the + does not close the folder");
    assert_eq!(notes, before + 1, "one note more in Box");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SIDEBARPOLISH: tag row counts stay right-aligned in one column, shelf dot has >=4pt gap,
/// and crumb-file has a >=24pt vertical hit target.
#[test]
fn sidebar_polish_tag_alignment_dot_gap_and_crumb_target() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-sbpolish-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Source);
    rt.update(|s, tx| {
        let a = s.active.clone().unwrap();
        s.set_text(&a, "# Title\n\nBody #alpha #beta\n".into());
        s.open_file("Box/a.md", None, tx);
        s.set_text("Box/a.md", "# Section\n\nText #alpha\n".into());
    });
    settle(&mut rt);
    // 1. crumb-file & tabs-menu-btn height >= 24pt
    let cf = rect_of(&rt, "crumb-file");
    assert!(cf[3] >= 24.0, "crumb-file height >= 24pt: {cf:?}");
    let tmb = rect_of(&rt, "tabs-menu-btn");
    assert!(tmb[2] >= 24.0 && tmb[3] >= 24.0, "tabs-menu-btn >= 24x24: {tmb:?}");
    // 2. Tag row counts align vertically on right edge (selected vs unselected)
    rt.update(|s, tx| s.toggle_tags(tx));
    settle(&mut rt);
    let counts: Vec<f32> = rt
        .elements()
        .into_iter()
        .filter(|e| e.rect[0] < 248.0 && e.text.as_deref().is_some_and(|t| t.ends_with(" note") || t.ends_with(" notes")))
        .map(|e| e.rect[0] + e.rect[2])
        .collect();
    assert!(counts.len() >= 2, "at least two tag count labels: {counts:?}");
    let spread = counts.iter().copied().fold(f32::NEG_INFINITY, f32::max) - counts.iter().copied().fold(f32::INFINITY, f32::min);
    assert!(spread <= 2.0, "tag count right edges align: spread={spread:.2}, rights={counts:?}");
    // 3. Note-mode shelf caption dot gap >= 4pt and symmetric around the middle dot
    let dir_n = std::env::temp_dir().join(format!("tarn-sbpolish-note-{}", std::process::id()));
    let (rt_n, _, _) = note_shelf(&dir_n, &[("Box/a.md", "# Section\n\nText.\n")], 0, Mode::Source);
    let sec = rect_of(&rt_n, "sections");
    let dot = rect_of(&rt_n, "sections-dot");
    let cnt = rect_of(&rt_n, "sections-count");
    let folder = rt_n.elements().into_iter().find(|e| e.text.is_some() && e.rect[0] < 248.0 && (e.rect[1] - sec[1]).abs() < 4.0 && e.rect[0] + e.rect[2] < dot[0]).expect("shelf folder");
    let left_gap = dot[0] - (folder.rect[0] + folder.rect[2]);
    let right_gap = cnt[0] - (dot[0] + dot[2]);
    assert!(left_gap >= 4.0 && right_gap >= 4.0, "shelf dot gaps >= 4pt: left={left_gap:.2}, right={right_gap:.2}");
    assert!((left_gap - right_gap).abs() <= 1.0, "shelf dot gaps symmetric: left={left_gap:.2}, right={right_gap:.2}");
    let _ = std::fs::remove_dir_all(&dir_n);
    let _ = std::fs::remove_dir_all(&dir);
}

/// PALFOLD: Command Palette snaps its scrollport height to whole rows (zero sliced rows),
/// reaches opacity >= 0.95 within <= 140 ms, and Settings Shortcuts hides Ctrl+? and splits
/// multi-chord shortcuts into separate keycap chips.
#[test]
fn palette_fold_modal_speed_and_shortcut_chips() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-palfold-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Source);
    rt.update(|s, tx| s.open_palette(crate::app::PalMode::Commands, tx));
    // Measure modal open fade time (each frame is DT = 1/60s ≈ 16.67ms).
    let mut first_ms: Option<f64> = None;
    let mut settled_ms: Option<f64> = None;
    for step in 0..30 {
        rt.frame(DT);
        let t_ms = step as f64 * DT * 1000.0;
        if let Some(layer) = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("pal-layer") && !e.exiting) {
            if first_ms.is_none() && layer.opacity > 0.01 {
                first_ms = Some(t_ms);
            }
            if first_ms.is_some() && settled_ms.is_none() && layer.opacity >= 0.95 {
                settled_ms = Some(t_ms);
            }
        }
    }
    let dur = settled_ms.zip(first_ms).map_or(999.0, |(a, b)| a - b);
    assert!(dur <= 140.0, "pal-layer settles to >=0.95 opacity in {dur:.1}ms (<=140ms)");
    // Check no pal-* row is sliced across pal-scroll's bottom edge, and pal-fade clears
    // the text of the last visible command row (PALFOLD + PALFADE).
    let ps = rect_of(&rt, "pal-scroll");
    let bot = ps[1] + ps[3];
    let mut last_row: Option<(String, [f32; 4])> = None;
    for e in rt.elements() {
        if let Some(k) = &e.key
            && k.starts_with("pal-")
            && k[4..].chars().all(|c| c.is_ascii_digit())
        {
            let (ry, rh) = (e.rect[1], e.rect[3]);
            assert!(!(ry < bot - 0.5 && ry + rh > bot + 0.5), "row {k} sliced at fold: {ry}..{} vs bot {bot}", ry + rh);
            if ry + rh <= bot + 0.5 {
                last_row = Some((k.clone(), e.rect));
            }
        }
    }
    let (last_k, last_r) = last_row.expect("last visible palette row");
    let fade_top = bot - crate::ui::components::PICKER_SCROLL_FADE;
    let last_text = rt
        .elements()
        .into_iter()
        .find(|e| e.text.is_some() && e.path.split('/').any(|seg| seg == last_k))
        .expect("last visible row text");
    assert!(
        fade_top >= last_text.rect[1] + last_text.rect[3] - 0.5,
        "native scroll_fade top ({fade_top:.1}) must stay below last visible row text ({:?})",
        last_text.rect
    );
    assert!(bot <= last_r[1] + last_r[3] + 6.5, "scrollport bottom aligns with last visible row");
    // Settings -> Shortcuts hides Ctrl+? and splits alternate chords into separate chips.
    rt.update(|s, tx| {
        s.open_settings(tx);
        s.set_sec = crate::app::Sec::Keys;
    });
    settle(&mut rt);
    for e in rt.elements() {
        if let Some(t) = &e.text {
            assert!(!t.contains("Ctrl+?") && !t.contains("⌃ ?") && !t.contains("⌘ ?"), "internal alias Ctrl+? leaked into Settings Shortcuts: {t:?}");
            if t.len() < 45 && (t.contains("⌃ ") || t.contains("⌘ ") || t.contains("⌥ ") || t.contains("⇧ ") || t.contains("F1")) {
                assert!(!t.contains(" or "), "multi-chord shortcut jammed into one chip: {t:?}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-03, SB-55, SB-107: the active tab's note is marked in the tree by bold text in
/// strong, the active tab's title colour, with no fill. The active tab is the one filled row.
#[test]
fn the_active_note_is_bold_not_filled() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tree-active-{}", std::process::id()));
    let mut rt = garden_shelf(&dir, Mode::Preview);
    rt.pointer_move(700.0, 400.0);
    for _ in 0..30 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let name = |row: &str| els.iter().find(|e| !e.exiting && e.text.is_some() && e.key.is_none() && e.path.split('/').any(|s| s == row)).unwrap_or_else(|| panic!("no name in {row}")).clone();
    let filled: Vec<&str> = els.iter().filter(|e| !e.exiting && e.fill.a > 0.0 && e.key.as_deref().is_some_and(|k| k.starts_with("file:") || k.starts_with("dir:"))).filter_map(|e| e.key.as_deref()).collect();
    assert!(filled.is_empty(), "tree rows are not filled at rest: {filled:?}");
    let (on, off) = (name("file:note.md"), name("file:Box|a.md"));
    assert_ne!(on.text_color, off.text_color, "active note uses strong text vs regular tree row");
    let width = |t: &str, bold: bool| rune::text::measure(t, &[], crate::ui::styles::nav(crate::ui::styles::scale::CONTROL, bold), None).0;
    assert!((on.rect[2] - width("note", true)).abs() < 0.5, "bold: {} for {}", on.rect[2], width("note", true));
    assert!((off.rect[2] - width("a", false)).abs() < 0.5, "another note regular: {} for {}", off.rect[2], width("a", false));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Presses the tree row keyed `row` and moves the pointer to `to` in six steps; lets go
/// there when `release`, else holds the note in mid-drag.
fn drag_row(rt: &mut Runtime<App>, row: &str, to: (f32, f32), release: bool) {
    for _ in 0..40 {
        rt.frame(DT);
    }
    let r = rect_of(rt, row);
    let (x, y) = (r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for i in 1..=6 {
        let f = i as f32 / 6.0;
        rt.pointer_move(x + (to.0 - x) * f, y + (to.1 - y) * f);
        rt.frame(DT);
    }
    for _ in 0..4 {
        rt.frame(DT);
    }
    if release {
        rt.pointer_up(to.0, to.1);
        for _ in 0..30 {
            rt.frame(DT);
        }
    }
}

/// SB-116: a note dragged onto the vault's label, or onto the tree's empty space under its
/// rows, moves to the root. While it is held over the label, the label wears the drop
/// target's mark and the ghost says where the note goes. The shelf takes no drop. Onto a
/// note of a folder, it goes into that folder, whose row wears the mark.
#[test]
fn a_note_dropped_on_the_label_goes_to_the_root() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tree-root-drop-{}", std::process::id()));
    let mut rt = garden_shelf(&dir, Mode::Preview);
    for _ in 0..40 {
        rt.frame(DT);
    }
    let label = rect_of(&rt, "label-vault");
    let over = (label[0] + 80.0, label[1] + label[3] / 2.0);
    drag_row(&mut rt, "file:Box|a.md", over, false);
    assert!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("label-vault")).is_some_and(|e| e.fill.a > 0.0), "the label is marked as the target");
    let ghost: Vec<String> = rt.elements().into_iter().filter(|e| e.path.split('/').any(|s| s == "drag-ghost")).filter_map(|e| e.text).collect();
    assert_eq!(ghost, ["a", "to the folder root"], "the ghost names the note and where it goes");
    rt.pointer_up(over.0, over.1);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(dir.join("notes/a.md").is_file() && !dir.join("notes/Box/a.md").exists(), "a.md moved to the root");
    assert!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("label-vault")).is_some_and(|e| e.fill.a == 0.0), "the mark goes with the drop");

    let tree = rect_of(&rt, "tree");
    drag_row(&mut rt, "file:Box|b.md", (tree[0] + 100.0, tree[1] + tree[3] + 40.0), true);
    assert!(dir.join("notes/b.md").is_file(), "b.md dropped on the empty space under the rows went to the root");

    rt.update(|s, tx| s.move_note("b.md", "Box", tx));
    settle(&mut rt);

    let b = rect_of(&rt, "file:Box|b.md");
    drag_row(&mut rt, "file:a.md", (b[0] + 120.0, b[1] + b[3] / 2.0), false);
    let marked = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(k)).is_some_and(|e| e.fill.a > 0.0);
    assert!(marked(&rt, "dir:Box") && !marked(&rt, "label-vault"), "over a note of Box, Box's row is the target");
    rt.pointer_up(b[0] + 120.0, b[1] + b[3] / 2.0);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(dir.join("notes/Box/a.md").is_file(), "a.md dropped on a note of Box went into Box");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-110, SB-111: a right-click on the vault's label, or Shift+F10 on it, opens its menu
/// where it was opened: the folder's path, Switch folder and New folder. New folder on a
/// folded vault unfolds it and opens the name field in the tree.
#[test]
fn the_vault_menu_opens_from_its_label() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-vault-menu-{}", std::process::id()));
    let mut rt = garden_shelf(&dir, Mode::Preview);
    let (x, y) = rt.find("label-vault").expect("the vault's label");
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    let ([mx, my, _, _], _) = rt.presented("vault-menu").expect("a right-click opens the menu");
    assert!((mx - x).abs() < 1.0 && (my - y).abs() < 1.0, "at the pointer: {mx},{my} for {x},{y}");
    let items: Vec<String> = rt.elements().into_iter().filter(|e| e.path.contains("vault-menu") && e.key.as_deref().is_some_and(|k| k.starts_with("menu-"))).filter_map(|e| e.key).collect();
    assert_eq!(items, ["menu-vault-0", "menu-vault-1", "menu-more"], "recent vaults and More…, no New folder or Settings");
    key(&mut rt, Key::Escape, Mods::default());
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("vault-switcher", true));
    settle(&mut rt);
    key(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt);
    assert!(rt.presented("vault-menu").is_some(), "Enter on vault-switcher opens it too");
    rt.update(|_, tx| tx.focus("menu-more", true));
    key(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt);
    let mut screen = crate::app::Screen::Vault;
    rt.update_if(|s, _| {
        screen = s.screen;
        false
    });
    assert_eq!(screen, crate::app::Screen::Welcome, "More… opens the Welcome screen");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The pointer anywhere in a Settings switch's target, up to its edge, gives the track its
/// hover fill, on and off, and leaving the target takes it back.
#[test]
fn a_switch_shows_its_whole_target_on_hover() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-switch-hover-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Source);
    key(&mut rt, Key::Command(','), ctrl(false));
    press_key(&mut rt, "nav-Editor", false);
    glide(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("toolbar-switch"));
    glide(&mut rt);
    let el = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).unwrap_or_else(|| panic!("no {k}"));
    let sw = el(&rt, "toolbar-switch");
    let track = |rt: &Runtime<App>| rt.elements().into_iter().find(|e| e.path == format!("{}/track", sw.path)).expect("the switch's track");
    assert_eq!(track(&rt).rect, sw.rect, "the track is the whole target");
    let (x, top) = (sw.rect[0] + sw.rect[2] / 2.0, sw.rect[1]);
    for state in ["on", "off"] {
        rt.pointer_move(x - 200.0, top - 100.0);
        glide(&mut rt);
        let rest = track(&rt).fill;
        rt.pointer_move(x, top + 1.5);
        settle(&mut rt);
        assert_ne!(track(&rt).fill, rest, "{state}: the pointer 1.5 pt inside the target's top edge lights the track");
        rt.pointer_move(x - 200.0, top - 100.0);
        glide(&mut rt);
        assert_eq!(track(&rt).fill, rest, "{state}: leaving the target takes the hover fill back");
        press_key(&mut rt, "toolbar-switch", false);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every switch in Settings is drawn as tall as the 28 pt target it takes a press over, 50
/// across, with a 24 pt knob 2 pt inside the track that travels 22 pt when it flips.
#[test]
fn every_switch_is_drawn_as_big_as_its_target() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-switch-fill-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Source);
    rt.update(|s, _| {
        s.settings_mut().mcp.enabled = true;
        s.settings_mut().mcp.access = "write".into();
        s.settings_mut().sync.provider = "s3".into();
    });
    key(&mut rt, Key::Command(','), ctrl(false));
    glide(&mut rt);
    let find = |rt: &Runtime<App>, path: &str| rt.elements().into_iter().find(|e| e.path == path && !e.exiting).unwrap_or_else(|| panic!("no {path}"));
    let find_key = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).unwrap_or_else(|| panic!("no {k}"));
    let mut seen = Vec::new();
    for lbl in ["Editor", "Files & links", "Sync & backup", "MCP"] {
        press_key(&mut rt, &format!("nav-{lbl}"), false);
        glide(&mut rt);
        let switches: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with("-switch"))).collect();
        assert!(!switches.is_empty(), "{lbl} shows a switch");
        for k in switches.into_iter().filter_map(|e| e.key) {
            // Tab's way there scrolls the switch into view; Space flips it.
            rt.update(|_, tx| tx.focus(&k, true));
            glide(&mut rt);
            let sw = find_key(&rt, &k);
            let track = find(&rt, &format!("{}/track", sw.path));
            let knob_of = |rt: &Runtime<App>| find(rt, &format!("{}/track/knob", sw.path));
            let knob = knob_of(&rt);
            assert_eq!(sw.rect[2..], [50.0, 28.0], "{k}: a 50 by 28 target");
            assert_eq!(track.rect, sw.rect, "{k}: the track is the whole target");
            assert_eq!(knob.rect[2..], [24.0, 24.0], "{k}: a 24 pt knob");
            assert_eq!(knob.rect[1] - track.rect[1], 2.0, "{k}: the knob sits 2 pt inside the track");
            let at = |rt: &Runtime<App>| knob_of(rt).rect[0] - find(rt, &format!("{}/track", sw.path)).rect[0];
            let before = at(&rt);
            assert!(before == 2.0 || before == 24.0, "{k}: the knob rests 2 pt from an end, not {before}");
            key(&mut rt, Key::Text(" ".into()), Mods::default());
            glide(&mut rt);
            assert_eq!(at(&rt), 26.0 - before, "{k}: the knob travels to the other end");
            key(&mut rt, Key::Text(" ".into()), Mods::default());
            glide(&mut rt);
            assert_eq!(at(&rt), before, "{k}: and back");
            seen.push(k);
        }
    }
    for k in ["toolbar-switch", "links-switch", "enc-switch", "mcp-switch"] {
        assert!(seen.iter().any(|s| s == k), "{k} was measured: {seen:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// While a toast shows, the line being typed stays above the toast's band, fade included:
/// typing on the last line the view shows scrolls the few points it needs, the current find
/// match clears it too, and the top of the view does not change (RD-104).
#[test]
fn the_line_being_typed_stays_above_a_toast() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toast-caret-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    let (mut rt, _) = crate::bench::open(&dir, &"A line of the note.\n\n".repeat(200), Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.focus_editor(tx));
    settle(&mut rt);
    key(&mut rt, Key::End, ctrl(false));
    glide(&mut rt);
    rt.update(|s, tx| s.toast("Saved", tx));
    settle(&mut rt);
    let pill = rect(&rt, "toast").expect("the toast shows");
    // The wheel puts the caret's line on the last line the view shows, under the band.
    let bottom = |rt: &Runtime<App>| rect(rt, "caret-at").map_or(f32::NAN, |r| r[1] + r[3]);
    let want = pill[1] - 16.0 + 10.0;
    let dy = want - bottom(&rt);
    rt.wheel(640.0, 400.0, dy);
    glide(&mut rt);
    if (bottom(&rt) - want).abs() > (dy.abs() - 1.0).max(1.0) {
        rt.wheel(640.0, 400.0, -2.0 * dy);
        glide(&mut rt);
    }
    let before = bottom(&rt);
    assert!(before > pill[1] - 16.0 && before < pill[1], "the case puts the caret's line under the band: caret to {before}, toast {pill:?}");
    for c in ["Z", "Z", "Z"] {
        key(&mut rt, Key::Text(c.into()), Mods::default());
    }
    glide(&mut rt);
    // The band is solid from 16 px above the pill and fades over the 32 px above that.
    let fade_top = pill[1] - 16.0 - 32.0;
    let caret = rect(&rt, "caret-at").expect("the caret");
    assert!(caret[1] + caret[3] <= fade_top, "the caret's line clears the band's fade: caret {caret:?}, toast {pill:?}");
    assert!(caret[1] + caret[3] > fade_top - 40.0, "only the few points it needs: caret {caret:?}, toast {pill:?}");
    // The current find match clears it too.
    key(&mut rt, Key::Command('f'), ctrl(false));
    for c in ["Z", "Z", "Z"] {
        key(&mut rt, Key::Text(c.into()), Mods::default());
    }
    rt.update(|s, tx| s.toast("Saved", tx));
    key(&mut rt, Key::Enter, Mods::default());
    glide(&mut rt);
    assert!(rect(&rt, "toast").is_some(), "the toast still shows");
    let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
    assert!(y + 12.0 <= fade_top, "the current match clears the band: match at y {y}, fade from {fade_top}");

    // Nothing changes at the top of the view while a toast shows: typing on a line under
    // the formatting toolbar's band scrolls it to the same place as without one (TBAND2).
    let top = |toast: bool| -> (f32, f32) {
        let (mut rt, _) = crate::bench::open(&dir, &"A line of the note.\n\n".repeat(200), Mode::Source);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.update(|s, tx| {
            s.cur_edit().set_selection(40 * 21, 40 * 21);
            s.focus_editor(tx);
        });
        glide(&mut rt);
        if toast {
            rt.update(|s, tx| s.toast("Saved", tx));
            settle(&mut rt);
        }
        let view = rect(&rt, "doc-scroll").expect("the writer's view");
        let caret_top = |rt: &Runtime<App>| rect(rt, "caret-at").map_or(f32::NAN, |r| r[1]);
        rt.wheel(640.0, 400.0, view[1] + 30.0 - caret_top(&rt));
        glide(&mut rt);
        let before = caret_top(&rt);
        key(&mut rt, Key::Text("Z".into()), Mods::default());
        glide(&mut rt);
        (before, caret_top(&rt))
    };
    let (plain, with_toast) = (top(false), top(true));
    assert!(plain.1 > plain.0 + 5.0, "the case puts the caret's line under the toolbar's band: {plain:?}");
    assert!((with_toast.0 - plain.0).abs() < 0.5 && (with_toast.1 - plain.1).abs() < 0.5, "the top edge with a toast {with_toast:?}, without {plain:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// HUG: a message that wraps is as wide as its longest line needs, plus its padding and
/// Dismiss, centred in its room, on two, three or four lines; one on one line is unchanged.
#[test]
fn a_wrapped_message_hugs_its_longest_line() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-hug-{}", std::process::id()));
    let style = crate::ui::styles::popup();
    let line = rune::text::measure("A", &[], style, None).1;
    let messages = [
        ("A folder named Docs is already there.", 1.0),
        ("A folder named Quarterly planning notes for the product team is already there.", 2.0),
        ("A folder named Quarterly planning notes for the product and design teams across every region of the world, kept since the first release, is there.", 3.0),
        ("A folder named Quarterly planning notes for the product and design teams across every region of the world, kept since the very first release of the app and never once tidied since then, is already there.", 4.0),
    ];
    for mode in [Mode::Source, Mode::Preview] {
        let mut rt = garden(&dir, mode);
        rt.set_viewport((520.0, 600.0), 1.0);
        glide(&mut rt);
        for (msg, lines) in messages {
            rt.update(|s, _| s.notice = Some(msg.into()));
            glide(&mut rt);
            let get = |k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect).unwrap_or_else(|| panic!("{k} shows"));
            let (n, x, area) = (get("notice"), get("notice-x"), get("doc-area"));
            let t = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(msg)).expect("the message").rect;
            assert_eq!((t[3] / line).round(), lines, "{mode:?}: '{msg}' takes {lines} line(s): {t:?}");
            // The room the message wraps in: the note area's, less 16 pt at each side, the
            // pill's padding, the gap and Dismiss.
            let room = area[2] - 32.0 - 24.0 - x[2];
            if lines > 1.0 {
                assert!(t[2] <= room - 0.5, "{mode:?}: '{msg}' is {} wide in a room of {room}: it takes its longest line's width", t[2]);
            }
            assert!((n[2] - (14.0 + t[2] + 6.0 + x[2] + 4.0)).abs() < 0.5, "{mode:?}: the pill {n:?} is its text, its padding and Dismiss");
            let mid = area[0] + area[2] / 2.0;
            assert!((n[0] + n[2] / 2.0 - mid).abs() < 0.5, "{mode:?}: the pill {n:?} centres in {area:?}");
            if lines == 1.0 {
                assert_eq!(n[3], 30.0, "{mode:?}: one line keeps the toast's height");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// GROW: a pill that appears, or one that stacks on it, brings what the user is on above
/// the band at once, with no key, by the least scroll: the caret's line in the writer, the
/// current find match in either mode. A band that shrinks scrolls nothing back, and a caret
/// out of view stays out (RD-104).
#[test]
fn a_pill_that_appears_brings_the_caret_above_its_band() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-grow-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    let offset = |rt: &mut Runtime<App>| {
        let mut at = 0.0;
        rt.update(|s, _| at = s.reader.scroll.get()[0]);
        at
    };
    let text: String = (0..200).map(|i| format!("Line {i} of the note.\n\n")).collect();
    let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    let line = text.find("Line 100 ").unwrap() + 3;
    rt.update(|s, tx| {
        s.cur_edit().set_selection(line, line);
        s.focus_editor(tx);
    });
    glide(&mut rt);
    let bottom = |rt: &Runtime<App>| rect(rt, "caret-at").map_or(f32::NAN, |r| r[1] + r[3]);
    // The caret's line sits 30 pt above the view's foot: under where a band will come.
    let view = rect(&rt, "doc-scroll").expect("the writer's view");
    rt.wheel(640.0, 400.0, view[1] + view[3] - 30.0 - bottom(&rt));
    glide(&mut rt);
    assert!((bottom(&rt) - (view[1] + view[3] - 30.0)).abs() < 1.0, "the case puts the caret's line low: {}", bottom(&rt));
    rt.update(|s, tx| s.toast("Saved", tx));
    glide(&mut rt);
    let band = rect(&rt, "toast-band").expect("the band");
    let at = bottom(&rt);
    assert!(at <= band[1] + 0.5 && at > band[1] - 1.5, "a toast brings the caret's line just above its band: line to {at}, band from {}", band[1]);
    // A message stacks on the toast: the band grows, and the line comes above it again.
    rt.update(|s, _| s.notice = Some("A folder named Docs is already there.".into()));
    glide(&mut rt);
    let grown = rect(&rt, "toast-band").expect("the band");
    let at = bottom(&rt);
    assert!(grown[1] < band[1] - 30.0, "the band grows: {band:?} to {grown:?}");
    assert!(at <= grown[1] + 0.5 && at > grown[1] - 1.5, "a stacked message brings the line above the band: line to {at}, band from {}", grown[1]);
    // The message goes: the band shrinks, and nothing scrolls back.
    let before = offset(&mut rt);
    rt.update(|s, _| s.notice = None);
    glide(&mut rt);
    assert!((offset(&mut rt) - before).abs() < 0.5, "a shrinking band scrolls nothing");
    // The toast goes too; with the caret out of view, the next one scrolls nothing.
    rt.update(|s, _| s.reader.toast = None);
    glide(&mut rt);
    rt.wheel(640.0, 400.0, 2000.0);
    glide(&mut rt);
    assert!(bottom(&rt) > view[1] + view[3] + 40.0, "the case scrolls the caret out of view: {}", bottom(&rt));
    let before = offset(&mut rt);
    rt.update(|s, tx| s.toast("Saved", tx));
    glide(&mut rt);
    assert!((offset(&mut rt) - before).abs() < 0.5, "a caret out of view stays out");

    // The current find match, in both modes, in a window where find leaves it under a
    // stacked band: 520 by 480, the match at 70% of the view.
    for mode in [Mode::Preview, Mode::Source] {
        let (mut rt, _) = crate::bench::open(&dir, &text, mode);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((520.0, 480.0), 1.0);
        rt.update(|s, _| s.notice = Some("A folder named Docs is already there.".into()));
        glide(&mut rt);
        rt.update(|s, tx| {
            s.open_find(tx);
            s.reader.find.q = rune::TextEdit::new("Line 120 of");
            s.find_changed(tx);
        });
        glide(&mut rt);
        glide(&mut rt);
        let band = rect(&rt, "toast-band").expect("the band");
        let target_y = band[1] - 24.0;
        // Rows that mount as the view moves measure, so the move is made until it holds, and
        // not again once it does: a row at the view's edge can mount for a move of nothing.
        for _ in 0..4 {
            let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
            let by = y - target_y;
            if by.abs() < 0.5 {
                break;
            }
            rt.update(|s, tx| {
                let at = s.reader.scroll.get()[0];
                tx.scroll_to_instant(crate::reader::SCROLL, 0.0, at + by);
            });
            glide(&mut rt);
        }
        let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
        assert!((y - target_y).abs() < 1.0, "{mode:?}: the case puts the match just above the first band: {y} vs {target_y}");
        assert!(y + 12.0 < band[1], "{mode:?}: the match starts above the message's band: {y}, band {band:?}");
        rt.update(|s, tx| s.toast("Copied the whole note", tx));
        glide(&mut rt);
        let band = rect(&rt, "toast-band").expect("the band");
        let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
        // `find` gives the middle of the match's line, 22 pt tall in the reader.
        assert!(y + 11.0 <= band[1] + 0.5 && y + 11.0 > band[1] - 4.0, "{mode:?}: a stacked toast brings the match just above the band: match at {y}, band {band:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// NOTCHTOAST: a toast that appears while the wheel is turning the page does not move it.
/// Two notches up at the note's end, then a toast with the caret's line under its band: the
/// wheel's whole 240 pt arrives and no frame turns the page back. Nothing brings the caret
/// back until the next key.
#[test]
fn a_toast_leaves_a_turning_wheel_alone() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-notchtoast-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    let offset = |rt: &mut Runtime<App>| {
        let mut at = 0.0;
        rt.update_if(|s, _| {
            at = s.reader.scroll.get()[0];
            false
        });
        at
    };
    let text: String = (0..200).map(|i| format!("Line {i} of the note.\n\n")).collect();
    let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.focus_editor(tx));
    rt.key(KeyEvent { key: Key::End, mods: ctrl(false) });
    glide(&mut rt);
    let notch = || rune::WheelEvent::new(0.0, 120.0).at(640.0, 400.0).precise(false).notch(true);
    let start = offset(&mut rt);
    let mut at = vec![start];
    for i in 0..60 {
        match i {
            0 | 3 => rt.wheel_event(notch()),
            6 => rt.key(KeyEvent { key: Key::Command('s'), mods: ctrl(false) }),
            _ => {}
        }
        rt.frame(DT);
        at.push(offset(&mut rt));
    }
    assert!(rect(&rt, "toast-band").is_some(), "the toast shows");
    let back = at.windows(2).map(|w| w[1] - w[0]).fold(0.0f32, f32::max);
    assert!(back < 0.5, "no frame turns the page back down: {back} pt, {at:?}");
    assert!((start - at[at.len() - 1] - 240.0).abs() < 1.0, "the wheel's whole turn arrives: {start} to {}", at[at.len() - 1]);
    // Nothing brings the caret back while the page rests, not even a message that stacks on
    // the toast; the next key does, above the band.
    let rest = offset(&mut rt);
    rt.update(|s, _| s.notice = Some("A folder named Docs is already there.".into()));
    glide(&mut rt);
    assert!((offset(&mut rt) - rest).abs() < 0.5, "a stacked message leaves the page: {rest} to {}", offset(&mut rt));
    rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
    glide(&mut rt);
    let caret = rect(&rt, "caret-at").expect("the caret");
    let band = rect(&rt, "toast-band").expect("the band");
    assert!(caret[1] >= 0.0 && caret[1] + caret[3] <= band[1] + 0.5, "the next key brings the caret's line above the band: {caret:?}, band {band:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// FINDREV: with find open in the writer, find's field has the keyboard, so a toast goes by
/// where the page lays out the current match. The view moves only for a match in view and
/// under the band, by the least scroll; a match clear of the band or out of view stays put.
#[test]
fn a_toast_moves_the_writer_only_for_a_match_under_its_band() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-findrev-{}", std::process::id()));
    let text: String = (0..200).map(|i| format!("Line {i} of the note.\n\n")).collect();
    let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| {
        s.open_find(tx);
        s.reader.find.q = rune::TextEdit::new("Line 120 of");
        s.find_changed(tx);
    });
    glide(&mut rt);
    glide(&mut rt);
    let view = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("doc-scroll")).expect("the writer's view").rect;
    let offset = |rt: &mut Runtime<App>| {
        let mut at = 0.0;
        rt.update(|s, _| at = s.reader.scroll.get()[0]);
        at
    };
    // Puts the match's middle at window y `to`, shows a toast, and gives how far the view
    // moved and where the band starts.
    let mut toast_with_match_at = |to: f32| {
        rt.update(|s, _| s.reader.toast = None);
        glide(&mut rt);
        let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
        rt.update(|s, tx| {
            let at = s.reader.scroll.get()[0];
            tx.scroll_to_instant(crate::reader::SCROLL, 0.0, at + y - to);
        });
        glide(&mut rt);
        let before = offset(&mut rt);
        rt.update(|s, tx| s.toast("Saved", tx));
        glide(&mut rt);
        let band = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("toast-band") && !e.exiting).expect("the band").rect;
        (offset(&mut rt) - before, band[1], rt.find(crate::reader::FIND_CUR).map(|m| m.1))
    };
    let (moved, ..) = toast_with_match_at(view[1] + 60.0);
    assert!(moved.abs() < 0.5, "a match high in the view stays put: moved {moved}");
    let (moved, ..) = toast_with_match_at(view[1] + view[3] / 2.0);
    assert!(moved.abs() < 0.5, "a match in the middle stays put: moved {moved}");
    let (moved, ..) = toast_with_match_at(view[1] + view[3] + 900.0);
    assert!(moved.abs() < 0.5, "a match out of view below stays out: moved {moved}");
    let (moved, ..) = toast_with_match_at(view[1] - 900.0);
    assert!(moved.abs() < 0.5, "a match out of view above stays out: moved {moved}");
    let (moved, band, y) = toast_with_match_at(view[1] + view[3] - 30.0);
    let y = y.expect("the match is drawn");
    // `find` gives the middle of the match's line, 31 pt tall in the writer at its default size.
    assert!(moved > 0.5 && y < band && y + 20.0 > band, "a match under the band comes just above it: moved {moved}, match at {y}, band from {band}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// BLOCKLIFT: in the reader too a toast goes by the current match's own highlight, not its
/// block. A match on a paragraph's first line, clear of the band while the paragraph's
/// later lines run under it, stays put; a match under the band comes just above it, by the
/// least scroll; a match out of view stays out (RD-104).
#[test]
fn a_toast_moves_the_reader_only_for_a_match_under_its_band() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-blocklift-{}", std::process::id()));
    let words = "and the paragraph runs on over more lines ".repeat(8);
    let text: String = (0..80).map(|i| format!("Match {i} stays fast, {words}\n\n")).collect();
    let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| {
        s.open_find(tx);
        s.reader.find.q = rune::TextEdit::new("Match 40 stays");
        s.find_changed(tx);
    });
    glide(&mut rt);
    glide(&mut rt);
    let view = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("doc-scroll")).expect("the view").rect;
    let offset = |rt: &mut Runtime<App>| {
        let mut at = 0.0;
        rt.update(|s, _| at = s.reader.scroll.get()[0]);
        at
    };
    // Puts the match's middle at window y `to`, shows a toast, and gives how far the view
    // moved, where the band starts and where the match's middle ends.
    let mut toast_with_match_at = |to: f32| {
        rt.update(|s, _| s.reader.toast = None);
        glide(&mut rt);
        // Rows that mount as the view moves measure, so the move is made until it holds.
        for _ in 0..3 {
            let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
            rt.update(|s, tx| {
                let at = s.reader.scroll.get()[0];
                tx.scroll_to_instant(crate::reader::SCROLL, 0.0, at + y - to);
            });
            glide(&mut rt);
        }
        let before = offset(&mut rt);
        rt.update(|s, tx| s.toast("Copied the whole note", tx));
        glide(&mut rt);
        let band = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("toast-band") && !e.exiting).expect("the band").rect;
        (offset(&mut rt) - before, band[1], rt.find(crate::reader::FIND_CUR).map(|m| m.1))
    };
    let (moved, band, _) = toast_with_match_at(view[1] + view[3] / 2.0);
    assert!(moved.abs() < 0.5, "a match in the middle stays put: moved {moved}");
    // The match's line, 22 pt tall, ends 20 pt above the band; its paragraph runs under it.
    let (moved, ..) = toast_with_match_at(band - 31.0);
    assert!(moved.abs() < 0.5, "a match clear of the band stays put, whatever its paragraph does: moved {moved}");
    let (moved, ..) = toast_with_match_at(view[1] + view[3] + 900.0);
    assert!(moved.abs() < 0.5, "a match out of view below stays out: moved {moved}");
    let (moved, ..) = toast_with_match_at(view[1] - 900.0);
    assert!(moved.abs() < 0.5, "a match out of view above stays out: moved {moved}");
    let (moved, band, y) = toast_with_match_at(band + 20.0);
    let y = y.expect("the match is drawn");
    assert!(moved > 0.5 && (y + 11.0 - band).abs() < 1.5, "a match under the band comes just above it: moved {moved}, match at {y}, band from {band}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// ENDROOM: while a band shows, the page's end room is at least the band's height, so the
/// last find match comes above a band taller than the reader's room after its last line.
/// When the band goes, a view inside the extra room rides down with it, and a view above it
/// does not move (RD-104).
#[test]
fn the_last_match_sits_above_a_tall_band_and_its_room_goes_without_a_jump() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-endroom-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    let scroll = |rt: &mut Runtime<App>| {
        let mut at = [0.0; 4];
        rt.update(|s, _| at = s.reader.scroll.get());
        at
    };
    let text: String = (0..60).map(|i| format!("Line {i} of the note.\n\n")).collect();
    let long = "A folder named A folder with a name long enough to wrap the message onto a second line is already there.";
    let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((520.0, 480.0), 1.0);
    rt.update(|s, tx| {
        s.notice = Some(long.into());
        s.open_find(tx);
        s.reader.find.q = rune::TextEdit::new("Line 59 of");
        s.find_changed(tx);
    });
    glide(&mut rt);
    glide(&mut rt);
    let [at, max, ..] = scroll(&mut rt);
    assert!(max > 0.0 && (at - max).abs() < 0.5, "the case puts the reader at the end of its scroll: {at} of {max}");
    rt.update(|s, tx| s.toast("Copied the whole note", tx));
    glide(&mut rt);
    let band = rect(&rt, "toast-band").expect("the band");
    assert!(band[3] > crate::page::bottom_room(480.0) + 8.0, "the case needs a band taller than the page's end room: {band:?}");
    let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the last match is drawn");
    // `find` gives the middle of the match's line, 22 pt tall in the reader.
    assert!(y + 11.0 <= band[1] + 0.5, "the last match comes above the band: match to {}, band from {}", y + 11.0, band[1]);

    // The band goes with the view in its extra room: the view rides down, and never jumps.
    let [at, grown, ..] = scroll(&mut rt);
    rt.update(|s, _| {
        s.reader.toast = None;
        s.notice = None;
    });
    let (mut last, mut step) = (at, 0f32);
    for _ in 0..60 {
        rt.frame(DT);
        let [now, ..] = scroll(&mut rt);
        step = step.max((now - last).abs());
        last = now;
    }
    let [at, max, ..] = scroll(&mut rt);
    assert!(max < grown - 8.0 && (at - max).abs() < 0.5, "the room goes and the view ends at the end of the page: {at} of {max}, was {grown}");
    assert!(step < 6.0, "the view glides out of the room rather than jumping: {step} pt in one frame");

    // Above the extra room, the band coming and going moves nothing.
    rt.update(|_, tx| tx.scroll_to_instant(crate::reader::SCROLL, 0.0, max - 200.0));
    glide(&mut rt);
    let [before, ..] = scroll(&mut rt);
    rt.update(|s, tx| {
        s.notice = Some(long.into());
        s.toast("Copied the whole note", tx);
    });
    glide(&mut rt);
    let [shown, ..] = scroll(&mut rt);
    rt.update(|s, _| {
        s.reader.toast = None;
        s.notice = None;
    });
    let mut moved = (shown - before).abs();
    for _ in 0..60 {
        rt.frame(DT);
        let [now, ..] = scroll(&mut rt);
        moved = moved.max((now - before).abs());
    }
    assert!(moved < 0.5, "a view above the extra room stays put as the band comes and goes: moved {moved}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// ROOMREL: the band's extra end room goes a little each frame, however the band goes:
/// the toast and then the notice 0.1 s later, with or without the wheel still turning down
/// at the page's end, at 1x and 2x. No frame moves the page more than a glide would, and once
/// it rests it does not move again (RD-104).
#[test]
fn the_extra_end_room_goes_without_a_late_step() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-roomrel-{}", std::process::id()));
    let offset = |rt: &mut Runtime<App>| {
        let mut at = [0.0; 4];
        rt.update(|s, _| at = s.reader.scroll.get());
        at
    };
    let text: String = (0..60).map(|i| format!("Line {i} of the note.\n\n")).collect();
    let long = format!("A folder named {}is already there.", "A long folder name ".repeat(10));
    for scale in [1.0, 2.0] {
        for wheel in [false, true] {
            let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Preview);
            rt.on_key = Some(crate::keys::on_key);
            rt.set_viewport((520.0, 480.0), scale);
            rt.update(|s, tx| {
                s.notice = Some(long.clone());
                s.open_find(tx);
                s.reader.find.q = rune::TextEdit::new("Line 59 of");
                s.find_changed(tx);
            });
            glide(&mut rt);
            glide(&mut rt);
            rt.update(|s, tx| s.toast("Copied the whole note", tx));
            glide(&mut rt);
            let [start, grown, ..] = offset(&mut rt);
            assert!((start - grown).abs() < 0.5, "{scale}x: the case puts the view at the end of the page: {start} of {grown}");
            let (mut last, mut step, mut still, mut late) = (start, 0f32, 0, 0f32);
            for i in 0..90 {
                match i {
                    0 => rt.update(|s, _| s.reader.toast = None),
                    6 => rt.update(|s, _| s.notice = None),
                    _ => {}
                }
                if wheel && i < 40 {
                    rt.wheel(260.0, 200.0, -40.0);
                }
                rt.frame(DT);
                let [now, ..] = offset(&mut rt);
                let d = (now - last).abs();
                step = step.max(d);
                if still >= 15 {
                    late = late.max(d);
                }
                still = if d > 0.01 || i < 7 { 0 } else { still + 1 };
                last = now;
            }
            let [at, max, ..] = offset(&mut rt);
            assert!(max < grown - 30.0 && (at - max).abs() < 0.5, "{scale}x, wheel {wheel}: the room goes and the view ends at the page's end: {at} of {max}, was {grown}");
            assert!(step <= 5.0, "{scale}x, wheel {wheel}: no frame moves the page more than a glide would: {step} pt");
            assert!(late < 0.01, "{scale}x, wheel {wheel}: the page moves {late} pt after resting");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// FINDTYPE, SAMELINE: a find reveal makes one move, to one place, in both modes. With a
/// toast's band up, a letter typed that keeps the match and a step to the next hit on its
/// line move nothing; a search or a step to another line moves the page one way only, and
/// lands the match between the find bar and the band. After the band goes, a step along the
/// line still moves nothing.
#[test]
fn find_moves_the_page_once_to_one_place() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-findtype-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    let text: String = (0..80)
        .map(|i| match i {
            30 => "word word word word.\n\n".to_string(),
            50 => "word again.\n\n".to_string(),
            _ => format!("Line {i} of the note.\n\n"),
        })
        .collect();
    // Runs `f` with a toast up (when `toast`), then the frames after it: the page's offset
    // before and at each frame.
    let track = |rt: &mut Runtime<App>, toast: bool, f: &dyn Fn(&mut App, &mut rune::Tx)| {
        let mut at = vec![];
        rt.update(|s, tx| {
            at.push(s.reader.scroll.get()[0]);
            if toast {
                s.toast("Saved", tx);
            }
            f(s, tx);
        });
        for _ in 0..40 {
            rt.frame(DT);
            rt.update_if(|s, _| {
                at.push(s.reader.scroll.get()[0]);
                false
            });
        }
        at
    };
    let travel = |at: &[f32]| at.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>();
    for mode in [Mode::Source, Mode::Preview] {
        let (mut rt, _) = crate::bench::open(&dir, &text, mode);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.update(|s, tx| s.toast("Saved", tx));
        glide(&mut rt);
        let search = |q: &'static str| move |s: &mut App, tx: &mut rune::Tx| {
            s.reader.find.q = rune::TextEdit::new(q);
            s.find_changed(tx);
        };
        rt.update(|s, tx| s.open_find(tx));
        let lands = |rt: &Runtime<App>, what: &str| {
            let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
            let (bar, band) = (rect(rt, "find-bar").expect("the find bar"), rect(rt, "toast-band").expect("the band"));
            assert!(y > bar[1] + bar[3] && y < band[1], "{mode:?}, {what}: the match lands between the find bar and the band: {y}, {bar:?}, {band:?}");
        };
        let at = track(&mut rt, true, &search("wo"));
        let net = (at[at.len() - 1] - at[0]).abs();
        assert!(net > 100.0 && travel(&at) <= net + 0.5, "{mode:?}: the search moves the page one way: {net} net, {} travelled", travel(&at));
        lands(&rt, "the search");
        let at = track(&mut rt, true, &search("wor"));
        assert!(travel(&at) < 0.5, "{mode:?}: a letter that keeps the match moves nothing: {at:?}");
        for i in 0..3 {
            let at = track(&mut rt, true, &|s, tx| s.find_step(true, tx));
            assert!(travel(&at) < 0.5, "{mode:?}, step {i}: a step along the line moves nothing: {at:?}");
        }
        let at = track(&mut rt, true, &|s, tx| s.find_step(true, tx));
        let net = (at[at.len() - 1] - at[0]).abs();
        assert!(net > 100.0 && travel(&at) <= net + 0.5, "{mode:?}: a step to another line moves the page one way: {net} net, {} travelled", travel(&at));
        lands(&rt, "the step down");
        let at = track(&mut rt, true, &|s, tx| s.find_step(false, tx));
        let net = (at[at.len() - 1] - at[0]).abs();
        assert!(net > 100.0 && travel(&at) <= net + 0.5, "{mode:?}: a step back moves the page one way: {net} net, {} travelled", travel(&at));
        lands(&rt, "the step back");
        rt.update(|s, _| s.reader.toast = None);
        glide(&mut rt);
        assert!(rect(&rt, "toast-band").is_none(), "{mode:?}: the band has gone");
        let at = track(&mut rt, false, &|s, tx| s.find_step(false, tx));
        assert!(travel(&at) < 0.5, "{mode:?}: after the band goes, a step along the line moves nothing: {at:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// FINDBAND: while a band shows, find places the match it brings up in the room above the
/// band, in both modes, stepping forward and back; with no band it centres as before. The
/// reader's shorter line clears the band at 480 high by centring alone, so it runs at 400.
#[test]
fn find_lands_its_match_above_a_tall_band() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-findband-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    let text: String = (0..120).map(|i| format!("Line {i} of the note.\n\n")).collect();
    let long = format!("A folder named {}is already there.", "A long folder name ".repeat(10));
    for mode in [Mode::Source, Mode::Preview] {
        // Half the match's line: 14 pt in the writer, 11 in the reader.
        let half = if mode == Mode::Source { 14.0 } else { 11.0 };
        let (mut rt, _) = crate::bench::open(&dir, &text, mode);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((520.0, if mode == Mode::Source { 480.0 } else { 400.0 }), 1.0);
        rt.update(|s, tx| {
            s.notice = Some(long.clone());
            s.toast("Saved", tx);
        });
        glide(&mut rt);
        let band = rect(&rt, "toast-band").expect("the band");
        let view = rect(&rt, "doc-scroll").expect("the view");
        assert!(band[3] > 150.0, "{mode:?}: the case needs a tall band: {band:?}");
        rt.update(|s, tx| {
            s.open_find(tx);
            s.reader.find.q = rune::TextEdit::new("Line 4");
            s.find_changed(tx);
        });
        glide(&mut rt);
        glide(&mut rt);
        for (i, forward) in [true, true, true, false, true, true].into_iter().enumerate() {
            // A toast again each time, so the band stays its full height.
            rt.update(|s, tx| {
                s.toast("Saved", tx);
                s.find_step(forward, tx);
            });
            glide(&mut rt);
            let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
            assert!(y + half <= band[1] + 0.5 && y - half >= view[1], "{mode:?}, step {i}: the match comes above the band: {} to {}, band from {}", y - half, y + half, band[1]);
        }
        // With no band, find centres in the whole view again: the writer as WR-118 has it.
        if mode == Mode::Source {
            rt.update(|s, _| {
                s.notice = None;
                s.reader.toast = None;
            });
            glide(&mut rt);
            rt.update(|s, tx| s.find_step(true, tx));
            glide(&mut rt);
            let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
            assert!((y - (view[1] + view[3] / 2.0)).abs() < 30.0, "with no band the match is centred in the view: {y}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// FINDSTEP: a find step glides whenever it is pressed, in both modes, with no band. At each
/// gap from 0.40 to 0.70 s, as the last glide runs, lands or has just landed, no frame moves
/// the page more than a glide's frame does.
#[test]
fn a_find_step_glides_whenever_it_is_pressed() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-findstep-{}", std::process::id()));
    let text: String = (0..120).map(|i| if i >= 30 && i % 2 == 0 { format!("word at line {i}.\n\n") } else { format!("Line {i} of the note.\n\n") }).collect();
    let offset = |rt: &mut Runtime<App>| {
        let mut y = 0.0;
        rt.update_if(|s, _| {
            y = s.reader.scroll.get()[0];
            false
        });
        y
    };
    for mode in [Mode::Source, Mode::Preview] {
        let (mut rt, _) = crate::bench::open(&dir, &text, mode);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.update(|s, tx| {
            s.open_find(tx);
            s.reader.find.q = rune::TextEdit::new("word");
            s.find_changed(tx);
        });
        glide(&mut rt);
        let (start, mut moved) = (offset(&mut rt), 0);
        for gap in 24..=42 {
            rt.update(|s, tx| s.find_step(true, tx));
            let (from, mut last, mut most) = (offset(&mut rt), offset(&mut rt), 0.0f32);
            for _ in 0..gap {
                rt.frame(DT);
                let y = offset(&mut rt);
                most = most.max((y - last).abs());
                last = y;
            }
            moved += usize::from((last - from).abs() > 30.0);
            assert!(most < 30.0, "{mode:?}, a step {gap} frames after the last: the page moves {most} pt in one frame");
        }
        // The reader holds a match between 20% and 75% of the view (RD-60); the writer
        // centres each.
        let least = if mode == Mode::Source { 19 } else { 8 };
        assert!(moved >= least, "{mode:?}: {moved} of 19 steps moved the page, from {start} to {}", offset(&mut rt));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// FARRET: in the reader a find step to a match far from the view lands in one move, where
/// the match rests, centred: no frame after the one that first draws it there moves it.
/// Hits about 2,100 pt apart, four steps forward and two back, at 520 and 1280 wide.
#[test]
fn a_far_find_match_lands_in_one_move() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-farret-{}", std::process::id()));
    let text: String = (0..300).map(|i| if i % 60 == 5 { format!("word at line {i}.\n\n") } else { format!("Line {i} of the note.\n\n") }).collect();
    for (w, h) in [(520.0, 480.0), (1280.0, 800.0)] {
        let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Preview);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((w, h), 1.0);
        rt.update(|s, tx| {
            s.open_find(tx);
            s.reader.find.q = rune::TextEdit::new("word");
            s.find_changed(tx);
        });
        glide(&mut rt);
        glide(&mut rt);
        for (i, forward) in [true, true, true, true, false, false].into_iter().enumerate() {
            rt.update(|s, tx| s.find_step(forward, tx));
            let mut seen = vec![];
            for _ in 0..40 {
                rt.frame(DT);
                if let Some((_, y)) = rt.find(crate::reader::FIND_CUR) {
                    seen.push(y);
                }
            }
            let page = rt.presented(crate::reader::SCROLL).unwrap().0;
            let mid = page[1] + page[3] / 2.0;
            let last = *seen.last().expect("the match is drawn");
            assert!(seen.iter().all(|y| (y - last).abs() < 0.5), "{w}: step {i} draws the match at {seen:?}, not in one place");
            assert!((last - mid).abs() < 1.0, "{w}: step {i} rests the match at {last}, the view's middle is {mid}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// REVEALMOD: quoted-heading far find matches at 520×480 centre by their actual heading line
/// box (<= 1 pt off centre) in one move, with no post-arrival correction.
#[test]
fn a_far_quoted_heading_find_match_centres_in_one_move() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-farquote-{}", std::process::id()));
    let text: String = (0..240)
        .map(|i| match i {
            5 => "needle at start.\n\n".to_string(),
            120 => "> # Quoted needle heading\n\n".to_string(),
            210 => "> ## Another needle subhead\n\n".to_string(),
            _ => format!("Line {i} of the note.\n\n"),
        })
        .collect();
    let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((520.0, 480.0), 1.0);
    rt.update(|s, tx| {
        s.open_find(tx);
        s.reader.find.q = rune::TextEdit::new("needle");
        s.find_changed(tx);
    });
    glide(&mut rt);
    glide(&mut rt);
    for (i, forward) in [true, true, false].into_iter().enumerate() {
        rt.update(|s, tx| s.find_step(forward, tx));
        let mut seen = vec![];
        for _ in 0..40 {
            rt.frame(DT);
            if let Some((_, y)) = rt.find(crate::reader::FIND_CUR) {
                seen.push(y);
            }
        }
        let page = rt.presented(crate::reader::SCROLL).unwrap().0;
        let mid = page[1] + page[3] / 2.0;
        let last = *seen.last().expect("the match is drawn");
        assert!(seen.iter().all(|y| (y - last).abs() < 0.5), "step {i} drew quoted heading match at {seen:?}, not in one place");
        assert!((last - mid).abs() <= 1.0, "step {i} rested quoted heading match at {last}, view middle is {mid}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// REVEALMOD: M2 (toast just before wheel notches never reverses or drops swipe distance),
/// M3 (deferred caret lift after swipe + toast glides smoothly at <= 24 pt/frame on next key),
/// and post-typing Save (Enter then Ctrl+S 0.05 s later lifts the caret cleanly above band).
#[test]
fn reveal_controller_handles_m2_m3_and_post_typing_save() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-revealmod-{}", std::process::id()));
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    let offset = |rt: &mut Runtime<App>| {
        let mut at = 0.0;
        rt.update_if(|s, _| {
            at = s.reader.scroll.get()[0];
            false
        });
        at
    };
    let text: String = (0..200).map(|i| format!("Line {i} of the note.\n\n")).collect();

    // M2: Ctrl+End, Ctrl+S, then two notched +120 wheel events starting 1 frame later.
    let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.focus_editor(tx));
    rt.key(KeyEvent { key: Key::End, mods: ctrl(false) });
    glide(&mut rt);
    let notch = || rune::WheelEvent::new(0.0, 120.0).at(1024.0, 350.0).precise(false).notch(true);
    let start = offset(&mut rt);
    let mut at = vec![start];
    for i in 0..60 {
        match i {
            0 => rt.key(KeyEvent { key: Key::Command('s'), mods: ctrl(false) }),
            1 | 4 => rt.wheel_event(notch()),
            _ => {}
        }
        rt.frame(DT);
        at.push(offset(&mut rt));
    }
    let back = at.windows(2).map(|w| w[1] - w[0]).fold(0.0f32, f32::max);
    let net = start - at[at.len() - 1];
    assert!(back < 3.0, "M2: toast reversed swipe by {back} pt");
    assert!(net >= 225.0, "M2: full swipe distance lost: {net} pt of 240");

    // M3: Ctrl+End, +60 wheel, Ctrl+S, then Right glides smoothly (<= 24 pt/frame).
    let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.focus_editor(tx));
    rt.key(KeyEvent { key: Key::End, mods: ctrl(false) });
    glide(&mut rt);
    rt.wheel_event(rune::WheelEvent::new(0.0, 60.0).at(700.0, 400.0).precise(false).notch(true));
    for _ in 0..2 {
        rt.frame(DT);
    }
    rt.key(KeyEvent { key: Key::Command('s'), mods: ctrl(false) });
    glide(&mut rt);
    let mut last = offset(&mut rt);
    let mut max_step = 0.0f32;
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    for _ in 0..40 {
        rt.frame(DT);
        let now = offset(&mut rt);
        max_step = max_step.max((now - last).abs());
        last = now;
    }
    assert!(max_step <= 24.0, "M3: deferred caret reveal jumped {max_step} pt in one frame");
    let band = rect(&rt, "toast-band").expect("M3: toast band shows");
    let caret = rect(&rt, "caret-at").expect("M3: caret shows");
    assert!(caret[1] + caret[3] <= band[1] + 2.0, "M3: caret {caret:?} stayed under band {band:?}");

    // Post-typing Save: Enter at EOF then Ctrl+S 3 frames (~0.05 s) later lifts caret above band.
    let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.focus_editor(tx));
    rt.key(KeyEvent { key: Key::End, mods: ctrl(false) });
    glide(&mut rt);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    for _ in 0..3 {
        rt.frame(DT);
    }
    rt.key(KeyEvent { key: Key::Command('s'), mods: ctrl(false) });
    glide(&mut rt);
    let band = rect(&rt, "toast-band").expect("post-type Save: toast band shows");
    let caret = rect(&rt, "caret-at").expect("post-type Save: caret shows");
    assert!(caret[1] + caret[3] <= band[1] + 2.0, "post-type Save: caret {caret:?} stayed under band {band:?}");

    // REVEALWEL: rapid deferred typing burst settles within <= 1.5 pt of reduced motion.
    let run_burst = |reduced: bool| -> f32 {
        // SAFETY: held under ENV lock.
        unsafe {
            std::env::set_var("TARN_REDUCED_MOTION", if reduced { "1" } else { "0" });
        }
        let (mut rt, _) = crate::bench::open(&dir, &text, Mode::Source);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.update(|s, tx| s.focus_editor(tx));
        rt.key(KeyEvent { key: Key::End, mods: ctrl(false) });
        glide(&mut rt);
        rt.wheel_event(rune::WheelEvent::new(0.0, 60.0).at(640.0, 400.0).precise(false).notch(true));
        for _ in 0..2 {
            rt.frame(DT);
        }
        rt.key(KeyEvent { key: Key::Command('s'), mods: ctrl(false) });
        glide(&mut rt);
        for ch in "hello world".chars() {
            rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
            rt.frame(DT);
        }
        glide(&mut rt);
        let caret = rect(&rt, "caret-at").expect("burst caret");
        // SAFETY: held under ENV lock.
        unsafe {
            std::env::remove_var("TARN_REDUCED_MOTION");
        }
        caret[1] + caret[3]
    };
    let norm_bot = run_burst(false);
    let red_bot = run_burst(true);
    assert!((norm_bot - red_bot).abs() <= 1.5, "REVEALWEL: burst settle norm={norm_bot:.2} vs reduced={red_bot:.2} (diff {:.2} pt)", (norm_bot - red_bot).abs());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A focused row's whole ring shows (RING): Home and End in the tree, the search results
/// and the outline scroll the row's ring, a 3 point gap and a 2 point stroke past the row,
/// inside the list, and each end of the list leaves room for it.
#[test]
fn a_focused_rows_ring_stays_inside_its_list() {
    // The ring's reach past the row, as `ui::focus_ring` draws it: its gap and its stroke.
    const RING: f32 = 5.0;
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-ring-{}", std::process::id()));
    // Forty more notes, so the tree and the results scroll; the folder opens again to read
    // them, as `garden` makes the folder new.
    let mut rt = garden(&dir, Mode::Preview);
    let root = dir.join("notes");
    for i in 0..40 {
        std::fs::write(root.join(format!("n{i:02}.md")), format!("# N{i}\n\nA row. #many\n")).unwrap();
    }
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_file("note.md", None, tx);
        s.mode = Mode::Preview;
        s.persist.left_open = true;
        s.persist.right_open = true;
        s.expanded.insert("Box".into());
        tx.blur();
    });
    settle(&mut rt);
    let rect = |rt: &Runtime<App>, k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect);
    let mut fails = Vec::new();
    let mut look = |rt: &mut Runtime<App>, k: Key, list: &str, case: &str| {
        key(rt, k, Mods::default());
        glide(rt);
        let Some(at) = focused(rt) else { return fails.push(format!("{case}: nothing focused")) };
        let (Some(r), Some(v)) = (rect(rt, &at), rect(rt, list)) else { return fails.push(format!("{case}: no rect for {at} or {list}")) };
        let (top, bottom) = (r[1] - RING, r[1] + r[3] + RING);
        if top < v[1] - 0.5 || bottom > v[1] + v[3] + 0.5 {
            fails.push(format!("{case}: {at} ring y {top} to {bottom}, list shows y {} to {}", v[1], v[1] + v[3]));
        }
    };
    // F6 lands on the active tab (SB-97); the tree's row is the next stop's.
    rt.update(|s, tx| tx.focus(s.tree_stop().unwrap(), true));
    settle(&mut rt);
    look(&mut rt, Key::End, "side-scroll", "the tree's last row");
    look(&mut rt, Key::Home, "side-scroll", "the tree's first row");
    rt.update(|s, tx| s.search_tag("many", tx));
    settle(&mut rt);
    key(&mut rt, Key::Down, Mods::default());
    assert!(focused(&rt).is_some_and(|k| k.starts_with("res-")), "Down from search puts the keyboard on a result: {:?}", focused(&rt));
    look(&mut rt, Key::End, "results-scroll", "the last result");
    look(&mut rt, Key::Home, "results-scroll", "the first result");
    // Esc clears the search to the field, and the next gives the note the keyboard.
    key(&mut rt, Key::Escape, Mods::default());
    key(&mut rt, Key::Escape, Mods::default());
    key(&mut rt, Key::Function(6), Mods::default());
    look(&mut rt, Key::End, "outline-scroll", "the outline's last row");
    look(&mut rt, Key::Home, "outline-scroll", "the outline's first row");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(fails.is_empty(), "rings cut by a list's edge:\n{}", fails.join("\n"));
}

/// A window on a small folder, in preview with the outline docked: the note and a folder
/// `Box` with two notes, and a tag in each.
/// `garden` with `Box/b.md` open beside `note.md`, which stays active, so the Open shelf shows
/// (SB-125).
fn garden_shelf(dir: &std::path::Path, mode: Mode) -> Runtime<App> {
    let mut rt = garden(dir, mode);
    rt.update(|s, tx| {
        s.open_file("Box/b.md", None, tx);
        s.open_file("note.md", None, tx);
        tx.blur();
    });
    settle(&mut rt);
    rt
}

fn garden(dir: &std::path::Path, mode: Mode) -> Runtime<App> {
    let (mut rt, _) = crate::bench::open(dir, &format!("{NOTE}\n## Second\n\n{}### Third\n\nEnd. #kept\n", "More text to scroll by.\n\n".repeat(80)), mode);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Box")).unwrap();
    std::fs::write(root.join("Box/a.md"), "# A\n\nSee [[note]]. #kept\n").unwrap();
    std::fs::write(root.join("Box/b.md"), "# B\n").unwrap();
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_file("note.md", None, tx);
        s.mode = mode;
        s.persist.right_open = true;
        s.persist.left_open = true;
        s.expanded.insert("Box".into());
        tx.blur();
    });
    settle(&mut rt);
    rt
}

/// The key event Rune sends for a chord with Ctrl or Alt.
fn chord_event(c: &crate::keymap::Chord) -> KeyEvent {
    use crate::keymap::K;
    let key = match c.key {
        K::Char(ch) if c.ctrl => Key::Command(ch),
        K::Char(ch) => Key::Text(ch.to_string()),
        K::Enter => Key::Enter,
        K::Tab => Key::Tab,
        K::Up => Key::Up,
        K::Down => Key::Down,
        K::Left => Key::Left,
        K::Right => Key::Right,
        K::PageUp => Key::PageUp,
        K::PageDown => Key::PageDown,
        K::F(n) => Key::Function(n),
        other => panic!("no key event for {other:?}"),
    };
    KeyEvent { key, mods: Mods { cmd: c.ctrl, ctrl: c.ctrl && !cfg!(target_os = "macos"), shift: c.shift, alt: c.alt, ..Mods::default() } }
}

/// What a key can change in the app, as one string to compare.
fn state(rt: &mut Runtime<App>) -> String {
    let mut out = String::new();
    rt.update_if(|s, _| {
        let layers: Vec<_> = s.open_layers().map(crate::layer::Layer::kind).collect();
        let toast = s.reader.toast.as_ref().map(|t| t.0.clone());
        // The MCP token is new in every window.
        let mut persist = s.persist.clone();
        persist.settings.mcp.token.clear();
        let text: String = s.active_text().chars().take(80).collect();
        out = format!("{:?}", (s.mode, &s.active, &s.tabs, layers, s.reader.find.open, &s.reader.find.q.text, toast, text, s.focus, s.reader.wide, persist));
        false
    });
    out
}

fn text_key(rt: &mut Runtime<App>, t: &str) {
    let shift = t.chars().all(|c| c.is_ascii_uppercase());
    key(rt, Key::Text(t.into()), Mods { shift, ..Mods::default() });
}

/// Lets a glide or a scroll finish.
fn glide(rt: &mut Runtime<App>) {
    for _ in 0..40 {
        rt.frame(DT);
    }
}

/// The focus rule (`crate::focus`) as a matrix: every stop, reached with the keyboard
/// alone, crossed with the reader's keys, with each way it can go away, and with a layer
/// that closes over it.
#[test]
fn every_stop_follows_the_focus_rule() {
    use crate::focus::{Pane, stop};
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-focus-matrix-{}", std::process::id()));
    let mut fails = Vec::new();

    // Every focusable element in the panes is a stop of the table, in its pane.
    for mode in [Mode::Preview, Mode::Source] {
        let rt = garden_shelf(&dir, mode);
        for e in rt.elements().into_iter().filter(|e| e.focusable) {
            let k = e.key.clone().unwrap_or_default();
            let want = if e.path.contains("sidebar/") {
                Pane::Sidebar
            } else if e.path.contains("/outline/") {
                Pane::Outline
            } else if e.path.contains("/toolbar/") {
                Pane::Note
            } else {
                continue;
            };
            if stop(&k) != Some(want) {
                fails.push(format!("{mode:?}: {k} ({}) is not a {want:?} stop", e.path));
            }
        }
    }

    // Reachable from the keyboard alone: Tab from the reader reaches every major composite stop
    // (sidebar header controls, Open tabs, Vault tree, search, sidebar footer, topbar crumb,
    // topbar actions, Preview sections, Outline Contents & Linked from), and arrows step inside
    // each composite group.
    let mut rt = garden_shelf(&dir, Mode::Preview);
    // The sidebar header is one stop (SB-80): Tab reaches the toggle, arrows the rest.
    let wants = ["toggle-left", "file:", "foot-tags", "copy-path", "copy-all", "preview-sec:", "outline-filter-btn", "ol-", "bl-"];
    let mut reached = Vec::new();
    for _ in 0..120 {
        key(&mut rt, Key::Tab, Mods::default());
        reached.extend(focused(&rt));
        if wants.iter().all(|w| reached.iter().any(|k| k.starts_with(w))) {
            break;
        }
    }
    for want in wants {
        if !reached.iter().any(|k| k.starts_with(want)) {
            fails.push(format!("Tab never reaches {want}"));
        }
    }
    // The tags button puts "#" in the field with the keyboard there, and Tab reaches the
    // tags. Pressed again it clears the field.
    rt.update(|_, tx| tx.focus("foot-tags", true));
    settle(&mut rt);
    key(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt);
    let query = |rt: &mut Runtime<App>| {
        let mut q = String::new();
        rt.update_if(|s, _| {
            q = s.query.text.clone();
            false
        });
        q
    };
    if focused(&rt).as_deref() != Some("search") || query(&mut rt) != "#" {
        fails.push(format!("Enter on the tags button: focus on {:?}, query {:?}", focused(&rt), query(&mut rt)));
    }
    if !(0..4).any(|_| {
        key(&mut rt, Key::Tab, Mods::default());
        focused(&rt).is_some_and(|f| f.starts_with("res-tag:"))
    }) {
        fails.push(format!("Tab from the top search field never reaches a tag: focus on {:?}", focused(&rt)));
    }
    rt.update(|_, tx| tx.focus("foot-tags", true));
    settle(&mut rt);
    key(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt);
    if !query(&mut rt).is_empty() {
        fails.push(format!("the tags button again leaves {:?} in the field", query(&mut rt)));
    }
    rt.update(|s, tx| s.open_search(tx));
    settle(&mut rt);
    for c in ["k", "e", "p", "t"] {
        text_key(&mut rt, c);
    }
    key(&mut rt, Key::Down, Mods::default());
    let first = focused(&rt).unwrap_or_default();
    if !first.starts_with("res-") {
        fails.push(format!("Down in the search field: focus on {first}"));
    }
    key(&mut rt, Key::Up, Mods::default());
    if focused(&rt).as_deref() != Some("search") {
        fails.push(format!("Up from the first result: focus on {:?}", focused(&rt)));
    }
    let keys: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("res-")).collect();
    let unique: std::collections::HashSet<&String> = keys.iter().collect();
    if keys.len() < 2 || unique.len() != keys.len() {
        fails.push(format!("the results' rows share keys: {keys:?}"));
    }
    // In the writer Tab indents, so F6 leaves the editor for the sidebar, and Tab goes on
    // from there to the toolbar.
    let mut rt = garden_shelf(&dir, Mode::Source);
    for _ in 0..2 {
        key(&mut rt, Key::Function(6), Mods::default());
    }
    let mut bar = Vec::new();
    for _ in 0..40 {
        key(&mut rt, Key::Tab, Mods::default());
        if let Some(k) = focused(&rt).filter(|k| k.starts_with("fmt-")) {
            bar.push(k);
            key(&mut rt, Key::Right, Mods::default());
            bar.extend(focused(&rt));
            key(&mut rt, Key::Tab, Mods::default());
            bar.extend(focused(&rt));
            break;
        }
    }
    if bar.len() != 3 || !bar[1].starts_with("fmt-") || bar[1] == bar[0] || bar[2].starts_with("fmt-") {
        fails.push(format!("the toolbar is not one Tab stop with Right inside: {bar:?}"));
    }

    // Every shortcut with Ctrl or Alt acts from a stop as it does with the keyboard on the
    // note (CHORD), in both modes. Quit and Insert an image are left out: they reach the
    // platform, not the app's state.
    for (mode, stops) in [(Mode::Preview, ["file:Box|a.md", "notes-sort", "ol-0"]), (Mode::Source, ["file:Box|a.md", "notes-sort", "fmt-bold"])] {
        let mut rt = garden_shelf(&dir, mode);
        let mut now = None;
        rt.update_if(|s, _| {
            now = Some(crate::keys::page_stack(s));
            false
        });
        let ctxs = now.expect("read");
        let mut chords = Vec::new();
        for a in crate::keymap::TABLE.iter().filter(|a| a.ctx.iter().any(|c| ctxs.contains(c)) && crate::keys::handler(a.id).is_some()) {
            if matches!(a.status, crate::keymap::Status::Deferred | crate::keymap::Status::Dropped) || matches!(a.id, "app.quit" | "app.insert-image") {
                continue;
            }
            for c in a.default_chords().iter().filter_map(|s| crate::keymap::parse(s)).filter(|seq| seq.len() == 1).map(|seq| seq[0]) {
                if (c.ctrl || c.alt) && !chords.iter().any(|(_, d)| *d == c) {
                    chords.push((a.id, c));
                }
            }
        }
        for (i, (id, c)) in chords.into_iter().enumerate() {
            let ev = chord_event(&c);
            let on = |stop: Option<&'static str>| {
                let mut rt = garden_shelf(&dir, mode);
                if mode == Mode::Source {
                    rt.update(|s, tx| {
                        s.cur_edit().set_selection(0, 0);
                        s.focus_editor(tx);
                    });
                    settle(&mut rt);
                }
                if let Some(k) = stop {
                    rt.update(move |_, tx| tx.focus(k, true));
                    settle(&mut rt);
                }
                rt.key(ev.clone());
                settle(&mut rt);
                state(&mut rt)
            };
            let stop = stops[i % stops.len()];
            let (note, from_stop) = (on(None), on(Some(stop)));
            if note != from_stop {
                fails.push(format!("{mode:?}: {id} ({c:?}) from {stop} acts differently than from the note:\n  note {note}\n  stop {from_stop}"));
            }
        }
    }
    // The editor's own chords (undo, redo, select all, the clipboard's) live in its text
    // field, outside the keymap. From a stop that is not a text field they act as from the
    // note: in the writer docked and from the 640 drawer, where the editor then has the
    // keyboard, and in preview. A text field keeps them for itself (CTRLZ).
    let edits = [('z', false), ('z', true), ('y', false), ('a', false), ('x', false), ('c', false), ('v', false)];
    for (mode, width) in [(Mode::Source, 1280.0), (Mode::Source, 640.0), (Mode::Preview, 1280.0)] {
        for (c, shift) in edits {
            let on = |stop: bool| {
                let mut rt = garden_shelf(&dir, mode);
                rt.set_viewport((width, 800.0), 1.0);
                settle(&mut rt);
                if mode == Mode::Source {
                    rt.update(|s, tx| {
                        s.cur_edit().set_selection(0, 0);
                        s.focus_editor(tx);
                    });
                    settle(&mut rt);
                    for t in ["Q", "Q"] {
                        text_key(&mut rt, t);
                    }
                }
                if stop && width < 1000.0 {
                    // The drawer opens on the search field, a text field that keeps the
                    // chords (CTRLZ): the case moves to a row in it.
                    key(&mut rt, Key::Command('b'), ctrl(true));
                    rt.update(|_, tx| tx.focus("file:Box|a.md", true));
                    settle(&mut rt);
                } else if stop {
                    rt.update(|_, tx| tx.focus("file:Box|a.md", true));
                    settle(&mut rt);
                }
                let from = focused(&rt).unwrap_or_default();
                key(&mut rt, Key::Command(c), ctrl(shift));
                if mode == Mode::Source {
                    text_key(&mut rt, "W");
                }
                (from, focused(&rt), state(&mut rt))
            };
            let ((_, _, note), (from, after, from_stop)) = (on(false), on(true));
            if crate::focus::stop(&from).is_none() {
                fails.push(format!("{mode:?} at {width}: the case did not put the keyboard on a stop ({from})"));
            }
            if note != from_stop {
                fails.push(format!("{mode:?} at {width}: Ctrl+{}{c} from {from} acts differently than from the note:\n  note {note}\n  stop {from_stop}", if shift { "Shift+" } else { "" }));
            }
            if mode == Mode::Source && after.as_deref() != Some("editor") {
                fails.push(format!("at {width}: after Ctrl+{c} from {from} the keyboard is on {after:?}, not the editor"));
            }
        }
    }
    let read = |rt: &mut Runtime<App>| {
        let mut got = (String::new(), String::new());
        rt.update_if(|s, _| {
            got = (s.query.text.clone(), s.active_text().to_string());
            false
        });
        got
    };
    let mut rt = garden_shelf(&dir, Mode::Source);
    rt.update(|s, tx| s.open_search(tx));
    settle(&mut rt);
    text_key(&mut rt, "box");
    let (_, before) = read(&mut rt);
    key(&mut rt, Key::Command('a'), ctrl(false));
    text_key(&mut rt, "W");
    let (query, text) = read(&mut rt);
    if focused(&rt).as_deref() != Some("search") || query != "W" || text != before {
        fails.push(format!("Ctrl+A in the search field: focus {:?}, query {query:?}, note changed {}", focused(&rt), text != before));
    }

    // A note deleted from its focused row by keys (Shift+F10, Down to Delete note, Enter):
    // the row is gone, so the note has the keyboard (DEL). In the writer the note deleted is
    // the open one, and the next one shows its text at once, though it never had an
    // editor; in preview the note shown stays and its keys work.
    let mut rt = garden_shelf(&dir, Mode::Source);
    rt.update(|s, _| s.tabs.push("Box/b.md".into()));
    rt.update(|_, tx| tx.focus("file:note.md", true));
    settle(&mut rt);
    key(&mut rt, Key::Function(10), Mods { shift: true, ..Mods::default() });
    for k in [Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Enter] {
        key(&mut rt, k, Mods::default());
    }
    let field = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("editor")).and_then(|e| e.text).unwrap_or_default();
    if !field.starts_with("# B") {
        fails.push(format!("after deleting the open note, the editor shows {field:?}, not the next note"));
    }
    for c in ["Q", "Q"] {
        text_key(&mut rt, c);
    }
    let after = seen(&mut rt);
    if after.layers != 0 || !after.text.contains("QQ") {
        fails.push(format!("the open note deleted from its row: typing went to {:?} (layers {}, text {:?})", focused(&rt), after.layers, after.text));
    }
    let mut rt = garden_shelf(&dir, Mode::Preview);
    rt.update(|_, tx| tx.focus("file:Box|a.md", true));
    settle(&mut rt);
    key(&mut rt, Key::Function(10), Mods { shift: true, ..Mods::default() });
    for k in [Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Enter] {
        key(&mut rt, k, Mods::default());
    }
    let y0 = seen(&mut rt).page_y;
    key(&mut rt, Key::Down, Mods::default());
    glide(&mut rt);
    let after = seen(&mut rt);
    if rt.elements().iter().any(|e| e.key.as_deref() == Some("file:Box|a.md")) || after.layers != 0 || after.page_y > y0 - 5.0 {
        fails.push(format!("a note deleted from its row in preview: then Down does nothing (focus {:?}, layers {}, page {y0} to {})", focused(&rt), after.layers, after.page_y));
    }
    // In the drawer too: a tree row focused in it, Ctrl+F closes the drawer and opens find.
    let mut rt = garden_shelf(&dir, Mode::Preview);
    rt.set_viewport((640.0, 480.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| s.toggle_left(tx));
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("file:Box|a.md", true));
    settle(&mut rt);
    key(&mut rt, Key::Command('f'), ctrl(false));
    let after = seen(&mut rt);
    if !after.find || after.layers != 0 {
        fails.push(format!("Ctrl+F from a row in the drawer: find {}, layers {}", after.find, after.layers));
    }

    // The stops, as a key and the ways each goes away. Every way leaves the page's
    // reader keys working.
    let ctrl_shift_b = |rt: &mut Runtime<App>| key(rt, Key::Command('b'), ctrl(true));
    let zen = |rt: &mut Runtime<App>| key(rt, Key::Command('.'), ctrl(false));
    let esc = |rt: &mut Runtime<App>| key(rt, Key::Escape, Mods::default());
    let outline_key = |rt: &mut Runtime<App>| text_key(rt, "o");
    type Away = (&'static str, fn(&mut Runtime<App>));
    let side: Vec<Away> = vec![("Ctrl+Shift+B", ctrl_shift_b), ("zen", zen), ("Esc", esc)];
    let outline: Vec<Away> = vec![("o", outline_key), ("zen", zen), ("Esc", esc)];
    let stops: [(&str, &Vec<Away>); 10] = [
        ("vault-switcher", &side),
        ("new-note", &side),
        ("notes-sort", &side),
        ("dir:Box", &side),
        ("file:Box|a.md", &side),
        ("foot-tags", &side),
        ("foot-settings", &side),
        ("search", &side),
        ("ol-0", &outline),
        ("bl-0", &outline),
    ];
    for (k, aways) in stops {
        let mut rt = garden_shelf(&dir, Mode::Preview);
        if k == "search" {
            rt.update(|s, tx| s.open_search(tx));
            settle(&mut rt);
        }
        let k2 = k.to_string();
        rt.update(move |_, tx| tx.focus(k2, true));
        settle(&mut rt);
        if focused(&rt).as_deref() != Some(k) {
            fails.push(format!("{k}: cannot take focus ({:?})", focused(&rt)));
            continue;
        }
        // The reader's keys do not reach the reader behind a stop.
        let y0 = seen(&mut rt).page_y;
        for c in ["j", "G", "n", "w"] {
            text_key(&mut rt, c);
        }
        key(&mut rt, Key::PageDown, Mods::default());
        glide(&mut rt);
        let after = seen(&mut rt);
        if (after.page_y - y0).abs() > 0.5 || after.layers != 0 {
            fails.push(format!("{k}: a reader key acted behind it (page {y0} to {}, layers {})", after.page_y, after.layers));
        }
        // A layer that closes gives the stop back with its ring.
        let mut rt = garden_shelf(&dir, Mode::Preview);
        if k == "search" {
            rt.update(|s, tx| s.open_search(tx));
            settle(&mut rt);
        }
        let k2 = k.to_string();
        rt.update(move |_, tx| tx.focus(k2, true));
        settle(&mut rt);
        key(&mut rt, Key::Command('k'), ctrl(false));
        key(&mut rt, Key::Escape, Mods::default());
        let ring = rt.elements().into_iter().find(|e| e.focused).map(|e| (e.key, e.focus_visible));
        if ring != Some((Some(k.to_string()), true)) {
            fails.push(format!("{k}: after the palette closes, focus is {ring:?}"));
        }
        // However the stop goes away, the reader has its keys back.
        for (how, away) in aways.iter() {
            for (label, press) in [("Space", Key::Text(" ".into())), ("Down", Key::Down)] {
                let mut rt = garden_shelf(&dir, Mode::Preview);
                if k == "search" {
                    rt.update(|s, tx| s.open_search(tx));
                    settle(&mut rt);
                }
                let k2 = k.to_string();
                rt.update(move |_, tx| tx.focus(k2, true));
                settle(&mut rt);
                away(&mut rt);
                glide(&mut rt);
                let y0 = seen(&mut rt).page_y;
                key(&mut rt, press, Mods::default());
                glide(&mut rt);
                let y1 = seen(&mut rt).page_y;
                if y1 > y0 - 5.0 {
                    fails.push(format!("{k}, then {how}: {label} does nothing ({y0} to {y1})"));
                }
            }
        }
    }

    // F6 moves between the panes, round; Shift+F6 goes back. The note's links are skipped.
    let mut rt = garden_shelf(&dir, Mode::Preview);
    let f6 = |rt: &mut Runtime<App>, back: bool| key(rt, Key::Function(6), Mods { shift: back, ..Mods::default() });
    let mut path = Vec::new();
    for _ in 0..4 {
        f6(&mut rt, false);
        path.push(focused(&rt).filter(|k| k != crate::focus::NOTE).map(|k| stop(&k).map_or(k.clone(), |p| format!("{p:?}"))).unwrap_or_else(|| "Note".into()));
    }
    if path != ["Outline", "Sidebar", "Note", "Outline"] {
        fails.push(format!("F6 goes {path:?}"));
    }
    f6(&mut rt, true);
    f6(&mut rt, true);
    if focused(&rt).is_none_or(|k| stop(&k) != Some(Pane::Sidebar)) {
        fails.push(format!("Shift+F6 twice from the outline goes to {:?}", focused(&rt)));
    }
    let mut rt = garden_shelf(&dir, Mode::Source);
    rt.update(|s, tx| s.focus_editor(tx));
    settle(&mut rt);
    f6(&mut rt, false);
    if focused(&rt).is_none_or(|k| stop(&k) != Some(Pane::Outline)) {
        fails.push(format!("F6 in the writer goes to {:?}", focused(&rt)));
    }
    f6(&mut rt, false);
    f6(&mut rt, false);
    if !seen(&mut rt).editor_focused {
        fails.push(format!("F6 twice from the outline in the writer goes to {:?}, not the editor", focused(&rt)));
    }

    // Into the writer by Tab from the toolbar, Shift+Tab or Shift+F6 from the outline, the
    // caret stays where it was, in view.
    let caret_y = |rt: &Runtime<App>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("caret-at")).map(|e| e.rect[1]);
    let tab = |rt: &mut Runtime<App>| key(rt, Key::Tab, Mods::default());
    let shift_tab = |rt: &mut Runtime<App>| key(rt, Key::Tab, Mods { shift: true, ..Mods::default() });
    let shift_f6 = |rt: &mut Runtime<App>| key(rt, Key::Function(6), Mods { shift: true, ..Mods::default() });
    let ways: [(&str, &str, fn(&mut Runtime<App>)); 3] = [("fmt-bold", "Tab", tab), ("ol-0", "Shift+Tab", shift_tab), ("ol-0", "Shift+F6", shift_f6)];
    for (from, how, press) in ways {
        let mut rt = garden_shelf(&dir, Mode::Source);
        rt.update(|s, tx| {
            s.cur_edit().set_selection(0, 0);
            s.focus_editor(tx);
        });
        glide(&mut rt);
        let y0 = caret_y(&rt);
        let from2 = from.to_string();
        rt.update(move |_, tx| tx.focus(from2, true));
        settle(&mut rt);
        press(&mut rt);
        glide(&mut rt);
        let y1 = caret_y(&rt);
        if !seen(&mut rt).editor_focused || y0.is_none() || y1.is_none_or(|y| (y - y0.unwrap()).abs() > 0.5 || !(0.0..800.0).contains(&y)) {
            fails.push(format!("{how} from {from} into the writer: focus {:?}, caret y {y0:?} to {y1:?}", focused(&rt)));
        }
    }

    // Once the note has the keyboard, Tab goes on from the note, into its links, however
    // the note got it: Esc from a stop, or the stop's pane hidden and shown again.
    let hide_show = |rt: &mut Runtime<App>| {
        key(rt, Key::Command('b'), ctrl(true));
        key(rt, Key::Command('b'), ctrl(true));
    };
    let back: [(&str, fn(&mut Runtime<App>)); 2] = [("Esc", esc), ("the sidebar hidden and shown", hide_show)];
    for (how, away) in back {
        let mut rt = garden_shelf(&dir, Mode::Preview);
        // Box/a.md has its links at the top, where the reader has them laid out.
        rt.update(|s, tx| s.open_file("Box/a.md", None, tx));
        settle(&mut rt);
        rt.update(|_, tx| tx.focus("file:Box|a.md", true));
        settle(&mut rt);
        away(&mut rt);
        glide(&mut rt);
        tab(&mut rt);
        let in_note = |k: &str| {
            k.starts_with("wiki:")
                || k.starts_with("tag:")
                || k.starts_with("page-fold:")
                || k.starts_with("preview-sec:")
                || k == "anchor"
                || k.starts_with("block-edit:")
        };
        if !focused(&rt).is_some_and(|k| in_note(&k)) {
            fails.push(format!("a sidebar row, then {how}: Tab goes to {:?}, not inside the note", focused(&rt)));
        }
        let mut hit_link = focused(&rt).is_some_and(|k| k.starts_with("wiki:") || k.starts_with("tag:"));
        for _ in 0..8 {
            if hit_link {
                break;
            }
            tab(&mut rt);
            if focused(&rt).is_some_and(|k| k.starts_with("wiki:") || k.starts_with("tag:")) {
                hit_link = true;
            }
        }
        if !hit_link {
            fails.push(format!("a sidebar row, then {how}: Tab never reaches the note's link ({:?})", focused(&rt)));
        }
    }

    // A text result opens in the current mode (SB-64). In the writer the caret is at the
    // match's start with nothing selected, as find leaves it: the next key types there. In
    // preview the reader's find marks the match, and the reader has the keyboard.
    for mode in [Mode::Source, Mode::Preview] {
        let mut rt = garden_shelf(&dir, mode);
        rt.update(|s, _| s.query = rune::TextEdit::new("kept"));
        settle(&mut rt);
        rt.update(|_, tx| tx.focus("res-text:Box|a.md", true));
        settle(&mut rt);
        key(&mut rt, Key::Enter, Mods::default());
        glide(&mut rt);
        let mut got = (0, 0, 0, false, String::new());
        rt.update_if(|s, _| {
            let e = s.cur_edit();
            got = (e.anchor, e.focus, e.text.find("kept").unwrap_or(usize::MAX), s.reader.find.open, s.reader.find.searched.clone());
            false
        });
        let (anchor, caret, at, find, searched) = got;
        let before = seen(&mut rt);
        if mode == Mode::Source {
            text_key(&mut rt, "Q");
            let after = seen(&mut rt);
            if before.mode != mode || !before.editor_focused || anchor != caret || caret != at || !after.text.contains("Qkept") {
                fails.push(format!("a text result in the writer: mode {:?}, editor focused {}, selection {anchor}..{caret}, match at {at}", before.mode, before.editor_focused));
            }
        } else if before.mode != mode || !find || searched != "kept" || !matches!(focused(&rt).as_deref(), None | Some(crate::focus::NOTE)) {
            fails.push(format!("a text result in preview: mode {:?}, find open {find} for {searched:?}, focus {:?}", before.mode, focused(&rt)));
        }
    }

    // Enter on a note's row in the sidebar's drawer closes the drawer and gives the note
    // the keyboard, whether that note was open or not.
    for mode in [Mode::Preview, Mode::Source] {
        for row in ["file:note.md", "file:Box|a.md"] {
            let mut rt = garden_shelf(&dir, mode);
            rt.set_viewport((640.0, 480.0), 1.0);
            settle(&mut rt);
            rt.update(|s, tx| s.toggle_left(tx));
            settle(&mut rt);
            let row2 = row.to_string();
            rt.update(move |_, tx| tx.focus(row2, true));
            settle(&mut rt);
            key(&mut rt, Key::Enter, Mods::default());
            glide(&mut rt);
            let before = seen(&mut rt);
            let at = focused(&rt);
            if mode == Mode::Preview {
                key(&mut rt, Key::Down, Mods::default());
            } else {
                text_key(&mut rt, "Q");
            }
            glide(&mut rt);
            let after = seen(&mut rt);
            // Box/a.md is too short to scroll: the reader has the keyboard when nothing else does.
            let keys = match mode {
                Mode::Preview if row == "file:note.md" => after.page_y < before.page_y - 5.0,
                Mode::Preview => at.is_none() || at.as_deref() == Some(crate::focus::NOTE),
                _ => after.text.matches('Q').count() > before.text.matches('Q').count(),
            };
            if before.layers != 0 || !keys {
                fails.push(format!("{mode:?}: Enter on {row} in the drawer: layers {}, focus {at:?}, the next key reached the note: {keys}", before.layers));
            }
        }
    }

    // A menu's item that opens the name field gives it the keyboard (REN): Rename and New
    // note here, picked by keys from a row's menu, in the sidebar's drawer and docked. The
    // drawer closes, the field has focus with its text selected, and a typed name goes
    // into it, never into the note.
    for size in [(640.0, 480.0), (1280.0, 800.0)] {
        for (item, downs) in [("Rename", 1), ("New note here", 0)] {
            let mut rt = garden_shelf(&dir, Mode::Source);
            rt.set_viewport(size, 1.0);
            settle(&mut rt);
            if size.0 < 700.0 {
                rt.update(|s, tx| s.toggle_left(tx));
                settle(&mut rt);
            }
            rt.update(|_, tx| tx.focus("file:note.md", true));
            settle(&mut rt);
            key(&mut rt, Key::Function(10), Mods { shift: true, ..Mods::default() });
            for _ in 0..downs {
                key(&mut rt, Key::Down, Mods::default());
            }
            key(&mut rt, Key::Enter, Mods::default());
            let name = |rt: &mut Runtime<App>| {
                let mut out = None;
                rt.update_if(|s, _| {
                    out = s.renaming.as_ref().map(|e| (e.text.clone(), e.anchor.min(e.focus), e.anchor.max(e.focus)));
                    false
                });
                out
            };
            let opened = name(&mut rt);
            let before = seen(&mut rt);
            let at = focused(&rt);
            for c in "new name".chars() {
                text_key(&mut rt, &c.to_string());
            }
            let typed = name(&mut rt).map(|n| n.0);
            let after = seen(&mut rt);
            let whole = opened.as_ref().is_some_and(|(t, a, b)| *a == 0 && *b == t.len() && !t.is_empty());
            if before.layers != 0 || at.as_deref() != Some("rename") || !whole || typed.as_deref() != Some("new name") || after.text != before.text {
                fails.push(format!("{item} from a row's menu at {}: layers {}, focus {at:?}, the field {opened:?}, then typed {typed:?}, the note changed: {}", size.0, before.layers, after.text != before.text));
            }
        }
    }

    // In the writer, what holds the keyboard going away gives the note the keys (FESC): Esc
    // in the find bar, Esc in the search field, and Ctrl+W on one of several tabs.
    let ways: [(&str, fn(&mut Runtime<App>)); 3] = [
        ("Esc in the find bar", |rt| {
            key(rt, Key::Command('f'), ctrl(false));
            for c in ["m", "o", "r", "e"] {
                text_key(rt, c);
            }
            key(rt, Key::Escape, Mods::default());
        }),
        ("Esc in the search field, twice: it clears, then leaves", |rt| {
            rt.update(|s, tx| s.open_search(tx));
            settle(rt);
            for c in ["m", "o", "r", "e"] {
                text_key(rt, c);
            }
            key(rt, Key::Escape, Mods::default());
            key(rt, Key::Escape, Mods::default());
        }),
        ("Ctrl+W on one of several tabs", |rt| {
            rt.update(|s, tx| {
                s.open_file("Box/b.md", None, tx);
                s.open_file("note.md", None, tx);
            });
            settle(rt);
            key(rt, Key::Command('w'), ctrl(false));
        }),
    ];
    for (how, away) in ways {
        let mut rt = garden_shelf(&dir, Mode::Source);
        rt.update(|s, tx| s.focus_editor(tx));
        settle(&mut rt);
        away(&mut rt);
        let before = seen(&mut rt);
        for c in ["Q", "Q"] {
            text_key(&mut rt, c);
        }
        let after = seen(&mut rt);
        if after.text.matches("QQ").count() != before.text.matches("QQ").count() + 1 {
            fails.push(format!("{how}: the next typing goes nowhere (focus {:?}, editor focused {})", focused(&rt), before.editor_focused));
        }
    }

    // A text field keeps the writer's edits at the caret from the note (FLD): Ctrl+B, Ctrl+L,
    // Ctrl+I and Ctrl+Alt+0 in it leave the note as it was and the field focused, docked
    // and in the drawer. A window shortcut still acts from it. Every text field on the page
    // but the editor is one of `focus::FIELDS`.
    let search = |rt: &mut Runtime<App>| {
        rt.update(|s, tx| s.open_search(tx));
        settle(rt);
    };
    let fields: [(&str, &str, (f32, f32), fn(&mut Runtime<App>)); 4] = [
        ("the search field", "search", (1280.0, 800.0), search),
        ("the search field in the drawer", "search", (640.0, 480.0), search),
        ("find's field", "find-input", (1280.0, 800.0), |rt| key(rt, Key::Command('f'), ctrl(false))),
        ("the note's name", "rename", (1280.0, 800.0), |rt| {
            rt.update(|s, tx| s.start_rename(tx));
            settle(rt);
        }),
    ];
    for (name, field, size, open) in fields {
        let mut rt = garden_shelf(&dir, Mode::Source);
        rt.set_viewport(size, 1.0);
        settle(&mut rt);
        rt.update(|s, tx| s.focus_editor(tx));
        settle(&mut rt);
        open(&mut rt);
        let role = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(field)).map(|e| e.role);
        for e in rt.elements().into_iter().filter(|e| e.focusable && Some(e.role) == role) {
            let k = e.key.unwrap_or_default();
            if k != "editor" && !crate::focus::field(&k) {
                fails.push(format!("{k} ({}) is a text field but not one of focus::FIELDS", e.path));
            }
        }
        let before = seen(&mut rt);
        for (c, alt) in [('b', false), ('l', false), ('i', false), ('0', true)] {
            key(&mut rt, Key::Command(c), Mods { alt, ..ctrl(false) });
            let after = seen(&mut rt);
            if after.text != before.text || focused(&rt).as_deref() != Some(field) {
                let alt = if alt { "Alt+" } else { "" };
                fails.push(format!("Ctrl+{alt}{} in {name}: the note changed {}, focus on {:?}", c.to_ascii_uppercase(), after.text != before.text, focused(&rt)));
            }
        }
        key(&mut rt, Key::Command(','), ctrl(false));
        if !seen(&mut rt).settings {
            fails.push(format!("Ctrl+, in {name} does not open Settings"));
        }
    }

    // A note that is not the open one, deleted by keys from its row in the drawer: the
    // drawer closes and the note has the keys, as for the open note.
    let mut rt = garden_shelf(&dir, Mode::Source);
    rt.set_viewport((640.0, 480.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| s.toggle_left(tx));
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("file:Box|a.md", true));
    settle(&mut rt);
    key(&mut rt, Key::Function(10), Mods { shift: true, ..Mods::default() });
    for k in [Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Down, Key::Enter] {
        key(&mut rt, k, Mods::default());
    }
    let before = seen(&mut rt);
    for c in ["Q", "Q"] {
        text_key(&mut rt, c);
    }
    let after = seen(&mut rt);
    if rt.find("file:Box|a.md").is_some() || before.layers != 0 || !after.text.contains("QQ") {
        fails.push(format!("another note deleted from its row in the drawer: layers {}, focus {:?}, typing reached the note: {}", before.layers, focused(&rt), after.text.contains("QQ")));
    }

    // A drawer opened by its key shows the ring on the stop that has the keyboard.
    for (name, k, shift) in [("the sidebar's drawer", 'b', true), ("the outline's drawer", 'o', false)] {
        let mut rt = garden_shelf(&dir, Mode::Source);
        rt.set_viewport((640.0, 480.0), 1.0);
        settle(&mut rt);
        rt.update(|s, tx| s.focus_editor(tx));
        settle(&mut rt);
        key(&mut rt, Key::Command(k), ctrl(shift));
        let ring = rt.elements().into_iter().find(|e| e.focused).map(|e| (e.key.unwrap_or_default(), e.focus_visible));
        if seen(&mut rt).layers != 1 || !ring.as_ref().is_some_and(|(k, shown)| *shown && stop(k).is_some()) {
            fails.push(format!("{name} opened by its key: focus {ring:?}"));
        }
    }

    // Esc in the drawer's search field clears a query and the drawer stays (SB-92); Esc in
    // the empty field is the drawer's: it closes, and what had the keyboard before it
    // opened has it again (SESC).
    for mode in [Mode::Source, Mode::Preview] {
        for query in ["more", ""] {
            let mut rt = garden_shelf(&dir, mode);
            rt.set_viewport((640.0, 480.0), 1.0);
            settle(&mut rt);
            rt.update(|s, tx| s.keys_to_note(tx));
            settle(&mut rt);
            let home = focused(&rt);
            rt.update(|s, tx| s.open_search(tx));
            settle(&mut rt);
            for c in query.chars() {
                text_key(&mut rt, &c.to_string());
            }
            let open = seen(&mut rt).layers;
            if !query.is_empty() {
                key(&mut rt, Key::Escape, Mods::default());
                let (q, .., layer) = search_state(&mut rt);
                if !q.is_empty() || !layer || focused(&rt).as_deref() != Some("search") {
                    fails.push(format!("the first Esc in the drawer's search field ({mode:?}): query {q:?}, drawer {layer}, focus {:?}", focused(&rt)));
                }
            }
            key(&mut rt, Key::Escape, Mods::default());
            let before = seen(&mut rt);
            for c in ["Q", "Q"] {
                text_key(&mut rt, c);
            }
            let typed = seen(&mut rt).text.matches("QQ").count() == before.text.matches("QQ").count() + 1;
            if open != 1 || before.layers != 0 || focused(&rt) != home || (mode == Mode::Source && !typed) {
                fails.push(format!("Esc in the drawer's search field ({mode:?}, query {query:?}): layers {open} then {}, focus {:?} (was {home:?}), typing reached the note: {typed}", before.layers, focused(&rt)));
            }
        }
    }

    // The drawer's "+" opens the note's name behind the drawer: the drawer closes and the
    // typed name goes into the field, not into the new note.
    let mut rt = garden_shelf(&dir, Mode::Source);
    rt.set_viewport((640.0, 480.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| s.toggle_left(tx));
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("new-note", true));
    settle(&mut rt);
    key(&mut rt, Key::Enter, Mods::default());
    for c in ["Q", "Q"] {
        text_key(&mut rt, c);
    }
    let mut name = None;
    rt.update_if(|s, _| {
        name = s.renaming.as_ref().map(|e| e.text.clone());
        false
    });
    let after = seen(&mut rt);
    if after.layers != 0 || focused(&rt).as_deref() != Some("rename") || name.as_deref() != Some("QQ") || after.text.contains("QQ") {
        fails.push(format!("the drawer's New note button: layers {}, focus {:?}, name {name:?}, note {:?}", after.layers, focused(&rt), after.text));
    }

    // A new folder named in the drawer: the drawer stays, and a row of the tree has the
    // keyboard with its ring: the new folder's after Enter; after Esc the folder whose
    // New folder here opened the field, else the tree's current row.
    for (how, parent, last, want) in [("Enter", "", Key::Enter, Some("dir:Zed")), ("Esc", "", Key::Escape, None), ("Enter here", "Box", Key::Enter, Some("dir:Box|Zed")), ("Esc here", "Box", Key::Escape, Some("dir:Box"))] {
        let mut rt = garden_shelf(&dir, Mode::Source);
        rt.set_viewport((640.0, 480.0), 1.0);
        settle(&mut rt);
        rt.update(|s, tx| s.toggle_left(tx));
        settle(&mut rt);
        rt.update(move |s, tx| s.start_new_folder(parent, tx));
        settle(&mut rt);
        let field = focused(&rt);
        for c in ["Z", "e", "d"] {
            text_key(&mut rt, c);
        }
        key(&mut rt, last, Mods::default());
        let ring = rt.elements().into_iter().find(|e| e.focused).map(|e| (e.key.unwrap_or_default(), e.focus_visible));
        let right = ring.as_ref().is_some_and(|(k, shown)| *shown && want.map_or(k.starts_with("file:") || k == "tree", |w| k == w));
        if field.as_deref() != Some("new-folder") || seen(&mut rt).layers != 1 || rt.find("new-folder").is_some() || !right {
            fails.push(format!("{how} in a new folder's name in the drawer: field {field:?}, layers {}, focus {ring:?}", seen(&mut rt).layers));
        }
        let _ = std::fs::remove_dir_all(dir.join("notes/Zed"));
        let _ = std::fs::remove_dir_all(dir.join("notes/Box/Zed"));
    }

    let _ = std::fs::remove_dir_all(&dir);
    assert!(fails.is_empty(), "{} failed:\n{}", fails.len(), fails.join("\n"));
}

#[test]
fn task_toggle_keeps_block_key_copy_path_tabs_and_search_sync() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    // 1. Toggling a task checkbox keeps the list's block key stable (no unmount/reflow).
    let before = crate::blocks::build("- [ ] Alpha\n- [ ] Beta\n\nAfter.\n");
    let after = crate::blocks::build("- [x] Alpha\n- [ ] Beta\n\nAfter.\n");
    assert_eq!(before.blocks[0].key, after.blocks[0].key, "toggling a task must keep the list's block key");

    // 2. Copy-path button, tab switching (Ctrl+1..9, Ctrl+Tab, Ctrl+Shift+Tab), and Search selection sync.
    let dir = std::env::temp_dir().join(format!("tarn-ux-fixes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rt = garden(&dir, Mode::Preview);
    rt.update(|s, tx| {
        s.open_file("note.md", None, tx);
        s.open_file("Box/a.md", None, tx);
        s.open_file("Box/b.md", None, tx);
    });
    settle(&mut rt);

    // Copy path button in titlebar breadcrumb copies full path and toasts.
    let copy_xy = rt.find("copy-path").expect("copy-path button in crumb");
    rt.pointer_move(copy_xy.0, copy_xy.1);
    rt.pointer_down(copy_xy.0, copy_xy.1);
    rt.pointer_up(copy_xy.0, copy_xy.1);
    settle(&mut rt);
    let mut toast_msg = None;
    rt.update_if(|s, _| {
        toast_msg = s.reader.toast.as_ref().map(|(m, _)| m.clone());
        false
    });
    assert_eq!(toast_msg.as_deref(), Some("Copied path"));

    // Ctrl+1..3 and Ctrl+Tab / Ctrl+Shift+Tab switch tabs in Open.
    let active = |rt: &mut Runtime<App>| -> Option<String> {
        let mut a = None;
        rt.update_if(|s, _| {
            a = s.active.clone();
            false
        });
        a
    };
    key(&mut rt, Key::Command('1'), ctrl(false));
    assert_eq!(active(&mut rt).as_deref(), Some("note.md"), "Ctrl+1 switches to tab 1");
    key(&mut rt, Key::Tab, ctrl(false));
    assert_eq!(active(&mut rt).as_deref(), Some("Box/a.md"), "Ctrl+Tab switches to next tab");
    key(&mut rt, Key::Tab, ctrl(false));
    assert_eq!(active(&mut rt).as_deref(), Some("Box/b.md"), "Ctrl+Tab advances to tab 3");
    key(&mut rt, Key::Tab, ctrl(false));
    assert_eq!(active(&mut rt).as_deref(), Some("note.md"), "Ctrl+Tab wraps to tab 1");
    key(&mut rt, Key::Tab, ctrl(true));
    assert_eq!(active(&mut rt).as_deref(), Some("Box/b.md"), "Ctrl+Shift+Tab wraps backward to tab 3");
    key(&mut rt, Key::Command('2'), ctrl(false));
    assert_eq!(active(&mut rt).as_deref(), Some("Box/a.md"), "Ctrl+2 switches to tab 2");

    // Search selection follows keyboard outline on the exact same frame (no 1-step poll lag).
    rt.update(|s, tx| s.open_search(tx));
    settle(&mut rt);
    for ch in ["#", "k", "e", "p", "t"] {
        text_key(&mut rt, ch);
    }
    settle(&mut rt);
    // Single-frame Down from search -> first result, then Down -> second result.
    rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    let f1 = focused(&rt);
    let mut rf1 = None;
    rt.update_if(|s, _| {
        rf1 = s.res_focus.clone();
        false
    });
    assert_eq!(rf1, f1, "res_focus matches focused row immediately on Down from search");
    rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    let f2 = focused(&rt);
    let mut rf2 = None;
    rt.update_if(|s, _| {
        rf2 = s.res_focus.clone();
        false
    });
    assert_ne!(f2, f1, "second Down moved focus to next result");
    assert_eq!(rf2, f2, "res_focus follows keyboard outline in the exact same frame");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sheet_enter_on_last_line_scrolls_caret_into_view() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-sheet-scroll-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let body = (1..=45).map(|i| format!("Line {i:02} of the note inside the edit modal.")).collect::<Vec<_>>().join("\n");
    let (mut rt, _) = crate::bench::open(&dir, &format!("# Long\n\n{body}\n"), Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    settle(&mut rt);

    // Open section edit sheet (Shift+E), jump to end, and press Enter 3 times.
    text_key(&mut rt, "E");
    key(&mut rt, Key::End, ctrl(false));
    for step in 0..3 {
        key(&mut rt, Key::Enter, Mods::default());
        let els = rt.elements();
        let scroll = els.iter().find(|e| e.key.as_deref() == Some("sheet-scroll")).expect("sheet-scroll").rect;
        let caret = els.iter().find(|e| e.key.as_deref() == Some("sheet-editor")).expect("sheet-editor").caret.expect("sheet caret");
        assert!(
            caret[1] >= scroll[1] - 0.5 && caret[1] + caret[3] <= scroll[1] + scroll[3] + 0.5,
            "enter {step}: caret {caret:?} hidden outside sheet-scroll {scroll:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unified_keymap_modes_bare_keys_reopen_and_sidebar_f2() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-unified-modes-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Source);
    let mode_of = |rt: &mut Runtime<App>| {
        let mut m = Mode::Source;
        rt.update_if(|s, _| {
            m = s.mode;
            false
        });
        m
    };
    // Idempotent mode keys: Ctrl+E stays in Source, Ctrl+P goes to Preview (and stays),
    // bare m goes to Map (and Ctrl+M stays), bare p returns to Preview, Esc stays in Preview.
    key(&mut rt, Key::Command('e'), ctrl(false));
    assert_eq!(mode_of(&mut rt), Mode::Source, "Ctrl+E in Source is idempotent");
    key(&mut rt, Key::Command('p'), ctrl(false));
    assert_eq!(mode_of(&mut rt), Mode::Preview, "Ctrl+P switches to Preview");
    key(&mut rt, Key::Command('p'), ctrl(false));
    assert_eq!(mode_of(&mut rt), Mode::Preview, "Ctrl+P in Preview is idempotent");
    text_key(&mut rt, "m");
    assert_eq!(mode_of(&mut rt), Mode::Map, "bare m in Preview switches to Map");
    key(&mut rt, Key::Command('m'), ctrl(false));
    assert_eq!(mode_of(&mut rt), Mode::Map, "Ctrl+M in Map is idempotent");
    text_key(&mut rt, "p");
    assert_eq!(mode_of(&mut rt), Mode::Preview, "bare p in Map switches to Preview");

    // Bare non-edit keys in Preview: b toggles sidebar, z toggles zen, , opens settings, q does not close tab.
    let mut left0 = false;
    rt.update_if(|s, _| {
        left0 = s.persist.left_open;
        false
    });
    text_key(&mut rt, "b");
    let mut left1 = false;
    rt.update_if(|s, _| {
        left1 = s.persist.left_open;
        false
    });
    assert_ne!(left0, left1, "bare b toggles sidebar in Preview");
    text_key(&mut rt, "b");

    text_key(&mut rt, "z");
    let mut zen = false;
    rt.update_if(|s, _| {
        zen = s.focus;
        false
    });
    assert!(zen, "bare z enters zen mode in Preview");
    key(&mut rt, Key::Escape, Mods::default());
    rt.update_if(|s, _| {
        zen = s.focus;
        false
    });
    assert!(!zen && mode_of(&mut rt) == Mode::Preview, "Esc leaves zen and stays in Preview");

    text_key(&mut rt, ",");
    assert!(seen(&mut rt).settings, "bare , opens Settings in Preview");
    key(&mut rt, Key::Escape, Mods::default());

    // Bare q in Preview does not close the tab; Ctrl+W closes it and Ctrl+Shift+T reopens it.
    rt.update(|s, tx| s.open_file("Box/a.md", None, tx));
    settle(&mut rt);
    let tabs = |rt: &mut Runtime<App>| {
        let mut t = Vec::new();
        rt.update_if(|s, _| {
            t = s.tabs.clone();
            false
        });
        t
    };
    let before_tabs = tabs(&mut rt);
    text_key(&mut rt, "q");
    assert_eq!(tabs(&mut rt), before_tabs, "bare q does not close a tab");
    key(&mut rt, Key::Command('w'), ctrl(false));
    assert!(!tabs(&mut rt).contains(&"Box/a.md".to_string()), "Ctrl+W closes active tab");
    key(&mut rt, Key::Command('t'), ctrl(true));
    assert!(tabs(&mut rt).contains(&"Box/a.md".to_string()), "Ctrl+Shift+T reopens closed tab");

    // Map: Ctrl+= zooms in, Ctrl+0 resets zoom to 100%, Ctrl+X cuts selected node.
    text_key(&mut rt, "m");
    assert_eq!(mode_of(&mut rt), Mode::Map);
    let zoom_of = |rt: &mut Runtime<App>| {
        let mut z: f32 = 0.0;
        rt.update_if(|s, _| {
            z = s.map_view().map_or(0.0, |v| v.zoom);
            false
        });
        z
    };
    key(&mut rt, Key::Command('='), ctrl(false));
    glide(&mut rt);
    let z_in = zoom_of(&mut rt);
    key(&mut rt, Key::Command('0'), ctrl(false));
    glide(&mut rt);
    let z_reset = zoom_of(&mut rt);
    assert!((z_reset - 1.0_f32).abs() < 0.01 && z_in > z_reset, "Ctrl+= / Ctrl+0 zoom in and reset Map: z_in={z_in}, z_reset={z_reset}");
    // Map: Ctrl+X cuts a non-root node from the note.
    let before_cut = seen(&mut rt).text;
    key(&mut rt, Key::Right, Mods::default());
    key(&mut rt, Key::Command('x'), ctrl(false));
    let after_cut = seen(&mut rt).text;
    assert!(after_cut.len() < before_cut.len(), "Ctrl+X cuts selected map branch");

    // Sidebar tree F2 starts renaming the focused note row.
    key(&mut rt, Key::Command('e'), ctrl(false));
    rt.update(|_, tx| tx.focus("file:Box|a.md", true));
    settle(&mut rt);
    key(&mut rt, Key::Function(2), Mods::default());
    let mut renaming = (false, None);
    rt.update_if(|s, _| {
        renaming = (s.renaming.is_some(), s.active.clone());
        false
    });
    assert_eq!(renaming, (true, Some("Box/a.md".to_string())), "F2 on sidebar note row starts rename");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn writer_new_shortcuts_work() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-writer-new-keys-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "alpha\nbeta\ngamma\n", Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| {
        s.cur_edit().set_selection(0, 5);
        s.focus_editor(tx);
    });
    settle(&mut rt);
    // Ctrl+Shift+C wraps inline code.
    key(&mut rt, Key::Command('c'), ctrl(true));
    assert!(seen(&mut rt).text.starts_with("`alpha`"), "Ctrl+Shift+C wraps inline code: {:?}", seen(&mut rt).text);
    // Ctrl+Shift+Q toggles blockquote on line 1.
    key(&mut rt, Key::Command('q'), ctrl(true));
    assert!(seen(&mut rt).text.starts_with("> `alpha`"), "Ctrl+Shift+Q toggles blockquote: {:?}", seen(&mut rt).text);
    // Ctrl+Shift+Q again unwraps blockquote.
    key(&mut rt, Key::Command('q'), ctrl(true));
    assert!(seen(&mut rt).text.starts_with("`alpha`"), "Ctrl+Shift+Q removes blockquote: {:?}", seen(&mut rt).text);
    // Alt+Down moves line 1 below line 2.
    key(&mut rt, Key::Down, Mods { alt: true, ..Mods::default() });
    assert!(seen(&mut rt).text.starts_with("beta\n`alpha`\n"), "Alt+Down moves line down: {:?}", seen(&mut rt).text);
    // Alt+Up moves it back up.
    key(&mut rt, Key::Up, Mods { alt: true, ..Mods::default() });
    assert!(seen(&mut rt).text.starts_with("`alpha`\nbeta\n"), "Alt+Up moves line up: {:?}", seen(&mut rt).text);
    // Ctrl+Shift+Enter toggles task checkbox.
    key(&mut rt, Key::Enter, ctrl(true));
    assert!(seen(&mut rt).text.starts_with("- [ ] `alpha`"), "Ctrl+Shift+Enter adds task checkbox: {:?}", seen(&mut rt).text);
    key(&mut rt, Key::Enter, ctrl(true));
    assert!(seen(&mut rt).text.starts_with("- [x] `alpha`"), "Ctrl+Shift+Enter checks task: {:?}", seen(&mut rt).text);
    // Ctrl+Shift+L inserts wiki link around selection.
    rt.update(|s, _| {
        let t = s.active_text().to_string();
        let pos = t.find("beta").unwrap();
        s.cur_edit().set_selection(pos, pos + 4);
    });
    key(&mut rt, Key::Command('l'), ctrl(true));
    assert!(seen(&mut rt).text.contains("[[beta]]"), "Ctrl+Shift+L wraps wiki link: {:?}", seen(&mut rt).text);
    // F9 toggles typewriter scrolling; Ctrl+Shift+D toggles paragraph focus.
    let mut modes0 = (false, false);
    rt.update_if(|s, _| {
        modes0 = (s.settings().typewriter_scroll, s.settings().paragraph_focus);
        false
    });
    key(&mut rt, Key::Function(9), Mods::default());
    key(&mut rt, Key::Command('d'), ctrl(true));
    let mut modes1 = (false, false);
    rt.update_if(|s, _| {
        modes1 = (s.settings().typewriter_scroll, s.settings().paragraph_focus);
        false
    });
    assert_eq!(modes1, (!modes0.0, !modes0.1), "F9 and Ctrl+Shift+D toggle typewriter and paragraph focus");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_keybinding_editor_rebinds_validates_and_persists() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-key-editor-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Source);
    // Open Settings -> Shortcuts.
    key(&mut rt, Key::Command(','), ctrl(false));
    press_key(&mut rt, "nav-Shortcuts", false);
    glide(&mut rt);
    // Start recording for app.command-palette.
    press_key(&mut rt, "key-edit-app.command-palette", false);
    assert!(rt.find("key-rec-app.command-palette").is_some(), "recording indicator shows");
    // Pressing a conflicting chord (Ctrl+S) keeps recording open with an error.
    key(&mut rt, Key::Command('s'), ctrl(false));
    let mut err = None;
    rt.update_if(|s, _| {
        err = s.key_edit.as_ref().and_then(|e| e.error.clone());
        false
    });
    assert!(err.as_deref().is_some_and(|m| m.contains("Save")), "conflict error names conflicting action: {err:?}");
    // Pressing a free chord (Ctrl+Shift+P) binds and saves to keybindings.json.
    key(&mut rt, Key::Command('p'), ctrl(true));
    let mut bound: Vec<String> = Vec::new();
    rt.update_if(|s, _| {
        bound = s.keymap.chords("app.command-palette").into_iter().map(str::to_string).collect();
        false
    });
    assert_eq!(bound, vec!["Ctrl+Shift+P".to_string()], "chord rebound");
    let reloaded = crate::keymap::Overrides::load();
    assert_eq!(reloaded.chords("app.command-palette"), vec!["Ctrl+Shift+P"], "persisted to keybindings.json");
    // Close Settings and verify the new chord opens the palette while the old Ctrl+K does not.
    key(&mut rt, Key::Escape, Mods::default());
    key(&mut rt, Key::Command('k'), ctrl(false));
    assert!(!seen(&mut rt).palette, "old Ctrl+K no longer opens palette");
    key(&mut rt, Key::Command('p'), ctrl(true));
    assert!(seen(&mut rt).palette, "new Ctrl+Shift+P opens palette");
    key(&mut rt, Key::Escape, Mods::default());
    // Reset all restores default Ctrl+K.
    key(&mut rt, Key::Command(','), ctrl(false));
    press_key(&mut rt, "nav-Shortcuts", false);
    glide(&mut rt);
    press_key(&mut rt, "keys-reset-all", false);
    rt.update_if(|s, _| {
        bound = s.keymap.chords("app.command-palette").into_iter().map(str::to_string).collect();
        false
    });
    assert_eq!(bound, vec!["Ctrl+K".to_string()], "Reset all restores default");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn help_primary_chords_and_settings_contexts_search_and_rebind() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-key-p04-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Preview);

    // 1. Reader Keyboard Help shows one chord per action, `/` between actions.
    key(&mut rt, Key::Text("?".into()), Mods { shift: true, ..Mods::default() });
    glide(&mut rt);
    let help_tokens = |rt: &Runtime<App>, group_key: &str| -> Vec<String> {
        let needle = format!("/{group_key}/");
        let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains(&needle)).collect();
        let kbd_prefixes: Vec<String> = els.iter().filter(|e| e.role == "kbd").map(|e| format!("{}/", e.path)).collect();
        els.into_iter()
            .filter_map(|e| {
                if e.role == "kbd" {
                    e.label
                } else if kbd_prefixes.iter().any(|p| e.path.starts_with(p)) {
                    None
                } else {
                    e.text
                }
            })
            .collect()
    };
    let read_toks = help_tokens(&rt, "help-Read");
    assert!(read_toks.contains(&"␣".to_string()) && !read_toks.contains(&"⇟".to_string()), "Page down shows only Space, its primary: {read_toks:?}");
    let find_toks = help_tokens(&rt, "help-Find & copy");
    let ctrl_f = crate::keymap::label_of("Ctrl+F");
    assert!(find_toks.windows(2).any(|w| w == [ctrl_f.as_str(), "Find"]), "Find renders `⌃ F` alone: {find_toks:?}");
    assert!(
        find_toks.windows(4).any(|w| w == ["N", "/", "⇧ N", "Next / previous match"]),
        "Next / previous match renders `N / ⇧ N`: {find_toks:?}"
    );
    assert!(
        find_toks.windows(2).any(|w| w == ["Right-click", "Copy or edit a block"]),
        "Block menu renders `Right-click` alone: {find_toks:?}"
    );
    // An alternate typed in the search finds its row and shows on it.
    rt.update(|s, _| {
        if let Some(h) = s.help_search_mut() {
            h.q = rune::TextEdit::new("f3");
        }
    });
    glide(&mut rt);
    let found_toks = help_tokens(&rt, "help-Find & copy");
    assert!(
        found_toks.windows(4).any(|w| w == ["F3", "/", "⇧ N", "Next / previous match"]),
        "`f3` shows F3 on its row: {found_toks:?}"
    );

    // 2. Settings -> Shortcuts exposes Sheet, Find, Palette, MapEdit, and Sidebar/Open shelf.
    key(&mut rt, Key::Escape, Mods::default());
    key(&mut rt, Key::Command(','), ctrl(false));
    press_key(&mut rt, "nav-Shortcuts", false);
    glide(&mut rt);
    for section in [
        "keys-Everywhere",
        "keys-In preview",
        "keys-In the editor",
        "keys-In the edit sheet",
        "keys-In the map",
        "keys-Naming a map node",
        "keys-On the board",
        "keys-In find",
        "keys-In the palette",
        "keys-In name fields",
        "keys-In keyboard help",
        "keys-sidebar",
    ] {
        assert!(rt.find(section).is_some(), "Settings -> Shortcuts missing section {section}");
    }

    // 3. Live multi-word filtering narrows to Sheet and supports custom recording + reset.
    rt.update(|s, _| {
        s.keys_query = rune::TextEdit::new("sheet save");
    });
    glide(&mut rt);
    assert!(rt.find("key-sheet.save").is_some(), "filter `sheet save` keeps sheet.save");
    assert!(rt.find("key-find.next").is_none(), "filter `sheet save` hides unrelated rows");
    press_key(&mut rt, "key-edit-sheet.save", false);
    assert!(rt.find("key-rec-sheet.save").is_some(), "recording starts for sheet.save");
    key(&mut rt, Key::Command('s'), ctrl(true));
    glide(&mut rt);
    let mut sheet_chords: Vec<String> = Vec::new();
    rt.update_if(|s, _| {
        sheet_chords = s.keymap.chords("sheet.save").into_iter().map(str::to_string).collect();
        false
    });
    assert_eq!(sheet_chords, vec!["Ctrl+Shift+S".to_string()], "sheet.save rebound");
    press_key(&mut rt, "key-reset-sheet.save", false);
    glide(&mut rt);
    rt.update_if(|s, _| {
        sheet_chords = s.keymap.chords("sheet.save").into_iter().map(str::to_string).collect();
        false
    });
    assert_eq!(sheet_chords, vec!["Ctrl+Enter".to_string(), "Ctrl+S".to_string()], "sheet.save reset to defaults");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn map_ctrl_zoom_parity() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-map-ctrl-zoom-{}", std::process::id()));
    let mut rt = garden(&dir, Mode::Map);
    let cam = |rt: &mut Runtime<App>| -> ([f32; 2], f32, u32) {
        let mut out = ([0.0, 0.0], 0.0, 0);
        rt.update_if(|s, _| {
            let (p, z) = s.map_camera();
            out = (p, z, s.settings().size);
            false
        });
        out
    };
    let size0 = cam(&mut rt).2;

    // Reset to 100% baseline.
    key(&mut rt, Key::Command('0'), ctrl(false));
    glide(&mut rt);
    let (_, z0, _) = cam(&mut rt);
    assert!((z0 - 1.0).abs() < 0.001, "Ctrl+0 baseline is 1.0, got {z0}");

    // Compare Ctrl+= against plain = from the exact same 100% baseline.
    text_key(&mut rt, "=");
    glide(&mut rt);
    let (pan_plain_in, z_plain_in, _) = cam(&mut rt);
    key(&mut rt, Key::Command('0'), ctrl(false));
    glide(&mut rt);
    key(&mut rt, Key::Command('='), ctrl(false));
    let mut gliding = false;
    rt.update_if(|s, _| {
        gliding = s.map.glide.is_some();
        false
    });
    assert!(gliding, "Ctrl+= starts a smooth camera glide");
    glide(&mut rt);
    let (pan_ctrl_in, z_ctrl_in, size_after_in) = cam(&mut rt);
    assert!((z_ctrl_in - 1.25).abs() < 0.001, "Ctrl+= zooms to 1.25, got {z_ctrl_in}");
    assert!((z_ctrl_in - z_plain_in).abs() < 0.001, "Ctrl+= matches = zoom");
    assert!(
        (pan_ctrl_in[0] - pan_plain_in[0]).abs() < 0.01 && (pan_ctrl_in[1] - pan_plain_in[1]).abs() < 0.01,
        "Ctrl+= matches = pan: ctrl={pan_ctrl_in:?}, plain={pan_plain_in:?}"
    );
    assert_eq!(size_after_in, size0, "Ctrl+= in Map never changes text size");

    // Ctrl++ (Key::Command('+') with shift) zooms in another × 1.25.
    key(&mut rt, Key::Command('+'), ctrl(true));
    glide(&mut rt);
    let (_, z_ctrl_plus, _) = cam(&mut rt);
    assert!((z_ctrl_plus - 1.5625).abs() < 0.001, "Ctrl++ zooms to 1.5625, got {z_ctrl_plus}");

    // Ctrl+- zooms out by × 0.8, matching plain -.
    key(&mut rt, Key::Command('0'), ctrl(false));
    glide(&mut rt);
    text_key(&mut rt, "-");
    glide(&mut rt);
    let (pan_plain_out, z_plain_out, _) = cam(&mut rt);
    key(&mut rt, Key::Command('0'), ctrl(false));
    glide(&mut rt);
    key(&mut rt, Key::Command('-'), ctrl(false));
    glide(&mut rt);
    let (pan_ctrl_out, z_ctrl_out, size_after_out) = cam(&mut rt);
    assert!((z_ctrl_out - 0.8).abs() < 0.001, "Ctrl+- zooms to 0.8, got {z_ctrl_out}");
    assert!((z_ctrl_out - z_plain_out).abs() < 0.001, "Ctrl+- matches - zoom");
    assert!(
        (pan_ctrl_out[0] - pan_plain_out[0]).abs() < 0.01 && (pan_ctrl_out[1] - pan_plain_out[1]).abs() < 0.01,
        "Ctrl+- matches - pan: ctrl={pan_ctrl_out:?}, plain={pan_plain_out:?}"
    );
    assert_eq!(size_after_out, size0, "Ctrl+- in Map never changes text size");

    // On a locked note in Map mode, Ctrl+= / Ctrl+- / Ctrl+0 are inert and never change text size.
    rt.update(|s, tx| {
        let sealed = format!("{} v1 pbkdf2-sha256 1 AAAA\n\nLocked\n\nAAAA\n", crate::lock::MAGIC);
        if let Some(a) = s.active.clone() {
            s.unlocked.remove(&a);
            if let Some(v) = s.vault.as_mut() {
                v.put(a, sealed);
            }
        }
        s.map.glide = None;
        let _ = tx;
    });
    let (_, z_locked0, size_locked0) = cam(&mut rt);
    key(&mut rt, Key::Command('='), ctrl(false));
    key(&mut rt, Key::Command('+'), ctrl(true));
    key(&mut rt, Key::Command('-'), ctrl(false));
    key(&mut rt, Key::Command('0'), ctrl(false));
    let mut locked_glide = false;
    rt.update_if(|s, _| {
        locked_glide = s.map.glide.is_some();
        false
    });
    let (_, z_locked1, size_locked1) = cam(&mut rt);
    assert!(!locked_glide, "locked Map note starts no zoom glide");
    assert!((z_locked1 - z_locked0).abs() < 0.001, "locked Map note zoom stays unchanged");
    assert_eq!(size_locked1, size_locked0, "locked Map note never changes text size");

    let _ = std::fs::remove_dir_all(&dir);
}


