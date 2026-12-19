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
use super::tokens::Zone;
use crate::app::App;
use crate::roles::Roles;

/// The sidebar's width, docked or in its drawer.
pub(super) const W: f32 = crate::page::SIDEBAR_W;

/// The folder switcher's padding: its name starts on the grid's second column (56 pt), where a
/// nested folder's name starts.
const SWITCHER_PX: f32 = parts::TEXT_X + 2.0 * parts::COL - (super::titlebar::CORNER_W + 6.0);
/// The search field's left padding inside its 1 pt border: its 13 pt magnifier sits on the icon
/// axis and the text after it starts in the name column.
const SEARCH_PL: f32 = parts::TEXT_X - parts::ICON_IN - BAR_PAD - 1.0 + (ICON - 13.0) / 2.0;
/// The top bar's and the footer's padding.
const BAR_PAD: f32 = 8.0;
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
    // Docked, the sidebar sits directly on the unified `p.side` shell with no divider border
    // (`main` carries the inset frame border); in narrow drawer mode it keeps its trailing hairline.
    let mut side = super::focus::pane(col(), crate::focus::Pane::Sidebar)
        .key("sidebar")
        .w(W)
        .h_full()
        .min_h(0.0)
        .fill(p.side);
    if overlay {
        side = side.border_sides([0.0, 1.0, 0.0, 0.0], c.hairline).border_layout();
    } else if bar_top > 0.0 {
        side = side.child(el().key("side-top-edge").w_full().h(bar_top).window_drag());
    }
    let mut side = side.child(header(v));
    if s.note_mode() {
        // Note mode has no folder: no search, "+", vault or tags.
        return side.child(sections::lists(v)).child(foot(v));
    }
    if s.search_active() {
        side = side.child(search_bar(v));
    }
    // While the field holds text other than spaces, the results take the room of both lists
    // (SB-57). The lists' folds, split, scroll and open folders wait as they were.
    let middle = match s.results() {
        Some(r) if r.first().is_none() => {
            col().w_full().grow(1.0).min_h(0.0).pt(12.0).child(results::results(v, &r))
        }
        Some(r) => scroll("results-scroll", results::results(v, &r)),
        None => sections::lists(v),
    };
    side.child(middle).child(foot(v))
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
        .gap(6.0)
        .center_y()
        .window_drag()
        .child(super::titlebar::corner_room().w(super::titlebar::CORNER_W));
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
        bar = bar.border_sides([0.0, 0.0, 1.0, 0.0], c.hairline).border_layout();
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
    let c = Roles::panel(p);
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
        .border_sides([1.0, 0.0, 0.0, 0.0], c.hairline)
        .border_layout()
        .role("toolbar")
        .label("Sidebar footer")
        .focus_group()
        .children(tags)
        .children(trash)
        .children(new_canvas)
        .child(middle)
        .child(settings)
}

#[cfg(test)]
mod tests {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    use crate::app::{App, Mode};

    const DT: f64 = 1.0 / 60.0;

    fn cmd(shift: bool) -> Mods {
        Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), shift, ..Mods::default() }
    }

    fn settle(rt: &mut Runtime<App>) {
        for _ in 0..8 {
            rt.frame(DT);
        }
    }

    fn focused_key(rt: &mut Runtime<App>) -> Option<String> {
        let mut out = None;
        rt.update_if(|_, tx| {
            out = tx.focused().map(str::to_string);
            false
        });
        out
    }

    fn open_vault(tag: &str, mode: Mode, left_open: bool) -> (Runtime<App>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "quire-pal04-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let notes = dir.join("notes");
        std::fs::create_dir_all(&notes).unwrap();
        // SAFETY: callers hold `crate::scroll_tests::ENV`.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        std::fs::write(notes.join("Home.md"), "# Home\n\nIntro line.\n\nAlpha one and alpha two and alpha three.\n").unwrap();
        std::fs::write(notes.join("Alpha.md"), "# Alpha\n\nShared signal keyword here.\n").unwrap();
        std::fs::write(notes.join("Beta.md"), "# Beta\n\nShared signal keyword here too.\n").unwrap();
        std::fs::write(notes.join("Gamma.md"), "# Gamma\n\nUnrelated body.\n").unwrap();

        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.set_full_keyboard_access(true);
        let d = notes;
        rt.update(move |s, tx| {
            s.open_vault(d, tx);
            s.open_file("Home.md", None, tx);
            s.mode = mode;
            s.persist.left_open = left_open;
            s.keys_to_note(tx);
        });
        settle(&mut rt);
        (rt, dir)
    }

    fn type_str(rt: &mut Runtime<App>, text: &str) {
        for ch in text.chars() {
            rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
            rt.frame(DT);
        }
        settle(rt);
    }

    /// P-PAL-04: Full Sidebar Search keyboard roundtrip (Ctrl+Shift+F auto-open & overwrite,
    /// Down/Up between input and rows, Ctrl+Enter rapid multi-open keeping search focus, Esc
    /// step 1 clear + Esc step 2 return to note and collapse auto-opened sidebar, zero spinner
    /// flash on fast vault, delayed spinner past 200 ms).
    #[test]
    fn sidebar_search_keyboard_flow_and_delayed_spinner() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (mut rt, dir) = open_vault("sb-flow", Mode::Source, false);

        assert!(!rt.state.persist.left_open, "sidebar starts collapsed");
        assert_eq!(focused_key(&mut rt).as_deref(), Some("editor"));

        // 1. Ctrl+Shift+F opens collapsed docked sidebar, focuses search, and marks auto-open.
        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(true) });
        settle(&mut rt);
        assert!(rt.state.persist.left_open, "Ctrl+Shift+F opens collapsed sidebar");
        assert!(rt.state.search_opened_sidebar, "tracks that Ctrl+Shift+F auto-opened sidebar");
        assert_eq!(focused_key(&mut rt).as_deref(), Some("search"));

        // 2. Type query on fast vault -> results show, zero spinner flash.
        type_str(&mut rt, "Alpha");
        assert_eq!(rt.state.query.text, "Alpha");
        assert!(rt.find("search-spinner").is_none(), "fast vault never flashes search-spinner");

        // 3. Ctrl+Shift+F again selects existing query text for instant overwrite.
        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(true) });
        settle(&mut rt);
        assert_eq!((rt.state.query.anchor, rt.state.query.focus), (0, 5), "Ctrl+Shift+F selects existing query");
        type_str(&mut rt, "signal");
        assert_eq!(rt.state.query.text, "signal", "typing immediately overwrites selected query");
        assert!(rt.state.search_opened_sidebar, "re-invoking Ctrl+Shift+F preserves auto-open flag");

        // 4. Down enters results at row 0 (Alpha.md); Up on row 0 returns cleanly to search input.
        rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("res-text:Alpha.md"));
        assert_eq!(rt.state.res_focus.as_deref(), Some("res-text:Alpha.md"));
        assert!(!rt.state.query.focused, "input focus drops cleanly when entering results");

        rt.key(KeyEvent { key: Key::Up, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("search"), "Up from row 0 returns to search input");
        assert!(rt.state.query.focused, "search input reports focused immediately");
        assert_eq!(rt.state.res_focus, None);

        // 5. Down -> Ctrl+Enter opens Alpha.md in a new tab while keeping focus on row 0;
        //    Down -> Ctrl+Enter opens Beta.md in a new tab while keeping focus on row 1.
        rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
        settle(&mut rt);
        rt.key(KeyEvent { key: Key::Enter, mods: cmd(false) });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("res-text:Alpha.md"), "Ctrl+Enter keeps focus on search row");
        assert!(rt.state.tabs.contains(&"Home.md".to_string()));
        assert!(rt.state.tabs.contains(&"Alpha.md".to_string()));
        assert!(rt.state.search_opened_sidebar, "Ctrl+Enter preserves auto-opened sidebar state");

        rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("res-text:Beta.md"));
        rt.key(KeyEvent { key: Key::Enter, mods: cmd(false) });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("res-text:Beta.md"), "rapid multi-open keeps search focus");
        assert!(rt.state.tabs.contains(&"Beta.md".to_string()));

        // 6. Esc step 1 from result row clears query and returns focus to search (sidebar stays open).
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        assert!(rt.state.query.text.is_empty(), "Esc step 1 clears query");
        assert_eq!(focused_key(&mut rt).as_deref(), Some("search"));
        assert!(rt.state.persist.left_open, "sidebar stays open after Esc step 1");
        assert!(rt.state.search_opened_sidebar);

        // 7. Esc step 2 from empty search returns focus directly to active note AND collapses auto-opened sidebar.
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("editor"), "Esc step 2 returns focus directly to active note");
        assert!(!rt.state.persist.left_open, "Esc step 2 collapses auto-opened sidebar");
        assert!(!rt.state.search_opened_sidebar);

        // 8. When sidebar was ALREADY open, Esc step 2 returns focus to note WITHOUT collapsing sidebar.
        rt.update(|s, tx| {
            s.persist.left_open = true;
            s.keys_to_note(tx);
        });
        settle(&mut rt);
        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(true) });
        settle(&mut rt);
        assert!(!rt.state.search_opened_sidebar, "already-open sidebar is not marked auto-opened");
        type_str(&mut rt, "Gamma");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("editor"));
        assert!(rt.state.persist.left_open, "pre-existing open sidebar stays open after Esc step 2");

        // 9. Enter from search input or row opens note and moves focus directly to the note.
        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(true) });
        settle(&mut rt);
        type_str(&mut rt, "Gamma");
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(rt.state.active.as_deref(), Some("Gamma.md"));
        assert_eq!(focused_key(&mut rt).as_deref(), Some("editor"), "Enter moves focus to the opened note");

        // 10. Delayed spinner appears ONLY once a pending search exceeds 200 ms, then clears on finish.
        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(true) });
        settle(&mut rt);
        rt.update(|s, _| {
            let now = s.now.get();
            s.search_spinner.start(now);
        });
        // Advance 120 ms (< 200 ms): spinner must NOT appear.
        for _ in 0..7 {
            rt.frame(DT);
        }
        assert!(rt.find("search-spinner").is_none(), "spinner stays hidden below 200 ms");
        // Advance another 150 ms (> 200 ms total): spinner appears inside search-box.
        for _ in 0..10 {
            rt.frame(DT);
        }
        assert!(rt.find("search-spinner").is_some(), "spinner appears once pending exceeds 200 ms");
        rt.update(|s, _| {
            s.search_spinner.finish();
        });
        settle(&mut rt);
        assert!(rt.find("search-spinner").is_none(), "spinner clears immediately when search finishes");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-PAL-04: Ctrl+Enter in a narrow sidebar drawer keeps the drawer open and search focused
    /// for rapid multi-open.
    #[test]
    fn sidebar_drawer_ctrl_enter_keeps_drawer_and_search_focus() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (mut rt, dir) = open_vault("drawer-ctrl-enter", Mode::Preview, false);
        rt.set_viewport((640.0, 480.0), 1.0);
        settle(&mut rt);

        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(true) });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("search"));
        type_str(&mut rt, "signal");
        rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("res-text:Alpha.md"));

        rt.key(KeyEvent { key: Key::Enter, mods: cmd(false) });
        settle(&mut rt);
        assert!(rt.state.drawer().is_some(), "narrow sidebar drawer stays open on Ctrl+Enter");
        assert_eq!(focused_key(&mut rt).as_deref(), Some("res-text:Alpha.md"));
        assert!(rt.state.tabs.contains(&"Alpha.md".to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-PAL-04: Note Find keyboard flow in Preview and Source: Ctrl+F selects existing query for
    /// instant overwrite (including from replace-input in Source), Enter/Shift+Enter steps matches,
    /// and Esc returns cleanly to the note.
    #[test]
    fn note_find_keyboard_flow_overwrite_step_and_escape() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (mut rt, dir) = open_vault("note-find", Mode::Preview, false);

        // Preview: Ctrl+F -> type "alpha" -> Enter steps forward -> Shift+Enter steps back.
        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(false) });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("find-input"));
        type_str(&mut rt, "alpha");
        assert_eq!(rt.state.find_count(), 3);
        let cur0 = rt.state.reader.find.cur;
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        settle(&mut rt);
        let cur1 = rt.state.reader.find.cur;
        assert_eq!(cur1, (cur0 + 1) % 3, "Enter steps forward to next match");
        rt.key(KeyEvent { key: Key::Enter, mods: Mods { shift: true, ..Mods::default() } });
        settle(&mut rt);
        assert_eq!(rt.state.reader.find.cur, cur0, "Shift+Enter steps back to previous match");

        // Ctrl+F selects existing find query for instant overwrite.
        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(false) });
        settle(&mut rt);
        assert_eq!((rt.state.reader.find.q.anchor, rt.state.reader.find.q.focus), (0, 5));
        type_str(&mut rt, "Intro");
        assert_eq!(rt.state.reader.find.q.text, "Intro", "typing overwrites selected find query");

        // Esc closes Find and returns focus directly to Preview note anchor.
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        assert!(!rt.state.reader.find.open);
        assert_eq!(focused_key(&mut rt).as_deref(), Some(crate::focus::NOTE));

        // Source mode: Ctrl+F from replace-input selects existing Find query without clobbering it.
        rt.update(|s, tx| {
            s.mode = Mode::Source;
            s.keys_to_note(tx);
        });
        settle(&mut rt);
        rt.key(KeyEvent { key: Key::Command('h'), mods: cmd(false) });
        settle(&mut rt);
        type_str(&mut rt, "alpha");
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        settle(&mut rt);
        // Move to replace-input, then modify find query via Ctrl+F -> must keep "alpha" selected.
        rt.key(KeyEvent { key: Key::Command('h'), mods: cmd(false) });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("replace-input"));
        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(false) });
        settle(&mut rt);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("find-input"));
        assert!(!rt.state.reader.find.replace.focused);
        assert_eq!((rt.state.reader.find.q.anchor, rt.state.reader.find.q.focus), (0, 5));
        type_str(&mut rt, "Intro");
        assert_eq!(rt.state.reader.find.q.text, "Intro");

        // Esc closes Find and returns focus directly to editor.
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        assert!(!rt.state.reader.find.open);
        assert_eq!(focused_key(&mut rt).as_deref(), Some("editor"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-SIDE-03: PINNED · N section renders between Open shelf and Notes tree with zero clutter
    /// at rest, unpinned tree rows reveal a faint outline pin button strictly on hover, context
    /// menu offers Pin/Unpin note, and the right-aligned sort control switches A–Z / Modified /
    /// Created while persisting exclusively to `state.json` (zero hidden vault files).
    #[test]
    fn pinned_section_hover_pin_context_menu_and_sort_picker() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (mut rt, dir) = open_vault("side-03", Mode::Preview, true);
        let notes = dir.join("notes");
        // A second open note, so the Open shelf shows above PINNED (SB-125).
        rt.update(|s, tx| {
            s.open_file("Gamma.md", None, tx);
            s.open_file("Home.md", None, tx);
        });
        for _ in 0..40 {
            rt.frame(DT);
        }

        let rect_of = |rt: &Runtime<App>, k: &str| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(k))
                .map(|e| e.rect)
        };
        let opacity_of = |rt: &Runtime<App>, k: &str| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(k))
                .map(|e| e.opacity)
        };

        // 1. At rest with nothing pinned: no pinned-section; unpinned tree row's pin button is invisible.
        assert!(rect_of(&rt, "pinned-section").is_none());
        assert_eq!(opacity_of(&rt, "pin-btn:Alpha.md"), Some(0.0), "pin icon stays hidden at rest");

        // 2. Hovering an unpinned row reveals pin-btn, and clicking it pins Alpha.md.
        let alpha_r = rect_of(&rt, "file:Alpha.md").expect("file:Alpha.md");
        rt.pointer_move(alpha_r[0] + 20.0, alpha_r[1] + alpha_r[3] / 2.0);
        settle(&mut rt);
        assert_eq!(opacity_of(&rt, "pin-btn:Alpha.md"), Some(1.0), "pin icon reveals on row hover");
        let pin_r = rect_of(&rt, "pin-btn:Alpha.md").expect("pin-btn:Alpha.md");
        let (px, py) = (pin_r[0] + pin_r[2] / 2.0, pin_r[1] + pin_r[3] / 2.0);
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        settle(&mut rt);

        assert_eq!(rt.state.pinned, vec!["Alpha.md"]);
        assert!(rect_of(&rt, "pinned-section").is_some(), "PINNED section appears");
        assert!(rect_of(&rt, "pin:Alpha.md").is_some(), "pinned row mounts");
        assert!(rect_of(&rt, "pin-btn:Alpha.md").is_none(), "already-pinned tree row hides hover pin button");
        let pinned_lbl = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.path.contains("/label-pinned/") && e.text.is_some())
            .and_then(|e| e.text);
        assert_eq!(pinned_lbl.as_deref(), Some("PINNED · 1"));

        // Pinned section sits strictly between sidebar header and Vault tree (no Folder-mode shelf).
        for _ in 0..24 {
            rt.frame(DT);
        }
        assert!(rect_of(&rt, "shelf").is_none(), "Folder mode omits sidebar Open shelf");
        let r_head = rect_of(&rt, "side-head").expect("side-head");
        let r_pinned = rect_of(&rt, "pinned-section").expect("pinned-section");
        let r_vault = rect_of(&rt, "vault").expect("vault");
        assert!(
            r_pinned[1] >= r_head[1] + r_head[3] - 0.5,
            "PINNED sits directly below sidebar header: head={r_head:?} pinned={r_pinned:?}"
        );
        assert!(
            r_vault[1] >= r_pinned[1] + r_pinned[3] - 0.5,
            "NOTES tree sits below PINNED: pinned={r_pinned:?} vault={r_vault:?}"
        );

        // Move pointer off sidebar -> pinned row shows zero clutter at rest.
        rt.pointer_move(700.0, 400.0);
        settle(&mut rt);
        assert_eq!(opacity_of(&rt, "unpin-btn:Alpha.md"), Some(0.0), "pinned row has zero clutter at rest");

        // 3. Right-click context menu on Beta.md offers Pin note; clicking it pins Beta.md.
        let beta_r = rect_of(&rt, "file:Beta.md").expect("file:Beta.md");
        rt.secondary_down(beta_r[0] + 20.0, beta_r[1] + beta_r[3] / 2.0);
        rt.secondary_up(beta_r[0] + 20.0, beta_r[1] + beta_r[3] / 2.0);
        settle(&mut rt);
        let pin_item_txt = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("lbl:menu-pin-note"))
            .and_then(|e| e.text);
        assert_eq!(pin_item_txt.as_deref(), Some("Pin note"));
        let mi = rect_of(&rt, "menu-pin-note").expect("menu-pin-note");
        rt.pointer_move(mi[0] + 20.0, mi[1] + mi[3] / 2.0);
        rt.pointer_down(mi[0] + 20.0, mi[1] + mi[3] / 2.0);
        rt.pointer_up(mi[0] + 20.0, mi[1] + mi[3] / 2.0);
        settle(&mut rt);
        assert_eq!(rt.state.pinned, vec!["Alpha.md", "Beta.md"]);

        // 4. Sort control on vault header switches A–Z -> Modified -> Created and reorders tree.
        rt.update(|s, _| {
            if let Some(v) = s.vault.as_mut() {
                v.set_modified("Gamma.md", 900);
                v.set_modified("Beta.md", 500);
                v.set_modified("Alpha.md", 200);
                v.set_modified("Home.md", 100);
                v.set_born("Home.md", 900);
                v.set_born("Beta.md", 600);
                v.set_born("Gamma.md", 300);
                v.set_born("Alpha.md", 100);
            }
        });
        settle(&mut rt);
        let sort_r = rect_of(&rt, "notes-sort").expect("notes-sort");
        rt.pointer_move(sort_r[0] + sort_r[2] / 2.0, sort_r[1] + sort_r[3] / 2.0);
        rt.pointer_down(sort_r[0] + sort_r[2] / 2.0, sort_r[1] + sort_r[3] / 2.0);
        rt.pointer_up(sort_r[0] + sort_r[2] / 2.0, sort_r[1] + sort_r[3] / 2.0);
        settle(&mut rt);
        assert!(rect_of(&rt, "sort-menu").is_some(), "sort-menu opens on click");
        let mod_r = rect_of(&rt, "menu-sort-modified").expect("menu-sort-modified");
        rt.pointer_move(mod_r[0] + 20.0, mod_r[1] + mod_r[3] / 2.0);
        rt.pointer_down(mod_r[0] + 20.0, mod_r[1] + mod_r[3] / 2.0);
        rt.pointer_up(mod_r[0] + 20.0, mod_r[1] + mod_r[3] / 2.0);
        settle(&mut rt);
        assert_eq!(rt.state.note_sort, crate::sidebar::NoteSort::Modified);
        let gamma_y = rect_of(&rt, "file:Gamma.md").unwrap()[1];
        let alpha_y = rect_of(&rt, "file:Alpha.md").unwrap()[1];
        assert!(gamma_y < alpha_y, "Modified sort places newest-modified Gamma above Alpha");

        // Flush state -> written strictly to state.json, ZERO hidden files inside vault folder.
        rt.update(|s, _| s.flush_all());
        let hidden_in_vault: Vec<_> = std::fs::read_dir(&notes)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(hidden_in_vault.is_empty(), "zero hidden files inside vault folder: {hidden_in_vault:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn collapsible_sidebar_search_button_and_no_kbd_hint() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (mut rt, dir) = open_vault("collapsible-search", Mode::Preview, true);

        let rect_of = |rt: &Runtime<App>, k: &str| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(k))
                .map(|e| e.rect)
        };

        // 1. Starts collapsed behind ghost magnifier button next to `+` in `side-head`.
        assert!(rect_of(&rt, "side-top").is_none(), "search bar starts collapsed");
        assert!(rect_of(&rt, "search-box").is_none(), "search-box starts collapsed");
        let sbtn = rect_of(&rt, "side-search-btn").expect("side-search-btn");
        let nbtn = rect_of(&rt, "new-note").expect("new-note");
        assert!(sbtn[0] + sbtn[2] <= nbtn[0] + 0.5, "side-search-btn sits immediately to the left of +: {sbtn:?} vs {nbtn:?}");

        // 2. Clicking `side-search-btn` expands `search-box` directly below `side-head` with NO <kbd> keycap.
        let (sx, sy) = (sbtn[0] + sbtn[2] / 2.0, sbtn[1] + sbtn[3] / 2.0);
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        for _ in 0..30 {
            rt.frame(DT);
        }
        assert_eq!(focused_key(&mut rt).as_deref(), Some("search"));
        let r_head = rect_of(&rt, "side-head").expect("side-head");
        let r_top = rect_of(&rt, "side-top").expect("side-top");
        let r_lists = rect_of(&rt, "lists").expect("lists");
        assert!(
            r_top[1] >= r_head[1] + r_head[3] - 0.5 && r_top[1] + r_top[3] <= r_lists[1] + 0.5,
            "search sits below header and above lists: head={r_head:?} top={r_top:?} lists={r_lists:?}"
        );

        // Even when blurred and empty, search-box renders NO <kbd> keycap.
        rt.update(|s, tx| {
            s.query.focused = false;
            tx.blur();
        });
        settle(&mut rt);
        let has_kbd_in_search = rt.elements().iter().any(|e| {
            !e.exiting && e.path.contains("/search-box/") && e.key.as_deref() == Some("kbd")
        });
        assert!(!has_kbd_in_search, "search-box must never render a <kbd> shortcut keycap");

        // 3. Clicking `side-search-btn` a second time collapses `search-box`.
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        settle(&mut rt);
        assert!(rect_of(&rt, "search-box").is_none(), "second click on side-search-btn collapses search-box");

        // 4. Ctrl+Shift+F expands search, Esc step 1 clears query, Esc step 2 collapses search.
        rt.key(KeyEvent { key: Key::Command('f'), mods: cmd(true) });
        settle(&mut rt);
        assert!(rect_of(&rt, "search-box").is_some(), "Ctrl+Shift+F expands search-box");
        type_str(&mut rt, "Alpha");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        assert!(rt.state.query.text.is_empty());
        assert!(rect_of(&rt, "search-box").is_some(), "Esc step 1 keeps search-box open");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
        assert!(rect_of(&rt, "search-box").is_none(), "Esc step 2 collapses search-box");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_menu_shows_three_recent_vaults_and_more_without_new_folder() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (mut rt, dir) = open_vault("folder-menu-3", Mode::Preview, true);

        let v1 = dir.join("VaultOne");
        let v2 = dir.join("VaultTwo");
        let v3 = dir.join("VaultThree");
        let v4 = dir.join("VaultFour");
        for (p, title) in [(&v1, "One"), (&v2, "Two"), (&v3, "Three"), (&v4, "Four")] {
            std::fs::create_dir_all(p).unwrap();
            std::fs::write(p.join("Note.md"), format!("# {title}\n")).unwrap();
        }
        let (p1, p2, p3, p4) = (v1.clone(), v2.clone(), v3.clone(), v4.clone());
        rt.update(move |s, tx| {
            s.open_vault(p1, tx);
            s.open_vault(p2, tx);
            s.open_vault(p3, tx);
            s.open_vault(p4, tx);
            s.open_menu(crate::layer::MenuOf::Folder, (8.0, 48.0), tx);
        });
        settle(&mut rt);

        let els = rt.elements();
        let menu_keys: Vec<String> = els
            .iter()
            .filter(|e| !e.exiting && e.path.contains("vault-menu") && e.key.as_deref().is_some_and(|k| k.starts_with("menu-")))
            .filter_map(|e| e.key.clone())
            .collect();
        assert_eq!(menu_keys, vec!["menu-vault-0", "menu-vault-1", "menu-vault-2", "menu-more"]);
        assert!(els.iter().all(|e| e.exiting || e.key.as_deref() != Some("menu-new-folder")), "never shows New folder");

        let label_of = |k: &str| {
            els.iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(format!("lbl:{k}").as_str()))
                .and_then(|e| e.text.clone())
        };
        assert_eq!(label_of("menu-vault-0").as_deref(), Some("VaultFour"));
        assert_eq!(label_of("menu-vault-1").as_deref(), Some("VaultThree"));
        assert_eq!(label_of("menu-vault-2").as_deref(), Some("VaultTwo"));
        assert_eq!(label_of("menu-more").as_deref(), Some("More…"));

        // Clicking `menu-vault-1` switches directly to VaultThree.
        let r1 = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("menu-vault-1")).expect("menu-vault-1").rect;
        let (x, y) = (r1[0] + r1[2] / 2.0, r1[1] + r1[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(rt.state.vault.as_ref().map(|v| v.name.as_str()), Some("VaultThree"));

        // Clicking `menu-more` opens Screen::Welcome (which hosts Create a new folder).
        rt.update(|s, tx| s.open_menu(crate::layer::MenuOf::Folder, (8.0, 48.0), tx));
        settle(&mut rt);
        let rm = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("menu-more")).expect("menu-more").rect;
        let (mx, my) = (rm[0] + rm[2] / 2.0, rm[1] + rm[3] / 2.0);
        rt.pointer_move(mx, my);
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        settle(&mut rt);
        assert_eq!(rt.state.screen, crate::app::Screen::Welcome);
        assert!(rt.find("create").is_some(), "Welcome screen provides Create a new folder");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
