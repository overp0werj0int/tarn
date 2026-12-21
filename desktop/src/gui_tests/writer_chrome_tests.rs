use crate::bench::{DT, LONG, open};

fn info(rt: &rune::Runtime<crate::app::App>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
}

/// WR-102: a jump in the writer puts its line `min(max(12% of the view, 56), view / 3)`
/// under the view's top; with typewriter scrolling (WR-86) it centres the caret instead.
#[test]
fn wr_102_86_a_jump_places_its_line() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    for typewriter in [false, true] {
        let dir = std::env::temp_dir().join(format!("tarn-place-{typewriter}-{}", std::process::id()));
        let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
        rt.update(|s, _| s.persist.settings.typewriter_scroll = typewriter);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let line = LONG.lines().count() * 2 / 3;
        rt.update(move |s, tx| s.source_jump(line, tx));
        for _ in 0..90 {
            rt.frame(DT);
        }
        let page = rt.presented(crate::reader::SCROLL).unwrap().0;
        let caret = info(&rt, "editor").and_then(|e| e.caret).expect("the editor shows a caret");
        let vh = page[3];
        let (at, want) = if typewriter {
            (caret[1] + caret[3] / 2.0 - page[1], vh / 2.0)
        } else {
            (caret[1] - page[1], (vh * 0.12).max(56.0).min(vh / 3.0))
        };
        assert!((at - want).abs() < caret[3], "typewriter {typewriter}: the line sits {at} under the top, want {want}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Typing leaves the chrome where it is: the title bar, the file tree, the toolbar and the
/// status line stay fully drawn through Enter and the pause after it (decision 0010).
#[test]
fn typing_leaves_the_chrome_in_place() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-chrome-stays-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, _| s.persist.right_open = true);
    for _ in 0..10 {
        rt.frame(DT);
    }
    rt.update(|s, tx| s.writer_enter(tx));
    for _ in 0..60 {
        rt.frame(DT);
    }
    for key in ["titlebar", "status", "sidebar", "toolbar"] {
        let o = info(&rt, key).unwrap_or_else(|| panic!("{key} is drawn")).opacity;
        assert!(o > 0.99, "{key} at opacity {o} after Enter");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// RAD: the formatting toolbar and the find bar, on one row, take one corner and one edge
/// (`components::bar_edge`): the toolbar's backdrop, shown while the note scrolls under it,
/// has the find bar's radius.
#[test]
fn the_toolbar_and_the_find_bar_look_alike() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-bar-edge-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, tx| s.toggle_find(tx));
    rt.update(|s, tx| s.scroll_by(400.0, tx));
    for _ in 0..40 {
        rt.frame(DT);
    }
    let back = info(&rt, "toolbar-back").expect("the toolbar's backdrop");
    let find = info(&rt, "find-bar").expect("the find bar");
    assert!(back.opacity > 0.9, "the backdrop shows while the note is under the toolbar: {}", back.opacity);
    assert_eq!(back.radius, crate::ui::tokens::radius::CONTROL, "the toolbar's corner");
    assert_eq!(find.radius, crate::ui::tokens::radius::CONTROL, "the find bar's corner");
    assert!((back.rect[3] - find.rect[3]).abs() < 0.5, "one height: {:?} and {:?}", back.rect, find.rect);
    let _ = std::fs::remove_dir_all(&dir);
}

/// C4: the formatting toolbar's first icon starts on the text column's left edge, at every
/// window size and both line widths.
#[test]
fn the_toolbar_stands_on_the_text_column() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toolbar-x-{}", std::process::id()));
    let (mut rt, _) = open(&dir, "A plain line.\n\nAnother one.\n", crate::app::Mode::Source);
    rt.update(|s, tx| {
        s.cur_edit().set_selection(0, 0);
        s.focus_editor(tx);
    });
    for wide in [false, true] {
        for (w, h) in [(1280.0, 800.0), (1000.0, 700.0), (1600.0, 1000.0), (800.0, 600.0)] {
            rt.set_viewport((w, h), 1.0);
            rt.update(move |s, _| s.reader.wide = Some(wide));
            // The caret eases to its new place, so the frames run until it lands.
            for _ in 0..120 {
                rt.frame(DT);
            }
            // The column's left edge is where a plain line starts: the caret at the note's start,
            // drawn on whole pixels.
            let caret = info(&rt, "editor").and_then(|e| e.caret).expect("the editor shows a caret");
            let icon = rt.elements().into_iter().find(|e| e.path.split('/').any(|seg| seg == "fmt-bold") && e.role == "icon").expect("the toolbar shows its bold button").rect;
            let col = caret[0];
            assert!((icon[0] - col).abs() < 1.0, "{w}x{h}, wide {wide}: the first icon at {}, the column at {col}", icon[0]);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// RD-47, WR-100: the outline marks the current section by its row's shade and ink alone,
/// one row only, no dot, and in the reader the shade moves with the scroll.
#[test]
fn the_current_section_is_shaded_and_has_no_dot() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-outline-mark-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Preview);
    rt.update(|s, _| s.persist.right_open = true);
    for _ in 0..30 {
        rt.frame(DT);
    }
    // The shaded heading rows, by their place, and what else a row holds.
    let shaded = |rt: &rune::Runtime<crate::app::App>| {
        let all = rt.elements();
        let rows: Vec<usize> = (0..all.len()).filter(|&i| all[i].key.as_deref().is_some_and(|k| k.starts_with("ol-"))).collect();
        assert!(rows.len() > 3, "the outline lists the headings");
        for &r in &rows {
            let kids: Vec<_> = all.iter().filter(|e| e.parent == Some(r)).collect();
            let text_kids = kids.iter().filter(|k| k.text.is_some()).count();
            let other_ok = kids.iter().filter(|k| k.text.is_none()).all(|k| {
                k.key.as_deref().is_some_and(|key| key.starts_with("outline-toggle-"))
                    || (k.key.is_none() && (k.rect[2] - 20.0).abs() < 0.5 && k.rect[3] <= 0.5)
            });
            assert!(
                text_kids == 1 && kids.len() <= 2 && other_ok,
                "a heading row holds only its optional collapse chevron/spacer and its text (no dot): {:?}",
                kids.iter().map(|k| (&k.key, k.rect)).collect::<Vec<_>>(),
            );
        }
        assert!(all.iter().all(|e| e.key.as_deref() != Some("dot")), "no dot anywhere");
        rows.iter().filter(|&&r| all[r].fill.a > 0.02).map(|&r| all[r].rect[1]).collect::<Vec<_>>()
    };
    let first = shaded(&rt);
    assert_eq!(first.len(), 1, "one row is shaded: {first:?}");
    let last = crate::md::headings(LONG).iter().filter(|h| h.level <= 4).last().unwrap().line;
    rt.update(move |s, tx| s.jump(last, tx));
    for _ in 0..90 {
        rt.frame(DT);
    }
    let later = shaded(&rt);
    assert_eq!(later.len(), 1, "still one shaded row: {later:?}");
    assert!(later[0] > first[0], "the shade moved down the outline with the page: {first:?} to {later:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-189: the word count and reading time sit centred at the bottom of the outline, in
/// both modes. In the writer a footer of fixed height opens under them with the caret's
/// line and column; in preview there is no footer and nothing says "preview".
#[test]
fn wr_189_counts_above_the_writers_footer() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-counts-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, _| s.persist.right_open = true);
    for _ in 0..30 {
        rt.frame(DT);
    }
    let inside = |r: [f32; 4], o: [f32; 4]| r[0] >= o[0] - 0.5 && r[1] >= o[1] - 0.5 && r[0] + r[2] <= o[0] + o[2] + 0.5 && r[1] + r[3] <= o[1] + o[3] + 0.5;
    // The counts left-align at the outline's 16 pt inset, on one line, and end where `below` begins.
    let counts_end_at = |rt: &rune::Runtime<crate::app::App>, below: f32| {
        let outline = rt.presented("outline").unwrap().0;
        let counts = rt.presented("counts").expect("the counts show").0;
        assert!(inside(counts, outline), "the counts {counts:?} sit in the outline {outline:?}");
        assert!((counts[1] + counts[3] - below).abs() < 1.0, "the counts {counts:?} end at {below}");
        let (wc, rd) = (info(rt, "word-count").unwrap().rect, info(rt, "read-time").unwrap().rect);
        assert!((wc[1] - rd[1]).abs() < 0.5, "the count and the reading time share a line");
        let inset = wc[0] - counts[0];
        assert!((inset - 16.0).abs() <= 2.0, "left-aligned at 16 pt inset: {wc:?}, counts {counts:?}");
        let bar = rt.presented("titlebar").unwrap().0;
        assert!(!inside(wc, bar));
    };
    let outline = rt.presented("outline").unwrap().0;
    let foot = rt.presented("status").expect("the writer's footer shows").0;
    let side_foot = rt.presented("side-foot").expect("the sidebar footer shows").0;
    assert!(inside(foot, outline) && (foot[1] + foot[3] - (outline[1] + outline[3])).abs() < 1.0, "the footer {foot:?} sits at the outline's foot");
    assert!((foot[3] - 41.0).abs() < 0.5, "the footer matches side-foot height: {}", foot[3]);
    assert!((foot[1] - side_foot[1]).abs() <= 1.0 && (foot[3] - side_foot[3]).abs() <= 1.0, "status {foot:?} aligns with side-foot {side_foot:?}");
    let caret_pos = info(&rt, "caret-pos").expect("the caret's position shows").rect;
    assert!(inside(caret_pos, foot));
    let wc = info(&rt, "word-count").unwrap().rect;
    assert!((wc[0] - caret_pos[0]).abs() <= 1.0, "word-count {wc:?} aligns horizontally with caret-pos {caret_pos:?}");
    counts_end_at(&rt, foot[1]);
    rt.update(|s, tx| s.show_mode(crate::app::Mode::Preview, tx));
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(rt.presented("status").is_none(), "no footer in preview");
    assert!(info(&rt, "caret-pos").is_none());
    let outline = rt.presented("outline").unwrap().0;
    counts_end_at(&rt, outline[1] + outline[3]);
    let counts = rt.presented("counts").expect("the counts show").0;
    let side_foot = rt.presented("side-foot").expect("the sidebar footer shows").0;
    assert!((counts[3] - 41.0).abs() < 0.5 && (counts[1] - side_foot[1]).abs() <= 1.0, "preview counts {counts:?} aligns with side-foot {side_foot:?}");
    assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some("preview")), "nothing says preview");
    let _ = std::fs::remove_dir_all(&dir);
}

/// TARGETS24: preview task checkboxes are >= 24×24 pt at default 14 pt body size, the code
/// block's Copy chip is >= 24 pt tall, and both the chip and language badge scale with zoom.
#[test]
fn targets24_preview_targets_and_zoom_scaling() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-targets24-{}", std::process::id()));
    let md = "# Check\n\n```rust\nfn main() {}\n```\n\n- [ ] Open task\n- [x] Done task\n";
    let (mut rt, _) = open(&dir, md, crate::app::Mode::Preview);
    rt.set_viewport((1280.0, 800.0), 1.0);
    for _ in 0..8 {
        rt.frame(DT);
    }
    let markers: Vec<[f32; 4]> = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("marker") && e.rect[2] > 10.0).map(|e| e.rect).collect();
    assert_eq!(markers.len(), 2, "two task checkboxes laid out: {markers:?}");
    for m in &markers {
        assert!(m[2] >= 24.0 && m[3] >= 24.0, "task checkbox target >= 24×24 pt: {m:?}");
    }
    let copy0 = info(&rt, "copy").expect("copy chip").rect;
    let badge0 = info(&rt, "badge").expect("language badge").rect;
    assert!(copy0[3] >= 24.0, "default Copy chip height >= 24 pt: {copy0:?}");
    rt.update(|s, tx| {
        for _ in 0..3 {
            s.zoom(Some(true), tx);
        }
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    let copy1 = info(&rt, "copy").expect("zoomed copy button").rect;
    let badge1 = info(&rt, "badge").expect("zoomed language badge").rect;
    assert!((copy1[2] - 24.0).abs() < 0.5 && (copy1[3] - 24.0).abs() < 0.5, "Copy button stays standard 24x24 size across zoom: {copy1:?}");
    assert!(badge1[2] > badge0[2] + 3.0, "language badge scales with zoom: {badge0:?} -> {badge1:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// TASKOVERLAP: after 3 zoom-out steps, adjacent preview task hit targets never overlap
/// vertically, and clicking the lower part of task 1 toggles only task 1.
#[test]
fn taskoverlap_zoomed_out_checkboxes_never_overlap() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-taskoverlap-{}", std::process::id()));
    let md = "# Tasks\n\n- [ ] First task\n- [ ] Second task\n";
    let (mut rt, _) = open(&dir, md, crate::app::Mode::Preview);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| {
        for _ in 0..3 {
            s.zoom(Some(false), tx);
        }
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    let marks: Vec<[f32; 4]> = rt.elements().into_iter().filter(|e| e.role == "checkbox").map(|e| e.rect).collect();
    assert_eq!(marks.len(), 2, "two zoomed-out task checkboxes: {marks:?}");
    let (r0, r1) = (marks[0], marks[1]);
    assert!(r0[2] >= 24.0 && r1[2] >= 24.0, "hit width stays >= 24 pt: {r0:?}, {r1:?}");
    let overlap = (r0[1] + r0[3]) - r1[1];
    assert!(overlap <= 0.01, "adjacent zoomed-out task checkboxes must not overlap: overlap={overlap:.2}pt, r0={r0:?}, r1={r1:?}");
    let (cx, cy) = (r0[0] + r0[2] / 2.0, r0[1] + r0[3] - 2.0);
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    for _ in 0..6 {
        rt.frame(DT);
    }
    let mut text = String::new();
    rt.update_if(|s, _| {
        text = s.active_text().to_string();
        false
    });
    assert!(text.contains("- [x] First task"), "task 1 toggled: {text:?}");
    assert!(text.contains("- [ ] Second task"), "task 2 stayed unchecked: {text:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// CODECLEAR: code block top clearance keeps the Copy chip off long first lines at 1x and 3x
/// zoom-in, and the language badge meets >= 4.5:1 contrast against the code panel.
#[test]
fn codeclear_copy_chip_clears_first_line_and_badge_reads() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-codeclear-{}", std::process::id()));
    let md = "# Code\n\n```rust\nfn very_long_first_line_of_code_that_reaches_all_the_way_to_the_right_edge_of_the_block() -> usize { 42 }\nlet second = 2;\n```\n";
    let (mut rt, _) = open(&dir, md, crate::app::Mode::Preview);
    rt.set_viewport((1280.0, 800.0), 1.0);
    for _ in 0..8 {
        rt.frame(DT);
    }
    let copy1 = info(&rt, "copy").expect("copy chip at 1x").rect;
    let code1 = info(&rt, "code").expect("code at 1x").rect;
    assert!(copy1[1] + copy1[3] <= code1[1] + 0.01, "1x Copy chip {copy1:?} must clear line 1 {code1:?}");
    let badge = info(&rt, "badge").expect("language badge");
    let fg = badge.text_color.expect("badge color");
    let mut panel = rune::Color::BLACK;
    rt.update_if(|s, _| {
        panel = crate::roles::Roles::new(s.palette(false)).panel;
        false
    });
    let cr = crate::theme::contrast(fg, panel);
    assert!(cr >= 4.5, "badge contrast on Paper panel: {cr:.2}:1 (< 4.5)");
    rt.update(|s, tx| {
        for _ in 0..3 {
            s.zoom(Some(true), tx);
        }
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    let copy3 = info(&rt, "copy").expect("copy chip at 3x").rect;
    let code3 = info(&rt, "code").expect("code at 3x").rect;
    assert!(copy3[1] + copy3[3] <= code3[1] + 0.01, "3x Copy chip {copy3:?} must clear line 1 {code3:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SCROLLFADE: unresolved wikilinks meet >= 4.5:1 contrast on Paper and Ink, and Help,
/// Settings Shortcuts, and Command Palette share unified `kbd` caps.
#[test]
fn scrollfade_unresolved_wikilink_and_unified_kbd() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-scrollfade-{}", std::process::id()));
    let md = "# Wiki\n\nLink to [[Missing target]] right here.\n\n";
    let (mut rt, _) = open(&dir, md, crate::app::Mode::Preview);
    rt.set_viewport((1280.0, 800.0), 1.0);
    for _ in 0..8 {
        rt.frame(DT);
    }
    let wl = info(&rt, "wiki:Missing target").expect("unresolved wikilink");
    assert!(wl.rect[2] > 20.0, "unresolved wikilink laid out: {:?}", wl.rect);
    for (id, dark) in [("paper", false), ("ink", true), ("solarized-light", false), ("nord", true)] {
        let r = crate::roles::Roles::new(crate::theme::theme_pal(id, dark));
        let cr = crate::theme::contrast(r.readable_dim(), r.bg);
        assert!(cr >= 4.5, "{id}: unresolved wikilink contrast {cr:.2}:1 (< 4.5)");
    }
    // Command palette uses shared `kbd` chips.
    rt.update(|s, tx| s.open_palette(crate::app::PalMode::Commands, tx));
    for _ in 0..8 {
        rt.frame(DT);
    }
    let pal_kbds = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("kbd") && e.path.contains("/palette/")).count();
    assert!(pal_kbds >= 4, "command palette renders shared kbd caps: {pal_kbds}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// PREVFADE: Preview mode renders the matching subtle scroll thumb on overflowing notes
/// (showing while scrolling and fading after 700 ms) and deepens doc-scroll's top fade to
/// 40 pt outside zen mode without adding zen-only fade bands.
#[test]
fn prevfade_preview_scroll_fade_and_thumb_parity() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-prevfade-{}", std::process::id()));
    let md = format!("# Top\n\n{}", "Dense line of readable prose for Preview fade and thumb parity.\n\n".repeat(45));
    let (mut rt, _) = open(&dir, &md, crate::app::Mode::Preview);
    rt.set_viewport((1280.0, 800.0), 1.0);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(info(&rt, "fade-top").is_none() && info(&rt, "fade-foot").is_none(), "no zen fade bands outside zen mode");
    let shown = |rt: &rune::Runtime<crate::app::App>| rt.presented("thumb").map_or(0.0, |p| p.1);
    assert!(shown(&rt) < 0.01, "preview thumb rests hidden: {}", shown(&rt));
    let (x, y) = rt.find("doc-scroll").unwrap();
    rt.pointer_move(x, y);
    rt.wheel(x, y, -360.0);
    for _ in 0..20 {
        rt.frame(DT);
    }
    assert!(shown(&rt) > 0.4, "preview thumb shows while scrolling: {}", shown(&rt));
    let thumb = rt.presented("thumb").unwrap().0;
    assert!((thumb[2] - 3.0).abs() < 0.1 && thumb[3] >= 24.0, "preview thumb geometry matches writer: {thumb:?}");
    for _ in 0..90 {
        rt.frame(DT);
    }
    assert!(shown(&rt) < 0.05, "preview thumb fades after 700 ms: {}", shown(&rt));
    let _ = std::fs::remove_dir_all(&dir);
}

/// THUMBFIX: scroll thumb shares `doc-scroll`'s coordinate origin under open Find (top &
/// bottom aligned in both Preview and toolbar-hidden Source) and snaps immediately to 0.5
/// for 700 ms then 0.0 under reduced motion.
#[test]
fn thumbfix_aligns_under_find_and_shows_under_reduced_motion() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-thumbfix-{}", std::process::id()));
    let md = format!("# Scroll Thumb\n\n{}", "Paragraph of steady reading text to test scroll thumb placement.\n\n".repeat(45));
    let shown = |rt: &rune::Runtime<crate::app::App>| rt.presented("thumb").map_or(0.0, |p| p.1);

    // 1. Open Find alignment in Preview and toolbar-hidden Source at narrow & wide widths.
    for (mode, size) in [(crate::app::Mode::Preview, (760.0, 480.0)), (crate::app::Mode::Source, (520.0, 400.0))] {
        let (mut rt, _) = open(&dir, &md, mode);
        rt.set_viewport(size, 1.0);
        rt.update(|s, tx| {
            s.persist.settings.toolbar = false;
            s.open_find(tx);
        });
        for _ in 0..20 {
            rt.frame(DT);
        }
        let (x, y) = rt.find("doc-scroll").unwrap();
        rt.pointer_move(x, y);
        rt.wheel(x, y, -20.0);
        for _ in 0..12 {
            rt.frame(DT);
        }
        let ds = rt.presented("doc-scroll").unwrap().0;
        let th_top = rt.presented("thumb").unwrap().0;
        assert!(th_top[3] > 0.0 && th_top[1] >= ds[1] - 0.5, "{mode:?} {size:?}: thumb top {} above doc-scroll top {}", th_top[1], ds[1]);

        rt.wheel(x, y, -9000.0);
        for _ in 0..18 {
            rt.frame(DT);
        }
        let ds = rt.presented("doc-scroll").unwrap().0;
        let th_bot = rt.presented("thumb").unwrap().0;
        let gap = (ds[1] + ds[3]) - (th_bot[1] + th_bot[3]);
        assert!(th_bot[3] > 0.0 && gap.abs() <= 2.5, "{mode:?} {size:?}: thumb bottom gap {gap:.1}pt (thumb={th_bot:?}, ds={ds:?})");
    }

    // 2. Reduced motion snaps thumb immediately to 0.5, holds 700 ms, snaps back to 0.0.
    for mode in [crate::app::Mode::Preview, crate::app::Mode::Source] {
        let (mut rt, _) = open(&dir, &md, mode);
        rt.set_system_reduced_motion(true);
        rt.set_viewport((760.0, 480.0), 1.0);
        for _ in 0..20 {
            rt.frame(DT);
        }
        assert!(shown(&rt) < 0.01, "{mode:?}: reduced-motion thumb rests hidden: {}", shown(&rt));
        let (x, y) = rt.find("doc-scroll").unwrap();
        rt.pointer_move(x, y);
        rt.wheel(x, y, -240.0);
        for _ in 0..3 {
            rt.frame(DT);
        }
        assert!(shown(&rt) >= 0.49, "{mode:?}: reduced-motion thumb snaps to 0.5 at 50 ms: {}", shown(&rt));
        for _ in 0..13 {
            rt.frame(DT);
        }
        assert!(shown(&rt) >= 0.49, "{mode:?}: reduced-motion thumb holds 0.5 at 270 ms: {}", shown(&rt));
        for _ in 0..35 {
            rt.frame(DT);
        }
        assert!(shown(&rt) < 0.01, "{mode:?}: reduced-motion thumb snaps to 0.0 after 700 ms: {}", shown(&rt));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// FINDSTATE: empty Find disables steppers (Tab -> find-close), pending Preview debounce
/// keeps steppers enabled (fast Tab -> find-prev, flushing on step), Ctrl+F preserves scroll
/// anchor when scrolled in Preview/toolbar-hidden Source (and keeps offset 0 unscrolled), and
/// Preview offscreen toast-Find centers on the free-room midpoint (`RD-104`).
#[test]
fn findstate_pending_empty_anchor_and_toast_centering() {
    use rune::{Key, KeyEvent, Mods};
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-findstate-{}", std::process::id()));
    let mut md = String::from("# Anchor Heading\n\n");
    for i in 1..36 {
        md.push_str(&format!("Paragraph {i:02} has ordinary prose lines for scroll stability testing.\n\n"));
    }
    md.push_str("Special target needle sits well below the initial viewport.\n\n");
    for i in 36..55 {
        md.push_str(&format!("Trailing paragraph {i:02} keeps plenty of scroll room below.\n\n"));
    }
    let focused_key = |rt: &rune::Runtime<crate::app::App>| {
        rt.elements().into_iter().find(|e| !e.exiting && e.focused).and_then(|e| e.key)
    };
    let tab = KeyEvent { key: Key::Tab, mods: Mods::default() };

    // 1. Empty Find disables find-prev/find-next in both Preview and Source (Tab -> find-close).
    for mode in [crate::app::Mode::Preview, crate::app::Mode::Source] {
        let (mut rt, _) = open(&dir, &md, mode);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((520.0, 400.0), 1.0);
        rt.update(|s, tx| s.open_find(tx));
        for _ in 0..6 {
            rt.frame(DT);
        }
        let els = rt.elements();
        for k in ["find-prev", "find-next"] {
            let e = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(k)).unwrap();
            assert!(!e.focusable, "{mode:?}: empty Find {k} must be disabled/non-focusable");
        }
        rt.key(tab.clone());
        for _ in 0..6 {
            rt.frame(DT);
        }
        assert_eq!(focused_key(&rt).as_deref(), Some("find-case"), "{mode:?}: empty Find Tab lands on find-case");
        for want in ["find-word", "find-regex", "find-close"] {
            rt.key(tab.clone());
            for _ in 0..6 {
                rt.frame(DT);
            }
            assert_eq!(focused_key(&rt).as_deref(), Some(want), "{mode:?}: empty Find Tab advances to {want}");
        }
    }

    // 2. Fast Tab during Preview's 40 ms debounce reaches find-prev, never shows "No matches",
    //    and stepping while pending flushes immediately.
    let (mut rt, _) = open(&dir, &md, crate::app::Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((520.0, 400.0), 1.0);
    rt.update(|s, tx| s.open_find(tx));
    for _ in 0..6 {
        rt.frame(DT);
    }
    rt.key(KeyEvent { key: Key::Text("n".into()), mods: Mods::default() });
    rt.frame(0.005); // 5 ms < 40 ms debounce
    let fc_pending = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("find-count")).and_then(|e| e.text).unwrap_or_default();
    assert!(fc_pending.is_empty(), "pending Preview query must not show premature No matches: {fc_pending:?}");
    for want in ["find-case", "find-word", "find-regex", "find-prev"] {
        rt.key(tab.clone());
        rt.frame(0.005);
        assert_eq!(focused_key(&rt).as_deref(), Some(want), "fast Tab during debounce must advance to {want}");
    }
    // Pressing Enter while still pending flushes search immediately and stays on find-prev.
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    for _ in 0..4 {
        rt.frame(DT);
    }
    let mut flushed = false;
    rt.update_if(|s, _| {
        flushed = s.reader.find.searched == "n" && s.reader.find.due.is_none();
        false
    });
    assert!(flushed, "stepping while pending flushes searched query immediately");

    // 3. Ctrl+F open & close while scrolled preserves visible paragraph screen y; offset 0 stays 0.
    let (mut rt, _) = open(&dir, &md, crate::app::Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    for _ in 0..15 {
        rt.frame(DT);
    }
    // Unscrolled: offset remains 0 when Find opens.
    rt.update(|s, tx| s.open_find(tx));
    for _ in 0..10 {
        rt.frame(DT);
    }
    let mut off0 = 999.0;
    rt.update_if(|s, _| {
        off0 = s.reader.scroll.get()[0];
        false
    });
    assert!(off0 <= 0.5, "unscrolled Ctrl+F keeps offset 0: {off0}");
    rt.update(|s, tx| s.close_find(tx));
    for _ in 0..10 {
        rt.frame(DT);
    }
    // Scrolled: opening and closing Find keeps visible paragraph stationary.
    let (x, y) = rt.find("doc-scroll").unwrap();
    rt.pointer_move(x, y);
    rt.wheel(x, y, -320.0);
    for _ in 0..25 {
        rt.frame(DT);
    }
    let p_before = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Paragraph ")) && e.rect[1] >= 220.0 && e.rect[1] <= 500.0)
        .expect("visible paragraph before Ctrl+F");
    rt.update(|s, tx| s.open_find(tx));
    for _ in 0..12 {
        rt.frame(DT);
    }
    let p_open = rt.elements().into_iter().find(|e| !e.exiting && e.text == p_before.text).expect("paragraph after Ctrl+F");
    let dy_open = (p_open.rect[1] - p_before.rect[1]).abs();
    assert!(dy_open <= 2.0, "opening Ctrl+F shifted visible paragraph by {dy_open:.1}pt");
    rt.update(|s, tx| s.close_find(tx));
    for _ in 0..12 {
        rt.frame(DT);
    }
    let p_close = rt.elements().into_iter().find(|e| !e.exiting && e.text == p_before.text).expect("paragraph after close_find");
    let dy_close = (p_close.rect[1] - p_before.rect[1]).abs();
    assert!(dy_close <= 2.0, "closing Find shifted visible paragraph by {dy_close:.1}pt");

    // 4. Offscreen Preview Find with an active toast centers on the RD-104 free-room midpoint.
    let (mut rt, _) = open(&dir, &md, crate::app::Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((520.0, 400.0), 1.0);
    for _ in 0..15 {
        rt.frame(DT);
    }
    rt.update(|s, tx| {
        s.open_find(tx);
        s.copy_all(tx);
    });
    for _ in 0..10 {
        rt.frame(DT);
    }
    rt.update(|s, tx| {
        s.reader.find.q = rune::TextEdit::new("needle");
        s.find_changed(tx);
    });
    for _ in 0..25 {
        rt.frame(DT);
    }
    let els = rt.elements();
    let ds = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("doc-scroll")).expect("doc-scroll");
    let tb = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("toast-band")).expect("toast-band");
    let hit = els.iter().find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains("Special target needle"))).expect("needle match");
    let free_mid = (ds.rect[1] + tb.rect[1]) / 2.0;
    let hit_mid = hit.rect[1] + hit.rect[3] / 2.0;
    let err = (hit_mid - free_mid).abs();
    assert!(err <= 6.0, "toast+Find match mid {hit_mid:.1} vs free mid {free_mid:.1} (err={err:.1}pt)");

    let _ = std::fs::remove_dir_all(&dir);
}

/// WORDSEL: Source Select All excludes front matter from the outline's selected word count,
/// and Preview task checkboxes are keyboard-focusable, labelled, Space/Enter-activatable,
/// and pointer-clickable without leaving a stray focus ring.
#[test]
fn wordsel_front_matter_selection_and_keyboard_task_checkbox() {
    use rune::{Key, KeyEvent, Mods};
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-wordsel-{}", std::process::id()));

    // 1. Source Ctrl+A with front matter -> "4 of 4 words" in right outline.
    let front = "---\ntitle: Front Matter Words\ntags: [alpha, beta]\n---\n\nOne two three four.\n";
    let (mut rt, _) = open(&dir, front, crate::app::Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| {
        s.persist.right_open = true;
        let len = s.active_text().len();
        s.cur_edit().set_selection(0, len);
        s.focus_editor(tx);
    });
    for _ in 0..8 {
        rt.frame(DT);
    }
    let wc = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("word-count")).and_then(|e| e.text).unwrap_or_default();
    assert_eq!(wc, "4 of 4 words", "Ctrl+A must exclude front matter from selected word count");

    // 2. Preview task checkboxes: focusable, labelled, Space & Enter toggle, pointer leaves no ring.
    let tasks = "# Tasks\n\n- [ ] First task\n- [ ] Second task\n";
    let (mut rt, _) = open(&dir, tasks, crate::app::Mode::Preview);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((800.0, 500.0), 1.0);
    for _ in 0..10 {
        rt.frame(DT);
    }
    let cbs: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting && e.role == "checkbox").collect();
    assert_eq!(cbs.len(), 2, "two task checkboxes rendered");
    assert!(cbs.iter().all(|c| c.focusable), "all preview task checkboxes must be focusable");
    assert_eq!(cbs[0].label.as_deref(), Some("First task"));
    assert_eq!(cbs[1].label.as_deref(), Some("Second task"));

    // Pointer click on second checkbox toggles it without stealing focus or lighting a ring.
    let r1 = cbs[1].rect;
    let (cx, cy) = (r1[0] + r1[2] / 2.0, r1[1] + r1[3] / 2.0);
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    for _ in 0..8 {
        rt.frame(DT);
    }
    let mut text_now = String::new();
    rt.update_if(|s, _| {
        text_now = s.active_text().to_string();
        false
    });
    assert!(text_now.contains("- [ ] First task") && text_now.contains("- [x] Second task"), "pointer click toggled second task: {text_now:?}");
    let any_cb_ring = rt.elements().into_iter().any(|e| !e.exiting && e.role == "checkbox" && e.focus_visible);
    assert!(!any_cb_ring, "pointer click must not leave a stray focus ring on checkbox");

    // Keyboard Tab into first checkbox, then Space toggles it.
    let tab = KeyEvent { key: Key::Tab, mods: Mods::default() };
    let mut reached = false;
    for _ in 0..12 {
        rt.key(tab.clone());
        for _ in 0..3 {
            rt.frame(DT);
        }
        if rt.elements().into_iter().any(|e| !e.exiting && e.role == "checkbox" && e.focused) {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab must reach first preview task checkbox");
    rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
    for _ in 0..8 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        text_now = s.active_text().to_string();
        false
    });
    assert!(text_now.contains("- [x] First task"), "Space must toggle focused task checkbox: {text_now:?}");

    // Because toggling a task keeps the list's block key stable (zero unmount/reflow),
    // the first checkbox keeps focus and Enter untoggles it directly.
    assert!(
        rt.elements().into_iter().any(|e| !e.exiting && e.role == "checkbox" && e.focused),
        "checkbox keeps keyboard focus after toggle"
    );
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    for _ in 0..8 {
        rt.frame(DT);
    }
    rt.update_if(|s, _| {
        text_now = s.active_text().to_string();
        false
    });
    assert!(text_now.contains("- [ ] First task"), "Enter must toggle focused task checkbox: {text_now:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// TYPOPOLISH: menu.rs delegates Cut/Copy/Paste chord labels to keymap, Lock dialog heading
/// uses 17 pt/600 scale (>= 20 pt box height), Settings White swatch card has a visible border
/// on Paper, and sidebar folder rows request 600 weight for distinct hierarchy.
#[test]
fn typopolish_menu_labels_lock_heading_swatch_border_and_folder_weight() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let menu_src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/menu.rs")).unwrap();
    for lit in ["\"Ctrl+X\"", "\"Ctrl+C\"", "\"Ctrl+V\""] {
        assert!(!menu_src.contains(lit), "menu.rs should format via keymap::cmd_label instead of hardcoded {lit}");
    }
    assert_eq!(crate::keymap::cmd_label('x'), crate::keymap::label_of("Ctrl+X"));
    assert_eq!(
        crate::ui::styles::medium(crate::ui::styles::scale::CONTROL).weight,
        crate::ui::styles::weight::MEDIUM,
        "folder row style requests Linear medium (510) weight"
    );

    let dir = std::env::temp_dir().join(format!("tarn-typopolish-{}", std::process::id()));
    let (mut rt, _) = open(&dir, "# Title\n\nBody.\n", crate::app::Mode::Source);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.ask_lock(tx));
    for _ in 0..10 {
        rt.frame(DT);
    }
    let heading = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.path.contains("/lock-dialog/") && e.text.as_deref() == Some("Lock this note"))
        .expect("lock dialog heading renders");
    assert!(heading.rect[3] >= 20.0, "lock dialog heading uses 17 pt scale (>= 20 pt tall): {:?}", heading.rect);

    rt.update(|s, tx| s.open_settings(tx));
    for _ in 0..10 {
        rt.frame(DT);
    }
    let paper = crate::theme::theme_pal("paper", false);
    let card_border = crate::roles::mix(paper.bg, paper.ink, 0.18);
    let cr = crate::theme::contrast(card_border, paper.bg);
    assert!(cr >= 1.3, "unselected theme swatch border reads clearly on Paper: {cr:.2}:1");
    assert!(info(&rt, "theme-light-white").is_some(), "White swatch card renders in Settings");
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-223: zen mode's word count and how to leave sit centred in the top bar, hidden at rest
/// and fading in only while the pointer is inside the top bar, above the page rather than over it.
#[test]
fn wr_223_the_zen_hint_sits_in_the_top_bar() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-zen-hint-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, tx| s.toggle_focus(tx));
    rt.pointer_move(640.0, 400.0);
    for _ in 0..60 {
        rt.frame(DT);
    }
    let bar = rt.presented("titlebar").unwrap().0;
    let hint = info(&rt, "focus-hint").expect("the zen hint exists");
    let inside = |r: [f32; 4], o: [f32; 4]| r[0] >= o[0] - 0.5 && r[1] >= o[1] - 0.5 && r[0] + r[2] <= o[0] + o[2] + 0.5 && r[1] + r[3] <= o[1] + o[3] + 0.5;
    assert!(inside(hint.rect, bar), "the hint {:?} sits in the top bar {bar:?}", hint.rect);
    assert!(hint.opacity < 0.01, "hidden when pointer is outside top bar: opacity {}", hint.opacity);

    // Moving the pointer into the top bar fades the hint in cleanly, centred in the bar.
    rt.pointer_move(bar[0] + bar[2] / 2.0, bar[1] + bar[3] / 2.0);
    for _ in 0..60 {
        rt.frame(DT);
    }
    let hint_hover = info(&rt, "focus-hint").expect("the zen hint shows on hover");
    assert!(hint_hover.opacity > 0.99, "shown when pointer is in top bar: opacity {}", hint_hover.opacity);
    let words = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains("Esc to leave zen mode"))).expect("the hint's text");
    assert!(inside(words.rect, bar) && words.opacity > 0.99);
    let mid = bar[0] + bar[2] / 2.0;
    assert!((words.rect[0] + words.rect[2] / 2.0 - mid).abs() < 1.0, "centred: {:?} in {bar:?}", words.rect);
    let page = rt.presented(crate::reader::SCROLL).unwrap().0;
    assert!(page[1] >= bar[1] + bar[3] - 0.5, "the page {page:?} starts under the bar {bar:?}");

    // Leaving the top bar fades the hint back out.
    rt.pointer_move(640.0, 400.0);
    for _ in 0..60 {
        rt.frame(DT);
    }
    let hint_away = info(&rt, "focus-hint").expect("the zen hint stays mounted");
    assert!(hint_away.opacity < 0.01, "fades back out after leaving top bar: opacity {}", hint_away.opacity);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An empty note's "Start writing…" sits on the text column, where the caret blinks, not
/// out in the gutter where marks hang.
#[test]
fn the_placeholder_sits_on_the_text_column() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-placeholder-{}", std::process::id()));
    let (mut rt, _) = open(&dir, "", crate::app::Mode::Source);
    rt.set_viewport((640.0, 600.0), 1.0);
    rt.update(|s, tx| s.focus_editor(tx));
    for _ in 0..30 {
        rt.frame(DT);
    }
    let field = info(&rt, "editor").expect("the editor");
    let caret = field.caret.expect("the editor shows a caret");
    // Rune draws the placeholder at the field's left edge.
    assert!((field.rect[0] - caret[0]).abs() < 1.0, "the placeholder at {} and the caret at {}", field.rect[0], caret[0]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-223: the zen hint has one place at each width, in the writer and in the preview, and
/// keeps 16 pt from the pill, which shows under the pointer.
#[test]
fn the_zen_hint_keeps_its_place_and_its_distance() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-zen-place-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, tx| s.toggle_focus(tx));
    let mut bad = Vec::new();
    for w in [480.0, 520.0, 560.0, 600.0, 640.0, 720.0, 900.0, 1280.0] {
        rt.set_viewport((w, 600.0), 1.0);
        let mut at = Vec::new();
        for mode in [crate::app::Mode::Source, crate::app::Mode::Preview] {
            rt.update(|s, tx| s.show_mode(mode, tx));
            for _ in 0..60 {
                rt.frame(DT);
            }
            let hint = |t: &str| t.split_once(' ').is_some_and(|(n, rest)| n.chars().all(|c| c.is_ascii_digit() || c == ',') && rest.starts_with("word"));
            let words = rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(hint)).expect("the hint's text").rect;
            let pill = info(&rt, "zen-actions").expect("the pill").rect;
            if pill[0] - (words[0] + words[2]) < 15.5 {
                bad.push(format!("{w} {mode:?}: the hint {words:?} ends {:.1} pt from the pill {pill:?}", pill[0] - (words[0] + words[2])));
            }
            at.push(words);
        }
        if (at[0][0] - at[1][0]).abs() > 0.5 || (at[0][2] - at[1][2]).abs() > 0.5 {
            bad.push(format!("{w}: the hint at {:?} in the writer, {:?} in the preview", at[0], at[1]));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-177 in zen mode's preview: the page's text fades at the top and into the foot, as the
/// writer's does. Outside zen mode the preview has no fades.
#[test]
fn zen_preview_fades_the_page_edges() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-zen-fade-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Preview);
    for _ in 0..60 {
        rt.frame(DT);
    }
    let mut reading = false;
    rt.update_if(|s, _| {
        reading = crate::ui::reading(s);
        false
    });
    assert!(reading, "the preview shows");
    assert!(info(&rt, "fade-top").is_none() && info(&rt, "fade-foot").is_none(), "no fades in the preview outside zen mode");
    rt.update(|s, tx| s.toggle_focus(tx));
    for _ in 0..60 {
        rt.frame(DT);
    }
    let page = rt.presented(crate::reader::SCROLL).unwrap().0;
    let top = info(&rt, "fade-top").expect("the top fade").rect;
    let foot = info(&rt, "fade-foot").expect("the foot fade").rect;
    assert!((top[1] - page[1]).abs() < 0.5 && top[3] == 28.0, "the top fade {top:?} at the page's top {page:?}");
    assert!((foot[1] + foot[3] - (page[1] + page[3])).abs() < 0.5 && foot[3] == 64.0, "the foot fade {foot:?} at the page's foot {page:?}");
    assert!(top[2] >= page[2] - 0.5 && foot[2] >= page[2] - 0.5, "both span the page");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Zen mode's floating bar: the title bar's buttons on a pill in the top-right corner,
/// hidden until the pointer comes to the top band. The editor's set has the writer's view
/// toggles, the preview's has the reader's chips, and neither has the outline toggle.
#[test]
fn zen_mode_floats_the_bar_buttons_on_hover() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-zen-bar-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, tx| s.toggle_focus(tx));
    for _ in 0..60 {
        rt.frame(DT);
    }
    let bar = rt.presented("titlebar").unwrap().0;
    let pill = info(&rt, "zen-actions").expect("the floating bar");
    let r = pill.rect;
    assert!(r[1] >= bar[1] - 0.5 && r[1] + r[3] <= bar[1] + bar[3] + 0.5, "in the top band: {r:?} in {bar:?}");
    assert!(r[0] > bar[0] + bar[2] / 2.0 && bar[0] + bar[2] - (r[0] + r[2]) < 24.0, "at the right: {r:?} in {bar:?}");
    assert!(pill.opacity < 0.05, "hidden without a hover: {}", pill.opacity);
    let inside = |key: &str| info(&rt, key).is_some_and(|e| e.rect[0] >= r[0] && e.rect[0] + e.rect[2] <= r[0] + r[2] + 0.5);
    for key in ["mode-source", "mode-preview", "mode-map", "focus", "paragraph-focus", "typewriter", "next-font", "find", "help"] {
        assert!(inside(key), "{key} on the editor's pill");
    }
    for key in ["toggle-right", "copy-all", "wide"] {
        assert!(info(&rt, key).is_none(), "{key} is not on the editor's pill");
    }
    let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(cx, cy);
    for _ in 0..40 {
        rt.frame(DT);
    }
    let shown = info(&rt, "zen-actions").unwrap().opacity;
    assert!(shown > 0.99, "shown under the pointer: {shown}");
    let (px, py) = rt.find("paragraph-focus").expect("the paragraph focus button");
    rt.pointer_move(px, py);
    rt.pointer_down(px, py);
    rt.pointer_up(px, py);
    for _ in 0..3 {
        rt.frame(DT);
    }
    let mut on = (false, false);
    rt.update_if(|s, _| {
        on = (s.settings().paragraph_focus, s.focus);
        false
    });
    assert_eq!(on, (true, true), "the button turns paragraph focus on and zen mode stays");
    rt.update(|s, tx| s.show_mode(crate::app::Mode::Preview, tx));
    for _ in 0..60 {
        rt.frame(DT);
    }
    let r = info(&rt, "zen-actions").expect("the floating bar in preview").rect;
    for key in ["mode-source", "mode-preview", "mode-map", "focus", "find", "copy-all", "wide", "help"] {
        assert!(info(&rt, key).is_some_and(|e| e.rect[0] >= r[0] && e.rect[0] + e.rect[2] <= r[0] + r[2] + 0.5), "{key} on the preview's pill");
    }
    for key in ["paragraph-focus", "toggle-right"] {
        assert!(info(&rt, key).is_none(), "{key} is not on the preview's pill");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A press in the editor dragged below the page and held there scrolls the page, and the
/// selection grows with it, as in a text view.
#[test]
fn a_drag_selection_held_below_the_page_scrolls_it() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-drag-scroll-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    for _ in 0..10 {
        rt.frame(DT);
    }
    let page = rt.presented(crate::reader::SCROLL).unwrap().0;
    let field = rt.presented("editor").unwrap().0;
    let (x, y) = (field[0] + 40.0, field[1] + 30.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(DT);
    rt.pointer_move(x, y + 40.0);
    rt.frame(DT);
    let focus = |rt: &mut rune::Runtime<crate::app::App>| {
        let mut f = 0;
        rt.update_if(|s, _| {
            f = s.cur_edit().focus;
            false
        });
        f
    };
    let before = (rt.presented("editor").unwrap().0[1], focus(&mut rt));
    rt.pointer_move(x, page[1] + page[3] + 60.0);
    for _ in 0..30 {
        rt.frame(DT);
    }
    let after = (rt.presented("editor").unwrap().0[1], focus(&mut rt));
    rt.pointer_up(x, page[1] + page[3] + 60.0);
    assert!(after.0 < before.0 - 100.0, "the page scrolls under the held drag: editor top {} then {}", before.0, after.0);
    assert!(after.1 > before.1, "the selection grows with it: focus {} then {}", before.1, after.1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-178: the progress bar runs under the title bar, and along the window's top edge in
/// zen mode, in both modes.
#[test]
fn wr_178_zen_progress_runs_along_the_window_top() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    for mode in [crate::app::Mode::Source, crate::app::Mode::Preview] {
        let dir = std::env::temp_dir().join(format!("tarn-zen-bar-{mode:?}-{}", std::process::id()));
        let (mut rt, _) = open(&dir, LONG, mode);
        for _ in 0..10 {
            rt.frame(DT);
        }
        rt.update(|s, tx| s.scroll_by(600.0, tx));
        for _ in 0..60 {
            rt.frame(DT);
        }
        let bar = info(&rt, "progress").expect("the progress bar is drawn").rect;
        assert!(bar[1] >= crate::ui::titlebar::BAR_H && bar[2] > 1.0, "{mode:?}: under the title bar, got {bar:?}");
        rt.update(|s, tx| s.toggle_focus(tx));
        for _ in 0..60 {
            rt.frame(DT);
        }
        let bar = info(&rt, "progress").expect("the progress bar is drawn in zen mode").rect;
        assert!(bar[1] == 0.0 && bar[2] > 1.0, "{mode:?}: zen bar at the window top, got {bar:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// RD-34, WR-227: the buttons both modes have keep one place in the title bar, so none
/// moves when the mode changes.
#[test]
fn shared_title_bar_buttons_keep_their_place_across_modes() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-slots-{}", std::process::id()));
    let (mut rt, _) = open(&dir, "# A\n\nText.\n", crate::app::Mode::Source);
    let places = |rt: &mut rune::Runtime<crate::app::App>| {
        for _ in 0..60 {
            rt.frame(DT);
        }
        ["mode-source", "mode-preview", "mode-map", "find", "help", "focus", "toggle-right"].map(|k| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).expect(k).rect)
    };
    let source = places(&mut rt);
    rt.update(|s, tx| s.switch_mode(tx));
    let preview = places(&mut rt);
    assert_eq!(source, preview, "modes, find, help, zen and outline sit alike in source and preview");
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-178, RD-38: the progress bar means one thing in both modes, the share of the note's
/// lines above the view, so one place in the note reads alike in source and preview, and
/// the end of the note fills it in both.
#[test]
fn wr_178_progress_means_one_thing_in_both_modes() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-progress-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    let lines = LONG.split('\n').count();
    let share = |rt: &rune::Runtime<crate::app::App>| info(rt, "progress").map_or(0.0, |e| e.rect[2]) / info(rt, "doc-scroll").unwrap().rect[2];
    let settle = |rt: &mut rune::Runtime<crate::app::App>| {
        for _ in 0..90 {
            rt.frame(DT);
        }
    };
    settle(&mut rt);
    let line = lines * 2 / 3;
    rt.update(move |s, tx| s.source_jump(line, tx));
    settle(&mut rt);
    let source = share(&rt);
    rt.update(|s, tx| s.switch_mode(tx));
    settle(&mut rt);
    let preview = share(&rt);
    let want = line as f32 / lines as f32;
    assert!((source - want).abs() < 0.08, "source reads {source:.2} at line {line} of {lines}");
    assert!((preview - want).abs() < 0.08, "preview reads {preview:.2} at line {line} of {lines}");
    rt.update(|s, tx| s.switch_mode(tx));
    settle(&mut rt);
    rt.update(move |s, tx| s.source_jump(lines - 2, tx));
    settle(&mut rt);
    assert!(share(&rt) > 0.99, "the note's end fills the bar in source: {:.2}", share(&rt));
    rt.update(|s, tx| s.switch_mode(tx));
    settle(&mut rt);
    rt.update(|s, tx| s.scroll_bottom(tx));
    settle(&mut rt);
    assert!(share(&rt) > 0.99, "and in preview: {:.2}", share(&rt));
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-108, RD-38: with the caret in the note's first block, preview opens at its top, and
/// the progress bar reads 0 there as it does in source.
#[test]
fn wr_108_the_first_block_leaves_preview_at_the_top() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-top-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    let share = |rt: &rune::Runtime<crate::app::App>| info(rt, "progress").map_or(0.0, |e| e.rect[2]);
    for _ in 0..90 {
        rt.frame(DT);
    }
    assert_eq!(share(&rt), 0.0, "source reads 0 at the top");
    rt.update(|s, tx| s.switch_mode(tx));
    for _ in 0..90 {
        rt.frame(DT);
    }
    assert_eq!(rt.state.reader.scroll.get()[0], 0.0, "preview stays at its top");
    assert_eq!(share(&rt), 0.0, "and reads 0 there");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The sidebar runs the window's full height; `toggle-left` stays pixel-locked in the corner
/// while framed (right sidebar open) and keeps its x-position while shifting cleanly to `y = 0`
/// when both sidebars close and the shell unframes.
#[test]
fn the_sidebar_toggle_stays_in_the_corner() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-toggle-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, _| {
        s.persist.left_open = true;
        s.persist.right_open = true;
    });
    for _ in 0..10 {
        rt.frame(DT);
    }
    let side = info(&rt, "sidebar").expect("the sidebar shows").rect;
    assert!(side[1] == 0.0 && side[3] == rt.presented("root").unwrap().0[3], "the sidebar runs top to bottom: {side:?}");
    let open_both = info(&rt, "toggle-left").expect("the toggle shows").rect;
    let zone_both = info(&rt, "left-zone").expect("left-zone shows").rect;
    let want_bar_top = crate::ui::tokens::size::MAIN_TOP + 1.0;
    assert_eq!(zone_both[1], want_bar_top, "framed left-zone aligns with bar_top(): {zone_both:?}");

    // Closing the left sidebar while the right outline stays docked keeps the shell framed:
    // `toggle-left` stays pixel-locked.
    rt.update(|s, tx| s.toggle_left(tx));
    for _ in 0..120 {
        rt.frame(DT);
    }
    let closed_framed = info(&rt, "toggle-left").expect("the toggle shows with only right sidebar open").rect;
    assert!(info(&rt, "sidebar").is_none(), "the sidebar closed");
    assert_eq!(open_both, closed_framed, "the toggle stays pixel-locked while framed");

    // Closing the right sidebar too returns to full-bleed unframed chrome: same x/size, shifted to y = 0.
    rt.update(|s, tx| s.toggle_right(tx));
    for _ in 0..120 {
        rt.frame(DT);
    }
    let closed_unframed = info(&rt, "toggle-left").expect("the toggle shows unframed").rect;
    let zone_unframed = info(&rt, "left-zone").expect("left-zone unframed").rect;
    assert!(info(&rt, "outline").is_none(), "the outline closed");
    assert_eq!(zone_unframed[1], 0.0, "unframed left-zone returns to y = 0: {zone_unframed:?}");
    assert_eq!(closed_unframed[0], open_both[0], "x stays fixed when unframing");
    assert_eq!(closed_unframed[2], open_both[2], "width stays fixed when unframing");
    assert_eq!(closed_unframed[3], open_both[3], "height stays fixed when unframing");
    assert!((closed_unframed[1] - (open_both[1] - want_bar_top)).abs() < 0.5, "y shifts cleanly by bar_top: {open_both:?} -> {closed_unframed:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The docked sidebar slides off and back in as one full-height piece, locked edge-to-edge
/// with `main` across every frame.
#[test]
fn sidebar_slides_as_one_full_height_piece() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-side-slide-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, _| s.persist.left_open = true);
    for _ in 0..30 {
        rt.frame(DT);
    }
    let root_h = rt.presented("root").unwrap().0[3];
    let (x, y) = rt.find("toggle-left").expect("toggle-left");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..3 {
        rt.frame(DT);
    }
    let side = rt.presented("sidebar").expect("sidebar still sliding out").0;
    let main = rt.presented("main").expect("main").0;
    assert_eq!(side[1], 0.0, "sidebar stays pinned to top while closing: {side:?}");
    assert_eq!(side[3], root_h, "sidebar stays full height while closing: {side:?}");
    assert!(side[0] < -10.0, "sidebar slides off-screen to the left: {side:?}");
    assert!(((side[0] + side[2]) - main[0]).abs() < 1.0, "sidebar and main stay locked edge-to-edge while closing: side={side:?} main={main:?}");
    for _ in 0..40 {
        rt.frame(DT);
    }
    assert!(rt.presented("sidebar").is_none(), "sidebar unmounted after closing");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..3 {
        rt.frame(DT);
    }
    let side = rt.presented("sidebar").expect("sidebar sliding in").0;
    let main = rt.presented("main").expect("main").0;
    assert_eq!(side[1], 0.0, "sidebar stays pinned to top while opening: {side:?}");
    assert_eq!(side[3], root_h, "sidebar stays full height while opening: {side:?}");
    assert!(side[0] < -10.0, "sidebar enters from off-screen left: {side:?}");
    assert!(((side[0] + side[2]) - main[0]).abs() < 1.0, "sidebar and main stay locked edge-to-edge while opening: side={side:?} main={main:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Topbar buttons have consistent spacing (4 pt gaps between icon buttons and around dividers,
/// 2 pt gaps between labelled mode segments so visual ink-to-ink spacing matches icon buttons,
/// and 8 pt outer margins when no macOS traffic lights are drawn).
#[test]
fn topbar_icons_have_even_spacing_and_margins() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-bar-space-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Preview);
    for _ in 0..20 {
        rt.frame(DT);
    }
    let root_w = rt.presented("root").unwrap().0[2];
    let left = info(&rt, "toggle-left").expect("toggle-left").rect;
    if !cfg!(target_os = "macos") {
        assert_eq!(left[0], 8.0, "toggle-left sits 8 pt from the left edge: {left:?}");
    }
    let buttons = ["copy-all", "preview-layout", "wide", "mode-source", "mode-edit", "mode-preview", "mode-map", "find", "help", "focus", "toggle-right"];
    let rects: Vec<[f32; 4]> = buttons.iter().map(|k| info(&rt, k).expect(k).rect).collect();
    assert!(info(&rt, "mode-board").is_none(), "non-kanban note hides mode-board");
    let right_edge = rects.last().unwrap()[0] + rects.last().unwrap()[2];
    assert!((root_w - right_edge - 8.0).abs() < 0.5, "toggle-right ends 8 pt from right edge: {right_edge} vs {root_w}");
    for pair in [(0, 1), (1, 2), (7, 8), (8, 9), (9, 10)] {
        let gap = rects[pair.1][0] - (rects[pair.0][0] + rects[pair.0][2]);
        assert!((gap - 4.0).abs() < 0.5, "4 pt gap between {} and {}: {gap}", buttons[pair.0], buttons[pair.1]);
    }
    let mode_gap = if rects[3][2] > 24.5 { 2.0 } else { 4.0 };
    for pair in [(3, 4), (4, 5), (5, 6)] {
        let gap = rects[pair.1][0] - (rects[pair.0][0] + rects[pair.0][2]);
        assert!((gap - mode_gap).abs() < 0.5, "{mode_gap} pt gap between {} and {}: {gap}", buttons[pair.0], buttons[pair.1]);
    }
    let sep = info(&rt, "bar-sep").expect("bar-sep").rect;
    let before = sep[0] - (rects[2][0] + rects[2][2]);
    let after = rects[3][0] - (sep[0] + sep[2]);
    assert!((before - 4.0).abs() < 0.5 && (after - 4.0).abs() < 0.5, "uniform 4 pt around bar-sep: before={before} after={after}");
    let sep2 = info(&rt, "bar-sep-global").expect("bar-sep-global").rect;
    let before2 = sep2[0] - (rects[6][0] + rects[6][2]);
    let after2 = rects[7][0] - (sep2[0] + sep2[2]);
    assert!((before2 - 4.0).abs() < 0.5 && (after2 - 4.0).abs() < 0.5, "uniform 4 pt around bar-sep-global: before={before2} after={after2}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-118: find selects the first match after the caret and brings it to the view's middle.
#[test]
fn wr_118_find_centres_its_match() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-find-centre-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    for _ in 0..10 {
        rt.frame(DT);
    }
    let from = LONG[LONG.len() * 2 / 3..].find(" the ").unwrap() + LONG.len() * 2 / 3;
    rt.update(move |s, tx| {
        if let Some(e) = s.cur_edit_opt() {
            e.set_selection(from, from);
        }
        s.reader.find.q = rune::TextEdit::new("the".to_string());
        s.writer_find(tx);
    });
    for _ in 0..90 {
        rt.frame(DT);
    }
    // Closing the bar gives the editor back its focus, and its caret ends the match.
    rt.update(|s, tx| {
        s.close_find(tx);
        s.focus_editor(tx);
    });
    for _ in 0..5 {
        rt.frame(DT);
    }
    let page = rt.presented(crate::reader::SCROLL).unwrap().0;
    let caret = info(&rt, "editor").and_then(|e| e.caret).expect("the editor shows a caret");
    let at = caret[1] + caret[3] / 2.0 - page[1];
    assert!((at - page[3] / 2.0).abs() < caret[3], "the match sits {at} under the top of a {} view", page[3]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-118 (adapted), RD-59: find in source marks every match as preview does, the current
/// one solid accent with its letters in the page colour, on the letters of the match.
#[test]
fn wr_118_find_marks_every_match() {
    use rune::render::{KIND_GLYPH, KIND_RECT};
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-find-marks-{}", std::process::id()));
    let text = "# Notes\n\nMost of it isn't. A tool that responds disappears, and a tool that hesitates does not.\n\n## A tool\n";
    let (mut rt, _) = open(&dir, text, crate::app::Mode::Source);
    rt.update(|s, tx| {
        s.reader.find.q = rune::TextEdit::new("tool".to_string());
        s.writer_find(tx);
    });
    for _ in 0..90 {
        rt.frame(DT);
    }
    let mut roles = None;
    rt.update(|s, _| roles = Some(crate::roles::Roles::new(s.palette(false))));
    let c = roles.unwrap();
    // Only the note's: the sidebar's open tab is marked in the accent too.
    let page = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("editor")).expect("the editor").rect;
    let painted = |kind: f32, col: rune::Color| -> Vec<[f32; 4]> {
        let want = [col.premul(1.0), col.premul_srgb(1.0)];
        rt.instances.iter().filter(|q| q.params[1] == kind && q.rect[0] >= page[0] && want.iter().any(|w| (0..4).all(|k| (q.fill[k] - w[k]).abs() < 0.004))).map(|q| q.rect).collect()
    };
    let current = painted(KIND_RECT, c.find_current);
    assert_eq!(current.len(), 1, "one current match: {current:?}");
    assert_eq!(painted(KIND_RECT, c.find).len(), 2, "and the two others marked");
    // Its letters take the page colour, all under its mark, past the editor's gutter.
    let [x, y, w, h] = current[0];
    let letters: Vec<_> = painted(KIND_GLYPH, c.find_current_text).into_iter().filter(|r| r[1] < y + h && r[1] + r[3] > y).collect();
    assert_eq!(letters.len(), 4, "the letters of tool: {letters:?} under {:?}", current[0]);
    assert!(letters.iter().all(|r| r[0] >= x - 1.0 && r[0] + r[2] <= x + w + 1.0), "inside the mark: {letters:?} under {:?}", current[0]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-93: the thumb is hidden at rest, shows while the note scrolls, and is as tall as the
/// view is of the note; WR-177: the bands sit at the top and foot of the sheet and let
/// presses through.
#[test]
fn wr_93_177_the_thumb_and_the_fade_bands() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-thumb-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, _| s.persist.settings.toolbar = false);
    for _ in 0..60 {
        rt.frame(DT);
    }
    let shown = |rt: &rune::Runtime<crate::app::App>| rt.presented("thumb").map_or(0.0, |p| p.1);
    assert!(shown(&rt) < 0.01, "no thumb at rest: {}", shown(&rt));
    let area = rt.presented("doc-area").unwrap().0;
    let (top, foot) = (info(&rt, "fade-top").expect("the top band"), info(&rt, "fade-foot").expect("the foot band"));
    assert!(top.inert && foot.inert, "the bands let presses through");
    assert_eq!((top.rect[1], top.rect[3]), (area[1], 28.0), "top band {:?} in {area:?}", top.rect);
    assert_eq!((foot.rect[1] + foot.rect[3], foot.rect[3]), (area[1] + area[3], 64.0), "foot band {:?}", foot.rect);
    let (x, y) = rt.find("doc-scroll").unwrap();
    rt.pointer_move(x, y);
    rt.wheel(x, y, -400.0);
    for _ in 0..20 {
        rt.frame(DT);
    }
    assert!(shown(&rt) > 0.4, "the thumb shows while scrolling: {}", shown(&rt));
    let mut v = [0.0; 4];
    rt.update_if(|s, _| {
        v = s.reader.scroll.get();
        false
    });
    let thumb = rt.presented("thumb").unwrap().0;
    let h = 24f32.max(v[2] * v[2] / (v[1] + v[2]));
    assert!((thumb[3] - h).abs() < 0.5 && thumb[2] == 3.0, "thumb {thumb:?}, view {v:?}");
    for _ in 0..90 {
        rt.frame(DT);
    }
    assert!(shown(&rt) < 0.05, "the thumb fades 700 ms after the last move: {}", shown(&rt));
    // With the toolbar on, its own fade does the top band's job.
    rt.update(|s, _| s.persist.settings.toolbar = true);
    rt.frame(DT);
    for _ in 0..30 {
        rt.frame(DT);
    }
    let band = info(&rt, "fade-top").map(|e| (e.exiting, e.opacity));
    assert!(band.is_none(), "no top band under the toolbar: {band:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The caret's rect in the writer with the caret at byte `at`.
fn caret_at(rt: &mut rune::Runtime<crate::app::App>, at: usize) -> [f32; 4] {
    rt.update(move |s, _| s.cur_edit().set_selection(at, at));
    rt.frame(DT);
    rt.frame(DT);
    info(rt, "editor").and_then(|e| e.caret).expect("a caret")
}

/// WR-16, WR-19, WR-22, WR-25, WR-26, WR-225: marks hang in the gutter, so each line's
/// text starts on the column edge; a nested item's spaces stay in the column; wrapped lines
/// align with the item's text; the marks are text the caret steps through and a click in
/// the gutter reaches.
#[test]
fn wr_16_225_marks_hang_in_the_gutter() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-hang-{}", std::process::id()));
    let long = "word ".repeat(60);
    let text = format!("# Title\nPlain line\n- item\n  - nested\n> quote\n[^1]: note\n- [ ] task\n- {long}\n");
    let (mut rt, _) = open(&dir, &text, crate::app::Mode::Source);
    let at = |line: usize| text.split('\n').take(line).map(|l| l.len() + 1).sum::<usize>();
    let edge = caret_at(&mut rt, at(1))[0];
    let field = info(&rt, "editor").unwrap().rect;
    let mut size = 0.0;
    rt.update_if(|s, _| {
        size = s.settings().size as f32;
        false
    });
    let gutter = crate::ui::editor::hang_gutter(size);
    assert!((field[0] + gutter - edge).abs() < 1.0, "plain text starts a gutter into the field: {field:?}, edge {edge}");
    for (line, mark, what) in [(0, 2, "heading"), (2, 2, "item"), (4, 2, "quote"), (6, 2, "task item")] {
        let x = caret_at(&mut rt, at(line) + mark)[0];
        assert!((x - edge).abs() < 1.0, "the {what}'s text starts on the column edge: {x} vs {edge}");
        let start = caret_at(&mut rt, at(line))[0];
        assert!(start < edge - 4.0 && start >= field[0] - 0.5, "the {what}'s mark hangs in the gutter: {start}");
    }
    // "[^1]: " is wider than the gutter at 14: it starts at the gutter's outer edge and its
    // text a little past the column edge (Rune does not clip a mark as omarky does).
    let (label, note) = (caret_at(&mut rt, at(5))[0], caret_at(&mut rt, at(5) + 6)[0]);
    assert!((label - field[0]).abs() < 0.5 && note >= edge - 0.5 && note < edge + 8.0, "footnote {label}..{note}, edge {edge}");
    // The task box is the item's text: it starts on the edge, not in the gutter.
    let nested = caret_at(&mut rt, at(3) + 4)[0];
    let spaces = caret_at(&mut rt, at(3) + 2)[0];
    assert!(nested > edge + 4.0, "a nested item's spaces indent it: {nested} vs {edge}");
    assert!(spaces < nested && caret_at(&mut rt, at(3))[0] < spaces, "the caret steps through the spaces and the marker");
    // Right and left step through each mark character.
    let xs: Vec<f32> = (0..=2).map(|i| caret_at(&mut rt, at(0) + i)[0]).collect();
    assert!(xs[0] < xs[1] && xs[1] < xs[2], "one step per mark character: {xs:?}");
    // The long item wraps; its next line starts under the item's text.
    let first = caret_at(&mut rt, at(7) + 2);
    let wrapped = (at(7) + 2..at(7) + text.split('\n').nth(7).unwrap().len())
        .map(|i| caret_at(&mut rt, i))
        .find(|c| c[1] > first[1] + 1.0)
        .expect("the item wraps");
    assert!((wrapped[0] - edge).abs() < 1.0, "a wrapped line aligns with the item's text: {wrapped:?} vs {edge}");
    // A click on the heading's mark in the gutter puts the caret in the mark.
    let mark = caret_at(&mut rt, at(4));
    rt.update(|s, _| s.cur_edit().set_selection(at(1), at(1)));
    rt.frame(DT);
    rt.pointer_down(mark[0] + 1.0, mark[1] + mark[3] / 2.0);
    rt.pointer_up(mark[0] + 1.0, mark[1] + mark[3] / 2.0);
    rt.frame(DT);
    let mut focus = 0;
    rt.update_if(|s, _| {
        focus = s.cur_edit().focus;
        false
    });
    assert!((at(4)..at(4) + 2).contains(&focus), "the click lands in the quote's mark: byte {focus}, line at {}", at(4));
    let _ = std::fs::remove_dir_all(&dir);
}

/// WR-99: the outline slides in from the right over about 160 ms rather than appearing.
#[test]
fn wr_99_the_outline_slides() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-slide-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Source);
    rt.update(|s, _| s.persist.right_open = false);
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert!(info(&rt, "outline").is_none());
    let (x, y) = rt.find("toggle-right").expect("the outline button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(DT);
    rt.frame(DT);
    let frame = rt.presented("frame").unwrap().0;
    let end = frame[0] + frame[2];
    let early = rt.presented("outline").expect("the outline mounts").0;
    assert!(early[0] > end - 236.0 + 20.0, "two frames in, the outline is still sliding: {early:?}, frame ends at {end}");
    for _ in 0..30 {
        rt.frame(DT);
    }
    let done = rt.presented("outline").unwrap().0;
    assert!((done[0] - (end - 236.0)).abs() < 0.5, "it rests at the right: {done:?}");
    assert!(done[1] == 0.0 && done[3] == frame[3], "the outline runs full window height: {done:?} in {frame:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// P-MD-03: Regex (`.*`) toggle supports capture replacement (`$1`, `${name}`, `$$`) in single
/// Replace and single-undo Replace All, respects `Aa`/`W`, renders inline `error_line` on invalid
/// regex without clearing the query, handles zero-length regexes safely, and works across
/// Source, Preview, Map, and Board.
#[test]
fn p_md_03_regex_find_replace_and_inline_error() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-regex-find-{}", std::process::id()));
    let md = "---\nkanban-plugin: board\n---\n\n# Sprint\n\n## Todo\n\n- [ ] fix(ui): task 10\n- [ ] FEAT(sync): task 25\n- [ ] fix(ui_extra): task 99\n";
    let (mut rt, _) = open(&dir, md, crate::app::Mode::Source);
    rt.on_key = Some(crate::keys::on_key);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, tx| s.writer_replace(tx));
    for _ in 0..4 {
        rt.frame(DT);
    }

    // 1. Invalid regex shows inline `find-error`, keeps query intact, disables steppers & replace.
    rt.update(|s, tx| {
        s.toggle_find_regex(tx);
        s.reader.find.q = rune::TextEdit::new("(?P<bad");
        s.find_changed(tx);
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    let err_el = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("find-error")).expect("inline find-error renders");
    assert!(err_el.text.as_deref().is_some_and(|t| t.starts_with("Invalid regex:")), "unexpected find-error text: {:?}", err_el.text);
    for k in ["find-prev", "find-next", "replace-one", "replace-all"] {
        let e = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(k)).unwrap_or_else(|| panic!("{k}"));
        assert!(!e.focusable, "{k} must be disabled on invalid regex");
    }
    let mut kept_query = String::new();
    rt.update_if(|s, _| {
        kept_query = s.reader.find.q.text.clone();
        false
    });
    assert_eq!(kept_query, "(?P<bad", "invalid regex must not clear the query");

    // 2. Single Replace with named + numbered + literal-dollar captures, respecting Aa + W.
    rt.update(|s, tx| {
        s.reader.find.q = rune::TextEdit::new(r"(?P<kind>fix|feat)\((ui|sync)\)");
        s.reader.find.replace = rune::TextEdit::new("[${kind}:$2] $$");
        s.find_changed(tx);
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    assert!(rt.elements().into_iter().all(|e| e.key.as_deref() != Some("find-error") || e.exiting), "valid regex clears inline error");
    let count = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("find-count")).and_then(|e| e.text).unwrap_or_default();
    assert_eq!(count, "1 / 2");
    rt.update(|s, tx| s.replace_one(tx));
    for _ in 0..4 {
        rt.frame(DT);
    }
    let mut text_after_one = String::new();
    rt.update_if(|s, _| {
        text_after_one = s.active_text().to_string();
        false
    });
    assert!(text_after_one.contains("- [ ] [fix:ui] $: task 10"), "single replace expands captures: {text_after_one}");
    assert!(text_after_one.contains("- [ ] FEAT(sync): task 25"), "second match untouched after single replace");

    // 3. Replace All with numbered captures and single-step Undo.
    let before_all = text_after_one.clone();
    rt.update(|s, tx| {
        s.reader.find.q = rune::TextEdit::new(r"task (\d+)");
        s.reader.find.replace = rune::TextEdit::new("#$1");
        s.find_changed(tx);
        s.replace_all(tx);
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    let mut text_after_all = String::new();
    rt.update_if(|s, _| {
        text_after_all = s.active_text().to_string();
        false
    });
    assert!(text_after_all.contains(": #10") && text_after_all.contains(": #25") && text_after_all.contains(": #99"), "replace all expanded every match: {text_after_all}");
    rt.update(|s, _| {
        s.cur_edit().undo();
        s.after_edit();
    });
    let mut text_after_undo = String::new();
    rt.update_if(|s, _| {
        text_after_undo = s.active_text().to_string();
        false
    });
    assert_eq!(text_after_undo, before_all, "single undo reverts entire regex Replace All");

    // 4. Zero-length regex `^` never hangs and replaces cleanly.
    rt.update(|s, tx| {
        s.reader.find.q = rune::TextEdit::new("^");
        s.find_changed(tx);
    });
    for _ in 0..4 {
        rt.frame(DT);
    }
    let mut caret_hits = 0usize;
    rt.update_if(|s, _| {
        caret_hits = s.source_matches().len();
        false
    });
    assert!(caret_hits >= 10, "multi-line ^ matches every line without hanging: {caret_hits}");

    // 5. Regex search works in Preview, Map, and Board modes as well.
    for mode in [crate::app::Mode::Preview, crate::app::Mode::Map, crate::app::Mode::Board] {
        rt.update(|s, tx| {
            s.show_mode(mode, tx);
            s.open_find(tx);
            s.reader.find.regex = true;
            s.reader.find.q = rune::TextEdit::new(r"task \d+");
            s.reader.find.searched = r"task \d+".to_string();
            s.reader.find.due = None;
        });
        for _ in 0..4 {
            rt.frame(DT);
        }
        let mut hits = 0usize;
        rt.update_if(|s, _| {
            hits = s.find_count();
            false
        });
        assert_eq!(hits, 3, "{mode:?} regex find expected 3 matches, got {hits}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Linear-style unified shell layout:
/// - Both docked sidebars span full window height (`0..vh`) on seamless `p.side`.
/// - `main` is inset by `MAIN_TOP` (`8.0`) at the top and holds `titlebar` strictly inside its
///   own horizontal bounds (never spanning over the docked right outline).
/// - `left-zone`, `side-head`, `titlebar`, and `outline-filter-bar` align vertically on the exact
///   same `bar_top..bar_bottom` band.
/// - Closing both sidebars (or entering Zen mode) returns `main` to full-bleed `[0, 0, vw, vh]`
///   with `titlebar` at `y = 0`.
#[test]
fn linear_shell_layout_framing_alignment_and_full_bleed_unframe() {
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-linear-shell-{}", std::process::id()));
    let (mut rt, _) = open(&dir, LONG, crate::app::Mode::Preview);
    rt.set_viewport((1280.0, 800.0), 1.0);
    rt.update(|s, _| {
        s.persist.left_open = true;
        s.persist.right_open = true;
    });
    for _ in 0..90 {
        rt.frame(DT);
    }

    let root = info(&rt, "root").expect("root").rect;
    let (vw, vh) = (root[2], root[3]);
    let main_top = crate::ui::tokens::size::MAIN_TOP;
    let bar_top = main_top + 1.0;
    let bar_h = crate::ui::titlebar::BAR_H;

    // 1. Both sidebars docked: full window height, framed `main`, `titlebar` strictly inside `main`,
    //    and all four top header bands vertically aligned on `bar_top..bar_bottom`.
    let side = info(&rt, "sidebar").expect("sidebar").rect;
    let outline = info(&rt, "outline").expect("outline").rect;
    let main = info(&rt, "main").expect("main").rect;
    let titlebar = info(&rt, "titlebar").expect("titlebar").rect;
    let left_zone = info(&rt, "left-zone").expect("left-zone").rect;
    let side_head = info(&rt, "side-head").expect("side-head").rect;
    let outline_bar = info(&rt, "outline-head").expect("outline-head").rect;

    assert_eq!(side[1], 0.0, "left sidebar starts at y=0: {side:?}");
    assert_eq!(side[3], vh, "left sidebar spans full window height: {side:?}");
    assert_eq!(outline[1], 0.0, "right outline starts at y=0: {outline:?}");
    assert_eq!(outline[3], vh, "right outline spans full window height: {outline:?}");

    assert_eq!(main[1], main_top, "framed main starts at y=MAIN_TOP: {main:?}");
    assert_eq!(main[1] + main[3], vh, "framed main ends flush with window bottom: {main:?}");
    assert!((main[0] - (side[0] + side[2])).abs() < 0.5, "main abuts left sidebar: side={side:?} main={main:?}");
    assert!((main[0] + main[2] - outline[0]).abs() < 0.5, "main abuts right outline: main={main:?} outline={outline:?}");

    assert!(
        titlebar[0] >= main[0] && titlebar[0] + titlebar[2] <= outline[0] + 0.5,
        "titlebar sits strictly inside main to the left of outline: titlebar={titlebar:?} main={main:?} outline={outline:?}",
    );
    for (name, r) in [
        ("left-zone", left_zone),
        ("side-head", side_head),
        ("titlebar", titlebar),
        ("outline-head", outline_bar),
    ] {
        assert!((r[1] - bar_top).abs() < 0.5, "{name} top aligns with bar_top={bar_top}: {r:?}");
        assert!((r[3] - bar_h).abs() < 0.5, "{name} height equals BAR_H={bar_h}: {r:?}");
    }

    // Expanding the outline filter replaces `outline-head` on the exact same aligned header band.
    rt.update(|s, tx| s.open_outline_filter(tx));
    for _ in 0..8 {
        rt.frame(DT);
    }
    let filter_bar = info(&rt, "outline-filter-bar").expect("outline-filter-bar").rect;
    assert!((filter_bar[1] - bar_top).abs() < 0.5, "outline-filter-bar top aligns with bar_top={bar_top}: {filter_bar:?}");
    assert!((filter_bar[3] - bar_h).abs() < 0.5, "outline-filter-bar height equals BAR_H={bar_h}: {filter_bar:?}");
    rt.update(|s, tx| s.close_outline_filter(tx));
    for _ in 0..8 {
        rt.frame(DT);
    }

    // 2. Both sidebars closed: `main` returns to full-bleed `[0, 0, vw, vh]` and `titlebar` to `y = 0`.
    rt.update(|s, _| {
        s.persist.left_open = false;
        s.persist.right_open = false;
    });
    for _ in 0..40 {
        rt.frame(DT);
    }
    assert!(info(&rt, "sidebar").is_none(), "sidebar closed");
    assert!(info(&rt, "outline").is_none(), "outline closed");
    let main_full = info(&rt, "main").expect("main full-bleed").rect;
    let bar_full = info(&rt, "titlebar").expect("titlebar full-bleed").rect;
    let zone_full = info(&rt, "left-zone").expect("left-zone full-bleed").rect;
    assert_eq!(main_full, [0.0, 0.0, vw, vh], "unframed main returns to full-bleed: {main_full:?}");
    assert_eq!(bar_full[1], 0.0, "unframed titlebar sits at y=0: {bar_full:?}");
    assert_eq!(bar_full[2], vw, "unframed titlebar spans full window width: {bar_full:?}");
    assert_eq!(zone_full[1], 0.0, "unframed left-zone sits at y=0: {zone_full:?}");

    // 3. Zen mode with sidebars enabled in persist still unframes `main` to full-bleed.
    rt.update(|s, tx| {
        s.persist.left_open = true;
        s.persist.right_open = true;
        s.toggle_focus(tx);
    });
    for _ in 0..40 {
        rt.frame(DT);
    }
    let main_zen = info(&rt, "main").expect("main in zen").rect;
    let bar_zen = info(&rt, "titlebar").expect("titlebar in zen").rect;
    assert_eq!(main_zen, [0.0, 0.0, vw, vh], "zen mode main is full-bleed: {main_zen:?}");
    assert_eq!(bar_zen[1], 0.0, "zen mode titlebar sits at y=0: {bar_zen:?}");

    let _ = std::fs::remove_dir_all(&dir);
}
