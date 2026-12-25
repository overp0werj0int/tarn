//! The vault window's top band: window dots, sidebar toggle, the note's name and view toggles.
//! The open notes are listed on the sidebar's Open shelf (`sidebar::shelf`).

use rune::{El, Tx, el, row};

use super::V;
use super::components::{IconButton, IconButtonSize, ToggleKind};
use super::icons::{
    CIRCLE_DASHED, CODE, COPY, DOTS_THREE, EYE, FIT, FOCUS, FONT, KANBAN, LAYOUT_COLUMNS, LAYOUT_PREVIEW_DEFAULT,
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

/// Shared left-side breadcrumb + open-tabs dropdown trigger used verbatim by both the normal-mode
/// main-area top bar (`bar`) and Zen mode's top-left floating bar (`focus_bar`).
fn title_crumb_and_tabs(v: V, r: El) -> El {
    match v.layout() {
        Some(Layout::File(_)) => r.child(super::editor::crumb(v)).child(tabs_menu_button(v)),
        Some(Layout::Canvas) => r.child(super::canvas::crumb(v)).child(tabs_menu_button(v)),
        Some(Layout::Folder(FolderLayout::Attachments)) => {
            r.child(super::attachments::crumb(v)).child(tabs_menu_button(v))
        }
        None => r,
    }
}

/// Maximum width of Zen mode's top-left floating breadcrumb/tab-switcher bar (`zen-left-bar`).
pub(super) fn zen_left_max_w(v: V) -> f32 {
    let edge = super::tokens::space::FLOAT_EDGE;
    let avail = (v.vw - 2.0 * edge - PILL_ROOM - v.trailing - 24.0).max(160.0);
    (avail * 0.55).clamp(160.0, 380.0)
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
    if !v.left_over() && v.layout().is_some() {
        title = title_crumb_and_tabs(v, title).child(el().grow(1.0));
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

/// The display modes a note can switch between, in menu order: mode, item key, icon and name.
pub(super) const MODES: [(Mode, &str, &rune::Icon, &str); 5] = [
    (Mode::Source, "mode-source", &CODE, "Source"),
    (Mode::Edit, "mode-edit", &PENCIL, "Edit"),
    (Mode::Preview, "mode-preview", &EYE, "Preview"),
    (Mode::Map, "mode-map", &MAP, "Map"),
    (Mode::Board, "mode-board", &KANBAN, "Board"),
];

pub(super) const MODE_MENU_W: f32 = 220.0;

fn mode_meta(m: Mode) -> (&'static rune::Icon, &'static str) {
    MODES
        .iter()
        .find(|&&(mode, ..)| mode == m)
        .map(|&(_, _, glyph, name)| (glyph, name))
        .unwrap_or((&EYE, "Preview"))
}

/// Builds Section 2 (the display mode dropdown button) when the active target supports switching
/// between multiple modes (File layouts: Source, Edit, Preview, Map, and Board on kanban notes).
/// The button's icon reflects the active mode; clicking opens `MenuOf::DisplayMode`.
fn layout_switcher(v: V, layout: Layout) -> Option<El> {
    let p = v.p;
    let s = v.s;
    match layout {
        Layout::File(active_mode) => {
            let (glyph, name) = mode_meta(active_mode);
            let aria = format!("Display mode: {name}");
            if s.active_locked() {
                return Some(
                    IconButton::new(p, "mode-menu-btn", glyph, "Unlock note to switch mode")
                        .size(IconButtonSize::Sm)
                        .aria_label(aria)
                        .disabled(true)
                        .el(),
                );
            }
            let menu_open = s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::DisplayMode));
            let bar_bottom = v.shell_frame().bar_bottom();
            let btn_rect = rune::Live::new([0.0; 4]);
            let anchor = btn_rect.clone();
            Some(
                IconButton::new(p, "mode-menu-btn", glyph, aria.clone())
                    .size(IconButtonSize::Sm)
                    .toggle(ToggleKind::Switch(menu_open))
                    .expanded(menu_open)
                    .aria_label(aria)
                    .focus_stop()
                    .keeps_text_selection()
                    .no_window_drag()
                    .on_press(move |s: &mut App, tx| {
                        let r = anchor.get();
                        let pos = if r[2] > 0.0 && r[3] > 0.0 {
                            (r[0] + r[2] - MODE_MENU_W, r[1] + r[3] + super::tokens::space::PX_4)
                        } else {
                            (s.view_w.get() - MODE_MENU_W - 8.0, bar_bottom + super::tokens::space::PX_4)
                        };
                        s.toggle_mode_menu(pos, tx);
                    })
                    .drawn_rect_into(&btn_rect),
            )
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
    if !zen {
        let open = v.right_visible() || v.right_over();
        let name = if open { spec.outline_hide_tip } else { spec.outline_show_tip };
        let outline = tip(name, layout.outline_action());
        r = r.child(bar_toggle(p, "toggle-right", &SIDEBAR_RIGHT, &outline, open, |s: &mut App, tx| s.toggle_right(tx)));
    }
    r
}

/// The width of zen mode's pill in the widest mode (Board on a tagged kanban note):
/// eight buttons (`actions`), two hairline dividers, their gaps and its padding.
const PILL_ROOM: f32 = 8.0 * (BUTTON + 4.0) + 2.0 * (1.0 + 4.0) + 8.0;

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
/// the top strip, so clicks outside the corner zones reach the content beneath.
fn focus_bar(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let edge = super::tokens::space::FLOAT_EDGE;
    let bar_h = super::tokens::size::CONTROL_DIALOG;
    let hover = super::tokens::motion::hover(super::tokens::motion::zen_spring());
    let receded = s.chrome_receded();
    let pill_shown = if receded { 0.0 } else { 1.0 };

    // Top-left floating bar: normal-mode topbar crumb + `tabs-menu-btn` open-tabs switcher.
    let left_pinned = s.renaming.is_some()
        || s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::OpenTabs));
    let mut left_pill = super::components::toolbar_surface(
        row()
            .key("zen-left-bar")
            .h(bar_h)
            .pl(if DOTS_W > 0.0 { 10.0 } else { 6.0 })
            .pr(4.0)
            .gap(6.0)
            .max_w(zen_left_max_w(v))
            .center_y()
            .radius(super::tokens::radius::FIELD),
        p,
        1.0,
    )
    .children((DOTS_W > 0.0).then(|| dots(p)))
    .no_window_drag();
    if v.layout().is_some() {
        left_pill = title_crumb_and_tabs(v, left_pill);
    }
    let left_pill = if left_pinned {
        left_pill.opacity(1.0)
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

    // Top-right floating bar: 3-section view controls (`zen-actions`).
    let right_pinned = s.menu().is_some_and(|m| {
        matches!(
            m.of,
            crate::layer::MenuOf::DisplayMode
                | crate::layer::MenuOf::BoardTags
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
        right_pill_base.opacity(1.0)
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
        row()
            .key("focus-hint")
            .pin(Some(zone_x), Some(0.0), None, None)
            .w(zone_w)
            .pt(edge + (bar_h - super::tokens::size::CONTROL_BAR) * 0.5)
            .pb(12.0)
            .justify_center()
            .hover_group_shared("zen-top-right")
            .hover_motion(hover, hover)
            .child(pill)
    });

    el().key("titlebar")
        .w_full()
        .h(0.0)
        .paint_order(37)
        .children(hint)
        .child(left_zone)
        .child(right_zone)
}
