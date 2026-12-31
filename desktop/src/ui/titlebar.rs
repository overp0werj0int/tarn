//! The vault window's top band: window dots, sidebar toggle, the note's name and view toggles.
//! The open notes are listed on the sidebar's Open shelf (`sidebar::shelf`).

use rune::{El, Tx, el, icon, row};

use super::V;
use super::components::{Button, Highlight, IconButton, IconButtonSize, ToggleKind, bar_sep};
use super::icons::{
    CHEVRON_DOWN, CIRCLE_DASHED, CODE, COPY, EYE, FIT, FOCUS, FONT, KANBAN, MAP, NARROW, PARAGRAPH, PENCIL,
    PLUS, ROWS, SEARCH, SIDEBAR_LEFT, SIDEBAR_RIGHT, TAG, TYPEWRITER, WIDEN,
};
use super::components::{DOTS_W, dots, label};
use crate::app::{App, Mode};
use crate::layer::Kind;
use crate::layout::{FolderLayout, Layout};
use crate::roles::Roles;
use super::tokens::{Zone, border, motion, radius, size, space};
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
const CORNER_PL_OPEN: f32 = if DOTS_W > 0.0 { 14.0 } else { super::panel::INSET };
const CORNER_PR_OPEN: f32 = 4.0;
const CORNER_GAP: f32 = if DOTS_W > 0.0 { 10.0 } else { 0.0 };
pub(super) const CORNER_W: f32 = CORNER_PL + DOTS_W + CORNER_GAP + BUTTON + 8.0;
pub(super) const CORNER_W_OPEN: f32 = CORNER_PL_OPEN + DOTS_W + CORNER_GAP + BUTTON + CORNER_PR_OPEN;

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
    let corner_pl = if left_open { CORNER_PL_OPEN } else { CORNER_PL };
    let corner_pr = if left_open { CORNER_PR_OPEN } else { 8.0 };
    let corner_w = if left_open { CORNER_W_OPEN } else { CORNER_W };
    let toggle = bar_toggle_in(p, toggle_zone, "toggle-left", &SIDEBAR_LEFT, &sidebar_tip, left_open, |s: &mut App, tx| s.toggle_left(tx)).no_window_drag();
    // With the sidebar docked, the toggle is the first of its header's controls (SB-80).
    let zone = super::sidebar::head_arrows(
        v,
        row()
            .key("left-zone")
            .motion(motion::drawer_spring())
            .modal_exempt(matches!(v.s.layer().map(|l| l.kind()), Some(crate::layer::Kind::Drawer(_))))
            .pin(Some(v.shell_frame().corner_left()), Some(v.shell_frame().bar_top()), None, None)
            .w(corner_w)
            .paint_order(37)
            .h(BAR_H)
            .pl(corner_pl)
            .pr(corner_pr)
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

/// Shared left-side pill tab bar + hidden-tabs rail trigger used verbatim by both the normal-mode
/// main-area top bar (`bar`) and Zen mode's top-left floating bar (`focus_bar`).
fn title_crumb_and_tabs(v: V, r: El) -> El {
    if v.layout().is_some() {
        r.child(super::tabs::tab_bar(v))
    } else {
        r
    }
}

/// Maximum width of Zen mode's top-left floating tab bar (`zen-left-bar`).
pub(super) fn zen_left_max_w(v: V) -> f32 {
    let edge = super::tokens::space::FLOAT_EDGE;
    let avail = (v.vw - 2.0 * edge - PILL_ROOM - v.trailing - 24.0).max(160.0);
    (avail * 0.65).clamp(200.0, 560.0)
}

fn bar(v: V) -> El {
    let left_visible = v.left_visible();
    // The pill tab strip starts where the page does: after the sidebar, or after the window
    // corner's buttons when it is closed. Left unclipped so expanded hovered tabs' `Elevation::Popup`
    // shadows render cleanly without vertical clipping.
    let mut title = row()
        .key("title")
        .child_exit(rune::Transition::none())
        .grow(1.0)
        .min_w(0.0)
        .h(BAR_H)
        .pl(if left_visible { 12.0 } else { 6.0 })
        .pr(8.0)
        .gap(4.0)
        .center_y();
    // Hide the tab strip while the narrow overlay sidebar drawer covers the left half of the bar
    // (`FINDMODEL`), so the drawer edge never slices a tab mid-character.
    if !v.left_over() && v.layout().is_some() {
        title = title_crumb_and_tabs(v, title).child(el().grow(1.0));
    }

    let right = actions(
        v,
        row()
            .key("right-zone")
            .child_exit(rune::Transition::none())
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
            .motion(slide)
            .modal_exempt(matches!(v.s.layer().map(|l| l.kind()), Some(crate::layer::Kind::Drawer(_))))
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

/// The display modes a note can switch between, in menu order: mode, item key, icon and name.
pub(super) const MODES: [(Mode, &str, &rune::Icon, &str); 5] = [
    (Mode::Source, "mode-source", &CODE, "Source"),
    (Mode::Edit, "mode-edit", &PENCIL, "Edit"),
    (Mode::Preview, "mode-preview", &EYE, "Preview"),
    (Mode::Map, "mode-map", &MAP, "Map"),
    (Mode::Board, "mode-board", &KANBAN, "Board"),
];

fn mode_meta(m: Mode) -> (&'static rune::Icon, &'static str) {
    MODES
        .iter()
        .find(|&&(mode, ..)| mode == m)
        .map(|&(_, _, glyph, name)| (glyph, name))
        .unwrap_or((&EYE, "Preview"))
}

fn active_layout_name(s: &App, mode: Mode) -> Option<&'static str> {
    match mode {
        Mode::Preview => Some(s.preview_layout().name()),
        Mode::Map => Some(s.map_tree().opts.layout.name()),
        Mode::Board => Some(s.board_layout().name()),
        Mode::Source | Mode::Edit => None,
    }
}

/// Builds Section 2: the split display mode | layout pill control (`mode-menu-btn` on the left,
/// `layout-menu-btn` on the right when the active mode has layout variants).
/// Clicking the left half opens only the display mode menu; clicking the right half opens only
/// the layout tile selector.
fn layout_switcher(v: V, layout: Layout) -> Option<El> {
    let p = v.p;
    let s = v.s;
    match layout {
        Layout::File(active_mode) => {
            let (glyph, name) = mode_meta(active_mode);
            let locked = s.active_locked();
            let active_pane = if !locked && s.canvas.picker_node.is_none() {
                s.layouts_pane()
            } else {
                None
            };
            let mode_open = active_pane == Some(crate::layer::LayoutsPane::Mode);
            let layout_open = active_pane == Some(crate::layer::LayoutsPane::Layout);
            let layout_name = (!locked).then(|| active_layout_name(s, active_mode)).flatten();
            let pill_hot = Highlight::active_hover_fill_on(p, p.bg);
            let lead_color = if locked {
                p.mute
            } else {
                Roles::readable_on(p.acc, pill_hot, 3.1)
            };
            let layout_ink = Roles::readable_on(p.mute, pill_hot, 4.5);
            let leading = icon(glyph, 14.0).color(lead_color);
            let chevron_open = if layout_name.is_some() { layout_open } else { mode_open };
            let chevron = {
                let angle = if chevron_open { std::f32::consts::PI } else { 0.0 };
                let ic = icon(&CHEVRON_DOWN, 11.0).color(if locked { p.mute } else { Zone::Chrome.icon_rest(p) });
                if crate::motion::reduced() {
                    ic.rotate(angle)
                } else {
                    ic.rotate(angle).rotate_motion(motion::drawer_spring())
                }
            };

            // The bar is laid out from the right, so a fraction of a point in these names would
            // put every button to their left off the pixel grid.
            let to_whole = |name: &str| {
                let w = rune::text::measure(name, &[], super::styles::control(), None).0;
                w.ceil() - w
            };

            if let Some(l) = layout_name {
                // Each half has the pill's round end, so its fill and focus ring follow the pill.
                let end = size::CONTROL_BAR * 0.5;
                let mode_btn = Button::ghost(p, "mode-menu-btn", name)
                    .sm()
                    .aria_label(format!("Display mode: {name}"))
                    .help("Display mode")
                    .leading(leading)
                    .expanded(mode_open)
                    .focus_stop()
                    .keeps_text_selection()
                    .on_press(|s: &mut App, tx| s.toggle_mode_menu(tx))
                    .pl(space::PX_8)
                    .pr(space::PX_6 + to_whole(name))
                    .gap(space::PX_6)
                    .fill(if mode_open {
                        Highlight::active_hover_fill(p)
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .hover(Highlight::active_hover_fill(p))
                    .no_window_drag()
                    .corners([end, 0.0, 0.0, end]);

                let layout_btn = Button::ghost(p, "layout-menu-btn", l)
                    .sm()
                    .text_color(layout_ink)
                    .aria_label(format!("Layout: {l}"))
                    .help("Change layout")
                    .trailing(chevron)
                    .expanded(layout_open)
                    .focus_stop()
                    .keeps_text_selection()
                    .on_press(|s: &mut App, tx| s.toggle_layout_picker(tx))
                    .pl(space::PX_6)
                    .pr(space::PX_8 + to_whole(l))
                    .gap(space::PX_6)
                    .fill(if layout_open {
                        Highlight::active_hover_fill(p)
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .hover(Highlight::active_hover_fill(p))
                    .no_window_drag()
                    .corners([0.0, end, end, 0.0]);

                return Some(
                    row()
                        .key("mode-layout-pill")
                        .mount_whole().transition(rune::Transition::none())
                        .h(size::CONTROL_BAR)
                        .center_y()
                        .radius(radius::PILL)
                        .fill(Highlight::active_fill(p))
                        .border(border::HAIRLINE, p.line)
                        .modal_exempt(mode_open || layout_open)
                        .no_window_drag()
                        .on_layout_tx(|s: &mut App, [x, y, w, h], tx| {
                            let right = x + w;
                            let bottom = y + h;
                            let moved = (s.mode_button_left - x).abs() > 0.5
                                || (s.layout_button_right - right).abs() > 0.5
                                || (s.layout_button_bottom - bottom).abs() > 0.5;
                            s.mode_button_left = x;
                            s.layout_button_right = right;
                            s.layout_button_bottom = bottom;
                            if !(moved && s.layer_is(Kind::Layouts) && s.canvas.picker_node.is_none()) {
                                tx.live_only();
                            }
                        })
                        .child(mode_btn)
                        .child(bar_sep(p, "mode-pill-sep", 12.0).fill(Roles::panel(p).hairline))
                        .child(layout_btn),
                );
            }

            let fill = if mode_open {
                Highlight::active_hover_fill(p)
            } else {
                Highlight::active_fill(p)
            };
            let btn = Button::pill(p, "mode-menu-btn", name)
                .sm()
                .fill_bg(fill)
                .aria_label(format!("Display mode: {name}"))
                .help(if locked { "Unlock note to switch mode" } else { "Display mode" })
                .leading(leading)
                .trailing(chevron)
                .expanded(mode_open)
                .focus_stop()
                .keeps_text_selection();
            if locked {
                return Some(btn.disabled(true).el().gap(space::PX_6 + 0.5 * to_whole(name)).no_window_drag());
            }
            Some(
                btn.on_press(|s: &mut App, tx| s.toggle_mode_menu(tx))
                    .gap(space::PX_6 + 0.5 * to_whole(name))
                    .hover(Highlight::active_hover_fill(p))
                    .modal_exempt(mode_open)
                    .no_window_drag()
                    .on_layout_tx(|s: &mut App, [x, y, w, h], tx| {
                        let right = x + w;
                        let bottom = y + h;
                        let moved = (s.mode_button_left - x).abs() > 0.5
                            || (s.layout_button_right - right).abs() > 0.5
                            || (s.layout_button_bottom - bottom).abs() > 0.5;
                        s.mode_button_left = x;
                        s.layout_button_right = right;
                        s.layout_button_bottom = bottom;
                        if !(moved && s.layer_is(Kind::Layouts) && s.canvas.picker_node.is_none()) {
                            tx.live_only();
                        }
                    }),
            )
        }
        Layout::Canvas | Layout::Folder(FolderLayout::Attachments | FolderLayout::Trash) => None,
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
    let mut has_section_1 = true;
    match layout {
        Layout::File(Mode::Preview) => {
            if s.active_locked() {
                r = r.child(bar_button_disabled(p, "copy-all", &COPY, "Unlock note to copy"));
            } else {
                let all = tip("Copy the whole note", "reader.copy-all");
                r = r.child(bar_button(p, "copy-all", &COPY, &all, act(|s, tx| s.copy_all(tx))));
            }
            let wide = s.wide();
            let (glyph, name) = if wide { (&NARROW, "Use readable width") } else { (&WIDEN, "Use full width") };
            let help = tip(name, "reader.toggle-wide");
            r = r.child(bar_toggle(p, "wide", glyph, &help, wide, act(|s, _| s.toggle_wide())));
        }
        Layout::File(Mode::Map) => {
            if s.active_locked() {
                has_section_1 = false;
            } else {
                let help = tip("Fit the map", "map.fit");
                r = r.child(bar_button(p, "map-fit", &FIT, &help, act(|s, tx| s.map_fit(tx))));
            }
        }
        Layout::File(Mode::Board) => {
            if s.active_locked() {
                has_section_1 = false;
            } else {
                r = r.child(bar_button(
                    p,
                    "board-add-column",
                    &PLUS,
                    "Add column",
                    act(|s, tx| s.board_start_add_column(tx)),
                ));
                let lay = s.board_layout();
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
                        if lay.supports_swimlanes() {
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
        Layout::Folder(FolderLayout::Trash) => {
            has_section_1 = !s.trash_entries.is_empty();
            r = super::trash::layout_tools(v, r);
        }
    }

    // 2. Layout switcher (middle section, only when the active target has >= 2 layouts).
    let switcher = layout_switcher(v, layout);
    if has_section_1 {
        r = r.child(topbar_sep(p, "bar-sep"));
    }
    if let Some(sw) = switcher {
        r = r.child(sw).child(topbar_sep(p, "bar-sep-global"));
    }

    // 3. Global all-layout actions (right section: Find, Zen, Outline/Inspector).
    if spec.supports_find {
        if layout.is_file() && s.active_locked() {
            r = r.child(bar_button_disabled(p, "find", &SEARCH, "Unlock note to find"));
        } else if let Some(find_action) = layout.find_action() {
            let find = tip(spec.find_label, find_action);
            r = r.child(bar_toggle(p, "find", &SEARCH, &find, s.reader.find.open, act(|s, tx| s.toggle_find(tx))));
        }
    }
    if spec.supports_zen {
        let help = tip(crate::commands::zen_name(s), if zen && !s.is_canvas_tab() { "app.escape" } else { "app.focus-mode" });
        r = r.child(bar_toggle(p, "focus", &FOCUS, &help, zen, act(|s, tx| s.toggle_focus(tx))));
    }
    if !zen && spec.supports_outline {
        let open = v.right_visible() || v.right_over();
        let name = if open { spec.outline_hide_tip } else { spec.outline_show_tip };
        let outline = tip(name, layout.outline_action());
        r = r.child(bar_toggle(p, "toggle-right", &SIDEBAR_RIGHT, &outline, open, |s: &mut App, tx| s.toggle_right(tx)));
    }
    r
}

/// The width of zen mode's pill in the widest mode (Board on a tagged kanban note):
/// six icon buttons, the unified `Mode | Layout` pill (~160 pt), two hairline dividers,
/// their gaps and its padding.
const PILL_ROOM: f32 = 6.0 * (BUTTON + 4.0) + 160.0 + 2.0 * (1.0 + 4.0) + 8.0;

/// The area that shows one of Zen mode's floating bars. The views reach the window's corners, so
/// a hidden bar takes the pointer only on the strip above them, and its whole area while it shows.
fn zen_zone(s: &App, bar: crate::app::ZenBar, pinned: bool, zone: El) -> El {
    let zone = zone
        .on_hover_change(move |s: &mut App, on, _| s.zen_bars[bar as usize].0 = on)
        .on_focus_within_change(move |s: &mut App, on, _| s.zen_bars[bar as usize].1 = on);
    if pinned || s.zen_bar_shows(bar) { zone } else { zone.pb(0.0).h(space::PX_16).clip_rounded(0.0) }
}

/// Zen mode's corner-aligned floating bar grid:
/// - Top-left corner (`zen-left-zone` -> `zen-left-bar`): floating pill inset `FLOAT_EDGE`
///   (`12 pt`) from the top-left corner holding the exact same breadcrumb + `tabs-menu-btn`
///   open-tabs switcher used in the normal-mode main-area top bar (plus macOS window dots when
///   present).
/// - Top-center (`focus-hint`): quiet word-count / exit-hint pill vertically centered with the
///   corner bars at `FLOAT_EDGE` from the top edge.
/// - Top-right corner (`zen-right-zone` -> `zen-actions`): floating pill inset `FLOAT_EDGE`
///   (`12 pt`) from the top-right corner holding the 3-section view controls.
///
/// Mirrors bottom-right `map-zoom-hud-zone`: no full-width 40 pt normal-mode top bar occupies
/// the top strip, and a bar that is hidden leaves clicks to the content beneath (`zen_zone`).
fn focus_bar(v: V) -> El {
    use crate::app::ZenBar;
    let p = v.p;
    let s = v.s;
    let edge = super::tokens::space::FLOAT_EDGE;
    let bar_h = super::tokens::size::CONTROL_DIALOG;
    let hover = super::tokens::motion::hover_reveal();
    let receded = s.chrome_receded();
    let pill_shown = if receded { 0.0 } else { 1.0 };

    // Top-left floating bar: normal-mode pill tab strip + hidden-tabs rail button.
    let left_pinned = s.renaming.is_some()
        || s.tab_bar.tab_hovered
        || s.tab_bar.rail_hovered
        || s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::OpenTabs));
    let mut left_pill = row()
        .key("zen-left-bar")
        .h(bar_h)
        .gap(space::PX_4)
        .max_w(zen_left_max_w(v))
        .center_y()
        .children((DOTS_W > 0.0).then(|| dots(p)))
        .no_window_drag();
    if v.layout().is_some() {
        left_pill = title_crumb_and_tabs(v, left_pill);
    }
    let left_pill = if left_pinned {
        left_pill.opacity(1.0).instant_changes()
    } else {
        left_pill.group_opacity(0.0, pill_shown).group_focus_within("zen-left-zone")
    };
    let left_zone = row()
        .key("zen-left-zone")
        .pin(Some(0.0), Some(0.0), None, None)
        .pt(edge)
        .pl(edge)
        .pr(20.0)
        .pb(20.0)
        .preserve_focus_on_press(true)
        .hover_group()
        .hover_motion(hover, hover)
        .child(left_pill);
    let left_zone = zen_zone(s, ZenBar::Left, left_pinned, left_zone);

    // Top-right floating bar: 3-section view controls (`zen-actions`).
    let right_pinned = s.menu().is_some_and(|m| {
        matches!(
            m.of,
            crate::layer::MenuOf::BoardTags
                | crate::layer::MenuOf::AttachmentFilter
                | crate::layer::MenuOf::AttachmentSort
        )
    }) || s.layer_is(Kind::Layouts);
    let right_pill_base = actions(
        v,
        super::components::toolbar_surface(
            row()
                .key("zen-actions")
                .h(bar_h)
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
        .no_window_drag(),
    );
    let right_pill = if right_pinned {
        right_pill_base.opacity(1.0).instant_changes()
    } else {
        right_pill_base.group_opacity(0.0, pill_shown).group_focus_within("zen-right-zone")
    };
    let right_zone = row()
        .key("zen-right-zone")
        .pin(None, Some(0.0), Some(0.0), None)
        .pt(edge)
        .pr(edge + v.trailing)
        .pl(20.0)
        .pb(20.0)
        .preserve_focus_on_press(true)
        .hover_group_shared("zen-top-right")
        .hover_motion(hover, hover)
        .child(right_pill);
    let right_zone = zen_zone(s, ZenBar::Right, right_pinned, right_zone);

    // Top-center word count / exit hint pill aligned with the top corner bars.
    let show_words = v.layout().is_some_and(|l| l.spec().zen_word_count);
    let wc = s.word_count().words;
    let count = format!("{} {}", super::editor::group(wc), if wc == 1 { "word" } else { "words" });
    let right_room = PILL_ROOM + edge + v.trailing + 16.0;
    let left_room = zen_left_max_w(v) + edge + 16.0;
    let leave = if s.is_canvas_tab() {
        let key = s
            .keymap
            .chords("app.focus-mode")
            .first()
            .map(|c| crate::keymap::label_of(c))
            .unwrap_or_else(|| crate::keymap::label_of("Ctrl+."));
        format!("{key} to leave zen mode")
    } else {
        "Esc to leave zen mode".to_string()
    };
    let full = if show_words { format!("{count} · {leave}") } else { leave };
    let fallback = if show_words { count } else { String::new() };
    let full_w = rune::text::measure(&full, &[], sans(12.0, 400.0), None).0;
    let words = if full_w <= v.vw - 2.0 * right_room.max(left_room) || full_w <= v.vw - left_room - right_room {
        full
    } else {
        fallback
    };
    let hint = (!words.is_empty()).then(|| {
        let text_w = rune::text::measure(&words, &[], sans(12.0, 400.0), None).0;
        let pill_w = text_w + 2.0 * super::tokens::space::PX_12 + 2.0;
        // Omit the centered hint when even the fallback pill would collide with the corner pills.
        let right_min = if matches!(s.mode, Mode::Preview | Mode::Map | Mode::Board) && !s.active_locked() { PILL_ROOM } else { 256.0 };
        let left_min = edge + 176.0 + 12.0;
        let right_edge = v.vw - (edge + v.trailing + right_min + 8.0);
        let pill_left = (v.vw - pill_w) * 0.5;
        let pill_right = (v.vw + pill_w) * 0.5;
        if pill_left < left_min || pill_right > right_edge {
            return None;
        }
        let zone_px = 16.0;
        let zone_w = pill_w + 2.0 * zone_px;
        let zone_x = ((v.vw - zone_w) * 0.5).max(0.0);
        let pill = super::components::toolbar_surface(
            row()
                .key("focus-hint-pill")
                .h(super::tokens::size::CONTROL_BAR)
                .px(super::tokens::space::PX_12)
                .center_y()
                .radius(super::tokens::radius::PILL),
            p,
            1.0,
        )
        .inert()
        .child(label(words, sans(12.0, 400.0), p.mute))
        .group_opacity(0.0, pill_shown);
        Some(
            zen_zone(s, ZenBar::Hint, false, row()
                .key("focus-hint")
                .pin(Some(zone_x), Some(0.0), None, None)
                .w(zone_w)
                .pt(edge + (bar_h - super::tokens::size::CONTROL_BAR) * 0.5)
                .pb(12.0)
                .justify_center()
                .hover_group_shared("zen-top-right")
                .hover_motion(hover, hover)
                .child(pill)),
        )
    }).flatten();

    el().key("titlebar")
        .modal_exempt(matches!(v.s.layer().map(|l| l.kind()), Some(crate::layer::Kind::Drawer(_))))
        .w_full()
        .h(0.0)
        .paint_order(37)
        .children(hint)
        .child(left_zone)
        .child(right_zone)
}
