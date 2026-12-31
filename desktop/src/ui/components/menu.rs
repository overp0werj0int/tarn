//! Unified popup menu (`menu_list`), menu items (standard `menuitem`, radio `menuitemradio`,
//! checkbox `menuitemcheckbox`, and trigger-aligned submenus), picker headers, and inline
//! confirmation popovers (`P-MOT-02`).
//!
//! Promoted from `ui/menu.rs` into `components/` so every context menu, quick-move picker, and
//! dropdown selector (including Command Palette's mode picker) shares one implementation with
//! `popup_frame`, `Highlight::menu`, `30 pt` `MENU_ROW` height, reserved `16 pt` trailing
//! indicator slots, trigger-aligned submenus (`y_sub = y_trigger - pad`) with `ArrowRight`/`Left`
//! and hover-intent triangle grace, `vh - 32` vertical scroll cap with native `El::scroll_fade`,
//! and `1..9` digit shortcuts.

use std::borrow::Cow;

use rune::{Color, Cursor, El, Icon, Key, KeyEvent, Mods, Tx, col, el, icon, row};

use super::{Button, Highlight, kbd, kbd_measure_w, label, popup_frame, popup_max_h, popup_scroll};
use crate::app::App;
use crate::theme::Pal;
use crate::ui::V;
use crate::ui::icons::{CHECK, CHEVRON_RIGHT};
use crate::ui::panel;
use crate::ui::styles::{self, nav};
use crate::ui::tokens::{Zone, motion, radius, size, space, state};

/// Menu panel inner padding (`8 pt` — equal X/Y corner clearance at all 4 corners so `6 pt`
/// rounded menu rows cleanly clear the `12 pt` outer `radius::DIALOG` corner).
pub const MENU_PAD: f32 = space::PAD_CARD_COMPACT;
/// Menu row horizontal padding (`8 pt` on both sides so leading icon/dot and trailing keycap sit
/// `MENU_PAD + MENU_ROW_PX = 16 pt` from the popup border).
pub const MENU_ROW_PX: f32 = space::PX_8;
/// Menu leading icon box (`14 pt`).
pub const MENU_ICON: f32 = 14.0;
/// Fixed trailing checkmark slot width (`16 pt`) reserved on checkable/radio menus so toggling
/// a checkmark never shifts text or keycaps horizontally (`P-MOT-02`).
pub const MENU_TRAILING_SLOT: f32 = space::PX_16;
/// Trailing submenu chevron slot width (`12 pt`, matching `KBD_GHOST_SIDE`) so submenu expansion
/// chevrons align to the exact same right edge and center column as the rightmost ghost keycap.
pub const MENU_CHEVRON_SLOT: f32 = super::kbd::KBD_GHOST_SIDE;
/// Horizontal separation between a parent menu and an attached child submenu (`2 pt`).
pub const MENU_SUB_GAP: f32 = space::PX_2;
/// Menu horizontal divider height (`8 pt` on 4 pt grid, holding a centered `0.5 pt` hairline).
pub const MENU_SEP_H: f32 = space::PX_8;

/// Selection indicator kind for checkable or radio menu rows (`P-MOT-02`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCheck {
    /// Exclusive radio option (`role="menuitemradio"`, trailing `CHECK` in fixed `16 pt` slot).
    Radio(bool),
    /// Exclusive radio option indicated by raised row fill and accented icon without a trailing
    /// checkmark or reserved trailing slot (e.g. unified display mode switcher).
    Active(bool),
    /// Toggleable checkbox option (`role="menuitemcheckbox"`, trailing `CHECK` in fixed `16 pt` slot).
    Checkbox(bool),
}

impl MenuCheck {
    pub const fn is_checked(self) -> bool {
        match self {
            MenuCheck::Radio(on) | MenuCheck::Active(on) | MenuCheck::Checkbox(on) => on,
        }
    }

    pub const fn shows_check(self) -> bool {
        matches!(self, MenuCheck::Radio(_) | MenuCheck::Checkbox(_))
    }

    pub const fn role(self) -> &'static str {
        match self {
            MenuCheck::Radio(_) | MenuCheck::Active(_) => "menuitemradio",
            MenuCheck::Checkbox(_) => "menuitemcheckbox",
        }
    }
}

/// Child submenu specification attached to a parent [`MenuItem`] trigger row (`P-MOT-02`).
pub struct MenuSubmenu {
    pub key: String,
    pub min_w: f32,
    pub entries: Vec<MenuEntry>,
}

/// Menu entry: either an action/radio/checkbox/submenu row or a horizontal hairline separator.
pub enum MenuEntry {
    Row(MenuItem),
    Sep,
}

/// Callback invoked when a menu item is chosen.
pub type MenuAction = Box<dyn Fn(&mut App, &mut Tx)>;

/// One row of a popup menu (`menuitem`, `menuitemradio`, `menuitemcheckbox`, or submenu trigger).
pub struct MenuItem {
    pub key: Option<&'static str>,
    pub dyn_key: Option<String>,
    pub icon: &'static Icon,
    /// Optional 3 × 12 branch-colour bar rendered in place of `icon`.
    pub dot: Option<Color>,
    pub label: Cow<'static, str>,
    /// Optional compact `<kbd>` shortcut badge (single digits `1..9` also bind keyboard selection).
    pub keys: Option<String>,
    /// Optional radio/checkbox state; reserves the `16 pt` trailing indicator slot on every row.
    pub check: Option<MenuCheck>,
    /// Optional trigger-aligned child submenu (`y_sub = y_trigger - MENU_PAD`).
    pub submenu: Option<MenuSubmenu>,
    pub enabled: bool,
    pub destructive: bool,
    /// When true, clicking invokes `run` directly instead of wrapping in `App::pick` (for nested
    /// dropdowns inside a parent modal such as Palette mode picker).
    pub direct: bool,
    pub run: MenuAction,
}

pub fn menu_item(
    icon: &'static Icon,
    label: impl Into<Cow<'static, str>>,
    run: MenuAction,
) -> MenuItem {
    MenuItem {
        key: None,
        dyn_key: None,
        icon,
        dot: None,
        label: label.into(),
        keys: None,
        check: None,
        submenu: None,
        enabled: true,
        destructive: false,
        direct: false,
        run,
    }
}

pub fn menu_row(it: MenuItem) -> MenuEntry {
    MenuEntry::Row(it)
}

/// Appends a separator only after a row, so hidden optional sections never leave double hairlines.
pub fn push_menu_sep(entries: &mut Vec<MenuEntry>) {
    if matches!(entries.last(), Some(MenuEntry::Row(_))) {
        entries.push(MenuEntry::Sep);
    }
}

/// Horizontal 0.5 pt hairline menu separator inside an 8 pt slot, inset to padding with edge fade.
pub fn menu_sep(p: &Pal) -> El {
    super::divider::Divider::horizontal(p).sm().slot(MENU_SEP_H).el()
}

/// Shared uppercase caption header + hairline divider for lightweight quick-picker popups.
pub fn picker_head(title: &str, p: &Pal) -> (Option<El>, f32) {
    let head_h = (14.0 + space::PX_4 + space::PX_4 + MENU_SEP_H).ceil();
    let head = Some(
        col()
            .w_full()
            .child(styles::caption(title, true, p).pt(space::PX_4).px(space::PX_8).pb(space::PX_4))
            .child(menu_sep(p)),
    );
    (head, head_h)
}

/// Clamps a menu's top-left corner inside the window with an 8 pt edge margin.
pub fn menu_pos(vw: f32, vh: f32, at: (f32, f32), w: f32, h: f32) -> (f32, f32) {
    let x = at.0.min(vw - w - space::PX_8).max(space::PX_8);
    let y = at.1.min(vh - h - space::PX_8).max(space::PX_8);
    (x, y)
}

/// Places a trigger-aligned child submenu beside `parent_rect` so its first item aligns
/// horizontally with `trigger_rect` (`y_sub = y_trigger - MENU_PAD`), flipping left when near
/// the right viewport edge and clamping inside `(vw, vh)` (`P-MOT-02`).
pub fn submenu_pos(
    vw: f32,
    vh: f32,
    parent_rect: [f32; 4],
    trigger_rect: [f32; 4],
    sub_w: f32,
    sub_h: f32,
) -> (f32, f32) {
    let [px, _, pw, _] = parent_rect;
    let right_x = px + pw + MENU_SUB_GAP;
    let left_x = px - MENU_SUB_GAP - sub_w;
    let x = if right_x + sub_w <= vw - space::PX_8 {
        right_x
    } else if left_x >= space::PX_8 {
        left_x
    } else {
        right_x.min(vw - sub_w - space::PX_8).max(space::PX_8)
    };
    let max_h = popup_max_h(vh);
    let y = if sub_h >= max_h - 0.5 {
        space::PX_16
    } else {
        let ideal_y = trigger_rect[1] - MENU_PAD;
        ideal_y.min(vh - sub_h - space::PX_8).max(space::PX_8)
    };
    (x, y)
}

fn trim_entries(mut entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    while matches!(entries.last(), Some(MenuEntry::Sep)) {
        entries.pop();
    }
    entries
}

struct MeasuredMenu {
    w: f32,
    natural_h: f32,
    h: f32,
    overflows: bool,
    reserve_check_col: bool,
    any_submenu: bool,
}

fn measure_menu(v: V, min_w: f32, head_h: f32, entries: &[MenuEntry]) -> MeasuredMenu {
    let lbl_style = nav(styles::scale::CONTROL, false);
    // Only reserve a dedicated trailing check column across all rows when a row carries BOTH a
    // keycap shortcut and a check indicator (e.g. `MenuOf::Edit`'s `Paragraph focus`). Otherwise
    // keycaps, chevrons, and checkmarks share the exact same right edge without inflating width.
    let reserve_check_col = entries.iter().any(|e| {
        matches!(e, MenuEntry::Row(it) if it.keys.is_some() && it.check.is_some_and(MenuCheck::shows_check))
    });
    let any_submenu = entries.iter().any(|e| matches!(e, MenuEntry::Row(it) if it.submenu.is_some()));

    let row_need = |it: &MenuItem| -> f32 {
        let lbl_w = rune::text::measure(it.label.as_ref(), &[], lbl_style, None).0;
        let kbd_w = it.keys.as_deref().map_or(0.0, |k| space::GAP_SECTION + kbd_measure_w(k));
        let show_check_slot = reserve_check_col || it.check.is_some_and(MenuCheck::shows_check);
        let trailing_w = if show_check_slot {
            space::GAP_CONTROL + MENU_TRAILING_SLOT
        } else if it.submenu.is_some() {
            space::GAP_CONTROL + MENU_CHEVRON_SLOT
        } else {
            0.0
        };
        2.0 * MENU_PAD + 2.0 * MENU_ROW_PX + MENU_ICON + space::GAP_CONTROL + lbl_w + kbd_w + trailing_w + 4.0
    };
    let w = entries
        .iter()
        .filter_map(|e| match e {
            MenuEntry::Row(it) => Some(row_need(it)),
            MenuEntry::Sep => None,
        })
        .fold(min_w, f32::max)
        .min((v.vw - space::PX_16).max(min_w))
        .ceil();

    let n_rows = entries.iter().filter(|e| matches!(e, MenuEntry::Row(_))).count();
    let n_seps = entries.len() - n_rows;
    let gaps = entries.len().saturating_sub(1) as f32 * space::GAP_MICRO;
    let head_gap = if head_h > 0.0 && !entries.is_empty() { space::GAP_MICRO } else { 0.0 };
    let natural_h = (2.0 * MENU_PAD + head_h + head_gap + size::MENU_ROW * n_rows as f32 + MENU_SEP_H * n_seps as f32 + gaps).ceil();
    let max_h = popup_max_h(v.vh);
    let overflows = natural_h > max_h;
    let h = natural_h.min(max_h);
    MeasuredMenu { w, natural_h, h, overflows, reserve_check_col, any_submenu }
}

type DigitRun = (char, bool, std::rc::Rc<dyn Fn(&mut App, &mut Tx)>);

struct BuiltMenuRows {
    col: El,
    digit_runs: Vec<DigitRun>,
    open_submenu_spec: Option<(String, [f32; 4], MenuSubmenu, motion::InputSource)>,
}

#[allow(clippy::too_many_arguments)]
fn build_menu_rows(
    v: V,
    entries: Vec<MenuEntry>,
    reserve_check_col: bool,
    any_submenu: bool,
    is_submenu: bool,
    panel_x: f32,
    panel_w: f32,
    start_y: f32,
    active_sub: Option<&crate::layer::OpenSubmenu>,
) -> BuiltMenuRows {
    let p = v.p;
    let lbl_style = nav(styles::scale::CONTROL, false);
    let icon_rest = Zone::Chrome.icon_rest(p);
    let err_ink = styles::error_ink(p);

    let mut items_col = col().w_full().gap(space::GAP_MICRO);
    let mut item_idx = 0usize;
    let mut digit_runs: Vec<DigitRun> = Vec::new();
    let mut open_submenu_spec: Option<(String, [f32; 4], MenuSubmenu, motion::InputSource)> = None;
    let mut cur_y = start_y;

    for entry in entries {
        match entry {
            MenuEntry::Sep => {
                items_col = items_col.child(menu_sep(p));
                cur_y += MENU_SEP_H + space::GAP_MICRO;
            }
            MenuEntry::Row(it) => {
                let idx = item_idx;
                item_idx += 1;
                let row_y = cur_y;
                cur_y += size::MENU_ROW + space::GAP_MICRO;

                let is_checked = it.check.is_some_and(MenuCheck::is_checked);
                let has_sub = it.submenu.is_some();
                let row_key = it.dyn_key.or_else(|| it.key.map(str::to_string)).unwrap_or_else(|| format!("tm-{idx}"));
                let is_active_trigger = has_sub && active_sub.is_some_and(|s| s.trigger_key == row_key);

                let text_ink = if it.destructive { err_ink } else { p.ink };
                let ic_ink = if it.destructive {
                    err_ink
                } else if is_checked {
                    p.acc
                } else {
                    icon_rest
                };

                let lead = if let Some(col) = it.dot {
                    row()
                        .size(MENU_ICON, MENU_ICON)
                        .center_y()
                        .justify_start()
                        .child(el().size(3.0, 12.0).radius(1.5).fill(col))
                } else {
                    icon(it.icon, MENU_ICON).color(ic_ink)
                };

                let mut r = menu_row_frame(row_key.clone(), it.label.as_ref())
                    .child(lead)
                    .child(label(it.label.as_ref(), lbl_style, text_ink).key(format!("lbl:{row_key}")).grow(1.0).min_w(0.0).truncate());

                if let Some(chk) = it.check {
                    r = r.role(chk.role()).checked(chk.is_checked());
                    if matches!(chk, MenuCheck::Radio(true) | MenuCheck::Active(true)) {
                        r = r.fill(Highlight::active_fill(p)).focus_selected(true);
                    }
                } else {
                    r = r.role("menuitem");
                }
                if is_active_trigger {
                    r = r.fill(Highlight::active_fill(p));
                }

                let digit_key = it
                    .keys
                    .as_deref()
                    .and_then(|k| (k.len() == 1).then(|| k.chars().next()).flatten())
                    .filter(|ch| ch.is_ascii_digit() && *ch != '0');
                if let Some(k) = it.keys {
                    r = r.child(el().ml(space::GAP_CONTROL).child(kbd(p, k)));
                }

                let show_check_slot = reserve_check_col || it.check.is_some_and(MenuCheck::shows_check);
                if show_check_slot || has_sub {
                    let slot_w = if show_check_slot { MENU_TRAILING_SLOT } else { MENU_CHEVRON_SLOT };
                    let mut slot = row()
                        .key(format!("slot:{row_key}"))
                        .size(slot_w, MENU_TRAILING_SLOT)
                        .center();
                    if it.check.is_some_and(|c| c.shows_check() && c.is_checked()) {
                        slot = slot.child(icon(&CHECK, 13.0).color(p.acc));
                    } else if has_sub {
                        slot = slot.child(icon(&CHEVRON_RIGHT, 12.0).color(icon_rest));
                    }
                    r = r.child(slot);
                }

                let fallback_rect = [panel_x + MENU_PAD, row_y, (panel_w - 2.0 * MENU_PAD).max(1.0), size::MENU_ROW];
                if let Some(sub) = it.submenu {
                    let sub_key = sub.key.clone();
                    if is_active_trigger && let Some(open) = active_sub {
                        let live_rect = v
                            .s
                            .menu()
                            .and_then(|menu| menu.row_rects.get(&row_key).copied())
                            .unwrap_or(open.trigger_rect);
                        open_submenu_spec = Some((row_key.clone(), live_rect, sub, open.opened_by));
                    }
                    r = r.expanded(is_active_trigger);
                    if it.enabled {
                        let layout_key = row_key.clone();
                        let hover_key = row_key.clone();
                        let press_key = row_key.clone();
                        let press_sub_key = sub_key.clone();
                        let key_trigger = row_key.clone();
                        let key_sub = sub_key.clone();
                        r = Highlight::menu(p).apply(
                            r.cursor(Cursor::Pointer)
                                .focusable(true)
                                .on_layout_tx(move |s: &mut App, rect, tx| s.menu_record_row_rect(&layout_key, rect, tx))
                                .on_hover_change(move |s: &mut App, inside, tx| {
                                    if inside {
                                        s.menu_hover_row(&hover_key, Some(fallback_rect), tx);
                                    } else {
                                        tx.live_only();
                                    }
                                })
                                .on_press(move |s: &mut App, tx: &mut Tx| {
                                    let src = motion::InputSource::from_tx(tx);
                                    s.open_submenu(press_key.clone(), fallback_rect, &press_sub_key, src, tx);
                                })
                                .on_key(move |s: &mut App, ev: &KeyEvent, tx| {
                                    let activate = ev.mods == Mods::default()
                                        && matches!(ev.key, Key::Right | Key::Enter)
                                        || (ev.mods == Mods::default() && matches!(&ev.key, Key::Text(t) if t == " "));
                                    if activate {
                                        s.open_submenu(key_trigger.clone(), fallback_rect, &key_sub, motion::InputSource::Keyboard, tx);
                                        return true;
                                    }
                                    false
                                }),
                        );
                    } else {
                        r = r.opacity(state::DISABLED_CONTENT).disabled(true);
                    }
                } else if it.enabled {
                    let direct = it.direct;
                    let run = std::rc::Rc::new(it.run);
                    if let Some(ch) = digit_key {
                        digit_runs.push((ch, direct, run.clone()));
                    }
                    let on_enter = run.clone();
                    let mut interactive = r
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            if direct {
                                run(s, tx);
                            } else {
                                s.pick(&*run, tx);
                            }
                        })
                        .on_key(move |s: &mut App, ev: &KeyEvent, tx| {
                            if ev.key == Key::Enter && ev.mods == Mods::default() && tx.focus_visible() {
                                if direct {
                                    on_enter(s, tx);
                                } else {
                                    s.pick(&*on_enter, tx);
                                }
                                return true;
                            }
                            false
                        });
                    if !is_submenu && any_submenu {
                        let hover_key = row_key.clone();
                        interactive = interactive
                            .on_hover_change(move |s: &mut App, inside, tx| {
                                if inside {
                                    s.menu_hover_row(&hover_key, None, tx);
                                } else {
                                    tx.live_only();
                                }
                            })
                            .on_focus_change(|s: &mut App, focused, tx| {
                                if focused && tx.by_keys() && s.menu().is_some_and(|menu| menu.submenu.is_some()) {
                                    s.close_submenu(false, motion::InputSource::Keyboard, tx);
                                } else {
                                    tx.live_only();
                                }
                            });
                    }
                    r = Highlight::menu(p).apply(interactive);
                } else {
                    r = r.opacity(state::DISABLED_CONTENT).disabled(true);
                }
                items_col = items_col.child(r);
            }
        }
    }

    BuiltMenuRows { col: items_col, digit_runs, open_submenu_spec }
}

/// Measures the natural width of a `popup_frame` wrapping [`menu_rows`] (`MENU_PAD` padding,
/// icon, label, optional shortcut keycaps, and optional trailing slot).
pub fn menu_rows_width(v: V, min_w: f32, entries: &[MenuEntry]) -> f32 {
    measure_menu(v, min_w, 0.0, entries).w
}

/// Renders an embedded vertical `role("menu").focus_group()` section of canonical menu rows
/// (`MENU_ROW` height, `Highlight::menu`, `MenuCheck::Radio`/`Active`/`Checkbox`, accent leading
/// icons, `kbd` shortcuts, and optional `16 pt` `MENU_TRAILING_SLOT` checkmarks).
pub fn menu_rows(v: V, key: &str, entries: Vec<MenuEntry>) -> El {
    let entries = trim_entries(entries);
    let reserve_check_col = entries.iter().any(|e| {
        matches!(e, MenuEntry::Row(it) if it.keys.is_some() && it.check.is_some_and(MenuCheck::shows_check))
    });
    let built = build_menu_rows(v, entries, reserve_check_col, false, false, 0.0, 0.0, 0.0, None);
    let mut section = built.col.key(key).role("menu").focus_group();
    if !built.digit_runs.is_empty() {
        let digit_runs = built.digit_runs;
        section = section.on_key(move |s: &mut App, ev: &KeyEvent, tx| {
            if ev.mods == Mods::default()
                && let Key::Text(ch) = &ev.key
                && let Some(c) = ch.chars().next()
                && ch.len() == 1
                && let Some((_, direct, run)) = digit_runs.iter().find(|(d, _, _)| *d == c)
            {
                if *direct {
                    run(s, tx);
                } else {
                    s.pick(&**run, tx);
                }
                return true;
            }
            false
        });
    }
    section
}

/// Canonical popup menu row shell (`30 pt` height, `8 pt` horizontal padding, `8 pt` gap, `6 pt`
/// corner radius) shared by [`menu_list`] and structured menus such as Open Tabs.
pub fn menu_row_frame(key: impl Into<String>, label_text: &str) -> El {
    row()
        .key(key.into())
        .w_full()
        .h(size::MENU_ROW)
        .px(MENU_ROW_PX)
        .gap(space::GAP_CONTROL)
        .center_y()
        .radius(radius::CONTROL)
        .role("menuitem")
        .label(label_text)
}

/// Built canonical popup menu surface returned by [`menu_surface`].
pub struct MenuSurface {
    pub el: El,
    pub origin: (f32, f32),
    pub h: f32,
}

/// Shared popup menu frame, placement, and `vh - 32` scroll cap used by both [`menu_list`] and
/// structured menus (such as Open Tabs) so outer `MENU_PAD` (`8 pt`), corner radius, and scroll
/// clamping always flow through one code path.
#[allow(clippy::too_many_arguments)]
pub fn menu_surface(
    v: V,
    key: &str,
    at: Option<(f32, f32)>,
    w: f32,
    head: Option<El>,
    head_h: f32,
    body_h: f32,
    body: El,
    decorate_body: impl FnOnce(El) -> El,
) -> MenuSurface {
    let head_gap = if head_h > 0.0 && body_h > 0.0 { space::GAP_MICRO } else { 0.0 };
    let natural_h = (2.0 * MENU_PAD + head_h + head_gap + body_h).ceil();
    let max_h = popup_max_h(v.vh);
    let overflows = natural_h > max_h;
    let h = natural_h.min(max_h);
    let placed = at.map(|pos| {
        if overflows {
            (pos.0.min(v.vw - w - space::PX_8).max(space::PX_8), space::PX_16)
        } else {
            menu_pos(v.vw, v.vh, pos, w, h)
        }
    });
    let origin = placed.unwrap_or((0.0, 0.0));
    let scroll_max_h = (max_h - 2.0 * MENU_PAD - head_h - head_gap).max(size::MENU_ROW);
    let body = if overflows { popup_scroll(format!("{key}-scroll"), scroll_max_h, body) } else { body };
    let body = decorate_body(body);

    let mut panel_el = popup_frame(col(), v.p)
        .key(key)
        .w(w)
        .padding(MENU_PAD)
        .gap(space::GAP_MICRO)
        .radius(radius::DIALOG)
        .role("menu")
        .focus_group()
        .children(head)
        .child(body);

    if overflows {
        panel_el = panel_el.max_h(max_h);
    }
    if let (Some((x, y)), Some(at)) = (placed, at) {
        let from = motion::anchor_in(at, [x, y, w, h]);
        panel_el = motion::popup(v.s.menu_opened_by(), from).on(panel_el.absolute(x, y));
    }

    MenuSurface { el: panel_el, origin, h }
}

/// Renders the unified popup menu surface (`popup_frame`, `role("menu").focus_group()`,
/// `Highlight::menu`, `MENU_ROW` rows, fixed `16 pt` trailing check/submenu slots, trigger-aligned
/// submenus, `vh - 32` scroll cap with native `El::scroll_fade`, and `1..9` digit shortcuts).
/// When `at` is `Some((x, y))`, positions absolutely clamped inside `(v.vw, v.vh)`; when `None`,
/// returns an unpositioned popup for the caller to pin (such as Palette's mode picker).
#[allow(clippy::too_many_arguments)]
pub fn menu_list(
    v: V,
    key: &str,
    at: Option<(f32, f32)>,
    min_w: f32,
    head: Option<El>,
    head_h: f32,
    entries: Vec<MenuEntry>,
) -> El {
    render_menu_surface(v, key, at, min_w, head, head_h, entries, false)
}

#[allow(clippy::too_many_arguments)]
fn render_menu_surface(
    v: V,
    key: &str,
    at: Option<(f32, f32)>,
    min_w: f32,
    head: Option<El>,
    head_h: f32,
    entries: Vec<MenuEntry>,
    is_submenu: bool,
) -> El {
    let entries = trim_entries(entries);
    let m = measure_menu(v, min_w, head_h, &entries);

    let placed = at.map(|pos| {
        if m.overflows {
            (pos.0.min(v.vw - m.w - space::PX_8).max(space::PX_8), space::PX_16)
        } else {
            menu_pos(v.vw, v.vh, pos, m.w, m.h)
        }
    });
    let (panel_x, panel_y) = placed.unwrap_or((0.0, 0.0));
    let active_sub = (!is_submenu).then(|| v.s.menu().and_then(|menu| menu.submenu.clone())).flatten();

    let head_gap = if head_h > 0.0 { space::GAP_MICRO } else { 0.0 };
    let start_y = panel_y + MENU_PAD + head_h + head_gap;
    let built = build_menu_rows(
        v,
        entries,
        m.reserve_check_col,
        m.any_submenu,
        is_submenu,
        panel_x,
        m.w,
        start_y,
        active_sub.as_ref(),
    );
    let items_col = built.col;
    let digit_runs = built.digit_runs;
    let open_submenu_spec = built.open_submenu_spec;

    let body_h = (m.natural_h - 2.0 * MENU_PAD - head_h - head_gap).max(0.0);
    let surface = menu_surface(v, key, at, m.w, head, head_h, body_h, items_col, |body| {
        if !is_submenu && m.any_submenu {
            body.on_pointer_move_local(|s: &mut App, ev, tx| s.menu_pointer_move(ev.window_x, ev.window_y, tx))
        } else {
            body
        }
    });
    let mut panel_el = surface.el;

    if !is_submenu && m.any_submenu {
        panel_el = panel_el.on_layout_tx(|s: &mut App, rect, tx| s.menu_record_parent_rect(rect, tx));
        if v.s.menu().is_some_and(|menu| menu.sub_instant_exit) {
            panel_el = motion::drop_at_once(panel_el);
        }
    }

    if let Some((_, trigger_rect, sub, sub_source)) = open_submenu_spec {
        let sub_trimmed = trim_entries(sub.entries);
        let sub_m = measure_menu(v, sub.min_w, 0.0, &sub_trimmed);
        let live_parent = v
            .s
            .menu()
            .map(|menu| menu.parent_rect)
            .filter(|r| r[2] > 0.0)
            .unwrap_or([panel_x, panel_y, m.w, m.h]);
        let (sub_x, sub_y) = submenu_pos(v.vw, v.vh, live_parent, trigger_rect, sub_m.w, sub_m.h);
        let sub_el = render_menu_surface(v, &sub.key, None, sub.min_w, None, 0.0, sub_trimmed, true)
            .absolute(sub_x - live_parent[0], sub_y - live_parent[1])
            .paint_order(2)
            .on_layout_tx(|s: &mut App, rect, tx| s.menu_record_sub_rect(rect, tx))
            .on_hover_change(|s: &mut App, inside, tx| s.menu_submenu_hover(inside, tx));
        // It grows out of the row that opened it, whichever side it fell on.
        let row_edge = if sub_x < live_parent[0] { trigger_rect[0] } else { trigger_rect[0] + trigger_rect[2] };
        let from = motion::anchor_in((row_edge, trigger_rect[1] + trigger_rect[3] / 2.0), [sub_x, sub_y, sub_m.w, sub_m.h]);
        panel_el = panel_el.child(motion::popup(sub_source, from).on(sub_el));
    }

    if is_submenu || !digit_runs.is_empty() {
        panel_el = panel_el.on_key(move |s: &mut App, ev: &KeyEvent, tx| {
            if is_submenu && ev.key == Key::Left && ev.mods == Mods::default() {
                s.close_submenu(true, motion::InputSource::Keyboard, tx);
                return true;
            }
            if ev.mods == Mods::default()
                && let Key::Text(ch) = &ev.key
                && let Some(c) = ch.chars().next()
                && ch.len() == 1
                && let Some((_, direct, run)) = digit_runs.iter().find(|(d, _, _)| *d == c)
            {
                if *direct {
                    run(s, tx);
                } else {
                    s.pick(&**run, tx);
                }
                return true;
            }
            false
        });
    }

    let _ = m.natural_h;
    panel_el
}

/// Inline confirmation alertdialog popover (`popup_frame`, `role("alertdialog")`) with Cancel and
/// Destructive actions.
#[allow(clippy::too_many_arguments)]
pub fn confirm_popover(
    v: V,
    key: &str,
    at: (f32, f32),
    msg: String,
    cancel_key: &'static str,
    confirm_key: &'static str,
    confirm_label: &'static str,
    on_confirm: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let p = v.p;
    let w = 268.0;
    let h = 112.0;
    let (x, y) = menu_pos(v.vw, v.vh, at, w, h);
    popup_frame(col(), p)
        .key(key)
        .absolute(x, y)
        .w(w)
        .padding(space::PAD_CARD_MODAL)
        .gap(space::PX_12)
        .radius(radius::DIALOG)
        .role("alertdialog")
        .label(msg.clone())
        .child(label(msg, nav(panel::BODY, false).lh(18.0), p.ink).wrap())
        .child(
            row()
                .gap(space::GAP_CONTROL)
                .child(el().grow(1.0))
                .child(Button::outline(p, cancel_key, "Cancel").sm().on_press(|s: &mut App, tx| s.close_layer(tx)))
                .child(Button::destructive(p, confirm_key, confirm_label).sm().on_press(on_confirm)),
        )
}
