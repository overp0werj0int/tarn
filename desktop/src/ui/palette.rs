//! Unified `Ctrl+K` command palette and quick switcher with inline scope pills (`P-PAL-01`)
//! and dynamic group promotion with hidden command synonyms (`P-PAL-02`).

use crate::roles::Roles;
use rune::{Color, Key, KeyEvent, Span, Tx, col, el, icon, rich, row, text, text_input};

use super::V;
use super::components::{Hint, TagBadge, TagTone, kbd, key_hint, label, tag_badge};
use super::icons::{self, LOCK, WARNING};
use super::layer::Card;
use super::styles::{self, nav};
use super::tokens::{Zone, motion, radius, size, space};
use crate::app::{App, PalMode, Palette};
use crate::commands::{self, CmdIcon, PalSection, pal_data};
use crate::keymap::Ctx;

const HEAD_H: f32 = 46.0;
const PILL_H: f32 = 22.0;
const SCOPE_BAR_H: f32 = 34.0;
const SEC_HDR_H: f32 = 22.0;
const SEC_TOP_GAP: f32 = space::PX_4;
const LAYER_BOTTOM: f32 = 20.0;
/// Match regular in-app menus (`ui/menu.rs`): 30 pt row height, 4 pt list padding, 1 pt row gap,
/// 14 pt leading Phosphor icon, and `styles::nav(scale::CONTROL, false)` labels.
const ROW_H: f32 = size::MENU_ROW;
const ROW_GAP: f32 = space::GAP_MICRO;
const LIST_PAD: f32 = space::PX_4;
const MENU_ICON: f32 = 14.0;
/// Cap for dimmed directory prefixes before a note name so the note name keeps most of the row.
const PREFIX_MAX_W: f32 = 180.0;
/// The widest a row's trailing location or subtitle runs.
const SUB_W: f32 = 220.0;

fn cmd_icon(ic: CmdIcon) -> &'static rune::Icon {
    match ic {
        CmdIcon::FilePlus => &icons::FILE_PLUS,
        CmdIcon::FolderPlus => &icons::FOLDER_PLUS,
        CmdIcon::Calendar => &icons::CALENDAR,
        CmdIcon::FileText => &icons::FILE_TEXT,
        CmdIcon::Code => &icons::CODE,
        CmdIcon::Eye => &icons::EYE,
        CmdIcon::Map => &icons::MAP,
        CmdIcon::Kanban => &icons::KANBAN,
        CmdIcon::Search => &icons::SEARCH,
        CmdIcon::Focus => &icons::FOCUS,
        CmdIcon::SidebarLeft => &icons::SIDEBAR_LEFT,
        CmdIcon::SidebarRight => &icons::SIDEBAR_RIGHT,
        CmdIcon::Theme => &icons::LIGHT_BULB,
        CmdIcon::Pencil => &icons::PENCIL,
        CmdIcon::FolderOpen => &icons::FOLDER_OPEN,
        CmdIcon::Folder => &icons::FOLDER,
        CmdIcon::Trash => &icons::TRASH,
        CmdIcon::Close => &icons::CLOSE,
        CmdIcon::Collapse => &icons::CHEVRON_UP,
        CmdIcon::Reset => &icons::RESET,
        CmdIcon::Back => &icons::KEY_LEFT,
        CmdIcon::Forward => &icons::ARROW_RIGHT,
        CmdIcon::Sync => &icons::REDO,
        CmdIcon::Layout => &icons::LAYOUT_RIGHT,
        CmdIcon::Image => &icons::IMAGE,
        CmdIcon::Lock => &icons::LOCK,
        CmdIcon::LockOpen => &icons::LOCK_OPEN,
        CmdIcon::Key => &icons::KEY,
        CmdIcon::Help => &icons::HELP,
        CmdIcon::Settings => &icons::GEAR,
        CmdIcon::Tag => &icons::TAG,
        CmdIcon::Heading => &icons::HEADING,
        CmdIcon::TaskOpen => &icons::CIRCLE_DASHED,
        CmdIcon::TaskDone => &icons::TASK,
        CmdIcon::Plus => &icons::PLUS,
        CmdIcon::Pin => &icons::PIN,
        CmdIcon::Sort => &icons::SORT,
        CmdIcon::Copy => &icons::COPY,
        CmdIcon::Export => &icons::EXTERNAL,
        CmdIcon::Table => &icons::TABLE,
    }
}

/// The unified palette / quick switcher, near the window's top (`super::layer`).
pub(super) fn palette(v: V, pal: &Palette) -> Option<Card> {
    let d = pal_data(v.s, v.dark)?;
    Some(palette_card(v, d, pal))
}

/// Offscreen command palette built inside `Tx::prepare_text` to warm Inter Variable font loading
/// and palette-row text layouts at exact palette width before the first `Ctrl+K` (`COLDPACE`).
pub(super) fn prepare_commands(v: V) -> rune::El {
    let d = commands::pal_data_for(v.s, v.dark, PalMode::All, "", 0, None);
    let pal = Palette {
        mode: PalMode::All,
        q: rune::TextEdit::new(""),
        idx: 0,
        move_path: None,
        slide_dir: 0,
        slide_source: motion::InputSource::Pointer,
        mode_gen: 0,
    };
    let card = palette_card(v, d, &pal);
    col().w_full().items_center().px(20.0).child(card.el)
}

/// A section's caption with its count of matches, or none when its one row is the offer to
/// create a note.
fn section_title(sec: PalSection, count: usize, empty_all: bool) -> String {
    let title = sec.title_for(empty_all).to_uppercase();
    if count == 0 { title } else { format!("{title} · {count}") }
}

fn section_hdr(p: &crate::theme::Pal, sec: PalSection, count: usize, first: bool, empty_all: bool) -> rune::El {
    let ink = styles::caption_ink(p);
    let cap_font = styles::sans(styles::CAPTION, styles::weight::SEMIBOLD)
        .tracking(1.0)
        .features(styles::INTER_FEATURES_TNUM);
    let mut r = row()
        .key(sec.key())
        .w_full()
        .px(space::PX_12)
        .center_y()
        .transition(rune::Transition::none())
        .child(text(section_title(sec, count, empty_all)).font(cap_font).color(ink));
    if first {
        r = r.h(SEC_HDR_H);
    } else {
        r = r.h(SEC_HDR_H + SEC_TOP_GAP).pt(SEC_TOP_GAP);
    }
    r
}

fn palette_card(v: V, d: commands::PalData, pal: &Palette) -> Card {
    let p = v.p;
    let q = &pal.q;
    let inserting = d.mode == PalMode::CanvasInsert;
    let moving = d.mode == PalMode::MoveFolder;
    let single_mode = moving || inserting;
    let input_lbl = match d.mode {
        PalMode::MoveFolder => "Move to folder",
        PalMode::CanvasInsert => "Insert on canvas",
        PalMode::All => "Command palette",
        PalMode::Files => "Quick switcher",
        PalMode::Commands => "Commands",
        PalMode::Headings => "Headings",
        PalMode::Tasks => "Tasks",
        PalMode::Tags => "Tags",
    };
    let input_ph = match d.mode {
        PalMode::MoveFolder => "Choose destination folder…",
        PalMode::CanvasInsert => "Insert a note or attachment…",
        PalMode::All => "Search notes, commands, headings, tasks, #tags…",
        PalMode::Files => "Find a note by name…",
        PalMode::Commands => "Type a command…",
        PalMode::Headings => "Jump to a heading…",
        PalMode::Tasks => "Find a task…",
        PalMode::Tags => "Filter by #tag…",
    };
    let list_lbl = match d.mode {
        PalMode::MoveFolder => "Folders",
        PalMode::CanvasInsert => "Insert",
        PalMode::All => "Results",
        PalMode::Files => "Notes",
        PalMode::Commands => "Commands",
        PalMode::Headings => "Headings",
        PalMode::Tasks => "Tasks",
        PalMode::Tags => "Tags",
    };

    let mut head_builder = super::components::SearchField::header(p, "pal-head")
        .min_h(HEAD_H)
        .clearable(!q.text.is_empty(), "pal-clear", "Clear palette query", |s: &mut App, tx| {
            if let Some(pal) = s.pal_mut() {
                pal.q = rune::TextEdit::new("");
                pal.idx = 0;
            }
            tx.scroll_to_instant("pal-scroll", 0.0, 0.0);
            tx.focus("pal-input", false);
        });
    if moving {
        head_builder = head_builder.leading(tag_badge(p, "move"));
    } else if inserting {
        head_builder = head_builder.leading(tag_badge(p, "insert"));
    }
    let head_input = head_builder.build(
        text_input(q, styles::palette_input())
            .key("pal-input")
            .single_line()
            .py(1.0)
            .grow(1.0)
            .min_w(0.0)
            .color(p.ink)
            .label(input_lbl)
            .hint(input_ph, super::styles::placeholder_ink(p))
            .caret(p.ink, p.sel)
            .on_edit(pal_field)
            .on_input_change(|s: &mut App, tx| {
                if let Some(p) = s.pal_mut() {
                    p.idx = 0;
                }
                tx.scroll_to_instant("pal-scroll", 0.0, 0.0);
            })
            .on_input_key(on_pal_key),
    );

    let scope_strip = (!single_mode).then(|| {
        let mut strip = row()
            .key("pal-scopes")
            .w_full()
            .h(SCOPE_BAR_H)
            .px(space::PX_16)
            .gap(space::PX_6)
            .center_y()
            .border_sides([0.0, 0.0, 1.0, 0.0], p.line)
            .border_layout()
            .role("tablist")
            .label("Palette scope");
        for scope in PalMode::SCOPES {
            let on = d.mode == scope;
            let mut pill = TagBadge::new(p, scope.label())
                .key(scope.pill_key())
                .tone(if on { TagTone::Accent } else { TagTone::Neutral })
                .aria_label(format!("{} scope", scope.label()))
                .on_press("tab", move |s: &mut App, tx| {
                    let source = motion::InputSource::from_tx(tx);
                    if let Some(pal) = s.pal_mut()
                        && pal.mode != scope
                    {
                        let old_i = pal.mode.cycle_index().unwrap_or(0);
                        let new_i = scope.cycle_index().unwrap_or(0);
                        pal.slide_dir = if new_i >= old_i { 1 } else { -1 };
                        pal.slide_source = source;
                        pal.mode = scope;
                        pal.mode_gen = pal.mode_gen.wrapping_add(1);
                        pal.idx = 0;
                    }
                    tx.scroll_to_instant("pal-scroll", 0.0, 0.0);
                    tx.focus("pal-input", false);
                })
                .h(PILL_H)
                .px(space::PX_8)
                .radius(radius::CONTROL)
                .checked(on);
            if !on {
                pill = pill.fill(Color::TRANSPARENT);
            }
            strip = strip.child(pill);
        }
        strip
    });

    let header = col().w_full().child(head_input).children(scope_strip);

    let mut list = col()
        .key("pal-items")
        .w_full()
        .padding(LIST_PAD)
        .gap(ROW_GAP)
        .instant_changes()
        .child_exit(rune::Transition::none())
        .role("listbox")
        .label(list_lbl);
    let roles = Roles::new(p);
    let panel_roles = Roles::panel(p);
    let lbl_style = nav(styles::scale::CONTROL, false);
    let icon_rest = Zone::Chrome.icon_rest(p);
    let err_ink = styles::error_ink(p);
    let show_sections = !single_mode;
    let empty_all = d.mode == PalMode::All && q.text.trim().is_empty();
    let mut cur_sec: Option<PalSection> = None;

    for (i, it) in d.items.iter().enumerate() {
        if show_sections && cur_sec != Some(it.section) {
            let first = cur_sec.is_none();
            let cnt = d.section_count(it.section);
            list = list.child(section_hdr(p, it.section, cnt, first, empty_all));
            cur_sec = Some(it.section);
        }
        let on = i == d.idx;
        let mut t = String::new();
        let mut spans = Vec::new();
        for (seg, hit) in &it.segs {
            let a = t.len();
            t.push_str(seg);
            if *hit {
                spans.push(Span { color: Some(p.acc), weight: Some(styles::weight::SEMIBOLD), ..Span::new(a, t.len()) });
            }
        }
        let action = it.action.clone();
        let mut row_label = if it.prefix.is_empty() { t.clone() } else { format!("{}{}", it.prefix, t) };
        if !it.sub.is_empty() {
            row_label.push_str(" — ");
            if !it.sub_prefix.is_empty() {
                row_label.push_str(&it.sub_prefix);
            }
            row_label.push_str(&it.sub);
        }
        if it.locked {
            row_label.push_str(" (locked)");
        } else if it.unlocked {
            row_label.push_str(" (unlocked)");
        }
        if it.conflict {
            row_label.push_str(" (sync conflict)");
        }
        let text_ink = if it.destructive {
            err_ink
        } else if it.done {
            p.mute
        } else {
            p.ink
        };
        let ic_ink = if it.destructive {
            err_ink
        } else if it.done {
            p.mute
        } else {
            icon_rest
        };
        let lead_icon = icon(cmd_icon(it.icon), MENU_ICON).color(ic_ink);
        let lock_badge = (it.locked || it.unlocked).then(|| {
            let (col, tip) = if it.locked { (p.mute, "Locked note") } else { (p.acc, "Unlocked in this session") };
            icon(&LOCK, 12.0).color(col).label(tip).help(tip)
        });
        let conflict_badge = it.conflict.then(|| {
            icon(&WARNING, 12.0).color(roles.readable_err()).label("Sync conflict copy").help("Sync conflict copy")
        });

        let title_el = if it.prefix.is_empty() {
            rich(t.clone(), spans).font(lbl_style).color(text_ink).truncate().grow(1.0).shrink().min_w(0.0).help_when_truncated(t)
        } else {
            let full_tip = format!("{}{}", it.prefix, t);
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .center_y()
                .child(
                    text(it.prefix.clone())
                        .font(lbl_style)
                        .color(p.mute)
                        .truncate_head()
                        .shrink()
                        .min_w(0.0)
                        .max_w(PREFIX_MAX_W),
                )
                .child(rich(t.clone(), spans).font(lbl_style).color(text_ink).truncate().grow(1.0).shrink().min_w(0.0))
                .help_when_truncated(full_tip)
        };

        let trailing = (!it.sub.is_empty()).then(|| {
            if it.section == PalSection::Commands {
                kbd(p, it.sub.clone()).key("kbd")
            } else if it.section == PalSection::Tags {
                text(it.sub.clone()).font(styles::small().features(styles::INTER_FEATURES_TNUM)).color(p.mute)
            } else if !it.sub_prefix.is_empty() {
                let full_loc = format!("{}{}", it.sub_prefix, it.sub);
                row()
                    .shrink()
                    .min_w(0.0)
                    .max_w(SUB_W)
                    .center_y()
                    .child(
                        text(it.sub_prefix.clone())
                            .font(styles::literal(styles::scale::SMALL))
                            .color(p.mute)
                            .truncate_head()
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(
                        text(it.sub.clone())
                            .font(styles::literal(styles::scale::SMALL))
                            .color(panel_roles.dim)
                            .truncate()
                            .shrink()
                            .min_w(0.0),
                    )
                    .help_when_truncated(full_loc)
            } else {
                let sub_ink = if matches!(it.section, PalSection::Headings | PalSection::Tasks) { panel_roles.dim } else { p.mute };
                text(it.sub.clone())
                    .font(styles::literal(styles::scale::SMALL))
                    .color(sub_ink)
                    .truncate_head()
                    .shrink()
                    .min_w(0.0)
                    .max_w(SUB_W)
                    .help_when_truncated(it.sub.clone())
            }
        });

        list = list.child(
            super::components::Highlight::controlled(p, on)
                .apply(
                    row()
                        .key(format!("pal-{i}"))
                        .h(ROW_H)
                        .w_full()
                        .gap(space::GAP_CONTROL)
                        .px(space::PX_12)
                        .center_y()
                        .radius(radius::CONTROL)
                        .transition(rune::Transition::none())
                        .role("option")
                        .checked(on)
                        .label(row_label),
                )
                .on_hover(move |s: &mut App| {
                    if let Some(p) = s.pal_mut()
                        && p.idx != i
                    {
                        p.idx = i;
                    }
                })
                .on_press(move |s: &mut App, tx: &mut Tx| commands::run(s, action.clone(), tx))
                .child(lead_icon)
                .child(title_el)
                .children(lock_badge)
                .children(conflict_badge)
                .children(trailing),
        );
    }
    if d.items.is_empty() {
        let empty_msg = match d.mode {
            PalMode::Headings => "No matching headings.",
            PalMode::Tasks => "No matching tasks.",
            PalMode::Tags => "No matching tags.",
            _ => "Nothing matches.",
        };
        list = list.child(label(empty_msg, lbl_style, p.mute).py(12.0).px(space::PX_8));
    }

    // Snap the scrollport height to whole rows (accounting for section captions and scope bar)
    // so no row is sliced in half across the bottom edge on open (`PALFOLD`).
    let top = (v.vh * super::components::PICKER_TOP_FRAC).round();
    let head_h = if single_mode { HEAD_H } else { HEAD_H + SCOPE_BAR_H };
    let avail = (v.vh - top - LAYER_BOTTOM - head_h - super::components::PICKER_FOOTER_H).clamp(0.0, 392.0);
    let mut y = LIST_PAD;
    let mut snap_h = 0.0f32;
    let mut first_child = true;
    let mut snap_sec: Option<PalSection> = None;
    let mut all_fit = true;
    for it in &d.items {
        if show_sections && snap_sec != Some(it.section) {
            if !first_child {
                y += ROW_GAP;
            }
            let sh = if snap_sec.is_some() { SEC_HDR_H + SEC_TOP_GAP } else { SEC_HDR_H };
            y += sh;
            first_child = false;
            snap_sec = Some(it.section);
        }
        if !first_child {
            y += ROW_GAP;
        }
        let row_end = y + ROW_H;
        first_child = false;
        if row_end <= avail {
            snap_h = row_end;
            y = row_end;
        } else {
            all_fit = false;
            break;
        }
    }
    let scroll_max_h = if d.items.is_empty() {
        avail
    } else if all_fit {
        (snap_h + LIST_PAD).min(avail)
    } else if snap_h > 0.0 {
        snap_h
    } else {
        avail
    };

    let (enter_t, exit_t) = super::tab_transition_for(pal.slide_dir, pal.slide_source);
    let body = el()
        .key("pal-pane-clip")
        .w_full()
        .clip_soft(0.0)
        .child_exit(exit_t)
        .child(el().key(format!("pal-pane-{}", pal.mode_gen)).w_full().transition(enter_t).child(list));

    // Footer hints: `↑↓ Navigate`, `⏎ Open`, `⌃⏎ New tab`, `⇥ Scope`, plus right-aligned tabular match count.
    let hint = |k: String, what: &str| key_hint(p, k, what, p.mute);
    let km = &v.s.keymap;
    let prev_k = km.label("palette.previous");
    let next_k = km.label("palette.next");
    let nav_k = match (prev_k.as_str(), next_k.as_str()) {
        ("", "") => String::new(),
        (a, "") => a.to_string(),
        ("", b) => b.to_string(),
        (a, b) if a.chars().count() == 1 && b.chars().count() == 1 => format!("{a} {b}"),
        (a, b) => format!("{a}/{b}"),
    };
    let run_k = km.label("palette.run");
    let close_k = km.label("palette.close");
    let mut foot_hints = Vec::new();
    if !nav_k.is_empty() {
        foot_hints.push(hint(nav_k, "Navigate"));
    }
    if !run_k.is_empty() {
        foot_hints.push(hint(
            run_k,
            if moving {
                "Move"
            } else if inserting {
                "Insert"
            } else {
                "Open"
            },
        ));
    }
    if !single_mode {
        foot_hints.push(hint(crate::keymap::label_of("Ctrl+Enter"), "New tab"));
        foot_hints.push(hint("Tab".into(), "Scope"));
    } else if !close_k.is_empty() {
        foot_hints.push(hint(close_k, "Close"));
    }
    let foot_right = (!single_mode && d.total > 0).then(|| {
        label(
            format!("{} {}", d.total, if d.total == 1 { "match" } else { "matches" }),
            styles::small().features(styles::INTER_FEATURES_TNUM),
            p.mute,
        )
        .key("pal-count")
    });

    let dialog_lbl = match d.mode {
        PalMode::MoveFolder => "Move to folder",
        PalMode::CanvasInsert => "Insert on canvas",
        PalMode::All => "Command palette",
        PalMode::Commands => "Commands",
        PalMode::Files => "Quick switcher",
        PalMode::Headings => "Headings",
        PalMode::Tasks => "Tasks",
        PalMode::Tags => "Tags",
    };
    let mut modal = super::components::PickerModal::new(
        p,
        "palette-frame",
        "palette",
        "pal-scroll",
        "pal-foot",
        dialog_lbl,
        header,
        body,
    )
    .max_list_h(scroll_max_h)
    .footer_hints(foot_hints);
    if let Some(r) = foot_right {
        modal = modal.footer_right(r);
    }
    modal.build(v.vh)
}

/// The palette's field, for its edit hook, which can still run in the frame the palette
/// closes; that last edit lands in a scratch field.
fn pal_field(s: &mut App) -> &mut rune::TextEdit {
    if s.pal().is_some() {
        return &mut s.pal_mut().expect("checked above").q;
    }
    s.field("pal-closed", String::new)
}

fn on_pal_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let dark = s.sys_dark.get();
    let dark = s.is_dark(dark);
    let Some(d) = pal_data(s, dark) else { return false };
    let n = d.items.len().max(1);
    // `Tab` / `Shift+Tab` cycles inline scope pills cleanly while keeping focus on the input.
    if ev.key == Key::Tab && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.logo && !matches!(d.mode, PalMode::MoveFolder | PalMode::CanvasInsert) {
        if let Some(p) = s.pal_mut() {
            let dir = if ev.mods.shift { -1 } else { 1 };
            p.mode = p.mode.cycle(dir);
            p.slide_dir = dir;
            p.slide_source = motion::InputSource::Keyboard;
            p.mode_gen = p.mode_gen.wrapping_add(1);
            p.idx = 0;
        }
        tx.scroll_to_instant("pal-scroll", 0.0, 0.0);
        return true;
    }
    // `Ctrl+Enter` opens the selected result in a new tab (or opens tag search in the sidebar).
    if ev.key == Key::Enter && ev.mods.cmd && !ev.mods.alt && !ev.mods.shift && !ev.mods.logo {
        if let Some(it) = d.items.into_iter().nth(d.idx) {
            commands::run_new_tab(s, it.action, tx);
        }
        return true;
    }
    for a in s.keymap.lookup(Ctx::Palette, ev) {
        match a.id {
            "palette.next" => {
                if let Some(p) = s.pal_mut() {
                    p.idx = (d.idx + 1) % n;
                    tx.scroll_into_view(format!("pal-{}", p.idx));
                }
                return true;
            }
            "palette.previous" => {
                if let Some(p) = s.pal_mut() {
                    p.idx = (d.idx + n - 1) % n;
                    tx.scroll_into_view(format!("pal-{}", p.idx));
                }
                return true;
            }
            "palette.run" => {
                if let Some(it) = d.items.into_iter().nth(d.idx) {
                    commands::run(s, it.action, tx);
                }
                return true;
            }
            "palette.close" => {
                // IX-03: Esc clears a non-empty filter first; the next Esc closes the palette.
                if let Some(p) = s.pal_mut()
                    && !p.q.text.is_empty()
                {
                    p.q = rune::TextEdit::new("");
                    p.idx = 0;
                    tx.scroll_to_instant("pal-scroll", 0.0, 0.0);
                    return true;
                }
                s.dismiss(tx);
                return true;
            }
            _ => {}
        }
    }
    // Esc with Shift/Ctrl/Alt still dismisses when palette.close is bound to Esc (MODESC2).
    if matches!(ev.key, Key::Escape) && !ev.mods.logo && s.keymap.chords("palette.close").contains(&"Esc") {
        if let Some(p) = s.pal_mut()
            && !p.q.text.is_empty()
        {
            p.q = rune::TextEdit::new("");
            p.idx = 0;
            tx.scroll_to_instant("pal-scroll", 0.0, 0.0);
            return true;
        }
        s.dismiss(tx);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_dispatches_via_keymap_and_respects_modifiers() {
        let dir = std::env::temp_dir().join(format!("tarn-pal-km-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Alpha.md"), "# Alpha\n").unwrap();
        std::fs::write(dir.join("Beta.md"), "# Beta\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(dir.clone(), tx);
            s.keymap.set("palette.next", vec!["Ctrl+N".into()]);
            s.open_palette(PalMode::Files, tx);
        });
        assert_eq!(rt.state.pal().unwrap().idx, 0);

        // Shift+Down must NOT advance when palette.next is rebound to Ctrl+N (nor on default Down).
        rt.update(|s, tx| {
            let shift_down = KeyEvent { key: Key::Down, mods: rune::Mods { shift: true, ..rune::Mods::default() } };
            assert!(!on_pal_key(s, &shift_down, tx));
        });
        assert_eq!(rt.state.pal().unwrap().idx, 0);

        // Custom Ctrl+N binding advances selection!
        rt.update(|s, tx| {
            let ctrl_n = KeyEvent { key: Key::Command('n'), mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..rune::Mods::default() } };
            assert!(on_pal_key(s, &ctrl_n, tx));
        });
        assert_eq!(rt.state.pal().unwrap().idx, 1);

        // IX-03: Esc clears a non-empty query first, then closes the palette on the next Esc.
        rt.update(|s, _| {
            if let Some(p) = s.pal_mut() {
                p.q = rune::TextEdit::new("al");
            }
        });
        let esc = KeyEvent { key: Key::Escape, mods: rune::Mods::default() };
        rt.update(|s, tx| assert!(on_pal_key(s, &esc, tx)));
        assert!(rt.state.pal().is_some(), "first Esc keeps palette open when clearing query");
        assert!(rt.state.pal().unwrap().q.text.is_empty(), "first Esc clears the query");
        assert_eq!(rt.state.pal().unwrap().idx, 0, "clearing query resets selection to 0");
        rt.update(|s, tx| assert!(on_pal_key(s, &esc, tx)));
        assert!(rt.state.pal().is_none(), "second Esc closes the palette");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn palette_scope_pills_cycle_with_tab_and_preserve_query() {
        let dir = std::env::temp_dir().join(format!("tarn-pal-modes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs/behavior")).unwrap();
        std::fs::write(
            dir.join("docs/behavior/board.md"),
            "# Release Board\n\n## Sprint Goals\n\n- [ ] Ship inline scope pills #ui #p0\n- [x] Verify keyboard motion\n",
        )
        .unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        let d = dir.clone();
        rt.update(move |s, tx| {
            s.open_vault(d, tx);
            s.open_palette(PalMode::All, tx);
        });
        rt.frame(1.0 / 60.0);

        let foot_text = |rt: &rune::Runtime<App>| -> String {
            rt.elements()
                .into_iter()
                .filter(|e| e.path.contains("pal-foot") && !e.exiting)
                .filter_map(|e| e.text)
                .collect::<Vec<_>>()
                .join(" ")
        };

        let all_foot = foot_text(&rt);
        assert!(all_foot.contains("Navigate"), "footer includes Navigate hint: {all_foot:?}");
        assert!(all_foot.contains("Open"), "footer includes Open hint: {all_foot:?}");
        assert!(all_foot.contains("New tab"), "footer includes New tab hint: {all_foot:?}");
        assert!(all_foot.contains("Scope"), "footer includes Scope hint: {all_foot:?}");
        assert!(!all_foot.contains("for notes"), "footer must not advertise legacy quick-switcher: {all_foot:?}");

        // Scope strip renders all 6 inline pills at 22 pt height, with no legacy mode picker dropdown.
        for scope in PalMode::SCOPES {
            let pill = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(scope.pill_key()) && !e.exiting)
                .unwrap_or_else(|| panic!("missing scope pill {}", scope.pill_key()));
            assert_eq!(pill.rect[3], PILL_H, "{} pill height must be 22 pt", scope.pill_key());
        }
        assert!(rt.elements().into_iter().all(|e| e.key.as_deref() != Some("pal-mode-badge")));

        // Tab cycles All -> Notes -> Commands -> Headings -> Tasks -> Tags -> All, Shift+Tab reverses.
        let tab = KeyEvent { key: Key::Tab, mods: rune::Mods::default() };
        let shift_tab = KeyEvent { key: Key::Tab, mods: rune::Mods { shift: true, ..rune::Mods::default() } };
        for want in [PalMode::Files, PalMode::Commands, PalMode::Headings, PalMode::Tasks, PalMode::Tags, PalMode::All] {
            rt.update(|s, tx| assert!(on_pal_key(s, &tab, tx)));
            assert_eq!(rt.state.pal().unwrap().mode, want);
        }
        rt.update(|s, tx| assert!(on_pal_key(s, &shift_tab, tx)));
        assert_eq!(rt.state.pal().unwrap().mode, PalMode::Tags);

        // Backspace on an empty query and Ctrl+Shift+O inside palette do not switch mode.
        let bs = KeyEvent { key: Key::Backspace, mods: rune::Mods::default() };
        rt.update(|s, tx| {
            let _ = on_pal_key(s, &bs, tx);
        });
        assert_eq!(rt.state.pal().unwrap().mode, PalMode::Tags);

        let ctrl_shift_o = KeyEvent {
            key: Key::Command('o'),
            mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), shift: true, ..rune::Mods::default() },
        };
        rt.update(|s, tx| {
            let _ = crate::keys::on_key(s, &ctrl_shift_o, tx);
        });
        assert_eq!(rt.state.pal().unwrap().mode, PalMode::Tags);

        // Headings, Tasks, and Tags providers return results and jump/filter cleanly.
        rt.update(|s, _| {
            let p = s.pal_mut().unwrap();
            p.mode = PalMode::Headings;
            p.q = rune::TextEdit::new("Sprint");
        });
        let h_data = pal_data(&rt.state, false).expect("headings data");
        assert_eq!(h_data.items.len(), 1);
        assert_eq!(h_data.items[0].sub_prefix, "docs/behavior/");
        assert_eq!(h_data.items[0].sub, "board");
        assert!(matches!(&h_data.items[0].action, commands::Action::OpenAt { path, line } if path == "docs/behavior/board.md" && *line == 2));

        rt.update(|s, _| {
            let p = s.pal_mut().unwrap();
            p.mode = PalMode::Tasks;
            p.q = rune::TextEdit::new("inline scope");
        });
        let t_data = pal_data(&rt.state, false).expect("tasks data");
        assert_eq!(t_data.items.len(), 1);
        assert!(!t_data.items[0].done);
        assert!(matches!(&t_data.items[0].action, commands::Action::OpenAt { path, line } if path == "docs/behavior/board.md" && *line == 4));

        // Note row carries dimmed folder prefix `docs/behavior/`.
        rt.update(|s, _| {
            let p = s.pal_mut().unwrap();
            p.mode = PalMode::Files;
            p.q = rune::TextEdit::new("board");
        });
        let n_data = pal_data(&rt.state, false).expect("notes data");
        assert_eq!(n_data.items[0].prefix, "docs/behavior/");

        // Typing '>' in Notes mode stays in Notes mode.
        rt.update(|s, _| {
            if let Some(p) = s.pal_mut() {
                p.q = rune::TextEdit::new(">new");
            }
        });
        let data = pal_data(&rt.state, false).expect("palette data");
        assert_eq!(data.mode, PalMode::Files, "typing '>' in Notes mode must stay in Notes mode");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn palette_rows_match_menu_height_and_render_icons() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-pal-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(vault.join("Alpha.md"), "# Alpha\n").unwrap();
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(vault.clone(), tx);
            s.open_palette(PalMode::Commands, tx);
        });
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        let els = rt.elements();
        let row0 = els.iter().find(|e| e.key.as_deref() == Some("pal-0") && !e.exiting).expect("pal-0");
        assert_eq!(row0.rect[3], size::MENU_ROW, "palette row matches regular menu height (30 pt)");
        let has_icon = els
            .iter()
            .any(|e| !e.exiting && e.role == "icon" && e.path.contains("/pal-0/") && (e.rect[2] - 14.0).abs() < 0.5);
        assert!(has_icon, "palette command row renders a 14 pt leading menu icon");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn palette_executes_heading_task_tag_and_ctrl_enter_new_tab() {
        let dir = std::env::temp_dir().join(format!("tarn-pal-exec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs/behavior")).unwrap();
        std::fs::write(dir.join("Home.md"), "# Home\n\nWelcome.\n").unwrap();
        std::fs::write(
            dir.join("docs/behavior/board.md"),
            "# Board\n\n## Deep Target\n\nBody\n\n- [ ] Finish palette task #ui\n",
        )
        .unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(dir.clone(), tx);
            s.open_file("Home.md", None, tx);
            s.mode = crate::app::Mode::Source;
        });

        // 1. Selecting a Heading opens the target note and jumps the caret to that heading line.
        rt.update(|s, tx| {
            s.open_palette(PalMode::Headings, tx);
            s.pal_mut().unwrap().q = rune::TextEdit::new("Deep Target");
        });
        let enter = KeyEvent { key: Key::Enter, mods: rune::Mods::default() };
        rt.update(|s, tx| assert!(on_pal_key(s, &enter, tx)));
        assert!(rt.state.pal().is_none(), "selecting a heading closes the palette");
        assert_eq!(rt.state.active.as_deref(), Some("docs/behavior/board.md"));
        let edit = rt.state.edits.get("docs/behavior/board.md").expect("board edit");
        let line_of_caret = edit.text[..edit.focus.min(edit.text.len())].bytes().filter(|&b| b == b'\n').count();
        assert_eq!(line_of_caret, 2, "caret landed on heading line 2");

        // 2. Selecting a Task opens the target note and jumps the caret to the task line.
        rt.update(|s, tx| {
            s.open_file("Home.md", None, tx);
            s.open_palette(PalMode::Tasks, tx);
            s.pal_mut().unwrap().q = rune::TextEdit::new("Finish palette");
        });
        rt.update(|s, tx| assert!(on_pal_key(s, &enter, tx)));
        assert!(rt.state.pal().is_none());
        assert_eq!(rt.state.active.as_deref(), Some("docs/behavior/board.md"));
        let edit = rt.state.edits.get("docs/behavior/board.md").expect("board edit");
        let task_line = edit.text[..edit.focus.min(edit.text.len())].bytes().filter(|&b| b == b'\n').count();
        assert_eq!(task_line, 6, "caret landed on task line 6");

        // 3. Selecting a Tag drills into #ui inside Tags scope, listing tagged notes; Ctrl+Enter opens sidebar search.
        rt.update(|s, tx| {
            s.open_palette(PalMode::Tags, tx);
            s.pal_mut().unwrap().q = rune::TextEdit::new("ui");
        });
        rt.update(|s, tx| assert!(on_pal_key(s, &enter, tx)));
        assert!(rt.state.pal().is_some(), "first Enter on a tag drills into #tag inside palette");
        assert_eq!(rt.state.pal().unwrap().q.text, "#ui");
        let drilled = pal_data(&rt.state, false).expect("drilled tag data");
        assert!(drilled.items.iter().any(|it| matches!(&it.action, commands::Action::Open(p) if p == "docs/behavior/board.md")));

        // Ctrl+Enter on a tag row opens sidebar search for #tag and closes palette.
        rt.update(|s, tx| {
            s.open_palette(PalMode::Tags, tx);
            s.pal_mut().unwrap().q = rune::TextEdit::new("ui");
        });
        let ctrl_enter = KeyEvent {
            key: Key::Enter,
            mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..rune::Mods::default() },
        };
        rt.update(|s, tx| assert!(on_pal_key(s, &ctrl_enter, tx)));
        assert!(rt.state.pal().is_none(), "Ctrl+Enter closes palette");
        assert_eq!(rt.state.query.text, "#ui", "Ctrl+Enter on tag opens sidebar #ui search");

        // 4. Ctrl+Enter on a Note opens it in a tab while keeping Home.md open in tabs.
        rt.update(|s, tx| {
            s.close_tab("docs/behavior/board.md");
            s.open_file("Home.md", None, tx);
            s.open_palette(PalMode::Files, tx);
            s.pal_mut().unwrap().q = rune::TextEdit::new("board");
        });
        rt.update(|s, tx| assert!(on_pal_key(s, &ctrl_enter, tx)));
        assert_eq!(rt.state.active.as_deref(), Some("docs/behavior/board.md"));
        assert!(rt.state.tabs.contains(&"Home.md".to_string()), "Home.md stays open in tabs");
        assert!(rt.state.tabs.contains(&"docs/behavior/board.md".to_string()), "board.md opened as tab");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dynamic_group_promotion_reorders_instantly_and_runs_best_match_on_enter() {
        let dir = std::env::temp_dir().join(format!("tarn-pal-dyn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Home.md"), "# Home\n").unwrap();
        std::fs::write(dir.join("Project References.md"), "# Project References\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        let d = dir.clone();
        rt.update(move |s, tx| {
            s.open_vault(d, tx);
            s.open_file("Home.md", None, tx);
            s.open_palette(PalMode::All, tx);
        });
        rt.frame(1.0 / 60.0);

        // On empty query, fixed order puts Recent Notes above Commands.
        let els = rt.elements();
        let notes_hdr = els.iter().find(|e| e.key.as_deref() == Some("pal-sec-notes") && !e.exiting).expect("pal-sec-notes");
        let cmds_hdr = els.iter().find(|e| e.key.as_deref() == Some("pal-sec-commands") && !e.exiting).expect("pal-sec-commands");
        assert!(notes_hdr.rect[1] < cmds_hdr.rect[1], "empty query must put Recent Notes above Commands");
        let notes_txt: String = els
            .iter()
            .filter(|e| e.path.contains("pal-sec-notes") && !e.exiting)
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(notes_txt, "RECENT NOTES · 2");

        // Move selection away from 0, then type hidden synonym "preferences".
        rt.update(|s, tx| {
            let p = s.pal_mut().unwrap();
            p.idx = 2;
            p.q = rune::TextEdit::new("preferences");
            p.idx = 0;
            tx.scroll_to_instant("pal-scroll", 0.0, 0.0);
        });
        rt.frame(1.0 / 60.0);

        let els = rt.elements();
        let cmds_hdr = els.iter().find(|e| e.key.as_deref() == Some("pal-sec-commands") && !e.exiting).expect("promoted pal-sec-commands");
        let notes_hdr = els.iter().find(|e| e.key.as_deref() == Some("pal-sec-notes") && !e.exiting).expect("demoted pal-sec-notes");
        assert!(
            cmds_hdr.rect[1] < notes_hdr.rect[1],
            "typing 'preferences' must float Commands above Notes on the very first frame (cmd_y={}, notes_y={})",
            cmds_hdr.rect[1],
            notes_hdr.rect[1]
        );
        assert!(
            !els.iter().any(|e| e.exiting && e.path.contains("pal-items")),
            "group reorder must be instant with zero exiting row/section animations"
        );
        assert_eq!(rt.state.pal().unwrap().idx, 0, "top row of promoted group is pre-selected");

        // Pressing Enter immediately runs the promoted command ("Open settings").
        let enter = KeyEvent { key: Key::Enter, mods: rune::Mods::default() };
        rt.update(|s, tx| assert!(on_pal_key(s, &enter, tx)));
        assert!(
            rt.state.layers.iter().any(|l| matches!(l.layer, crate::layer::Layer::Settings)),
            "Enter on promoted 'preferences' command must open Settings"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
