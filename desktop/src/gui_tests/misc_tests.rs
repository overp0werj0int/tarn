mod theme_choice_tests {
    /// Each mode uses its own pick, Paper and Ink are the defaults, and the accent recolours
    /// the palette.
    #[test]
    fn each_mode_uses_its_own_theme() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-themes-{}", std::process::id()));
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        let mut s = crate::app::init();
        assert_eq!((s.theme_id(false), s.theme_id(true)), ("paper".to_string(), "ink".to_string()));
        s.persist.settings.light_theme = Some("gruvbox-light".into());
        s.persist.settings.dark_theme = Some("nord".into());
        s.persist.settings.theme = "system".into();
        assert!(std::ptr::eq(s.palette(true), crate::theme::theme_pal("nord", true)));
        assert!(std::ptr::eq(s.palette(false), crate::theme::theme_pal("gruvbox-light", false)));
        s.persist.settings.theme = "light".into();
        assert!(!s.palette(true).dark, "Light mode ignores the system");
        s.persist.settings.accent = "#1f8a80".into();
        assert_eq!(format!("{:?}", s.palette(false).button), format!("{:?}", crate::theme::hex("#1f8a80")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

mod toolbar_tests {
    use rune::{Env, Runtime};

    #[test]
    fn toolbar_actions_edit_the_selection() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-toolbar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(1.0 / 60.0);
        let mut out = String::new();
        rt.update(|s, tx| {
            s.mode = crate::app::Mode::Source;
            let text = "Intro — with a dash\nhello world".to_string();
            let a = s.active.clone().unwrap();
            s.set_text(&a, text.clone());
            let start = text.find("hello").unwrap();
            s.cur_edit().set_selection(start, text.len());
            s.format(crate::format::Fmt::Bold, tx);
            s.format(crate::format::Fmt::Bullet, tx);
            out = s.active_text().to_string();
        });
        assert_eq!(out, "Intro — with a dash\n- **hello world**");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

mod lock_tests {
    use rune::{Env, Runtime};

    /// Lock a note, lock it again, unlock it, then remove the password. The folder copy and
    /// the file stay sealed until the password goes.
    #[test]
    fn a_note_locks_and_unlocks() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(1.0 / 60.0);
        let set = |s: &mut crate::app::App, key: &str, v: &str| s.field(key, String::new).replace_text(v.to_string());
        rt.update(|s, tx| {
            s.mode = crate::app::Mode::Source;
            let a = s.active.clone().unwrap();
            s.set_text(&a, "# Secret\n\nThe code is 4711.".into());
            s.ask_lock(tx);
            set(s, "lock-pass", "short");
            set(s, "lock-repeat", "short");
            s.lock_note(tx);
            assert!(s.lock_error().is_some_and(|e| e.contains("at least 8")), "a short password is refused");
            set(s, "lock-pass", "tiger lily");
            set(s, "lock-repeat", "tiger lily");
            s.lock_note(tx);
            s.wait_lock(tx);
            assert!(s.layer().is_none());
            assert!(crate::lock::is_locked(&s.files()[&a]), "the folder copy is sealed");
            assert_eq!(s.active_text(), "# Secret\n\nThe code is 4711.", "the note stays open");
            // An edit while open is sealed too.
            s.set_text(&a, "# Secret\n\nThe code is 1234.".into());
            assert!(!s.files()[&a].contains("1234"));
            s.relock();
            assert!(s.note_locked(&a) && s.active_text().is_empty());
            set(s, "unlock-pass", "wrong password");
            s.unlock(tx);
            s.wait_lock(tx);
            assert_eq!(s.unlock_error.as_deref(), Some("The password does not open this note."));
            set(s, "unlock-pass", "tiger lily");
            s.unlock(tx);
            s.wait_lock(tx);
            assert_eq!(s.active_text(), "# Secret\n\nThe code is 1234.");
            s.remove_password(tx);
            assert_eq!(s.files()[&a], "# Secret\n\nThe code is 1234.");
            s.writer.wait(std::time::Duration::from_secs(5));
            let disk = std::fs::read_to_string(s.vault.as_ref().unwrap().path.join(&a)).unwrap();
            assert_eq!(disk, "# Secret\n\nThe code is 1234.");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn locked_note_gates_find_and_copy_all() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-lockact-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (520.0, 400.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(1.0 / 60.0);
        let set = |s: &mut crate::app::App, key: &str, v: &str| s.field(key, String::new).replace_text(v.to_string());
        rt.update(|s, tx| {
            s.ask_lock(tx);
            set(s, "lock-pass", "tiger lily");
            set(s, "lock-repeat", "tiger lily");
            s.lock_note(tx);
            s.wait_lock(tx);
            s.open_find(tx);
            assert!(s.reader.find.open, "find opens while unlocked");
            s.relock();
            assert!(!s.reader.find.open, "relock closes open find bar");
            s.mode = crate::app::Mode::Preview;
            assert!(s.active_locked());
            s.toggle_find(tx);
            s.open_find(tx);
            s.writer_find(tx);
            s.copy_all(tx);
            assert!(!s.reader.find.open, "find stays closed while active note is locked");
            assert!(s.reader.toast.is_none(), "copy_all does not toast while active note is locked");
        });
        rt.frame(1.0 / 60.0);
        let find = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("find")).expect("find button");
        assert_eq!(find.fill.a, 0.0, "find button stays inactive while locked");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

mod a11y_tests {
    use rune::accesskit::Role;
    use rune::{Env, Runtime};

    /// The source editor lays out by paragraph; a screen reader still gets each line once, its
    /// newline last.
    #[test]
    fn the_editor_exposes_each_line_once() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-a11y-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(1.0 / 60.0);
        rt.update(|s, tx| {
            s.mode = crate::app::Mode::Source;
            let a = s.active.clone().unwrap();
            s.set_text(&a, "# Title\n\n#draft\n\nThe text".into());
            s.focus_editor(tx);
        });
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
        let tree = rt.accessibility_tree();
        let (id, _) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some("editor")).expect("the editor");
        let runs: Vec<String> = tree
            .nodes
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, n)| n.children().to_vec())
            .unwrap_or_default()
            .iter()
            .filter_map(|c| tree.nodes.iter().find(|(i, n)| i == c && n.role() == Role::TextRun))
            .map(|(_, n)| n.value().unwrap_or("").to_string())
            .collect();
        assert_eq!(runs.concat(), "# Title\n\n#draft\n\nThe text", "runs: {runs:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// KBDA11Y: titlebar and Find buttons are keyboard-focusable, `find-input` exposes an
    /// accessible label, and locked Preview `find`/`copy-all` controls do not expose active
    /// button roles.
    #[test]
    fn kbda11y_focusable_chrome_labelled_find_and_disabled_locked_buttons() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-kbda11y-{}", std::process::id()));
        let (mut rt, _) = crate::bench::open(&dir, "# Hello\n\nBody text.\n", crate::app::Mode::Source);
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| {
            s.writer_find(tx);
            s.reader.find.q = rune::TextEdit::new("Hello");
            s.reader.find.q.focused = true;
            s.find_changed(tx);
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        for key in ["toggle-left", "crumb-file", "paragraph-focus", "typewriter", "next-font", "mode-source", "mode-preview", "mode-map", "focus", "toggle-right", "find-prev", "find-next", "find-close"] {
            let el = els.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("missing {key}"));
            assert!(el.focusable, "{key} must be keyboard-focusable");
        }
        let fi = els.iter().find(|e| e.key.as_deref() == Some("find-input") && !e.exiting).expect("find-input");
        assert_eq!(fi.label.as_deref(), Some("Find in note"), "find-input must have an accessible label");
        // Locked Preview note: find & copy-all must not advertise active button role.
        let sealed = format!("{} v1 pbkdf2-sha256 600000 AAAAAAAAAAAAAAAAAAAAAA==\n\nLocked.\n\nAAAA\n", crate::lock::MAGIC);
        let (mut rt_l, _) = crate::bench::open(&dir, &sealed, crate::app::Mode::Preview);
        for _ in 0..8 {
            rt_l.frame(1.0 / 60.0);
        }
        for key in ["find", "copy-all"] {
            let el = rt_l.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("missing locked {key}"));
            assert_ne!(el.role, "button", "locked {key} must not expose active button role");
            assert!(!el.focusable, "locked {key} must not be focusable");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// FOCUSMODEL: unified focus ring & Tab routing matrix covering compound-bar ring scoping
    /// (`search-box`, `find-bar`), 0-match Find stepper Tab skips, empty-vault initial Tab to
    /// `first-note`, `mode` button click focus restoration (`note-keys` / `editor`), and 1-Esc
    /// Welcome Create dismissal.
    #[test]
    fn focus_model_matrix() {
        use rune::{Env, Key, KeyEvent, Mods, Runtime};
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-focusmodel-{}", std::process::id()));
        let dt = 1.0 / 60.0;
        let step = |rt: &mut Runtime<crate::app::App>, n: usize| {
            for _ in 0..n {
                rt.frame(dt);
            }
        };
        let focused_key = |rt: &Runtime<crate::app::App>| {
            rt.elements().into_iter().find(|e| !e.exiting && e.focused).and_then(|e| e.key)
        };
        let tab = KeyEvent { key: Key::Tab, mods: Mods::default() };

        // 1 & 2. Compound bars (`search-box` & `find-bar`) scope input ring strictly to the text
        // input, and 0-match Find skips `find-prev` / `find-next` straight to `find-close`.
        let (mut rt, _) = crate::bench::open(&dir, "# Hello\n\nBody text with hello.\n", crate::app::Mode::Source);
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| {
            s.persist.left_open = true;
            s.open_search(tx);
        });
        step(&mut rt, 6);
        rt.key(KeyEvent { key: Key::Text("hello".into()), mods: Mods::default() });
        step(&mut rt, 6);
        let mut q_foc = false;
        rt.update_if(|s, _| {
            q_foc = s.query.focused;
            false
        });
        assert!(q_foc, "search input reports focused before Tab");
        rt.key(tab.clone());
        step(&mut rt, 6);
        assert_eq!(focused_key(&rt).as_deref(), Some("search-clear"), "Tab moves from search to search-clear");
        rt.update_if(|s, _| {
            q_foc = s.query.focused;
            false
        });
        assert!(!q_foc, "search-box drops input focus ring while search-clear has focus");

        // Find with matches: Tab moves through find-case, find-word, find-regex to find-prev and drops find-bar's input ring.
        rt.update(|s, tx| {
            s.writer_find(tx);
            s.reader.find.q = rune::TextEdit::new("hello");
            s.reader.find.q.focused = true;
            s.find_changed(tx);
            tx.focus("find-input", false);
        });
        step(&mut rt, 6);
        rt.key(tab.clone());
        step(&mut rt, 6);
        assert_eq!(focused_key(&rt).as_deref(), Some("find-case"), "Tab moves from find-input to find-case");
        let mut f_foc = true;
        rt.update_if(|s, _| {
            f_foc = s.reader.find.q.focused;
            false
        });
        assert!(!f_foc, "find-bar drops input focus ring while find-case has focus");
        rt.key(tab.clone());
        step(&mut rt, 6);
        assert_eq!(focused_key(&rt).as_deref(), Some("find-word"), "Tab moves from find-case to find-word");
        rt.key(tab.clone());
        step(&mut rt, 6);
        assert_eq!(focused_key(&rt).as_deref(), Some("find-regex"), "Tab moves from find-word to find-regex");
        rt.key(tab.clone());
        step(&mut rt, 6);
        assert_eq!(focused_key(&rt).as_deref(), Some("find-prev"), "Tab moves from find-regex to find-prev when matches exist");

        // Find with 0 matches: find-prev & find-next are non-focusable, Tab skips them to find-close.
        rt.update(|s, tx| {
            s.reader.find.q = rune::TextEdit::new("zzz_no_match_999");
            s.reader.find.q.focused = true;
            s.find_changed(tx);
            tx.focus("find-input", false);
        });
        step(&mut rt, 6);
        let els = rt.elements();
        for k in ["find-prev", "find-next"] {
            let e = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(k)).unwrap_or_else(|| panic!("{k}"));
            assert!(!e.focusable, "{k} must not be focusable on 0 matches");
        }
        rt.key(tab.clone());
        step(&mut rt, 6);
        assert_eq!(focused_key(&rt).as_deref(), Some("find-case"));
        rt.key(tab.clone());
        step(&mut rt, 6);
        assert_eq!(focused_key(&rt).as_deref(), Some("find-word"));
        rt.key(tab.clone());
        step(&mut rt, 6);
        assert_eq!(focused_key(&rt).as_deref(), Some("find-regex"));
        rt.key(tab.clone());
        step(&mut rt, 6);
        assert_eq!(focused_key(&rt).as_deref(), Some("find-close"), "0-match Tab skips disabled prev/next to find-close");

        // 4. Clicking `mode` into Preview restores focus to `note-keys`, and back to Source -> `editor`.
        rt.update(|s, tx| s.close_find(tx));
        step(&mut rt, 6);
        let (mx, my) = rt.find("mode-preview").expect("the Preview button");
        rt.pointer_move(mx, my);
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        step(&mut rt, 8);
        assert_eq!(focused_key(&rt).as_deref(), Some(crate::focus::NOTE), "clicking mode into Preview focuses note-keys");
        let (mx, my) = rt.find("mode-source").expect("the Source button in preview");
        rt.pointer_move(mx, my);
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        step(&mut rt, 8);
        assert_eq!(focused_key(&rt).as_deref(), Some("editor"), "clicking mode back to Source focuses editor");

        // 3. Empty vault initial Tab reaches `first-note` within <= 5 presses.
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let mut rt_e = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt_e.on_key = Some(crate::keys::on_key);
        rt_e.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
        step(&mut rt_e, 3);
        rt_e.update(move |s, tx| {
            s.open_vault(empty, tx);
            s.persist.left_open = true;
        });
        step(&mut rt_e, 6);
        let mut reached = false;
        for _ in 0..5 {
            rt_e.key(tab.clone());
            step(&mut rt_e, 3);
            if focused_key(&rt_e).as_deref() == Some("first-note") {
                reached = true;
                break;
            }
        }
        assert!(reached, "empty-vault Tab must reach first-note within <= 5 presses");

        // 5. Welcome Create form dismisses in 1 Esc press and restores focus to `create`.
        let mut rt_w = Runtime::new(crate::app::init(), crate::ui::view, (520.0, 400.0), Env { system_dark: false, scale: 1.0 });
        rt_w.on_key = Some(crate::keys::on_key);
        rt_w.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
        rt_w.update(|s, tx| s.go_welcome(tx));
        step(&mut rt_w, 6);
        let (cx, cy) = rt_w.find("create").expect("create button");
        rt_w.pointer_move(cx, cy);
        rt_w.pointer_down(cx, cy);
        rt_w.pointer_up(cx, cy);
        step(&mut rt_w, 6);
        assert!(rt_w.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("new-vault")), "create form opened");
        rt_w.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        step(&mut rt_w, 6);
        assert!(rt_w.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("new-vault")), "1 Esc dismissed Welcome Create");
        assert_eq!(focused_key(&rt_w).as_deref(), Some("create"), "1 Esc restored focus to create");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

mod chip_tests {
    use rune::{Env, Runtime};

    const DT: f64 = 1.0 / 60.0;

    /// BLK-51: a click on a code block's chip copies the code and the chip says Copied for
    /// 1400 ms, shown with the pointer gone, then gives way to the badge again.
    #[test]
    fn blk_51_the_chip_says_copied_for_1400_ms() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-chip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(DT);
        rt.update(|s, _| {
            s.mode = crate::app::Mode::Preview;
            let a = s.active.clone().unwrap();
            s.set_text(&a, "Text\n\n```rust\nfn main() {}\n```\n".into());
        });
        for _ in 0..3 {
            rt.frame(DT);
        }
        let (x, y) = rt.find("copy").expect("the chip");
        rt.pointer_move(x, y);
        for _ in 0..20 {
            rt.frame(DT);
        }
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(DT);
        let mut at = 0.0;
        rt.update_if(|s, _| {
            at = s.reader.copied.expect("the chip says Copied").1;
            assert_eq!(s.reader.copied.map(|c| c.0), Some(2), "the block's first source line");
            false
        });
        rt.pointer_leave();
        // The app's clock is `poll`'s, which a windowless runtime does not call: set it.
        let mut copied = None;
        rt.update(move |s, tx| {
            s.poll(at + 1.399, tx);
        });
        for _ in 0..20 {
            rt.frame(DT);
        }
        rt.update_if(|s, _| {
            copied = s.reader.copied;
            false
        });
        assert!(copied.is_some(), "still Copied at 1399 ms");
        let shown = rt.presented("copy").map(|p| p.1).unwrap_or(0.0);
        assert!(shown > 0.99, "the chip stays shown with the pointer gone: opacity {shown}");
        rt.update(move |s, tx| {
            s.poll(at + 1.401, tx);
        });
        rt.update_if(|s, _| {
            copied = s.reader.copied;
            false
        });
        assert!(copied.is_none(), "gone at 1401 ms");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// BLK-15: the heading's `#` fades in and out over 120 ms. BLK-30: an open task box takes
    /// its accent border at once under the pointer.
    #[test]
    fn blk_15_30_hover_timing() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-hover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(DT);
        rt.update(|s, _| {
            s.mode = crate::app::Mode::Preview;
            let a = s.active.clone().unwrap();
            s.set_text(&a, "# Title\n\nText\n\n- [ ] task\n".into());
        });
        // Past the page's own fade in.
        for _ in 0..90 {
            rt.frame(DT);
        }
        let shown = |rt: &Runtime<_>, key: &str| rt.presented(key).map_or(-1.0, |p| p.1);
        let (ax, ay) = rt.find("anchor").expect("the heading's #");
        assert!(shown(&rt, "anchor") < 0.01, "hidden at rest");
        rt.pointer_move(ax + 80.0, ay);
        for _ in 0..3 {
            rt.frame(DT);
        }
        let mid = shown(&rt, "anchor");
        assert!((0.15..0.85).contains(&mid), "half way in at 50 ms: {mid}");
        for _ in 0..8 {
            rt.frame(DT);
        }
        assert!(shown(&rt, "anchor") > 0.99, "in by 120 ms");
        let (hx, hy) = rt.find("hot").expect("the open box's accent edge");
        assert!(shown(&rt, "hot") < 0.01, "faint at rest");
        rt.pointer_move(hx, hy);
        for _ in 0..3 {
            rt.frame(DT);
        }
        let mid = shown(&rt, "anchor");
        assert!((0.15..0.85).contains(&mid), "half way out at 50 ms: {mid}");
        assert!(shown(&rt, "hot") > 0.99, "accent at once: {}", shown(&rt, "hot"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}


mod bar_focus_tests {
    use crate::app::Mode;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    const DT: f64 = 1.0 / 60.0;

    /// A press on a title bar button leaves the keyboard where it was: typing after it still
    /// goes into the note, in the bar and on zen mode's floating pill.
    #[test]
    fn bar_buttons_leave_the_editor_focused() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-bar-focus-{}", std::process::id()));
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
            let a = s.active.clone().unwrap();
            s.set_text(&a, "alpha\n".into());
            s.focus_editor(tx);
            s.cur_edit().set_selection(5, 5);
        });
        let typed = |rt: &mut Runtime<crate::app::App>, button: &str, ch: &str| {
            for _ in 0..30 {
                rt.frame(DT);
            }
            let (x, y) = rt.find(button).unwrap_or_else(|| panic!("the {button} button"));
            rt.pointer_move(x, y);
            for _ in 0..30 {
                rt.frame(DT);
            }
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..3 {
                rt.frame(DT);
            }
            rt.key(KeyEvent { key: Key::Text(ch.into()), mods: Mods::default() });
            rt.frame(DT);
            let mut text = String::new();
            rt.update_if(|s, _| {
                text = s.active_text().to_string();
                false
            });
            text
        };
        assert_eq!(typed(&mut rt, "typewriter", "X"), "alphaX\n", "typing goes on after the typewriter button");
        assert_eq!(typed(&mut rt, "next-font", "Y"), "alphaXY\n", "and after the next font button");
        rt.update(|s, tx| s.toggle_focus(tx));
        assert_eq!(typed(&mut rt, "paragraph-focus", "Z"), "alphaXYZ\n", "and after a button on zen mode's pill");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// In preview Down and Space still scroll the page after a press on a title bar button,
    /// and Space does not press the button again.
    #[test]
    fn bar_buttons_leave_the_preview_scrolling() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-bar-focus-preview-{}", std::process::id()));
        let (mut rt, _) = crate::bench::open(&dir, crate::bench::LONG, Mode::Preview);
        rt.on_key = Some(crate::keys::on_key);
        let (px, py) = rt.find(crate::reader::SCROLL).expect("the page");
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        let down = |rt: &mut Runtime<crate::app::App>, key: Key| {
            let y = |rt: &mut Runtime<crate::app::App>| {
                let mut y = 0.0;
                rt.update_if(|s, _| {
                    y = s.reader.scroll.get()[0];
                    false
                });
                y
            };
            let before = y(rt);
            for _ in 0..4 {
                rt.key(KeyEvent { key: key.clone(), mods: Mods::default() });
                rt.frame(DT);
            }
            for _ in 0..40 {
                rt.frame(DT);
            }
            y(rt) - before
        };
        assert!(down(&mut rt, Key::Down) > 1.0, "Down scrolls the page");
        let (x, y) = rt.find("wide").expect("the width button");
        rt.pointer_move(x, y);
        rt.frame(DT);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let wide = |rt: &mut Runtime<crate::app::App>| {
            let mut w = false;
            rt.update_if(|s, _| {
                w = s.wide();
                false
            });
            w
        };
        assert!(wide(&mut rt), "the button made the page wide");
        assert!(down(&mut rt, Key::Down) > 1.0, "Down still scrolls after the width button");
        assert!(down(&mut rt, Key::Text(" ".into())) > 1.0, "and so does Space");
        assert!(wide(&mut rt), "Space did not press the width button again");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

mod edit_menu_tests {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    const DT: f64 = 1.0 / 60.0;

    /// The rule's menus work from the keyboard: Enter on the folder's name opens its menu with
    /// the first item marked, Up and Down move and wrap, Esc closes it and the name has the
    /// keyboard again. A menu the pointer opened marks nothing until a key moves in it; a letter
    /// jumps to its item and Enter picks it.
    #[test]
    fn menus_work_from_the_keyboard() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-key-menu-{}", std::process::id()));
        let (mut rt, _) = crate::bench::open(&dir, "# Head\n\nBody.\n", crate::app::Mode::Source);
        rt.on_key = Some(crate::keys::on_key);
        let key = |rt: &mut Runtime<crate::app::App>, key: Key| {
            rt.key(KeyEvent { key, mods: Mods::default() });
            for _ in 0..3 {
                rt.frame(DT);
            }
        };
        let marked = |rt: &Runtime<crate::app::App>| rt.elements().into_iter().find(|e| e.focused).map(|e| (e.key.unwrap_or_default(), e.focus_visible));
        // A second open note shows the Open shelf, and the vault's label folds and takes focus (SB-125).
        std::fs::write(dir.join("notes/b.md"), "# B\n").unwrap();
        let root = dir.join("notes");
        rt.update(move |s, tx| {
            s.open_vault(root, tx);
            s.open_file("b.md", None, tx);
            s.open_file("note.md", None, tx);
        });
        for _ in 0..3 {
            rt.frame(DT);
        }
        rt.update(|_, tx| tx.focus("vault-switcher", true));
        rt.frame(DT);
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        for _ in 0..3 {
            rt.frame(DT);
        }
        assert_eq!(marked(&rt), Some(("menu-vault-0".into(), true)), "Enter on vault-switcher opened the vault's menu, first item marked");
        key(&mut rt, Key::Down);
        assert_eq!(marked(&rt), Some(("menu-vault-1".into(), true)));
        key(&mut rt, Key::Down);
        assert_eq!(marked(&rt), Some(("menu-more".into(), true)));
        key(&mut rt, Key::Down);
        assert_eq!(marked(&rt), Some(("menu-vault-0".into(), true)), "Down wraps");
        key(&mut rt, Key::Escape);
        let mut open = true;
        rt.update_if(|s, _| {
            open = s.layer().is_some();
            false
        });
        assert!(!open, "Esc closed it");
        assert_eq!(marked(&rt).map(|m| m.0), Some("vault-switcher".into()), "and the vault switcher has the keyboard");

        // Shift+F10 in the editor opens its menu below the caret, on Paste: with nothing
        // selected Cut and Copy are off. Esc gives the editor the keyboard back.
        rt.update(|s, tx| {
            s.focus_editor(tx);
            s.cur_edit().set_selection(0, 0);
        });
        for _ in 0..3 {
            rt.frame(DT);
        }
        let caret = rt.elements().into_iter().find_map(|e| e.caret).expect("the editor's caret");
        rt.key(KeyEvent { key: Key::Function(10), mods: Mods { shift: true, ..Mods::default() } });
        for _ in 0..3 {
            rt.frame(DT);
        }
        assert_eq!(marked(&rt), Some(("tm-2".into(), true)), "the editor's menu opened on Paste");
        let ([_, top, _, _], _) = rt.presented("edit-menu").expect("the editor's menu");
        assert!((top - (caret[1] + caret[3])).abs() < 20.0, "below the caret: menu at {top}, caret {caret:?}");
        key(&mut rt, Key::Escape);
        assert_eq!(marked(&rt).map(|m| m.0), Some("editor".into()), "Esc gives the editor the keyboard back");

        let (x, y) = rt.find("file:note.md").expect("the note's row");
        rt.pointer_move(x, y);
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        for _ in 0..3 {
            rt.frame(DT);
        }
        assert!(rt.elements().iter().all(|e| !(e.focused && e.focus_visible && e.key.as_deref().is_some_and(|k| k.starts_with("tm-")))), "a menu the pointer opened marks no item");
        key(&mut rt, Key::Text("d".into()));
        assert_eq!(marked(&rt), Some(("menu-delete-note".into(), true)), "d jumps to Delete note");
        key(&mut rt, Key::Enter);
        let mut seen = (true, true);
        rt.update_if(|s, _| {
            seen = (s.layer().is_some(), s.files().contains_key("note.md"));
            false
        });
        assert_eq!(seen, (false, false), "Enter deleted the note and closed the menu");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// RD-68: a right-click on a preview block, or in the gap above it, opens Tarn's menu for
    /// that block instead of copying at once, and its rows act on that block.
    #[test]
    fn rd_68_a_right_click_in_preview_opens_the_block_menu() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-block-menu-{}", std::process::id()));
        let (mut rt, _) = crate::bench::open(&dir, "# Head\n\nFirst *one*.\n\nSecond one.\n", crate::app::Mode::Preview);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let blocks: Vec<[f32; 4]> = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("block")).map(|e| e.rect).collect();
        let [x, y, _, _] = blocks[2];
        let open = |rt: &mut Runtime<crate::app::App>, at: (f32, f32)| {
            rt.secondary_down(at.0, at.1);
            rt.secondary_up(at.0, at.1);
            for _ in 0..3 {
                rt.frame(DT);
            }
            let mut got = (None, None);
            rt.update_if(|s, _| {
                got = ((match s.menu().map(|m| &m.of) { Some(crate::layer::MenuOf::Block(l)) => Some(*l), _ => None }), s.reader.toast.as_ref().map(|t| t.0.clone()));
                false
            });
            got
        };
        // 4 points above the block: the gap above it belongs to its row.
        assert_eq!(open(&mut rt, (x + 10.0, y - 4.0)), (Some(4), None), "the menu opens for the block, and nothing is copied yet");
        let press = |rt: &mut Runtime<crate::app::App>, row: &str| {
            let (cx, cy) = rt.find(&format!("block-menu/{row}")).expect(row);
            rt.pointer_move(cx, cy);
            rt.frame(DT);
            rt.pointer_down(cx, cy);
            rt.pointer_up(cx, cy);
            for _ in 0..3 {
                rt.frame(DT);
            }
        };
        press(&mut rt, "tm-1");
        let mut after = (Some(0), None);
        rt.update_if(|s, _| {
            after = ((match s.menu().map(|m| &m.of) { Some(crate::layer::MenuOf::Block(l)) => Some(*l), _ => None }), s.reader.toast.as_ref().map(|t| t.0.clone()));
            false
        });
        assert_eq!(after, (None, Some("Copied the block's text".into())), "Copy text copies and closes the menu");
        let [x, y, w, h] = blocks[1];
        assert_eq!(open(&mut rt, (x + w / 2.0, y + h / 2.0)).0, Some(2));
        press(&mut rt, "tm-2");
        let mut lines = None;
        rt.update_if(|s, _| {
            lines = s.sheet().map(|sh| sh.pick.lines.clone());
            false
        });
        assert_eq!(lines, Some(2..3), "Edit block opens the sheet on the clicked block");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Front matter card shows its title and fields without a "front matter" corner label.
    #[test]
    fn front_matter_card_omits_front_matter_label() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-front-label-{}", std::process::id()));
        let md = "---\ntitle: Architecture Notes\ndate: 2026-11-19\nstatus: active\n---\n\n# Body\n";
        let (mut rt, _) = crate::bench::open(&dir, md, crate::app::Mode::Preview);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(
            !texts.iter().any(|t| t.eq_ignore_ascii_case("front matter")),
            "collapsed front matter line must not render the 'front matter' label: {texts:?}"
        );
        // Unfold the P-PRV-01 collapsed metadata line to inspect the tonal front matter card.
        let (tx, ty) = rt.find("fm-toggle").expect("fm-toggle");
        rt.pointer_move(tx, ty);
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        for _ in 0..15 {
            rt.frame(DT);
        }
        let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(texts.iter().any(|t| t == "Architecture Notes"), "front matter title renders when expanded: {texts:?}");
        assert!(
            !texts.iter().any(|t| t.eq_ignore_ascii_case("front matter")),
            "front matter card must not render the 'front matter' label: {texts:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Preview mode supports mouse drag selection (single- and multi-block) for copying (Ctrl+C)
    /// and editing (`e` edits every selected block; `E` edits their covering section(s)), without
    /// keyboard block selection.
    #[test]
    fn preview_mouse_selection_supports_copy_and_multi_block_edit() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-preview-sel-{}", std::process::id()));
        let md = "# One\n\nFirst paragraph here.\n\n## Two\n\nSecond paragraph here.\n\nThird paragraph here.\n";
        let (mut rt, _) = crate::bench::open(&dir, md, crate::app::Mode::Preview);
        rt.on_key = Some(crate::keys::on_key);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let blocks: Vec<[f32; 4]> = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("block")).map(|e| e.rect).collect();

        // 1. Shift+Down/Up do not create a keyboard selection in preview mode.
        let shift = rune::Mods { shift: true, ..rune::Mods::default() };
        rt.key(rune::KeyEvent { key: rune::Key::Down, mods: shift });
        rt.frame(DT);
        let mut sel = None;
        rt.update_if(|_, tx| {
            sel = tx.text_selection().map(|s| s.text().to_string());
            false
        });
        assert_eq!(sel, None, "Shift+Down does not select text in preview mode");

        // 2. Partial mouse drag across multiple blocks: from inside block 1 ("First paragraph here.")
        //    through block 2 ("## Two") into block 3 ("Second paragraph here.").
        let [x1, y1, _, h1] = blocks[1];
        let [x3, y3, _, h3] = blocks[3];
        rt.pointer_down(x1 + 35.0, y1 + h1 / 2.0);
        rt.pointer_move(x3 + 65.0, y3 + h3 / 2.0);
        rt.pointer_up(x3 + 65.0, y3 + h3 / 2.0);
        for _ in 0..3 {
            rt.frame(DT);
        }
        rt.update_if(|_, tx| {
            sel = tx.text_selection().map(|s| s.text().to_string());
            false
        });
        assert!(
            sel.as_deref().is_some_and(|t| t.contains("paragraph") && t.contains("Two") && t.contains("Second")),
            "mouse drag selected across multiple blocks: {sel:?}"
        );

        // Ctrl+C copies the selected text.
        let cmd = rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..rune::Mods::default() };
        rt.key(rune::KeyEvent { key: rune::Key::Command('c'), mods: cmd });
        for _ in 0..3 {
            rt.frame(DT);
        }
        let mut toast = None;
        rt.update_if(|s, _| {
            toast = s.reader.toast.as_ref().map(|t| t.0.clone());
            false
        });
        assert_eq!(toast.as_deref(), Some("Copied"), "Ctrl+C copies the mouse selection");

        // Pressing `e` opens the edit sheet containing ALL selected blocks (blocks 1..=3, lines 2..7),
        // with block 0 as before-context and block 4 as after-context.
        rt.key(rune::KeyEvent { key: rune::Key::Text("e".into()), mods: rune::Mods::default() });
        for _ in 0..3 {
            rt.frame(DT);
        }
        let mut sheet_state = None;
        rt.update_if(|s, _| {
            sheet_state = s.sheet().map(|sh| (sh.pick.lines.clone(), sh.pick.before, sh.pick.after, sh.orig.clone()));
            false
        });
        assert_eq!(
            sheet_state,
            Some((2..7, Some(0), Some(4), "First paragraph here.\n\n## Two\n\nSecond paragraph here.".to_string())),
            "`e` opens the edit sheet with every block touched by the selection"
        );
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        for _ in 0..3 {
            rt.frame(DT);
        }

        // 3. Ctrl+A selects all preview text, and Esc clears selection without leaving preview.
        rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd });
        for _ in 0..3 {
            rt.frame(DT);
        }
        rt.update_if(|_, tx| {
            sel = tx.text_selection().map(|s| s.text().to_string());
            false
        });
        assert!(
            sel.as_deref().is_some_and(|t| t.contains("One") && t.contains("Third paragraph here.")),
            "Ctrl+A selects the whole preview: {sel:?}"
        );
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        for _ in 0..3 {
            rt.frame(DT);
        }
        let mut mode_and_sel = (crate::app::Mode::Source, true);
        rt.update_if(|s, tx| {
            mode_and_sel = (s.mode, tx.text_selection().is_some());
            false
        });
        assert_eq!(mode_and_sel, (crate::app::Mode::Preview, false), "first Esc clears selection and stays in preview");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-KEY-03: Fresh Ctrl+A in Preview selects all rendered prose (without prior click/drag),
    /// Ctrl+C copies it cleanly while Ctrl+Shift+A stays one-shot Copy All Markdown, Ctrl+A in
    /// Find selects only the find query, and Reader Help surfaces Shift+F10 alongside Right-click.
    #[test]
    fn p_key_03_ctrl_a_selects_preview_and_help_surfaces_shift_f10() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-pkey03-{}", std::process::id()));
        let md = "# Heading One\n\nFirst **bold** paragraph.\n\n## Section Two\n\nClosing line here.\n";
        let (mut rt, _) = crate::bench::open(&dir, md, crate::app::Mode::Preview);
        rt.on_key = Some(crate::keys::on_key);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let cmd = rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..rune::Mods::default() };
        let cmd_shift = rune::Mods { shift: true, ..cmd };

        // 1. Fresh Ctrl+A with nothing clicked or dragged selects all rendered prose.
        rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd });
        for _ in 0..3 {
            rt.frame(DT);
        }
        let mut sel = None;
        rt.update_if(|_, tx| {
            sel = tx.text_selection().map(|s| s.text().to_string());
            false
        });
        let selected = sel.as_deref().expect("Ctrl+A selects all preview prose");
        assert!(
            selected.contains("Heading One") && selected.contains("First bold paragraph.") && selected.contains("Closing line here."),
            "selected text covers all rendered prose: {selected:?}"
        );
        assert!(!selected.contains("**"), "rendered prose selection omits raw Markdown markers: {selected:?}");

        // 2. Ctrl+C copies the selected prose with "Copied" toast.
        rt.key(rune::KeyEvent { key: rune::Key::Command('c'), mods: cmd });
        for _ in 0..3 {
            rt.frame(DT);
        }
        assert_eq!(rt.state.reader.toast.as_ref().map(|t| t.0.as_str()), Some("Copied"));

        // 3. Ctrl+Shift+A keeps one-shot Copy All Markdown ("Copied the whole note").
        rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd_shift });
        for _ in 0..3 {
            rt.frame(DT);
        }
        assert_eq!(rt.state.reader.toast.as_ref().map(|t| t.0.as_str()), Some("Copied the whole note"));

        // 4. Esc clears selection; Ctrl+A inside Find selects only the Find query, not preview prose.
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        for _ in 0..3 {
            rt.frame(DT);
        }
        rt.key(rune::KeyEvent { key: rune::Key::Command('f'), mods: cmd });
        for _ in 0..3 {
            rt.frame(DT);
        }
        rt.key(rune::KeyEvent { key: rune::Key::Text("bold".into()), mods: rune::Mods::default() });
        rt.key(rune::KeyEvent { key: rune::Key::Right, mods: rune::Mods::default() });
        for _ in 0..3 {
            rt.frame(DT);
        }
        rt.key(rune::KeyEvent { key: rune::Key::Command('a'), mods: cmd });
        for _ in 0..3 {
            rt.frame(DT);
        }
        let mut find_and_preview_sel = ((0, 0), true);
        rt.update_if(|s, tx| {
            find_and_preview_sel = ((s.reader.find.q.anchor, s.reader.find.q.focus), tx.text_selection().is_some());
            false
        });
        assert_eq!(find_and_preview_sel, ((0, 4), false), "Ctrl+A in Find selects query without selecting preview prose");
        rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        for _ in 0..3 {
            rt.frame(DT);
        }

        // 5. Reader Help displays Ctrl+A Select all and Shift+F10 alongside Right-click on reader.block-menu.
        rt.key(rune::KeyEvent { key: rune::Key::Text("?".into()), mods: rune::Mods { shift: true, ..rune::Mods::default() } });
        for _ in 0..5 {
            rt.frame(DT);
        }
        let labels = |rt: &rune::Runtime<crate::app::App>| -> Vec<String> {
            rt.elements()
                .into_iter()
                .filter(|e| !e.exiting && e.path.contains("/help-Find & copy/"))
                .filter_map(|e| if e.role == "kbd" { e.label } else { e.text })
                .collect()
        };
        let find_copy_labels = labels(&rt);
        let ctrl_a = crate::keymap::label_of("Ctrl+A");
        assert!(find_copy_labels.iter().any(|s| s == &ctrl_a), "Reader Help shows {ctrl_a}: {find_copy_labels:?}");
        assert!(find_copy_labels.iter().any(|s| s == "Select all"), "Reader Help shows Select all: {find_copy_labels:?}");
        assert!(find_copy_labels.iter().any(|s| s == "Right-click"), "Reader Help shows Right-click: {find_copy_labels:?}");
        // Shift+F10 is the block menu's alternate: typed in the search, it shows on the row.
        rt.key(rune::KeyEvent { key: rune::Key::Text("shift+f10".into()), mods: rune::Mods::default() });
        for _ in 0..5 {
            rt.frame(DT);
        }
        let found = labels(&rt);
        assert!(
            found.iter().any(|s| s == "⇧ F10") && found.iter().any(|s| s == "Copy or edit a block") && !found.iter().any(|s| s == "Right-click"),
            "Searching shift+f10 shows ⇧ F10 on the block menu row: {found:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// WR-135: a right-click with no selection moves the caret to the click and opens Tarn's
    /// menu with Cut and Copy off; one in the selection keeps it, Cut takes the text out, and
    /// focus is back in the editor after.
    #[test]
    fn wr_135_the_editor_menu_cuts_the_selection() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-edit-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(DT);
        let text = "alpha beta gamma\n";
        rt.update(move |s, tx| {
            s.mode = crate::app::Mode::Source;
            let a = s.active.clone().unwrap();
            s.set_text(&a, text.into());
            s.focus_editor(tx);
            s.cur_edit().set_selection(text.len(), text.len());
        });
        for _ in 0..3 {
            rt.frame(DT);
        }
        let ([x, y, _, _], _) = rt.presented("editor").expect("the editor");
        let (px, py) = (x + 2.0, y + 8.0);
        let right_click = |rt: &mut Runtime<crate::app::App>| {
            rt.secondary_down(px, py);
            rt.secondary_up(px, py);
            for _ in 0..3 {
                rt.frame(DT);
            }
        };
        right_click(&mut rt);
        let mut seen = (false, false, 99);
        rt.update_if(|s, _| {
            let caret = s.cur_edit().focus;
            seen = (s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::Edit(_))), s.edit_menu_selected(), caret);
            false
        });
        assert_eq!(seen, (true, false, 0), "menu open, nothing selected, caret moved to the click");
        rt.update(|s, tx| s.close_layer(tx));
        rt.frame(DT);
        // "alpha" selected; a right-click at its start keeps it.
        rt.update(|s, _| s.cur_edit().set_selection(0, 5));
        rt.frame(DT);
        right_click(&mut rt);
        rt.update_if(|s, _| {
            seen = (s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::Edit(_))), s.edit_menu_selected(), 0);
            false
        });
        assert_eq!(seen, (true, true, 0), "menu open over the selection");
        let (cx, cy) = rt.find("edit-menu/tm-0").expect("Cut");
        rt.pointer_move(cx, cy);
        rt.frame(DT);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        for _ in 0..3 {
            rt.frame(DT);
        }
        rt.key(KeyEvent { key: Key::Text("Z".into()), mods: Mods::default() });
        rt.frame(DT);
        let mut now = String::new();
        let mut open = true;
        rt.update_if(|s, _| {
            now = s.active_text().to_string();
            open = s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::Edit(_)));
            false
        });
        assert!(!open, "the menu closed");
        assert_eq!(now, "Z beta gamma\n", "Cut took \"alpha\" out, and the key after it went to the editor");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

mod note_mode_tests {
    use crate::app::Mode;
    use crate::bench::DT;
    use rune::{Env, Runtime};
    use std::path::PathBuf;

    fn shown(rt: &Runtime<crate::app::App>, key: &str) -> bool {
        rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
    }

    /// Note mode (decision 0011): a note from outside the list opens as a file, in zen and in
    /// preview, as a vault of its own. Leaving zen shows the page with the sidebar collapsed;
    /// the sidebar holds only the Open list. Ctrl+O and links open more notes, each from its
    /// own folder, so two notes of one name stay apart. Folder mode's list, the folder that
    /// opens next, its sidebar, its mode and sync stay as they were.
    #[test]
    fn notes_open_as_files_in_note_mode() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-note-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (notes, loose, other) = (dir.join("notes"), dir.join("loose"), dir.join("other"));
        for d in [&notes, &loose.join("sub"), &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(notes.join("x.md"), "# x").unwrap();
        std::fs::write(loose.join("a.md"), "# loose a\n\nSee [b](b.md).\n").unwrap();
        std::fs::write(loose.join("b.md"), "# loose b").unwrap();
        std::fs::write(loose.join("sub/c.md"), "# c").unwrap();
        std::fs::write(other.join("a.md"), "# other a").unwrap();
        let (loose, other) = (loose.canonicalize().unwrap(), other.canonicalize().unwrap());
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
        let (n, file) = (notes.clone(), loose.join("a.md"));
        rt.update(move |s, tx| {
            s.open_vault(n, tx);
            s.persist.left_open = true;
            s.mode = Mode::Source;
            s.persist.settings.sync.provider = "s3".into();
            s.persist.settings.sync.connected = true;
            assert!(s.start_note(&file));
        });
        for _ in 0..10 {
            rt.frame(DT);
        }
        let listed = |s: &crate::app::App| s.persist.vaults.iter().map(|v| v.path.clone()).collect::<Vec<_>>();
        let (notes2, loose1, a) = (notes.clone(), loose.clone(), loose.join("a.md"));
        rt.update_if(move |s, _| {
            assert!(s.note_mode() && !s.folder_open());
            assert_eq!(s.files().keys().collect::<Vec<_>>(), ["a.md"], "only the note is read");
            assert_eq!(s.notes, [a.clone()]);
            assert!(s.focus && s.mode == Mode::Preview, "it starts in zen, in preview");
            assert!(listed(s).contains(&notes2) && !listed(s).contains(&loose1), "its folder stays out of the list");
            assert_eq!(s.persist.last.as_ref(), Some(&notes2), "the folder that opens next is unchanged");
            assert!(!s.sync_ready() && s.sync_label().is_none(), "Note mode isn't synced");
            false
        });

        // Leaving zen shows the page, the sidebar collapsed; opened, it holds only Open.
        rt.update(|s, tx| s.toggle_focus(tx));
        for _ in 0..60 {
            rt.frame(DT);
        }
        assert!(!shown(&rt, "sidebar"), "the sidebar is collapsed");
        rt.update(|s, tx| s.toggle_left(tx));
        for _ in 0..60 {
            rt.frame(DT);
        }
        let row = crate::folders::row_key("note", &loose.join("a.md").to_string_lossy());
        assert!(shown(&rt, "open-notes") && shown(&rt, &row), "the Open list holds the note");
        // SB-119: the shelf and a footer with the settings button alone; the Open label does
        // not fold.
        for key in ["vault", "side-top", "search", "new-note", "handle", "foot-tags", "side-scroll"] {
            assert!(!shown(&rt, key), "no {key} in Note mode");
        }
        assert!(shown(&rt, "foot-settings") && shown(&rt, "label-shelf"), "the settings button and the Open label show");
        let folds = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("label-shelf")).is_some_and(|e| e.focusable || e.expanded.is_some());
        assert!(!folds, "the Open label does not fold in Note mode");
        let rect = |k: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).map(|e| e.rect).unwrap_or_else(|| panic!("{k}"));
        let (shelf, foot) = (rect("shelf"), rect("side-foot"));
        assert!((shelf[1] + shelf[3] + crate::ui::tokens::space::PX_8 - foot[1]).abs() < 0.5, "the elevated Open card {shelf:?} sits 8 pt above the footer {foot:?}");

        // Edits save to the file; nothing is added to, renamed in, or deleted from its folder.
        rt.update(|s, tx| {
            s.set_text("a.md", "edited, see [b](b.md)".into());
            s.new_note(None, tx);
            s.start_new_folder("", tx);
            s.delete_note();
            s.start_rename(tx);
            assert!(s.renaming.is_none(), "no rename");
            assert!(s.notice.is_some(), "says why");
        });

        // Ctrl+O asks the system for a file; a note of the same name from another folder
        // opens beside the first, in preview, from its own folder.
        rt.update(|s, tx| {
            s.mode = Mode::Source;
            s.quick_open(tx);
            assert!(s.pal().is_none(), "no quick switcher");
        });
        assert!(rt.file_dialog().is_some(), "the file picker is up");
        rt.resolve_file_dialog(Some(other.join("a.md"))).unwrap();
        rt.frame(DT);
        let (a1, a2) = (loose.join("a.md"), other.join("a.md"));
        rt.update_if(move |s, _| {
            assert_eq!(s.notes, [a1.clone(), a2.clone()]);
            assert_eq!(s.note_path().as_ref(), Some(&a2));
            assert_eq!(s.files().get("a.md").map(String::as_str), Some("# other a"), "its own text");
            assert_eq!(s.mode, Mode::Preview, "a newly opened note shows in preview");
            false
        });
        assert_eq!(std::fs::read_to_string(loose.join("a.md")).unwrap(), "edited, see [b](b.md)", "the first note saved on the switch");

        // Back to the first, and a link from it opens its neighbour as one more note.
        let a1 = loose.join("a.md");
        rt.update(move |s, tx| {
            s.open_note(&a1);
            assert_eq!(s.files().get("a.md").map(String::as_str), Some("edited, see [b](b.md)"));
            s.follow("b.md", tx);
        });
        let (b, a2) = (loose.join("b.md"), other.join("a.md"));
        rt.update_if(move |s, _| {
            assert_eq!(s.note_path().as_ref(), Some(&b));
            assert_eq!(s.notes.len(), 3);
            // Closing the note shown shows the one above it (SB-20); closing them all leaves none.
            s.close_note(&b);
            assert_eq!(s.note_path().as_ref(), Some(&a2));
            for n in s.notes.clone() {
                s.close_note(&n);
            }
            assert!(s.notes.is_empty() && s.active.is_none());
            s.flush_all();
            false
        });
        let mut on_disk: Vec<String> = std::fs::read_dir(&loose).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        on_disk.sort();
        assert_eq!(on_disk, ["a.md", "b.md", "sub"], "the folder keeps exactly its files");
        let saved = crate::store::load();
        assert_eq!(saved.last.as_ref(), Some(&notes), "quitting keeps the folder that opens next");
        assert!(saved.left_open && saved.mode == "source", "Folder mode keeps its sidebar and mode: {} {}", saved.left_open, saved.mode);
        assert!(!saved.vaults.iter().any(|v| v.path == loose || v.path == other), "no list entry for a note's folder");
        assert!(!saved.sessions.keys().any(|k| k.contains("loose") || k.contains("other")), "no session for one either");

        // Opening a folder leaves Note mode and brings Folder mode's sidebar and mode back.
        let n: PathBuf = notes.clone();
        rt.update(move |s, tx| {
            s.open_vault(n, tx);
            assert!(s.folder_open() && s.notes.is_empty());
            assert!(s.persist.left_open && s.mode == Mode::Source);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A note that leaves the screen in Note mode keeps its caret, undo history and unlocked
    /// text until it shows again. If the file changed meanwhile, it comes back from disk.
    #[test]
    fn a_note_keeps_its_undo_and_unlock_across_switches() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-note-park-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (one, two) = (dir.join("one"), dir.join("two"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        std::fs::write(one.join("a.md"), "first").unwrap();
        std::fs::write(two.join("a.md"), "other").unwrap();
        let (a, b) = (one.canonicalize().unwrap().join("a.md"), two.canonicalize().unwrap().join("a.md"));
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(DT);
        let set = |s: &mut crate::app::App, key: &str, v: &str| s.field(key, String::new).replace_text(v.to_string());
        let (a1, b1) = (a.clone(), b.clone());
        rt.update(move |s, tx| {
            assert!(s.start_note(&a1));
            s.mode = Mode::Source;
            let e = s.cur_edit();
            e.set_selection(5, 5);
            e.paste(" edit");
            s.after_edit();
            assert_eq!(s.active_text(), "first edit");
            s.ask_lock(tx);
            set(s, "lock-pass", "tiger lily");
            set(s, "lock-repeat", "tiger lily");
            s.lock_note(tx);
            s.wait_lock(tx);
            assert!(s.note_unlocked("a.md"));
            // Away to a note of the same name, and back.
            s.open_note(&b1);
            assert!(!s.note_unlocked("a.md"), "the other note isn't unlocked by the first one's key");
            assert_eq!(s.active_text(), "other");
            s.open_note(&a1);
            assert!(s.note_unlocked("a.md"), "still unlocked");
            assert_eq!(s.active_text(), "first edit");
            s.cur_edit().undo();
            assert_eq!(s.cur_edit().text, "first", "the undo history came back");
            s.after_edit();
        });

        // Changed outside while away: it comes back from disk, its history gone.
        let (a2, b2) = (a.clone(), b.clone());
        rt.update(move |s, _| {
            s.open_note(&b2);
            s.flush_all();
            std::fs::write(&a2, "changed outside").unwrap();
            s.open_note(&a2);
            assert!(!s.note_unlocked("a.md"));
            assert_eq!(s.active_text(), "changed outside");
            s.cur_edit().undo();
            assert_eq!(s.cur_edit().text, "changed outside", "no history from before");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Edits save on their own 0.5 s later, with no Ctrl+S, in both modes (WR-141).
    #[test]
    fn edits_autosave_in_both_modes() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-autosave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (folder, loose) = (dir.join("folder"), dir.join("loose"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&loose).unwrap();
        std::fs::write(folder.join("f.md"), "folder").unwrap();
        std::fs::write(loose.join("n.md"), "note").unwrap();
        // SAFETY: the ENV lock keeps other tests that read these variables out.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
        let saved_by_itself = |rt: &mut Runtime<crate::app::App>, file: &std::path::Path, want: &str| {
            for _ in 0..60 {
                rt.frame(DT);
            }
            let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while std::fs::read_to_string(file).unwrap() != want && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(std::fs::read_to_string(file).unwrap(), want, "{} saved by itself", file.display());
        };
        let f = folder.clone();
        rt.update(move |s, tx| {
            s.open_vault(f, tx);
            s.open_file("f.md", None, tx);
            s.set_text("f.md", "folder edited".into());
        });
        saved_by_itself(&mut rt, &folder.join("f.md"), "folder edited");
        let n = loose.join("n.md");
        rt.update(move |s, _| {
            assert!(s.start_note(&n) && s.note_mode());
            s.set_text("n.md", "note edited".into());
        });
        saved_by_itself(&mut rt, &loose.join("n.md"), "note edited");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Folding a board column glides it in place to its rail (BRD-033): its host keeps its place
    /// in the row and narrows from the column's width to the rail's while the next column glides
    /// left after it; unfolding widens it back the same way while the next column glides right.
    #[test]
    fn board_column_fold_and_unfold_glide_in_place() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-fold-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let note = "---\nkanban-plugin: board\n---\n\n# Sprint\n\n## Todo\n\n- [ ] Alpha #ui\n\n## Doing\n\n- [ ] Beta #docs\n\n## Done\n\n- [x] Gamma #ux\n";
        std::fs::write(dir.join("board.md"), note).unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
        rt.on_key = Some(crate::keys::on_key);
        let d = dir.clone();
        rt.update(move |s, tx| {
            s.open_vault(d, tx);
            s.open_file("board.md", None, tx);
            s.persist.right_open = false;
        });
        for _ in 0..30 {
            rt.frame(DT);
        }

        let (doing_id, done_id) = {
            let (t, m) = rt.state.board_model();
            (m.columns[1].key_id(&t), m.columns[2].key_id(&t))
        };
        let host = |rt: &Runtime<crate::app::App>, id: u64| {
            let key = format!("board-col-host:{id}");
            let e = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting).expect("column host");
            (e.rect, e.target)
        };
        let (open, _) = host(&rt, doing_id);
        let (done_open, _) = host(&rt, done_id);
        let rail_w = crate::page::BOARD_RAIL_W;

        // 1. Fold: Doing's host stays where it is and narrows toward the rail's width while
        //    Done glides left after it, rather than either one jumping.
        rt.update(|s, tx| {
            s.board_select(doing_id);
            s.board_toggle_fold_column(doing_id, tx);
        });
        rt.frame(DT);
        rt.frame(DT);
        let (rect, target) = host(&rt, doing_id);
        assert_eq!(target[2], rail_w, "the host's frame lands at the rail's width");
        assert!((rect[0] - open[0]).abs() < 0.5, "the rail keeps the column's place: {rect:?} vs {open:?}");
        assert!(rect[2] > rail_w + 2.0 && rect[2] < open[2] - 2.0, "mid-glide width between column and rail: {rect:?}");
        let (done_rect, done_target) = host(&rt, done_id);
        assert!(done_rect[0] > done_target[0] + 2.0 && done_rect[0] < done_open[0], "Done glides left: {done_rect:?} -> {done_target:?}");
        for _ in 0..40 {
            rt.frame(DT);
        }
        let (rest, _) = host(&rt, doing_id);
        assert_eq!(rest[2], rail_w);
        let (done_rest, _) = host(&rt, done_id);
        assert!((done_rest[0] - (done_open[0] - (open[2] - rail_w))).abs() < 0.5, "Done ends one column's width minus a rail further left");

        // 2. Unfold: the host widens back from the rail while Done glides right again.
        rt.update(|s, tx| s.board_toggle_fold_column(doing_id, tx));
        rt.frame(DT);
        rt.frame(DT);
        let (rect, target) = host(&rt, doing_id);
        assert_eq!(target[2], open[2], "the host's frame lands at the column's width");
        assert!(rect[2] > rail_w + 2.0 && rect[2] < open[2] - 2.0, "mid-glide width between rail and column: {rect:?}");
        let (done_rect, done_target) = host(&rt, done_id);
        assert!(done_rect[0] < done_target[0] - 2.0, "Done glides right: {done_rect:?} -> {done_target:?}");
        for _ in 0..40 {
            rt.frame(DT);
        }
        assert_eq!(host(&rt, doing_id).0, open, "the column is back where and as wide as it was");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Dragging a tag row in the Kanban Tags dropdown shows an animated sliding dashed dropzone
    /// (`board-tag-slot`) and lifted row overlay (`board-tag-held`), and commits the new order
    /// on release.
    #[test]
    fn board_tags_dropdown_drag_animates_sliding_dropzone() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-tag-dropzone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let note = "---\nkanban-plugin: board\n---\n\n# Sprint\n\n## Todo\n\n- [ ] One #ui\n- [ ] Two #docs\n- [ ] Three #ux\n";
        std::fs::write(dir.join("board.md"), note).unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
        let d = dir.clone();
        rt.update(move |s, tx| {
            s.open_vault(d, tx);
            s.open_file("board.md", None, tx);
            s.board_toggle_tags_menu(tx);
        });
        for _ in 0..20 {
            rt.frame(DT);
        }

        let rect_of = |rt: &Runtime<crate::app::App>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| e.rect)
        };
        let ui_r = rect_of(&rt, "board-tag-row:ui").expect("ui row laid out");
        let ux_r = rect_of(&rt, "board-tag-row:ux").expect("ux row laid out");
        let cx = ui_r[0] + 24.0;
        let start_y = ui_r[1] + ui_r[3] * 0.5;
        let end_y = ux_r[1] + ux_r[3] * 0.85;

        // Begin dragging `#ui` slightly to activate the dropzone at index 0.
        rt.pointer_move(cx, start_y);
        rt.pointer_down(cx, start_y);
        rt.frame(DT);
        rt.pointer_move(cx, start_y + 8.0);
        rt.frame(DT);
        rt.frame(DT);
        let slot_start = rect_of(&rt, "board-tag-slot").expect("board-tag-slot visible during drag");
        assert!(rect_of(&rt, "board-tag-held").is_some(), "lifted tag overlay visible during drag");

        // Drag down past `#ux`: the dropzone slides down toward the bottom slot.
        rt.pointer_move(cx, end_y);
        for _ in 0..25 {
            rt.frame(DT);
        }
        let slot_end = rect_of(&rt, "board-tag-slot").expect("board-tag-slot stays mounted");
        assert!(
            slot_end[1] > slot_start[1] + 40.0,
            "dropzone should slide down to target slot: start={slot_start:?} end={slot_end:?}",
        );

        // Release commits the reorder and clears the dropzone overlay.
        rt.pointer_up(cx, end_y);
        for _ in 0..10 {
            rt.frame(DT);
        }
        assert!(rect_of(&rt, "board-tag-slot").is_none(), "dropzone clears on release");
        assert!(rect_of(&rt, "board-tag-held").is_none(), "lifted row clears on release");
        let (t, m) = rt.state.board_model();
        let ordered = rt.state.board_ordered_tags(&t, &m);
        assert_eq!(ordered, vec!["docs".to_string(), "ux".to_string(), "ui".to_string()]);
        assert!(rt.state.board_tag_is_visible("ui"), "dragging a tag must not toggle its checkbox");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

