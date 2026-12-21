use crate::app::Mode;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

const DT: f64 = 1.0 / 60.0;

/// WR-77: Esc in the editor closes what is open first, one thing per press, then exits
/// Source mode to Preview while keeping zen mode active; a subsequent Esc in Preview leaves
/// zen mode, and Esc in Preview outside zen stays in Preview (one-way Esc).
#[test]
fn wr_77_esc_in_the_editor_goes_to_the_preview() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-escape-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // SAFETY: the ENV lock keeps other tests that read these variables out.
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    }
    let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
    rt.on_key = Some(crate::keys::on_key);
    rt.frame(DT);
    rt.update(|s, tx| {
        s.mode = Mode::Source;
        s.focus = true;
        s.focus_editor(tx);
    });
    let esc = |rt: &mut Runtime<crate::app::App>| {
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..3 {
            rt.frame(DT);
        }
        let mut seen = (Mode::Source, false, false);
        rt.update_if(|s, _| {
            seen = (s.mode, s.focus, s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::Edit(_))));
            false
        });
        seen
    };
    for _ in 0..3 {
        rt.frame(DT);
    }
    let ([x, y, _, _], _) = rt.presented("editor").expect("the editor");
    rt.secondary_down(x + 2.0, y + 8.0);
    rt.secondary_up(x + 2.0, y + 8.0);
    for _ in 0..3 {
        rt.frame(DT);
    }
    let mut open = false;
    rt.update_if(|s, _| {
        open = s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::Edit(_)));
        false
    });
    assert!(open, "the right-click opened the editor's menu");
    assert_eq!(esc(&mut rt), (Mode::Source, true, false), "Esc closes the editor's menu and stays in Source + zen");
    assert_eq!(esc(&mut rt), (Mode::Preview, true, false), "next Esc exits Source mode into Preview, keeping zen mode");
    assert_eq!(esc(&mut rt), (Mode::Preview, false, false), "next Esc in Preview leaves zen mode");
    assert_eq!(esc(&mut rt), (Mode::Preview, false, false), "and Esc in Preview outside zen stays in Preview");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Floating icon mini-bars on Preview and Edit Sheet, heading `#` size and clickable folding
/// without left-gutter circles, and equidistant edit-sheet corner paddings.
#[test]
fn batch_floating_bars_heading_fold_and_sheet_padding() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-batch-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // SAFETY: the ENV lock keeps other tests that read these variables out.
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    }
    let md = "# Top Heading\n\nIntro paragraph.\n\n## Sub Heading\n\n```rust\nfn hi() {}\n```\n\n### Leaf Heading\n";
    let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
    rt.on_key = Some(crate::keys::on_key);
    rt.frame(DT);
    rt.update(|s, _| {
        s.mode = Mode::Preview;
        let a = s.active.clone().unwrap();
        s.set_text(&a, md.into());
    });
    for _ in 0..20 {
        rt.frame(DT);
    }
    let all = rt.elements();
    // No left-gutter fold circle exists while headings are unfolded.
    assert!(all.iter().all(|e| !e.key.as_deref().is_some_and(|k| k.starts_with("page-fold:"))), "no fold circles while unfolded");
    // Heading `#` indicators scale with their heading level (H1 > H2 > H3).
    let mut anchors: Vec<[f32; 4]> = all.iter().filter(|e| e.key.as_deref() == Some("anchor")).map(|e| e.rect).collect();
    anchors.sort_by(|a, b| a[1].total_cmp(&b[1]));
    assert_eq!(anchors.len(), 3, "three heading anchors: {anchors:?}");
    assert!(anchors[0][3] > anchors[1][3] && anchors[1][3] > anchors[2][3], "H1 > H2 > H3 anchor height: {anchors:?}");
    // Preview blocks carry no floating hover mini-bars (all block actions live in right-click menu).
    assert!(all.iter().all(|e| e.key.as_deref() != Some("code-actions") && e.key.as_deref() != Some("block-actions:4")), "no floating mini-bars on preview blocks");
    // Moving onto `#` keeps `#` fully opaque (> 400 ms after hover) and clicking folds the section.
    let h2_a = anchors[1];
    rt.pointer_move(h2_a[0] + 4.0, h2_a[1] + h2_a[3] / 2.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    let anchor_op = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("anchor")).find(|e| (e.rect[1] - h2_a[1]).abs() < 1.0).unwrap().opacity;
    assert!(anchor_op > 0.99, "heading # stays visible while pointer is in clicking zone: {anchor_op}");
    rt.pointer_down(h2_a[0] + 4.0, h2_a[1] + h2_a[3] / 2.0);
    rt.pointer_up(h2_a[0] + 4.0, h2_a[1] + h2_a[3] / 2.0);
    for _ in 0..5 {
        rt.frame(DT);
    }
    let folded_all = rt.elements();
    let pill = folded_all.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("page-fold:"))).expect("+N fold badge after clicking #");
    assert!(pill.opacity > 0.99, "+N badge visible at rest: {}", pill.opacity);
    let live_code: Vec<_> = folded_all.iter().filter(|e| !e.exiting && e.key.as_deref() == Some("code-block:6")).collect();
    assert!(live_code.is_empty(), "folded code block is hidden, got: {live_code:?}");
    // Clicking `+N` unfolds the section again.
    let (px, py) = (pill.rect[0] + pill.rect[2] / 2.0, pill.rect[1] + pill.rect[3] / 2.0);
    rt.pointer_down(px, py);
    rt.pointer_up(px, py);
    for _ in 0..5 {
        rt.frame(DT);
    }
    assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("code-block:6")), "code block restored on unfold");
    // Open Edit Sheet: verify dedicated header/body/footer, generous body vertical padding,
    // and top-right corner hover zone (body hover keeps sheet-actions hidden).
    rt.update(|s, tx| s.open_sheet_at(Some(0), crate::sheet::Scope::Block, tx));
    for _ in 0..10 {
        rt.frame(DT);
    }
    let sh_els = rt.elements();
    let pop = sh_els.iter().find(|e| e.key.as_deref() == Some("sheet-pop")).expect("sheet-pop").rect;
    let header = sh_els.iter().find(|e| e.key.as_deref() == Some("sheet-header")).expect("sheet-header").rect;
    let body = sh_els.iter().find(|e| e.key.as_deref() == Some("sheet-body")).expect("sheet-body").rect;
    let editor = sh_els.iter().find(|e| e.key.as_deref() == Some("sheet-scroll")).expect("sheet-scroll").rect;
    let footer = sh_els.iter().find(|e| e.key.as_deref() == Some("sheet-footer")).expect("sheet-footer").rect;
    assert!((header[3] - 48.0).abs() < 1.0, "sheet-header is 48 pt: {header:?}");
    assert!(body[1] >= header[1] + header[3] - 0.5 && footer[1] >= body[1] + body[3] - 0.5, "header -> body -> footer stack cleanly");
    assert!(editor[1] - body[1] >= 23.5, "sheet-body has generous 24 pt top padding: body={body:?}, editor={editor:?}");
    assert!((footer[3] - 44.0).abs() < 1.0, "sheet-footer is 44 pt: {footer:?}");
    let sh_bar = sh_els.iter().find(|e| e.key.as_deref() == Some("sheet-actions")).expect("sheet-actions mini-bar");
    assert!((sh_bar.rect[3] - 28.0).abs() < 0.5, "sheet-actions matches 28 pt zoom HUD scale: {:?}", sh_bar.rect);
    assert!(sh_bar.opacity < 0.05, "sheet-actions hidden until hover: {}", sh_bar.opacity);
    assert!(sh_bar.rect[1] < pop[1] + 48.0 && sh_bar.rect[0] > pop[0] + pop[2] / 2.0, "sheet-actions sits top-right in header: {:?} in {pop:?}", sh_bar.rect);
    // Hovering the body/card away from header/footer must keep sheet-actions hidden.
    rt.pointer_move(body[0] + 40.0, body[1] + 40.0);
    for _ in 0..20 {
        rt.frame(DT);
    }
    let sh_bar_body = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sheet-actions")).expect("sheet-actions on body hover");
    assert!(sh_bar_body.opacity < 0.05, "sheet-actions stays hidden on body hover: {}", sh_bar_body.opacity);
    // Hovering anywhere in the header (even far left) reveals sheet-actions, with × rightmost.
    rt.pointer_move(header[0] + 24.0, header[1] + header[3] / 2.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    let els_h = rt.elements();
    let sh_bar_head = els_h.iter().find(|e| e.key.as_deref() == Some("sheet-actions")).expect("sheet-actions on header hover");
    assert!(sh_bar_head.opacity > 0.99, "sheet-actions shows on header hover: {}", sh_bar_head.opacity);
    let save_r = els_h.iter().find(|e| e.key.as_deref() == Some("sheet-btn-save")).expect("sheet-btn-save").rect;
    let cancel_r = els_h.iter().find(|e| e.key.as_deref() == Some("sheet-btn-cancel")).expect("sheet-btn-cancel").rect;
    assert!(save_r[0] < cancel_r[0], "Save ✓ sits left of Close/Cancel ×: save={save_r:?}, cancel={cancel_r:?}");
    // Moving back to body hides it again; hovering anywhere in the footer reveals it again.
    rt.pointer_move(body[0] + 40.0, body[1] + 40.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    assert!(
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sheet-actions")).unwrap().opacity < 0.05,
        "sheet-actions hides again on body hover"
    );
    rt.pointer_move(footer[0] + 24.0, footer[1] + footer[3] / 2.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    let sh_bar_foot = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sheet-actions")).expect("sheet-actions on footer hover");
    assert!(sh_bar_foot.opacity > 0.99, "sheet-actions shows on footer hover: {}", sh_bar_foot.opacity);
    let _ = std::fs::remove_dir_all(&dir);
}

/// MiniCard consistency across Kanban card preview/edit and Map lightbox, Esc return-to-origin
/// flow (`Enter`->Preview->`Esc`->Board; `Enter`->Preview->`e`->Edit->`Esc`->Preview;
/// Board->`e`->Edit->`Esc`->Board), hidden focus anchor with no corner ring, and
/// `PageUp`/`PageDown`/`Home`/`End` inside mini-edit mode.
#[test]
fn minicard_board_lightbox_keys_and_esc_flow() {
    use crate::bench::DT;
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-minicard-{}", std::process::id()));
    let mut long_body = String::new();
    for i in 1..=45 {
        long_body.push_str(&format!("  Line {i} of card details with enough words to overflow the mini editor.\n"));
    }
    let md = format!("---\nkanban-plugin: board\n---\n\n# Sprint\n\n## Todo\n\n- [ ] Alpha task\n\n{long_body}");
    let (mut rt, _) = crate::bench::open(&dir, &md, crate::app::Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.update(|s, tx| s.enter_board(tx));
    for _ in 0..10 {
        rt.frame(DT);
    }

    // Select the card (Down from header), then press Space -> opens Preview with icon mini-bar.
    rt.key(rune::KeyEvent { key: rune::Key::Down, mods: rune::Mods::default() });
    rt.key(rune::KeyEvent { key: rune::Key::Text(" ".into()), mods: rune::Mods::default() });
    for _ in 0..15 {
        rt.frame(DT);
    }
    let els = rt.elements();
    assert!(els.iter().any(|e| e.key.as_deref() == Some("card-sheet-preview")), "Space opens card preview");
    // Hidden focus anchor must not draw a corner focus ring artefact.
    let anchor = els.iter().find(|e| e.key.as_deref() == Some("card-sheet-focus")).expect("card-sheet-focus");
    assert!(!anchor.focus_visible, "card-sheet-focus must never paint a visible corner ring");
    // Mini-bar starts hidden, stays hidden on body hover, and reveals on header or footer hover with × rightmost.
    let head = els.iter().find(|e| e.key.as_deref() == Some("card-sheet-header")).expect("card-sheet-header").rect;
    let body = els.iter().find(|e| e.key.as_deref() == Some("card-sheet-preview")).expect("card-sheet-preview").rect;
    let foot = els.iter().find(|e| e.key.as_deref() == Some("sheet-footer")).expect("sheet-footer").rect;
    rt.pointer_move(body[0] + 40.0, body[1] + 40.0);
    for _ in 0..20 {
        rt.frame(DT);
    }
    assert!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sheet-actions")).unwrap().opacity < 0.05);
    rt.pointer_move(head[0] + 24.0, head[1] + 16.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    let els_h = rt.elements();
    assert!(els_h.iter().find(|e| e.key.as_deref() == Some("sheet-actions")).unwrap().opacity > 0.99);
    let edit_r = els_h.iter().find(|e| e.key.as_deref() == Some("card-sheet-edit")).unwrap().rect;
    let close_r = els_h.iter().find(|e| e.key.as_deref() == Some("sheet-btn-cancel")).unwrap().rect;
    assert!(edit_r[0] < close_r[0], "Edit icon sits left of Close ×: edit={edit_r:?}, close={close_r:?}");
    rt.pointer_move(body[0] + 40.0, body[1] + 40.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    rt.pointer_move(foot[0] + 24.0, foot[1] + foot[3] / 2.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    assert!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sheet-actions")).unwrap().opacity > 0.99);

    // Up/Down arrow keys smoothly scroll the card Preview miniwindow.
    let prev_scroll = |rt: &mut Runtime<crate::app::App>| {
        let mut y = 0.0;
        rt.update_if(|s, _| {
            y = s.sheet().map_or(0.0, |sh| sh.scroll.get().pos[0]);
            false
        });
        y
    };
    let py0 = prev_scroll(&mut rt);
    rt.key(rune::KeyEvent { key: rune::Key::Down, mods: rune::Mods::default() });
    for _ in 0..25 {
        rt.frame(DT);
    }
    let py_dn = prev_scroll(&mut rt);
    assert!(py_dn > py0 + 20.0, "Down arrow scrolls card preview miniwindow: {py0} -> {py_dn}");
    rt.key(rune::KeyEvent { key: rune::Key::Up, mods: rune::Mods::default() });
    for _ in 0..25 {
        rt.frame(DT);
    }
    let py_up = prev_scroll(&mut rt);
    assert!(py_up < py_dn - 20.0, "Up arrow scrolls card preview miniwindow back up: {py_dn} -> {py_up}");

    // From Preview: pressing `e` enters Edit; pressing Esc returns to Preview; second Esc exits to Board.
    rt.key(rune::KeyEvent { key: rune::Key::Text("e".into()), mods: rune::Mods::default() });
    for _ in 0..15 {
        rt.frame(DT);
    }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("card-sheet-editor")), "e switches Preview -> Edit");

    // Initial caret lands at the end of the card; Home, End, Ctrl+Home, PageDown, PageUp work.
    let caret = |rt: &mut Runtime<crate::app::App>| {
        let mut f = 0;
        rt.update_if(|s, _| {
            f = s.sheet().map_or(0, |sh| sh.edit.focus);
            false
        });
        f
    };
    let text_len = {
        let mut n = 0;
        rt.update_if(|s, _| {
            n = s.sheet().map_or(0, |sh| sh.edit.text.len());
            false
        });
        n
    };
    let pad_y = |rt: &Runtime<crate::app::App>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sheet-pad")).unwrap().rect[1];
    assert_eq!(caret(&mut rt), text_len, "entering mini-edit puts caret at end of card");
    rt.key(rune::KeyEvent { key: rune::Key::Home, mods: rune::Mods::default() });
    rt.frame(DT);
    assert!(caret(&mut rt) < text_len, "Home moves caret to line start in mini-edit");
    rt.key(rune::KeyEvent { key: rune::Key::End, mods: rune::Mods::default() });
    rt.frame(DT);
    assert_eq!(caret(&mut rt), text_len, "End moves caret back to line end in mini-edit");
    rt.key(rune::KeyEvent { key: rune::Key::Home, mods: rune::Mods { ctrl: true, ..Default::default() } });
    for _ in 0..25 {
        rt.frame(DT);
    }
    assert_eq!(caret(&mut rt), 0, "Ctrl+Home moves caret to start of card in mini-edit");
    let y0 = pad_y(&rt);
    rt.key(rune::KeyEvent { key: rune::Key::PageDown, mods: rune::Mods::default() });
    for _ in 0..25 {
        rt.frame(DT);
    }
    let y_dn = pad_y(&rt);
    assert!(y_dn < y0 - 40.0, "PageDown scrolls sheet-scroll in mini-edit: {y0} -> {y_dn}");
    rt.key(rune::KeyEvent { key: rune::Key::PageUp, mods: rune::Mods::default() });
    for _ in 0..25 {
        rt.frame(DT);
    }
    let y_up = pad_y(&rt);
    assert!(y_up > y_dn + 40.0, "PageUp scrolls sheet-scroll back up in mini-edit: {y_dn} -> {y_up}");

    // Esc from Preview->Edit returns to Preview; second Esc exits back to Board.
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    for _ in 0..10 {
        rt.frame(DT);
    }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("card-sheet-preview")), "Esc returns to Preview when entered from Preview");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    for _ in 0..10 {
        rt.frame(DT);
    }
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("sheet-pop")), "Esc closes Preview back to Board");

    // Opening directly into Edit via `e` from Board: Esc must exit straight back to Board (NOT Preview).
    rt.key(rune::KeyEvent { key: rune::Key::Text("e".into()), mods: rune::Mods::default() });
    for _ in 0..10 {
        rt.frame(DT);
    }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("card-sheet-editor")), "e from Board opens directly in Edit");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    for _ in 0..10 {
        rt.frame(DT);
    }
    assert!(
        !rt.elements().iter().any(|e| e.key.as_deref() == Some("sheet-pop")),
        "Esc from direct-Edit exits straight back to Board instead of opening Preview"
    );

    // Lightbox uses the same MiniCard hover contract (header & footer reveal top-right icon
    // mini-bar, body hover hides it, and Close × is rightmost).
    rt.update(|s, tx| {
        let img = crate::md::Img { alt: "Caption".into(), src: "missing.png".into(), embed: false };
        s.open_image_lightbox(vec![img], 0, 0..1, tx);
    });
    for _ in 0..15 {
        rt.frame(DT);
    }
    let lb_els = rt.elements();
    let lb_head = lb_els.iter().find(|e| e.key.as_deref() == Some("lightbox-header")).expect("lightbox-header").rect;
    let lb_body = lb_els.iter().find(|e| e.key.as_deref() == Some("lightbox-body")).expect("lightbox-body").rect;
    let lb_foot = lb_els.iter().find(|e| e.key.as_deref() == Some("lightbox-bar")).expect("lightbox-bar").rect;
    rt.pointer_move(lb_body[0] + 40.0, lb_body[1] + 20.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    assert!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("lightbox-actions")).unwrap().opacity < 0.05);
    rt.pointer_move(lb_head[0] + 20.0, lb_head[1] + lb_head[3] / 2.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    let lb_h = rt.elements();
    assert!(lb_h.iter().find(|e| e.key.as_deref() == Some("lightbox-actions")).unwrap().opacity > 0.99);
    let lb_open = lb_h.iter().find(|e| e.key.as_deref() == Some("lightbox-open")).expect("lightbox-open").rect;
    let lb_edit = lb_h.iter().find(|e| e.key.as_deref() == Some("lightbox-edit")).expect("lightbox-edit").rect;
    let lb_close = lb_h.iter().find(|e| e.key.as_deref() == Some("lightbox-close")).expect("lightbox-close").rect;
    assert!(lb_open[0] < lb_edit[0] && lb_edit[0] < lb_close[0], "Lightbox bar order: open < edit < close ×");
    rt.pointer_move(lb_body[0] + 40.0, lb_body[1] + 20.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    rt.pointer_move(lb_foot[0] + 20.0, lb_foot[1] + lb_foot[3] / 2.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    assert!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("lightbox-actions")).unwrap().opacity > 0.99);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Search field omits keycap hint; clicking a front-matter tag in Preview focuses search so
/// Esc clears it; Preview section and code edit buttons are keyboard-tabbable and reveal on
/// focus; Map mode has no toast-band smudge or map-edit-hint; zen mode hovers map-zoom-hud.
#[test]
fn batch_search_tag_focus_tabbable_edit_and_zen_map_chrome() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-batch-ui-fixes-{}", std::process::id()));
    let md = "---\ntags:\n  - alpha\n  - beta\n---\n\n# Heading\n\nParagraph text.\n\n```rs\nlet x = 1;\n```\n";
    let (mut rt, _) = crate::bench::open(&dir, md, crate::app::Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.set_full_keyboard_access(true);
    rt.update(|s, _| s.persist.left_open = true);
    for _ in 0..10 {
        rt.frame(DT);
    }
    // 1. Search field has no keycap hint when empty.
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("search-hint")), "search field must not render a keycap hint");

    // 2. Clicking a front-matter tag focuses search, and Esc clears search back to regular sidebar.
    let tag_r = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("fm-tag:alpha")).expect("front-matter alpha tag").rect;
    rt.pointer_move(tag_r[0] + tag_r[2] / 2.0, tag_r[1] + tag_r[3] / 2.0);
    rt.pointer_down(tag_r[0] + tag_r[2] / 2.0, tag_r[1] + tag_r[3] / 2.0);
    rt.pointer_up(tag_r[0] + tag_r[2] / 2.0, tag_r[1] + tag_r[3] / 2.0);
    for _ in 0..6 {
        rt.frame(DT);
    }
    let search_el = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("search")).expect("search input");
    assert!(search_el.focused, "clicking front-matter tag focuses the search field");
    let mut q_after_click = String::new();
    rt.update_if(|s, _| {
        q_after_click = s.query.text.clone();
        false
    });
    assert_eq!(q_after_click, "#alpha", "tag click populates #alpha");
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    for _ in 0..6 {
        rt.frame(DT);
    }
    let mut q_after_esc = String::new();
    rt.update_if(|s, _| {
        q_after_esc = s.query.text.clone();
        false
    });
    assert!(q_after_esc.is_empty(), "Esc clears search after tag click: got {q_after_esc:?}");

    // 3. Preview tabs cleanly to section headings (`preview-sec:6`) without stopping on hidden block edit buttons.
    rt.update(|s, tx| s.keys_to_note(tx));
    for _ in 0..4 {
        rt.frame(DT);
    }
    let mut hit_section = false;
    for _ in 0..24 {
        rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods::default() });
        rt.frame(DT);
        rt.frame(DT);
        let els = rt.elements();
        if let Some(f) = els.iter().find(|e| e.focused) {
            if f.key.as_deref() == Some("preview-sec:6") {
                hit_section = true;
                break;
            }
        }
    }
    assert!(hit_section, "Tab must reach Preview section stop preview-sec:6");

    // 4. Map mode: no toast-band halo around Saved toast, no map-edit-hint while inline editing.
    rt.update(|s, tx| {
        s.enter_map(tx);
        s.toast("Saved", tx);
    });
    for _ in 0..12 {
        rt.frame(DT);
    }
    let map_els = rt.elements();
    assert!(map_els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("toast")), "Saved toast renders in Map mode");
    assert!(map_els.iter().all(|e| e.exiting || e.key.as_deref() != Some("toast-band")), "Map mode omits toast-band smudge halo");
    rt.update(|s, tx| s.map_edit(tx));
    for _ in 0..6 {
        rt.frame(DT);
    }
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("map-edit-hint")), "Map inline edit shows no keyboard help toast");

    // 5. Zen mode in Map: map-zoom-hud is hidden at rest and appears on bottom-right hover.
    rt.update(|s, tx| {
        s.map_cancel(tx);
        s.toggle_focus(tx);
    });
    rt.pointer_move(200.0, 200.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    let hud_rest = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("map-zoom-hud")).expect("map-zoom-hud in zen");
    assert!(hud_rest.opacity < 0.05, "map-zoom-hud hidden at rest in zen mode: {}", hud_rest.opacity);
    rt.pointer_move(hud_rest.rect[0] + hud_rest.rect[2] / 2.0, hud_rest.rect[1] + hud_rest.rect[3] / 2.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    let hud_hover = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("map-zoom-hud")).expect("map-zoom-hud hovered in zen");
    assert!(hud_hover.opacity > 0.99, "map-zoom-hud reveals on hover in zen mode: {}", hud_hover.opacity);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Help modal uses a fixed two-column size across Source / Preview / Map, styles its mode
/// radiogroup with a neutral outer border and single selected item outline, and opens with
/// no pre-selected row.
#[test]
fn help_modal_fixed_size_neutral_tabs_and_no_default_selection() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-help-fixed-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Hello\n\nBody.\n", crate::app::Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    for _ in 0..8 {
        rt.frame(DT);
    }
    rt.update(|s, tx| s.toggle_help(tx));
    for _ in 0..10 {
        rt.frame(DT);
    }
    let mut idx = Some(99);
    rt.update_if(|s, _| {
        idx = s.help_search().and_then(|h| h.idx);
        false
    });
    assert_eq!(idx, None, "help opens with no row pre-selected");
    let card_rect = |rt: &Runtime<crate::app::App>| {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("help-card")).expect("help-card").rect
    };
    let r_source = card_rect(&rt);
    assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("help-col-1")), "Source uses 2 columns");
    // Switch to Preview and Map: card width and height stay identical.
    for (btn_key, name) in [("help-mode-preview", "Preview"), ("help-mode-map", "Map")] {
        let (x, y) = rt.find(btn_key).unwrap_or_else(|| panic!("{btn_key} present"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let r = card_rect(&rt);
        assert!(
            (r[2] - r_source[2]).abs() < 0.5 && (r[3] - r_source[3]).abs() < 0.5,
            "{name} help-card size {r:?} must match Source {r_source:?}"
        );
        assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("help-col-1")), "{name} uses 2 columns");
    }
    // Pressing Down selects the first runnable row; Up returns to None.
    rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
    for _ in 0..4 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        idx = s.help_search().and_then(|h| h.idx);
        false
    });
    assert_eq!(idx, Some(0), "Down selects first row");
    rt.key(KeyEvent { key: Key::Up, mods: Mods::default() });
    for _ in 0..4 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        idx = s.help_search().and_then(|h| h.idx);
        false
    });
    assert_eq!(idx, None, "Up from row 0 clears selection");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Help mode pills stay focused on Left/Right arrows, drop focus to `help-search` on Enter,
/// and slide horizontally; Settings tabs slide vertically; Map zoom HUD supports inline
/// percentage editing and a dedicated 100% reset button.
#[test]
fn help_enter_modal_slides_and_minizoom_edit() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-ui-polish-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Root\n\n## Alpha\n\n## Beta\n", crate::app::Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    for _ in 0..8 {
        rt.frame(DT);
    }

    let focused_key = |rt: &mut Runtime<crate::app::App>| -> Option<String> {
        let mut out = None;
        rt.update_if(|_, tx| {
            out = tx.focused().map(str::to_string);
            false
        });
        out
    };

    // 1. Help mode pills: arrows switch with horizontal slide_dir and keep focus in help-modes;
    // Enter drops focus into help-search.
    rt.update(|s, tx| s.toggle_help(tx));
    for _ in 0..10 {
        rt.frame(DT);
    }
    rt.update(|_, tx| tx.focus("help-mode-source", true));
    for _ in 0..4 {
        rt.frame(DT);
    }
    rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
    for _ in 0..6 {
        rt.frame(DT);
    }
    let mut h_state = (crate::layout::Layout::File(Mode::Source), 0u64, 0i8);
    rt.update_if(|s, _| {
        if let Some(h) = s.help_search() {
            h_state = (h.layout, h.slide_gen, h.slide_dir);
        }
        false
    });
    assert_eq!(h_state, (crate::layout::Layout::File(Mode::Edit), 1, 1), "Right arrow slides Help forward to Edit");
    assert_eq!(focused_key(&mut rt).as_deref(), Some("help-mode-edit"), "Right arrow keeps focus on mode pill");
    rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
    for _ in 0..6 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        if let Some(h) = s.help_search() {
            h_state = (h.layout, h.slide_gen, h.slide_dir);
        }
        false
    });
    assert_eq!(h_state, (crate::layout::Layout::File(Mode::Source), 2, -1), "Left arrow slides Help backward to Source");
    assert_eq!(focused_key(&mut rt).as_deref(), Some("help-mode-source"), "Left arrow keeps focus on mode pill");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    for _ in 0..6 {
        rt.frame(DT);
    }
    assert_eq!(focused_key(&mut rt).as_deref(), Some(crate::reader::HELP_SEARCH), "Enter on Help mode pill drops focus to help-search");

    // 2. Settings vertical tabs: moving down slides +1, moving up slides -1, and set-scroll stays present.
    rt.update(|s, tx| {
        s.close_layer(tx);
        s.open_settings(tx);
    });
    for _ in 0..10 {
        rt.frame(DT);
    }
    let mut set_state = (crate::app::Sec::Appearance, 0u64, 0i8);
    rt.update_if(|s, _| {
        set_state = (s.set_sec, s.set_gen, s.set_slide);
        false
    });
    assert_eq!(set_state.2, 0, "Settings opens without sliding");
    let (x, y) = rt.find("nav-Editor").expect("nav-Editor tab");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..10 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        set_state = (s.set_sec, s.set_gen, s.set_slide);
        false
    });
    assert_eq!(set_state, (crate::app::Sec::Editor, 1, 1), "switching down slides +1");
    assert!(rt.find("set-scroll").is_some(), "set-scroll remains present inside set-stage");
    let (x, y) = rt.find("nav-Appearance").expect("nav-Appearance tab");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..10 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        set_state = (s.set_sec, s.set_gen, s.set_slide);
        false
    });
    assert_eq!(set_state, (crate::app::Sec::Appearance, 2, -1), "switching up slides -1");

    // 3. Map minizoom inline percentage edit + dedicated 100% reset button.
    rt.update(|s, tx| {
        s.close_layer(tx);
        s.show_mode(Mode::Map, tx);
    });
    for _ in 0..12 {
        rt.frame(DT);
    }
    assert!(rt.find("zoom-pct").is_some(), "zoom-pct button present in map-zoom-hud");
    assert!(rt.find("zoom-reset").is_some(), "dedicated zoom-reset button present in map-zoom-hud");
    let (zx, zy) = rt.find("zoom-pct").unwrap();
    rt.pointer_move(zx, zy);
    rt.pointer_down(zx, zy);
    rt.pointer_up(zx, zy);
    for _ in 0..6 {
        rt.frame(DT);
    }
    assert_eq!(focused_key(&mut rt).as_deref(), Some(crate::map_app::ZOOM_FIELD), "clicking zoom-pct focuses inline input");
    rt.key(KeyEvent { key: Key::Text("150".into()), mods: Mods::default() });
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    for _ in 0..20 {
        rt.frame(DT);
    }
    let mut z_now = 0.0f32;
    rt.update_if(|s, _| {
        z_now = s.map_target_zoom();
        false
    });
    assert!((z_now - 1.5).abs() < 0.01, "typing 150 + Enter sets zoom to 150%, got {z_now}");
    assert_eq!(focused_key(&mut rt).as_deref(), Some(crate::focus::NOTE), "Enter returns focus to map");

    // Typing out-of-range value clamps to 400%.
    rt.update(|s, tx| s.map_zoom_edit_start(tx));
    for _ in 0..4 {
        rt.frame(DT);
    }
    rt.key(KeyEvent { key: Key::Text("999".into()), mods: Mods::default() });
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    for _ in 0..20 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        z_now = s.map_target_zoom();
        false
    });
    assert!((z_now - crate::map_app::ZOOM_MAX).abs() < 0.01, "999 clamps to 400%, got {z_now}");

    // Esc cancels without changing zoom.
    rt.update(|s, tx| s.map_zoom_edit_start(tx));
    for _ in 0..4 {
        rt.frame(DT);
    }
    rt.key(KeyEvent { key: Key::Text("50".into()), mods: Mods::default() });
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    for _ in 0..10 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        z_now = s.map_target_zoom();
        false
    });
    assert!((z_now - crate::map_app::ZOOM_MAX).abs() < 0.01, "Esc cancels without changing zoom, got {z_now}");
    assert_eq!(focused_key(&mut rt).as_deref(), Some(crate::focus::NOTE), "Esc returns focus to map");

    // Clicking dedicated zoom-reset resets to 100%.
    let (rx, ry) = rt.find("zoom-reset").expect("zoom-reset button");
    rt.pointer_move(rx, ry);
    rt.pointer_down(rx, ry);
    rt.pointer_up(rx, ry);
    for _ in 0..20 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        z_now = s.map_target_zoom();
        false
    });
    assert!((z_now - 1.0).abs() < 0.01, "zoom-reset restores 100%, got {z_now}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Canvas Esc walks operations innermost-to-outermost (Peek -> stepped-in `Enter` ->
/// format sub-minibar -> canvas Find -> non-Select tool -> selection -> docked Beside)
/// across Preview/Map/Board/Source/Edit cards without ever throwing the user out of Zen mode.
#[test]
fn canvas_esc_order_and_zen_mode_preservation() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-canvas-zen-esc-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    std::fs::write(
        root.join("Note.md"),
        "---\nkanban-plugin: board\n---\n\n# Plan\n\n## Todo\n\n- [ ] Alpha\n",
    )
    .unwrap();
    let canvas_json = r#"{
 "version": 1,
 "nodes": [
  {"id":"p","type":"file","file":"Note.md","x":40,"y":40,"width":300,"height":240,"props":{"view":"preview"}},
  {"id":"b","type":"file","file":"Note.md","x":380,"y":40,"width":300,"height":240,"props":{"view":"board"}},
  {"id":"m","type":"file","file":"Note.md","x":720,"y":40,"width":300,"height":240,"props":{"view":"map"}},
  {"id":"s","type":"file","file":"Note.md","x":40,"y":320,"width":300,"height":240,"props":{"view":"source"}}
 ],
 "edges": []
}"#;
    std::fs::write(root.join("Canvases/Board.canvas"), canvas_json).unwrap();

    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Board.canvas", tx);
        s.toggle_focus(tx);
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    assert!(rt.state.is_canvas_tab(), "Board.canvas is active");
    assert!(rt.state.focus, "Zen mode is active on canvas");
    // Zen hint on canvas advertises the Zen toggle shortcut instead of Esc.
    let hint_text = rt
        .elements()
        .into_iter()
        .find_map(|e| e.text.filter(|t| t.contains("to leave zen mode")));
    assert!(
        hint_text.as_deref().is_some_and(|t| !t.contains("Esc")),
        "Canvas Zen hint should not tell the user to press Esc: {hint_text:?}"
    );

    let send_esc = |rt: &mut Runtime<crate::app::App>| {
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
    };

    // 1. Peek on Preview, Board, and Map cards in Zen mode: 1st Esc closes Peek, stays in Zen.
    for cid in ["p", "b", "m"] {
        rt.update(|s, tx| {
            s.canvas.selected = vec![cid.to_string()];
            s.canvas_toggle_peek(tx);
        });
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert!(rt.state.canvas.peek.is_some(), "{cid}: Peek opened");
        send_esc(&mut rt);
        assert!(rt.state.canvas.peek.is_none(), "{cid}: 1st Esc closes Peek");
        assert!(rt.state.focus, "{cid}: Zen mode stays active after closing Peek");
        assert_eq!(rt.state.canvas.selected, vec![cid.to_string()], "{cid}: card remains selected");
    }

    // 2. Peek in Source mode in Zen mode after typing: 1st Esc leaves editor, 2nd Esc closes Peek, Zen stays.
    rt.update(|s, tx| {
        s.canvas.selected = vec!["s".to_string()];
        s.canvas_toggle_peek(tx);
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    rt.key(KeyEvent { key: Key::Text("!".into()), mods: Mods::default() });
    for _ in 0..3 {
        rt.frame(DT);
    }
    send_esc(&mut rt);
    assert!(rt.state.canvas.peek.is_some(), "1st Esc in Peek Source leaves editor, keeping Peek open");
    assert!(rt.state.focus, "Zen stays active after 1st Esc in Peek Source");
    send_esc(&mut rt);
    assert!(rt.state.canvas.peek.is_none(), "2nd Esc in Peek Source closes Peek (not swallowed by quiet typing)");
    assert!(rt.state.focus, "Zen stays active after 2nd Esc closing Peek Source");

    // 3. Step in (`Enter`) on Preview, Board, Map, and Source cards in Zen mode: Esc steps out, Zen stays.
    for cid in ["p", "b", "m", "s"] {
        rt.update(|s, tx| {
            s.canvas.selected = vec![cid.to_string()];
            s.canvas_step_in(tx);
        });
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert_eq!(rt.state.canvas.stepped_in.as_deref(), Some(cid), "{cid}: stepped in");
        send_esc(&mut rt);
        assert!(rt.state.canvas.stepped_in.is_none(), "{cid}: Esc steps out of card");
        assert!(rt.state.focus, "{cid}: Zen mode stays active after stepping out");
        assert_eq!(rt.state.canvas.selected, vec![cid.to_string()], "{cid}: card remains selected");
    }

    // 4. Stepped-in card with canvas Find also open: 1st Esc steps out of card BEFORE closing Find.
    rt.update(|s, tx| {
        s.canvas.find_open = true;
        s.canvas.selected = vec!["p".to_string()];
        s.canvas_step_in(tx);
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    send_esc(&mut rt);
    assert!(rt.state.canvas.stepped_in.is_none(), "1st Esc steps out of card");
    assert!(rt.state.canvas.find_open, "canvas Find stays open until next Esc");
    assert!(rt.state.focus, "Zen mode stays active");

    // 5. Open format_sub + non-Select tool + Beside + selection:
    //    format_sub -> Find -> tool -> selection -> docked Beside -> idle (Zen still active!).
    rt.update(|s, tx| {
        s.canvas.selected = vec!["p".to_string()];
        s.canvas.beside = Some(crate::canvas_app::CanvasSideView {
            node_id: "p".into(),
            file: "Note.md".into(),
            mode: Mode::Preview,
            layout: None,
        });
        s.canvas.tool = crate::canvas_app::CanvasTool::Shape("rect");
        s.canvas.format_sub = Some(crate::canvas_app::CanvasFormatSub::Color);
        tx.focus("canvas-fmt-sub-color", true);
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    send_esc(&mut rt);
    assert!(rt.state.canvas.format_sub.is_none(), "Esc from canvas-fmt-* closes format_sub first");
    assert!(rt.state.canvas.find_open && rt.state.focus);
    send_esc(&mut rt);
    assert!(!rt.state.canvas.find_open, "next Esc closes canvas Find");
    assert_eq!(rt.state.canvas.tool, crate::canvas_app::CanvasTool::Shape("rect"));
    send_esc(&mut rt);
    assert_eq!(rt.state.canvas.tool, crate::canvas_app::CanvasTool::Select, "next Esc resets tool to Select");
    assert_eq!(rt.state.canvas.selected, vec!["p".to_string()]);
    send_esc(&mut rt);
    assert!(rt.state.canvas.selected.is_empty(), "next Esc clears selection before closing docked Beside");
    assert!(rt.state.canvas.beside.is_some());
    send_esc(&mut rt);
    assert!(rt.state.canvas.beside.is_none(), "next Esc closes docked Beside");
    assert!(rt.state.focus, "Zen stays active after closing Beside");

    // 6. Extra Esc presses on idle canvas in Zen mode never throw the user out of Zen mode.
    send_esc(&mut rt);
    send_esc(&mut rt);
    assert!(rt.state.focus, "Esc on idle canvas never exits Zen mode");

    // 7. `.` and `z` toggle Zen mode cleanly on canvas, and `Ctrl+B` / `b` toggle the sidebar
    //    (both from canvas-stage and from a focused sidebar stop).
    rt.key(KeyEvent { key: Key::Text(".".into()), mods: Mods::default() });
    for _ in 0..4 {
        rt.frame(DT);
    }
    assert!(!rt.state.focus, "`.` leaves Zen mode on canvas");
    rt.key(KeyEvent { key: Key::Text("z".into()), mods: Mods::default() });
    for _ in 0..4 {
        rt.frame(DT);
    }
    assert!(rt.state.focus, "`z` enters Zen mode on canvas");
    rt.key(KeyEvent { key: Key::Text("z".into()), mods: Mods::default() });
    for _ in 0..4 {
        rt.frame(DT);
    }
    assert!(!rt.state.focus, "`z` leaves Zen mode on canvas");

    let left_before = rt.state.persist.left_open;
    rt.key(KeyEvent { key: Key::Command('b'), mods: Mods { ctrl: true, ..Default::default() } });
    for _ in 0..4 {
        rt.frame(DT);
    }
    assert_eq!(rt.state.persist.left_open, !left_before, "Ctrl+B toggles sidebar on canvas");
    rt.update(|_, tx| tx.focus("canvas:Canvases|Board.canvas", true));
    for _ in 0..2 {
        rt.frame(DT);
    }
    rt.key(KeyEvent { key: Key::Command('b'), mods: Mods { ctrl: true, ..Default::default() } });
    for _ in 0..4 {
        rt.frame(DT);
    }
    assert_eq!(rt.state.persist.left_open, left_before, "Ctrl+B toggles sidebar from sidebar stop on canvas");
    rt.update(|s, tx| s.keys_to_note(tx));
    rt.key(KeyEvent { key: Key::Text("b".into()), mods: Mods::default() });
    for _ in 0..4 {
        rt.frame(DT);
    }
    assert_eq!(rt.state.persist.left_open, !left_before, "`b` toggles sidebar on canvas");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `Ctrl+=`/`Ctrl++`/`Ctrl+-`/`Ctrl+0` zoom the canvas camera when on canvas, zoom only the
/// stepped-in element when inside a card (Preview, Source, Map), and preserve per-element zoom
/// levels after returning to the canvas, zooming the canvas, and reloading `.canvas` from disk.
#[test]
fn canvas_zoom_keys_and_per_element_zoom_persistence() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-canvas-elem-zoom-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    std::fs::write(
        root.join("Note.md"),
        "# Plan\n\n## Alpha\n\n- One\n- Two\n\n## Beta\n\n- Three\n",
    )
    .unwrap();
    let canvas_json = r#"{
 "version": 1,
 "nodes": [
  {"id":"p1","type":"file","file":"Note.md","x":40,"y":40,"width":300,"height":240,"props":{"view":"preview"}},
  {"id":"p2","type":"file","file":"Note.md","x":380,"y":40,"width":300,"height":240,"props":{"view":"preview"}},
  {"id":"m1","type":"file","file":"Note.md","x":720,"y":40,"width":340,"height":260,"props":{"view":"map"}},
  {"id":"s1","type":"file","file":"Note.md","x":40,"y":320,"width":300,"height":240,"props":{"view":"source"}}
 ],
 "edges": []
}"#;
    std::fs::write(root.join("Canvases/Zoom.canvas"), canvas_json).unwrap();
    let root_reopen = root.clone();
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Zoom.canvas", tx);
    });
    for _ in 0..8 {
        rt.frame(DT);
    }

    let ctrl_key = |rt: &mut Runtime<crate::app::App>, c: char, shift: bool| {
        rt.key(KeyEvent {
            key: Key::Command(c),
            mods: Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), shift, ..Default::default() },
        });
        for _ in 0..4 {
            rt.frame(DT);
        }
    };
    let send_esc = |rt: &mut Runtime<crate::app::App>| {
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
    };

    let global_size_0 = rt.state.settings().size;

    // 1. On canvas (not inside any element), Ctrl+=, Ctrl++, Ctrl+-, Ctrl+0 zoom the CANVAS.
    ctrl_key(&mut rt, '0', false);
    let z0 = rt.state.canvas_camera().zoom;
    assert!((z0 - 1.0).abs() < 0.01, "Ctrl+0 resets canvas zoom to 1.0: {z0}");
    ctrl_key(&mut rt, '=', false);
    let z1 = rt.state.canvas_camera().zoom;
    assert!(z1 > 1.15, "Ctrl+= zooms canvas in: {z1}");
    ctrl_key(&mut rt, '+', true);
    let z2 = rt.state.canvas_camera().zoom;
    assert!(z2 > z1 + 0.1, "Ctrl++ zooms canvas further in: {z2}");
    ctrl_key(&mut rt, '-', false);
    let z3 = rt.state.canvas_camera().zoom;
    assert!(z3 < z2 - 0.1, "Ctrl+- zooms canvas out: {z3}");
    ctrl_key(&mut rt, '0', false);
    assert!((rt.state.canvas_camera().zoom - 1.0).abs() < 0.01, "Ctrl+0 resets canvas back to 1.0");
    assert_eq!(rt.state.settings().size, global_size_0, "global text size unchanged");

    // 2. Step into Preview card `p1`: Ctrl+= zooms ONLY `p1`, not canvas, not `p2`, not global size.
    rt.update(|s, tx| {
        s.canvas.selected = vec!["p1".into()];
        s.canvas_step_in(tx);
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    ctrl_key(&mut rt, '=', false);
    ctrl_key(&mut rt, '=', false);
    let p1_z = rt.state.view_slots.get(&crate::note_view::ViewId::Card("p1".into())).and_then(|sl| sl.reader.text_zoom);
    let p2_z = rt.state.view_slots.get(&crate::note_view::ViewId::Card("p2".into())).and_then(|sl| sl.reader.text_zoom);
    assert!(p1_z.is_some_and(|z| z > 1.25), "p1 text zoom increased: {p1_z:?}");
    assert!(p2_z.is_none(), "sibling card p2 zoom untouched: {p2_z:?}");
    assert!((rt.state.canvas_camera().zoom - 1.0).abs() < 0.01, "canvas zoom stayed 1.0 while zooming inside p1");
    assert_eq!(rt.state.settings().size, global_size_0, "global text size stayed unchanged");

    // Mouse magnify (pinch / Ctrl+wheel) inside stepped-in `p1` zooms `p1`, not canvas.
    let ([px, py, pw, ph], _) = rt.presented("cv:p1:note-keys").expect("p1 note-keys");
    let p1_before_mag = p1_z.unwrap();
    rt.magnify_event(rune::MagnifyEvent::new(0.15).at(px + pw * 0.5, py + ph * 0.5));
    for _ in 0..4 {
        rt.frame(DT);
    }
    let p1_after_mag = rt.state.view_slots.get(&crate::note_view::ViewId::Card("p1".into())).and_then(|sl| sl.reader.text_zoom).unwrap();
    assert!(p1_after_mag > p1_before_mag, "pinch inside p1 zoomed p1: {p1_before_mag} -> {p1_after_mag}");
    assert!((rt.state.canvas_camera().zoom - 1.0).abs() < 0.01, "pinch inside p1 did not zoom canvas");

    // Step back out to canvas and zoom canvas: `p1` retains its per-element zoom.
    send_esc(&mut rt);
    assert!(rt.state.canvas.stepped_in.is_none());
    ctrl_key(&mut rt, '-', false);
    assert!(rt.state.canvas_camera().zoom < 0.9, "Ctrl+- back on canvas zooms canvas out");
    assert_eq!(
        rt.state.view_slots.get(&crate::note_view::ViewId::Card("p1".into())).and_then(|sl| sl.reader.text_zoom),
        Some(p1_after_mag),
        "p1 keeps its zoom level after returning to canvas and zooming canvas"
    );
    ctrl_key(&mut rt, '0', false);

    // 3. Step into Source card `s1`: Ctrl+= zooms ONLY `s1` and persists after Esc.
    rt.update(|s, tx| {
        s.canvas.selected = vec!["s1".into()];
        s.canvas_step_in(tx);
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    ctrl_key(&mut rt, '=', false);
    let s1_z = rt.state.view_slots.get(&crate::note_view::ViewId::Card("s1".into())).and_then(|sl| sl.reader.text_zoom);
    assert!(s1_z.is_some_and(|z| z > 1.1), "s1 source card zoomed: {s1_z:?}");
    send_esc(&mut rt);
    assert_eq!(
        rt.state.view_slots.get(&crate::note_view::ViewId::Card("s1".into())).and_then(|sl| sl.reader.text_zoom),
        s1_z,
        "s1 keeps its zoom level after Esc"
    );

    // 4. Step into Map card `m1`: zoom inside `m1`, return to canvas, zoom canvas -> `m1` keeps its zoom.
    rt.update(|s, tx| {
        s.canvas.selected = vec!["m1".into()];
        s.canvas_step_in(tx);
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    let m1_z0 = rt
        .state
        .view_slots
        .get(&crate::note_view::ViewId::Card("m1".into()))
        .and_then(|sl| sl.map.views.get("Note.md"))
        .map(|v| v.zoom)
        .unwrap_or(1.0);
    ctrl_key(&mut rt, '=', false);
    ctrl_key(&mut rt, '=', false);
    for _ in 0..20 {
        rt.frame(DT);
    }
    let m1_z1 = rt
        .state
        .view_slots
        .get(&crate::note_view::ViewId::Card("m1".into()))
        .and_then(|sl| sl.map.views.get("Note.md"))
        .map(|v| v.zoom)
        .unwrap();
    assert!(m1_z1 > m1_z0 * 1.3, "Ctrl+= inside Map card zoomed m1: {m1_z0} -> {m1_z1}");
    assert!((rt.state.canvas_camera().zoom - 1.0).abs() < 0.01, "canvas stayed at 1.0 while zooming m1");

    send_esc(&mut rt);
    ctrl_key(&mut rt, '-', false);
    ctrl_key(&mut rt, '=', false);
    for _ in 0..10 {
        rt.frame(DT);
    }
    let m1_z_after_canvas_zoom = rt
        .state
        .view_slots
        .get(&crate::note_view::ViewId::Card("m1".into()))
        .and_then(|sl| sl.map.views.get("Note.md"))
        .map(|v| v.zoom)
        .unwrap();
    assert!(
        (m1_z_after_canvas_zoom - m1_z1).abs() < 0.02,
        "m1 kept its zoom after stepping out and zooming canvas: {m1_z1} vs {m1_z_after_canvas_zoom}"
    );

    // 5. Saved `viewZoom` in `.canvas` doc survives clearing live slots and reopening the canvas.
    let saved_p1 = rt.state.canvas_card_saved_view_camera("p1").map(|(z, _)| z);
    let saved_m1 = rt.state.canvas_card_saved_view_camera("m1").map(|(z, _)| z);
    assert!(saved_p1.is_some_and(|z| (z - p1_after_mag).abs() < 0.02), "p1 viewZoom saved on node: {saved_p1:?}");
    assert!(saved_m1.is_some_and(|z| (z - m1_z1).abs() < 0.03), "m1 viewZoom saved on node: {saved_m1:?}");

    rt.update(move |s, tx| {
        s.view_slots.clear();
        s.open_canvas("Canvases/Zoom.canvas", tx);
        let _ = &root_reopen;
    });
    for _ in 0..10 {
        rt.frame(DT);
    }
    assert_eq!(
        rt.state.view_slots.get(&crate::note_view::ViewId::Card("p1".into())).and_then(|sl| sl.reader.text_zoom),
        saved_p1,
        "p1 zoom restored on canvas reopen"
    );
    let m1_reopened = rt
        .state
        .view_slots
        .get(&crate::note_view::ViewId::Card("m1".into()))
        .and_then(|sl| sl.map.views.get("Note.md"))
        .map(|v| v.zoom);
    assert!(
        m1_reopened.is_some_and(|z| (z - m1_z1).abs() < 0.03),
        "m1 zoom restored on canvas reopen: {m1_reopened:?} vs {m1_z1}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Pressing `p` while stepped into a Board, Map, or Preview canvas card pulls the selected card,
/// map branch, or preview selection/picker onto the canvas; in a Source card `p` types normally.
#[test]
fn canvas_stepped_in_p_pulls_onto_canvas() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-canvas-pull-p-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    std::fs::write(
        root.join("Plan.md"),
        "---\nkanban-plugin: board\n---\n\n# Plan\n\n## Todo\n\n- [ ] Ship pull shortcut\n\n## Done\n\n- [x] Earlier item\n",
    )
    .unwrap();
    let canvas_json = r#"{
 "version": 1,
 "nodes": [
  {"id":"b1","type":"file","file":"Plan.md","x":40,"y":40,"width":360,"height":260,"props":{"view":"board"}},
  {"id":"m1","type":"file","file":"Plan.md","x":440,"y":40,"width":360,"height":260,"props":{"view":"map"}},
  {"id":"p1","type":"file","file":"Plan.md","x":40,"y":340,"width":360,"height":260,"props":{"view":"preview"}},
  {"id":"s1","type":"file","file":"Plan.md","x":440,"y":340,"width":360,"height":260,"props":{"view":"source"}}
 ],
 "edges": []
}"#;
    std::fs::write(root.join("Canvases/Pull.canvas"), canvas_json).unwrap();
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Pull.canvas", tx);
    });
    for _ in 0..8 {
        rt.frame(DT);
    }

    let key = |rt: &mut Runtime<crate::app::App>, k: Key| {
        rt.key(KeyEvent { key: k, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
    };

    // 1. Board card: step in, Down to task card, press `p` -> pulls lifted block card onto canvas.
    rt.update(|s, tx| {
        s.canvas.selected = vec!["b1".into()];
        s.canvas_step_in(tx);
    });
    for _ in 0..6 {
        rt.frame(DT);
    }
    key(&mut rt, Key::Down);
    let nodes_before = rt.state.canvas.doc.as_ref().unwrap().nodes.len();
    key(&mut rt, Key::Text("p".into()));
    let doc = rt.state.canvas.doc.as_ref().unwrap();
    assert_eq!(doc.nodes.len(), nodes_before + 1, "p inside Board card pulls a lifted card onto canvas");
    assert!(doc.nodes.last().unwrap().blocks().is_some(), "pulled Board card has props.blocks");
    assert!(rt.state.canvas.stepped_in.is_none(), "pull steps back out onto the newly created card");

    // 2. Map card: step in, Right to child branch, press `p` -> pulls live branch-only Map card.
    rt.update(|s, tx| {
        s.canvas.selected = vec!["m1".into()];
        s.canvas_step_in(tx);
    });
    for _ in 0..6 {
        rt.frame(DT);
    }
    key(&mut rt, Key::Right);
    let nodes_before_map = rt.state.canvas.doc.as_ref().unwrap().nodes.len();
    key(&mut rt, Key::Text("p".into()));
    let doc = rt.state.canvas.doc.as_ref().unwrap();
    assert_eq!(doc.nodes.len(), nodes_before_map + 1, "p inside Map card pulls branch onto canvas");
    let pulled_map = doc.nodes.last().unwrap();
    assert_eq!(pulled_map.prop_str("view"), Some("map"), "pulled Map branch is a live Map card");
    assert!(pulled_map.blocks().is_some(), "pulled Map branch stores block ref");

    // 3. Preview card with no selection: step in, press `p` -> opens the lift picker menu.
    rt.update(|s, tx| {
        s.canvas.selected = vec!["p1".into()];
        s.canvas_step_in(tx);
    });
    for _ in 0..6 {
        rt.frame(DT);
    }
    key(&mut rt, Key::Text("p".into()));
    assert!(
        rt.state.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::CanvasLiftPicker(_))),
        "p inside Preview card without text selection opens the lift picker"
    );
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Escape);

    // 4. Source card: step in, press `p` -> types "p" into the note, does not pull a card.
    rt.update(|s, tx| {
        s.canvas.selected = vec!["s1".into()];
        s.canvas_step_in(tx);
    });
    for _ in 0..6 {
        rt.frame(DT);
    }
    let nodes_before_src = rt.state.canvas.doc.as_ref().unwrap().nodes.len();
    key(&mut rt, Key::Text("p".into()));
    assert_eq!(rt.state.canvas.doc.as_ref().unwrap().nodes.len(), nodes_before_src, "p in Source does not pull");
    assert!(
        rt.state.note_text_for("Plan.md").ends_with('p'),
        "p in Source card types 'p' into the note"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Excalidraw-style canvas objects (stickies, textboxes, shapes, ink) default to bundled
/// Excalifont at 20 px (`S=16, M=20, L=28, XL=36`), scale font size and ink points
/// proportionally on corner resize, and render RoughJS hand-drawn shapes cleanly.
#[test]
fn canvas_excalidraw_font_defaults_resize_zoom_and_rough_shapes() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-excali-resize-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    let canvas_json = r#"{
 "version": 1,
 "nodes": [
  {"id":"st1","type":"text","x":40,"y":40,"width":210,"height":156,"props":{"sticky":true,"color":"sand","text":"Sticky idea"}},
  {"id":"tx1","type":"text","x":300,"y":40,"width":260,"height":140,"props":{"text":"Standalone text"}},
  {"id":"sh1","type":"shape","x":40,"y":240,"width":180,"height":110,"props":{"shape":"rect","color":"sky","text":"Box"}},
  {"id":"el1","type":"shape","x":260,"y":240,"width":180,"height":110,"props":{"shape":"ellipse","color":"sage","text":"Oval"}},
  {"id":"dm1","type":"shape","x":480,"y":240,"width":160,"height":120,"props":{"shape":"diamond","color":"blush","text":"Choice"}},
  {"id":"ln1","type":"shape","x":40,"y":390,"width":200,"height":36,"props":{"shape":"line"}},
  {"id":"ik1","type":"ink","x":300,"y":390,"width":120,"height":60,"props":{"points":[[0,0],[60,30],[120,60]]}},
  {"id":"f1","type":"file","file":"note.md","x":680,"y":40,"width":260,"height":180,"props":{"view":"preview"}}
 ],
 "edges": [
  {"id":"e1","from":"sh1","to":"el1","label":"flows"}
 ]
}"#;
    std::fs::write(root.join("Canvases/Excali.canvas"), canvas_json).unwrap();
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Excali.canvas", tx);
        s.settings_mut().canvas_sketchy = true;
    });
    for _ in 0..8 {
        rt.frame(DT);
    }

    // 1. Default font & Excalidraw font sizes: Excalifont (Hand) @ 20px for stickies, textboxes, shapes.
    assert_eq!(crate::canvas_app::CanvasFontSize::Sm.px(), 16.0);
    assert_eq!(crate::canvas_app::CanvasFontSize::Md.px(), 20.0);
    assert_eq!(crate::canvas_app::CanvasFontSize::Lg.px(), 28.0);
    assert_eq!(crate::canvas_app::CanvasFontSize::Xl.px(), 36.0);
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        for id in ["st1", "tx1", "sh1"] {
            let n = doc.nodes.iter().find(|n| n.id == id).unwrap();
            let st = crate::canvas_app::CanvasNodeStyle::from_node(n);
            assert_eq!(st.font, crate::canvas_app::CanvasFont::Hand, "{id} defaults to Excalifont");
            assert_eq!(st.font_size_px, 20.0, "{id} defaults to 20px");
        }
        let f1 = doc.nodes.iter().find(|n| n.id == "f1").unwrap();
        let fst = crate::canvas_app::CanvasNodeStyle::from_node(f1);
        assert_eq!(fst.font, crate::canvas_app::CanvasFont::Sans, "file note card keeps default Sans");
        assert!(!fst.font_explicit && !fst.size_explicit);
    }

    // 2. Corner-resizing a sticky note doubles its box -> font scales proportionally (~40px).
    rt.update(|s, _| s.canvas.selected = vec!["st1".into()]);
    for _ in 0..4 {
        rt.frame(DT);
    }
    let ([hx, hy, hw, hh], _) = rt.presented("canvas-resize-st1-se").expect("st1 SE handle");
    let (sx, sy) = (hx + hw * 0.5, hy + hh * 0.5);
    let cam_z = rt.state.canvas_camera().zoom;
    rt.pointer_move(sx, sy);
    rt.pointer_down(sx, sy);
    rt.pointer_move(sx + 210.0 * cam_z, sy + 156.0 * cam_z);
    rt.pointer_up(sx + 210.0 * cam_z, sy + 156.0 * cam_z);
    for _ in 0..4 {
        rt.frame(DT);
    }
    let st1_px = {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == "st1").unwrap();
        crate::canvas_app::CanvasNodeStyle::from_node(n).font_size_px
    };
    assert!(st1_px > 34.0 && st1_px < 46.0, "doubling sticky note scales font from 20px to ~40px, got {st1_px}");

    // 3. Corner-resizing a textbox grows its font; selecting preset Sm resets fontSizePx to 16px.
    rt.update(|s, _| s.canvas.selected = vec!["tx1".into()]);
    for _ in 0..4 {
        rt.frame(DT);
    }
    let ([hx, hy, hw, hh], _) = rt.presented("canvas-resize-tx1-se").expect("tx1 SE handle");
    let (sx, sy) = (hx + hw * 0.5, hy + hh * 0.5);
    rt.pointer_move(sx, sy);
    rt.pointer_down(sx, sy);
    rt.pointer_move(sx + 130.0 * cam_z, sy + 70.0 * cam_z);
    rt.pointer_up(sx + 130.0 * cam_z, sy + 70.0 * cam_z);
    for _ in 0..4 {
        rt.frame(DT);
    }
    let tx1_px = {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == "tx1").unwrap();
        crate::canvas_app::CanvasNodeStyle::from_node(n).font_size_px
    };
    assert!(tx1_px > 26.0, "enlarging textbox scales font proportionally: {tx1_px}");
    rt.update(|s, _| s.canvas_format_selected_font_size(crate::canvas_app::CanvasFontSize::Sm));
    for _ in 0..4 {
        rt.frame(DT);
    }
    let tx1_reset_px = {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == "tx1").unwrap();
        assert!(n.prop_f64("fontSizePx").is_none(), "preset size clears custom fontSizePx");
        crate::canvas_app::CanvasNodeStyle::from_node(n).font_size_px
    };
    assert_eq!(tx1_reset_px, 16.0);

    // 4. Corner-resizing an ink stroke scales its point coordinates.
    rt.update(|s, _| s.canvas.selected = vec!["ik1".into()]);
    for _ in 0..4 {
        rt.frame(DT);
    }
    let ([hx, hy, hw, hh], _) = rt.presented("canvas-resize-ik1-se").expect("ik1 SE handle");
    let (sx, sy) = (hx + hw * 0.5, hy + hh * 0.5);
    rt.pointer_move(sx, sy);
    rt.pointer_down(sx, sy);
    rt.pointer_move(sx + 120.0 * cam_z, sy + 60.0 * cam_z);
    rt.pointer_up(sx + 120.0 * cam_z, sy + 60.0 * cam_z);
    for _ in 0..4 {
        rt.frame(DT);
    }
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let ik = doc.nodes.iter().find(|n| n.id == "ik1").unwrap();
        let last_pt = ik.props.get("points").unwrap().as_array().unwrap().last().unwrap().as_array().unwrap();
        let lx = last_pt[0].as_f64().unwrap();
        let ly = last_pt[1].as_f64().unwrap();
        assert!(lx > 200.0 && ly > 100.0, "ink points scaled with resized box: ({lx}, {ly})");
    }

    // 5. Resizing a Markdown file note card does NOT inject fontSizePx.
    rt.update(|s, _| s.canvas.selected = vec!["f1".into()]);
    for _ in 0..4 {
        rt.frame(DT);
    }
    let ([hx, hy, hw, hh], _) = rt.presented("canvas-resize-f1-se").expect("f1 SE handle");
    let (sx, sy) = (hx + hw * 0.5, hy + hh * 0.5);
    rt.pointer_move(sx, sy);
    rt.pointer_down(sx, sy);
    rt.pointer_move(sx + 100.0 * cam_z, sy + 80.0 * cam_z);
    rt.pointer_up(sx + 100.0 * cam_z, sy + 80.0 * cam_z);
    for _ in 0..4 {
        rt.frame(DT);
    }
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let f1 = doc.nodes.iter().find(|n| n.id == "f1").unwrap();
        assert!(f1.prop_f64("fontSizePx").is_none(), "file note card reflows without fontSizePx");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

/// On canvas: Arrows navigate objects, Shift+Arrows extend ordered selection (with step-back)
/// for group & path operations, and Alt+Arrows move/nudge selected objects.
#[test]
fn canvas_arrow_navigate_shift_select_and_alt_move() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-canvas-arrows-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    let canvas_json = r#"{
 "version": 1,
 "nodes": [
  {"id":"a","type":"text","x":80,"y":80,"width":160,"height":80,"props":{"text":"A"}},
  {"id":"b","type":"text","x":340,"y":80,"width":160,"height":80,"props":{"text":"B"}},
  {"id":"c","type":"text","x":600,"y":80,"width":160,"height":80,"props":{"text":"C"}}
 ],
 "edges": []
}"#;
    std::fs::write(root.join("Canvases/Arrows.canvas"), canvas_json).unwrap();
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Arrows.canvas", tx);
        s.canvas.selected = vec!["a".into()];
    });
    for _ in 0..6 {
        rt.frame(DT);
    }

    let send = |rt: &mut Runtime<crate::app::App>, k: Key, mods: Mods| {
        rt.key(KeyEvent { key: k, mods });
        for _ in 0..4 {
            rt.frame(DT);
        }
    };
    let plain = Mods::default();
    let shift = Mods { shift: true, ..Default::default() };
    let alt = Mods { alt: true, ..Default::default() };

    // 1. Plain arrows navigate single selection.
    send(&mut rt, Key::Right, plain);
    assert_eq!(rt.state.canvas.selected, vec!["b"]);
    send(&mut rt, Key::Left, plain);
    assert_eq!(rt.state.canvas.selected, vec!["a"]);

    // 2. Shift+Arrows extend selection in order (`a -> b -> c`), and reversing steps back (`a -> b`).
    send(&mut rt, Key::Right, shift);
    assert_eq!(rt.state.canvas.selected, vec!["a", "b"]);
    send(&mut rt, Key::Right, shift);
    assert_eq!(rt.state.canvas.selected, vec!["a", "b", "c"]);
    send(&mut rt, Key::Left, shift);
    assert_eq!(rt.state.canvas.selected, vec!["a", "b"]);

    // 3. Alt+Arrows move every selected object by 24 pt.
    let (ax0, bx0) = {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        (
            doc.nodes.iter().find(|n| n.id == "a").unwrap().x,
            doc.nodes.iter().find(|n| n.id == "b").unwrap().x,
        )
    };
    send(&mut rt, Key::Right, alt);
    let (ax1, bx1) = {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        (
            doc.nodes.iter().find(|n| n.id == "a").unwrap().x,
            doc.nodes.iter().find(|n| n.id == "b").unwrap().x,
        )
    };
    assert_eq!((ax1 - ax0, bx1 - bx0), (24.0, 24.0), "Alt+Right moves selected objects by 24 pt");

    // 4. Make path connects the Shift+Arrow selection in exact order (`a -> b`).
    rt.update(|s, tx| s.canvas_path_selected(tx));
    for _ in 0..4 {
        rt.frame(DT);
    }
    let edges = &rt.state.canvas.doc.as_ref().unwrap().edges;
    assert_eq!(edges.len(), 1);
    assert_eq!((edges[0].from.as_str(), edges[0].to.as_str()), ("a", "b"));

    // 5. Autofit mode toggle in canvas mode-specific toolbar: moving with Arrows automatically
    //    fits and centers each navigated shape in the canvas viewport.
    assert!(rt.presented("canvas-autofit").is_some(), "canvas-autofit toggle sits in toolbar");
    rt.update(|s, tx| {
        s.canvas.selected = vec!["a".into()];
        s.canvas_toggle_autofit(tx);
    });
    for _ in 0..24 {
        rt.frame(DT);
    }
    assert!(rt.state.canvas.autofit, "autofit mode enabled");
    let [sx0, sy0, sx1, sy1] = rt.state.canvas_safe_viewport();
    let check_centered = |rt: &Runtime<crate::app::App>, id: &str| {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == id).unwrap();
        let cam = rt.state.canvas_camera();
        let sx = cam.pan[0] + (n.x + n.width * 0.5) as f32 * cam.zoom;
        let sy = cam.pan[1] + (n.y + n.height * 0.5) as f32 * cam.zoom;
        let exp_x = (sx0 + sx1) * 0.5;
        let exp_y = (sy0 + sy1) * 0.5;
        assert!(
            (sx - exp_x).abs() < 4.0 && (sy - exp_y).abs() < 4.0,
            "{id} should be centered in safe viewport ({exp_x}, {exp_y}), got ({sx}, {sy})"
        );
        assert!(cam.zoom > 1.2, "{id} should be zoomed to fit cleanly: {}", cam.zoom);
    };
    check_centered(&rt, "a");

    send(&mut rt, Key::Right, plain);
    for _ in 0..24 {
        rt.frame(DT);
    }
    assert_eq!(rt.state.canvas.selected, vec!["b"]);
    check_centered(&rt, "b");

    send(&mut rt, Key::Right, plain);
    for _ in 0..24 {
        rt.frame(DT);
    }
    assert_eq!(rt.state.canvas.selected, vec!["c"]);
    check_centered(&rt, "c");

    // Canvas bottom toolbar shares the exact 40 pt primary toolbar component (`TITLEBAR_H`) and
    // 28 × 28 `IconButtonSize::Md` targets as the Edit/Source formatting bar.
    let (tb, _) = rt.presented("canvas-toolbar").expect("canvas-toolbar mounted");
    let (btn, _) = rt.presented("canvas-tool-select").expect("canvas-tool-select mounted");
    assert!(
        (tb[3] - crate::ui::tokens::size::TITLEBAR_H).abs() < 0.5,
        "canvas-toolbar height should match TITLEBAR_H (40 pt), got {:?}",
        tb
    );
    assert!(
        (btn[2] - crate::ui::tokens::size::CONTROL_PANEL).abs() < 0.5
            && (btn[3] - crate::ui::tokens::size::CONTROL_PANEL).abs() < 0.5,
        "canvas-toolbar buttons should be 28×28 Md icon buttons, got {:?}",
        btn
    );
    assert!(
        (crate::ui::components::toolbar_bar_w(13, 4) - crate::ui::editor::TOOLBAR_W).abs() < 0.5,
        "shared toolbar_bar_w(13, 4) should match editor TOOLBAR_W"
    );

    // Topbar minimap toggle hides and restores `canvas-overview`.
    let ([mx, my, mw, mh], _) = rt
        .presented("canvas-minimap-toggle")
        .expect("canvas-minimap-toggle sits in topbar");
    assert!(rt.presented("canvas-overview").is_some(), "canvas-overview is visible by default");
    let click_minimap = |rt: &mut Runtime<crate::app::App>| {
        let cx = mx + mw * 0.5;
        let cy = my + mh * 0.5;
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        for _ in 0..24 {
            rt.frame(DT);
        }
    };
    click_minimap(&mut rt);
    assert!(!rt.state.canvas.show_minimap);
    assert!(rt.presented("canvas-overview").is_none(), "canvas-overview hidden after toggle");
    click_minimap(&mut rt);
    assert!(rt.state.canvas.show_minimap);
    assert!(rt.presented("canvas-overview").is_some(), "canvas-overview restored after toggle");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn canvas_no_lod_placeholder_and_step_in_auto_zoom_restores() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-canvas-nolod-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    std::fs::write(root.join("Note.md"), "# Note\n\nBody copy.\n").unwrap();
    let canvas_json = r#"{
  "version": 1,
  "nodes": [
    {"id":"n1","type":"file","file":"Note.md","x":100,"y":100,"width":360,"height":240,"props":{"view":"preview"}},
    {"id":"t1","type":"text","text":"Sticky text","x":560,"y":100,"width":220,"height":220,"props":{"style":"sticky","color":"sand"}},
    {"id":"w1","type":"file","file":"Note.md","x":100,"y":460,"width":1100,"height":760,"props":{"view":"preview"}}
  ],
  "edges": []
}"#;
    std::fs::write(root.join("Canvases/Zoom.canvas"), canvas_json).unwrap();
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Zoom.canvas", tx);
    });
    for _ in 0..16 {
        rt.frame(DT);
    }

    // Zoom way out to 20% (below the former 35% LOD threshold): cards stay live (no canvas-lod).
    let low_cam = crate::canvas_app::CanvasCamera { pan: [240.0, 220.0], zoom: 0.20, fitted: true };
    rt.update(|s, _| s.set_canvas_camera(low_cam));
    for _ in 0..8 {
        rt.frame(DT);
    }
    assert!(rt.presented("canvas-lod:n1").is_none(), "file card must not swap to LOD box at 20% zoom");
    assert!(rt.presented("cv:n1:note-keys").is_some(), "live preview card stays mounted at 20% zoom");

    let plain = Mods::default();
    let send = |rt: &mut Runtime<crate::app::App>, key: Key| {
        rt.key(KeyEvent { key, mods: plain });
        for _ in 0..24 {
            rt.frame(DT);
        }
    };

    // 1. Stepping into illegible file card at 20% zoom glides in to normal readable size (~1.0),
    //    and Esc restores the exact previous 20% camera.
    rt.update(|s, _| s.canvas.selected = vec!["n1".into()]);
    rt.frame(DT);
    send(&mut rt, Key::Enter);
    assert_eq!(rt.state.canvas.stepped_in.as_deref(), Some("n1"));
    let in_cam = rt.state.canvas_camera();
    assert!(in_cam.zoom >= 0.85, "stepping into illegible file card should zoom in to readable size, got {}", in_cam.zoom);
    send(&mut rt, Key::Escape);
    assert!(rt.state.canvas.stepped_in.is_none());
    let back_cam = rt.state.canvas_camera();
    assert!(
        (back_cam.zoom - low_cam.zoom).abs() < 0.02
            && (back_cam.pan[0] - low_cam.pan[0]).abs() < 2.0
            && (back_cam.pan[1] - low_cam.pan[1]).abs() < 2.0,
        "Esc should restore prior zoomed-out camera {low_cam:?}, got {back_cam:?}"
    );

    // 2. Stepping into illegible sticky note at 20% zoom also glides in to normal size and restores on Esc.
    rt.update(|s, _| s.canvas.selected = vec!["t1".into()]);
    rt.frame(DT);
    send(&mut rt, Key::Enter);
    assert!(rt.state.canvas.editing_text.as_ref().is_some_and(|(id, ..)| id == "t1"));
    let sticky_in = rt.state.canvas_camera();
    assert!(sticky_in.zoom >= 0.85, "stepping into illegible sticky should zoom in, got {}", sticky_in.zoom);
    send(&mut rt, Key::Escape);
    assert!(rt.state.canvas.editing_text.is_none());
    let sticky_back = rt.state.canvas_camera();
    assert!(
        (sticky_back.zoom - low_cam.zoom).abs() < 0.02,
        "Esc from sticky edit should restore prior zoom {}, got {}",
        low_cam.zoom,
        sticky_back.zoom
    );

    // 3. Stepping into an already-legible card at 100% zoom does not alter the camera.
    let normal_cam = crate::canvas_app::CanvasCamera { pan: [120.0, 90.0], zoom: 1.0, fitted: true };
    rt.update(|s, _| {
        s.set_canvas_camera(normal_cam);
        s.canvas.selected = vec!["n1".into()];
    });
    rt.frame(DT);
    send(&mut rt, Key::Enter);
    let stayed = rt.state.canvas_camera();
    assert!(
        (stayed.zoom - 1.0).abs() < 0.01 && (stayed.pan[0] - 120.0).abs() < 1.0,
        "stepping into already-legible card must not move camera: {stayed:?}"
    );
    assert!(rt.state.canvas.step_in_return_cam.is_none());

    // 4. Stepping into a large card with open sidebar + topbar + bottom toolbar fits strictly
    //    inside the unobstructed stage area (never covered by sidebar, topbar, or bottom toolbar).
    rt.update(|s, _| {
        s.persist.left_open = true;
        s.focus = false;
        s.set_canvas_camera(low_cam);
        s.canvas.selected = vec!["w1".into()];
    });
    for _ in 0..16 {
        rt.frame(DT);
    }
    send(&mut rt, Key::Enter);
    let (sb, _) = rt.presented("sidebar").expect("sidebar open");
    let (tb_top, _) = rt.presented("titlebar").expect("titlebar visible");
    let (tb_bot, _) = rt.presented("canvas-toolbar").expect("canvas-toolbar visible");
    let (card, _) = rt.presented("canvas-card:w1").expect("wide card visible");
    assert!(
        card[0] >= sb[0] + sb[2] - 0.5,
        "stepped-in card left ({}) must clear open sidebar right ({})",
        card[0],
        sb[0] + sb[2]
    );
    assert!(
        card[1] >= tb_top[1] + tb_top[3] - 0.5,
        "stepped-in card top ({}) must clear top bar bottom ({})",
        card[1],
        tb_top[1] + tb_top[3]
    );
    assert!(
        card[1] + card[3] <= tb_bot[1] + 0.5,
        "stepped-in card bottom ({}) must clear bottom toolbar top ({})",
        card[1] + card[3],
        tb_bot[1]
    );
    send(&mut rt, Key::Escape);
    let w1_back = rt.state.canvas_camera();
    assert!(
        (w1_back.zoom - low_cam.zoom).abs() < 0.02,
        "Esc from wide card should restore prior zoom {}, got {}",
        low_cam.zoom,
        w1_back.zoom
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn canvas_edges_stay_pinned_to_card_ports_across_inner_scroll_and_zoom() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-canvas-edge-ports-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    let long_md: String = (1..=40).map(|i| format!("## Section {i}\n\nParagraph {i} body text.\n\n")).collect();
    std::fs::write(root.join("Long.md"), long_md).unwrap();
    let canvas_json = r#"{
  "version": 1,
  "nodes": [
    {"id":"a","type":"text","text":"Source","x":80,"y":120,"width":180,"height":120},
    {"id":"b","type":"file","file":"Long.md","x":420,"y":80,"width":360,"height":320,"props":{"view":"preview"}}
  ],
  "edges": [
    {"id":"e1","from":"a","to":"b","label":"link","props":{"toBlock":{"kind":"h2","hash":"0000","under":""}}}
  ]
}"#;
    std::fs::write(root.join("Canvases/Ports.canvas"), canvas_json).unwrap();
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Ports.canvas", tx);
    });
    for _ in 0..16 {
        rt.frame(DT);
    }
    let cam = crate::canvas_app::CanvasCamera { pan: [40.0, 40.0], zoom: 1.0, fitted: true };
    rt.update(|s, _| s.set_canvas_camera(cam));
    for _ in 0..6 {
        rt.frame(DT);
    }
    let (lbl_before, _) = rt.presented("canvas-edge-label:e1").expect("edge label mounted");
    // Step into card `b`, scroll down, and change its per-element zoom: edge label midpoint must
    // stay completely unchanged because arrows stay anchored to the card's cardinal port dots.
    rt.update(|s, tx| {
        s.canvas.selected = vec!["b".into()];
        s.canvas_step_in(tx);
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    rt.update(|s, tx| {
        if let Some(sl) = s.view_slots.get(&crate::note_view::ViewId::Card("b".into())) {
            sl.reader.scroll.set([180.0, 2000.0, 320.0, 0.0]);
        }
        s.canvas_zoom_mounted_text(Some(1.3), tx);
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    let (lbl_after, _) = rt.presented("canvas-edge-label:e1").expect("edge label mounted after scroll/zoom");
    assert!(
        (lbl_after[0] - lbl_before[0]).abs() < 0.5 && (lbl_after[1] - lbl_before[1]).abs() < 0.5,
        "edge must stay pinned to card port across inner scroll/zoom: before={lbl_before:?} after={lbl_after:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn canvas_excalidraw_right_sidebar_and_edge_formatting() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-canvas-right-fmt-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    let canvas_json = r#"{
  "version": 1,
  "nodes": [
    {"id":"sh1","type":"shape","x":80,"y":120,"width":200,"height":120,"props":{"shape":"rect","text":"Box"}},
    {"id":"st1","type":"text","x":380,"y":120,"width":200,"height":140,"props":{"sticky":true,"color":"sand","text":"Note"}}
  ],
  "edges": [
    {"id":"e1","from":"sh1","to":"st1","label":"flows"}
  ]
}"#;
    std::fs::write(root.join("Canvases/Fmt.canvas"), canvas_json).unwrap();
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Fmt.canvas", tx);
    });
    for _ in 0..16 {
        rt.frame(DT);
    }

    // 1. Select shape: slim vertical rail pinned to right edge of canvas-stage.
    rt.update(|s, _| {
        s.canvas.selected = vec!["sh1".into()];
        s.canvas.format_sub = Some(crate::canvas_app::CanvasFormatSub::Style);
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    let (stage, _) = rt.presented("canvas-stage").expect("canvas-stage mounted");
    let (rail, _) = rt.presented("canvas-format-bar").expect("right format rail mounted");
    let (pop, _) = rt.presented("canvas-format-subbar").expect("left-opening style popout mounted");
    let (_slider, _) = rt.presented("canvas-fmt-opacity-slider").expect("opacity slider mounted");
    assert!(rail[3] > rail[2], "format bar must be vertical rail: {rail:?}");
    let stage_right = stage[0] + stage[2];
    let rail_right = rail[0] + rail[2];
    assert!(
        (stage_right - rail_right - 16.0).abs() < 4.0,
        "format rail must sit 16 pt from canvas-stage right edge: stage={stage:?} rail={rail:?}"
    );
    assert!(
        pop[0] + pop[2] < rail[0],
        "format popout must open to the left of the right rail: pop={pop:?} rail={rail:?}"
    );

    // 2. Apply all new Excalidraw shape properties and verify persisted document fields.
    rt.update(|s, _| {
        s.canvas_format_selected_fill_style(crate::canvas_app::CanvasFillStyle::CrossHatch);
        s.canvas_format_selected_stroke_style(crate::canvas_app::CanvasStrokeStyle::Dotted);
        s.canvas_format_selected_roughness(crate::canvas_app::CanvasRoughness::Cartoonist);
        s.canvas_format_selected_edges(crate::canvas_app::CanvasEdges::Sharp);
        s.canvas_format_selected_text_align(crate::canvas_app::CanvasTextAlign::Right);
        s.canvas_format_selected_opacity(60);
    });
    rt.frame(DT);
    let doc = rt.state.canvas.doc.as_ref().expect("doc");
    let sh1 = doc.nodes.iter().find(|n| n.id == "sh1").expect("sh1");
    assert_eq!(sh1.prop_str("fillStyle"), Some("cross-hatch"));
    assert_eq!(sh1.prop_str("strokeStyle"), Some("dotted"));
    assert_eq!(sh1.prop_str("roughness"), Some("cartoonist"));
    assert_eq!(sh1.prop_str("edges"), Some("sharp"));
    assert_eq!(sh1.prop_str("textAlign"), Some("right"));
    assert_eq!(sh1.props.get("opacity").and_then(|v| v.as_u64()), Some(60));

    // 3. Select connector arrow: right rail & Style popout show Arrow type + Arrowheads + Opacity.
    rt.update(|s, tx| {
        s.canvas_select_edge("e1", tx);
        s.canvas.format_sub = Some(crate::canvas_app::CanvasFormatSub::Style);
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    let (edge_rail, _) = rt.presented("canvas-format-bar").expect("edge format rail mounted");
    let (edge_pop, _) = rt.presented("canvas-format-subbar").expect("edge style popout mounted");
    assert!(edge_pop[0] + edge_pop[2] < edge_rail[0], "edge popout opens to left of rail");
    assert!(rt.presented("canvas-fmt-arrow-elbow").is_some(), "arrow type elbow button mounted");
    assert!(rt.presented("canvas-fmt-head-start").is_some(), "start arrowhead button mounted");
    assert!(rt.presented("canvas-fmt-head-end").is_some(), "end arrowhead button mounted");
    rt.update(|s, _| {
        s.canvas_format_edge_color(crate::canvas_app::CanvasInkColor::Blue);
        s.canvas_format_edge_stroke_width(crate::canvas_app::CanvasStrokeWidth::Extra);
        s.canvas_format_edge_stroke_style(crate::canvas_app::CanvasStrokeStyle::Dashed);
        s.canvas_format_edge_roughness(crate::canvas_app::CanvasRoughness::Architect);
        s.canvas_format_edge_arrow_type(crate::canvas_app::CanvasArrowType::Elbow);
        s.canvas_format_edge_start_head(crate::canvas_app::CanvasArrowhead::Dot);
        s.canvas_format_edge_end_head(crate::canvas_app::CanvasArrowhead::Bar);
        s.canvas_format_edge_opacity(80);
    });
    rt.frame(DT);
    let doc = rt.state.canvas.doc.as_ref().expect("doc");
    let e1 = doc.edges.iter().find(|e| e.id == "e1").expect("e1");
    assert_eq!(e1.props.get("color").and_then(|v| v.as_str()), Some("blue"));
    assert_eq!(e1.props.get("strokeWidth").and_then(|v| v.as_str()), Some("extra"));
    assert_eq!(e1.props.get("strokeStyle").and_then(|v| v.as_str()), Some("dashed"));
    assert_eq!(e1.props.get("roughness").and_then(|v| v.as_str()), Some("architect"));
    assert_eq!(e1.props.get("arrowType").and_then(|v| v.as_str()), Some("elbow"));
    assert_eq!(e1.props.get("startHead").and_then(|v| v.as_str()), Some("dot"));
    assert_eq!(e1.props.get("endHead").and_then(|v| v.as_str()), Some("bar"));
    assert_eq!(e1.props.get("opacity").and_then(|v| v.as_u64()), Some(80));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn canvas_excalidraw_multiline_polygon_line_editor_and_autoshape() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-canvas-multiline-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    let canvas_json = r#"{
  "version": 1,
  "nodes": [
    {"id":"c1","type":"text","x":40,"y":360,"width":140,"height":90,"props":{"text":"Start"}},
    {"id":"c2","type":"text","x":320,"y":360,"width":140,"height":90,"props":{"text":"End"}}
  ],
  "edges": []
}"#;
    std::fs::write(root.join("Canvases/Draw.canvas"), canvas_json).unwrap();
    rt.update(move |s, tx| {
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Draw.canvas", tx);
    });
    for _ in 0..16 {
        rt.frame(DT);
    }
    let cam = crate::canvas_app::CanvasCamera { pan: [20.0, 20.0], zoom: 1.0, fitted: true };
    rt.update(|s, _| s.set_canvas_camera(cam));
    rt.frame(DT);

    // 1. Toolbar has both new tools: Line/Multiline and Draw-to-Shape.
    assert!(rt.presented("canvas-tool-line").is_some(), "canvas-tool-line must be on toolbar");
    assert!(rt.presented("canvas-tool-autoshape").is_some(), "canvas-tool-autoshape must be on toolbar");

    // 2. Press `l` (no file selected) -> activates Line tool; multi-click places vertices and Enter commits open multiline.
    let send_key = |rt: &mut Runtime<crate::app::App>, key: Key, mods: Mods| {
        rt.update(|s, tx| {
            let ev = KeyEvent { key, mods };
            assert!(s.canvas_key(&ev, tx));
        });
        rt.frame(DT);
    };
    send_key(&mut rt, Key::Text("l".into()), Mods::default());
    assert_eq!(rt.state.canvas.tool, crate::canvas_app::CanvasTool::Line);
    let click_at = |rt: &mut Runtime<crate::app::App>, wx: f32, wy: f32| {
        let sr = rt.state.canvas.stage_rect.get();
        let cam = rt.state.canvas_camera();
        let px = sr[0] + cam.pan[0] + wx * cam.zoom;
        let py = sr[1] + cam.pan[1] + wy * cam.zoom;
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(DT);
    };
    click_at(&mut rt, 60.0, 60.0);
    click_at(&mut rt, 180.0, 60.0);
    click_at(&mut rt, 180.0, 150.0);
    assert!(rt.presented("canvas-line-live").is_some(), "live multiline preview must render while placing points");
    send_key(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.canvas.line_draft.is_none());
    assert_eq!(rt.state.canvas.tool, crate::canvas_app::CanvasTool::Select);
    let line_id = rt.state.canvas.selected.first().cloned().expect("new multiline selected");
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == line_id).unwrap();
        assert_eq!(n.prop_str("shape"), Some("line"));
        assert_ne!(n.prop_bool("closed"), Some(true));
        assert_eq!(crate::canvas_app::line_node_points(n).len(), 3);
    }

    // 3. Ctrl+Enter opens Line Editor with vertex + midpoint handles; midpoint click inserts 4th point; Esc exits.
    send_key(&mut rt, Key::Enter, Mods { ctrl: true, ..Mods::default() });
    assert!(rt.state.canvas.editing_line.is_some(), "Ctrl+Enter opens Line Editor");
    assert!(rt.presented(&format!("canvas-line-pt:{line_id}:0")).is_some(), "vertex handle 0 mounted");
    assert!(rt.presented(&format!("canvas-line-mid:{line_id}:0")).is_some(), "midpoint handle 0 mounted");
    rt.update(|s, tx| s.canvas_line_insert_midpoint(&line_id, 0, tx));
    rt.frame(DT);
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == line_id).unwrap();
        assert_eq!(crate::canvas_app::line_node_points(n).len(), 4, "midpoint click inserts vertex");
    }
    send_key(&mut rt, Key::Backspace, Mods::default());
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == line_id).unwrap();
        assert_eq!(crate::canvas_app::line_node_points(n).len(), 3, "Backspace deletes active vertex");
    }
    send_key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.canvas.editing_line.is_none(), "Esc exits Line Editor");

    // 4. Multi-click closing back near start vertex snaps into a closed polygon, and Break polygon reopens it.
    send_key(&mut rt, Key::Text("6".into()), Mods::default());
    assert_eq!(rt.state.canvas.tool, crate::canvas_app::CanvasTool::Line);
    click_at(&mut rt, 280.0, 60.0);
    click_at(&mut rt, 380.0, 60.0);
    click_at(&mut rt, 330.0, 150.0);
    // Hover near start vertex -> triggers snap_close ring before clicking!
    let sr = rt.state.canvas.stage_rect.get();
    let cam_now = rt.state.canvas_camera();
    rt.pointer_move(sr[0] + cam_now.pan[0] + 282.0 * cam_now.zoom, sr[1] + cam_now.pan[1] + 62.0 * cam_now.zoom);
    rt.frame(DT);
    assert!(
        rt.state.canvas.line_draft.as_ref().is_some_and(|d| d.snap_close),
        "hovering near start vertex with >= 3 points should snap_close"
    );
    click_at(&mut rt, 282.0, 62.0); // within 14 pt of start vertex -> closes polygon!
    assert!(rt.state.canvas.line_draft.is_none(), "closing near start finishes polygon");
    let poly_id = rt.state.canvas.selected.first().cloned().expect("polygon selected");
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == poly_id).unwrap();
        assert_eq!(n.prop_bool("closed"), Some(true), "polygon should be marked closed");
    }
    assert!(rt.presented("canvas-fmt-sub-fill").is_some(), "closed polygon exposes Background fill swatch");
    rt.update(|s, _| s.canvas_break_polygon(&poly_id));
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == poly_id).unwrap();
        assert_ne!(n.prop_bool("closed"), Some(true), "Break polygon reopens closed shape");
    }

    // 5. Alt+V activates Draw-to-Shape; sketching a circle creates an Ellipse and keeps AutoShape active,
    //    and sketching an arrow from card c1 to c2 creates a real CanvasEdge.
    send_key(&mut rt, Key::Text("v".into()), Mods { alt: true, ..Mods::default() });
    assert_eq!(rt.state.canvas.tool, crate::canvas_app::CanvasTool::AutoShape);
    let circle_pts: Vec<[f32; 2]> = (0..=40)
        .map(|i| {
            let a = (i as f32 / 40.0) * std::f32::consts::TAU;
            [520.0 + 60.0 * a.cos(), 140.0 + 60.0 * a.sin()]
        })
        .collect();
    rt.update(|s, tx| {
        s.canvas_finish_autoshape(circle_pts, tx);
    });
    assert_eq!(rt.state.canvas.tool, crate::canvas_app::CanvasTool::AutoShape, "AutoShape stays active");
    let ell_id = rt.state.canvas.selected.first().cloned().expect("recognized ellipse selected");
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        let n = doc.nodes.iter().find(|n| n.id == ell_id).unwrap();
        assert_eq!(n.prop_str("shape"), Some("ellipse"));
    }
    let mut arrow_pts: Vec<[f32; 2]> = (0..=20).map(|i| [110.0 + i as f32 * 14.0, 405.0]).collect();
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        arrow_pts.push([390.0 - t * 24.0, 405.0 - t * 18.0]);
    }
    rt.update(|s, tx| {
        s.canvas_finish_autoshape(arrow_pts, tx);
    });
    {
        let doc = rt.state.canvas.doc.as_ref().unwrap();
        assert!(
            doc.edges.iter().any(|e| e.from == "c1" && e.to == "c2"),
            "freehand arrow drawn between cards c1 and c2 should bind into a CanvasEdge"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn canvas_shapes_and_edges_have_no_degenerate_triangle_artifacts() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("quire-canvas-tri-art-{}", std::process::id()));
    let (mut rt, _) = crate::bench::open(&dir, "# Start\n", Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    let root = dir.join("notes");
    std::fs::create_dir_all(root.join("Canvases")).unwrap();
    let canvas_json = r#"{
  "version": 1,
  "nodes": [
    {"id":"d1","type":"shape","x":220,"y":120,"width":220,"height":220,"props":{"shape":"diamond","color":"sand"}},
    {"id":"r1","type":"shape","x":520,"y":120,"width":200,"height":140,"props":{"shape":"rect","color":"sage","opacity":60}},
    {"id":"e0","type":"shape","x":220,"y":390,"width":200,"height":140,"props":{"shape":"ellipse","color":"sky","fillStyle":"cross-hatch"}}
  ],
  "edges": [
    {"id":"e1","from":"d1","to":"r1","label":"connect","props":{"opacity":70}}
  ]
}"#;
    std::fs::write(root.join("Canvases/Art.canvas"), canvas_json).unwrap();
    rt.update(move |s, tx| {
        s.settings_mut().canvas_sketchy = true;
        s.open_vault(root, tx);
        s.open_canvas("Canvases/Art.canvas", tx);
    });
    for _ in 0..16 {
        rt.frame(DT);
    }

    let owns_side = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> f32 {
        let swap = a[0] > b[0] || (a[0] == b[0] && a[1] > b[1]);
        let (lo, hi) = if swap { (b, a) } else { (a, b) };
        (hi[0] - lo[0]) * (c[1] - lo[1]) - (hi[1] - lo[1]) * (c[0] - lo[0])
    };
    let edge_dot = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> f32 {
        let ex = b[0] - a[0];
        let ey = b[1] - a[1];
        let l = ex.hypot(ey).max(1e-6);
        let nx = -ey / l;
        let ny = ex / l;
        (c[0] - a[0]) * nx + (c[1] - a[1]) * ny
    };

    let mut bad = Vec::new();
    let mut tri_total = 0usize;
    for inst in &rt.instances {
        if inst.params[1] == 6.0 {
            tri_total += 1;
            let a = [inst.radii[0], inst.radii[1]];
            let b = [inst.radii[2], inst.radii[3]];
            let c = [inst.uv[0], inst.uv[1]];
            let mask = inst.params[0] as u32;
            let os = [owns_side(a, b, c), owns_side(b, c, a), owns_side(c, a, b)];
            let ed = [edge_dot(a, b, c), edge_dot(b, c, a), edge_dot(c, a, b)];
            let area2 = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
            let same_sign = (ed[0] > 0.0 && ed[1] > 0.0 && ed[2] > 0.0)
                || (ed[0] < 0.0 && ed[1] < 0.0 && ed[2] < 0.0);
            let bad_owns = os.iter().any(|&v| !v.is_finite() || v == 0.0);
            if bad_owns || !same_sign {
                bad.push(format!(
                    "rect={:?} mask={mask} area2={area2:.6} os={os:?} ed={ed:?} a={a:?} b={b:?} c={c:?}",
                    inst.rect
                ));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "found {} degenerate KIND_TRIANGLE out of {tri_total} (first 5):\n{}",
        bad.len(),
        bad.iter().take(5).cloned().collect::<Vec<_>>().join("\n")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
