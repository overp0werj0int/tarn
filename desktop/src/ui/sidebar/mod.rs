//! The left sidebar (`docs/reader-writer/behavior/sidebar.md`): the 40 pt header with the window
//! corner's room, vault switcher, search toggle and "+", the collapsible search bar directly under
//! the header when active, the elevated Open card over the vault (or search's results, or the
//! tags), and the footer with the tags, trash, sync and settings buttons. In Note mode the shelf
//! and a footer with the settings button alone (SB-119). One builder serves the docked sidebar and
//! the drawer.

mod parts;
mod results;
mod sections;
mod shelf;
mod tree;

pub use tree::drag_ghost;

use rune::{El, Key, KeyEvent, Mods, Tx, col, el, icon, row, text, text_input};

use super::V;
use super::panel;
use super::styles::{medium, nav};
use super::icons::{CHEVRON_DOWN, CIRCLE_DASHED, GEAR, PLUS, SEARCH, TAG, TRASH};
use super::components::{Hint, Button, ButtonVariant, IconButton, IconButtonSize, InputSize, SearchField, ToggleKind, panel_scroll, status_dot};
use super::tokens::{Zone, border};
use crate::app::App;
use crate::roles::Roles;

/// The sidebar's width, docked or in its drawer.
pub(super) const W: f32 = crate::page::SIDEBAR_W;

/// The folder switcher's horizontal padding inside its ghost button.
const SWITCHER_PX: f32 = super::tokens::space::PX_8;
/// The search field's left padding inside its 1 pt border: its 13 pt magnifier sits on the icon
/// axis and the text after it starts in the name column.
const SEARCH_PL: f32 = parts::TEXT_X - parts::ICON_IN - BAR_PAD - 1.0 + (ICON - 13.0) / 2.0;
/// The top bar's and the footer's padding.
const BAR_PAD: f32 = parts::INSET;
/// The sidebar's icons (SB-07).
pub(super) const ICON: f32 = 14.0;

/// Zen-mode left-edge hover trigger and floating Open tabs widget (`P-ZEN-01`):
/// `14 pt` hot band anchored from `titlebar_h + 8` down to top `45%` of remaining window height
/// (clamped `140..360 pt`), opening after `120 ms` dwell and closing after `160 ms` grace.
pub(crate) fn zen_open_tabs(v: V) -> Vec<El> {
    if !v.focus() || v.s.shelf().is_empty() || v.s.layer().is_some() {
        return Vec::new();
    }
    let (top, edge_h) = super::tokens::size::zen_edge_band(v.vh);
    let edge = el()
        .key("zen-tabs-edge")
        .pin(Some(0.0), Some(top), None, None)
        .w(super::tokens::size::ZEN_EDGE_W)
        .h(edge_h)
        .paint_order(34)
        .on_hover_change(|s: &mut App, inside, tx| {
            s.zen_edge_hover(crate::app::ZenEdge::Left, inside, tx);
        });
    let mut out = vec![edge];
    if v.s.zen_tabs_open() {
        let max_h = (v.vh / 3.0).clamp(120.0, (v.vh - top - super::tokens::space::PX_16).max(120.0));
        let wrap = el()
            .key("zen-tabs-wrap")
            .pin(Some(0.0), Some(top), None, None)
            .pl(super::tokens::space::PX_8)
            .pr(super::tokens::space::PX_8)
            .pb(super::tokens::space::PX_8)
            .paint_order(35)
            .transition(super::tokens::motion::zen_edge_slide(
                crate::app::ZenEdge::Left,
                super::tokens::motion::InputSource::Pointer,
            ))
            .on_hover_change(|s: &mut App, inside, tx| {
                s.zen_panel_hover(crate::app::ZenEdge::Left, inside, tx);
            })
            .child(sections::zen_shelf_card(v, max_h));
        out.push(wrap);
    }
    out
}

pub fn sidebar(v: V) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    let s = v.s;
    let overlay = v.left_over();
    let bar_top = v.shell_frame().bar_top();
    let bar_bottom = v.shell_frame().bar_bottom_edge();
    // Docked, the sidebar sits directly on the unified `p.side` shell with no divider border
    // (`main` carries the inset frame border); in narrow drawer mode it keeps its trailing hairline.
    let mut side = super::focus::pane(col(), crate::focus::Pane::Sidebar)
        .key("sidebar")
        .w(W)
        .h_full()
        .min_h(0.0)
        .fill(p.side);
    if overlay {
        side = side.border_sides([0.0, border::HAIRLINE, 0.0, 0.0], c.hairline).border_layout();
    } else if bar_top > 0.0 {
        side = side.child(el().key("side-top-edge").w_full().h(bar_top).window_drag());
    }
    let mut side = side.child(header(v));
    let middle = if s.note_mode() {
        // Note mode has no folder: no search, "+", vault or tags.
        sections::lists(v)
    } else {
        if s.search_active() {
            side = side.child(search_bar(v));
        }
        // While the field holds text other than spaces, the results take the room of both lists
        // (SB-57). The lists' folds, split, scroll and open folders wait as they were.
        match s.results() {
            Some(r) if r.first().is_none() => {
                col().w_full().grow(1.0).min_h(0.0).pt(12.0).child(results::results(v, &r))
            }
            Some(r) => scroll("results-scroll", results::results(v, &r)),
            None => sections::lists(v),
        }
    };
    let mut side = side.child(middle).child(foot(v));
    if !overlay && bar_bottom > 0.0 {
        side = side.child(el().key("side-bottom-edge").w_full().h(bar_bottom));
    }
    side
}

/// The unified 40 pt sidebar header: reserves `corner-room` for the window corner's toggle,
/// shows a clickable Vault Switcher (`vault-switcher`) opening `MenuOf::Folder`, and hosts the
/// primary "+" (`new-note`) action at its trailing edge so the search bar spans full width below.
fn header(v: V) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    let s = v.s;
    let mut head = row()
        .key("side-head")
        .w_full()
        .h(super::titlebar::BAR_H)
        .pr(BAR_PAD)
        .gap(4.0)
        .center_y()
        .window_drag()
        .child(super::titlebar::corner_room().w(super::titlebar::CORNER_W_OPEN));
    if s.note_mode() {
        return head.child(
            text("Notes")
                .font(medium(parts::ROW_TEXT))
                .color(c.dim)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    }
    let vault_name = s.vault.as_ref().map_or_else(|| "Folder".to_string(), |x| x.name.clone());
    let menu_open = matches!(s.layer(), Some(crate::layer::Layer::Menu(m)) if matches!(m.of, crate::layer::MenuOf::Folder));
    let menu_y = if v.left_over() { super::titlebar::BAR_H } else { v.shell_frame().bar_bottom() };
    let switcher = Button::ghost(p, "vault-switcher", vault_name.clone())
        .sm()
        .zone(Zone::Panel)
        .truncate()
        .expanded(menu_open)
        .aria_label(format!("{vault_name} folder menu"))
        .help("Switch folder")
        .focus_stop()
        .keeps_text_selection()
        .trailing(icon(&CHEVRON_DOWN, 10.0).color(c.faint))
        .on_press(move |s: &mut App, tx| {
            s.open_menu(crate::layer::MenuOf::Folder, (BAR_PAD, menu_y), tx);
        })
        .no_window_drag()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .justify_start()
        .px(SWITCHER_PX)
        .gap(4.0)
        .radius(parts::RADIUS);
    let search_btn = IconButton::new(p, "side-search-btn", &SEARCH, s.keymap.tip("Search notes", "app.search-notes"))
        .size(IconButtonSize::Sm)
        .zone(Zone::Panel)
        .toggle(ToggleKind::PanelActive(s.search_active()))
        .aria_label("Search notes")
        .focus_stop()
        .keeps_text_selection()
        .no_window_drag()
        .on_press(|s: &mut App, tx| s.toggle_search(tx));
    let new_note = IconButton::new(p, "new-note", &PLUS, s.keymap.tip("New note", "app.new-note"))
        .size(IconButtonSize::Sm)
        .zone(Zone::Panel)
        .aria_label("New note")
        .focus_stop()
        .keeps_text_selection()
        .no_window_drag()
        .on_press(|s: &mut App, tx| s.new_note(None, tx));
    let actions = row()
        .gap(4.0)
        .center_y()
        .child(head_control(v, "side-search-btn", search_btn))
        .child(head_control(v, "new-note", new_note));
    head = head.child(head_control(v, "vault-switcher", switcher)).child(actions);
    head_arrows(v, head)
}

/// The header's controls, left to right: the window corner's toggle while the sidebar is
/// docked (over the drawer it lies outside), the folder switcher, search toggle, and "+". They are
/// one Tab stop with arrows inside (SB-80). The toggle sits in the window corner, outside the
/// sidebar, so no one element holds them all and the header roves its Tab stop itself.
fn head_keys(v: V) -> &'static [&'static str] {
    if v.s.note_mode() {
        &[]
    } else if v.left_visible() {
        &["toggle-left", "vault-switcher", "side-search-btn", "new-note"]
    } else if v.left_over() {
        &["vault-switcher", "side-search-btn", "new-note"]
    } else {
        &[]
    }
}

/// A header control: only the one the keyboard was on last stays a Tab stop, and the one the
/// keyboard lands on becomes it.
pub(super) fn head_control(v: V, key: &'static str, control: El) -> El {
    let keys = head_keys(v);
    if !keys.contains(&key) {
        return control;
    }
    let stop = keys.iter().copied().find(|k| *k == v.s.side_head).unwrap_or(keys[0]);
    let control = if key == stop { control } else { control.tab_index(-1) };
    control.on_focus_change(move |s: &mut App, focused, _| {
        if focused {
            s.side_head = key;
        }
    })
}

/// Left and Right move across the header's controls and wrap, Home and End go to its ends.
pub(super) fn head_arrows(v: V, bar: El) -> El {
    let keys = head_keys(v);
    if keys.is_empty() {
        return bar;
    }
    bar.on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
        if ev.mods != Mods::default() {
            return false;
        }
        let Some(at) = tx.focused().and_then(|f| keys.iter().position(|k| *k == f)) else { return false };
        let n = keys.len();
        let to = match ev.key {
            Key::Left => (at + n - 1) % n,
            Key::Right => (at + 1) % n,
            Key::Home => 0,
            Key::End => n - 1,
            _ => return false,
        };
        s.side_head = keys[to];
        tx.focus(keys[to], true);
        true
    })
}

/// A list that scrolls in the room left to it. A focused row's ring reaches RING_ROOM past the
/// row: a row that takes focus scrolls in far enough to show it, and the list leaves that room
/// at its ends (RING).
pub(super) fn scroll(key: &str, body: El) -> El {
    panel_scroll(key, col().w_full().pt(panel::RING_ROOM).pb(12.0).child(body)).grow(1.0)
}

/// The collapsible search bar directly below the 40 pt header when expanded (SB-01, SB-09):
/// spans full sidebar width, framing results below with a subtle 1 pt bottom hairline when active.
fn search_bar(v: V) -> El {
    let mut bar = row()
        .key("side-top")
        .w_full()
        .px(BAR_PAD)
        .pt(2.0)
        .pb(BAR_PAD)
        .center_y()
        .child(search_field(v));
    if v.s.results().is_some() {
        let c = Roles::panel(v.p);
        bar = bar.border_sides([0.0, 0.0, border::HAIRLINE, 0.0], c.hairline).border_layout();
    }
    bar
}

/// The search field: a magnifier, the field, and a clear button while it holds text (SB-10).
fn search_field(v: V) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    let s = v.s;
    let first = s.results().and_then(|r| r.first().map(|row| row.key()));
    let last = s.results().and_then(|r| r.rows().last().map(|row| row.key()));
    let field = super::focus::stop(text_input(&s.query, nav(parts::ROW_TEXT, false)))
        .key("search")
        .single_line()
        .py(1.0)
        .grow(1.0)
        .min_w(0.0)
        .color(c.text)
        .hint("Search notes", c.faint)
        .caret(p.ink, p.sel)
        .label("Search notes")
        .help(s.keymap.tip("Search notes", "app.search-notes"))
        .on_edit(|s: &mut App| &mut s.query)
        .on_input_change(|s: &mut App, tx| s.search_query_changed(tx))
        // Down or Up moves into the results above the search bar, Enter chooses the filled row
        // (the first, SB-66), Ctrl+Enter opens it in a new tab while keeping search focus
        // (P-PAL-04), and with no match Enter does nothing (SB-69). Esc goes by
        // `App::search_escape` (step 1 clears non-empty query), then `App::leave_search` (step 2
        // returns to the note and collapses an auto-opened docked sidebar); in the drawer that Esc
        // is the drawer's, as from a row (SB-92). Esc with Shift, Ctrl or Alt goes round again as
        // Esc (`keys::esc_again`).
        .on_input_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
            if crate::keys::esc_again(ev, tx) {
                return true;
            }
            if ev.key == rune::Key::Enter
                && (ev.mods.cmd || ev.mods.ctrl)
                && !ev.mods.alt
                && !ev.mods.shift
                && !ev.mods.logo
            {
                if let Some(k) = &first {
                    s.choose_result_new_tab(k, "search", false, tx);
                }
                return true;
            }
            if ev.mods != rune::Mods::default() {
                return false;
            }
            match (&ev.key, &first, &last) {
                (rune::Key::Escape, _, _) if s.search_escape(tx) => {}
                (rune::Key::Escape, _, _) if s.layer().is_none() => s.leave_search(tx),
                (rune::Key::Down, Some(k), _) => {
                    s.res_focus = Some(k.clone());
                    s.query.focused = false;
                    tx.focus(k.clone(), true);
                    tx.scroll_into_view(k.clone());
                }
                (rune::Key::Up, _, Some(k)) => {
                    s.res_focus = Some(k.clone());
                    s.query.focused = false;
                    tx.focus(k.clone(), true);
                    tx.scroll_into_view(k.clone());
                }
                (rune::Key::Enter, Some(k), _) => s.choose_result(k, tx),
                (rune::Key::Enter, None, _) => {}
                _ => return false,
            }
            true
        });
    let mut sf = SearchField::framed(p, "search-box", InputSize::Panel, s.query.focused)
        .zone(Zone::Panel)
        .fill(c.shelf)
        .clearable(!s.query.text.is_empty(), "search-clear", "Clear search", |s: &mut App, tx| {
            s.clear_search_query(tx);
        });
    if s.search_spinner.visible() {
        sf = sf.leading(
            icon(&CIRCLE_DASHED, 13.0)
                .key("search-spinner")
                .color(c.faint)
                .rotate(s.search_spinner.angle(crate::motion::reduced())),
        );
    }
    sf.build(field).pl(SEARCH_PL).grow(1.0).min_w(0.0)
}

/// A key's name in a chip, as the field's hint (SB-10) and the filled result's (SB-65).
pub(super) fn kbd(v: V, k: String) -> El {
    super::components::kbd(v.p, k)
}

/// The footer: the tags button on the left, ambient sync status in the middle when configured,
/// and the settings button on the right (SB-78). Note mode has no tags or sync.
fn foot(v: V) -> El {
    let p = v.p;
    let s = v.s;
    // The tags show as the search for "#" (SB-74, SB-75).
    let tags = (!s.note_mode()).then(|| {
        let on = s.query.text.trim_start().starts_with('#');
        IconButton::new(p, "foot-tags", &TAG, "Tags")
            .size(IconButtonSize::Sm)
            .zone(Zone::Panel)
            .toggle(ToggleKind::Switch(on))
            .focus_stop()
            .keeps_text_selection()
            .on_press(|s: &mut App, tx| s.toggle_tags(tx))
    });
    let trash = (!s.note_mode()).then(|| {
        let count = s.trash_entries.len();
        let on = s.layer_is(crate::layer::Kind::Trash);
        let tip = if count > 0 { format!("Trash ({count})") } else { "Trash".to_string() };
        IconButton::new(p, "foot-trash", &TRASH, tip)
            .size(IconButtonSize::Sm)
            .zone(Zone::Panel)
            .toggle(ToggleKind::PanelActive(on))
            .aria_label("Trash")
            .focus_stop()
            .keeps_text_selection()
            .on_press(|s: &mut App, tx| s.open_trash(tx))
    });
    let middle = match s.sync_label() {
        Some((lbl, busy, failed)) => {
            let dot = if failed { p.err } else if busy { p.acc } else { p.mute };
            let tip = if failed {
                s.sync
                    .error
                    .as_deref()
                    .map_or_else(|| "Sync failed · Click to retry".to_string(), |e| format!("Sync failed: {e} · Click to retry"))
            } else {
                "Open sync settings".to_string()
            };
            let sync_text = if failed { "Retry sync".to_string() } else { lbl.clone() };
            let sync = Button::new(p, "side-sync", sync_text.clone())
                .variant(if failed { ButtonVariant::PillError } else { ButtonVariant::Ghost })
                .sm()
                .zone(Zone::Panel)
                .truncate()
                .leading(status_dot(dot))
                .aria_label(sync_text)
                .help(tip)
                .focus_stop()
                .keeps_text_selection()
                .on_press(move |s: &mut App, tx| {
                    if failed {
                        s.sync_now();
                    } else {
                        s.open_settings(tx);
                        s.set_sec = crate::app::Sec::Sync;
                    }
                })
                .shrink()
                .min_w(0.0);
            row().grow(1.0).shrink().min_w(0.0).justify_center().center_y().child(sync)
        }
        None => el().grow(1.0),
    };
    let new_canvas = (!s.note_mode() && !s.has_canvases_folder()).then(|| {
        IconButton::new(p, "new-canvas", &super::icons::CANVAS, "New canvas")
            .size(IconButtonSize::Sm)
            .zone(Zone::Panel)
            .aria_label("New canvas")
            .focus_stop()
            .keeps_text_selection()
            .on_press(|s: &mut App, tx| s.new_canvas(None, tx))
            .tab_index(-1)
    });
    let settings_tip = s.keymap.tip("Settings", "app.settings");
    let settings = IconButton::new(p, "foot-settings", &GEAR, settings_tip)
        .size(IconButtonSize::Sm)
        .zone(Zone::Panel)
        .aria_label("Settings")
        .focus_stop()
        .keeps_text_selection()
        .on_press(|s: &mut App, tx| s.open_settings(tx));
    row()
        .key("side-foot")
        .w_full()
        .h(super::tokens::size::FOOTER_H)
        .px(BAR_PAD)
        .gap(4.0)
        .center_y()
        .role("toolbar")
        .label("Sidebar footer")
        .focus_group()
        .children(tags)
        .children(trash)
        .children(new_canvas)
        .child(middle)
        .child(settings)
}
