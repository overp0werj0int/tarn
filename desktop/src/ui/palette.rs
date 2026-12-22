//! Unified `Ctrl+K` command palette and quick switcher with inline scope pills (`P-PAL-01`)
//! and dynamic group promotion with hidden command synonyms (`P-PAL-02`).

use crate::roles::Roles;
use rune::{Color, Key, KeyEvent, Span, Tx, col, el, icon, rich, row, text, text_input};

use super::V;
use super::components::{Hint, TagBadge, TagTone, kbd, key_hint, label, tag_badge};
use super::icons::{self, LOCK, WARNING};
use super::layer::Card;
use super::styles::{self, nav};
use super::tokens::{Zone, border, motion, radius, size, space};
use crate::app::{App, PalMode, Palette};
use crate::commands::{self, CmdIcon, PalSection, pal_data};
use crate::keymap::Ctx;

const HEAD_H: f32 = 48.0;
const PILL_H: f32 = size::CONTROL_BAR;
const SCOPE_BAR_H: f32 = 36.0;
const SEC_HDR_H: f32 = 24.0;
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
            .gap(space::PX_8)
            .center_y()
            .border_sides([0.0, 0.0, border::HAIRLINE, 0.0], p.line)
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
        let glyph = cmd_icon(it.icon);
        let ic_ink = if it.destructive {
            err_ink
        } else if it.done {
            p.mute
        } else {
            super::icons::themed_icon_ink(p, p.bg, glyph, icon_rest, false)
        };
        let lead_icon = icon(glyph, MENU_ICON).color(ic_ink);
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
