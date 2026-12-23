//! Sidebar lists: in Folder mode, the optional `PINNED · N` section above the vault tree
//! (open-tab switching lives in the top bar's `tabs-menu-btn` dropdown); in Note mode, the
//! elevated Open tabs card alone (SB-119); and in Zen mode, the floating left-edge Open tabs
//! card (`zen_shelf_card`, `P-ZEN-01`).

use rune::{El, Live, col, el, icon, row, text};

use super::super::V;
use super::super::panel;
use super::super::styles::{INTER_FEATURES_COUNT, medium, nav};
use super::super::tokens::{Elevation, Zone, border, space};
use super::super::icons::note_sort_icon_of;
use super::super::components::{Button, CARD_BORDER, panel_card, panel_scroll, section_header};
use super::parts::{COUNT_TEXT, END_TEXT, GAP, INSET, LABEL_H, RADIUS, ROW_H, ROW_PX, ROW_TEXT, TEXT_X, label_row};
use super::{shelf, tree};
use crate::app::App;
use crate::roles::Roles;

/// Outer top margin above the elevated Open card directly beneath the 40 pt header.
const CARD_MT: f32 = 4.0;
/// The card's padding on each side: its text starts at the rows' text edge.
pub(super) const CARD_PX: f32 = TEXT_X - INSET - CARD_BORDER;
/// Header height inside the elevated Open card ("Open  4 open", `36 pt` on 4 pt grid).
const CARD_HEAD_H: f32 = 36.0;
/// Maximum pinned note rows shown before the `PINNED` section scrolls (`P-SIDE-03`).
const MAX_AUTO_PINNED: usize = 5;
/// The room above the vault's label.
const VAULT_TOP: f32 = 2.0;

/// The elevated card's outer height for inner list content `rows` tall.
fn shelf_h(rows: f32) -> f32 {
    2.0 * CARD_BORDER + CARD_HEAD_H + rows
}

/// The `PINNED · N` section rendered cleanly above the Notes tree when at least one valid pinned
/// note exists (`P-SIDE-03`).
fn pinned_el(v: V) -> Option<El> {
    let pinned = v.s.pinned_notes();
    if pinned.is_empty() {
        return None;
    }
    let head = row()
        .key("label-pinned")
        .h(LABEL_H)
        .mx(INSET)
        .px(ROW_PX)
        .center_y()
        .child(section_header(v.p, &format!("Pinned · {}", pinned.len()), false));
    let list = tree::pinned_list(v, &pinned);
    let body = if pinned.len() > MAX_AUTO_PINNED {
        let cap = MAX_AUTO_PINNED as f32 * ROW_H + (MAX_AUTO_PINNED - 1) as f32 * GAP + panel::RING_ROOM;
        panel_scroll("pinned-scroll", list).max_h(cap)
    } else {
        list
    };
    Some(col().key("pinned-section").w_full().pb(space::PX_8).child(head).child(body))
}

/// Sidebar content lists: in Note mode the Open card takes the room alone (SB-119); in Folder
/// mode the optional `PINNED · N` section sits directly above the vault tree.
pub(super) fn lists(v: V) -> El {
    let s = v.s;
    let out = col().key("lists").w_full().grow(1.0).min_h(0.0);
    if s.note_mode() {
        let n = shelf::count(v);
        return out.child(shelf_el(v, n).grow(1.0).mb(space::PX_8));
    }
    out.children(pinned_el(v)).child(vault_el(v))
}

/// Floating Open tabs card revealed on left-edge hover in Zen mode: reuses the exact elevated
/// Open tabs widget without the full sidebar, vault tree, search bar, or footer, capped at
/// `max_h` (up to one-third of the window height) with smooth scrolling for additional tabs.
pub(super) fn zen_shelf_card(v: V, max_h: f32) -> El {
    let p = v.p;
    let n = shelf::count(v);
    let head = card_header(v, n);
    let rows_h = shelf::fit_capped(v, n.max(1));
    let natural_h = shelf_h(rows_h);
    let h = natural_h.min(max_h).max(shelf_h(shelf::first_row_h(v)).min(max_h));
    let body = col()
        .grow(1.0)
        .child(head)
        .child(panel_scroll("zen-shelf-scroll", shelf::rows(v, false)).grow(1.0));
    panel_card(p, "zen-tabs-card", Elevation::Popup, body)
        .w(super::W - 2.0 * space::PX_8)
        .h(h)
        .on_background_press(|s: &mut App, tx: &mut rune::Tx| s.zen_panel_focus(crate::app::ZenEdge::Left, tx))
}

/// The elevated Open card (Note mode): shares the flat sidebar background (`p.side`), inset `8 pt`
/// on each side with a `12 pt` radius, `1 pt` rim border, and `Elevation::Card` shadow.
fn shelf_el(v: V, n: usize) -> El {
    let p = v.p;
    let head = card_header(v, n);
    let body = col()
        .grow(1.0)
        .child(head)
        .child(panel_scroll("shelf-scroll", shelf::rows(v, false)).grow(1.0));
    panel_card(p, "shelf", Elevation::Card, body)
        .mx(space::PX_8)
        .mt(CARD_MT)
}

/// The card's internal header: sentence-case "Open" + inline quiet count ("4 open") on the left,
/// separated by a 1 pt internal hairline.
fn card_header(v: V, n: usize) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    row()
        .key("label-shelf")
        .w_full()
        .h(CARD_HEAD_H)
        .pl(CARD_PX)
        .pr(END_TEXT - CARD_BORDER)
        .gap(space::PX_8)
        .center_y()
        .border_sides([0.0, 0.0, border::HAIRLINE, 0.0], c.hairline)
        .border_layout()
        .child(text("Open").font(medium(ROW_TEXT)).color(c.text))
        .child(text(format!("{n} open")).font(nav(COUNT_TEXT, false).features(INTER_FEATURES_COUNT)).color(c.faint))
        .child(el().grow(1.0))
}

/// Compact right-aligned sort trigger (`A–Z`, `Modified`, `Created`) on the vault caption row
/// (`P-SIDE-03`). Uses canonical `Button::ghost` and opens `MenuOf::NoteSort` anchored below it.
fn sort_button(v: V) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    let sort = v.s.note_sort;
    let sort_icon = note_sort_icon_of(sort);
    let menu_open = v.s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::NoteSort));
    let sort_rect = Live::new([0.0; 4]);
    let anchor = sort_rect.clone();
    Button::ghost(p, "notes-sort", sort.label())
        .sm()
        .zone(Zone::Panel)
        .leading(icon(sort_icon, 11.0).key(format!("notes-sort-{}", sort_icon.name.to_lowercase())).color(c.faint))
        .expanded(menu_open)
        .aria_label(format!("Sort notes: {}", sort.label()))
        .help(format!("Sort notes: {} (click to change)", sort.label()))
        .focus_stop()
        .keeps_text_selection()
        .on_press(move |s: &mut App, tx| {
            let r = anchor.get();
            let pos = if r[2] > 0.0 && r[3] > 0.0 {
                (r[0], r[1] + r[3] + space::PX_4)
            } else {
                (INSET, 140.0)
            };
            s.toggle_note_sort_menu(pos, tx);
        })
        .px(END_TEXT)
        .gap(space::GAP_TIGHT)
        .radius(RADIUS)
        .tab_index(-1)
        .drawn_rect_into(&sort_rect)
}

/// The vault: its caption row (label + right-aligned sort control) and its tree.
fn vault_el(v: V) -> El {
    let s = v.s;
    // The header's switcher names the folder, so the label names what the tree lists (SB-48).
    // A right-click, the Menu key or Shift+F10 on the label opens the vault's menu (SB-110).
    let mut head = vault_label(v)
        .on_secondary_press(|s: &mut App, at, tx| s.open_menu(crate::layer::MenuOf::Folder, (at.x, at.y), tx));
    // A note dragged onto the label, or the tree's empty space, goes to the root, which the
    // label stands for: it wears the drop target's mark, as a folder's row does (SB-116).
    if s.dragging.as_ref().is_some_and(|d| d.active && d.target.as_deref() == Some("")) {
        head = head.fill(v.p.soft).border(1.0, v.p.acc.alpha(0.45));
    }
    let head_row = row()
        .key("vault-head")
        .w_full()
        .px(INSET)
        .gap(space::GAP_TIGHT)
        .center_y()
        .child(head.grow(1.0).shrink().min_w(0.0))
        .child(sort_button(v));
    col()
        .key("vault")
        .w_full()
        .pt(VAULT_TOP)
        .grow(1.0)
        .min_h(0.0)
        .child(head_row)
        .child(super::scroll("side-scroll", tree::tree(v)))
}

/// The vault section's label: "Notes" in small capitals (SB-05).
fn vault_label(v: V) -> El {
    label_row(v.p, "label-vault", None, "Notes", String::new(), false)
}
