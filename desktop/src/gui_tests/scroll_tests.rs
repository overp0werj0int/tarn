use rune::{Env, Runtime};

/// Tests that set HOME and the XDG folders hold this lock, because the variables are global.
pub(crate) static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn settings_body_scrolls() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-scroll-{}", std::process::id()));
    // SAFETY: tests in this module run before any thread reads these variables.
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    }
    let mut s = crate::app::init();
    s.show_layer(crate::layer::Layer::Settings);
    s.set_sec = crate::app::Sec::Mcp;
    s.persist.settings.mcp.enabled = true;
    let mut rt = Runtime::new(s, crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    let before = rt.presented("client").map(|p| p.0[1]);
    let (x, y) = rt.find("set-scroll").unwrap();
    rt.pointer_move(x, y);
    rt.wheel(x, y, -300.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let after = rt.presented("client").map(|p| p.0[1]);
    eprintln!("client y before {before:?} after {after:?}");
    assert!(after < before, "the settings body scrolls");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The settings box keeps a fixed height across sections (`min(vh - 48, 720)`) so switching
/// sheets never resizes the dialog. A page taller than the box fades out at its bottom edge
/// until it is scrolled to its end.
#[test]
fn the_settings_box_fits_its_page() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-setbox-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n")], crate::watch::EVERY);
    let show = |rt: &mut Runtime<crate::app::App>, sec: crate::app::Sec| {
        rt.update(|s, tx| {
            s.open_settings(tx);
            s.set_sec = sec;
        });
        for _ in 0..30 {
            rt.frame(DT);
        }
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some("settings-frame")).unwrap().rect
    };
    let mcp = show(&mut rt, crate::app::Sec::Mcp);
    let keys = show(&mut rt, crate::app::Sec::Keys);
    assert!((mcp[3] - 720.0).abs() < 0.5, "short section keeps fixed dialog height: {mcp:?}");
    assert!((keys[3] - 720.0).abs() < 0.5, "long section keeps the same fixed dialog height: {keys:?}");
    assert_eq!(mcp[1], keys[1], "the box keeps its top");
    let held = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap().stuck;
    let stuck = |rt: &Runtime<crate::app::App>| held(rt, "set-fade-hold");
    assert!(stuck(&rt).abs() > 12.0, "the fade shows while more page is below");
    assert_eq!(held(&rt, "set-fade-top-hold"), 0.0, "no fade under the title at the page's top");
    let (x, y) = rt.find("set-scroll").unwrap();
    rt.pointer_move(x, y);
    rt.wheel(x, y, -100_000.0);
    for _ in 0..60 {
        rt.frame(DT);
    }
    assert_eq!(stuck(&rt), 0.0, "and goes at the page's end");
    assert!(held(&rt, "set-fade-top-hold").abs() > 12.0, "while the scrolled page fades under the title");
    let _ = std::fs::remove_dir_all(&dir);
}

/// HS: help and the palette's list fade at their edges as Settings' page does, through the
/// one helper: at the bottom while more is below, at the top once scrolled.
#[test]
fn every_scrolling_sheet_fades_alike() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-sheet-fades-{}", std::process::id()));
    let notes: Vec<(String, &str)> = (0..40).map(|i| (format!("note {i:02}.md"), "# A\n")).collect();
    let notes: Vec<(&str, &str)> = notes.iter().map(|(n, t)| (n.as_str(), *t)).collect();
    let mut rt = vault(&dir, &notes, crate::watch::EVERY);
    rt.set_viewport((640.0, 480.0), 1.0);
    let held = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn")).stuck;
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..40 {
            rt.frame(DT);
        }
    };
    let check = |rt: &mut Runtime<crate::app::App>, name: &str| {
        settle(rt);
        assert!(held(rt, &format!("{name}-fade-hold")).abs() > 12.0, "{name}: the bottom fade shows while more is below");
        assert_eq!(held(rt, &format!("{name}-fade-top-hold")), 0.0, "{name}: no top fade at the top");
        let (x, y) = rt.find(&format!("{name}-scroll")).unwrap();
        rt.pointer_move(x, y);
        rt.wheel(x, y, -100_000.0);
        settle(rt);
        assert_eq!(held(rt, &format!("{name}-fade-hold")), 0.0, "{name}: no bottom fade at the end");
        assert!(held(rt, &format!("{name}-fade-top-hold")).abs() > 12.0, "{name}: the top fade shows once scrolled");
    };
    rt.update(|s, tx| s.toggle_help(tx));
    check(&mut rt, "help");
    rt.update(|s, tx| s.close_layer(tx));
    // Palette uses PickerModal's native `scroll_fade(PICKER_SCROLL_FADE)` and scrolls cleanly from
    // first row to last row.
    rt.update(|s, tx| s.open_palette(crate::app::PalMode::Files, tx));
    settle(&mut rt);
    let ps = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("pal-scroll")).expect("pal-scroll");
    let first_before = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("pal-0")).expect("pal-0").rect[1];
    assert!(first_before >= ps.rect[1] - 0.5, "pal starts scrolled at top");
    let (x, y) = rt.find("pal-scroll").unwrap();
    rt.pointer_move(x, y);
    rt.wheel(x, y, -100_000.0);
    settle(&mut rt);
    let first_after = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("pal-0")).expect("pal-0").rect[1];
    assert!(first_after < ps.rect[1] - 50.0, "pal scrolls down cleanly");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-12: "+" and Ctrl+N make the note in the active tab's folder, or at the root with no
/// tab, and a name with a slash goes from the root.
#[test]
fn new_notes_follow_the_open_note() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-new-follows-{}", std::process::id()));
    let mut rt = vault(&dir, &[("Box/a.md", "# A\n"), ("b.md", "# B\n")], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    let active = |rt: &mut Runtime<crate::app::App>| {
        let mut a = None;
        rt.update_if(|s, _| {
            a = s.active.clone();
            false
        });
        a.unwrap_or_default()
    };
    rt.update(|s, tx| s.open_file("Box/a.md", None, tx));
    rt.frame(DT);
    let (x, y) = rt.find("new-note").expect("the + button");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(DT);
    assert_eq!(active(&mut rt), "Box/Untitled.md", "+ makes the note in the open note's folder");
    rt.update(|s, tx| {
        s.cancel_rename(tx);
        s.open_file("b.md", None, tx);
        s.focus_editor(tx);
    });
    rt.frame(DT);
    rt.key(rune::KeyEvent { key: rune::Key::Command('n'), mods: rune::Mods { cmd: true, ..rune::Mods::default() } });
    rt.frame(DT);
    assert_eq!(active(&mut rt), "Untitled.md", "Ctrl+N from a note at the root makes it at the root");
    rt.update(|s, tx| {
        s.cancel_rename(tx);
        s.open_file("Box/a.md", None, tx);
        s.new_note(Some("Drafts/Idea"), tx);
    });
    assert_eq!(active(&mut rt), "Drafts/Idea.md", "a path goes from the root");
    rt.update(|s, tx| {
        for t in s.tabs.clone() {
            s.close_tab(&t);
        }
        s.new_note(None, tx);
    });
    assert_eq!(active(&mut rt), "Untitled 2.md", "with no tab the note goes at the root");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SB-05, SB-48: in Folder mode the Open shelf is absent even with two notes open; the vault
/// label is "NOTES" with its note count and no fold chevron, and there is no resize handle.
#[test]
fn section_labels_share_one_style() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-labels-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n"), ("b.md", "# B\n")], crate::watch::EVERY);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| {
        s.open_file("b.md", None, tx);
        s.open_file("note.md", None, tx);
    });
    for _ in 0..20 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let under = |key: &str| -> Vec<rune::ElementInfo> { els.iter().filter(|e| !e.exiting && e.path.split('/').any(|seg| seg == key)).cloned().collect() };
    assert!(!els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("label-shelf")), "Folder mode has no sidebar Open card header");
    assert!(!els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("shelf")), "Folder mode has no sidebar Open card");
    assert!(rt.find("handle").is_none(), "Folder mode has no split handle");
    // Vault section header: "NOTES" + count, no fold chevron.
    let vault_parts = under("label-vault");
    let vault_texts: Vec<&rune::ElementInfo> = vault_parts.iter().filter(|e| e.text.is_some()).collect();
    assert_eq!(vault_texts.len(), 2, "label-vault: a name and a count: {:?}", vault_texts.iter().map(|e| e.text.clone()).collect::<Vec<_>>());
    assert_eq!(vault_texts[0].text.as_deref(), Some("NOTES"), "label-vault: what the tree lists, in capitals");
    assert_eq!(vault_texts[1].text.as_deref(), Some("2"), "label-vault's count");
    assert!(!vault_parts.iter().any(|e| e.role == "icon"), "label-vault has no fold chevron in Folder mode");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every icon in the title bar is drawn at one size, in preview and in source.
#[test]
fn title_bar_icons_share_one_size() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-baricons-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n")], crate::watch::EVERY);
    for mode in [crate::app::Mode::Preview, crate::app::Mode::Source] {
        rt.update(|s, _| s.mode = mode);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let sizes: std::collections::BTreeSet<u32> = rt.elements().iter().filter(|e| e.role == "icon" && e.path.contains("/titlebar/")).map(|e| e.rect[2].round() as u32).collect();
        assert_eq!(sizes.into_iter().collect::<Vec<_>>(), [14], "{mode:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// KT: a title bar tooltip shows its plain action name on one line in the panel family, with
/// no keycaps (shortcuts live in menus, Help, Settings, and Palette). With `panel_font` set
/// to `mono` its characters share one width (SB-07).
#[test]
fn tooltips_name_the_key_in_the_panel_family() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tooltips-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n")], crate::watch::EVERY);
    let line = crate::ui::styles::panel_line(crate::ui::styles::scale::SMALL);
    let mut per_char = Vec::new();
    for button in ["toggle-right", "toggle-left", "focus"] {
        rt.pointer_move(640.0, 500.0);
        for _ in 0..30 {
            rt.frame(DT);
        }
        let at = rt.find(button).expect("the button");
        rt.pointer_move(at.0, at.1);
        for _ in 0..90 {
            rt.frame(DT);
        }
        let (text, r) = rt.help_tooltip().map(|(t, r)| (t.to_string(), r)).unwrap_or_else(|| panic!("{button} shows a tooltip"));
        assert!(!text.is_empty() && !text.contains(" ("), "{button}: '{text}' shows plain action name without keycaps");
        assert!((r[3] - (line + 8.0)).abs() < 0.6, "{button}: '{text}' is one line of the panel family, {} high", r[3]);
        per_char.push((text.clone(), (r[2] - 16.0) / text.chars().count() as f32));
    }
    let (lo, hi) = per_char.iter().fold((f32::MAX, 0.0f32), |(lo, hi), (_, w)| (lo.min(*w), hi.max(*w)));
    if crate::ui::styles::panel_family() == crate::ui::styles::panel_family_of("mono") {
        assert!(hi - lo < 0.25, "every character is one width, as in a monospace: {per_char:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// ELGAP: a name or folder cut to the title bar's room ends where its ink does, so "/" sits
/// as close after a cut folder as after one shown whole, at every width and scale; the cut
/// name keeps its whole text for the tooltip and the screen reader, without any ".md" suffix.
#[test]
fn a_cut_name_keeps_a_thin_gap_before_its_extension() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-elgap-{}", std::process::id()));
    let name = "A very long name for a note that keeps going and going on and on past every edge";
    let folder = "Quarterly planning notes for the product and design teams across every region";
    let mut rt = vault(&dir, &[(&format!("{folder}/{name}.md"), "# A\n"), (&format!("{folder}/Short.md"), "# B\n")], crate::watch::EVERY);
    let style = crate::ui::styles::control();
    let bar = |rt: &Runtime<crate::app::App>| -> Vec<rune::ElementInfo> {
        rt.elements().into_iter().filter(|e| e.path.contains("/crumb/") && !e.exiting && e.text.is_some()).collect()
    };
    for note in [name, "Short"] {
        rt.update(|s, tx| s.open_file(&format!("{folder}/{note}.md"), None, tx));
        for (w, scale) in [(1280.0, 1.0), (640.0, 1.0), (520.0, 1.0), (640.0, 1.5), (520.0, 2.0)] {
            rt.set_viewport((w, 600.0), scale);
            for _ in 0..30 {
                rt.frame(DT);
            }
            let els = bar(&rt);
            assert!(els.iter().all(|e| e.text.as_deref() != Some(".md")), "{note} at {w}: crumb must omit .md");
            let slash_i = els.iter().position(|e| e.text.as_deref() == Some("/")).unwrap_or_else(|| panic!("{note} at {w}: no /"));
            let (cut, next) = (&els[slash_i - 1], &els[slash_i]);
            let t = cut.text.clone().unwrap_or_default();
            let ink = rune::text::measure(&t, &[], style, None).0;
            assert!((cut.rect[2] - ink).abs() <= 1.0, "{note} at {w} x{scale}: '{t}' before '/' is {} wide for {ink} of text", cut.rect[2]);
            let gap = next.rect[0] - (cut.rect[0] + cut.rect[2]);
            assert!((gap - 6.0).abs() < 0.5, "{note} at {w} x{scale}: '/' sits {gap} pt after '{t}', not 6.0");
            let shown = &els[slash_i + 1];
            let shown_t = shown.text.clone().unwrap_or_default();
            let shown_ink = rune::text::measure(&shown_t, &[], style, None).0;
            assert!((shown.rect[2] - shown_ink).abs() <= 1.0, "{note} at {w} x{scale}: '{shown_t}' is {} wide for {shown_ink} of text", shown.rect[2]);
            if shown.text.as_deref() != Some(note) {
                assert!(shown.text.as_deref().is_some_and(|t| t.ends_with('…')), "{note} at {w}: a cut name ends in an ellipsis: {:?}", shown.text);
                assert_eq!(shown.label.as_deref(), Some(note), "{note} at {w}: a cut name keeps its whole text");
                assert!(shown.help.is_some(), "{note} at {w}: a cut name has its tooltip");
            }
            if w == 520.0 {
                assert_ne!(cut.text.as_deref(), Some(folder), "{note}: the case cuts the folder");
                assert!(note == "Short" || shown.text.as_deref() != Some(note), "the case cuts the long name");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// EL: a long name stays in its room and ends in an ellipsis. In the title bar it ends
/// before the bar's buttons; in the quick switcher a long folder never squeezes the name;
/// the search field's key hint ends inside the field, and a tab's long name is cut in its
/// row (SB-10, SB-128).
#[test]
fn long_names_stay_in_their_room() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-longnames-{}", std::process::id()));
    let long = "A moderately long but perfectly normal note title about planning the next product release";
    let folder = "Quarterly planning notes for the product and design teams across every region";
    let mut rt = vault(&dir, &[(&format!("{long}.md"), "# A\n"), (&format!("{folder}/{long} two.md"), "# B\n")], crate::watch::EVERY);
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..30 {
            rt.frame(DT);
        }
    };
    let rect = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect).unwrap_or_else(|| panic!("{key} shows"));
    let texts = |rt: &Runtime<crate::app::App>, under: &str| -> Vec<(String, [f32; 4])> {
        rt.elements().into_iter().filter(|e| e.path.contains(&format!("/{under}/")) && !e.exiting).filter_map(|e| e.text.map(|t| (t, e.rect))).collect()
    };
    rt.set_viewport((640.0, 480.0), 1.0);
    settle(&mut rt);
    let buttons = rect(&rt, "right-zone")[0];
    for (t, r) in texts(&rt, "crumb") {
        assert!(r[0] + r[2] <= buttons + 0.5, "the title bar's '{t}' ends at {} past the buttons at {buttons}", r[0] + r[2]);
    }
    rt.update(|s, tx| s.open_search(tx));
    settle(&mut rt);
    let (field, new, switcher) = (rect(&rt, "search-box"), rect(&rt, "new-note"), rect(&rt, "vault-switcher"));
    if let Some(kbd) = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("kbd")).map(|e| e.rect) {
        assert!(kbd[0] > field[0] && kbd[0] + kbd[2] <= field[0] + field[2] - 2.0, "the key hint {kbd:?} ends inside the field {field:?}");
    }
    assert!(switcher[0] + switcher[2] + 4.0 <= new[0] + 0.5, "the vault switcher {switcher:?} ends clear before \"+\" {new:?}");
    assert!((field[0] + field[2] - (new[0] + new[2])).abs() <= 0.5, "full-width search {field:?} aligns with \"+\" right edge {new:?}");
    assert!(rect(&rt, "search")[2] >= 80.0, "the field keeps room to type: {:?}", rect(&rt, "search"));
    let side = rect(&rt, "sidebar-over");
    for (t, r) in texts(&rt, "tree") {
        assert!(r[0] + r[2] <= side[0] + side[2] - 8.0, "the tree's '{t}' ends at {} in the sidebar at {}", r[0] + r[2], side[0] + side[2]);
    }
    rt.update(|s, tx| s.close_layers(tx));
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.open_palette(crate::app::PalMode::Files, tx));
    settle(&mut rt);
    let folder_prefix = format!("{folder}/");
    let row = (0..4).map(|i| format!("pal-{i}")).find(|k| texts(&rt, k).iter().any(|(t, _)| t == &folder_prefix)).expect("the switcher lists the note in the folder");
    let parts = texts(&rt, &row);
    let name = parts.iter().find(|(t, _)| t.starts_with(long)).unwrap().1;
    let sub = parts.iter().find(|(t, _)| t == &folder_prefix).unwrap().1;
    assert!(name[2] >= 1.4 * sub[2], "the name keeps most of the row: {} wide, its folder {}", name[2], sub[2]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The sidebar's small buttons, its section labels and its top bar's and footer's buttons
/// take a pointer over at least 24 by 24 points, and the rows they sit in keep their height
/// (SB-08).
#[test]
fn sidebar_targets_are_large_enough() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-targets-{}", std::process::id()));
    let mut rt = vault(&dir, &[("a/note.md", "# A\n"), ("b.md", "# B\n")], crate::watch::EVERY);
    for _ in 0..10 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let mut seen = std::collections::BTreeSet::new();
    for e in &els {
        let Some(k) = e.key.as_deref() else { continue };
        if matches!(k, "add" | "new-note" | "label-vault" | "foot-tags" | "foot-settings" | "tabs-menu-btn") {
            assert!(e.rect[2] >= 24.0 && e.rect[3] >= 24.0, "{k} is {:?}", e.rect);
            seen.insert(k.to_string());
        }
        if k.starts_with("dir:") {
            assert_eq!(e.rect[3], crate::ui::tokens::size::CONTROL_PANEL, "{k} keeps its height");
        }
    }
    assert_eq!(seen.len(), 6, "every kind was measured: {seen:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a small window each settings row stacks its control under its text, so descriptions
/// keep a readable width and no text runs past the page's margin.
#[test]
fn settings_fit_a_small_window() {
    use crate::app::Sec;
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-setsmall-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n")], crate::watch::EVERY);
    for (w, h) in [(520.0, 400.0), (640.0, 480.0)] {
        rt.set_viewport((w, h), 1.0);
        for sec in [Sec::Appearance, Sec::Editor, Sec::Files, Sec::Sync, Sec::Mcp, Sec::Keys] {
            rt.update(|s, tx| {
                s.open_settings(tx);
                s.set_sec = sec;
            });
            for _ in 0..30 {
                rt.frame(DT);
            }
            let els = rt.elements();
            let body = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("set-body-"))).unwrap().rect;
            let edge = body[0] + body[2] - 24.0;
            for e in els.iter().filter(|e| e.text.is_some() && e.path.contains("/set-body-") && !e.path.contains("/cfg/")) {
                assert!(e.rect[0] + e.rect[2] <= edge + 0.5, "{w}x{h} {sec:?}: {:?} ends at {} past {edge}", e.text, e.rect[0] + e.rect[2]);
            }
            if sec == Sec::Appearance {
                let desc = els.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Match system follows"))).unwrap();
                assert!(desc.rect[2] >= 180.0, "{w}x{h}: the Mode description is {} wide", desc.rect[2]);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A notes folder in `dir` holding `files`, its first file open in preview, and the
/// watcher looking every `every`.
pub(crate) fn vault(dir: &std::path::Path, files: &[(&str, &str)], every: std::time::Duration) -> Runtime<crate::app::App> {
    use crate::bench::DT;
    let _ = std::fs::remove_dir_all(dir);
    let root = dir.join("notes");
    std::fs::create_dir_all(&root).unwrap();
    for (name, text) in files {
        std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        std::fs::write(root.join(name), text).unwrap();
    }
    // SAFETY: the caller holds the ENV lock, which keeps other tests that read these out.
    unsafe {
        std::env::set_var("HOME", dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        std::env::set_var("XDG_STATE_HOME", dir.join("state"));
    }
    let mut s = crate::app::init();
    s.watch_every = every;
    // The watcher starts with a waker, as in the app; the frames below stand in for wakes.
    s.waker = Some(std::sync::Arc::new(|| {}));
    let mut rt = Runtime::new(s, crate::ui::view, (1400.0, 1000.0), Env { system_dark: false, scale: 1.0 });
    rt.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
    rt.frame(DT);
    let first = files[0].0.to_string();
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_file(&first, None, tx);
        s.mode = crate::app::Mode::Preview;
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    rt
}

/// RD-19, VER-34: omarky's check-live sequence against the open note. After each outside
/// change the same block stays at the top, at the same place.
#[test]
fn rd_19_live_reload_keeps_the_top_block() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-live-{}", std::process::id()));
    let blocks: Vec<String> = (0..80).map(|i| format!("Paragraph {i}, which says something of its own and runs on to fill the line.")).collect();
    let text = blocks.join("\n\n") + "\n";
    let mut rt = vault(&dir, &[("note.md", &text)], std::time::Duration::from_millis(50));
    let path = dir.join("notes/note.md");
    let line = text.lines().position(|l| l.starts_with("Paragraph 40,")).unwrap();
    rt.update(move |s, tx| s.jump_block(line, tx));
    for _ in 0..60 {
        rt.frame(DT);
    }
    let key = crate::reader::block_key(&crate::blocks::build(&text).blocks[40]);
    let place = |rt: &mut Runtime<crate::app::App>| {
        let mut top = String::new();
        rt.update_if(|s, _| {
            top = crate::reader::block_key(&s.doc().blocks[s.top()]);
            false
        });
        (top, rt.presented(&key).map(|p| p.0[1].round()))
    };
    let start = place(&mut rt);
    assert_eq!(start.0, key, "paragraph 40 at the top");
    assert!(start.1.is_some(), "its row is drawn");
    // Waits until the app holds `want`, or 3 s.
    let settle = |rt: &mut Runtime<crate::app::App>, want: &str| {
        let t = std::time::Instant::now();
        loop {
            rt.frame(DT);
            let mut now = String::new();
            rt.update_if(|s, _| {
                now = s.files().get("note.md").cloned().unwrap_or_default();
                false
            });
            if now == want || t.elapsed().as_secs_f32() > 3.0 {
                assert_eq!(now, want, "the app read the change");
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        for _ in 0..30 {
            rt.frame(DT);
        }
    };
    let mut text = text;
    // Append.
    text.push_str("\nAppended at the end.\n");
    std::fs::write(&path, &text).unwrap();
    settle(&mut rt, &text);
    assert_eq!(place(&mut rt), start, "after an append");
    // Three blocks above the reading position.
    text = format!("# Inserted\n\nAbove, one.\n\nAbove, two.\n\n{text}");
    std::fs::write(&path, &text).unwrap();
    settle(&mut rt, &text);
    assert_eq!(place(&mut rt), start, "after three blocks above");
    // An editor's atomic save: a temporary file renamed over the note.
    text = text.replace("Paragraph 70,", "Paragraph seventy,");
    let tmp = dir.join("notes/.note.md.tmp");
    std::fs::write(&tmp, &text).unwrap();
    std::fs::rename(&tmp, &path).unwrap();
    settle(&mut rt, &text);
    assert_eq!(place(&mut rt), start, "after a rename over the note");
    // A burst of ten writes.
    for i in 0..10 {
        text.push_str(&format!("\nBurst {i}.\n"));
        std::fs::write(&path, &text).unwrap();
    }
    settle(&mut rt, &text);
    assert_eq!(place(&mut rt), start, "after a burst of writes");
    // Deleted and written back within one look.
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, &text).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(150));
    settle(&mut rt, &text);
    let mut open = None;
    rt.update_if(|s, _| {
        open = s.active.clone();
        false
    });
    assert_eq!(open.as_deref(), Some("note.md"), "the note stays open");
    assert_eq!(place(&mut rt), start, "after a delete and restore");
    let _ = std::fs::remove_dir_all(&dir);
}

/// C7: a name that shows in full has no tooltip; a name cut short offers it whole, without
/// its extension, in the tree and in the Open list.
#[test]
fn a_name_tooltip_shows_only_when_the_name_is_cut() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-cut-tips-{}", std::process::id()));
    let long = "A note whose name is far too long for the sidebar to show.md";
    let mut rt = vault(&dir, &[("short.md", "# A\n"), (long, "# B\n")], crate::watch::EVERY);
    rt.update(move |s, tx| s.open_file(long, None, tx));
    rt.update(|s, tx| s.open_file("short.md", None, tx));
    for _ in 0..5 {
        rt.frame(crate::bench::DT);
    }
    // The tooltips under a row, excluding its action buttons (close, outline chevron, hover pin).
    let tips = |rt: &Runtime<crate::app::App>, row: &str| -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| {
                e.path.split('/').any(|seg| seg == row)
                    && !e.path.ends_with("/x")
                    && !e.key.as_deref().is_some_and(|k| k.starts_with("tab-chev:") || k.starts_with("pin-btn:"))
            })
            .filter_map(|e| e.help)
            .collect()
    };
    for row in ["file:short.md"] {
        assert!(tips(&rt, row).is_empty(), "{row} shows its whole name, so no tooltip");
    }
    for row in [format!("file:{long}")] {
        assert_eq!(tips(&rt, &row), [long.trim_end_matches(".md")], "{row} is cut, so it offers the whole name");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// TN: a button's tooltip names its command as the palette does, in the state the app is
/// in: the sidebar and outline toggles, the mode and zen buttons, and the toolbar's image
/// and lock buttons.
#[test]
fn tooltips_and_palette_names_agree() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tip-names-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nSome text.\n")], crate::watch::EVERY);
    // A window where the view switch beside the sidebar shows its icons alone, with tooltips;
    // where it shows its names, its buttons have none.
    rt.set_viewport((900.0, 1000.0), 1.0);
    // Each button, and the palette command it runs: by its key, or by name for the lock.
    let pairs = [("toggle-left", "app.toggle-sidebar"), ("toggle-right", "app.toggle-outline"), ("mode-source", "app.mode-source"), ("mode-preview", "app.mode-preview"), ("mode-map", "app.mode-map"), ("focus", "app.focus-mode"), ("fmt-image", "app.insert-image"), ("fmt-lock", "")];
    let name = |tip: &str| match tip.rsplit_once(" (") {
        Some((n, k)) if k.ends_with(')') => n.to_string(),
        _ => tip.to_string(),
    };
    let mut seen = std::collections::BTreeSet::new();
    let states: [(crate::app::Mode, bool, bool, bool); 5] = [
        (crate::app::Mode::Source, true, false, false),
        (crate::app::Mode::Source, false, true, false),
        (crate::app::Mode::Preview, true, true, false),
        (crate::app::Mode::Preview, false, false, false),
        (crate::app::Mode::Source, true, false, true),
    ];
    for (mode, left, right, zen) in states {
        rt.update(move |s, _| {
            s.mode = mode;
            s.persist.left_open = left;
            s.persist.right_open = right;
            s.focus = zen;
        });
        for _ in 0..30 {
            rt.frame(DT);
        }
        let mut palette = Vec::new();
        rt.update_if(|s, _| {
            palette = crate::commands::commands(s, false).into_iter().map(|c| (c.action, c.label)).collect();
            false
        });
        let els = rt.elements();
        // The shown mode's button names that mode; it runs nothing.
        let shown = match mode {
            crate::app::Mode::Source => "mode-source",
            crate::app::Mode::Edit => "mode-edit",
            crate::app::Mode::Preview => "mode-preview",
            crate::app::Mode::Map => "mode-map",
            crate::app::Mode::Board => "mode-board",
        };
        seen.insert(shown);
        for (key, action) in pairs {
            if key == shown {
                continue;
            }
            let Some(tip) = els.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).and_then(|e| e.help.clone()) else { continue };
            let tip = name(&tip);
            let want: Vec<&String> = palette.iter().filter(|(a, l)| if action.is_empty() { l.starts_with("Lock note") } else { *a == action }).map(|(_, l)| l).collect();
            assert_eq!(want, [&tip], "{mode:?} left {left} right {right} zen {zen}: the {key} button's tooltip and the palette");
            seen.insert(key);
        }
    }
    assert_eq!(seen.len(), pairs.len(), "every pair was compared: {seen:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RD-34, RD-35: preview mode's title bar buttons, and Find showing as on while the bar
/// is open.
#[test]
fn rd_34_35_preview_buttons() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-buttons-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nText.\n"), ("b.md", "# B\n")], crate::watch::EVERY);
    for key in ["find", "copy-all", "wide", "toggle-right", "help"] {
        assert!(rt.find(key).is_some(), "{key} in preview");
    }
    let (x, y) = rt.find("find").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..3 {
        rt.frame(DT);
    }
    let mut open = false;
    rt.update_if(|s, _| {
        open = s.reader.find.open;
        false
    });
    assert!(open, "the Find button opens the bar");
    let find = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("find")).expect("the Find button");
    assert!(find.fill.a > 0.0, "and shows as on, with the hover fill");
    assert_eq!(find.help.as_deref(), Some("Find in note"), "its tooltip shows the plain action name without keycaps");
    // Every title bar button shows its plain action name without keycaps.
    let tips = |rt: &Runtime<crate::app::App>| -> Vec<(String, String)> {
        rt.elements()
            .into_iter()
            .filter(|e| ["/titlebar/", "/left-zone/"].iter().any(|z| ("/".to_owned() + &e.path + "/").contains(z)) && matches!(e.role, "button" | "switch" | "radio") && !e.exiting)
            .filter_map(|e| Some((e.key?, e.help?)))
            .collect()
    };
    let keyed = ["toggle-left", "mode-source", "mode-edit", "mode-preview", "mode-map", "focus", "find", "copy-all", "wide", "toggle-right", "help", "paragraph-focus", "typewriter", "next-font"];
    // The shown mode's button names that mode and has no action.
    let check = |tips: Vec<(String, String)>, want: usize, shown: &str| {
        let named: Vec<_> = tips.iter().filter(|(k, _)| keyed.contains(&k.as_str()) && k != shown).collect();
        assert_eq!(named.len(), want, "{tips:?}");
        for (key, tip) in named {
            assert!(!tip.is_empty() && !tip.contains(" (") && !tip.contains("  "), "{key}: {tip:?}");
        }
    };
    // The view switch shows its names, so its buttons have no tooltips to say them again.
    for key in ["mode-source", "mode-edit", "mode-preview", "mode-map"] {
        assert!(tips(&rt).iter().all(|(k, _)| k != key), "{key} shows its name and has no tooltip");
    }
    check(tips(&rt), 7, "mode-preview");
    rt.update(|s, tx| s.show_mode(crate::app::Mode::Source, tx));
    for _ in 0..3 {
        rt.frame(DT);
    }
    assert!(rt.find("copy-all").is_none(), "source mode keeps its own bar");
    check(tips(&rt), 8, "mode-source");
    // The sidebar and outline buttons both show as active switches while their panels are open.
    rt.update(|s, _| s.persist.right_open = true);
    rt.pointer_move(700.0, 600.0);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(rt.find("outline").is_some(), "the outline is open");
    let left_btn = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("toggle-left") && !e.exiting).expect("the sidebar button");
    assert!(left_btn.role == "switch" && left_btn.fill.a > 0.0, "the sidebar button shows as on in source mode");
    let button = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("toggle-right") && !e.exiting).expect("the outline button");
    assert!(button.role == "switch" && button.fill.a > 0.0, "the outline button shows as on in source mode");
    // In Folder mode the vault label does not fold (no chevron) and its name aligns cleanly with the tree.
    rt.update(|s, tx| {
        s.open_file("b.md", None, tx);
        s.open_file("note.md", None, tx);
    });
    for _ in 0..90 {
        rt.frame(DT);
    }
    let els = rt.elements();
    assert!(els.iter().all(|e| !e.path.contains("/label-vault/") || e.role != "icon"), "vault label has no fold chevron");
    let label = els.iter().find(|e| e.text.as_deref() == Some("NOTES") && e.path.contains("/label-vault/")).expect("the vault's name");
    let row = els.iter().find(|e| e.text.as_deref() == Some("note") && e.path.contains("file:note.md")).expect("the note's row");
    assert_eq!(label.rect[0], row.rect[0], "the vault's label aligns with the tree's text edge");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The command palette fits the smallest window: its frame and foot stay inside, and the
/// list scrolls in what is left.
#[test]
fn palette_fits_a_small_window() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-palette-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nText.\n")], crate::watch::EVERY);
    for (w, h) in [(520.0, 400.0), (640.0, 480.0), (1400.0, 1000.0)] {
        rt.set_viewport((w, h), 1.0);
        rt.update(|s, tx| s.open_palette(crate::app::PalMode::Commands, tx));
        for _ in 0..30 {
            rt.frame(DT);
        }
        let rect = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect).expect(key);
        for key in ["palette-frame", "pal-foot"] {
            let r = rect(key);
            assert!(r[1] >= 0.0 && r[1] + r[3] <= h, "{key} {r:?} in a {w}x{h} window");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// RD-86, RD-87: in a small window the help card fits it and its rows scroll inside, a
/// wheel stops at the sheet and leaves the note where it was, and `?` and Esc still close it.
#[test]
fn rd_86_help_fits_and_holds_the_note() {
    use crate::bench::DT;
    use rune::{Key, KeyEvent, Mods};
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-help-{}", std::process::id()));
    let long = format!("# A\n\n{}", "A paragraph of text that runs on.\n\n".repeat(200));
    let mut rt = vault(&dir, &[("note.md", &long)], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((640.0, 480.0), 1.0);
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..40 {
            rt.frame(DT);
        }
    };
    let rect = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect);
    let help = |rt: &mut Runtime<crate::app::App>| {
        let mut on = false;
        rt.update_if(|s, _| {
            on = s.layer_is(crate::layer::Kind::Help);
            false
        });
        on
    };
    rt.update(|s, tx| s.toggle_help(tx));
    settle(&mut rt);
    let card = rect(&rt, "help-card").expect("the help card");
    assert!(card[1] >= 0.0 && card[1] + card[3] <= 480.0, "the card fits the window: {card:?}");
    let (page, body) = (rect(&rt, "doc-col").unwrap(), rect(&rt, "help-body").unwrap());
    rt.pointer_move(320.0, 240.0);
    rt.wheel(320.0, 240.0, -400.0);
    settle(&mut rt);
    assert_eq!(rect(&rt, "doc-col").unwrap()[1], page[1], "the note behind stays put");
    assert!(rect(&rt, "help-body").unwrap()[1] < body[1], "the card's rows scroll");
    rt.key(KeyEvent { key: Key::Text("?".into()), mods: Mods { shift: true, ..Default::default() } });
    settle(&mut rt);
    assert!(!help(&mut rt), "? closes help");
    rt.update(|s, tx| s.toggle_help(tx));
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!help(&mut rt), "Esc closes help");
    // WR-158: in the writer, closing help puts the caret back in the note.
    rt.update(|s, tx| {
        s.mode = crate::app::Mode::Source;
        s.focus_editor(tx);
    });
    settle(&mut rt);
    rt.update(|s, tx| s.toggle_help(tx));
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!help(&mut rt), "Esc closes the writer's help");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("editor") && e.focused), "and the editor has the keyboard");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn help_sheet_scrolls_by_keyboard_and_lists_primary_chords() {
    use crate::bench::DT;
    use rune::{Key, KeyEvent, Mods};
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-helpkbd-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nBody.\n")], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((520.0, 400.0), 1.0);
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..40 {
            rt.frame(DT);
        }
    };
    let rect = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect);
    rt.update(|s, tx| s.keys_to_note(tx));
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Function(1), mods: Mods::default() });
    settle(&mut rt);
    let y0 = rect(&rt, "help-body").expect("help-body")[1];
    let close = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("help-close") && !e.exiting).expect("help-close");
    assert!(close.focusable, "help-close is keyboard-focusable");
    let all_text: String = rt
        .elements()
        .into_iter()
        .filter_map(|e| if e.role == "kbd" { e.label } else { e.text })
        .collect::<Vec<_>>()
        .join(" ");
    // One chord per action, the primary: `p` for Preview, `?` for this sheet (Ctrl+P and F1 are
    // alternates the search finds, RD-90).
    assert!(all_text.contains("P P / M M / K K Source / edit / preview / map / board"), "lists the mode keys: {all_text}");
    assert!(all_text.contains("? ? This sheet"), "lists ? for this sheet: {all_text}");
    for _ in 0..3 {
        rt.key(KeyEvent { key: Key::PageDown, mods: Mods::default() });
        settle(&mut rt);
    }
    let y_down = rect(&rt, "help-body").unwrap()[1];
    assert!(y_down < y0 - 80.0, "PageDown scrolls help-body: {y0} -> {y_down}");
    rt.key(KeyEvent { key: Key::Home, mods: Mods::default() });
    settle(&mut rt);
    let y_home = rect(&rt, "help-body").unwrap()[1];
    assert!((y_home - y0).abs() < 2.0, "Home returns to top: {y_home} vs {y0}");
    rt.key(KeyEvent { key: Key::End, mods: Mods::default() });
    settle(&mut rt);
    let y_end = rect(&rt, "help-body").unwrap()[1];
    assert!(y_end < y0 - 80.0, "End scrolls to bottom: {y0} -> {y_end}");
    // HELPSHADOW: close button focus ring clearance >= 3.5pt from top and header divider.
    let hhead = rect(&rt, "help-header").expect("help-header");
    let hclose = rect(&rt, "help-close").expect("help-close");
    let top_c = hclose[1] - hhead[1];
    let bot_c = (hhead[1] + hhead[3]) - (hclose[1] + hclose[3]);
    assert!(top_c.min(bot_c) - 5.0 >= 3.5, "help-close ring clearance >= 3.5pt: top={top_c}, bot={bot_c}");
    // HELPSHADOW: rapid End -> wheel up -> Up stays in sync and moves further up, never deeper.
    rt.set_viewport((520.0, 400.0), 1.5);
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::End, mods: Mods::default() });
    for _ in 0..9 {
        rt.frame(DT);
    }
    rt.wheel(260.0, 200.0, 120.0);
    settle(&mut rt);
    let y_wheel_only = rect(&rt, "help-body").unwrap()[1];
    rt.key(KeyEvent { key: Key::End, mods: Mods::default() });
    for _ in 0..9 {
        rt.frame(DT);
    }
    rt.wheel(260.0, 200.0, 120.0);
    for _ in 0..3 {
        rt.frame(DT);
    }
    rt.key(KeyEvent { key: Key::Up, mods: Mods::default() });
    settle(&mut rt);
    let y_wheel_up = rect(&rt, "help-body").unwrap()[1];
    assert!(y_wheel_up > y_wheel_only + 10.0, "rapid wheel up + Up moves further up: wheel_only={y_wheel_only:.1}, wheel+Up={y_wheel_up:.1}");
    let (cx, cy) = rt.find("help-close").unwrap();
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    settle(&mut rt);
    let mut open = true;
    rt.update_if(|s, _| {
        open = s.layer_is(crate::layer::Kind::Help);
        false
    });
    assert!(!open, "help-close dismisses help");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn welcome_keyboard_focus_recent_menu_and_narrow_lock() {
    use crate::bench::DT;
    use rune::{Key, KeyEvent, Mods};
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-welkbd-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n")], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..20 {
            rt.frame(DT);
        }
    };
    // Narrow lock dialog fits a 340pt window.
    rt.set_viewport((340.0, 500.0), 1.0);
    rt.update(|s, tx| s.ask_lock(tx));
    settle(&mut rt);
    let dlg = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("lock-dialog") && !e.exiting).expect("lock-dialog");
    assert!(dlg.rect[0] >= 0.0 && dlg.rect[0] + dlg.rect[2] <= 340.0, "lock-dialog fits narrow window: {:?}", dlg.rect);
    rt.update(|s, tx| s.close_layers(tx));
    // vault-menu near the bottom accounts for header height and never clips below vh.
    rt.update(|s, tx| s.open_menu(crate::layer::MenuOf::Folder, (20.0, 490.0), tx));
    settle(&mut rt);
    let vm = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("vault-menu") && !e.exiting).expect("vault-menu");
    assert!(vm.rect[1] + vm.rect[3] <= 500.0, "vault-menu stays inside bottom edge: {:?}", vm.rect);
    // Welcome screen: Tab focuses `create` with a visible ring, and `recent-0` opens in-app menu.
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.go_welcome(tx));
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    settle(&mut rt);
    let els = rt.elements();
    let create = els.iter().find(|e| e.key.as_deref() == Some("create")).expect("create");
    let open = els.iter().find(|e| e.key.as_deref() == Some("open")).expect("open");
    let recent0 = els.iter().find(|e| e.key.as_deref() == Some("recent-0")).expect("recent-0");
    assert!(create.focusable && open.focusable && recent0.focusable);
    assert!(create.focused && create.focus_visible, "Tab focuses create with visible ring");
    // In-app recent-menu removes a folder from recents.
    let mut path = std::path::PathBuf::new();
    let mut before = 0usize;
    rt.update_if(|s, _| {
        before = s.persist.vaults.len();
        path = s.persist.vaults[0].path.clone();
        false
    });
    rt.update(move |s, tx| s.open_menu(crate::layer::MenuOf::RecentVault(path), (500.0, 500.0), tx));
    settle(&mut rt);
    assert!(rt.find("recent-menu").is_some(), "recent-menu opens as in-app menu");
    let (fx, fy) = rt.find("menu-forget").expect("menu-forget");
    rt.pointer_move(fx, fy);
    rt.pointer_down(fx, fy);
    rt.pointer_up(fx, fy);
    settle(&mut rt);
    let mut after = 0usize;
    rt.update_if(|s, _| {
        after = s.persist.vaults.len();
        false
    });
    assert_eq!(after, before - 1, "menu-forget removes the recent folder");
    // WELFOCUS: Cancel on narrow Welcome returns focus to `create` (in view, not clipped recent-0).
    rt.set_viewport((520.0, 400.0), 1.0);
    rt.update(|s, tx| {
        s.go_welcome(tx);
        tx.blur();
    });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    let focused = rt.elements().into_iter().find(|e| e.focused && !e.exiting).expect("focused after Cancel");
    assert_eq!(focused.key.as_deref(), Some("create"), "Cancel returns focus to create: {:?}", focused.key);
    assert!(focused.rect[1] >= 0.0 && focused.rect[1] + focused.rect[3] <= 400.0, "create is in view: {:?}", focused.rect);
    // WELFOCUS: pointer-opened recent-menu activates cleanly on Enter.
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, _| {
        if s.persist.vaults.is_empty() {
            s.persist.vaults.push(crate::store::VaultRef { name: "Vault".into(), path: dir.clone() });
        }
    });
    settle(&mut rt);
    let (rx, ry) = rt.find("recent-0").expect("recent-0");
    rt.pointer_move(rx, ry);
    rt.secondary_down(rx, ry);
    rt.secondary_up(rx, ry);
    settle(&mut rt);
    assert!(rt.find("recent-menu").is_some(), "secondary click opens recent-menu");
    // REVEALWEL: pointer-opened recent-menu visibly highlights menu-forget immediately.
    let mf = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("menu-forget") && !e.exiting).expect("menu-forget");
    assert!(mf.focused && mf.focus_visible, "pointer-opened recent-menu visibly marks menu-forget: focused={} visible={}", mf.focused, mf.focus_visible);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.find("recent-menu").is_none(), "Enter closes recent-menu");
    assert!(rt.find("recent-0").is_none(), "Enter removes recent-0");
    // REVEALWEL: removing the last recent vault returns focus to `create`.
    let foc = rt.elements().into_iter().find(|e| e.focused && !e.exiting).expect("focused after removing last recent");
    assert_eq!(foc.key.as_deref(), Some("create"), "removing last recent returns focus to create: {:?}", foc.key);
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-122: in the source the find bar sits on the formatting toolbar's row when it fits
/// beside it, and otherwise takes its own row under it, with the text starting below that
/// row. The two never overlap, from the smallest window up.
#[test]
fn wr_122_find_bar_clears_the_toolbar() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-findbar-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nText with the word the in it.\n")], crate::watch::EVERY);
    rt.update(|s, tx| {
        s.mode = crate::app::Mode::Source;
        s.writer_find(tx);
    });
    for (w, h, beside) in [(520.0, 400.0, false), (720.0, 600.0, false), (1000.0, 700.0, false), (1280.0, 800.0, true), (1400.0, 1000.0, true)] {
        rt.set_viewport((w, h), 1.0);
        for _ in 0..20 {
            rt.frame(DT);
        }
        let rect = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect).expect(key);
        let (bar, find, text) = (rect("toolbar"), rect("find-bar"), rect("editor"));
        assert_eq!(bar[2], crate::ui::editor::TOOLBAR_W, "the toolbar's width");
        assert!(find[0] >= 0.0 && find[0] + find[2] <= w, "at {w}x{h} the find bar is inside the window");
        if beside {
            assert_eq!(find[1] + find[3] / 2.0, bar[1] + bar[3] / 2.0, "at {w}x{h} the find bar {find:?} is centred on the toolbar's row {bar:?}");
            assert!(find[0] >= bar[0] + bar[2] + 16.0, "with room between them");
        } else {
            assert!(find[1] >= bar[1] + bar[3], "at {w}x{h} the find bar {find:?} sits under the toolbar {bar:?}");
            assert!(text[1] >= find[1] + find[3], "and the text {text:?} starts below it");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// NARROWFIND: at narrow widths (<= 560 pt, e.g. 520×400), the find bar spans the usable
/// width with crisp 12 pt margins (no preview text slicing left of it), keeps >= 24×24 pt
/// action chips, and compacts the stacked Source toolbar + find bar to <= 92 pt below the
/// title bar.
#[test]
fn narrowfind_spans_width_and_compacts_source_stack() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-narrowfind-{}", std::process::id()));
    let md = "# Rendering probes\n\nA long paragraph with the word the near the start.\n\n".repeat(12);
    let mut rt = vault(&dir, &[("note.md", md.as_str())], crate::watch::EVERY);
    rt.set_viewport((520.0, 400.0), 1.0);
    // 1. Preview mode at 520×400
    rt.update(|s, tx| {
        s.mode = crate::app::Mode::Preview;
        s.open_find(tx);
        s.reader.find.q = rune::TextEdit::new("the");
        s.find_changed(tx);
    });
    for _ in 0..20 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let get = |k: &str| els.iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).unwrap_or_else(|| panic!("{k}")).rect;
    let fb = get("find-bar");
    assert!(fb[0] <= 16.0 && fb[2] >= 488.0, "preview narrow find-bar spans width: {fb:?}");
    assert!(els.iter().any(|e| e.key.as_deref() == Some("find-narrow-band") && !e.exiting), "narrow preview backing band renders");
    for k in ["find-prev", "find-next", "find-close"] {
        let b = get(k);
        assert!(b[2] >= 24.0 && b[3] >= 24.0, "{k} keeps >= 24×24 pt target: {b:?}");
    }
    for e in &els {
        if e.text.is_some() && e.path.contains("/preview/") {
            let r = e.rect;
            assert!(!(r[1] < fb[1] + fb[3] - 1.0 && r[1] + r[3] > fb[1] + 1.0 && r[0] < fb[0] - 2.0), "no preview text slices left of find-bar: {:?} {r:?} vs {fb:?}", e.text);
        }
    }
    // 2. Source mode at 520×400: toolbar + find-bar stack ends <= 92 pt below titlebar (41 pt).
    rt.update(|s, tx| {
        s.mode = crate::app::Mode::Source;
        s.writer_find(tx);
    });
    for _ in 0..20 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let get = |k: &str| els.iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).unwrap_or_else(|| panic!("{k}")).rect;
    let (bar, fb) = (get("toolbar"), get("find-bar"));
    let stack_h = fb[1] + fb[3] - 41.0;
    assert!(fb[0] <= 16.0 && fb[2] >= 488.0, "source narrow find-bar spans width: {fb:?}");
    assert!(fb[1] >= bar[1] + bar[3], "find-bar clears toolbar: bar={bar:?}, fb={fb:?}");
    assert!(stack_h <= 92.0, "narrow source toolbar+find stack <= 92 pt below titlebar: {stack_h}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// FINDPOLISH: reading progress stays painted above `find-narrow-band`, 561×400 and 640×480
/// Preview Find span full width without peeking text, Find steppers sit on a 24×24 pt grid,
/// and narrow Source toolbar aligns its left edge with `find-bar`.
#[test]
fn findpolish_progress_breakpoint_steppers_and_aligned_toolbar() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-findpolish-{}", std::process::id()));
    let md = format!("# Title\n\n{}", "Paragraph of readable prose for Find polish checks.\n\n".repeat(45));
    let mut rt = vault(&dir, &[("note.md", md.as_str())], crate::watch::EVERY);
    // 1. 520×400 scrolled Preview: progress quad paints after find-narrow-band; steppers are 24×24.
    rt.set_viewport((520.0, 400.0), 1.0);
    rt.update(|s, tx| {
        s.mode = crate::app::Mode::Preview;
        s.open_find(tx);
        s.reader.find.q = rune::TextEdit::new("prose");
        s.find_changed(tx);
    });
    for _ in 0..10 {
        rt.frame(DT);
    }
    rt.wheel(260.0, 200.0, -240.0);
    for _ in 0..20 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let get = |k: &str| els.iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).unwrap_or_else(|| panic!("{k}")).rect;
    let prog = get("progress");
    let band = get("find-narrow-band");
    assert!(prog[2] > 10.0 && prog[3] >= 1.5, "scrolled progress bar has width: {prog:?}");
    let mut acc = rune::Color::BLACK;
    rt.update_if(|s, _| {
        acc = crate::roles::Roles::new(s.palette(false)).accent;
        false
    });
    let want = [acc.premul(1.0), acc.premul_srgb(1.0)];
    let near = |a: [f32; 4], b: [f32; 4]| (0..4).all(|i| (a[i] - b[i]).abs() < 0.02);
    let prog_idx = rt.instances.iter().rposition(|q| want.iter().any(|w| near(q.fill, *w)) && (q.rect[1] - prog[1]).abs() < 1.0 && q.rect[3] <= 3.0);
    let band_idx = rt.instances.iter().rposition(|q| (q.rect[1] - band[1]).abs() < 1.0 && (q.rect[3] - band[3]).abs() < 1.0);
    assert!(prog_idx.is_some() && band_idx.is_some() && prog_idx.unwrap() > band_idx.unwrap(), "progress ({prog_idx:?}) must paint above find-narrow-band ({band_idx:?})");
    for k in ["find-prev", "find-next", "find-close"] {
        let r = get(k);
        assert!((r[2] - 24.0).abs() <= 0.5 && (r[3] - 24.0).abs() <= 0.5, "{k} must be 24×24 pt: {r:?}");
    }
    // 2. 561×400 and 640×480 scrolled Preview: full-width Find with zero peeking text left of bar.
    for (w, h) in [(561.0, 400.0), (640.0, 480.0)] {
        rt.set_viewport((w, h), 1.0);
        for _ in 0..15 {
            rt.frame(DT);
        }
        let els = rt.elements();
        let fb = els.iter().find(|e| e.key.as_deref() == Some("find-bar") && !e.exiting).unwrap().rect;
        assert!(fb[0] <= 14.0 && fb[2] >= w - 28.0, "at {w}x{h} narrow find spans width: {fb:?}");
        for e in &els {
            if !e.exiting && e.text.is_some() && e.path.contains("/preview/") {
                let r = e.rect;
                assert!(!(r[1] < fb[1] + fb[3] - 1.0 && r[1] + r[3] > fb[1] + 1.0 && r[0] < fb[0] - 2.0), "at {w}x{h} no peeking text left of find-bar: {:?} {r:?} vs {fb:?}", e.text);
            }
        }
    }
    // 3. 520×400 Source mode: toolbar left edge aligns with find-bar within <= 2 pt.
    rt.set_viewport((520.0, 400.0), 1.0);
    rt.update(|s, tx| {
        s.mode = crate::app::Mode::Source;
        s.writer_find(tx);
    });
    for _ in 0..15 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let tb = els.iter().find(|e| e.key.as_deref() == Some("toolbar") && !e.exiting).unwrap().rect;
    let fb = els.iter().find(|e| e.key.as_deref() == Some("find-bar") && !e.exiting).unwrap().rect;
    assert!((tb[0] - fb[0]).abs() <= 2.0, "narrow Source toolbar ({tb:?}) aligns left edge with find-bar ({fb:?})");
    let _ = std::fs::remove_dir_all(&dir);
}

/// FINDMODEL: full-width page-coloured Find backing covers Preview and toolbar-hidden Source
/// across 520, 680, 760 and 1280 pt widths with smoothstep clearance below find-bar, progress
/// stays painted above the backing, and 520×400 sidebar-over drawer never slices the crumb.
#[test]
fn findmodel_wide_narrow_backing_progress_and_drawer_crumb() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-findmodel-{}", std::process::id()));
    let md = format!("# Rendering probes\n\n| Col A | Col B |\n| --- | --- |\n| one | two |\n\n{}", "A paragraph with the word the for Find backing tests.\n\n".repeat(40));
    let mut rt = vault(&dir, &[("d01/d02/d03/d04/d05/d06/Leaf.md", md.as_str())], crate::watch::EVERY);
    // 1. Preview across 520×400, 680×480, 760×480, 1280×800 (closed sidebar):
    // full-width backing band extends smoothly past find-bar foot and paints below progress.
    rt.update(|s, tx| {
        s.persist.left_open = false;
        s.mode = crate::app::Mode::Preview;
        s.open_find(tx);
        s.reader.find.q = rune::TextEdit::new("the");
        s.find_changed(tx);
    });
    for (w, h, want_key) in [(520.0, 400.0, "find-narrow-band"), (680.0, 480.0, "find-narrow-band"), (760.0, 480.0, "find-band"), (1280.0, 800.0, "find-band")] {
        rt.set_viewport((w, h), 1.0);
        for _ in 0..10 {
            rt.frame(DT);
        }
        rt.wheel(w / 2.0, h / 2.0, -200.0);
        for _ in 0..20 {
            rt.frame(DT);
        }
        let els = rt.elements();
        let get = |k: &str| els.iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).unwrap_or_else(|| panic!("{w}x{h}: missing {k}")).rect;
        let fb = get("find-bar");
        let band = get(want_key);
        let scroll = get("doc-scroll");
        let prog = get("progress");
        assert!(band[2] >= w - 2.0, "{w}x{h} {want_key} must span note area width: {band:?}");
        assert!(band[1] + band[3] >= fb[1] + fb[3] + 6.0, "{w}x{h} {want_key} must clear find-bar foot: band={band:?}, fb={fb:?}");
        assert!(scroll[1] >= fb[1] + fb[3] + 6.0, "{w}x{h} doc-scroll must start strictly below find-bar: scroll={scroll:?}, fb={fb:?}");
        let mut acc = rune::Color::BLACK;
        rt.update_if(|s, _| {
            acc = crate::roles::Roles::new(s.palette(false)).accent;
            false
        });
        let want = [acc.premul(1.0), acc.premul_srgb(1.0)];
        let near = |a: [f32; 4], b: [f32; 4]| (0..4).all(|i| (a[i] - b[i]).abs() < 0.02);
        let prog_idx = rt.instances.iter().rposition(|q| want.iter().any(|w| near(q.fill, *w)) && (q.rect[1] - prog[1]).abs() < 1.0 && q.rect[3] <= 3.0);
        let band_idx = rt.instances.iter().rposition(|q| (q.rect[1] - band[1]).abs() < 1.0 && (q.rect[3] - band[3]).abs() < 1.0);
        assert!(prog_idx.is_some() && band_idx.is_some() && prog_idx.unwrap() > band_idx.unwrap(), "{w}x{h}: progress ({prog_idx:?}) must paint above {want_key} ({band_idx:?})");
    }
    // 1b. 760×480 Preview with docked sidebar: doc-scroll starts below find-bar and zero preview text overlaps find-bar.
    rt.update(|s, _| s.persist.left_open = true);
    rt.set_viewport((760.0, 480.0), 1.0);
    for _ in 0..10 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let fb = els.iter().find(|e| e.key.as_deref() == Some("find-bar") && !e.exiting).unwrap().rect;
    let scroll = els.iter().find(|e| e.key.as_deref() == Some("doc-scroll") && !e.exiting).unwrap().rect;
    assert!(scroll[1] >= fb[1] + fb[3] + 6.0, "760×480 docked-sidebar doc-scroll clears find-bar: scroll={scroll:?}, fb={fb:?}");
    rt.update(|s, _| s.persist.left_open = false);
    // 2. Toolbar-hidden Source at 760×480 also renders full-width find-band above doc-scroll.
    rt.set_viewport((760.0, 480.0), 1.0);
    rt.update(|s, tx| {
        s.settings_mut().toolbar = false;
        s.mode = crate::app::Mode::Source;
        s.writer_find(tx);
    });
    for _ in 0..15 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let fb = els.iter().find(|e| e.key.as_deref() == Some("find-bar") && !e.exiting).unwrap().rect;
    let band = els.iter().find(|e| e.key.as_deref() == Some("find-band") && !e.exiting).expect("toolbar-hidden Source renders find-band").rect;
    let scroll = els.iter().find(|e| e.key.as_deref() == Some("doc-scroll") && !e.exiting).unwrap().rect;
    assert!(band[2] >= 758.0 && band[1] + band[3] >= fb[1] + fb[3] + 6.0 && scroll[1] >= fb[1] + fb[3] + 6.0, "toolbar-hidden Source find-band clears find-bar: {band:?} vs {fb:?}, scroll={scroll:?}");
    // 3. 520×400 sidebar-over drawer hides titlebar crumb so drawer edge never slices text.
    rt.set_viewport((520.0, 400.0), 1.0);
    rt.frame(DT);
    rt.update(|s, tx| {
        s.close_find(tx);
        s.toggle_left(tx);
    });
    for _ in 0..15 {
        rt.frame(DT);
    }
    let els = rt.elements();
    assert!(els.iter().any(|e| e.key.as_deref() == Some("sidebar-over") && !e.exiting), "sidebar-over drawer opens at 520×400");
    assert!(els.iter().all(|e| e.key.as_deref() != Some("crumb") || e.exiting), "titlebar crumb hides while sidebar-over drawer is open");
    rt.update(|s, tx| s.toggle_left(tx));
    for _ in 0..15 {
        rt.frame(DT);
    }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("crumb") && !e.exiting), "titlebar crumb returns once drawer closes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-122: with the find bar on its own row, the band over the text eases out across the
/// bar's foot to 40 pt under it, and the caret moving up stays below the fade.
#[test]
fn wr_122_the_caret_stays_below_the_find_band() {
    use crate::bench::DT;
    use rune::{Key, KeyEvent, Mods};
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-findband-{}", std::process::id()));
    let long = format!("# A\n\n{}", "A line of text.\n\n".repeat(60));
    let mut rt = vault(&dir, &[("note.md", long.as_str())], crate::watch::EVERY);
    rt.set_viewport((640.0, 480.0), 1.0);
    rt.update(|s, tx| {
        s.mode = crate::app::Mode::Source;
        s.writer_find(tx);
    });
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..30 {
            rt.frame(DT);
        }
    };
    settle(&mut rt);
    rt.update(|s, tx| {
        let n = s.cur_edit().text.len();
        s.cur_edit().set_selection(n, n);
        s.focus_editor(tx);
    });
    settle(&mut rt);
    for _ in 0..30 {
        rt.key(KeyEvent { key: Key::Up, mods: Mods::default() });
        rt.frame(DT);
    }
    settle(&mut rt);
    let els = rt.elements();
    let get = |key: &str| els.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key}"));
    let (find, band) = (get("find-bar").rect, get("find-band").rect);
    assert_eq!(band[1] + band[3], find[1] + find[3] + 40.0, "the band eases out to 40 pt under the bar");
    let caret = get("editor").caret.expect("the editor has a caret");
    assert!(caret[1] >= band[1] + band[3] - 0.5, "the caret {caret:?} stays below the band's fade {band:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RD-40, WR-96: below 1100 pt the outline button opens the outline as a drawer over the
/// page's right edge, the page keeps its width, and Esc, the button, a press outside it or
/// a picked heading closes it. It never shows with the find bar. From 1100 pt up it docks
/// as before.
#[test]
fn the_outline_opens_over_a_narrow_page() {
    use crate::bench::DT;
    use rune::{Key, KeyEvent, Mods};
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-overlay-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\n## B\n\nText.\n")], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    rt.update(|s, _| s.mode = crate::app::Mode::Source);
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..40 {
            rt.frame(DT);
        }
    };
    let rect = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect);
    let press = |rt: &mut Runtime<crate::app::App>| {
        let (x, y) = rt.find("toggle-right").expect("the outline button");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    };
    rt.set_viewport((960.0, 600.0), 1.0);
    settle(&mut rt);
    assert!(rect(&rt, "outline").is_none(), "no outline at first");
    let page = rect(&rt, "doc-area").unwrap();
    press(&mut rt);
    settle(&mut rt);
    let o = rect(&rt, "outline").expect("the button opens the outline");
    assert!(o[0] >= 0.0 && o[0] + o[2] <= 960.0 && o[2] >= 180.0, "inside the window: {o:?}");
    assert_eq!(rect(&rt, "doc-area").unwrap(), page, "the page does not reflow under it");
    assert!(rect(&rt, "outline-over").is_some(), "over the page, not docked");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(rect(&rt, "outline").is_none(), "Esc closes it");
    press(&mut rt);
    settle(&mut rt);
    assert!(rect(&rt, "outline").is_some(), "the button opens it again");
    press(&mut rt);
    settle(&mut rt);
    assert!(rect(&rt, "outline").is_none(), "and closes it");
    // It is a drawer: a press outside it closes it and reaches nothing under it.
    press(&mut rt);
    settle(&mut rt);
    let caret = |rt: &mut Runtime<crate::app::App>| {
        let mut at = 0;
        rt.update_if(|s, _| {
            at = s.cur_edit().focus;
            false
        });
        at
    };
    let before = caret(&mut rt);
    rt.pointer_move(200.0, 300.0);
    rt.pointer_down(200.0, 300.0);
    rt.pointer_up(200.0, 300.0);
    settle(&mut rt);
    assert!(rect(&rt, "outline").is_none(), "a press outside closes it");
    assert_eq!(caret(&mut rt), before, "and does not move the caret");
    // It never shares the page with the find bar, in either order.
    press(&mut rt);
    settle(&mut rt);
    rt.update(|s, tx| s.writer_find(tx));
    settle(&mut rt);
    assert!(rect(&rt, "find-bar").is_some() && rect(&rt, "outline").is_none(), "find closes the drawer");
    press(&mut rt);
    settle(&mut rt);
    assert!(rect(&rt, "outline").is_some() && rect(&rt, "find-bar").is_none(), "the drawer closes find");
    // A picked heading closes it.
    let (x, y) = rt.find("ol-1").expect("heading B");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rect(&rt, "outline").is_none(), "a picked heading closes it");
    // Wide, the button docks it and the page makes room.
    rt.set_viewport((1400.0, 1000.0), 1.0);
    settle(&mut rt);
    let page = rect(&rt, "doc-area").unwrap();
    press(&mut rt);
    settle(&mut rt);
    assert!(rect(&rt, "outline").is_some() && rect(&rt, "outline-over").is_none(), "docked");
    assert!(rect(&rt, "doc-area").unwrap()[2] < page[2], "the page makes room");
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-109: on a mode switch the old text goes at once and the new one fades in from 40%, so
/// the two never show together, the page never falls below 40%, and the switch is over
/// within 250 ms.
#[test]
fn wr_109_the_mode_switch_shows_one_text() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-swap-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nSome text to read.\n")], crate::watch::EVERY);
    rt.update(|s, _| s.mode = crate::app::Mode::Source);
    for _ in 0..40 {
        rt.frame(DT);
    }
    let shown = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(key)).map(|e| e.opacity).fold(0.0f32, f32::max);
    let (x, y) = rt.find("mode-preview").expect("the Preview button");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    let mut faded = false;
    for i in 1..=15 {
        rt.frame(DT);
        let (src, pre) = (shown(&rt, "source"), shown(&rt, "preview"));
        assert!(src.min(pre) <= 0.05, "frame {i}: source at {src} and preview at {pre} show together");
        assert!(src.max(pre) >= crate::ui::SWAP_FROM - 0.01, "frame {i}: the page shows its text at {}", src.max(pre));
        faded |= pre > 0.0 && pre < 0.9;
        if i as f64 * DT >= 0.25 {
            assert!(pre >= 0.97, "the preview shows whole by 250 ms: {pre}");
        }
    }
    assert!(faded, "the preview fades in");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Tab switching slides the incoming page cleanly from the side on a fast critically damped
/// curve at full opacity, edge-to-edge with the outgoing tab (zero blank-screen gap, zero
/// double-exposure), reversing direction on backward switches and landing instantly under
/// reduced motion.
#[test]
fn tab_switch_slides_directionally_without_blank_flash() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-tab-slide-{}", std::process::id()));
    let mut rt = vault(
        &dir,
        &[("a.md", "# Alpha\n\nFirst tab content.\n"), ("b.md", "# Beta\n\nSecond tab content.\n")],
        crate::watch::EVERY,
    );
    rt.on_key = Some(crate::keys::on_key);
    rt.update(|s, tx| {
        s.mode = crate::app::Mode::Preview;
        s.open_file("a.md", None, tx);
        s.open_file("b.md", None, tx);
        s.open_file("a.md", None, tx);
    });
    for _ in 0..40 {
        rt.frame(DT);
    }
    let stage_x = rt.presented("tab-stage").expect("tab-stage").0[0];
    let stage_w = rt.presented("tab-stage").expect("tab-stage").0[2];

    // Forward switch (a.md -> b.md via Ctrl+Tab): incoming slides in from right, outgoing leaves left.
    let ctrl_tab = rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods { ctrl: true, cmd: !cfg!(target_os = "macos"), ..rune::Mods::default() } };
    let ctrl_shift_tab = rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods { ctrl: true, cmd: !cfg!(target_os = "macos"), shift: true, ..rune::Mods::default() } };
    let _ = rt.key(ctrl_tab.clone());
    let mut saw_fwd_slide = false;
    let mut prev_in_x = f32::INFINITY;
    for i in 1..=20 {
        rt.frame(DT);
        let els = rt.elements();
        let incoming = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tab-page:")) && !e.exiting).expect("incoming tab-page");
        assert!(incoming.opacity >= 0.99, "frame {i}: incoming tab-page must stay full opacity, got {}", incoming.opacity);
        assert!(incoming.rect[0] <= prev_in_x + 0.1, "frame {i}: incoming x must move monotonically left toward target");
        prev_in_x = incoming.rect[0];
        if let Some(exiting) = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tab-page:")) && e.exiting) {
            if incoming.rect[0] > stage_x + 20.0 {
                saw_fwd_slide = true;
                assert!(exiting.rect[0] < stage_x - 20.0, "frame {i}: outgoing tab should exit left ({})", exiting.rect[0]);
                let seam = (exiting.rect[0] + stage_w - incoming.rect[0]).abs();
                assert!(seam < 2.0, "frame {i}: outgoing/incoming seam must stay gapless, got {seam}");
            }
        }
    }
    assert!(saw_fwd_slide, "forward tab switch should slide in from the right");
    assert!((prev_in_x - stage_x).abs() < 2.0, "forward tab slide should settle cleanly by ~330 ms");

    // Backward switch (b.md -> a.md via Ctrl+Shift+Tab): incoming slides in from left, outgoing leaves right.
    let _ = rt.key(ctrl_shift_tab);
    let mut saw_bwd_slide = false;
    for i in 1..=15 {
        rt.frame(DT);
        let els = rt.elements();
        let incoming = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tab-page:")) && !e.exiting).expect("incoming tab-page");
        assert!(incoming.opacity >= 0.99, "bwd frame {i}: incoming tab-page full opacity");
        if incoming.rect[0] < stage_x - 20.0 {
            saw_bwd_slide = true;
        }
    }
    assert!(saw_bwd_slide, "backward tab switch should slide in from the left");

    // Reduced motion lands at once with zero side travel.
    rt.set_system_reduced_motion(true);
    let _ = rt.key(ctrl_tab);
    rt.frame(DT);
    let els = rt.elements();
    let incoming = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tab-page:")) && !e.exiting).expect("incoming tab-page");
    assert!((incoming.rect[0] - stage_x).abs() < 0.5, "reduced motion lands immediately");
    assert!(!els.iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tab-page:")) && e.exiting), "reduced motion has no exiting tab-page");
    let _ = std::fs::remove_dir_all(&dir);
}

/// PAGE-84: under reduced motion the mode switch and the sidebar show and hide at once, with
/// no frame mid-fade.
#[test]
fn page_84_reduced_motion_lands_at_once() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-reduced-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nSome text to read.\n")], crate::watch::EVERY);
    rt.set_system_reduced_motion(true);
    rt.update(|s, _| s.mode = crate::app::Mode::Source);
    for _ in 0..40 {
        rt.frame(DT);
    }
    let shown = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(key)).map(|e| e.opacity).fold(0.0f32, f32::max);
    for (button, key) in [("mode-preview", "preview"), ("toggle-left", "sidebar")] {
        let (x, y) = rt.find(button).expect(button);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for i in 1..=15 {
            rt.frame(DT);
            let o = shown(&rt, key);
            assert!(o <= 0.03 || o >= 0.97, "{key} at {o} in frame {i} after {button}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// One sidebar toggle: while the sidebar closes and opens again, one toggle shows, and it
/// There is always one sidebar toggle: it stays pixel-locked while the shell remains framed
/// (right outline open), and keeps its x-position and size while shifting smoothly between framed
/// (`bar_top`) and full-bleed (`y = 0`) when the last sidebar closes and reopens.
#[test]
fn one_sidebar_toggle_stays_put() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toggle-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nSome text.\n")], crate::watch::EVERY);
    rt.update(|s, _| s.persist.right_open = true);
    for _ in 0..40 {
        rt.frame(DT);
    }
    let toggles = |rt: &Runtime<crate::app::App>| rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("toggle-left") && e.opacity > 0.1).map(|e| e.rect).collect::<Vec<_>>();
    let at = toggles(&rt)[0];
    for _ in 0..2 {
        let (x, y) = rt.find("toggle-left").expect("the sidebar toggle");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for i in 1..=20 {
            rt.frame(DT);
            assert_eq!(toggles(&rt), vec![at], "framed frame {i}: one toggle, where it was");
        }
    }
    // With the right outline closed, toggling left switches framed <-> full-bleed: still one
    // toggle with fixed x/size across every frame, shifting cleanly by `bar_top`.
    rt.update(|s, _| s.persist.right_open = false);
    for _ in 0..40 {
        rt.frame(DT);
    }
    let framed_y = toggles(&rt)[0][1];
    let bar_top = crate::ui::tokens::size::MAIN_TOP + 1.0;
    for step in 0..2 {
        let (x, y) = rt.find("toggle-left").expect("the sidebar toggle");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for i in 1..=40 {
            rt.frame(DT);
            let now = toggles(&rt);
            assert_eq!(now.len(), 1, "unframing step {step} frame {i}: always one toggle");
            assert_eq!(now[0][0], at[0], "x stays fixed: {now:?}");
            assert_eq!(now[0][2], at[2], "width stays fixed: {now:?}");
            assert_eq!(now[0][3], at[3], "height stays fixed: {now:?}");
        }
        let want_y = if step == 0 { framed_y - bar_top } else { framed_y };
        assert!((toggles(&rt)[0][1] - want_y).abs() < 0.5, "step {step}: landed at y={want_y}, got {:?}", toggles(&rt)[0]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A delete says what went and offers Undo for a while. Undo puts the note back on disk,
/// with its tab where it was and shown again; a folder comes back with its notes.
#[test]
fn a_delete_can_be_undone() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-undo-{}", std::process::id()));
    let mut rt = vault(&dir, &[("a.md", "# A\n"), ("Drafts/b.md", "# B\n"), ("c.md", "# C\n")], crate::watch::EVERY);
    let root = dir.join("notes");
    rt.update(|s, tx| {
        s.open_file("Drafts/b.md", None, tx);
        s.open_file("c.md", None, tx);
        s.open_file("Drafts/b.md", None, tx);
        // An edit not yet saved goes to the trash with the note.
        s.set_text("Drafts/b.md", "# B edited\n".into());
    });
    // The open tabs, the shown note, and whether b and its folder are in the vault.
    let look = |rt: &mut Runtime<crate::app::App>| {
        let mut out = None;
        rt.update(|s, _| {
            let v = s.vault.as_ref().unwrap();
            out = Some((s.tabs.clone(), s.active.clone(), v.files().contains_key("Drafts/b.md"), v.folders.iter().any(|f| f == "Drafts")));
        });
        out.unwrap()
    };
    let tabs = look(&mut rt).0;
    let press = |rt: &mut Runtime<crate::app::App>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    };
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..20 {
            rt.frame(DT);
        }
        rt.update(|s, _| s.writer.wait(std::time::Duration::from_secs(5)));
    };

    rt.update(|s, _| s.delete_note());
    settle(&mut rt);
    assert!(!root.join("Drafts/b.md").exists() && root.join(".trash/Drafts - b.md").is_file());
    assert!(rt.find("toast-undo").is_some(), "the toast offers Undo");
    // UT: the button shows its key, so no tooltip repeats it.
    let undo = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("toast-undo")).unwrap();
    assert_eq!(undo.help, None, "the Undo button has no tooltip");
    press(&mut rt, "toast-undo");
    settle(&mut rt);
    assert_eq!(std::fs::read_to_string(root.join("Drafts/b.md")).unwrap(), "# B edited\n", "back with its last text");
    assert!(!root.join(".trash/Drafts - b.md").exists());
    let (t, active, ..) = look(&mut rt);
    assert_eq!(t, tabs, "its tab is back in its place");
    assert_eq!(active.as_deref(), Some("Drafts/b.md"), "and shown");
    assert!(rt.find("toast-undo").is_none(), "the toast went");

    // A folder comes back with its notes and its open tab.
    rt.update(|s, _| s.delete_folder("Drafts"));
    settle(&mut rt);
    assert!(!root.join("Drafts").exists());
    assert!(matches!(look(&mut rt), (_, _, false, false)), "b and Drafts left the vault");
    press(&mut rt, "toast-undo");
    settle(&mut rt);
    assert!(root.join("Drafts/b.md").is_file());
    assert_eq!(look(&mut rt), (tabs.clone(), Some("Drafts/b.md".into()), true, true), "both back, b open and shown");

    // The key the toast names does what its button does, even while the editor has the
    // keyboard, and a long name never pushes the button out of a small window.
    rt.update(|s, _| s.delete_folder("Drafts"));
    settle(&mut rt);
    rt.on_key = Some(crate::keys::on_key);
    rt.update(|s, tx| {
        s.mode = crate::app::Mode::Source;
        s.focus_editor(tx);
    });
    rt.frame(DT);
    assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("editor")), "the editor has the keyboard");
    let label = crate::keymap::default_label("app.undo-delete");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(label.as_str()) || e.label.as_deref() == Some(label.as_str())),
        "the toast names {label}"
    );
    rt.key(rune::KeyEvent { key: rune::Key::Command('r'), mods: rune::Mods { cmd: true, ctrl: true, shift: true, ..Default::default() } });
    settle(&mut rt);
    assert_eq!(look(&mut rt), (tabs.clone(), Some("Drafts/b.md".into()), true, true), "the key put Drafts back");

    // The offer ends after a while; the note stays in the trash.
    rt.update(|s, _| s.delete_path("a.md"));
    settle(&mut rt);
    assert!(rt.find("toast-undo").is_some());
    assert_eq!(look(&mut rt).1.as_deref(), Some("Drafts/b.md"), "deleting another note leaves the shown one");
    for _ in 0..(crate::folders::UNDO_FOR / DT) as usize {
        rt.frame(DT);
    }
    assert!(rt.find("toast-undo").is_none(), "the offer ended");
    assert!(root.join(".trash/a.md").is_file());

    // The offer belongs to its folder: opening another folder ends it, so Undo can never
    // put a note into a folder it did not come from.
    let other = dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("o.md"), "# O\n").unwrap();
    rt.update(|s, _| s.delete_path("c.md"));
    settle(&mut rt);
    assert!(rt.find("toast-undo").is_some());
    rt.update(|s, tx| s.open_vault(other.clone(), tx));
    settle(&mut rt);
    assert!(rt.find("toast-undo").is_none(), "the offer ended with its folder");
    rt.update(|s, tx| s.undo_delete(tx));
    settle(&mut rt);
    rt.update(|s, _| assert!(!s.files().contains_key("c.md") && s.notice.is_none(), "nothing came into the other folder"));
    assert!(!other.join("c.md").exists() && root.join(".trash/c.md").is_file(), "c waits in its own folder's trash");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings works from the keyboard: Tab reaches each control in reading order, Space and
/// Return press one, the arrows move through a group's choices, and Esc still closes it.
#[test]
fn settings_work_from_the_keyboard() {
    use crate::bench::DT;
    use rune::{Key, KeyEvent, Mods};
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-setkeys-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n")], crate::watch::EVERY);
    rt.update(|s, tx| {
        s.open_settings(tx);
        s.set_sec = crate::app::Sec::Editor;
    });
    let key = |rt: &mut Runtime<crate::app::App>, k: Key, shift: bool| {
        rt.key(KeyEvent { key: k, mods: Mods { shift, ..Mods::default() } });
        for _ in 0..4 {
            rt.frame(DT);
        }
    };
    let focused = |rt: &Runtime<crate::app::App>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    let read = |rt: &mut Runtime<crate::app::App>| {
        let mut out = None;
        rt.update(|s, _| out = Some((s.layer_is(crate::layer::Kind::Settings), s.settings().toolbar, s.settings().code_font.clone(), s.settings().size)));
        out.unwrap()
    };
    for _ in 0..10 {
        rt.frame(DT);
    }
    assert_eq!(focused(&rt).as_deref(), Some("nav-Editor"), "the open section's tab has the keyboard");
    let mut seen = Vec::new();
    for _ in 0..9 {
        key(&mut rt, Key::Tab, false);
        seen.push(focused(&rt).unwrap_or_default());
    }
    let font = seen[1].clone();
    assert!(font.starts_with("font-"), "{seen:?}");
    assert_eq!(seen[0], "set-close");
    assert_eq!(
        &seen[2..],
        ["ed-sys-font-toggle", "code-seg-0", "size-down", "size-up", "set-line-height-default", "width-seg-0", "toolbar-switch"],
        "one stop per control, chosen ones for groups"
    );
    let (_, toolbar, _, _) = read(&mut rt);
    key(&mut rt, Key::Text(" ".into()), false);
    assert_eq!(read(&mut rt).1, !toolbar, "Space flips the switch");
    key(&mut rt, Key::Enter, false);
    assert_eq!(read(&mut rt).1, toolbar, "and Return flips it back");
    // Back to the stepper: Return makes the text larger.
    for _ in 0..3 {
        key(&mut rt, Key::Tab, true);
    }
    assert_eq!(focused(&rt).as_deref(), Some("size-up"), "Shift+Tab goes back");
    let size = read(&mut rt).3;
    key(&mut rt, Key::Enter, false);
    assert_eq!(read(&mut rt).3, size + 1);
    // In the code font's segments, the arrow picks the next one.
    for _ in 0..2 {
        key(&mut rt, Key::Tab, true);
    }
    assert_eq!(focused(&rt).as_deref(), Some("code-seg-0"));
    let code = read(&mut rt).2;
    key(&mut rt, Key::Right, false);
    assert_eq!(focused(&rt).as_deref(), Some("code-seg-1"));
    assert_ne!(read(&mut rt).2, code, "the arrow chose it");
    key(&mut rt, Key::Escape, false);
    assert!(!read(&mut rt).0, "Esc closes Settings");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Below 680 points the sidebar button opens the sidebar as a drawer over the page, with
/// New note and Settings at its foot. A press outside, Esc, the button or an opened note
/// closes it, and the docked sidebar's setting stays as it was. From 680 up the button
/// docks and undocks the sidebar as before.
#[test]
fn the_sidebar_opens_over_a_narrow_page() {
    use crate::bench::DT;
    use rune::{Key, KeyEvent, Mods};
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-sidedrawer-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nText.\n"), ("other.md", "# O\n")], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..40 {
            rt.frame(DT);
        }
    };
    let rect = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect);
    let tap = |rt: &mut Runtime<crate::app::App>, (x, y): (f32, f32)| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    };
    let toggle = |rt: &mut Runtime<crate::app::App>| {
        let at = rt.find("toggle-left").expect("the sidebar button");
        tap(rt, at);
    };
    let docked = |rt: &mut Runtime<crate::app::App>| {
        let mut on = false;
        rt.update_if(|s, _| {
            on = s.persist.left_open;
            false
        });
        on
    };
    rt.set_viewport((640.0, 480.0), 1.0);
    settle(&mut rt);
    let setting = docked(&mut rt);
    assert!(rect(&rt, "sidebar").is_none(), "no sidebar at first");
    let page = rect(&rt, "doc-area").unwrap();
    toggle(&mut rt);
    settle(&mut rt);
    assert!(rect(&rt, "sidebar-over").is_some(), "the button opens the drawer");
    for key in ["new-note", "foot-tags", "foot-settings"] {
        let r = rect(&rt, key).unwrap_or_else(|| panic!("{key} shows"));
        assert!(r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= 640.0 && r[1] + r[3] <= 480.0, "{key} inside the window: {r:?}");
    }
    assert_eq!(rect(&rt, "doc-area").unwrap(), page, "the page does not reflow under it");
    assert!(rect(&rt, "toggle-left").is_some(), "its button stays over it");
    toggle(&mut rt);
    settle(&mut rt);
    assert!(rect(&rt, "sidebar-over").is_none(), "the button closes it");
    toggle(&mut rt);
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(rect(&rt, "sidebar-over").is_none(), "Esc closes it");
    toggle(&mut rt);
    settle(&mut rt);
    tap(&mut rt, (500.0, 300.0));
    settle(&mut rt);
    assert!(rect(&rt, "sidebar-over").is_none(), "a press outside closes it");
    toggle(&mut rt);
    settle(&mut rt);
    let at = rt.find("file:other.md").expect("the other note in the drawer");
    tap(&mut rt, at);
    settle(&mut rt);
    assert!(rect(&rt, "sidebar-over").is_none(), "an opened note closes it");
    // Both drawers, one rule: a press on a title bar button closes the open drawer and does
    // what the button does.
    toggle(&mut rt);
    settle(&mut rt);
    let at = rt.find("toggle-right").expect("the outline button");
    tap(&mut rt, at);
    settle(&mut rt);
    assert!(rect(&rt, "sidebar-over").is_none() && rect(&rt, "outline-over").is_some(), "the outline button swaps the sidebar for the outline");
    toggle(&mut rt);
    settle(&mut rt);
    assert!(rect(&rt, "outline-over").is_none() && rect(&rt, "sidebar-over").is_some(), "and the sidebar button swaps them back");
    let mode = |rt: &mut Runtime<crate::app::App>| {
        let mut m = crate::app::Mode::Source;
        rt.update_if(|s, _| {
            m = s.mode;
            false
        });
        m
    };
    let was = mode(&mut rt);
    let other = if was == crate::app::Mode::Source { "mode-preview" } else { "mode-source" };
    let at = rt.find(other).expect("the other mode's button");
    tap(&mut rt, at);
    settle(&mut rt);
    assert!(rect(&rt, "sidebar-over").is_none() && mode(&mut rt) != was, "another button closes the drawer and acts");
    // A layer over the page closes the drawer, so it never shows through or over it.
    toggle(&mut rt);
    settle(&mut rt);
    let at = rt.find("foot-settings").expect("Settings at the drawer's foot");
    tap(&mut rt, at);
    settle(&mut rt);
    assert!(rect(&rt, "settings-frame").is_some() && rect(&rt, "sidebar-over").is_none(), "Settings closes the sidebar's drawer");
    rt.update(|s, tx| s.close_layer(tx));
    settle(&mut rt);
    let at = rt.find("toggle-right").expect("the outline button");
    tap(&mut rt, at);
    settle(&mut rt);
    assert!(rect(&rt, "outline-over").is_some());
    rt.update(|s, tx| s.open_palette(crate::app::PalMode::Commands, tx));
    settle(&mut rt);
    assert!(rect(&rt, "palette-frame").is_some() && rect(&rt, "outline-over").is_none(), "the palette closes the outline's drawer");
    rt.update(|s, tx| s.close_layer(tx));
    assert_eq!(docked(&mut rt), setting, "the docked setting never changed");
    // From 680 up, nothing changed: the button docks and undocks it.
    rt.set_viewport((1000.0, 600.0), 1.0);
    settle(&mut rt);
    toggle(&mut rt);
    settle(&mut rt);
    assert_eq!(docked(&mut rt), !setting);
    assert!(rect(&rt, "sidebar-over").is_none(), "no drawer");
    assert_eq!(rect(&rt, "sidebar").is_some(), !setting);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An open drawer holds the keyboard and the wheel: the keyboard moves into it, Tab stays in
/// it, typing and scrolling never reach the note behind, and as it closes the keyboard goes
/// back to the note. Its title bar stays live: the mode button closes it and acts.
#[test]
fn a_drawer_holds_the_keyboard_and_the_scroll() {
    use crate::bench::DT;
    use rune::{Key, KeyEvent, Mods};
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-drawerkeys-{}", std::process::id()));
    let long = format!("# A\n\n## B\n\n{}", "A line of text.\n\n".repeat(80));
    let mut rt = vault(&dir, &[("note.md", long.as_str())], crate::watch::EVERY);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_full_keyboard_access(true);
    let settle = |rt: &mut Runtime<crate::app::App>| {
        for _ in 0..40 {
            rt.frame(DT);
        }
    };
    let key = |rt: &mut Runtime<crate::app::App>, k: Key| {
        rt.key(KeyEvent { key: k, mods: Mods::default() });
        settle(rt);
    };
    let focus = |rt: &Runtime<crate::app::App>| rt.elements().into_iter().find(|e| e.focused).map(|e| e.path);
    let shown = |rt: &Runtime<crate::app::App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| (e.rect, e.path));
    let text = |rt: &mut Runtime<crate::app::App>| {
        let mut t = String::new();
        rt.update_if(|s, _| {
            t = s.cur_edit().text.clone();
            false
        });
        t
    };
    rt.update(|s, _| s.mode = crate::app::Mode::Source);
    rt.set_viewport((640.0, 480.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| s.focus_editor(tx));
    settle(&mut rt);
    let editor = focus(&rt).expect("the note has the keyboard");
    for (button, drawer) in [("toggle-left", "sidebar-over"), ("toggle-right", "outline-over")] {
        let at = rt.find(button).expect("the drawer's button");
        rt.pointer_move(at.0, at.1);
        rt.pointer_down(at.0, at.1);
        rt.pointer_up(at.0, at.1);
        settle(&mut rt);
        let (r, path) = shown(&rt, drawer).unwrap_or_else(|| panic!("{drawer} opens"));
        let inside = |f: Option<String>| f.is_some_and(|f| f.starts_with(&path));
        assert!(inside(focus(&rt)), "{drawer}: the keyboard moves into it, not {:?}", focus(&rt));
        for _ in 0..6 {
            key(&mut rt, Key::Tab);
            assert!(inside(focus(&rt)), "{drawer}: Tab stays in it, not {:?}", focus(&rt));
        }
        let before = text(&mut rt);
        key(&mut rt, Key::Text("Q".into()));
        assert_eq!(text(&mut rt), before, "{drawer}: typing never reaches the note");
        let page = shown(&rt, "editor").unwrap().0;
        let x = if r[0] > 100.0 { 150.0 } else { 500.0 };
        rt.wheel(x, 300.0, -600.0);
        settle(&mut rt);
        assert_eq!(shown(&rt, "editor").unwrap().0, page, "{drawer}: a wheel over the scrim scrolls nothing");
        let in_filter = focus(&rt).is_some_and(|f| f.ends_with("/search") || f.ends_with("/outline-filter"));
        key(&mut rt, Key::Escape);
        if in_filter {
            assert!(shown(&rt, drawer).is_some(), "{drawer}: first Esc clears typed filter query before closing");
            key(&mut rt, Key::Escape);
        }
        assert!(shown(&rt, drawer).is_none(), "{drawer}: Esc closes it");
        assert_eq!(focus(&rt).as_deref(), Some(editor.as_str()), "{drawer}: the keyboard goes back to the note");
    }
    let at = rt.find("toggle-left").expect("the sidebar button");
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt);
    let at = rt.find("mode-preview").expect("the Preview button");
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt);
    let mut mode = crate::app::Mode::Source;
    rt.update_if(|s, _| {
        mode = s.mode;
        false
    });
    assert!(shown(&rt, "sidebar-over").is_none() && mode == crate::app::Mode::Preview, "one press on the mode button closes the drawer and acts");
    // A delete made in the drawer closes it, so the Undo toast shows on the page and works.
    let at = rt.find("toggle-left").expect("the sidebar button");
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt);
    rt.update(|s, _| s.delete_note());
    settle(&mut rt);
    rt.update(|s, _| s.writer.wait(std::time::Duration::from_secs(5)));
    assert!(shown(&rt, "sidebar-over").is_none(), "the delete closed the drawer");
    let at = rt.find("toast-undo").expect("the toast offers Undo");
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt);
    rt.update(|s, _| s.writer.wait(std::time::Duration::from_secs(5)));
    assert!(dir.join("notes/note.md").is_file(), "Undo brought the note back");
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-223: entering zen mode from its button, the floating pill shows where it stays while
/// the sidebar goes and the page widens.
#[test]
fn wr_223_the_zen_pill_stays_put() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-zen-{}", std::process::id()));
    let mut rt = vault(&dir, &[("note.md", "# A\n\nSome text.\n")], crate::watch::EVERY);
    rt.update(|s, _| s.mode = crate::app::Mode::Source);
    for _ in 0..40 {
        rt.frame(DT);
    }
    let (x, y) = rt.find("focus").expect("the zen button");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    let mut seen = Vec::new();
    for _ in 0..30 {
        rt.frame(DT);
        seen.extend(rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("zen-actions") && !e.exiting).map(|e| e.rect[0]));
    }
    assert!(!seen.is_empty(), "the pill shows");
    assert!(seen.iter().all(|&x| x == seen[0]), "and never moves: {seen:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// RD-102: `[[other#Far Heading]]` opens the other note and travels to that heading.
#[test]
fn rd_102_wiki_link_to_a_heading() {
    use crate::bench::DT;
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-wiki-{}", std::process::id()));
    let para = "A paragraph long enough to take a line or two of the page, said again. ".repeat(3);
    let other = format!("# Other\n\n{}## Far Heading\n\nThe end.\n\n{}", format!("{para}\n\n").repeat(60), format!("{para}\n\n").repeat(30));
    let mut rt = vault(&dir, &[("note.md", "See [[other#Far Heading]].\n"), ("other.md", &other)], crate::watch::EVERY);
    rt.update(|s, tx| s.open_link("other#Far Heading", tx));
    for _ in 0..90 {
        rt.frame(DT);
    }
    let doc = crate::blocks::build(&other);
    let i = doc.blocks.iter().position(|b| b.lines.start == other.lines().position(|l| l == "## Far Heading").unwrap()).unwrap();
    let mut got = (String::new(), 0);
    rt.update_if(|s, _| {
        got = (s.active.clone().unwrap_or_default(), s.top());
        false
    });
    assert_eq!(got, ("other.md".to_string(), i), "the other note, its heading at the top");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The page is a virtual list (RD-25, RD-57): a jump and a find reach blocks far below
/// the rows built so far, land where they would on a page built whole, and the block at
/// the top follows.
#[test]
fn the_page_reaches_rows_not_built() {
    use crate::bench::{DT, LONG, open};
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-virtual-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Preview);
    let doc = crate::blocks::build(LONG);
    let line = LONG.lines().position(|l| l == "# Chapter 42: Code").unwrap();
    let i = doc.blocks.iter().position(|b| b.lines.start == line).unwrap();
    rt.update(|s, tx| s.jump_block(line, tx));
    rt.frame(DT);
    // RD-24: a long jump cuts to 0.8 of a view short, then glides the rest. Measured on
    // screen: the offset alone also moves as rows above measure, with nothing moving. The
    // cut is placed by the heading's row once it lays out, a frame after the jump.
    rt.frame(DT);
    let page = rt.presented(crate::reader::SCROLL).unwrap().0;
    let key = crate::reader::block_key(&doc.blocks[i]);
    let gap = crate::page::gap(14.0, i.checked_sub(1).map(|p| crate::page::rk(&doc.blocks[p].kind)), crate::page::rk(&doc.blocks[i].kind));
    let short = rt.presented(&key).map(|r| r.0[1] + gap - page[1] - 20.0);
    assert!(short.is_some_and(|d| d > 0.0 && d <= 0.8 * page[3] + 1.0), "the first frame lands short of the heading: {short:?} of a {} view", page[3]);
    for _ in 0..90 {
        rt.frame(DT);
    }
    let page = rt.presented(crate::reader::SCROLL).unwrap().0;
    let row = rt.presented(&crate::reader::block_key(&doc.blocks[i])).expect("the row is built").0;
    let mut gap = 0.0;
    let mut top = 0;
    rt.update_if(|s, _| {
        gap = crate::page::gap(s.b(), i.checked_sub(1).map(|p| crate::page::rk(&doc.blocks[p].kind)), crate::page::rk(&doc.blocks[i].kind));
        top = s.top();
        false
    });
    assert!((row[1] + gap - page[1] - 20.0).abs() < 1.0, "the heading lands 20 px under the top: row {row:?}, gap {gap}, page {page:?}");
    assert_eq!(top, i, "the top block follows the jump");

    // From the top, four steps on reach a match in the middle of the note, far past the
    // rows built.
    rt.update(|s, tx| s.scroll_top(tx));
    for _ in 0..90 {
        rt.frame(DT);
    }
    rt.update(|s, tx| {
        s.open_find(tx);
        s.reader.find.q = rune::TextEdit::new("OmarkyReader from anywhere");
        s.find_changed(tx);
        assert_eq!(s.find_count(), 0, "the search waits for typing to pause (RD-56)");
    });
    for _ in 0..90 {
        rt.frame(DT);
    }
    let mut cur = 0;
    rt.update(|s, tx| {
        (0..4).for_each(|_| s.find_step(true, tx));
        cur = s.reader.find.cur;
    });
    assert_eq!(cur, 4, "find starts at the first match from the top (RD-57)");
    for _ in 0..90 {
        rt.frame(DT);
    }
    let page = rt.presented(crate::reader::SCROLL).unwrap().0;
    let (_, y) = rt.find(crate::reader::FIND_CUR).expect("the current match is drawn");
    let mid = page[1] + page[3] / 2.0;
    assert!((y - mid).abs() < 2.0, "the match sits mid-page: at {y}, middle {mid}");

    // RD-60 (adapted): a match whose block shows between 20% and 75% of the view stays put;
    // shown above that, it is centred.
    let h = page[3];
    let nudge = |rt: &mut rune::Runtime<crate::app::App>, by: f32| {
        rt.update(|s, tx| {
            let at = s.reader.scroll.get()[0];
            tx.scroll_to_instant(crate::reader::SCROLL, 0.0, at + by);
        });
        rt.frame(DT);
        rt.update(|s, tx| s.center_match(true, tx));
        for _ in 0..60 {
            rt.frame(DT);
        }
        (rt.find(crate::reader::FIND_CUR).unwrap().1 - page[1]) / h
    };
    let at = nudge(&mut rt, 0.2 * h);
    assert!((at - 0.3).abs() < 0.01, "a match at 30% stays: {at}");
    let at = nudge(&mut rt, 0.25 * h);
    assert!((at - 0.5).abs() < 0.02, "a match at 5% is centred: {at}");
    let _ = std::fs::remove_dir_all(&dir);
}
