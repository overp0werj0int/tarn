//! The vault window's top band: window dots, sidebar toggle, the note's name and view toggles.
//! The open notes are listed on the sidebar's Open shelf (`sidebar::shelf`).

use rune::{El, Tx, el, row};

use super::V;
use super::components::{IconButton, IconButtonSize, ToggleKind, seg_icon, segmented_toolbar, segmented_toolbar_width};
use super::icons::{
    CIRCLE_DASHED, CODE, COPY, DOTS_THREE, EYE, FIT, FOCUS, FONT, HELP, KANBAN, LAYOUT_COLUMNS, LAYOUT_PREVIEW_DEFAULT,
    LAYOUT_RIGHT, MAP, NARROW, PARAGRAPH, PENCIL, PLUS, ROWS, SEARCH, SIDEBAR_LEFT, SIDEBAR_RIGHT, TAG, TYPEWRITER,
    WIDEN, board_icon_of, icon_of, preview_icon_of,
};
use super::components::{DOTS_W, dots, label};
use crate::app::{App, Mode};
use crate::layer::Kind;
use crate::layout::{FolderLayout, Layout};
use super::tokens::Zone;
use super::styles::sans;

/// The title bar's height: omarky's header, 40 points.
pub const BAR_H: f32 = super::tokens::size::TITLEBAR_H;
const BUTTON: f32 = super::tokens::size::CONTROL_BAR;

/// An icon button sized for the bar, keyboard-focusable with a focus ring while preserving
/// editor/preview focus on pointer clicks via the bar's `preserve_focus_on_press(true)` (`KBDA11Y`).
fn bar_button(p: &crate::theme::Pal, key: &str, glyph: &'static rune::Icon, help: &str, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    IconButton::new(p, key, glyph, help)
        .size(IconButtonSize::Sm)
        .focus_stop()
        .keeps_text_selection()
        .on_press(run)
}

fn bar_toggle_in(p: &crate::theme::Pal, zone: Zone, key: &str, glyph: &'static rune::Icon, help: &str, on: bool, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    IconButton::new(p, key, glyph, help)
        .size(IconButtonSize::Sm)
        .zone(zone)
        .toggle(ToggleKind::Switch(on))
        .focus_stop()
        .keeps_text_selection()
        .on_press(run)
}

fn bar_toggle(p: &crate::theme::Pal, key: &str, glyph: &'static rune::Icon, help: &str, on: bool, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    bar_toggle_in(p, Zone::Chrome, key, glyph, help, on, run)
}

fn bar_button_disabled(p: &crate::theme::Pal, key: &str, glyph: &'static rune::Icon, help: &str) -> El {
    IconButton::new(p, key, glyph, help)
        .size(IconButtonSize::Sm)
        .disabled(true)
        .el()
}

fn layout_button(p: &crate::theme::Pal, key: &str, glyph: &'static rune::Icon, help: &str, open: bool) -> El {
    bar_toggle(p, key, glyph, help, open, act(|s, tx| s.open_layouts(tx)))
        .on_layout_tx(|s: &mut App, [x, _, w, _], _| s.layout_button_right = x + w)
}

/// Top-bar `...` button beside the active file name that opens the open-tabs dropdown (`MenuOf::OpenTabs`).
pub(super) fn tabs_menu_button(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let n = s.shelf().len();
    let menu_open = s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::OpenTabs));
    let tip = if n > 1 { format!("Open tabs ({n})") } else { "Open tabs".to_string() };
    let bar_bottom = v.shell_frame().bar_bottom();
    let btn_rect = rune::Live::new([0.0; 4]);
    let anchor = btn_rect.clone();
    IconButton::new(p, "tabs-menu-btn", &DOTS_THREE, tip)
        .size(IconButtonSize::Sm)
        .toggle(ToggleKind::Switch(menu_open))
        .expanded(menu_open)
        .aria_label("Open tabs")
        .focus_stop()
        .keeps_text_selection()
        .no_window_drag()
        .on_press(move |s: &mut App, tx| {
            let r = anchor.get();
            let pos = if r[2] > 0.0 && r[3] > 0.0 {
                (r[0], r[1] + r[3] + super::tokens::space::PX_4)
            } else {
                (80.0, bar_bottom + super::tokens::space::PX_4)
            };
            s.toggle_tabs_menu(pos, tx);
        })
        .drawn_rect_into(&btn_rect)
}

/// A title bar button's press, which stays live over a drawer: the drawer closes, then the
/// button acts, as a window shortcut does over it (`keys::on_key`). The sidebar and outline
/// toggles answer a drawer through `App::toggle_drawer`.
pub(super) fn act(f: fn(&mut App, &mut Tx)) -> impl Fn(&mut App, &mut Tx) + 'static {
    move |s, tx| {
        s.close_layers(tx);
        f(s, tx);
    }
}

/// The corner's leading padding, gap after the window dots (when shown), and total width.
const CORNER_PL: f32 = if DOTS_W > 0.0 { 14.0 } else { 8.0 };
const CORNER_GAP: f32 = if DOTS_W > 0.0 { 10.0 } else { 0.0 };
pub(super) const CORNER_W: f32 = CORNER_PL + DOTS_W + CORNER_GAP + BUTTON + 8.0;

/// The window's top-left corner: the window dots and the sidebar toggle. It lies over the
/// window, outside the sidebar, which leaves room for it at its top, as the title bar does when
/// the sidebar is closed. So there is one toggle, and it stays under the pointer while the
/// sidebar comes and goes. Its icons centre on the bar's middle.
pub fn corner(v: V) -> El {
    let p = v.p;
    let sidebar_action = v.layout().map_or("app.toggle-sidebar", Layout::sidebar_action);
    let sidebar_tip = v.s.keymap.tip(crate::commands::sidebar_name(v.s), sidebar_action);
    let left_open = v.left_visible() || v.left_over();
    let toggle_zone = if left_open { Zone::Panel } else { Zone::Chrome };
    let toggle = bar_toggle_in(p, toggle_zone, "toggle-left", &SIDEBAR_LEFT, &sidebar_tip, left_open, |s: &mut App, tx| s.toggle_left(tx)).no_window_drag();
    // With the sidebar docked, the toggle is the first of its header's controls (SB-80).
    let zone = super::sidebar::head_arrows(
        v,
        row()
            .key("left-zone")
            .pin(Some(0.0), Some(v.shell_frame().bar_top()), None, None)
            .w(CORNER_W)
            .paint_order(37)
            .h(BAR_H)
            .pl(CORNER_PL)
            .pr(8.0)
            .gap(CORNER_GAP)
            .center_y()
            .window_drag()
            .preserve_focus_on_press(true)
            .children((DOTS_W > 0.0).then(|| dots(p)))
            .child(super::sidebar::head_control(v, "toggle-left", toggle)),
    );
    super::quiet_chrome(zone, v)
}

/// The room under the corner, at the sidebar's top or the title bar's start.
pub fn corner_room() -> El {
    el().key("corner-room").h(BAR_H)
}

/// The title bar, or zen mode's bar. Entering or leaving zen mode, the old bar goes at once and
/// the new one fades in where it stays.
pub fn titlebar(v: V) -> El {
    if v.focus() { focus_bar(v) } else { bar(v) }.transition(super::swap())
}

fn bar(v: V) -> El {
    let left_visible = v.left_visible();
    // The note's folder and name start where the page does: after the sidebar, or after the
    // window corner's buttons when it is closed. `tabs-menu-btn` sits beside `crumb` outside its
    // focus group so Tab reaches the open-tabs trigger directly in Tab order.
    let mut title = row()
        .key("title")
        .grow(1.0)
        .min_w(0.0)
        .h(BAR_H)
        .pl(if left_visible { 20.0 } else { 6.0 })
        .pr(8.0)
        .gap(6.0)
        .center_y()
        .clip_rounded(0.0);
    // Hide the crumb while the narrow overlay sidebar drawer covers the left half of the bar
    // (`FINDMODEL`), so the drawer edge never slices the note path mid-character.
    if !v.left_over() {
        match v.layout() {
            Some(Layout::File(_)) => {
                title = title.child(super::editor::crumb(v)).child(tabs_menu_button(v)).child(el().grow(1.0));
            }
            Some(Layout::Canvas) => {
                title = title.child(super::canvas::crumb(v)).child(tabs_menu_button(v)).child(el().grow(1.0));
            }
            Some(Layout::Folder(FolderLayout::Attachments)) => {
                title = title.child(super::attachments::crumb(v)).child(tabs_menu_button(v)).child(el().grow(1.0));
            }
            None => {}
        }
    }

    let right = actions(
        v,
        row()
            .key("right-zone")
            .h(BAR_H)
            .pl(6.0)
            .pr(8.0)
            .gap(4.0)
            .center_y()
            .role("toolbar")
            .label("View controls")
            .focus_group(),
    );
    let slide = super::tokens::motion::drawer_spring();

    // A press on the bar's buttons, or a drag of the window by it, leaves the keyboard where
    // it was: the caret stays in the note. The rename field still takes focus.
    super::quiet_chrome(
        row()
            .key("titlebar")
            .h(BAR_H)
            .w_full()
            .window_drag()
            .preserve_focus_on_press(true)
            .paint_order(3)
            .child(corner_room().w(if left_visible { 0.0 } else { CORNER_W }).motion(slide))
            .child(title)
            .child(right)
            .child(el().w(v.trailing)),
        v,
    )
}

/// The views a note can switch between, in the bar's order: mode, key, icon and name.
const MODES: [(Mode, &str, &rune::Icon, &str); 5] = [
    (Mode::Source, "mode-source", &CODE, "Source"),
    (Mode::Edit, "mode-edit", &PENCIL, "Edit"),
    (Mode::Preview, "mode-preview", &EYE, "Preview"),
    (Mode::Map, "mode-map", &MAP, "Map"),
    (Mode::Board, "mode-board", &KANBAN, "Board"),
];

/// The room the view switch leaves beside it, at least, for the note's name in the bar or for
/// zen mode's hint: a folder and a name of about 30 letters.
const TEXT_ROOM: f32 = 240.0;

/// The width of the title bar's buttons in the widest mode (Board on a tagged kanban note) with
/// the view switch's icons alone: fourteen buttons, two hairline dividers, their gaps and its padding.
const BAR_ROOM: f32 = 14.0 * (BUTTON + 4.0) + 2.0 * (1.0 + 4.0) + 6.0 + 8.0;

/// How much wider the view switch is with its names.
fn labels_w() -> f32 {
    let names = MODES.map(|(.., name)| name);
    segmented_toolbar_width(&names, true) - segmented_toolbar_width(&names, false)
}

/// Whether the view switch shows its names: only where, with them, the widest set of buttons
/// still leaves `TEXT_ROOM` beside it, so the names do not come and go with the mode or the note.
/// Otherwise it shows its icons alone, as in a narrow window or beside the docked sidebar.
fn labels_fit(v: V) -> bool {
    let room = if v.focus() {
        // In zen mode, only expand the floating pill with mode names when the centered hint still
        // keeps `TEXT_ROOM` clear of both edges (WR-223).
        v.vw - 2.0 * (PILL_ROOM + labels_w() + 10.0 + 8.0 + v.trailing + 16.0)
    } else {
        let shell = v.shell_frame();
        let lead = if v.left_visible() { crate::page::SIDEBAR_W + 20.0 } else { CORNER_W + 6.0 };
        let right = if v.right_visible() { crate::page::OUTLINE_W } else { 0.0 };
        v.vw - v.trailing - lead - right - shell.borders[1] - shell.borders[3] - 8.0 - BAR_ROOM - labels_w()
    };
    room >= TEXT_ROOM
}

/// Builds Section 2 (the layout switcher) when the active target supports switching between two
/// or more layouts (e.g. File layouts: Source, Preview, Map, and Board on kanban notes). Targets
/// with a single layout (such as `FolderLayout::Attachments` today) return `None` cleanly.
fn layout_switcher(v: V, layout: Layout) -> Option<El> {
    let p = v.p;
    let s = v.s;
    let tip = |name: &str, id: &str| s.keymap.tip(name, id);
    match layout {
        Layout::File(active_mode) => {
            let locked = s.active_locked();
            let is_kanban = s.active_is_kanban();
            let labels = labels_fit(v);
            let mut mode_segs = Vec::with_capacity(5);
            for (m, key, glyph, name) in MODES {
                if m == Mode::Board && !is_kanban {
                    continue;
                }
                let on = active_mode == m;
                let disabled_reason = (locked && !on).then_some("Unlock note to switch mode");
                let seg = seg_icon(glyph, on, act(crate::commands::show(m))).key(key).disabled_reason(disabled_reason);
                // A segment that shows its name has no tooltip to say it again.
                mode_segs.push(if labels {
                    seg.label(name)
                } else if on {
                    seg.help(name)
                } else {
                    seg.help(tip(crate::commands::show_name(m), crate::commands::mode_action(m)))
                });
            }
            (mode_segs.len() >= 2).then(|| segmented_toolbar(p, "modes", "Mode", mode_segs, s.mode_source))
        }
        Layout::Canvas | Layout::Folder(FolderLayout::Attachments) => None,
    }
}

/// Vertical divider between top bar button groups: light themes keep `p.line`; dark themes use a
/// tone darker than `p.bg` so the rule reads as an inset groove (falling back to `topbar_border`
/// on pure `#000000` OLED themes where nothing can be darker than `p.bg`).
pub(crate) fn topbar_sep_color(p: &crate::theme::Pal) -> rune::Color {
    if !p.dark {
        return p.line;
    }
    if p.bg.r.max(p.bg.g).max(p.bg.b) > 0.01 {
        crate::roles::mix(p.bg, rune::Color::BLACK, 0.45)
    } else {
        super::editor::topbar_border(p)
    }
}

fn topbar_sep(p: &crate::theme::Pal, key: &str) -> El {
    super::components::bar_sep(p, key, 16.0).fill(topbar_sep_color(p))
}

/// The bar's buttons for any active [`Layout`], split into three uniform sections separated by
/// hairlines: `[1. layout-specific tools] | [2. layout switcher (when >=2)] | [3. global actions]`.
/// Shared verbatim by the docked title bar and Zen mode's floating pill (`focus_bar`).
fn actions(v: V, mut r: El) -> El {
    let p = v.p;
    let s = v.s;
    let zen = v.focus();
    let tip = |name: &str, id: &str| s.keymap.tip(name, id);
    let Some(layout) = v.layout() else {
        return r;
    };
    let spec = layout.spec();

    // 1. Layout-specific tools (left section).
    match layout {
        Layout::File(Mode::Preview) => {
            if s.active_locked() {
                r = r.child(bar_button_disabled(p, "copy-all", &COPY, "Unlock note to copy"));
                r = r.child(bar_button_disabled(p, "preview-layout", &LAYOUT_PREVIEW_DEFAULT, "Unlock the note to change its layout"));
            } else {
                let all = tip("Copy the whole note", "reader.copy-all");
                r = r.child(bar_button(p, "copy-all", &COPY, &all, act(|s, tx| s.copy_all(tx))));
                let lay = s.preview_layout();
                let help = tip("Layout", "reader.layout");
                r = r.child(layout_button(p, "preview-layout", preview_icon_of(lay), &help, s.layer_is(Kind::Layouts)));
            }
            let wide = s.wide();
            let (glyph, name) = if wide { (&NARROW, "Use readable width") } else { (&WIDEN, "Use full width") };
            let help = tip(name, "reader.toggle-wide");
            r = r.child(bar_toggle(p, "wide", glyph, &help, wide, act(|s, _| s.toggle_wide())));
        }
        Layout::File(Mode::Map) => {
            if s.active_locked() {
                r = r.child(bar_button_disabled(p, "map-layout", &LAYOUT_RIGHT, "Unlock the note to change its layout"));
            } else {
                let lay = s.map_tree().opts.layout;
                let help = tip("Layout", "map.layout");
                r = r.child(layout_button(p, "map-layout", icon_of(lay), &help, s.layer_is(Kind::Layouts)));
                let help = tip("Fit the map", "map.fit");
                r = r.child(bar_button(p, "map-fit", &FIT, &help, act(|s, tx| s.map_fit(tx))));
            }
        }
        Layout::File(Mode::Board) => {
            if s.active_locked() {
                r = r.child(bar_button_disabled(p, "board-layout", &LAYOUT_COLUMNS, "Unlock the note to change its layout"));
            } else {
                r = r.child(bar_button(
                    p,
                    "board-add-column",
                    &PLUS,
                    "Add column",
                    act(|s, tx| s.board_start_add_column(tx)),
                ));
                let lay = s.board_layout();
                let help = tip("Layout", "board.layout");
                r = r.child(layout_button(p, "board-layout", board_icon_of(lay), &help, s.layer_is(Kind::Layouts)));
                let (t, model) = s.board_model();
                let (_, total) = model.stats(&t);
                if total > 0 {
                    let filters = s.board_filters();
                    let hide_tip = if filters.hide_done { "Show done tasks" } else { "Hide done tasks" };
                    r = r.child(bar_toggle(
                        p,
                        "board-filter-done",
                        &CIRCLE_DASHED,
                        hide_tip,
                        filters.hide_done,
                        act(|s, tx| s.board_toggle_hide_done(tx)),
                    ));
                    if !model.primary_tags(&t).is_empty() {
                        if lay == crate::board::Layout::Columns {
                            r = r.child(bar_toggle(
                                p,
                                "board-swimlanes",
                                &ROWS,
                                "Swimlanes by tag",
                                s.board_swimlanes(),
                                act(|s, tx| s.board_toggle_swimlanes(tx)),
                            ));
                        }
                        let tags_active = s.board_tags_menu_open() || filters.has_tag_filtering();
                        let tags_btn = bar_toggle(
                            p,
                            "board-tags-btn",
                            &TAG,
                            "Filter and order tags",
                            tags_active,
                            |s, tx| s.board_toggle_tags_menu(tx),
                        )
                        .on_layout_tx(|s: &mut App, rect, tx| s.board_tags_btn_laid_out(rect, tx));
                        r = r.child(tags_btn);
                    }
                }
            }
        }
        Layout::File(Mode::Source) => {
            let set = s.settings();
            let name = if set.paragraph_focus { "Turn off paragraph focus" } else { "Turn on paragraph focus" };
            let help = tip(name, "writer.paragraph-focus");
            r = r.child(bar_toggle(p, "paragraph-focus", &PARAGRAPH, &help, set.paragraph_focus, act(|s, tx| s.toggle_paragraph_focus(tx))));
            let name = if set.typewriter_scroll { "Turn off typewriter scrolling" } else { "Turn on typewriter scrolling" };
            let help = tip(name, "writer.typewriter");
            r = r.child(bar_toggle(p, "typewriter", &TYPEWRITER, &help, set.typewriter_scroll, act(|s, tx| s.toggle_typewriter(tx))));
            let help = tip("Use next font", "writer.next-font");
            r = r.child(bar_button(p, "next-font", &FONT, &help, act(|s, tx| s.next_font(tx))));
        }
        Layout::File(Mode::Edit) => {
            let set = s.settings();
            let name = if set.paragraph_focus { "Turn off paragraph focus" } else { "Turn on paragraph focus" };
            let help = tip(name, "writer.paragraph-focus");
            r = r.child(bar_toggle(p, "paragraph-focus", &PARAGRAPH, &help, set.paragraph_focus, act(|s, tx| s.toggle_paragraph_focus(tx))));
            let name = if set.typewriter_scroll { "Turn off typewriter scrolling" } else { "Turn on typewriter scrolling" };
            let help = tip(name, "writer.typewriter");
            r = r.child(bar_toggle(p, "typewriter", &TYPEWRITER, &help, set.typewriter_scroll, act(|s, tx| s.toggle_typewriter(tx))));
            let wide = s.wide();
            let (glyph, name) = if wide { (&NARROW, "Use readable width") } else { (&WIDEN, "Use full width") };
            let help = tip(name, "reader.toggle-wide");
            r = r.child(bar_toggle(p, "wide", glyph, &help, wide, act(|s, _| s.toggle_wide())));
        }
        Layout::Canvas => {
            r = super::canvas::layout_tools(v, r);
        }
        Layout::Folder(FolderLayout::Attachments) => {
            r = super::attachments::layout_tools(v, r);
        }
    }

    // 2. Layout switcher (middle section, only when the active target has >= 2 layouts).
    let switcher = layout_switcher(v, layout);
    r = r.child(topbar_sep(p, "bar-sep"));
    if let Some(sw) = switcher {
        r = r.child(sw).child(topbar_sep(p, "bar-sep-global"));
    }

    // 3. Global all-layout actions (right section: Find, Help, Zen, Outline/Inspector).
    if spec.supports_find {
        if layout.is_file() && s.active_locked() {
            r = r.child(bar_button_disabled(p, "find", &SEARCH, "Unlock note to find"));
        } else if let Some(find_action) = layout.find_action() {
            let find = tip(spec.find_label, find_action);
            r = r.child(bar_toggle(p, "find", &SEARCH, &find, s.reader.find.open, act(|s, tx| s.toggle_find(tx))));
        }
    }
    if spec.supports_help
        && let Some(help_action) = layout.help_action()
    {
        let help = tip("Show shortcuts", help_action);
        r = r.child(bar_button(p, "help", &HELP, &help, act(|s, tx| s.toggle_help(tx))));
    }
    if spec.supports_zen {
        let help = tip(crate::commands::zen_name(s), if zen && !s.is_canvas_tab() { "app.escape" } else { "app.focus-mode" });
        r = r.child(bar_toggle(p, "focus", &FOCUS, &help, zen, act(|s, tx| s.toggle_focus(tx))));
    }
    if !zen {
        let open = v.right_visible() || v.right_over();
        let name = if open { spec.outline_hide_tip } else { spec.outline_show_tip };
        let outline = tip(name, layout.outline_action());
        r = r.child(bar_toggle(p, "toggle-right", &SIDEBAR_RIGHT, &outline, open, |s: &mut App, tx| s.toggle_right(tx)));
    }
    r
}

/// The width of zen mode's pill in the widest mode (Board on a tagged kanban note) with the view
/// switch's icons alone: thirteen buttons (`actions`), two hairline dividers, their gaps and its padding.
const PILL_ROOM: f32 = 13.0 * (BUTTON + 4.0) + 2.0 * (1.0 + 4.0) + 8.0;

/// Zen mode's bar: the word count and how to leave, centred in the band above the text, so
/// nothing covers it; the window dots and a button to leave show under the pointer.
fn focus_bar(v: V) -> El {
    let p = v.p;
    let show_words = v.layout().is_some_and(|l| l.spec().zen_word_count);
    let wc = v.s.word_count().words;
    let count = format!("{} {}", super::editor::group(wc), if wc == 1 { "word" } else { "words" });
    // The hint stays 16 pt clear of the pill and the dots, which show under the pointer. It is
    // centred on the window when that leaves the pill its room, else centred in the room left
    // of the pill. A window too narrow even for that shows only the word count (or hides the hint
    // in Map/Board where word count is omitted). The room is the widest pill's, Board's, with the
    // view switch's names when they show, in every mode, so the hint does not move when the mode does.
    // The pill's right margin and the gap before the window's trailing room are 10 and 8.
    let pill = PILL_ROOM + if labels_fit(v) { labels_w() } else { 0.0 };
    let right = pill + 10.0 + 8.0 + v.trailing + 16.0;
    let left = 14.0 + super::components::DOTS_W + 16.0;
    let leave = if v.s.is_canvas_tab() {
        let key = v
            .s
            .keymap
            .chords("app.focus-mode")
            .first()
            .map(|c| crate::keymap::label_of(c))
            .unwrap_or_else(|| crate::keymap::label_of("Ctrl+."));
        format!("{key} to leave zen mode")
    } else {
        "Esc to leave zen mode".to_string()
    };
    let full = if show_words {
        format!("{count} · {leave}")
    } else {
        leave
    };
    let fallback = if show_words { count } else { String::new() };
    let w = rune::text::measure(&full, &[], sans(12.0, 400.0), None).0;
    let (words, left) = if w <= v.vw - 2.0 * right {
        (full, right)
    } else {
        (if w <= v.vw - left - right { full } else { fallback }, left)
    };
    let pill_shown = if v.s.chrome_receded() || v.s.zen_edge_open().is_some() { 0.0 } else { 1.0 };
    let hint = row()
        .key("focus-hint")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pl(left)
        .pr(right)
        .justify_center()
        .center_y()
        .inert()
        .group_opacity(0.0, pill_shown)
        .child(label(words, sans(12.0, 400.0), p.mute));
    let inner = row()
        .key("focus-inner")
        .h(BAR_H)
        .w_full()
        .pl(14.0)
        .gap(8.0)
        .center_y()
        .child(dots(p).group_opacity(0.0, pill_shown))
        .child(el().grow(1.0))
        .child(
            // The title bar's buttons on a floating pill in the top-right corner. Apply
            // `group_opacity` directly on the pill rather than on `focus-inner` (`h = 40`) so
            // its shadow is never clipped to a rectangular band during opacity transitions.
            // Mutually exclusive with Zen floating edge panels (`P-ZEN-01`).
            actions(
                v,
                super::components::toolbar_surface(
                    row()
                        .key("zen-actions")
                        .h(super::tokens::size::CONTROL_DIALOG)
                        .px(4.0)
                        .gap(4.0)
                        .center_y()
                        .radius(super::tokens::radius::FIELD)
                        .role("toolbar")
                        .label("View controls")
                        .focus_group(),
                    p,
                    1.0,
                )
                .group_opacity(0.0, pill_shown)
                .group_focus_within("titlebar")
                .mr(8.0)
                .no_window_drag(),
            ),
        )
        .child(el().w(v.trailing));
    let hover = super::tokens::motion::hover(super::tokens::motion::zen_spring());
    el().key("titlebar")
        .h(BAR_H)
        .w_full()
        .window_drag()
        .preserve_focus_on_press(true)
        .hover_group()
        .hover_motion(hover, hover)
        .on_hover_change(|s: &mut App, inside, tx| s.zen_actions_hover(inside, tx))
        .on_focus_within_change(|s: &mut App, focused, tx| s.zen_actions_focus(focused, tx))
        .child(hint)
        .child(inner)
}

#[cfg(test)]
mod tests {
    use super::topbar_sep_color;
    use crate::roles::Roles;
    use crate::theme::theme_pal;
    use crate::ui::editor::topbar_border;

    #[test]
    fn dark_topbar_border_is_quieter_than_frame_and_sep_is_inset() {
        let luma = |c: rune::Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        for id in ["ink", "nord", "gruvbox-dark", "catppuccin-mocha", "tokyo-night", "rose-pine", "solarized-dark"] {
            let p = theme_pal(id, true);
            let frame = Roles::panel(p).hairline;
            let bar = topbar_border(p);
            let sep = topbar_sep_color(p);
            assert!(luma(p.bg) < luma(bar) && luma(bar) < luma(frame), "{id}: topbar border sits between bg and frame hairline");
            assert!(luma(sep) < luma(p.bg), "{id}: dark topbar separator must be darker than p.bg so it looks inset");
        }
        let oled = theme_pal("black", true);
        assert!(luma(topbar_sep_color(oled)) > luma(oled.bg), "pure black theme keeps separator visible");

        for id in ["paper", "white"] {
            let p = theme_pal(id, false);
            assert_eq!(topbar_border(p), p.line, "{id}: light topbar border unchanged");
            assert_eq!(topbar_sep_color(p), p.line, "{id}: light topbar separator unchanged");
        }
    }
}
