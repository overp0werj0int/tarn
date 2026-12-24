//! The elevated Open tabs card's rows on the flat sidebar surface (`p.side`). Active tabs show
//! their section count (and outline toggle) plus folder path when nested/duplicated; inactive root
//! tabs without duplicate names collapse to a calm single-line row to save space. Tabs sit inside
//! the clipped 12 pt card separated by 1 pt internal hairlines, auto-capped at 4 visible tabs
//! with smooth scrolling for additional tabs.

use std::collections::HashMap;

use rune::{Anim, Color, Cursor, El, Key, KeyEvent, Live, Mods, Phase, PointerButton, Spring, Tx, col, icon, row, text};

use super::super::V;
use super::super::lists;
use super::super::styles::nav;
use super::super::icons::{CANVAS, CHEVRON_DOWN, CLOSE, IMAGE};
use super::super::components::{Highlight, IconButton, IconButtonSize, active_bar, name_tip, note_status_icons};
use super::super::tokens::{Elevation, Zone, border};
use super::ICON;
use super::parts::{COL, GAP, ICON_IN, OUT_TEXT, RADIUS, ROW_TEXT, TAB_TITLE_LH, TWO_ROWS_H, caption_style};
use super::tree::last_part;
use crate::app::{App, Shelved};
use crate::md;
use crate::roles::Roles;
use crate::sidebar::Reorder;

/// Single-line tab row height (`32 pt` on Linear's 4 pt grid).
pub(super) const SINGLE_TAB_H: f32 = 32.0;
/// Two-line tab row height (active tab with sections, or subfolder/duplicate-name tab).
const TAB_H: f32 = TWO_ROWS_H;
/// The spring the tabs a lifted tab passes step aside on.
const STEP: Spring = Spring::new(0.18, 0.0);
/// An outline entry's height: its 11.5 pt line and the room above and below it (SB-08, SB-30).
const ENTRY_H: f32 = 24.0;
/// The outline's guide line, in from the card's inner edge: on the icon axis, under the tree's
/// first guide line.
const GUIDE_X: f32 = super::sections::CARD_PX + ICON / 2.0 - ICON_IN - 0.5;
/// An entry's edge in from the guide line and its text padding: its text starts in the name column.
const ENTRY_IN: f32 = COL - (ICON / 2.0 - ICON_IN + 0.5) - ENTRY_PAD;
const ENTRY_PAD: f32 = 5.0;
/// Vertical padding around the inline outline block inside the elevated card.
const OUTLINE_PY: f32 = 4.0;

/// The active note's H1 headings, in order: the outline under its tab (SB-17, SB-27). Setext
/// headings and headings in code blocks are left out, as the outline panel leaves them out. A
/// locked note has none (SB-133). Uses the cached heading index (`LIVEPACE`).
pub(super) fn sections(v: V) -> std::rc::Rc<Vec<md::Heading>> {
    v.s.headings_cached().1
}

/// "N sections", shown ONLY for the active/selected tab; nothing for a note with no H1 (SB-17).
fn count_text(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 section".into()),
        n => Some(format!("{n} sections")),
    }
}

/// Symmetric horizontal gap on each side of the caption's middle dot `·`.
const DOT_GAP: f32 = 4.0;

/// How many tabs the shelf has.
pub(super) fn count(v: V) -> usize {
    v.s.shelf().len()
}

/// Base filename of a shelved tab for duplicate detection.
fn tab_base(t: &Shelved) -> String {
    match t {
        Shelved::Tab(p) => md::base(p).to_lowercase(),
        Shelved::Canvas(p) => crate::canvas::canvas_name(p).to_lowercase(),
        Shelved::Attachments => "attachments".to_string(),
        Shelved::File(f) => f
            .file_name()
            .map_or_else(String::new, |n| md::base(&n.to_string_lossy()).to_lowercase()),
    }
}

/// Counts how many open tabs share each lowercased base filename so duplicate names always show
/// their disambiguating folder caption.
fn base_counts(shelf: &[Shelved]) -> HashMap<String, usize> {
    let mut m = HashMap::new();
    for t in shelf {
        *m.entry(tab_base(t)).or_default() += 1;
    }
    m
}

/// Whether `t` needs a folder caption line (lives in a subfolder, is a standalone file in Note
/// mode, or shares a base filename with another open tab).
fn needs_folder_caption(t: &Shelved, dup_counts: &HashMap<String, usize>) -> bool {
    let dup = dup_counts.get(&tab_base(t)).copied().unwrap_or(0) > 1;
    match t {
        Shelved::Tab(p) => !md::dir(p).is_empty() || dup,
        Shelved::Canvas(_) | Shelved::Attachments => false,
        Shelved::File(_) => true,
    }
}

/// Exact rendered height of tab `t`.
fn tab_row_h(t: &Shelved, on: bool, active_sections: usize, dup_counts: &HashMap<String, usize>) -> f32 {
    let show_sec = on && active_sections > 0;
    let show_dir = needs_folder_caption(t, dup_counts);
    if show_sec || show_dir { TAB_H } else { SINGLE_TAB_H }
}

/// Height of the first tab row (minimum card body height).
pub(super) fn first_row_h(v: V) -> f32 {
    let shelf = v.s.shelf();
    let Some(first) = shelf.first() else { return SINGLE_TAB_H };
    let on = v.s.shelved().as_ref() == Some(first);
    let secs = if on { sections(v).len() } else { 0 };
    let dups = base_counts(&shelf);
    tab_row_h(first, on, secs, &dups)
}

/// Height of up to `max_tabs` open tabs (plus the active tab's expanded outline if open).
/// When more than `max_tabs` tabs are open, the card stays capped at `max_tabs` and scrolls,
/// keeping a steady viewport height even when the active tab lies past slot `max_tabs`.
pub(super) fn fit_capped(v: V, max_tabs: usize) -> f32 {
    let shelf = v.s.shelf();
    let on = v.s.shelved();
    let heads = sections(v);
    let out = is_out(v, heads.len());
    let dups = base_counts(&shelf);
    let mut total = 0.0;
    let mut active_in_head = false;
    let mut has_single_in_head = false;
    for t in shelf.iter().take(max_tabs) {
        let active = on.as_ref() == Some(t);
        if active {
            active_in_head = true;
        }
        let h = tab_row_h(t, active, if active { heads.len() } else { 0 }, &dups);
        if h == SINGLE_TAB_H {
            has_single_in_head = true;
        }
        total += h;
    }
    let shown = shelf.len().min(max_tabs);
    total += shown.saturating_sub(1) as f32 * GAP;
    if shelf.len() > max_tabs && !active_in_head && has_single_in_head && !heads.is_empty() {
        total += TAB_H - SINGLE_TAB_H;
    }
    if out {
        total += outline_h(heads.len());
    }
    total
}

/// The height an outline of `n` entries adds under its tab inside the card.
fn outline_h(n: usize) -> f32 {
    2.0 * OUTLINE_PY + n as f32 * ENTRY_H + n.saturating_sub(1) as f32 * GAP
}

/// Whether the active tab's outline, of `n` entries, is out (SB-26, SB-27).
fn is_out(v: V, n: usize) -> bool {
    n > 0 && v.s.outline_out.is_some() && v.s.outline_out == v.s.shelved()
}

/// The shelf's tabs inside the elevated Variant A card: hairline-divided rows, one Tab stop that
/// enters at the active tab, with its outline nested beneath it while expanded (SB-82).
pub(super) fn rows(v: V, folded: bool) -> El {
    let s = v.s;
    let shelf = s.shelf();
    let on = s.shelved();
    let dups = base_counts(&shelf);
    // A drag the shelf's tabs changed under is let go of (`App::reorder`).
    let drag = s.reorder.filter(|r| !folded && r.len() == shelf.len());
    let heads = sections(v);
    let out = is_out(v, heads.len());
    let at = shelf.iter().position(|t| on.as_ref() == Some(t));
    let mut list = lists::list(
        col()
            .key("open-notes")
            .w_full()
            .padding(super::super::tokens::space::PAD_CARD_COMPACT)
            .gap(GAP),
        "list",
    );
    let visible_len = if folded { 1 } else { shelf.len() };
    let mut shown_idx = 0usize;
    for (i, t) in shelf.iter().enumerate() {
        if folded && on.as_ref() != Some(t) {
            continue;
        }
        let active = on.as_ref() == Some(t);
        let is_last = shown_idx + 1 >= visible_len;
        shown_idx += 1;
        let show_dir = needs_folder_caption(t, &dups);
        let row_h = tab_row_h(t, active, if active { heads.len() } else { 0 }, &dups);
        let has_divider = !is_last && !(active && out);
        let tab = tab(v, t, active, if active { heads.len() } else { 0 }, active && out, show_dir, row_h, has_divider)
            .position_in_set(i + 1, shelf.len());
        // A tab under the outline moves up by it when a lift folds it (SB-22).
        let lead = if out && at.is_some_and(|a| i > a) { outline_h(heads.len()) } else { 0.0 };
        list = list.child(if folded { tab } else { reorder(v, tab, i, shelf.len(), drag, lead, row_h) });
        if active && out {
            list = list.child(outline(v, t, &heads, !is_last));
        }
    }
    list
}

/// A tab row inside the elevated Variant A card: full-bleed inside the clipped 12 pt card with a
/// 1 pt internal hairline divider below non-last rows. Shows section count ONLY for the active tab
/// and hides redundant root folder captions on inactive tabs to save space.
#[allow(clippy::too_many_arguments)]
fn tab(v: V, t: &Shelved, on: bool, sections: usize, out: bool, show_dir: bool, row_h: f32, has_divider: bool) -> El {
    let s = v.s;
    let c = Roles::panel(v.p);
    let (title, folder, tip) = match t {
        Shelved::Tab(p) => {
            let dir = md::dir(p);
            let folder = if dir.is_empty() { s.vault.as_ref().map_or_else(String::new, |v| v.name.clone()) } else { dir.to_string() };
            (md::base(p).to_string(), folder, p.clone())
        }
        Shelved::Canvas(p) => (
            crate::canvas::canvas_name(p).to_string(),
            crate::canvas::CANVASES_DIR.to_string(),
            p.clone(),
        ),
        Shelved::Attachments => (
            crate::attachments::ATTACHMENTS_TAB.to_string(),
            s.vault.as_ref().map_or_else(String::new, |v| v.name.clone()),
            crate::attachments::ATTACHMENTS_TAB.to_string(),
        ),
        Shelved::File(f) => {
            let name = f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let folder = f.parent().map_or_else(String::new, crate::store::tilde);
            (md::base(&name).to_string(), folder, crate::store::tilde(f))
        }
    };
    let small = caption_style();
    let close_t = t.clone();
    let close = IconButton::new(v.p, "x", &CLOSE, "Close tab")
        .size(IconButtonSize::Sm)
        .zone(Zone::Panel)
        .inner_radius()
        .tint(if on { c.dim } else { c.faint }, c.text)
        .group_opacity(0.0, 1.0)
        .on_press_pointer(move |s: &mut App, tx| close_tab(s, &close_t, tx));
    let lock_state = match t {
        Shelved::Tab(p) if s.is_locked(p) => Some((p.clone(), s.note_unlocked(p))),
        Shelved::File(_) if on => s.active.as_deref().filter(|a| s.is_locked(a)).map(|a| (a.to_string(), s.note_unlocked(a))),
        _ => None,
    };
    let conflict_path = match t {
        Shelved::Tab(p) if md::conflict_origin(p).is_some() => Some(p.clone()),
        Shelved::File(_) if on => s.active.as_deref().filter(|a| md::conflict_origin(a).is_some()).map(str::to_string),
        _ => None,
    };
    let title_text = text(title.clone()).font(nav(ROW_TEXT, on).lh(TAB_TITLE_LH)).color(if on { c.text } else { c.dim }).truncate().help_when_truncated(name_tip(&tip));
    let status_path = conflict_path.as_deref().or_else(|| lock_state.as_ref().map(|(p, _)| p.as_str()));
    let title_el = if matches!(t, Shelved::Attachments) {
        row()
            .w_full()
            .gap(6.0)
            .center_y()
            .child(icon(&IMAGE, 13.0).color(if on { c.text } else { c.dim }))
            .child(title_text.shrink().min_w(0.0))
    } else if matches!(t, Shelved::Canvas(_)) {
        row()
            .w_full()
            .gap(6.0)
            .center_y()
            .child(icon(&CANVAS, 13.0).color(if on { c.text } else { c.dim }))
            .child(title_text.shrink().min_w(0.0))
    } else if let Some(sp) = status_path {
        row()
            .w_full()
            .gap(4.0)
            .center_y()
            .child(title_text.shrink().min_w(0.0))
            .children(note_status_icons(v.p, "tab", sp, conflict_path.is_some(), lock_state.as_ref().map(|(_, u)| *u)))
    } else {
        title_text.w_full()
    };
    let chev_id = match t {
        Shelved::Tab(p) | Shelved::Canvas(p) => p.clone(),
        Shelved::Attachments => "attachments".to_string(),
        Shelved::File(f) => f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
    };
    let show_sec = on && sections > 0;
    let has_caption = show_dir || show_sec;
    let names = if has_caption {
        let mut cap = row().key("caption").shrink().min_w(0.0).center_y();
        if show_dir {
            let folder_el = text(folder.clone()).font(small).color(c.faint).truncate_head().shrink().min_w(last_part(&folder, small)).help_when_truncated(folder);
            cap = cap.child(folder_el);
        }
        if let Some(n) = show_sec.then(|| count_text(sections)).flatten() {
            let tip_text = if out { "Collapse outline" } else { "Expand outline" };
            let turn = if out { 0.0 } else { -std::f32::consts::FRAC_PI_2 };
            let mut sec = row().key("sections").gap(DOT_GAP).center_y();
            if show_dir {
                sec = sec.ml(DOT_GAP).child(text("·").key("sections-dot").font(small).color(c.faint));
            }
            sec = sec
                .child(text(n).key("sections-count").font(small).color(c.faint))
                .child(
                    icon(&CHEVRON_DOWN, 10.0)
                        .key(format!("tab-chev:{chev_id}"))
                        .color(c.dim)
                        .rotate(turn)
                        .rotate_motion(Spring::new(0.12, 0.0))
                        .label(tip_text)
                        .help(tip_text),
                );
            cap = cap.child(sec);
        }
        col().grow(1.0).shrink().min_w(0.0).gap(1.5).child(title_el).child(row().w_full().child(cap))
    } else {
        col().grow(1.0).shrink().min_w(0.0).child(title_el)
    };

    let mut el = row()
        .key(t.key())
        .w_full()
        .h(row_h)
        .pl(super::super::tokens::space::PX_8)
        .pr(super::super::tokens::space::PX_4)
        .gap(4.0)
        .center_y()
        .radius(RADIUS)
        .hover_group()
        .role("listitem")
        .checked(on)
        .label(title)
        .pointer_buttons([PointerButton::Primary, PointerButton::Middle])
        .child(names);
    if has_divider {
        el = el.border_sides([0.0, 0.0, border::HAIRLINE, 0.0], c.hairline_soft).border_layout();
    }
    if sections > 0 {
        el = el.expanded(out);
    }
    el = if on {
        el.fill(Highlight::active_fill(v.p)).child(active_bar("active-tab-bar", v.p.acc, 8.0))
    } else {
        el
    };
    let (key_t, press_t, menu_t) = (t.clone(), t.clone(), t.clone());
    let el = lists::item(el, v.p, on, move |s: &mut App, tx| {
        if tx.button() == PointerButton::Middle {
            close_tab(s, &press_t, tx);
            return;
        }
        // The release of a drag that lifted the tab is no click (SB-21).
        if std::mem::take(&mut s.dropped) && !tx.by_keys() {
            return;
        }
        // On the active tab a click, Enter or Space folds its outline, and the keyboard stays
        // (SB-26, SB-83), including inside a narrow overlay sidebar drawer when the note has
        // sections to expand. When there are no sections, activating the active tab in a narrow
        // drawer closes the drawer and returns to the note.
        if s.shelved().as_ref() == Some(&press_t) {
            if sections > 0 {
                fold(s, &press_t, !out, tx);
                return;
            }
            if s.drawer() == Some(crate::app::Drawer::Sidebar) {
                s.close_drawer(tx);
                s.keys_to_note(tx);
            }
            return;
        }
        match &press_t {
            Shelved::Tab(p) => s.open_file(p, None, tx),
            Shelved::Canvas(p) => s.open_canvas(p, tx),
            Shelved::Attachments => s.open_attachments(tx),
            Shelved::File(f) => {
                s.open_note(f);
            }
        }
        s.close_drawer(tx);
        s.keys_to_note(tx);
    });
    el.on_key(move |s: &mut App, ev: &KeyEvent, tx| tab_key(s, &key_t, sections, ev, tx))
        .on_secondary_press(move |s: &mut App, at, tx| s.open_menu(crate::layer::MenuOf::Tab(menu_t.clone()), (at.x, at.y), tx))
        .child(close)
}

/// Folds the active tab `t`'s outline out, or back. Out, the shelf scrolls to show it, and its
/// tab, should both not fit (SB-24, SB-26).
fn fold(s: &mut App, t: &Shelved, out: bool, tx: &mut Tx) {
    s.outline_out = out.then(|| t.clone());
    // Settle shelf/handle/vault layout immediately so tabs below the outline land at their exact
    // bounds without lagging under the vault or drifting under a subsequent drag lift (SB-22).
    tx.instant();
    if out {
        tx.scroll_into_view_in("shelf-scroll", "toc");
        tx.scroll_into_view_in("shelf-scroll", t.key());
    }
}

/// The active tab `t`'s outline nested cleanly inside the elevated card, separated from any
/// following tab row by a 1 pt hairline when `has_divider` is true.
fn outline(v: V, t: &Shelved, heads: &[md::Heading], has_divider: bool) -> El {
    let s = v.s;
    let c = Roles::panel(v.p);
    let mut map = s.reader.map.borrow_mut();
    let live = map.reading || map.writing;
    let cur = if live {
        if map.reading {
            let blocks = s.doc();
            map.shelf.heads = heads
                .iter()
                .enumerate()
                .filter_map(|(n, h)| {
                    let k = blocks.blocks.partition_point(|b| b.lines.start < h.line);
                    blocks.blocks.get(k).is_some_and(|b| b.lines.start == h.line).then_some((k, Some(n)))
                })
                .collect();
        } else {
            map.shelf.heads = heads.iter().enumerate().map(|(n, h)| (h.line, Some(n))).collect();
        }
        map.shelf.first_row = None;
        let cur = if map.writing && map.source_from_caret {
            let doc = s.active_text();
            let caret = s.active.as_ref().and_then(|a| s.edits.get(a)).map_or(0, |e| e.focus.min(doc.len()));
            let line = md::line_col(doc, caret).0;
            crate::reader::PageMap::head_row_line(&map.shelf, line)
        } else {
            map.head_row(&map.shelf, s.reader.scroll.get())
        };
        map.shelf.marked = cur;
        cur
    } else if crate::ui::mapping(s) || crate::ui::boarding(s) {
        // On the map and board the H1 holding the selected item is marked (MAP-067, BRD-030).
        s.map_heading_line(1).and_then(|l| heads.iter().position(|h| h.line == l))
    } else {
        None
    };
    let mut inner = col().key("toc").ml(GUIDE_X).mr(8.0).gap(GAP).border_sides([0.0, 0.0, 0.0, 1.0], c.guide).border_layout();
    for (n, h) in heads.iter().enumerate() {
        let on = cur == Some(n);
        let ink = |on: bool| if on { c.accent_text } else { c.faint };
        let tick_col = |on: bool| if on { v.p.acc } else { Color::TRANSPARENT };
        let mut name = text(h.text.clone()).key(format!("shelf-h:{n}")).font(nav(OUT_TEXT, on)).color(ink(on)).truncate().shrink().min_w(0.0).help_when_truncated(h.text.clone());
        let mut tick = active_bar(format!("toc-tick:{n}"), tick_col(on), 5.0)
            .pin(Some(-ENTRY_IN - 1.5), Some(5.0), None, Some(5.0));
        if live {
            // Both text ink and the 2 pt left tick follow Preview/Writer scroll live with zero view runs.
            let mark = crate::reader::Mark {
                on: [tick_col(true), ink(true)],
                off: [tick_col(false), ink(false)],
                fill: Live::new(tick_col(on)),
                ink: Live::new(ink(on)),
            };
            name = name.live_text_color(&mark.ink);
            tick = tick.live_fill(&mark.fill);
            map.shelf.marks.push(mark);
        }
        inner = inner.child(entry(v, t, n, h, name, tick));
    }
    let mut wrap = col().w_full().py(OUTLINE_PY).child(inner);
    if has_divider {
        wrap = wrap.border_sides([0.0, 0.0, 1.0, 0.0], c.hairline_soft);
    }
    wrap
}

/// Entry `n` of tab `t`'s outline, for heading `h`, its text `name`.
fn entry(v: V, t: &Shelved, n: usize, h: &md::Heading, name: El, tick: El) -> El {
    let line = h.line;
    let row_el = row()
        .key(format!("toc:{n}"))
        .h(ENTRY_H)
        .ml(ENTRY_IN)
        .px(ENTRY_PAD)
        .center_y()
        .radius(RADIUS)
        .role("listitem")
        .label(h.text.clone())
        .child(tick);
    let tab = t.key();
    lists::item(row_el, v.p, false, move |s: &mut App, tx| {
        s.jump(line, tx);
        if s.drawer() == Some(crate::app::Drawer::Sidebar) || tx.by_keys() {
            s.close_drawer(tx);
            s.keys_to_note(tx);
        }
    })
    .on_key(move |_: &mut App, ev: &KeyEvent, tx| {
        if ev.key != Key::Left || ev.mods != Mods::default() {
            return false;
        }
        tx.focus(tab.clone(), true);
        true
    })
    .child(name)
}

/// Closes `t` by its button or a middle click. The note shown goes with its editor, so a
/// keyboard that was in it goes to the note shown now (SB-20); a keyboard elsewhere stays.
fn close_tab(s: &mut App, t: &Shelved, tx: &mut rune::Tx) {
    let in_note = s.shelved().as_ref() == Some(t) && tx.focused().is_some_and(|k| crate::focus::stop(k).is_none());
    s.close_shelved(t);
    if in_note {
        s.keys_to_note(tx);
    }
}

/// A focused tab's own keys: on the active tab, with `sections` to list, Right folds its
/// outline out and Left folds it back, and on another they do nothing (SB-84); Alt+Up and
/// Alt+Down move it a place and the keyboard stays on it (SB-85); Delete and Backspace close it
/// (SB-86).
fn tab_key(s: &mut App, t: &Shelved, sections: usize, ev: &KeyEvent, tx: &mut rune::Tx) -> bool {
    let alt = Mods { alt: true, ..Mods::default() };
    match (&ev.key, ev.mods) {
        (Key::Right | Key::Left, m) if m == Mods::default() => {
            let out = ev.key == Key::Right;
            if sections > 0 && s.shelved().as_ref() == Some(t) && (s.outline_out.as_ref() == Some(t)) != out {
                fold(s, t, out, tx);
            }
            true
        }
        (Key::Up | Key::Down, m) if m == alt => {
            let shelf = s.shelf();
            if let Some(i) = shelf.iter().position(|x| x == t) {
                let to = if ev.key == Key::Up { i.checked_sub(1) } else { Some(i + 1).filter(|&n| n < shelf.len()) };
                if let Some(to) = to {
                    s.move_shelved(i, to);
                }
            }
            true
        }
        (Key::Delete | Key::Backspace, m) if m == Mods::default() => {
            s.close_focused_tab(t, tx);
            true
        }
        _ => false,
    }
}

/// A tab the pointer can drag to a new place, `i` of `len` (SB-21).
fn reorder(v: V, el: El, i: usize, len: usize, drag: Option<Reorder>, lead: f32, pitch: f32) -> El {
    let el = match drag {
        Some(r) if r.lifted() == Some(i) => {
            // Opaque over `v.p.side` (matching the elevated card's surface).
            let fill = if v.s.shelved().is_some_and(|t| v.s.shelf().get(i) == Some(&t)) {
                Highlight::active_hover_fill(v.p)
            } else {
                Highlight::active_fill(v.p)
            };
            Elevation::Popup
                .apply(
                    el.raise()
                        .offset(0.0, r.shift(i))
                        .offset_motion(Anim::INSTANT)
                        .fill(crate::roles::mix(v.p.side, Color { a: 1.0, ..fill }, fill.a))
                        .cursor(Cursor::Grabbing),
                    v.p,
                    1.0,
                )
        }
        Some(r) => el.offset(0.0, r.shift(i)).offset_motion(STEP),
        None => el,
    };
    el.on_drag(move |s: &mut App, d: &mut rune::Drag, tx| {
        if d.cancelled() {
            s.dropped = s.reorder.take().is_some_and(|r| r.lifted().is_some());
            return;
        }
        match d.phase {
            Phase::Down => {
                s.dropped = false;
                s.reorder = Some(Reorder::press(i, len, pitch));
            }
            Phase::Move => {
                if let Some(r) = &mut s.reorder {
                    let held = r.lifted().is_none();
                    r.drag(d.dy);
                    if r.lifted().is_some() {
                        if held && s.outline_out.take().is_some() {
                            r.lead(lead);
                        }
                        tx.animated();
                    }
                }
            }
            Phase::Up => {
                let r = s.reorder.take();
                s.dropped = r.is_some_and(|r| r.lifted().is_some());
                if s.dropped {
                    tx.instant();
                }
                if let Some((from, to)) = r.and_then(Reorder::end) {
                    s.move_shelved(from, to);
                }
            }
        }
    })
}
