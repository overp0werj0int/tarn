//! The reader's chrome over the page (`behavior/reader.md`): the find bar, the help sheet,
//! toasts, the reading progress line and the "reloaded" mark.

use rune::{Color, El, Key, KeyEvent, ScrollSpec, Tx, col, el, icon, row, text, text_input};

use super::V;
use super::components::{
    Hint, Button, Control, EmptyState, Highlight, IconButton, IconButtonSize, MINI_CARD_HEADER_H, MINI_CARD_PAD,
    KeycapGroup, MiniCard, SCROLL_FADE, SearchField, ToggleKind, bar_edge, error_line, faded, input_focus_ring_when,
    kbd, key_hint,
    mini_button, popup_frame, seg, segmented_sm, status_dot, toast_bar,
};
use super::layer::Card;
use super::styles::{self, caption, sans};
use super::tokens::{motion, radius, size, space};
use super::icons::{CHEVRON_DOWN, CHEVRON_RIGHT, CHEVRON_UP, CLOSE, GEAR, SEARCH};
use crate::app::App;
use crate::keymap::Ctx;
use crate::roles::Roles;

/// The find bar's size, and its room from the note area's right edge.
pub const FIND_H: f32 = crate::page::FIND_H;
pub const FIND_REPLACE_H: f32 = crate::page::FIND_REPLACE_H;
pub const FIND_ERR_H: f32 = crate::page::FIND_ERR_H;
pub const FIND_W: f32 = 380.0;
pub const FIND_RIGHT: f32 = space::FLOAT_EDGE;

/// Total height of the top Find header slot for a given note-area width when Find is open
/// without a formatting toolbar (`FINDMODEL`, `FINDSTATE`).
pub(crate) fn find_slot_h_for_width(doc_w: f32) -> f32 {
    crate::page::find_slot_h_for_width(doc_w, super::editor::NARROW_FIND_MAX)
}

/// Total height of the top Find header slot when Find is open without a formatting toolbar.
pub(super) fn find_backing_h(v: V) -> f32 {
    find_slot_h_for_width(super::editor::doc_width(v))
        + if v.s.show_replace_row() { FIND_REPLACE_H } else { 0.0 }
        + if v.s.find_error().is_some() { FIND_ERR_H } else { 0.0 }
}

/// Full-width page-coloured top slot placed in flow above `doc-scroll` whenever Find is open
/// without a formatting toolbar (Preview at any width, or toolbar-hidden Source / zen mode).
/// Keeps `doc-scroll` clipped strictly below `find-bar` so scrolled headings, prose, and table
/// headers never collide with or peek beneath `find-bar` at any width, while painting beneath the
/// reading progress line (`paint_order(38)`) (`FINDMODEL`).
pub fn find_backing(v: V) -> El {
    let bg = Roles::new(v.p).bg;
    let key = if super::editor::narrow_find(v) { "find-narrow-band" } else { "find-band" };
    el().key(key)
        .w_full()
        .h(find_backing_h(v))
        .fill(bg)
        .inert()
        .paint_order(35)
}

/// The find bar (RD-52 to RD-61): 380 by 40, 16 px from the note area's right edge, 10 px
/// under its top, or on its own row under the formatting toolbar when it does not fit beside
/// it (`editor::find_top`). At narrow note-area widths (`<= 680 px`), spans the full usable
/// width with 12 px side margins (`FINDPOLISH`).
pub fn find_bar(v: V) -> El {
    let s = v.s;
    let c = Roles::new(v.p);
    let quiet = Roles::panel(v.p);
    let f = &s.reader.find;
    if !f.open {
        return el();
    }
    let state = s.find_state();
    let find_err = s.find_error();
    let (count, tone, steppers_enabled) = match state {
        crate::reader::FindState::Empty | crate::reader::FindState::Invalid => (String::new(), quiet.faint, false),
        crate::reader::FindState::Pending => (String::new(), quiet.faint, true),
        crate::reader::FindState::NoMatches => ("No matches".to_string(), c.readable_err(), false),
        crate::reader::FindState::Matches(n) => (format!("{} / {n}", f.cur.min(n - 1) + 1), quiet.faint, true),
    };
    let tip = |name: &str, id: &str| s.keymap.tip(name, id);
    let button = |key: &'static str, glyph: &'static rune::Icon, help: String, enabled: bool, run: fn(&mut App, &mut Tx)| {
        IconButton::new(v.p, key, glyph, help)
            .size(IconButtonSize::Sm)
            .tint(quiet.faint, c.text)
            .disabled(!enabled)
            .focus_stop()
            .keeps_text_selection()
            .on_press(run)
    };
    let find_lbl = v.layout().map_or("Find in note", |l| l.spec().find_label);
    let field = text_input(&f.q, sans(13.0, 400.0))
        .key("find-input")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(c.text)
        .hint(find_lbl, quiet.faint)
        .label(find_lbl)
        .caret(c.text, c.selection)
        .on_edit(|s: &mut App| &mut s.reader.find.q)
        .on_input_change(|s: &mut App, tx| s.find_changed(tx))
        .on_input_key(on_find_key);
    let narrow = super::editor::narrow_find(v);
    let top = super::editor::find_top(v);
    let h = super::editor::find_h(v);
    let row_h = if narrow { super::editor::FIND_NARROW_H } else { FIND_H };
    let is_source = matches!(v.layout(), Some(crate::layout::Layout::File(crate::app::Mode::Source | crate::app::Mode::Edit))) && !s.active_locked();
    let show_replace = s.show_replace_row();
    let has_matches = matches!(state, crate::reader::FindState::Matches(_));
    let mut bar = input_focus_ring_when(bar_edge(popup_frame(el(), v.p).radius(radius::CONTROL), &c), v.p, f.q.focused || (show_replace && f.replace.focused))
        .key("find-bar")
        .paint_order(40)
        .on_key(|s: &mut App, ev: &KeyEvent, tx| {
            if matches!(ev.key, Key::Escape) && !ev.mods.logo {
                if !s.esc_takes_notice() {
                    s.close_find(tx);
                }
                return true;
            }
            false
        });
    bar = if narrow {
        bar.pin(Some(super::editor::FIND_NARROW_X), Some(top), Some(super::editor::FIND_NARROW_X), None).h(h)
    } else {
        bar.pin(None, Some(top), Some(FIND_RIGHT), None).size(FIND_W, h)
    };
    let mut top_row = row()
        .w_full()
        .h(row_h)
        .pl(if is_source { 8.0 } else { 12.0 })
        .pr(8.0)
        .gap(8.0)
        .center_y();
    if is_source {
        let glyph = if show_replace { &CHEVRON_DOWN } else { &CHEVRON_RIGHT };
        top_row = top_row.child(button("find-replace-toggle", glyph, tip("Find and replace", "writer.replace"), true, |s, tx| s.toggle_replace(tx)));
    }
    let opt_toggle = |key: &'static str, lbl: &'static str, help: &'static str, on: bool, run: fn(&mut App, &mut Tx)| {
        IconButton::text(v.p, key, lbl, help)
            .size(IconButtonSize::Sm)
            .inner_radius()
            .toggle(ToggleKind::AccentSwitch(on))
            .tint(quiet.faint, c.text)
            .focus_stop()
            .keeps_text_selection()
            .on_press(run)
    };
    top_row = top_row
        .child(icon(&SEARCH, 14.0).color(quiet.faint))
        .child(field)
        .child(
            row()
                .gap(2.0)
                .center_y()
                .preserve_focus_on_press(true)
                .child(opt_toggle("find-case", "Aa", "Match case", f.case_sensitive, |s, tx| s.toggle_find_case(tx)))
                .child(opt_toggle("find-word", "W", "Whole word", f.whole_word, |s, tx| s.toggle_find_word(tx)))
                .child(opt_toggle("find-regex", ".*", "Use regular expression", f.regex, |s, tx| s.toggle_find_regex(tx))),
        )
        .child(text(count).key("find-count").font(styles::control().features(styles::INTER_FEATURES_TNUM)).color(tone))
        .child(
            row()
                .gap(4.0)
                .center_y()
                .preserve_focus_on_press(true)
                .child(button("find-prev", &CHEVRON_UP, tip("Previous match", "find.previous"), steppers_enabled, |s, tx| s.find_step(false, tx)))
                .child(button("find-next", &CHEVRON_DOWN, tip("Next match", "find.next"), steppers_enabled, |s, tx| s.find_step(true, tx)))
                .child(button("find-close", &CLOSE, tip("Close find", "find.close"), true, |s, tx| s.close_find(tx))),
        );
    let mut stack = col().w_full().h_full().child(top_row);
    if let Some(err) = find_err {
        stack = stack.child(
            row()
                .key("find-error-row")
                .w_full()
                .h(FIND_ERR_H)
                .px(12.0)
                .center_y()
                .child(super::components::Divider::horizontal(v.p).key("find-error-div").sm().color(c.hairline_soft).pin_top())
                .child(error_line(v.p, err).key("find-error")),
        );
    }
    if show_replace {
        let rep_btn = |key: &'static str, lbl: &'static str, run: fn(&mut App, &mut Tx)| {
            Button::outline(v.p, key, lbl)
                .sm()
                .disabled(!has_matches)
                .focus_stop()
                .keeps_text_selection()
                .on_press(run)
        };
        let rep_field = text_input(&f.replace, styles::field())
            .key("replace-input")
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .color(c.text)
            .hint("Replace with…", quiet.faint)
            .label("Replace with")
            .caret(c.text, c.selection)
            .on_edit(|s: &mut App| &mut s.reader.find.replace)
            .on_input_key(|s: &mut App, ev: &KeyEvent, tx| {
                if matches!(ev.key, Key::Escape) && !ev.mods.logo {
                    if !s.esc_takes_notice() {
                        s.close_find(tx);
                    }
                    return true;
                }
                if ev.key == Key::Enter && (ev.mods.cmd || ev.mods.ctrl) && !ev.mods.alt && !ev.mods.logo {
                    s.replace_all(tx);
                    return true;
                }
                if ev.key == Key::Enter && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !ev.mods.logo {
                    s.replace_one(tx);
                    return true;
                }
                false
            });
        stack = stack.child(
            row()
                .key("replace-row")
                .w_full()
                .h(FIND_REPLACE_H)
                // Align Replace input with the Search icon column (8 pt pad + 24 pt toggle + 8 pt gap).
                .pl(40.0)
                .pr(8.0)
                .gap(8.0)
                .center_y()
                .child(super::components::Divider::horizontal(v.p).key("replace-row-div").sm().color(c.hairline_soft).pin_top())
                .child(rep_field)
                .child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(rep_btn("replace-one", "Replace", |s, tx| s.replace_one(tx)).preserve_focus_on_press(true))
                        .child(rep_btn("replace-all", "Replace all", |s, tx| s.replace_all(tx))),
                ),
        );
    }
    // It drops from the corner of the title bar's Find button; `Ctrl+F` shows it at once.
    motion::popup(motion::InputSource::Pointer, [1.0, 0.0]).on(bar.child(stack))
}

/// Keys in the find field: Enter, Shift+Enter, Esc and Ctrl+F (KEY items 77 to 80). Esc
/// dismisses the notice first, as on the page (RD-85, WR-77). Esc with a modifier does the
/// same, since the field gives up the keyboard on any Esc.
fn on_find_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(ev.key, Key::Escape) && !ev.mods.logo {
        if !s.esc_takes_notice() {
            s.close_find(tx);
        }
        return true;
    }
    match s.keymap.lookup(Ctx::Find, ev).iter().find_map(|a| crate::keys::handler(a.id)) {
        Some(run) => {
            run(s, tx);
            true
        }
        None => false,
    }
}

/// The help sheet (RD-86 to RD-91, RD-105; in the writer WR-158 to WR-166).
/// The keyboard help, a card in the middle of the window (`super::layer`).
pub(super) fn help_sheet(v: V) -> Card {
    use crate::layout::{FolderLayout, Layout};
    let c = Roles::new(v.p);
    let km = &v.s.keymap;
    let default_layout = v.layout().unwrap_or(Layout::File(v.s.mode));
    let empty = crate::help::Search::for_layout(default_layout);
    let search = v.s.help_search().unwrap_or(&empty);
    let help_layout = search.layout;
    // Fixed two-column geometry across all layouts, matching regular menu typography and row rhythm
    // (`ui/menu.rs`: 30 pt rows, 2 pt row gap, 8 pt horizontal padding, `nav(CONTROL)` labels).
    const ROW_H: f32 = size::MENU_ROW;
    const ROW_GAP: f32 = space::GAP_MICRO;
    const KEYS_W: f32 = 216.0;
    const COL_W: f32 = 510.0;
    const COL_GAP: f32 = 40.0;
    let menu_label = styles::nav(styles::scale::CONTROL, false);
    let (found, pick) = v.s.help_found();
    let query = !search.q.text.is_empty();
    let cols = if v.vw > 1040.0 { 2 } else { 1 };
    let content = COL_W * cols as f32 + COL_GAP * (cols - 1) as f32;
    let w = (v.vw - 48.0).min(content + 2.0 * MINI_CARD_PAD);
    let narrow_header = v.vw < 600.0;
    let header_h = if narrow_header { 96.0 } else { MINI_CARD_HEADER_H };
    let search_h = 44.0;
    let footer_h = MINI_CARD_PAD;
    let help_muted = Roles::readable_on(v.p.mute, c.bg, 5.2);
    let layout_item = |l: Layout, key: &'static str, lbl: &'static str| {
        seg(lbl, help_layout == l, move |s: &mut App, tx: &mut Tx| {
            if let Some(h) = s.help_search_mut() {
                h.set_layout(l);
            }
            if !tx.by_keys() {
                tx.focus(crate::reader::HELP_SEARCH, false);
            }
        })
        .key(key)
        .aria_label(format!("{lbl} shortcuts"))
        .on_enter(|_, tx: &mut Tx| {
            tx.focus(crate::reader::HELP_SEARCH, false);
        })
    };
    let mode_pills = segmented_sm(
        v.p,
        "help-modes",
        "Shortcut layout",
        vec![
            layout_item(Layout::File(crate::app::Mode::Source), "help-mode-source", "Source"),
            layout_item(Layout::File(crate::app::Mode::Edit), "help-mode-edit", "Edit"),
            layout_item(Layout::File(crate::app::Mode::Preview), "help-mode-preview", "Preview"),
            layout_item(Layout::File(crate::app::Mode::Map), "help-mode-map", "Map"),
            layout_item(Layout::File(crate::app::Mode::Board), "help-mode-board", "Board"),
            layout_item(Layout::Canvas, "help-mode-canvas", "Canvas"),
            layout_item(Layout::Folder(FolderLayout::Attachments), "help-mode-attachments", "Attachments"),
        ],
    );
    let customize_btn = mini_button(v.p, "help-customize", &GEAR, "Customize shortcuts", None)
        .control(|s: &mut App, tx: &mut Tx| {
            s.open_settings(tx);
            s.set_sec = crate::app::Sec::Keys;
        });
    let close_btn = mini_button(v.p, "help-close", &CLOSE, &km.tip("Close help", "help.close"), None)
        .control(|s: &mut App, tx: &mut Tx| s.close_layer(tx));
    let header = if narrow_header {
        col()
            .key("help-header")
            .w(w)
            .h(header_h)
            .px(MINI_CARD_PAD)
            .py(MINI_CARD_PAD)
            .gap(space::PX_8)
            .child(
                row()
                    .w_full()
                    .h(28.0)
                    .pr(MiniCard::actions_reserve(2))
                    .center_y()
                    .child(text("Keyboard shortcuts").font(sans(styles::scale::BODY, styles::weight::SEMIBOLD)).color(c.text)),
            )
            .child(
                row()
                    .w_full()
                    .h(28.0)
                    .center_y()
                    .child(mode_pills),
            )
    } else {
        row()
            .key("help-header")
            .w(w)
            .h(header_h)
            .pl(MINI_CARD_PAD)
            .pr(MiniCard::actions_reserve(2) + MINI_CARD_PAD)
            .gap(12.0)
            .center_y()
            .child(text("Keyboard shortcuts").font(sans(styles::scale::BODY, styles::weight::SEMIBOLD)).color(c.text))
            .child(mode_pills)
    };
    // The search (RD-105): it filters the rows as it is typed, Up and Down pick one, and Enter
    // runs what the row's keys run.
    let hint = |k: &str, what: &str| key_hint(v.p, k, what, help_muted);
    let search_row = SearchField::header(v.p, "help-search-row")
        .min_h(search_h)
        .clearable(!search.q.text.is_empty(), "help-search-clear", "Clear shortcut filter", |s, _| {
            if let Some(h) = s.help_search_mut() {
                h.q = rune::TextEdit::new("");
                h.idx = None;
            }
        })
        // Left and Right pick across the columns only with no query; with one they move the caret.
        .trailing(hint(if cols == 2 && !query { "\u{2191} \u{2193} \u{2190} \u{2192}" } else { "\u{2191} \u{2193}" }, "Select"))
        .build(
            text_input(&search.q, menu_label)
                .key(crate::reader::HELP_SEARCH)
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(c.text)
                .label("Search shortcuts")
                .hint("Search shortcuts", super::styles::placeholder_ink(v.p))
                .caret(c.text, c.selection)
                .on_edit(help_field)
                .on_input_change(|s: &mut App, _| {
                    if let Some(h) = s.help_search_mut() {
                        h.idx = (!h.q.text.trim().is_empty()).then_some(0);
                    }
                })
                // The field takes its editing keys before the window's: the sheet's go first.
                .on_input_key(|s: &mut App, ev: &KeyEvent, tx| s.help_key(ev, tx)),
        )
        .w(w)
        .px(MINI_CARD_PAD);
    let card = col().key("help-body").w(w).px(MINI_CARD_PAD).py(MINI_CARD_PAD).gap(16.0);
    let mut columns: Vec<El> = (0..cols).map(|i| col().key(format!("help-col-{i}")).w(COL_W.min(w - 2.0 * MINI_CARD_PAD)).gap(16.0)).collect();
    let scroll_h = (v.vh - space::DIALOG_MARGIN_BOTH - header_h - search_h - footer_h).clamp(80.0, 620.0);
    // With no query each group keeps its column; with one the matches flow from the top-left
    // (WR-163, RD-105), so a few never sit under an empty left half. Rows run in that order too,
    // so Up and Down step through them as they are drawn.
    let room = ((scroll_h - 32.0) / (ROW_H + ROW_GAP)).max(0.0) as usize;
    let split = if cols == 2 { crate::help::left_groups(help_layout, &found, query, room) } else { found.len() };
    let mut n = 0;
    for (gi, (title, rows)) in found.iter().enumerate() {
        let mut g = col().key(format!("help-{title}")).w_full().gap(ROW_GAP).child(caption(title, false, v.p).mb(8.0));
        for (i, r) in rows.iter().enumerate() {
            let mut keys = KeycapGroup::new(v.p).w(KEYS_W).wrap();
            for tok in crate::help::row_tokens(km, r, &search.q.text) {
                keys = match tok {
                    crate::help::KeyToken::Kbd(k) => keys.kbd(k),
                    crate::help::KeyToken::Sep(sep) => keys.sep(sep, help_muted),
                };
            }
            let keys = keys.el();
            let mut line = row()
                .key(format!("r-{i}"))
                .min_h(ROW_H)
                .py(space::PX_2)
                .w_full()
                .gap(space::GAP_CONTROL)
                .center_y()
                .mx(-space::PX_8)
                .px(space::PX_8)
                .radius(radius::CONTROL)
                .child(keys)
                .child(text(r.what.to_string()).font(menu_label).color(c.text));
            if v.s.help_row_runnable(help_layout, r) {
                let at = n;
                n += 1;
                let on = pick.is_some_and(|p| std::ptr::eq(p, *r));
                let row_ref: &'static crate::help::Row = r;
                line = Highlight::controlled(v.p, on).apply(
                    line.key(crate::help::row_key(at))
                        .role("option")
                        .cursor(rune::Cursor::Pointer)
                        .on_press(move |s: &mut App, tx: &mut Tx| s.help_run(row_ref, tx)),
                );
            }
            g = g.child(line);
        }
        let k = usize::from(gi >= split);
        let slot = std::mem::replace(&mut columns[k], el());
        columns[k] = slot.child(g);
    }
    let mut body = row().key("help-cols").gap(COL_GAP).items_start();
    if found.is_empty() {
        body = body.child(EmptyState::compact(v.p, "help-none", "No shortcut matches.").el());
    } else {
        for column in columns {
            body = body.child(column);
        }
    }
    let live = v.s.reader.help_scroll.clone();
    // Fixed-size card (2 columns + padding on wide windows, 24 px clear of edges on shorter ones)
    // so switching between Source / Preview / Map / Board never resizes the modal.
    let scroll = col()
        .key(crate::reader::HELP_SCROLL)
        .w(w)
        .h(scroll_h)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_margin(SCROLL_FADE)
        .on_scroll_offset(move |at| {
            let (by_hand, _, t) = rune::scroll_watch_state();
            let mut st = live.get();
            st.on_offset([at.offset[1], at.max[1], at.viewport[1], at.viewport[0]], by_hand, t);
            live.set(st);
        })
        .child(faded("help", c.bg, card.child(body)));
    let (help_enter, help_exit) = super::tab_transition(search.slide_dir);
    let page = col()
        .key(format!("help-page:{}", search.slide_gen))
        .w(w)
        .h(scroll_h)
        .fill(c.bg)
        .transition(help_enter)
        .child_exit(rune::Transition::none())
        .child(scroll);
    let stage = col()
        .key("help-stage")
        .w(w)
        .h(scroll_h)
        .clip_soft(0.0)
        .child_exit(help_exit)
        .child(page);
    let body_wrap = col().key("help-content").w(w).child(search_row).child(stage);
    let footer = el().key("help-footer").w(w).h(footer_h);
    let card = MiniCard::new(v.p, "help-card", "help-chrome", "Keyboard help")
        .card_key("help-inner")
        .actions_keys("help-actions", "help-actions-zone")
        .width(w)
        .action(customize_btn)
        .close(close_btn)
        .build(header, body_wrap, footer);
    Card { el: card, plane: Some(col().center()) }
}

/// The help's search field, for its edit hook, which can still run in the frame the help
/// closes; that last edit lands in a scratch field.
fn help_field(s: &mut App) -> &mut rune::TextEdit {
    if s.help_search().is_some() {
        return &mut s.help_search_mut().expect("checked above").q;
    }
    s.field("help-closed", String::new)
}

/// A toast's place: this far above the note area's bottom edge (RD-98).
const TOAST_LIFT: f32 = 28.0;

/// A pill's height at the note area's foot (`32 pt` on Linear's 4 pt grid): one line of popup
/// text, `8 px` above and below it. The toast with Undo and the notice hold their `24 px` buttons
/// inside the same `32 px` height (`4 px` top/bottom pad).
const PILL_H: f32 = size::CONTROL_DIALOG;

/// The room between the notice and the toast under it.
const PILL_GAP: f32 = 8.0;

/// The width a pill at the note area's foot may take: the part of the note area no drawer
/// covers, 16 px clear of its edges (`foot_row`).
fn foot_room(v: V) -> f32 {
    let (left, right) = if v.is_vault() { super::editor::docked(v) } else { (0.0, 0.0) };
    let over = if v.left_over() { super::sidebar::W } else { 0.0 } + if v.right_over() { super::outline::PANEL_W } else { 0.0 };
    (v.vw - left - right - over - 32.0).max(0.0)
}

fn width(t: &str, style: rune::TextStyle) -> f32 {
    rune::text::measure(t, &[], style, None).0
}

/// A toast (RD-98): a pill at the bottom centre of the note area, `TOAST_LIFT` above its bottom
/// edge, over `toast_band` in scrolling modes. Shares the floating toolbar surface.
pub fn toast(v: V, msg: &str) -> El {
    let c = Roles::new(v.p);
    let left = if v.left_over() { super::sidebar::W } else { 0.0 };
    let right = if v.right_over() { super::outline::PANEL_W } else { 0.0 };
    // Clear the floating bottom canvas tool bar (`bottom: FLOAT_EDGE, height: TOOLBAR_H`) when a canvas is open.
    let lift = if v.s.is_canvas_tab() {
        space::FLOAT_EDGE + super::components::TOOLBAR_H + space::PX_8
    } else {
        TOAST_LIFT
    };
    toast_bar(
        v.p,
        "toast-row",
        "toast",
        left,
        right,
        lift,
        radius::PILL,
        16.0,
        16.0,
        8.0,
        el().child(text(msg.to_string()).font(styles::popup()).color(c.text).truncate().shrink().min_w(0.0)),
    )
}

/// Where the notice sits: in the toast's place, or just above the toast while one shows.
fn notice_lift(v: V) -> f32 {
    if v.is_vault() && v.s.toast_shows() { TOAST_LIFT + PILL_H + PILL_GAP } else { TOAST_LIFT }
}

/// The room above the top pill that the band keeps solid.
const BAND_CLEAR: f32 = 16.0;

/// The fade above the band's solid part.
const BAND_FADE: f32 = 32.0;

/// How far the toast band, fade included, reaches up from the note area's bottom edge, or None
/// when no pill shows: 16 px above the top pill (a toast, the notice, or the notice over a
/// toast), then the fade.
pub(super) fn band_h(v: V) -> Option<f32> {
    let toast = v.s.toast_shows().then_some(PILL_H);
    let notice = v.s.notice.as_deref().map(|m| notice_fit(v, m).1);
    let stack = match (toast, notice) {
        (Some(t), Some(n)) => t + PILL_GAP + n,
        (t, n) => t.or(n)?,
    };
    Some(TOAST_LIFT + stack + BAND_CLEAR + BAND_FADE)
}

/// Reports the fresh caret rect to the unified reveal controller after an editor key/edit while a
/// foot band is visible, so a deferred caret reveal glides smoothly above the band (`REVEALMOD`).
pub fn caret_reveal(v: V) -> Option<El> {
    let seq = v.s.reader.reveal.awaiting_caret()?;
    let caret = v.caret?;
    let view = v.caret_view?;
    let band = band_h(v)?;
    if caret[1] >= view[1] + view[3] || caret[1] + caret[3] <= view[1] {
        return None;
    }
    let key = format!("caret-reveal-{seq}-{}", (caret[1] * 2.0).round() as i64);
    Some(el().key(key).pin(Some(0.0), Some(0.0), None, None).w(0.0).h(0.0).on_layout_tx(move |s: &mut App, _, tx| s.reveal_caret(seq, caret, view, band, tx)))
}

/// Reports where the match find brings into view was laid out, with the bands it goes
/// between (`App::place_match`): an empty point at the window's root, keyed by where the match
/// lies, so a new one reports each time the match moves, and the band going meanwhile does not
/// stop it.
pub fn find_placed(v: V) -> Option<El> {
    let (n, r, view) = v.place_at?;
    let (roof, band) = (super::editor::match_roof(v), band_h(v).unwrap_or(0.0));
    let key = format!("find-placed-{n}-{}", (r[1] * 2.0).round() as i64);
    Some(el().key(key).pin(Some(0.0), Some(0.0), None, None).w(0.0).h(0.0).on_layout_tx(move |s: &mut App, _, tx| s.place_match(n, r, view, roof, band, tx)))
}

/// Invisible layout/reveal anchor at the note area's foot in Source and Preview while a toast or
/// notice shows (`band_h`): lifts the caret and find matches above the pill (`App::band_laid_out`)
/// without painting any fog or curtain behind the pill, so only the floating pill and its small
/// elevation shadow appear over the page.
pub fn toast_band(v: V) -> Option<El> {
    if super::mapping(v.s) || super::boarding(v.s) {
        return None;
    }
    let h = band_h(v)?;
    let (caret, find_at, roof) = (v.caret, v.find_at, super::editor::match_roof(v));
    Some(
        el().key("toast-band")
            .pin(Some(0.0), None, Some(0.0), Some(0.0))
            .h(h)
            .inert()
            .on_layout_tx(move |s: &mut App, r, tx| s.band_laid_out(r, caret, find_at, roof, tx)),
    )
}

/// What the toast with Undo shows of its sentence in `room`. When the room is short it gives
/// up parts in this order, so the text never runs under the button: the key hint, then the
/// end of the name, down to its first eight letters and "…", then the name ("Moved to the
/// trash"). Undo always shows whole.
#[derive(Debug, PartialEq)]
enum UndoFit {
    /// The name, or its start and "…", and whether the key hint shows.
    Named(String, bool),
    /// "Moved to the trash".
    Short,
}

/// The longest start of `name` that fits `w` with "…" after it, keeping at least `least`
/// letters; None when even that does not fit.
fn cut(name: &str, w: f32, least: usize, style: rune::TextStyle) -> Option<String> {
    if width(name, style) <= w {
        return Some(name.to_string());
    }
    let chars: Vec<char> = name.chars().collect();
    let with = |n: usize| format!("{}…", chars[..n].iter().collect::<String>().trim_end());
    (1..chars.len()).rev().map(with).take_while(|t| t.chars().count() > least.min(chars.len() - 1)).find(|t| width(t, style) <= w)
}

fn undo_fit(room: f32, name: &str, key: &str) -> UndoFit {
    let body = styles::popup();
    let kbd_w = crate::ui::components::kbd_measure_w(key);
    let button = |hint: bool| {
        18.0 + width("Undo", styles::control_medium()) + if hint { crate::ui::tokens::space::GAP_CONTROL + kbd_w } else { 0.0 }
    };
    // The pill's 14 px and 4 px of padding, and the 6 px between the sentence and the button.
    let free = |hint: bool| room - 24.0 - button(hint) - width("Moved ", body) - width(" to the trash", body);
    if width(name, body) <= free(true) {
        return UndoFit::Named(name.to_string(), true);
    }
    cut(name, free(false), 8, body).map_or(UndoFit::Short, |t| UndoFit::Named(t, false))
}

/// After a delete (or conflict overwrite), the toast's place holds what went and an Undo button
/// with its key, until the button or the key is pressed or `folders::UNDO_FOR` is up (`undo_fit`).
pub fn undo_toast(v: V, d: &crate::folders::Deleted) -> El {
    let c = Roles::new(v.p);
    let body = styles::popup();
    let key = v.s.keymap.label("app.undo-delete");
    let words = |t: &str| text(t.to_string()).font(body).color(c.text);
    let (hint, msg) = if let Some(custom) = &d.custom_msg {
        let btn_w = 18.0 + width("Undo", styles::control_medium()) + crate::ui::tokens::space::GAP_CONTROL + crate::ui::components::kbd_measure_w(&key);
        let hint = width(custom, body) + 24.0 + btn_w <= foot_room(v);
        let msg = row().key("toast-msg").shrink().min_w(0.0).center_y().child(words(custom).truncate().shrink().min_w(0.0));
        (hint, msg)
    } else {
        let fit = undo_fit(foot_room(v), &d.name, &key);
        let hint = matches!(fit, UndoFit::Named(_, true));
        let msg = row().key("toast-msg").shrink().min_w(0.0).center_y();
        let msg = match fit {
            UndoFit::Named(shown, _) => msg.child(words("Moved ")).child(words(&shown)).child(words(" to the trash")),
            // Below the short sentence's own width (a window narrower than Tarn allows) it is cut.
            UndoFit::Short => msg.child(words("Moved to the trash").truncate().shrink().min_w(0.0)),
        };
        (hint, msg)
    };
    let mut undo_btn = Button::ghost_accent(v.p, "toast-undo", "Undo")
        .sm()
        .aria_label(format!("Undo ({key})"))
        .keeps_text_selection();
    if hint {
        undo_btn = undo_btn.trailing(kbd(v.p, key));
    }
    let undo = undo_btn.on_press(|s: &mut App, tx| s.undo_delete(tx));
    let left = if v.left_over() { super::sidebar::W } else { 0.0 };
    let right = if v.right_over() { super::outline::PANEL_W } else { 0.0 };
    let lift = if v.s.is_canvas_tab() {
        space::FLOAT_EDGE + super::components::TOOLBAR_H + space::PX_8
    } else {
        TOAST_LIFT
    };
    toast_bar(
        v.p,
        "toast-row",
        "toast",
        left,
        right,
        lift,
        radius::PILL,
        16.0,
        4.0,
        4.0,
        row().gap(space::PX_8).center_y().shrink().min_w(0.0).child(msg).child(undo),
    )
}

fn notice_open_target(v: V) -> Option<String> {
    let p = v.s.notice_open.as_deref()?;
    v.s.files().contains_key(p).then(|| p.to_string())
}

/// The notice's text width and its pill's height in its room: on one line the toast's 30 px,
/// else wrapped at the widest the room allows, and as wide as its longest line (HUG).
fn notice_fit(v: V, msg: &str) -> (f32, f32) {
    let body = styles::popup();
    let open_w = if notice_open_target(v).is_some() { 6.0 + 20.0 + width("Open", body) } else { 0.0 };
    let room = foot_room(v) - 24.0 - 20.0 - width("Dismiss", body) - open_w;
    let whole = width(msg, body);
    if whole <= room {
        return (whole, PILL_H);
    }
    // The least whole-point width that breaks the lines as the room does: the longest line's,
    // or a few points more where a line needs its trailing space to fit. Whole points, as Rune
    // lays a text box out on the pixel grid.
    let room = room.max(0.0);
    let at_room = rune::text::measure(msg, &[], body, Some(room));
    let w = (0..8).map(|d| at_room.0.ceil() + d as f32).find(|&w| w <= room && rune::text::measure(msg, &[], body, Some(w)) == at_room).unwrap_or(room);
    (w, at_room.1 + 14.0)
}

/// The notice: what went wrong, in the toast's place, or just above the toast while one shows.
/// It is a pill in the toast's family: on one line the toast's shape, with "Dismiss" where
/// Undo sits; wrapped, the same padding and type with corners of half the one-line height.
/// Esc dismisses it too (RD-85, WR-77).
pub(super) fn notice(v: V, msg: &str) -> El {
    let c = Roles::new(v.p);
    let body = styles::popup();
    let (w, h) = notice_fit(v, msg);
    let open_btn = notice_open_target(v).map(|path| {
        Button::ghost_accent(v.p, "notice-open", "Open")
            .sm()
            .aria_label(format!("Open {}", crate::md::base(&path)))
            .keeps_text_selection()
            .on_press(move |s: &mut App, tx| {
                s.notice = None;
                s.notice_open = None;
                s.open_file(&path, None, tx);
            })
    });
    let dismiss = Button::ghost(v.p, "notice-x", "Dismiss")
        .sm()
        .aria_label("Dismiss")
        .keeps_text_selection()
        .on_press(|s: &mut App, _| {
            s.notice = None;
            s.notice_open = None;
        });
    // The text's first line centres on the button's 24 px.
    let words = row().py(4.0).child(text(msg.to_string()).font(body).color(c.readable_err()).wrap().w(w));
    let left = if v.left_over() { super::sidebar::W } else { 0.0 };
    let right = if v.right_over() { super::outline::PANEL_W } else { 0.0 };
    toast_bar(
        v.p,
        "notice-row",
        "notice",
        left,
        right,
        notice_lift(v),
        if h > PILL_H { radius::DIALOG } else { radius::PILL },
        16.0,
        4.0,
        4.0,
        row().gap(space::PX_8).items_start().child(words).children(open_btn).child(dismiss),
    )
}

/// The progress line (RD-37, RD-38, WR-178): 2 px of accent along the top of the note area,
/// one line for both modes. Paint order sits above `find-narrow-band` (35) so reading progress
/// stays visible when narrow Find is open (`FINDPOLISH`).
pub fn progress(v: V) -> El {
    let c = Roles::new(v.p);
    super::quiet_chrome(
        el().key("progress").pin(Some(0.0), Some(0.0), None, None).h(2.0).w(0.0).fill(c.accent).paint_order(38).live_rect(&v.s.reader.bar),
        v,
    )
}

/// The width the "reloaded" mark takes, its 8 px of margin included.
pub fn reloaded_w() -> f32 {
    8.0 + 6.0 + 5.0 + width("reloaded", sans(11.0, 400.0))
}

/// The "reloaded" mark after the note's name (RD-33): a 6 px accent dot and caption text.
pub fn reloaded(v: V) -> El {
    let c = Roles::new(v.p);
    let accent: Color = c.accent;
    row()
        .key("reloaded")
        .gap(5.0)
        .ml(8.0)
        .center_y()
        .child(status_dot(accent))
        .child(text("reloaded").font(sans(11.0, 400.0)).color(accent))
}

