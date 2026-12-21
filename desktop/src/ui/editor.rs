//! The editor body: the sheet with the note and the outline.
//!
//! Source mode works as the design does: highlighted lines draw underneath, and a text field
//! with transparent text lies over them and takes the typing. Both lay out the same text in the
//! same font at the same width, so the caret and selection land on the drawn glyphs.

use rune::{Color, El, Key, KeyEvent, ScrollFade, ScrollSpec, TextEdit, TextHighlight, TextStyle, Tx, col, el, icon, row, text, text_input};

use super::components::{Hint, Control, IconButton, IconButtonSize, input_focus_ring, label, name_tip};
use super::{V, preview};
use crate::app::{App, Mode};
use crate::keymap::Ctx;
use crate::roles::Roles;
use crate::md;
use super::styles::{self, keys, literal, note, sans, scale, weight};
use crate::theme;

/// Bottom hairline under the title bar: light themes keep `p.line`, dark themes step slightly
/// darker than the main frame's `Roles::panel(p).hairline` so the bar seam sits quieter than the
/// outer shell border.
pub(crate) fn topbar_border(p: &theme::Pal) -> Color {
    if p.dark {
        crate::roles::mix(p.bg, Roles::panel(p).hairline, 0.72)
    } else {
        p.line
    }
}

pub fn body(v: V) -> El {
    let p = v.p;
    let focus = v.focus();
    let mut sheet = col().key("sheet").grow(1.0).min_w(0.0).min_h(0.0).fill(p.bg);
    if v.has_doc() {
        // Image files dropped on the note link at the caret. Wayland gives no file drops yet,
        // so there a copied file or image goes in with paste.
        sheet = sheet
            .on_drop_files(|s: &mut App, files, tx| {
                s.drop_over = false;
                s.insert_images(files, tx);
            })
            .accepts_extensions(&md::IMAGE_EXT)
            .on_drop_hover(|s: &mut App, over, _| s.drop_over = over);
        if v.s.drop_over {
            sheet = sheet.box_shadow(rune::Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: p.acc, inset: true });
        }
    }
    if !focus {
        sheet = sheet.border_sides([1.0, 0.0, 0.0, 0.0], topbar_border(p)).border_layout();
    }
    // Where no editor shows, the reader's keyboard anchor takes focus that lost its element.
    let layout = v.layout();
    let spec = layout.map(crate::layout::Layout::spec);
    let reading = super::reading(v.s);
    let writer = v.has_doc() && matches!(v.s.mode, Mode::Source | Mode::Edit) && v.s.active.as_deref().is_some_and(|a| !v.s.note_locked(a));
    let has_find_slot = spec.is_some_and(|sp| sp.surface == crate::layout::SurfaceKind::Page && sp.supports_find)
        && !(layout.is_some_and(crate::layout::Layout::is_file) && v.s.active_locked())
        && v.s.reader.find.open
        && !shows_toolbar(v);
    // Text fades under the title bar and into the sheet's foot (WR-177). The bands let presses
    // through to the text.
    let c = Roles::new(v.p);
    let fade_top = || {
        el().pin(Some(0.0), Some(0.0), Some(0.0), None)
            .inert()
            .key("fade-top")
            .h(28.0)
            .gradient(c.bg, c.bg.alpha(0.0))
    };
    let foot = [(0.0, c.bg.alpha(0.0)), (0.6, c.bg), (1.0, c.bg)];
    let fade_foot = || {
        el().pin(Some(0.0), None, Some(0.0), Some(0.0))
            .inert()
            .key("fade-foot")
            .h(64.0)
            .linear_gradient(std::f32::consts::PI, foot)
    };
    let scroll_thumb = || {
        // The thumb fades over 300 ms (WR-93), and snaps immediately on/off while keeping its
        // 700 ms hold under reduced motion (`Spring::NONE`, PAGE-84, `THUMBFIX`). Shared by
        // Preview and Source (`PREVFADE`).
        let spring = if crate::motion::reduced() { rune::Spring::NONE } else { rune::Spring::new(0.3, 0.0) };
        let shown = v.s.reader.thumb_shown.smooth(spring);
        el().key("thumb")
            .pin(Some(0.0), Some(0.0), None, None)
            .radius(1.5)
            .fill(c.faint)
            .paint_order(30)
            .live_rect(&v.s.reader.thumb)
            .live_opacity(shown)
    };
    // Wrap `doc-scroll` and its viewport-aligned overlays (`fade-top`, `fade-foot`, `thumb`) in
    // one container strictly below `find_backing` so `thumb`'s `live_rect` shares the viewport's
    // `[0, 0]` origin whether or not Find is open (`THUMBFIX`).
    let mapping = v.has_doc() && super::mapping(v.s);
    let page = match layout {
        Some(crate::layout::Layout::Folder(crate::layout::FolderLayout::Attachments)) => {
            super::attachments::gallery(v)
        }
        Some(crate::layout::Layout::Canvas) => super::canvas::view(v),
        Some(crate::layout::Layout::File(crate::app::Mode::Map)) if !v.s.active_locked() => {
            super::map::canvas(v)
        }
        Some(crate::layout::Layout::File(crate::app::Mode::Board)) if !v.s.active_locked() => {
            super::board::board(v)
        }
        _ => doc_scroll(v),
    };
    let (tab_enter, tab_exit) = super::tab_transition(v.s.tab_slide);
    let tab_page = col()
        .key(format!("tab-page:{}", v.s.tab_gen))
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .fill(p.bg)
        .transition(tab_enter)
        .child_exit(rune::Transition::none())
        .child(page);
    let stage = col()
        .key("tab-stage")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .clip_soft(0.0)
        .child_exit(tab_exit)
        .child(tab_page);
    let mut view = col()
        .key("doc-view")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .child_exit(rune::Transition::none())
        .child(stage);
    if spec.is_some_and(|sp| sp.surface == crate::layout::SurfaceKind::Page) && !(layout.is_some_and(crate::layout::Layout::is_file) && v.s.active_locked()) {
        if writer {
            // While the toolbar shows, its own fade does the top.
            if !shows_toolbar(v) {
                view = view.child(fade_top());
            }
            view = view.child(fade_foot());
        } else if focus {
            // Page-surface layouts (Preview, Attachments, future Journal) gain subtle edge fades in Zen mode.
            view = view.child(fade_top()).child(fade_foot());
        }
        view = view.child(scroll_thumb());
    }
    // In zen mode the progress bar runs along the window's top edge (`ui::view`).
    let progress = if focus { None } else { progress(v) };
    let mut main_area = col()
        .key("doc-main")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .children((!writer).then(super::focus::note_anchor))
        .children(has_find_slot.then(|| super::reader::find_backing(v)))
        .child(view);
    if reading || writer {
        main_area = main_area.children(progress).children(ac_popover(v));
    }
    if spec.is_some_and(|sp| sp.supports_find) && !(layout.is_some_and(crate::layout::Layout::is_file) && v.s.active_locked()) {
        main_area = main_area.child(super::reader::find_bar(v));
    }
    let toast = if let Some(d) = &v.s.deleted {
        Some(super::reader::undo_toast(v, d))
    } else {
        v.s.reader.toast.as_ref().map(|(msg, _)| super::reader::toast(v, msg))
    };
    main_area = main_area.children(super::reader::toast_band(v));
    if mapping {
        main_area = main_area.children(super::map::zoom_hud(v));
    }
    main_area = main_area.children(toast);
    if let Some(n) = &v.s.notice {
        main_area = main_area.child(super::reader::notice(v, n));
    }
    let area = col()
        .key("doc-area")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .children(conflict_banner(v))
        .children(conflict_diff_view(v))
        .child(main_area);
    sheet = sheet.child(area);
    row().key("body").grow(1.0).min_h(0.0).w_full().child(sheet)
}

/// Inline resolution banner shown above Source, Preview, Map, and Board content whenever the
/// active note has an external on-disk change while dirty, is a sync conflict copy
/// (`<stem> (conflict <device>).md`), OR is an original note with conflict copies alongside it.
fn conflict_banner(v: V) -> Option<El> {
    if !(v.has_doc() || v.s.is_canvas_tab()) || v.focus() {
        return None;
    }
    let active_owned = v.s.conflict_banner_note()?;
    let active = active_owned.as_str();
    let on_canvas = v.s.is_canvas_tab();
    let p = v.p;
    let c = Roles::new(p);
    let bg = crate::roles::mix(p.bg, p.err, if p.dark { 0.14 } else { 0.08 });
    let edge = p.err.alpha(if p.dark { 0.35 } else { 0.28 });
    type BannerAction = Box<dyn Fn(&mut App, &mut Tx)>;
    let act_btn = |key: &'static str, text_: &'static str, variant: super::components::ButtonVariant, run: BannerAction| {
        super::components::Button::new(p, key, text_)
            .variant(variant)
            .sm()
            .fill_bg(p.bg)
            .focus_stop()
            .keeps_text_selection()
            .on_press(move |s: &mut App, tx| run(s, tx))
    };
    let (region_label, msg, buttons) = if let Some(ext) = v.s.disk_sync.conflict(active) {
        let path_keep = active.to_string();
        let path_other = active.to_string();
        let diff_open = v.s.conflict_diff.as_deref() == Some(active);
        match ext {
            crate::app::ExternalConflict::Modified { .. } => {
                let msg = if on_canvas {
                    format!("{} changed on disk while you had unsaved edits · Autosave paused", md::base(active))
                } else {
                    "Changed on disk while you had unsaved edits · Autosave paused".to_string()
                };
                let buttons = row()
                    .gap(6.0)
                    .center_y()
                    .flex_wrap()
                    .child(act_btn(
                        "conflict-diff",
                        if diff_open { "Hide diff" } else { "Compare" },
                        if diff_open { super::components::ButtonVariant::AccentOutline } else { super::components::ButtonVariant::Outline },
                        Box::new(|s, _| s.toggle_conflict_diff()),
                    ))
                    .child(act_btn(
                        "conflict-use-disk",
                        "Use disk",
                        super::components::ButtonVariant::Outline,
                        Box::new(move |s, tx| s.resolve_external_use_disk(&path_other, tx)),
                    ))
                    .child(act_btn(
                        "conflict-keep-mine",
                        "Keep mine",
                        super::components::ButtonVariant::AccentOutline,
                        Box::new(move |s, tx| s.resolve_external_keep_mine(&path_keep, tx)),
                    ));
                ("External change conflict", msg, buttons)
            }
            crate::app::ExternalConflict::Deleted => {
                let msg = if on_canvas {
                    format!("{} removed on disk while you had unsaved edits · Autosave paused", md::base(active))
                } else {
                    "Removed on disk while you had unsaved edits · Autosave paused".to_string()
                };
                let buttons = row()
                    .gap(6.0)
                    .center_y()
                    .flex_wrap()
                    .child(act_btn(
                        "conflict-keep-mine",
                        "Keep mine",
                        super::components::ButtonVariant::AccentOutline,
                        Box::new(move |s, tx| s.resolve_external_keep_mine(&path_keep, tx)),
                    ))
                    .child(act_btn(
                        "conflict-discard-local",
                        "Close tab",
                        super::components::ButtonVariant::Destructive,
                        Box::new(move |s, tx| s.resolve_external_accept_delete(&path_other, tx)),
                    ));
                ("External change conflict", msg, buttons)
            }
        }
    } else if let Some((orig, device)) = md::conflict_origin(active) {
        let (orig1, orig2, orig3) = (orig.clone(), orig.clone(), orig.clone());
        let (conf1, conf2) = (active.to_string(), active.to_string());
        let diff_open = v.s.conflict_diff.as_deref() == Some(active);
        let msg = format!("Sync conflict copy from {device} · Original: {orig}");
        let buttons = row()
            .gap(6.0)
            .center_y()
            .flex_wrap()
            .child(act_btn(
                "conflict-diff",
                if diff_open { "Hide diff" } else { "Compare" },
                if diff_open { super::components::ButtonVariant::AccentOutline } else { super::components::ButtonVariant::Outline },
                Box::new(|s, _| s.toggle_conflict_diff()),
            ))
            .child(act_btn(
                "conflict-open-orig",
                "Open original",
                super::components::ButtonVariant::Outline,
                Box::new(move |s, tx| s.open_conflict_original(&orig1, tx)),
            ))
            .child(act_btn(
                "conflict-keep-this",
                "Keep this version",
                super::components::ButtonVariant::AccentOutline,
                Box::new(move |s, tx| s.keep_conflict_version(&conf1, &orig2, tx)),
            ))
            .child(act_btn(
                "conflict-discard",
                "Discard conflict",
                super::components::ButtonVariant::Destructive,
                Box::new(move |s, tx| s.discard_conflict_version(&conf2, &orig3, tx)),
            ));
        ("Sync conflict", msg, buttons)
    } else {
        let copies = v.s.conflict_copies_for(active);
        if copies.is_empty() {
            return None;
        }
        let first_copy = copies[0].0.clone();
        let msg = if copies.len() == 1 {
            format!("Sync conflict copy from {} available", copies[0].1)
        } else {
            format!("{} sync conflict copies available", copies.len())
        };
        let buttons = row().gap(6.0).center_y().flex_wrap().child(act_btn(
            "conflict-open-conflict",
            "Open conflict",
            super::components::ButtonVariant::AccentOutline,
            Box::new(move |s, tx| s.open_file(&first_copy, None, tx)),
        ));
        ("Sync conflict", msg, buttons)
    };
    let narrow = doc_width(v) < 860.0;
    let banner = if narrow {
        col()
            .key("conflict-banner")
            .w_full()
            .px(16.0)
            .py(8.0)
            .gap(6.0)
            .fill(bg)
            .border_sides([0.0, 0.0, 1.0, 0.0], edge)
            .border_layout()
            .role("region")
            .label(region_label)
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(icon(&super::icons::WARNING, 15.0).color(c.readable_err()))
                    .child(text(msg).font(styles::control_medium()).color(p.ink).wrap().grow(1.0).min_w(0.0)),
            )
            .child(buttons.w_full())
    } else {
        row()
            .key("conflict-banner")
            .w_full()
            .px(16.0)
            .py(8.0)
            .gap(10.0)
            .center_y()
            .fill(bg)
            .border_sides([0.0, 0.0, 1.0, 0.0], edge)
            .border_layout()
            .role("region")
            .label(region_label)
            .child(
                row()
                    .grow(1.0)
                    .shrink()
                    .min_w(280.0)
                    .gap(8.0)
                    .center_y()
                    .child(icon(&super::icons::WARNING, 15.0).color(c.readable_err()))
                    .child(text(msg).font(styles::control_medium()).color(p.ink).truncate().shrink().min_w(0.0)),
            )
            .child(buttons)
    };
    Some(banner)
}

/// Inline scrollable unified diff comparing local unsaved edits against disk (for external-change
/// conflicts) or the original note against the active sync conflict copy, shown directly below
/// `conflict-banner` when toggled via `conflict-diff`.
fn conflict_diff_view(v: V) -> Option<El> {
    if !(v.has_doc() || v.s.is_canvas_tab()) || v.focus() {
        return None;
    }
    let active_owned = v.s.conflict_banner_note()?;
    let active = active_owned.as_str();
    if v.s.conflict_diff.as_deref() != Some(active) {
        return None;
    }
    let p = v.p;
    let c = Roles::new(p);
    let edge = p.err.alpha(if p.dark { 0.35 } else { 0.28 });
    let card = col()
        .key("conflict-diff-view")
        .w_full()
        .max_h(260.0)
        .fill(c.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], edge)
        .border_layout()
        .role("region")
        .label("Conflict diff");

    let (left_label, right_label, left_text, right_text) = if let Some(ext) = v.s.disk_sync.conflict(active) {
        let crate::app::ExternalConflict::Modified { disk_text } = ext else {
            return None;
        };
        if v.s.note_locked(active) {
            return Some(card.px(16.0).py(10.0).child(text("Unlock this note to compare its contents.").font(sans(12.0, 400.0)).color(c.readable_dim())));
        }
        let disk_plain = if let Some(u) = v.s.unlocked.get(active) {
            if crate::lock::is_locked(disk_text) {
                match crate::lock::open_with(&u.key, disk_text) {
                    Ok(plain) => plain,
                    Err(_) => {
                        return Some(
                            card.px(16.0)
                                .py(10.0)
                                .child(text("The version on disk uses a different password.").font(sans(12.0, 400.0)).color(c.readable_dim())),
                        );
                    }
                }
            } else {
                disk_text.clone()
            }
        } else {
            disk_text.clone()
        };
        ("- Yours (unsaved)".to_string(), "+ On disk".to_string(), v.s.note_text(active).unwrap_or("").to_string(), disk_plain)
    } else {
        let (orig, device) = md::conflict_origin(active)?;
        if v.s.note_locked(active) || v.s.note_locked(&orig) {
            return Some(card.px(16.0).py(10.0).child(text("Unlock both notes to compare their contents.").font(sans(12.0, 400.0)).color(c.readable_dim())));
        }
        (
            format!("- Local ({orig})"),
            format!("+ Conflict ({device})"),
            v.s.note_text(&orig).unwrap_or("").to_string(),
            v.s.note_text(active).unwrap_or("").to_string(),
        )
    };

    let diff = v.s.conflict_line_diff(&left_text, &right_text);
    let added = diff.iter().filter(|l| l.kind == md::DiffKind::Added).count();
    let removed = diff.iter().filter(|l| l.kind == md::DiffKind::Removed).count();
    let diff_style = styles::mono_code(scale::MONO_SM, styles::mono_line(scale::MONO_SM));

    let rows: Vec<super::components::DiffRow> = if added == 0 && removed == 0 {
        vec![super::components::DiffRow {
            kind: super::components::DiffLineKind::Meta,
            sign: " ",
            content: text("Both versions have identical content.")
                .font(sans(12.0, 400.0))
                .color(Roles::readable_on(c.dim, c.panel, 4.8)),
        }]
    } else {
        diff.iter()
            .map(|line| {
                let (kind, sign) = match line.kind {
                    md::DiffKind::Removed => (super::components::DiffLineKind::Del, "-"),
                    md::DiffKind::Added => (super::components::DiffLineKind::Add, "+"),
                    md::DiffKind::Context => (super::components::DiffLineKind::Ctx, " "),
                };
                let (_, fg_col) = super::components::diff_line_colors(&c, kind);
                let body = if line.text.is_empty() { " ".to_string() } else { line.text.clone() };
                super::components::DiffRow {
                    kind,
                    sign,
                    content: text(body).font(diff_style).color(fg_col).wrap().grow(1.0).min_w(0.0),
                }
            })
            .collect()
    };
    let lead = row()
        .gap(12.0)
        .center_y()
        .shrink()
        .min_w(0.0)
        .child(text(left_label).font(literal(scale::SMALL)).color(c.readable_red()).truncate().shrink().min_w(0.0))
        .child(text(right_label).font(literal(scale::SMALL)).color(c.readable_green()).truncate().shrink().min_w(0.0));
    let dv = super::components::DiffView::new(p, added, removed, rows)
        .pad_x(16.0)
        .max_body_h(220.0)
        .head_leading(lead)
        .el();
    Some(card.child(dv))
}

/// The progress bar: in both modes the share of the note's lines above the view, full at its
/// end (RD-38, WR-178). It is drawn from the scroll in the frame it moves.
pub(super) fn progress(v: V) -> Option<El> {
    let writing = v.has_doc() && matches!(v.s.mode, Mode::Source | Mode::Edit) && v.s.active.as_deref().is_some_and(|a| !v.s.note_locked(a));
    (super::reading(v.s) || writing).then(|| super::reader::progress(v))
}

/// The writer's scroll thumb (WR-93) from the viewport's [offset, range, height, width]: 3
/// wide, 4 in from the right edge, as tall as the view is of the content but at least 24, and
/// none when the content is less than 1.05 views tall.
pub(super) fn thumb_rect([offset, max, view, width]: [f32; 4]) -> [f32; 4] {
    let content = max + view;
    if view <= 0.0 || content <= view * 1.05 {
        return [0.0; 4];
    }
    let h = 24f32.max(view * view / content);
    let k = if max > 0.0 { (offset / max).clamp(0.0, 1.0) } else { 0.0 };
    [width - 4.0 - 3.0, (view - h) * k, 3.0, h]
}

fn clamp(lo: f32, x: f32, hi: f32) -> f32 {
    x.max(lo).min(hi)
}

fn doc_scroll(v: V) -> El {
    let s = v.s;
    let focus = v.focus();
    // The page map places the reader's rows against the content's top (`reader::PageMap`).
    let mut content = col().key("doc-content").w_full().items_center().on_layout_tx(|s: &mut App, [_, y, _, _], tx| {
        s.reader.map.borrow_mut().content_laid_out(y);
        tx.live_only();
    });
    if v.has_doc() {
        let pad_x = if focus { clamp(20.0, v.vw * 0.06, 64.0) } else { clamp(20.0, v.vw * 0.05, 56.0) };
        // The toolbar floats TOOLBAR_TOP below the title bar. The note's name and folder sit in
        // the title bar, so the text starts TOOLBAR_GAP under the toolbar, or PAGE-28's room
        // under the title bar.
        let bar = shows_toolbar(v);
        let locked = s.active.as_deref().is_some_and(|a| s.note_locked(a));
        // The reader page sets its own column, gutter and room below (PAGE-21 to PAGE-29), and
        // the writer the same column measured in its own font (WR-171).
        let reader = s.mode == Mode::Preview && !locked;
        let writer = s.mode == Mode::Source && !locked;
        let wysiwym = s.mode == Mode::Edit && !locked;
        let page = if writer { source_column(v) } else { preview::column(v) };
        // Above the text: the toolbar's room, or with typewriter scrolling half the view
        // (WR-86, WR-87). Below it: half the view in the writer (WR-86), the reader's room
        // (PAGE-29), and at least the toast band's height, given back a little each frame (RD-104).
        let pad_t = if focus { v.vh * 0.16 } else if bar { toolbar_top(v) } else { crate::page::TOP_ROOM };
        let pad_b = if reader || writer || wysiwym {
            let band = super::reader::band_h(v).unwrap_or(0.0).max(s.reader.reveal.room);
            crate::page::end_room(writer || wysiwym, v.vh, band)
        } else if focus {
            v.vh * 0.48
        } else {
            v.vh * 0.38
        };
        let mut column = col()
            .key("doc-col")
            .w_full()
            .pt(pad_t)
            .pb(pad_b)
            .px(if reader || writer || wysiwym { 0.0 } else { pad_x })
            .on_press(|s: &mut App, tx: &mut Tx| {
                s.touch_activity();
                // A click below the text puts the caret at the end, as the design's column does.
                if s.mode == Mode::Source {
                    let e = s.cur_edit();
                    let n = e.text.len();
                    e.set_selection(n, n);
                    s.focus_editor(tx);
                } else if s.mode == Mode::Edit {
                    s.wysiwym_activate_trailing(tx);
                }
            });
        if writer || locked {
            column = column.pl(page.gutter);
        }
        let mode_t = if s.mode_swapped { super::swap() } else { rune::Transition::none() };
        if bar {
            let tb = if wysiwym { toolbar(v).ml(page.gutter + if compact_toolbar(v) { FIND_NARROW_X - page.gutter } else { TOOLBAR_X }) } else { toolbar(v) };
            column = column.child(tb.transition(mode_t));
            // A find bar too wide to sit beside the toolbar takes its own row under it, and the
            // text starts below that row.
            if find_row(v) {
                column = column.child(el().key("find-row").h(find_gap(v) + find_h(v)));
            }
            column = column.child(el().key("toolbar-gap").h(TOOLBAR_GAP));
        }
        // On a mode switch the old text and toolbar go at once and the new ones fade in from 40%
        // (WR-109), so the two texts, at their different line pitches, never show together, and
        // the page never looks empty. On a tab switch `tab-page` carries the side slide at full
        // opacity so incoming content never dims mid-slide.
        column = column.child(
            if locked {
                super::lock::panel(v)
            } else if s.mode == Mode::Source {
                source(v, page.width, page.gutter)
            } else if s.mode == Mode::Edit {
                super::wysiwym::wysiwym(v).w_full()
            } else {
                preview::preview(v).w_full()
            }
            .transition(mode_t),
        );
        content = content.child(column);
    } else if s.files().is_empty() {
        content = content.min_h(v.vh - v.shell_frame().bar_bottom() - 1.0).justify_center().padding(40.0).child(empty_vault(v));
    } else {
        content = content.min_h(v.vh - v.shell_frame().bar_bottom() - 1.0).justify_center().padding(40.0).child(no_tab(v));
    }
    // A scroll viewport is a column: in a row its content would stretch to the viewport's
    // height and leave nothing to scroll.
    let live = s.reader.scroll.clone();
    let signal = s.reader.reveal.signal.clone();
    let bar = s.reader.bar.clone();
    let map = s.reader.map.clone();
    let activity = s.last_activity.clone();
    let (thumb, shown) = (s.reader.thumb.clone(), s.reader.thumb_shown.clone());
    let mut scroll = col()
        .key("doc-scroll")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .transition(rune::Transition::none())
        .scroll(ScrollSpec { stick_bottom: false })
        .on_scroll_offset(move |at| {
            let now = [at.offset[1], at.max[1], at.viewport[1], at.viewport[0]];
            let moved = (live.get()[0] - now[0]).abs() > 0.01;
            live.set(now);
            // Classify hand scrolling vs synchronous editor `follow_caret()` in the unified
            // document reveal controller (`crate::reveal`).
            let (by_hand, _, t) = rune::scroll_watch_state();
            let mut sig = signal.get();
            let hand = sig.on_scroll_offset(moved, by_hand, t);
            signal.set(sig);
            if moved && (hand || by_hand) && t > activity.get() {
                activity.set(t);
            }
            // The progress line (RD-38, WR-178) and live outline mark. A scroll that follows the
            // caret leaves the mark on the caret's heading.
            map.borrow_mut().follow(now, hand, &bar);
            thumb.set(thumb_rect(now));
            if moved {
                // Each scroll shows the thumb for 700 ms past the last move (WR-93).
                shown.pulse(0.5, 0.0, std::time::Duration::from_millis(700));
            }
        });
    if super::reading(s) {
        // The page holds its top block in place when text above it changes (RD-11, RD-13),
        // and fades scrolled edges subtly outside zen mode (`SCROLLFADE`).
        scroll = scroll.scroll_anchor();
        if !focus {
            scroll = scroll.scroll_fade(preview::scroll_fade());
        }
    }
    // The room the caret keeps from the view's edges while you type. Rune applies one margin
    // symmetrically at both edges and snaps instantly in `follow_caret()`. While a foot band shows
    // and the caret sits in the lower half, omit the bottom margin so the unified reveal
    // controller glides the caret smoothly above the band instead of snapping (`REVEALMOD`).
    let mut margin: f32 = 0.0;
    if shows_toolbar(v) {
        // Text fades out at the top, so the toolbar, and the find bar on its own row under it,
        // float on a clear band. The caret stays below them while you type.
        let mut below = if find_row(v) { find_top(v) + find_h(v) } else { toolbar_top(v) + toolbar_h(v) };
        if v.s.show_replace_row() || v.s.find_error().is_some() {
            below = below.max(find_top(v) + find_h(v));
        }
        scroll = scroll.scroll_fade(ScrollFade::strength(below + 8.0).with_end(ScrollFade::strength(0.0)));
        margin = top_band(v);
    }
    let lower_with_band = s.writing()
        && v.caret.is_some_and(|c| c[1] + c[3] / 2.0 > v.vh / 2.0)
        && super::reader::band_h(v).is_some();
    if lower_with_band {
        margin = 0.0;
    }
    if margin > 0.0 {
        scroll = scroll.scroll_margin(margin);
    }
    scroll.child(content)
}

/// How far the toolbar's band, and the find bar on its own row under it, reach down the view,
/// with the fade below them that the caret and a match find shows stay under. 0 with no toolbar.
pub(super) fn top_band(v: V) -> f32 {
    if !shows_toolbar(v) {
        return 0.0;
    }
    if find_row(v) {
        find_top(v) + find_h(v) + FIND_FADE_OUT
    } else if v.s.show_replace_row() || v.s.find_error().is_some() {
        (toolbar_top(v) + toolbar_h(v) + 12.0).max(find_top(v) + find_h(v) + 12.0)
    } else {
        toolbar_top(v) + toolbar_h(v) + 12.0
    }
}

/// How far down the view a find match is covered from above: the toolbar's band while the
/// toolbar shows, and 0 otherwise (when Find is open without a toolbar, `find_backing` holds an
/// in-flow top slot so `doc-scroll` itself starts strictly below `find-bar`).
pub(super) fn match_roof(v: V) -> f32 {
    if shows_toolbar(v) { top_band(v) } else { 0.0 }
}

/// Width of the note area (excluding docked side panels).
pub(super) fn doc_width(v: V) -> f32 {
    let (left, right) = docked(v);
    v.vw - left - right
}

/// Below this note-area width (`<= 680 pt`, matching `SIDEBAR_DOCK_W`), the find bar spans the
/// full usable width so no line of the page slices beside it, and stacked Source chrome tightens
/// vertically (`NARROWFIND`, `FINDPOLISH`).
pub(super) const NARROW_FIND_MAX: f32 = crate::app::SIDEBAR_DOCK_W;
pub(super) const FIND_NARROW_H: f32 = crate::page::FIND_NARROW_H;
pub(super) const FIND_NARROW_X: f32 = 12.0;

pub(super) fn narrow_find(v: V) -> bool {
    doc_width(v) <= NARROW_FIND_MAX
}

fn compact_toolbar(v: V) -> bool {
    narrow_find(v) && v.s.reader.find.open && shows_toolbar(v)
}

fn toolbar_top(v: V) -> f32 {
    if compact_toolbar(v) { 6.0 } else { TOOLBAR_TOP }
}

fn toolbar_h(v: V) -> f32 {
    if compact_toolbar(v) { FIND_NARROW_H } else { TOOLBAR_H }
}

pub(super) fn find_h(v: V) -> f32 {
    let base = if narrow_find(v) { FIND_NARROW_H } else { super::reader::FIND_H };
    base + if v.s.show_replace_row() { super::reader::FIND_REPLACE_H } else { 0.0 }
        + if v.s.find_error().is_some() { super::reader::FIND_ERR_H } else { 0.0 }
}

fn find_gap(v: V) -> f32 {
    if narrow_find(v) { 6.0 } else { FIND_GAP }
}

/// Where the find bar's top sits in the note area: 10 under the title bar (8 when narrow
/// without a toolbar), which is the formatting toolbar's top when it fits beside it, else on
/// its own row under the toolbar (RD-53, WR-122).
pub(super) fn find_top(v: V) -> f32 {
    if find_row(v) {
        toolbar_top(v) + toolbar_h(v) + find_gap(v)
    } else if narrow_find(v) {
        8.0
    } else {
        TOOLBAR_TOP
    }
}

/// The open find bar takes its own row under the formatting toolbar: the window is too narrow
/// for it to sit beside the toolbar with `FIND_CLEAR` between them.
pub(super) fn find_row(v: V) -> bool {
    use super::reader::{FIND_RIGHT, FIND_W};
    if !v.s.reader.find.open || !shows_toolbar(v) {
        return false;
    }
    let gutter = if v.s.mode == Mode::Edit { preview::column(v).gutter } else { source_column(v).gutter };
    let toolbar_right = gutter + TOOLBAR_X + TOOLBAR_W;
    narrow_find(v) || toolbar_right + FIND_CLEAR > doc_width(v) - FIND_RIGHT - FIND_W
}

/// The least room between the toolbar and a find bar on its row.
const FIND_CLEAR: f32 = 16.0;
/// From the toolbar to the find bar under it.
const FIND_GAP: f32 = 8.0;
/// The fade at the foot of the band that covers a find bar on its own row: it starts
/// `FIND_FADE_IN` above the bar's foot and ends `FIND_FADE_OUT` below it, longer than a heading's
/// line, so a line crossing it dims gradually instead of showing only its lower half.
const FIND_FADE_IN: f32 = 12.0;
const FIND_FADE_OUT: f32 = 40.0;

/// The space above the floating toolbar, at rest and while it sticks.
pub(super) const TOOLBAR_TOP: f32 = crate::page::TOOLBAR_TOP;
/// From the toolbar to the text.
const TOOLBAR_GAP: f32 = 24.0;
/// The height of the floating toolbar: the find bar's, so the two share one row edge to edge.
const TOOLBAR_H: f32 = super::reader::FIND_H;
/// The toolbar's width: 13 buttons of 28, 4 separators of 11, 16 gaps of 2 and 4 of padding
/// at each end.
pub(crate) const TOOLBAR_W: f32 = 448.0;
/// From the text column's left edge to the toolbar's: its 4 points of padding and the 6 from a
/// button's edge to its icon, so the first icon's box starts on the column's edge (C4).
pub(crate) const TOOLBAR_X: f32 = -10.0;

/// Whether the formatting toolbar shows: source mode, the setting on, a note open and not
/// locked, and not in focus mode.
pub(super) fn shows_toolbar(v: V) -> bool {
    let s = v.s;
    let locked = s.active.as_deref().is_some_and(|a| s.note_locked(a));
    v.has_doc() && !v.focus() && matches!(s.mode, Mode::Source | Mode::Edit) && s.settings().toolbar && !locked
}

/// The toolbar's lock: a plain note gets a password, and an unlocked note locks again. The
/// accent marks a note that is locked and open now.
fn lock_button(v: V) -> El {
    use super::components::{IconButton, IconButtonSize};
    use super::icons::LOCK;
    let p = v.p;
    let open = v.s.active.as_deref().is_some_and(|a| v.s.note_unlocked(a));
    let help = crate::commands::lock_name(open);
    let mut b = IconButton::new(p, "fmt-lock", &LOCK, help).size(IconButtonSize::Md);
    if open {
        b = b.tint(p.acc, p.acc);
    }
    b.on_press(|s: &mut App, tx| s.ask_lock(tx))
}

/// The formatting toolbar: a pill at the top of the note column, its first icon's box on the
/// column's left edge, as the text is. It scrolls with the note
/// until it reaches TOOLBAR_TOP below the title bar, then stays there, and the note scrolls
/// under it.
fn toolbar(v: V) -> El {
    use super::components::{IconButton, IconButtonSize, ToggleKind};
    use super::icons::{BOLD, BULLETS, CODE, HEADING, IMAGE, ITALIC, LINK, NUMBERS, QUOTE, STRIKE, TASK, WIKI};
    use crate::format::Fmt;
    let p = v.p;
    let tip = |name: &str, id: &str| v.s.keymap.tip(name, id);
    let (doc, caret) = if v.s.mode == Mode::Edit {
        if let Some(e) = v.s.wysiwym_active_edit() {
            (e.text.as_str(), e.focus.min(e.text.len()))
        } else {
            (v.s.active_text(), 0)
        }
    } else {
        let doc = v.s.active_text();
        let caret = v.s.active.as_ref().and_then(|a| v.s.edits.get(a)).map_or(0, |e| e.focus.min(doc.len()));
        (doc, caret)
    };
    let active = crate::writer::active_formats(doc, caret);
    let btn = |key: &str, glyph: &'static rune::Icon, help: String, f: Fmt| {
        IconButton::new(p, key, glyph, help)
            .size(IconButtonSize::Md)
            .on_press(move |s: &mut App, tx| s.format(f, tx))
    };
    let toggle = |key: &str, glyph: &'static rune::Icon, help: String, f: Fmt, on: bool| {
        IconButton::new(p, key, glyph, help)
            .size(IconButtonSize::Md)
            .toggle(ToggleKind::AccentSwitch(on))
            .on_press(move |s: &mut App, tx| s.format(f, tx))
    };
    let sep = |key: &str| super::components::toolbar_sep(p, key);
    // At rest the toolbar has no background and no border, as the text around it. The
    // background, its shadow and the find bar's corner and hairline come in while the note
    // scrolls under the toolbar, so the two bars on one row look alike (RAD).
    let back = super::components::toolbar_surface(
        el().key("toolbar-back")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(super::components::TOOLBAR_RADIUS),
        p,
        1.0,
    )
    .stuck_reveal(8.0);
    let tb_top = toolbar_top(v);
    let tb_h = toolbar_h(v);
    // Align the narrow Source toolbar's left edge with the full-width Find bar (`FIND_NARROW_X`)
    // when both stack, eliminating asymmetric stair-stepping (`FINDPOLISH`).
    let tb_ml = if compact_toolbar(v) { FIND_NARROW_X - source_column(v).gutter } else { TOOLBAR_X };
    // With the find bar on its own row, the stuck toolbar hangs a band of the page's colour
    // from the view's top edge to that row's foot, the width of the note area, which eases out
    // across the row's foot. Text scrolling up goes under the band, never beside the bar.
    let band = find_row(v).then(|| {
        let below = find_top(v) + find_h(v);
        let h = below + FIND_FADE_OUT;
        let start = below - FIND_FADE_IN;
        let mut stops = vec![(0.0, p.bg)];
        stops.extend((0..=8).map(|k| {
            let t = k as f32 / 8.0;
            let y = start + t * (FIND_FADE_IN + FIND_FADE_OUT);
            (y / h, p.bg.alpha(1.0 - t * t * (3.0 - 2.0 * t)))
        }));
        el().key("find-band")
            .pin(Some(-(source_column(v).gutter + tb_ml)), Some(-tb_top), None, None)
            .size(doc_width(v), h)
            .linear_gradient(std::f32::consts::PI, stops)
            .inert()
            .stuck_reveal(8.0)
    });
    super::quiet_chrome(
        super::focus::stop(super::components::toolbar_row("toolbar"))
            .self_start()
            .h(tb_h)
            .mb(if compact_toolbar(v) { 12.0 } else { 64.0 - TOOLBAR_TOP - TOOLBAR_H })
            // The first icon lines up with the text: 4 points of padding, then the 6 points from
            // a button's edge to its icon (or with `FIND_NARROW_X` while stacked above narrow Find).
            .ml(tb_ml)
            .sticky_top(tb_top)
            // A press between the buttons stays on the toolbar. The column under it would move
            // the caret to the end of the note.
            .on_press(|_: &mut App| {})
            .label("Formatting")
            // One Tab stop, Left and Right inside it (FOCUS). A click on a button leaves the
            // keyboard in the note, so the format applies where the caret is. Tab goes on into the
            // note with the caret where it was.
            .on_key(|s: &mut App, ev: &KeyEvent, tx| s.tab_into_note(crate::focus::Pane::Note, ev, tx))
            .keeps_text_selection()
            .children(band)
            .child(back)
            .child(toggle("fmt-bold", &BOLD, tip("Bold", "writer.bold"), Fmt::Bold, active.bold))
            .child(toggle("fmt-italic", &ITALIC, tip("Italic", "writer.italic"), Fmt::Italic, active.italic))
            .child(toggle("fmt-strike", &STRIKE, tip("Strikethrough", "writer.strikethrough"), Fmt::Strike, active.strike))
            .child(toggle("fmt-heading", &HEADING, "Heading".to_string(), Fmt::Heading, active.heading))
            .child(sep("sep-1"))
            .child(btn("fmt-link", &LINK, tip("Insert link", "writer.link"), Fmt::Link))
            .child(btn("fmt-wiki", &WIKI, tip("Insert note link", "writer.wiki-link"), Fmt::Wiki))
            .child(sep("sep-2"))
            .child(toggle("fmt-bullets", &BULLETS, tip("Bulleted list", "writer.bulleted-list"), Fmt::Bullet, active.bullet))
            .child(toggle("fmt-numbers", &NUMBERS, tip("Numbered list", "writer.numbered-list"), Fmt::Number, active.number))
            .child(toggle("fmt-task", &TASK, tip("Task", "writer.task-list"), Fmt::Task, active.task))
            .child(toggle("fmt-quote", &QUOTE, tip("Quote", "writer.blockquote"), Fmt::Quote, active.quote))
            .child(toggle("fmt-code", &CODE, tip("Inline code", "writer.inline-code"), Fmt::Code, active.code))
            .child(sep("sep-3"))
            .child(IconButton::new(p, "fmt-image", &IMAGE, tip(crate::commands::INSERT_IMAGE, "app.insert-image")).size(IconButtonSize::Md).on_press(|s: &mut App, tx| s.pick_image(tx)))
            .child(sep("sep-4"))
            .child(lock_button(v)),
        v,
    )
}

/// The note's folder and name, in the title bar; a click on the name renames it.
pub(super) fn crumb(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let active = s.active.clone().unwrap_or_default();
    let dir = md::dir(&active).to_string();
    let style = styles::control();
    // The separator and the extension read on every theme at 4.5:1.
    let quiet = Roles::panel(p);
    // A long folder or name is cut to the bar's room: the folder keeps its end, the name its start.
    // The name has its room first: the folder takes what the name leaves, up to its own width,
    // and keeps at least "…". Once the title has a width, the cuts are made here (`crumb_fit`).
    let name = md::base(&active).to_string();
    let reloaded = s.reader.reloaded.is_some();
    let locked = s.is_locked(&active);
    let unlocked = s.note_unlocked(&active);
    let note_mode = s.note_mode();
    let copy_w = 24.0 + 6.0;
    let tabs_w = 24.0 + 12.0;
    let lock_w = if locked { 24.0 + 6.0 } else { 0.0 };
    let note_pill_w = if note_mode { 84.0 + 6.0 } else { 0.0 };
    let fit = s.renaming.is_none().then(|| rune::memo::layout_size("title")).flatten().map(|[w, _]| {
        let pad = if v.left_visible() { 20.0 } else { 6.0 } + 8.0;
        let mark = if reloaded { 6.0 + super::reader::reloaded_w() } else { 0.0 };
        crumb_fit(&dir, &name, (w - pad - mark - copy_w - tabs_w - lock_w - note_pill_w).max(0.0), style)
    });
    let copy_btn = super::components::IconButton::new(p, "copy-path", &super::icons::COPY, "Copy full path")
        .size(super::components::IconButtonSize::Sm)
        .aria_label("Copy file path")
        .tint(quiet.faint, p.ink)
        .focus_stop()
        .keeps_text_selection()
        .no_window_drag()
        .on_press(super::titlebar::act(|s, tx| s.copy_path(tx)));
    let mut r = row()
        .key("crumb")
        .h(24.0)
        .shrink()
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .role("toolbar")
        .label("File path")
        .focus_group()
        .child(copy_btn);
    if !dir.is_empty() {
        let folder = match &fit {
            Some((folder, _)) => text(folder.clone()).font(style).color(quiet.faint).truncate_head().shrink().min_w(0.0),
            None => {
                let whole = rune::text::measure(&dir, &[], style, None).0;
                let least = rune::text::measure("…", &[], style, None).0.min(whole);
                text(dir.clone()).font(style).color(quiet.faint).truncate_head().w(0.0).grow(1.0).min_w(least).max_w(whole)
            }
        };
        let folder_el = if note_mode {
            folder
        } else {
            let (dir_c, act_c) = (dir.clone(), active.clone());
            super::components::Highlight::chrome(p, super::tokens::Zone::Chrome)
                .key("crumb-folder")
                .apply(
                    super::focus::stop(row())
                        .key("crumb-folder")
                        .h(24.0)
                        .center_y()
                        .shrink()
                        .min_w(0.0)
                        .px(5.0)
                        .mx(-5.0)
                        .radius(super::tokens::radius::CONTROL)
                        .no_window_drag()
                        .role("button")
                        .label(format!("Reveal folder {dir} in sidebar"))
                        .help("Reveal folder in sidebar")
                        .keeps_text_selection()
                        .control(move |s: &mut App, tx| {
                            s.close_layers(tx);
                            s.reveal_folder_in_sidebar(&dir_c, &act_c, tx);
                        })
                        .child(folder),
                )
        };
        r = r.child(folder_el).child(label("/", style, quiet.faint));
    }
    let cut = fit.as_ref().is_some_and(|(_, shown)| *shown != name);
    let shown = fit.map_or_else(|| name.clone(), |(_, shown)| shown);
    let mut name_el = text(shown).font(style).color(p.ink2).truncate().shrink().min_w(0.0);
    name_el = if cut { name_el.label(name.clone()).help(name_tip(&active)) } else { name_el.help_when_truncated(name_tip(&active)) };
    let mut r = match &s.renaming {
        None if note_mode => r.child(
            row()
                .key("crumb-file")
                .h(24.0)
                .center_y()
                .shrink()
                .min_w(0.0)
                .no_window_drag()
                .child(name_el),
        ),
        None => r.child(
            super::components::Highlight::chrome(p, super::tokens::Zone::Chrome)
                .key("crumb-file")
                .apply(
                    super::focus::stop(row())
                        .key("crumb-file")
                        .h(24.0)
                        .center_y()
                        .shrink()
                        .min_w(0.0)
                        .px(5.0)
                        .mx(-5.0)
                        .radius(super::tokens::radius::CONTROL)
                        .no_window_drag()
                        .role("button")
                        .label("Rename note")
                        .help("Rename note")
                        .cursor(rune::Cursor::Text)
                        .keeps_text_selection()
                        .control(super::titlebar::act(|s, tx| s.start_rename(tx)))
                        .child(name_el),
                ),
        ),
        Some(edit) => {
            // The field grows with the name up to the title's room, and the name
            // then scrolls inside it under the caret.
            let w = rune::text::measure(&edit.text, &[], style, None).0.ceil().max(56.0) + 18.0;
            let least = 56.0 + 18.0;
            r.child(
                row()
                    .key("rename-row")
                    .shrink()
                    .min_w(0.0)
                    .center_y()
                    .child(
                        input_focus_ring(
                            el().key("rename-box").no_window_drag().w(w).shrink().min_w(least).px(5.0).py(2.0).mx(-5.0).radius(super::tokens::radius::CONTROL).fill(p.soft),
                            p,
                        )
                        .child(
                            super::focus::stop(text_input(edit, style))
                                .key("rename")
                                .single_line()
                                .w_full()
                                .color(p.ink)
                                .label("Note name")
                                .caret(p.ink, p.sel)
                                .on_edit(|s: &mut App| s.renaming.get_or_insert_with(|| TextEdit::new("")))
                                .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                                    for a in s.keymap.lookup(Ctx::Field, ev) {
                                        match a.id {
                                            "field.submit" => {
                                                s.commit_rename(tx);
                                                return true;
                                            }
                                            "field.cancel" => {
                                                if !s.esc_takes_notice() {
                                                    s.cancel_rename(tx);
                                                }
                                                return true;
                                            }
                                            _ => {}
                                        }
                                    }
                                    if ev.key == Key::Escape && !ev.mods.logo && s.keymap.chords("field.cancel").contains(&"Esc") {
                                        if !s.esc_takes_notice() {
                                            s.cancel_rename(tx);
                                        }
                                        return true;
                                    }
                                    if ev.key == Key::Tab && !crate::focus::chord(ev) {
                                        s.commit_rename_inline();
                                        let next = if ev.mods.shift {
                                            if s.docked().0 {
                                                if s.note_mode() { "foot-settings" } else { "foot-tags" }
                                            } else {
                                                "toggle-left"
                                            }
                                        } else {
                                            "tabs-menu-btn"
                                        };
                                        tx.focus(next, true);
                                        return true;
                                    }
                                    false
                                })
                                .on_window_focus(|_s: &mut App, _f, _tx| {}),
                        ),
                    ),
            )
        }
    };
    if note_mode {
        r = r.child(
            super::components::Button::pill(p, "note-mode-pill", "Single file")
                .sm()
                .aria_label("Single file · Open containing folder")
                .help("Open containing folder")
                .focus_stop()
                .keeps_text_selection()
                .on_press(super::titlebar::act(|s, tx| s.open_note_folder(tx)))
                .no_window_drag(),
        );
    }
    if locked {
        let badge = if unlocked {
            IconButton::new(p, "crumb-lock", &super::icons::LOCK, "Unlocked · Click to lock now")
                .size(IconButtonSize::Sm)
                .tint(p.acc, p.acc)
                .focus_stop()
                .keeps_text_selection()
                .on_press(super::titlebar::act(|s, tx| {
                    s.relock();
                    tx.focus(crate::focus::UNLOCK_PASS, false);
                }))
                .no_window_drag()
        } else {
            row()
                .key("crumb-lock")
                .size(20.0, 24.0)
                .center()
                .no_window_drag()
                .label("Locked note")
                .help("Locked note")
                .child(icon(&super::icons::LOCK, 13.0).color(p.mute))
        };
        r = r.child(badge);
    }
    // After an outside change (RD-33).
    if reloaded { r.child(super::reader::reloaded(v)) } else { r }
}

/// The folder and the name the crumb shows in `room`, the title's width inside its padding,
/// cut here rather than by Rune, so each one's box ends where its ink does: "/" sits as close
/// after a cut folder as after one shown whole (ELGAP). The name keeps its start and
/// has its room first; the folder keeps its end and takes what the name leaves, at least "…".
fn crumb_fit(dir: &str, name: &str, room: f32, style: TextStyle) -> (String, String) {
    let width = |t: &str| rune::text::measure(t, &[], style, None).0;
    let gap = 6.0;
    let slash = if dir.is_empty() { 0.0 } else { gap + width("/").ceil() + gap };
    let least = if dir.is_empty() { 0.0 } else { width("…").min(width(dir)).ceil() };
    // Rune rounds each text box up to whole device pixels: keep a point to spare.
    let fits = |t: &str, w: f32| width(t) <= w - 1.0;
    let name_room = room - slash - least;
    let shown = if fits(name, name_room) { name.to_string() } else { cut_end(name, name_room, &fits) };
    let folder_room = room - slash - width(&shown).ceil();
    let folder = if dir.is_empty() || fits(dir, folder_room) { dir.to_string() } else { cut_head(dir, folder_room, &fits) };
    (folder, shown)
}

/// The longest start of `t` that fits `w` with "…" after it, or "…" alone.
fn cut_end(t: &str, w: f32, fits: &dyn Fn(&str, f32) -> bool) -> String {
    let chars: Vec<char> = t.chars().collect();
    (1..chars.len()).rev().map(|n| format!("{}…", chars[..n].iter().collect::<String>().trim_end())).find(|c| fits(c, w)).unwrap_or_else(|| "…".into())
}

/// The longest end of `t` that fits `w` with "…" before it, or "…" alone.
fn cut_head(t: &str, w: f32, fits: &dyn Fn(&str, f32) -> bool) -> String {
    let chars: Vec<char> = t.chars().collect();
    (1..chars.len()).map(|n| format!("…{}", chars[n..].iter().collect::<String>().trim_start())).find(|c| fits(c, w)).unwrap_or_else(|| "…".into())
}

/// The source font at size `E`. Each line scales by `Settings::line_height` over the iA fonts'
/// natural 1.3 em (`WR-07`: 155 percent at Default); a heading's span keeps that ratio at its own size.
pub fn ed_style(v: V) -> TextStyle {
    let set = v.s.settings();
    let size = v.view.and_then(|sp| sp.size_override).unwrap_or(set.size as f32);
    note(theme::resolve_editor_font(&set.font).family, size, line_h_for(size, set.line_height)).features("'liga' 0, 'clig' 0, 'calt' 0")
}

/// The source's line height at size `e` for a chosen `LineHeight` step (`WR-07`, `P-MD-08`).
pub fn line_h_for(e: f32, lh: crate::store::LineHeight) -> f32 {
    (e * 1.3 * lh.source_mult()).round()
}

/// The source's default line height at size `e` (WR-07).
#[allow(dead_code)]
pub fn line_h(e: f32) -> f32 {
    line_h_for(e, crate::store::LineHeight::Default)
}

/// The source column (WR-171, WR-172): the preview's rule with the source font's measure.
pub fn source_column(v: V) -> crate::page::Column {
    let set = v.s.settings();
    let (left, right) = docked(v);
    let avg = crate::page::avg_char(theme::resolve_editor_font(&set.font).family);
    crate::page::column(v.vw - left - right, set.size as f32, avg, v.s.wide(), left - right)
}

/// The widths of the docked sidebar and outline (including adjacent `main` frame hairlines),
/// 0 for one that is not docked.
pub(super) fn docked(v: V) -> (f32, f32) {
    let shell = v.shell_frame();
    (
        if v.left_visible() { super::sidebar::W + shell.borders[3] } else { 0.0 },
        if v.right_visible() { super::OUTLINE_W + shell.borders[1] } else { 0.0 },
    )
}

/// The writer (`behavior/writer.md`): one field, painted with the formatting spans of
/// `crate::writer`. The text is the note's Markdown, character for character (WR-01).
/// Memoized on its exact text/style/caret/find inputs so modal overlays, saves, toasts, and
/// hover frames skip cloning thousands of spans and paragraph styles (`COLDPACE`).
/// Used identically by both `Primary` and mounted views (canvas cards, Peek, Open-beside).
pub(super) fn source(v: V, width: f32, room: f32) -> El {
    let s = v.s;
    let is_primary = v.is_primary();
    let doc = v.text();
    let style = ed_style(v);
    let e = style.size;
    let set = s.settings();
    let edit = s.source_edit_of(v.view);
    let caret = edit.map_or(0, |ed| ed.focus.min(doc.len()));
    let focus = (is_primary && set.paragraph_focus).then(|| md::para_range(doc, caret));
    let gutter = if doc.is_empty() {
        0.0
    } else if is_primary {
        hang_gutter(e).min(room)
    } else {
        // m4: keep at least 12 pt breathing space to the left of hanging `#` marks in Source cards.
        hang_gutter(e).min((room - 12.0).max(0.0))
    };
    let card_find_q = (!is_primary && matches!(v.view.map(|sp| &sp.id), Some(crate::note_view::ViewId::Card(_))))
        .then(|| s.canvas_find_query())
        .flatten();
    let pad_top = if is_primary && set.typewriter_scroll { v.vh * 0.5 } else { 0.0 };
    let wstate = v.wstate();
    let version = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            (
                s.text_key_of(v.view).hash_val(),
                edit.map(|ed| (ed.anchor, ed.focus, ed.focused, ed.preedit())),
                e.to_bits(),
                &set.font,
                set.line_height,
                s.sys_fonts_ready,
                set.spellcheck,
                v.p as *const crate::theme::Pal as usize,
                s.names_gen,
                v.interactive(),
            ),
            (
                width.to_bits(),
                gutter.to_bits(),
                pad_top.to_bits(),
                focus,
                wstate.top_line.map(|(l, _)| l),
                is_primary.then(|| s.find_query()).flatten(),
                is_primary.then(|| s.find_query().map(|_| (s.find_opts(), s.reader.find.cur, s.reader.reveal.place_n()))).flatten(),
                card_find_q,
            ),
        )
            .hash(&mut h);
        h.finish()
    };
    let inner = rune::memo(v.key("source"), version, || build_source(v, width, room, false));
    if is_primary {
        inner
    } else {
        let c = Roles::new(v.p);
        let sc = v.scope();
        let live_scroll = v.reader().scroll.clone();
        col()
            .key(v.key(crate::reader::SCROLL))
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .fill(c.bg)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .on_scroll_offset(move |at| {
                live_scroll.set([at.offset[1], at.max[1], at.viewport[1], at.viewport[0]]);
            })
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.touch_activity();
                s.in_view(&sc, |s| {
                    let e = s.cur_edit();
                    let n = e.text.len();
                    e.set_selection(n, n);
                    s.focus_editor(tx);
                });
            })
            .child(el().w_full().px(room).pt(12.0).pb(16.0).child(inner))
    }
}

/// Offscreen Source editor built inside `Tx::prepare_text` while reading in Preview so the first
/// `Ctrl+P` hits both `App::wstate.assembled` and Rune's `TextSystem::paragraphs` (`COLDPACE`).
pub(super) fn prepare_source(v: V) -> El {
    let page = source_column(v);
    build_source(v, page.width, page.gutter, true)
}

fn build_source(v: V, width: f32, room: f32, preparing: bool) -> El {
    let p = v.p;
    let s = v.s;
    let is_primary = v.is_primary();
    let sc = v.scope();
    let doc = v.text();
    let style = ed_style(v);
    let e = style.size;
    let c = Roles::new(p);
    let ink = crate::writer::Ink::new(&c);
    let edit = s.source_edit_of(v.view);
    let caret = edit.map_or(0, |e| e.focus.min(doc.len()));
    let focus = (is_primary && s.settings().paragraph_focus).then(|| md::para_range(doc, caret));
    // The field reaches a gutter left of the column, and every line starts at the column, so
    // marks hang in the gutter (WR-26). An empty note has no marks to hang, and Rune does not
    // indent a placeholder, so it takes no gutter: "Start writing…" sits on the column too.
    let gutter = if doc.is_empty() {
        0.0
    } else if is_primary {
        hang_gutter(e).min(room)
    } else {
        hang_gutter(e).min((room - 12.0).max(0.0))
    };
    let (spans, strikes, para_styles) = s.source_spans_and_styles_of(v.view, e, &ink, focus, gutter);
    let mut marks = Vec::new();
    // Typewriter scrolling centres this character's line (WR-88).
    let at = if caret < doc.len() {
        Some(caret..caret + doc[caret..].chars().next().map_or(1, char::len_utf8))
    } else {
        doc[..caret].chars().next_back().map(|ch| caret - ch.len_utf8()..caret)
    };
    if let Some(r) = at {
        marks.push(TextHighlight::new(r, Color::TRANSPARENT).key(v.key(crate::writer_app::CARET)));
    }
    if let Some((line, _)) = v.wstate().top_line {
        let a = md::line_start(doc, line);
        if let Some(ch) = doc[a..].chars().next() {
            marks.push(TextHighlight::new(a..a + ch.len_utf8(), Color::TRANSPARENT).key(v.key(crate::writer_app::LINE_AT)));
        }
    }
    // Find paints every match as the reader does (RD-59, WR-118): the find background, and the
    // current one solid accent with background-coloured letters.
    if is_primary && s.find_query().is_some() {
        let cur = s.reader.find.cur;
        for (k, r) in s.source_matches().into_iter().enumerate() {
            if r.is_empty() {
                if k == cur {
                    let anchor = if r.start < doc.len() {
                        Some(r.start..r.start + doc[r.start..].chars().next().map_or(1, char::len_utf8))
                    } else {
                        doc[..r.start].chars().next_back().map(|ch| r.start - ch.len_utf8()..r.start)
                    };
                    if let Some(ar) = anchor {
                        if let Some(n) = s.reader.reveal.place_n() {
                            marks.push(TextHighlight::new(ar.clone(), Color::TRANSPARENT).key(crate::reader::place_key(n)));
                        }
                        marks.push(TextHighlight::new(ar, Color::TRANSPARENT).key(crate::reader::FIND_CUR));
                    }
                }
                continue;
            }
            if k == cur && let Some(n) = s.reader.reveal.place_n() {
                marks.push(TextHighlight::new(r.clone(), Color::TRANSPARENT).key(crate::reader::place_key(n)));
            }
            marks.push(if k == cur { TextHighlight::new(r, c.find_current).color(c.find_current_text).key(crate::reader::FIND_CUR) } else { TextHighlight::new(r, c.find) });
        }
    } else if !is_primary
        && matches!(v.view.map(|sp| &sp.id), Some(crate::note_view::ViewId::Card(_)))
        && let Some(matcher) = s.canvas_find_matcher()
    {
        for (k, r) in matcher.find_ranges(doc).into_iter().enumerate() {
            if r.is_empty() {
                continue;
            }
            if k == 0 {
                marks.push(
                    TextHighlight::new(r, c.find_current)
                        .color(c.find_current_text)
                        .key(v.key(crate::reader::FIND_CUR)),
                );
            } else {
                marks.push(TextHighlight::new(r, c.find));
            }
        }
    }
    let fallback = TextEdit::new(if (preparing || !is_primary) && edit.is_none() { doc } else { "" });
    let pad_top = if is_primary && s.settings().typewriter_scroll { v.vh * 0.5 } else { 0.0 };
    let sc_e = sc.clone();
    let sc_c = sc.clone();
    let sc_p = sc.clone();
    let sc_k = sc.clone();
    let sc_l = sc.clone();
    let input = text_input(edit.unwrap_or(&fallback), style)
        .key(v.key("editor"))
        .w_full()
        .color(ink.text);
    let input = writer_caret(input, &c)
        .hint("Start writing…", c.ghost)
        .spellcheck(s.settings().spellcheck)
        .label("Note")
        .spans(spans)
        .strikes(strikes)
        .text_highlights(marks)
        .on_edit(move |s: &mut App| {
            s.editor_accessed = true;
            s.cur_edit_of(&sc_e)
        })
        .on_input_change(move |s: &mut App, tx: &mut Tx| {
            s.in_view(&sc_c, |s| {
                s.after_edit();
                s.ac_after_edit();
                s.quiet_record_typing(tx);
            });
        })
        .on_focus_change(|s: &mut App, focused, _| {
            if !focused {
                s.wake_quiet_typing(false);
            }
        })
        .on_window_focus(|s: &mut App, focused, _| {
            if !focused {
                s.wake_quiet_typing(false);
            }
        })
        .on_input_paste(move |s: &mut App, content, tx| s.in_view(&sc_p, |s| s.paste_content(content, tx)))
        .on_input_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| s.in_view(&sc_k, |s| on_editor_key(s, ev, tx)));
    // Each line is laid out on its own, so a keystroke reshapes only its line (WR-224), in the
    // direction of its own first strong character.
    let sc_menu = sc.clone();
    let input = with_edit_menu_in(input, v.key("editor"), sc_menu)
        .paragraph_styles(para_styles)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.field_laid_out(r, tx)));
    let inner_child = if is_primary {
        super::focus::note_box(el().w_full()).child(input)
    } else {
        el().w_full().child(input)
    };
    el().key(v.key("source")).w(width + gutter).ml(-gutter).pt(pad_top).child(inner_child)
}

pub(crate) use crate::writer::{hang_gutter, paragraph_styles};

/// Quire's own menu on a right-click in field `key` where Rune has no native one, as on Linux
/// (WR-135, SHEET-032). Elsewhere the field keeps Rune's menu, spelling included.
pub fn with_edit_menu(input: rune::El, key: &'static str) -> rune::El {
    with_edit_menu_in(input, key.to_string(), crate::note_view::ViewScope::Primary)
}

/// Scoped variant of [`with_edit_menu`] for both Primary and mounted canvas/Peek/Beside editors.
pub fn with_edit_menu_in(input: rune::El, key: String, scope: crate::note_view::ViewScope) -> rune::El {
    if rune::popup_menu_supported() {
        return input;
    }
    input.on_secondary_press(move |s: &mut App, at, tx| {
        let k = key.clone();
        s.in_view(&scope, |s| s.open_menu(crate::layer::MenuOf::Edit(k), (at.x, at.y), tx));
    })
}

/// The writer's caret and selection, shared with the edit sheet: an accent caret in Rune's own
/// shape, a 1.5 point bar that doesn't blink (WR-175, SHEET-029, adapted), and selected text in
/// the strong colour over the selection (WR-176).
pub(super) fn writer_caret(input: El, c: &Roles) -> El {
    let sel = rune::SelectionStyle::new(c.selection).ink(c.strong).inactive(c.selection, Some(c.strong));
    input.caret(c.accent, c.selection).selection_style(sel)
}

fn is_editor_motion_or_edit_key(ev: &KeyEvent) -> bool {
    let m = ev.mods;
    match ev.key {
        Key::Text(_) => !m.ctrl && !m.cmd && !m.alt && !m.logo,
        Key::Enter | Key::Backspace | Key::Delete | Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown => true,
        _ => false,
    }
}

/// Floating inline autocomplete popover for `[[wiki]]`, `#tag`, and URL prefixes in Source.
fn ac_popover(v: V) -> Option<El> {
    ac_popover_for(v, crate::writer::AcTarget::Source, None)
}

/// Selection-anchored floating mini-bar for Zen Source editing (`P-ZEN-03`).
/// Reuses canonical `components::mini_bar` (`28 pt` tall, `Elevation::Toolbar`) and `24 × 24`
/// `mini_button`s with `12 pt` icons, anchored `6 pt` above selection start (flipping below
/// near the top edge).
pub fn selection_mini_bar(v: V) -> Option<El> {
    use super::components::{mini_bar, mini_bar_w, mini_button, selection_bar_pos};
    use super::icons::{BOLD, CODE, ITALIC, LINK};
    use super::tokens::motion;
    use crate::format::Fmt;

    if v.s.selection_bar_mode() != Some(crate::reader::SelBarMode::ZenSource) {
        return None;
    }
    let anchor = v.sel_bar?;
    let bar_w = mini_bar_w(4);
    let place = selection_bar_pos(anchor.first, anchor.last, bar_w, anchor.viewport)?;
    let p = v.p;
    let tip = |name: &str, id: &str| v.s.keymap.tip(name, id);
    let (doc, caret) = if v.s.mode == Mode::Edit {
        if let Some(e) = v.s.wysiwym_active_edit() {
            (e.text.as_str(), e.focus.min(e.text.len()))
        } else {
            (v.s.active_text(), 0)
        }
    } else {
        let doc = v.s.active_text();
        let caret = v.s.active.as_ref().and_then(|a| v.s.edits.get(a)).map_or(0, |e| e.focus.min(doc.len()));
        (doc, caret)
    };
    let active = crate::writer::active_formats(doc, caret);
    let tint = |on: bool| on.then_some((p.acc, p.acc));
    let bold = mini_button(p, "sel-bar-bold", &BOLD, &tip("Bold", "writer.bold"), tint(active.bold))
        .control(|s: &mut App, tx| s.format(Fmt::Bold, tx));
    let italic = mini_button(p, "sel-bar-italic", &ITALIC, &tip("Italic", "writer.italic"), tint(active.italic))
        .control(|s: &mut App, tx| s.format(Fmt::Italic, tx));
    let code = mini_button(p, "sel-bar-code", &CODE, &tip("Inline code", "writer.inline-code"), tint(active.code))
        .control(|s: &mut App, tx| s.format(Fmt::Code, tx));
    let link = mini_button(p, "sel-bar-link", &LINK, &tip("Insert link", "writer.link"), None)
        .control(|s: &mut App, tx| s.format(Fmt::Link, tx));
    Some(
        super::focus::stop(mini_bar(p, "sel-minibar"))
            .pin(Some(place.x), Some(place.y), None, None)
            .paint_order(46)
            .keeps_text_selection()
            .on_press(|_: &mut App| {})
            .label("Formatting actions")
            .transition(motion::modal_fade(motion::InputSource::Pointer))
            .child(bold)
            .child(italic)
            .child(code)
            .child(link),
    )
}

/// Shared floating inline autocomplete popover rendered over Source (`doc-main`), Edit Sheet /
/// Card Mini-Editor (`sheet-scrim`), and Map inline editing (`map-canvas`).
pub(super) fn ac_popover_for(v: V, target: crate::writer::AcTarget, fallback: Option<[f32; 2]>) -> Option<El> {
    let (trig, items, active_idx, total) = v.s.ac_state_for(target)?;
    let p = v.p;
    let quiet = Roles::panel(p);
    const POP_W: f32 = 264.0;
    const ROW_H: f32 = 28.0;
    const HEAD_H: f32 = 22.0;
    const FOOT_H: f32 = 20.0;
    let extra = total.saturating_sub(items.len());
    let pop_h = HEAD_H + items.len() as f32 * ROW_H + if extra > 0 { FOOT_H } else { 0.0 } + 10.0;
    let doc_w = doc_width(v).max(POP_W + 24.0);
    let (x, y) = match (v.caret, v.caret_view) {
        (Some(cr), Some(vr)) if vr[2] > 0.0 && vr[3] > 0.0 => {
            let rx = (cr[0] - vr[0]).clamp(12.0, (vr[2] - POP_W - 12.0).max(12.0));
            let below = cr[1] + cr[3] + 6.0 - vr[1];
            let ry = if below + pop_h <= vr[3] - 12.0 {
                below.max(12.0)
            } else {
                (cr[1] - pop_h - 6.0 - vr[1]).max(12.0)
            };
            (rx, ry)
        }
        _ => match fallback {
            Some([fx, fy]) => (
                fx.clamp(12.0, (v.vw - POP_W - 12.0).max(12.0)),
                fy.clamp(12.0, (v.vh - pop_h - 12.0).max(12.0)),
            ),
            None => match target {
                crate::writer::AcTarget::Source => (
                    source_column(v).gutter.clamp(16.0, (doc_w - POP_W - 16.0).max(16.0)),
                    (top_band(v) + 56.0).min((v.vh - pop_h - 48.0).max(24.0)),
                ),
                crate::writer::AcTarget::Sheet | crate::writer::AcTarget::MapInline | crate::writer::AcTarget::BoardComposer => (
                    ((v.vw - POP_W) * 0.5).max(12.0),
                    (v.vh * 0.5 + 16.0).min((v.vh - pop_h - 16.0).max(12.0)),
                ),
            },
        },
    };
    let heading = match trig.kind {
        crate::writer::AcKind::Wiki if trig.query.contains('#') => "Link heading",
        crate::writer::AcKind::Wiki => "Link note",
        crate::writer::AcKind::Tag => "Insert tag",
        crate::writer::AcKind::Url => "Insert URL",
    };
    let mut list = col()
        .w_full()
        .gap(1.0)
        .child(
            row()
                .w_full()
                .h(HEAD_H)
                .px(8.0)
                .center_y()
                .justify_between()
                .child(super::components::section_header(p, heading, false))
                .child(
                    row()
                        .gap(super::tokens::space::PX_6)
                        .center_y()
                        .child(super::components::key_hint(p, "Tab Enter", "Insert", quiet.faint))
                        .child(super::components::kbd(p, "Esc")),
                ),
        );
    for (i, item) in items.iter().enumerate() {
        let on = i == active_idx;
        let mut r = super::components::Highlight::controlled(p, on)
            .apply(
                row()
                    .key(format!("ac-item:{i}"))
                    .w_full()
                    .h(ROW_H)
                    .px(8.0)
                    .gap(8.0)
                    .center_y()
                    .justify_between()
                    .radius(super::tokens::radius::CONTROL)
                    .cursor(rune::Cursor::Pointer)
                    .role("option")
                    .label(item.label.clone()),
            )
            .on_hover(move |s: &mut App| {
                s.wstate.ac_idx = i;
            })
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.ac_accept(Some(i), tx);
            })
            .child(text(item.label.clone()).font(sans(scale::BODY, if on { weight::MEDIUM } else { weight::REGULAR })).color(if on { p.acc } else { p.ink }).truncate().shrink().min_w(0.0));
        if !item.sub.is_empty() {
            r = r.child(text(item.sub.clone()).font(styles::small()).color(quiet.faint).truncate());
        }
        list = list.child(r);
    }
    if extra > 0 {
        list = list.child(
            row()
                .key("ac-more")
                .w_full()
                .h(FOOT_H)
                .px(8.0)
                .center_y()
                .child(text(format!("+{extra} more")).font(sans(scale::CAPTION, weight::REGULAR)).color(quiet.faint)),
        );
    }
    Some(
        super::components::popup_frame(el(), v.p)
            .radius(super::tokens::radius::CONTROL)
            .key("ac-pop")
            .pin(Some(x), Some(y), None, None)
            .w(POP_W)
            .padding(4.0)
            .paint_order(60)
            .preserve_focus_on_press(true)
            .keeps_text_selection()
            .role("listbox")
            .label(heading)
            .child(list),
    )
}

fn is_typing_key(ev: &KeyEvent) -> bool {
    if crate::focus::chord(ev) {
        return false;
    }
    matches!(ev.key, Key::Text(_) | Key::Enter | Key::Backspace | Key::Delete | Key::Tab)
}

fn on_editor_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // A caret move that follows a key is not a click (see `App::check_link_click`), and
    // typewriter scrolling follows keyboard caret moves (`App::poll_writer`).
    s.key_moved = true;
    s.wstate.follow = true;
    if !matches!(ev.key, Key::Escape) && !crate::focus::chord(ev) {
        s.zen_record_keystroke();
    }
    if is_typing_key(ev) {
        s.quiet_record_typing(tx);
    }
    // The field would keep Escape, so the writer's Esc order runs here (WR-77), for Esc with
    // a modifier too: the field gives up the keyboard on any Esc.
    if matches!(ev.key, Key::Escape) {
        if s.ac_dismiss() {
            return true;
        }
        if s.active_view != crate::note_view::ViewId::Primary {
            s.canvas_escape_from_mounted_editor(tx);
            return true;
        }
        return s.writer_escape(tx);
    }
    // F3: Inside a mounted Source editor (card, Peek, or Open beside), handle Ctrl+Z / Ctrl+Shift+Z
    // / Ctrl+Y so undo seamlessly falls through to canvas/note history when another view edited
    // the note or Peek was freshly opened.
    if s.active_view != crate::note_view::ViewId::Primary
        && (ev.mods.cmd || ev.mods.ctrl)
        && !ev.mods.alt
        && !ev.mods.logo
    {
        let is_z = matches!(&ev.key, Key::Command('z') | Key::Command('Z'))
            || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("z"));
        let is_y = !ev.mods.shift
            && (matches!(&ev.key, Key::Command('y') | Key::Command('Y'))
                || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("y")));
        if is_z || is_y {
            let redo = is_y || ev.mods.shift;
            return s.canvas_source_undo_in_view(redo);
        }
    }
    if s.ac_active() {
        if ev.mods == rune::Mods::default() {
            match ev.key {
                Key::Down => {
                    s.ac_step(true);
                    return true;
                }
                Key::Up => {
                    s.ac_step(false);
                    return true;
                }
                Key::Enter | Key::Tab => {
                    s.ac_accept(None, tx);
                    return true;
                }
                _ => {}
            }
        } else if ev.mods == (rune::Mods { shift: true, ..Default::default() }) && ev.key == Key::Tab {
            s.ac_step(false);
            return true;
        }
    }
    if ev.mods == rune::Mods::default() && matches!(ev.key, Key::PageUp | Key::PageDown) {
        s.scroll_page(matches!(ev.key, Key::PageDown), tx);
        return true;
    }
    if (ev.mods.cmd || ev.mods.ctrl)
        && ev.mods.shift
        && !ev.mods.alt
        && !ev.mods.logo
        && (matches!(&ev.key, Key::Command('v')) || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("v")))
    {
        s.paste_plain(tx);
        return true;
    }
    if (ev.mods.cmd || ev.mods.ctrl) && !ev.mods.alt && !ev.mods.shift && !ev.mods.logo && matches!(ev.key, Key::Home | Key::End) {
        let end = matches!(ev.key, Key::End);
        let pos = if end { s.active_text().len() } else { 0 };
        s.cur_edit().set_selection(pos, pos);
        s.note_editor_key(tx);
        let to = if end { s.reader.scroll.get()[1] } else { 0.0 };
        s.travel_commit(to, tx);
        return true;
    }
    if is_editor_motion_or_edit_key(ev) {
        s.note_editor_key(tx);
    }
    if s.writer_auto_pair_key(ev, tx) {
        return true;
    }
    // The writer's editing keys come from the keymap, so a preset changes them here too.
    match s.keymap.lookup(Ctx::Writer, ev).iter().find_map(|a| crate::keys::handler(a.id)) {
        Some(run) => {
            run(s, tx);
            true
        }
        None => false,
    }
}

/// 1234 as "1,234", as `toLocaleString` writes it in English.
pub fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn no_tab(v: V) -> El {
    let p = v.p;
    let hints: &[(&str, &str)] = if v.s.note_mode() {
        &[("Open a note", "app.quick-switcher"), ("All commands", "app.command-palette")]
    } else {
        &[("Open a note", "app.quick-switcher"), ("New note", "app.new-note"), ("All commands", "app.command-palette"), ("Search", "app.search-notes")]
    };
    let mut c = col().key("hints").w(260.0).gap(12.0);
    for (i, &(l, id)) in hints.iter().enumerate() {
        let Some(run) = crate::keys::handler(id) else { continue };
        let hk = format!("hint-{i}");
        c = c.child(
            super::components::Highlight::chrome(p, super::tokens::Zone::Chrome)
                .key(hk.clone())
                .apply(
                    super::focus::stop(row())
                        .key(hk)
                        .gap(24.0)
                        .px(6.0)
                        .py(4.0)
                        .radius(6.0)
                        .justify_between()
                        .hover_group()
                        .role("button")
                        .label(l)
                        .control(move |s: &mut App, tx| run(s, tx))
                        .child(label(l, styles::body(), p.ink2).group_color(p.acc))
                        .child(super::components::kbd(p, v.s.keymap.label(id))),
                ),
        );
    }
    c
}

fn empty_vault(v: V) -> El {
    let p = v.p;
    let path = v.s.vault.as_ref().map_or(String::new(), |x| crate::store::tilde(&x.path));
    super::components::EmptyState::new(p, "empty-vault", "Nothing here yet.")
        .icon(&super::icons::FILE_TEXT)
        .subtitle(md::pretty(&format!("Notes you write here are saved as plain .md files in {path}.")))
        .action(
            super::components::Button::primary(p, "first-note", "Create your first note")
                .aria_label("New note")
                .focus_stop()
                .trailing(label(v.s.keymap.label("app.new-note"), keys(11.0), p.on_acc.alpha(0.8)))
                .on_press(|s: &mut App, tx| s.new_note(None, tx)),
        )
        .el()
        .max_w(380.0)
}
