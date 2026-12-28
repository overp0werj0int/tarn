//! Redesigned editor-pane tab bar: one active 176 pt pill tab that smoothly extends on hover
//! without shifting internal padding or alignment (revealing truncated text and a trailing close
//! `×`), a folder-coloured rail button with one vertical bar per hidden tab and hover-revealed
//! Close Hidden Tabs, a folder-grouped hidden-tabs dropdown reusing the sidebar's curved tree
//! branching, and a real Canvas-card preview of the hovered hidden tab.

use std::hash::{Hash, Hasher};

use rune::{
    Color, Cursor, El, Key, KeyEvent, Live, Mods, PointerButton, Shape, TextEdit, TextStyle, Tx, col, el, icon, row,
    text, text_input,
};

use super::V;
use super::components::{
    Button, Highlight, IconButton, IconButtonSize, Keycap, bar_sep, input_focus_ring, label, menu_pos, name_tip,
    note_status_icons, popup_frame, popup_max_h, popup_scroll,
};
use super::icons;
use super::sidebar::{GUIDE_BEND_R, GUIDE_REACH, GUIDE_W, curved_branch};
use super::styles;
use super::tokens::{Elevation, border, motion, radius, size, space};
use crate::app::{App, Shelved};
use crate::keymap::Ctx;
use crate::md;
use crate::note_view::NoteViewSpec;
use crate::roles::{Roles, mix};
use crate::tabs::{TabBarModel, TabGroup, TabMeta, tab_meta};
use crate::theme::Pal;

/// Fixed width of the active pill tab at rest (176 pt).
pub(super) const TAB_REST_W: f32 = 176.0;
/// Minimum tab width when the viewport is very narrow.
const TAB_MIN_W: f32 = 108.0;
/// Maximum expanded width of the hovered tab pill so it never crushes right-side controls.
const TAB_EXPAND_MAX_W: f32 = 440.0;
/// Height of the active pill tab and rail pill (`32 pt` = `size::CONTROL_DIALOG`, centered in 40 pt bar).
const TAB_H: f32 = size::CONTROL_DIALOG;
/// Fixed width of the centered folder/note separator slot (`/` at rest, `|` on hover) so the note
/// title never shifts horizontally on hover when the folder is not truncated.
const SEP_SLOT_W: f32 = 10.0;

/// Rail line dimensions.
const RAIL_LINE_W: f32 = 3.0;
const RAIL_LINE_H_REST: f32 = 12.0;
const RAIL_LINE_H_HOT: f32 = 18.0;
const RAIL_MAX_LINES: usize = 24;

/// Dropdown and preview card dimensions.
const DROPDOWN_W: f32 = 276.0;
const DROPDOWN_PAD: f32 = space::PX_6;
const DROPDOWN_BRANCH_W: f32 = 24.0;
const PREVIEW_W: f32 = 232.0;
const PREVIEW_H: f32 = 180.0;
const PREVIEW_GAP: f32 = space::PX_6;
const PREVIEW_ROW_OFFSET_Y: f32 = 45.0;
/// Virtual window dimensions for the real `NoteViewSpec::card` preview render (matching inner
/// panel aspect `212 × 160` -> ~`1.33:1`).
const PREVIEW_VIRTUAL_W: f32 = 640.0;
const PREVIEW_VIRTUAL_H: f32 = 464.0;

/// Deterministic, collision-avoiding folder colour derived from Tarn's theme `Roles` palette
/// (`[orange, cyan, magenta, green, yellow, blue]`), contrast-lifted to `min_contrast` on `bg`.
/// Uses the vault's sorted folder set so up to 6 folders never collide while each folder keeps a
/// stable colour regardless of which tabs are open. Non-note `"Views"` groups use neutral muted ink.
fn folder_color(s: &App, c: &Roles, folder_key: &str, is_views: bool, bg: Color, min_contrast: f32) -> Color {
    let raw = if is_views {
        c.faint
    } else {
        let pal = [c.orange, c.cyan, c.magenta, c.green, c.yellow, c.blue];
        let slot = folder_palette_slot(s, folder_key, pal.len());
        pal[slot % pal.len()]
    };
    Roles::readable_on(raw, bg, min_contrast)
}

/// Maps `folder_key` to a stable hue slot in `0..len` by linear-probing hashes across the vault's
/// sorted unique folders so distinct folders in small/medium vaults never collide on the same hue.
fn folder_palette_slot(s: &App, folder_key: &str, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let mut dirs = std::collections::BTreeSet::new();
    for rel in s.files().keys() {
        dirs.insert(md::dir(rel));
    }
    dirs.insert(folder_key);

    let mut used = vec![false; len];
    for dir in dirs {
        let base = crate::board::tag_hue_index(dir) % len;
        let slot = (0..len)
            .map(|off| (base + off) % len)
            .find(|&cand| !used[cand])
            .unwrap_or(base);
        if dir == folder_key {
            return slot;
        }
        used[slot] = true;
        if used.iter().all(|&u| u) {
            used.fill(false);
        }
    }
    crate::board::tag_hue_index(folder_key) % len
}

/// Lightened highlight variant for a hovered rail line.
fn folder_color_hot(p: &Pal, base: Color, bg: Color) -> Color {
    let target = if p.dark { Color::WHITE } else { p.ink };
    Roles::readable_on(mix(base, target, 0.34), bg, 3.6)
}

/// Opaque raised pill surface for the hovered expanded tab.
fn expanded_pill_bg(p: &Pal) -> Color {
    let t = if p.dark { 0.08 } else { 0.04 };
    mix(p.bg, p.ink, t)
}

/// Computes the truncated `(folder, name)` strings that fit within `avail` points inside a rest
/// pill tab. The folder yields space first (`Projects b… / Tarn`), and if the folder is short the
/// note name truncates (`Tarn / Kanban bo…`).
fn tab_fit(dir: &str, name: &str, avail: f32, folder_style: TextStyle, name_style: TextStyle) -> (String, String) {
    let dir_w = |t: &str| rune::text::measure(t, &[], folder_style, None).0;
    let name_w = |t: &str| rune::text::measure(t, &[], name_style, None).0;
    let fits_dir = |t: &str, w: f32| dir_w(t) <= w - 0.5;
    let fits_name = |t: &str, w: f32| name_w(t) <= w - 0.5;

    if dir.is_empty() {
        let shown_name = if fits_name(name, avail) {
            name.to_string()
        } else {
            cut_end(name, avail, &fits_name)
        };
        return (String::new(), shown_name);
    }

    let full_dir = dir_w(dir);
    let full_name = name_w(name);
    if full_dir + full_name <= avail - 1.0 {
        return (dir.to_string(), name.to_string());
    }

    let min_dir = dir_w("…").min(full_dir).max(16.0).min(avail * 0.35);
    let min_name = name_w("…").min(full_name).max(24.0).min(avail * 0.55);

    if full_name <= avail - min_dir {
        let dir_budget = (avail - full_name).max(min_dir);
        let shown_dir = if fits_dir(dir, dir_budget) {
            dir.to_string()
        } else {
            cut_end(dir, dir_budget, &fits_dir)
        };
        return (shown_dir, name.to_string());
    }

    if full_dir <= avail * 0.38 && full_dir <= avail - min_name {
        let name_budget = (avail - full_dir).max(min_name);
        let shown_name = cut_end(name, name_budget, &fits_name);
        return (dir.to_string(), shown_name);
    }

    let dir_budget = (avail * 0.32).clamp(min_dir, (avail - min_name).max(min_dir));
    let shown_dir = if fits_dir(dir, dir_budget) {
        dir.to_string()
    } else {
        cut_end(dir, dir_budget, &fits_dir)
    };
    let name_budget = (avail - dir_w(&shown_dir)).max(min_name);
    let shown_name = if fits_name(name, name_budget) {
        name.to_string()
    } else {
        cut_end(name, name_budget, &fits_name)
    };
    (shown_dir, shown_name)
}

fn cut_end(t: &str, w: f32, fits: &dyn Fn(&str, f32) -> bool) -> String {
    let chars: Vec<char> = t.chars().collect();
    (1..chars.len())
        .rev()
        .map(|n| format!("{}…", chars[..n].iter().collect::<String>().trim_end()))
        .find(|cand| fits(cand, w))
        .unwrap_or_else(|| "…".to_string())
}

/// Measures the exact natural expanded width of the active pill tab (keeping the exact same left
/// padding, gap, and internal slots as at rest, plus the trailing `| ×` close segment).
fn expanded_tab_natural_width(
    v: V,
    tab: &Shelved,
    meta: &TabMeta,
    renaming_text: Option<&str>,
) -> f32 {
    let folder_style = styles::control();
    let name_style = styles::control_medium();
    let gap = space::PX_2;
    let close_sep_w = border::HAIRLINE + 2.0 * space::PX_2;
    // Pad (4+4) + border (2) + copy (24) + gap + name + gap + close_seg(sep + gap + close(24))
    let mut w = 2.0 * space::PX_4
        + 2.0 * border::CONTROL
        + size::CONTROL_BAR
        + gap
        + gap
        + close_sep_w
        + gap
        + size::CONTROL_BAR;

    if !meta.tab_folder.is_empty() {
        let fw = rune::text::measure(&meta.tab_folder, &[], folder_style, None).0.ceil();
        // folder button (fw + 2*PX_4) + gap + SEP_SLOT_W + gap
        w += fw + 2.0 * space::PX_4 + gap + SEP_SLOT_W + gap;
    }

    if matches!(tab, Shelved::Canvas(_)) {
        for (anc_rel, _) in &v.s.canvas.canvas_stack {
            let anc = crate::canvas::canvas_name(anc_rel);
            let aw = rune::text::measure(anc, &[], folder_style, None).0.ceil();
            w += aw + 2.0 * space::PX_4 + gap + SEP_SLOT_W + gap;
        }
    }

    let nw = if let Some(ed_text) = renaming_text {
        rune::text::measure(ed_text, &[], styles::control(), None).0.ceil().max(56.0) + 18.0
    } else {
        rune::text::measure(&meta.name, &[], name_style, None).0.ceil() + 2.0 * space::PX_4
    };
    (w + nw + 2.0).ceil()
}

/// Main tab strip mounted on the left side of the title bar (and Zen floating top-left bar):
/// `[Active Tab] [Rail pill?] [aux badges]`.
pub(super) fn tab_bar(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let model = s.tab_bar_model();
    let Some(active_tab) = model.bar.first() else {
        return row().key("tab-bar").h(TAB_H).center_y();
    };
    let vault_name = s.vault.as_ref().map_or("", |vt| vt.name.as_str());
    let meta = tab_meta(active_tab, vault_name);

    let is_expanded = s.tab_bar.tab_hovered
        || s.renaming.is_some()
        || !s.canvas.canvas_stack.is_empty();

    let title_pad = if v.left_visible() { 12.0 } else { 6.0 } + 8.0;
    let title_w = if v.focus() {
        super::titlebar::zen_left_max_w(v)
    } else {
        rune::memo::layout_size("title").map_or((v.vw - 420.0).max(240.0), |[w, _]| (w - title_pad).max(200.0))
    };
    let rail_reserve = if model.groups.is_empty() {
        0.0
    } else {
        let lines = model.hidden_count().min(RAIL_MAX_LINES) as f32;
        let groups = model.groups.len().saturating_sub(1) as f32;
        (lines * 6.0 + groups * 3.0 + 54.0).min(220.0)
    };
    let mut aux_reserve = if s.reader.reloaded.is_some() {
        space::PX_4 + super::reader::reloaded_w()
    } else {
        0.0
    };
    if s.note_mode() {
        aux_reserve += space::PX_4 + 86.0;
    }
    if s.active.as_deref().is_some_and(|a| s.is_locked(a)) {
        aux_reserve += space::PX_4 + 28.0;
    }
    let tab_budget = (title_w - rail_reserve - aux_reserve).max(TAB_MIN_W);

    let rename_txt = s.renaming.as_ref().map(|e| e.text.as_str());
    let natural_exp = expanded_tab_natural_width(v, active_tab, &meta, rename_txt);
    let rest_w = TAB_REST_W.min(tab_budget);
    let width = if is_expanded {
        natural_exp.max(rest_w).min(tab_budget.min(TAB_EXPAND_MAX_W))
    } else {
        rest_w
    };
    let pad_close_to_right = is_expanded && natural_exp < rest_w;

    let mut strip = row()
        .key("tab-bar")
        .h(TAB_H)
        .gap(space::PX_4)
        .center_y()
        .shrink()
        .min_w(0.0)
        .role("tablist")
        .label("Open tabs");

    let pill = active_tab_pill(v, active_tab, &meta, is_expanded, width, pad_close_to_right);
    if s.note_mode() {
        let note_pill = Button::pill(p, "note-mode-pill", "Single file")
            .sm()
            .aria_label("Single file · Open containing folder")
            .help("Open containing folder")
            .focus_stop()
            .keeps_text_selection()
            .on_press(super::titlebar::act(|s, tx| s.open_note_folder(tx)))
            .no_window_drag();
        strip = strip.child(
            row()
                .key("crumb")
                .gap(space::PX_4)
                .center_y()
                .child(pill)
                .child(note_pill),
        );
    } else {
        strip = strip.child(pill);
    }

    if !model.groups.is_empty() {
        strip = strip.child(rail_pill(v, &model));
    }

    // Preserve active-note status badges (Lock badge, External reload badge).
    if let Some(ref act_rel) = s.active
        && s.is_locked(act_rel)
    {
        let unlocked = s.note_unlocked(act_rel);
        let badge = if unlocked {
            IconButton::new(p, "crumb-lock", &icons::LOCK, "Unlocked · Click to lock now")
                .size(IconButtonSize::Sm)
                .tint(p.acc, p.acc)
                .focus_stop()
                .keeps_text_selection()
                .on_press(super::titlebar::act(|s, tx| {
                    s.relock();
                    tx.focus(crate::focus::UNLOCK_PASS, false);
                }))
                .no_window_drag()
        } else {
            row()
                .key("crumb-lock")
                .size(20.0, 24.0)
                .center()
                .no_window_drag()
                .label("Locked note")
                .help("Locked note")
                .child(icon(&icons::LOCK, 13.0).color(p.mute))
        };
        strip = strip.child(badge);
    }
    if s.reader.reloaded.is_some() {
        strip = strip.child(super::reader::reloaded(v));
    }

    strip
}

/// Fixed-width centered separator slot between folder and note name (`/` at rest, `|` on hover)
/// so the note title stays pixel-aligned when the folder is not truncated.
fn tab_sep_slot(p: &Pal, key: String, is_expanded: bool) -> El {
    let quiet = Roles::panel(p);
    let fade = motion::hover_fade();
    el().key(key)
        .size(SEP_SLOT_W, size::CONTROL_BAR)
        .inert()
        .child(
            row()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .opacity(if is_expanded { 0.0 } else { 1.0 })
                .opacity_motion(fade)
                .child(label("/", styles::control(), quiet.faint)),
        )
        .child(
            row()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .opacity(if is_expanded { 1.0 } else { 0.0 })
                .opacity_motion(fade)
                .child(bar_sep(p, "tab-sep-line", 14.0)),
        )
}

/// Single active pill tab with ONE stable child structure at rest and on hover:
/// `[Copy] [Folder] [sep-slot] [Note] ([| ×] appended on hover)`.
/// Internal paddings, border thickness, gaps, and element alignment never shift when expanding;
/// the pill simply extends rightward on Emil Kowalski's strong ease-out curve.
fn active_tab_pill(
    v: V,
    tab: &Shelved,
    meta: &TabMeta,
    is_expanded: bool,
    width: f32,
    pad_close_to_right: bool,
) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let quiet = Roles::panel(p);
    let note_mode = s.note_mode();
    let zen = v.focus();

    let pill_bg = if is_expanded {
        expanded_pill_bg(p)
    } else if zen {
        Highlight::active_fill_on(p, p.bg)
    } else {
        Highlight::active_fill(p)
    };
    let pill_bg_opaque = if is_expanded {
        pill_bg
    } else {
        Highlight::active_fill_on(p, p.bg)
    };

    let acc = Roles::readable_on(p.acc, pill_bg_opaque, 3.2);
    let copy_btn = IconButton::new(p, "copy-path", &icons::COPY, "Copy full path")
        .size(IconButtonSize::Sm)
        .inner_radius()
        .aria_label("Copy full path")
        .tint(acc, acc)
        .focus_stop()
        .keeps_text_selection()
        .no_window_drag()
        .on_press(super::titlebar::act(|s, tx| s.copy_path(tx)));

    let folder_style = styles::control();
    let name_style = styles::control_medium();

    // Compute truncated labels only at rest; on hover reveal full untruncated folder & note text.
    let (shown_dir, shown_name) = if is_expanded {
        (meta.tab_folder.clone(), meta.name.clone())
    } else {
        let sep_total = if meta.tab_folder.is_empty() { 0.0 } else { SEP_SLOT_W + 2.0 * space::PX_2 };
        let target_pad = if meta.tab_folder.is_empty() { 8.0 } else { 16.0 };
        let avail = (width
            - 2.0 * space::PX_4
            - 2.0 * border::CONTROL
            - size::CONTROL_BAR
            - space::PX_2
            - sep_total
            - target_pad)
            .max(24.0);
        tab_fit(&meta.tab_folder, &meta.name, avail, folder_style, name_style)
    };

    let mut inner = row()
        .key(format!("tab-pill:{}", tab.key()))
        .w(width)
        .h(TAB_H)
        .px(space::PX_4)
        .gap(space::PX_2)
        .center_y()
        .radius(radius::PILL)
        .fill(pill_bg)
        .border(border::CONTROL, Highlight::active_border(p))
        .border_layout()
        .role("tab")
        .a11y_selected(true)
        .label(if meta.tab_folder.is_empty() {
            meta.name.clone()
        } else {
            format!("{} / {}", meta.tab_folder, meta.name)
        })
        .frame_motion(motion::tab_expand_anim())
        .no_window_drag()
        .keeps_text_selection()
        .on_hover_change(|s: &mut App, inside, _| s.tab_bar_hover(inside));

    if is_expanded {
        inner = Elevation::Popup.apply(inner.paint_order(12), p, 1.0);
    } else if zen {
        inner = Elevation::Toolbar.apply(inner, p, 1.0);
    }

    // Middle-click closes the active tab.
    let close_mid = tab.clone();
    inner = inner
        .pointer_buttons([PointerButton::Primary, PointerButton::Middle])
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if tx.button() == PointerButton::Middle {
                s.close_shelved(&close_mid);
                s.reconcile_tab_bar();
            }
        });

    // 1. Copy button (fixed left anchor).
    inner = inner.child(copy_btn);

    // 2. Folder segment + fixed-width centered separator slot.
    if !meta.tab_folder.is_empty() {
        let folder_ink = if is_expanded {
            folder_color(s, &c, &meta.folder_key, meta.is_views, pill_bg_opaque, 4.5)
        } else {
            quiet.faint
        };
        let folder_el = if !note_mode
            && let (Some(dir), Shelved::Tab(rel)) = (&meta.reveal_dir, tab)
        {
            let (dir_c, rel_c) = (dir.clone(), rel.clone());
            Button::ghost(p, "crumb-folder", shown_dir)
                .sm()
                .truncate()
                .compact_px(space::PX_4)
                .inner_radius()
                .text_color(folder_ink)
                .aria_label(format!("Reveal folder {} in sidebar", meta.tab_folder))
                .help("Reveal folder in sidebar")
                .focus_stop()
                .keeps_text_selection()
                .on_press(move |s: &mut App, tx| {
                    s.close_layers(tx);
                    s.reveal_folder_in_sidebar(&dir_c, &rel_c, tx);
                })
                .shrink()
                .min_w(0.0)
                .no_window_drag()
        } else {
            row()
                .key("crumb-folder")
                .h(size::CONTROL_BAR)
                .px(space::PX_4)
                .center_y()
                .shrink()
                .min_w(0.0)
                .child(label(shown_dir, folder_style, folder_ink).truncate().shrink().min_w(0.0))
        };
        inner = inner
            .child(folder_el)
            .child(tab_sep_slot(p, format!("tab-sep-folder:{}", tab.key()), is_expanded));
    }

    // 3. Nested canvas ancestor buttons when stepped inside a sub-canvas.
    if matches!(tab, Shelved::Canvas(_)) {
        for (depth, (anc_rel, _)) in s.canvas.canvas_stack.iter().enumerate() {
            let anc_name = crate::canvas::canvas_name(anc_rel).to_string();
            inner = inner
                .child(
                    Button::ghost(p, format!("crumb-anc-{depth}"), anc_name)
                        .sm()
                        .compact_px(space::PX_4)
                        .inner_radius()
                        .on_press(move |s: &mut App, tx: &mut Tx| s.canvas_leave_nested(Some(depth), tx))
                        .no_window_drag(),
                )
                .child(tab_sep_slot(p, format!("tab-sep-anc-{depth}"), is_expanded));
        }
    }

    // 4. Note name target (or inline rename input).
    let name_el = if let Some(edit) = &s.renaming {
        inline_rename_field(p, edit, matches!(tab, Shelved::Canvas(_)))
    } else if !note_mode && !matches!(tab, Shelved::Attachments) {
        Button::ghost(p, "crumb-file", shown_name)
            .sm()
            .medium()
            .truncate()
            .compact_px(space::PX_4)
            .inner_radius()
            .text_color(p.ink)
            .aria_label("Rename note")
            .help("Rename note")
            .focus_stop()
            .keeps_text_selection()
            .on_press(super::titlebar::act(|s, tx| s.start_rename(tx)))
            .shrink()
            .min_w(0.0)
            .cursor(Cursor::Text)
            .no_window_drag()
    } else {
        row()
            .key("crumb-file")
            .h(size::CONTROL_BAR)
            .px(space::PX_4)
            .center_y()
            .shrink()
            .min_w(0.0)
            .child(label(shown_name, name_style, p.ink).truncate().shrink().min_w(0.0))
    };
    inner = inner.child(name_el);

    // 5. Trailing `| ×` close segment appended only on hover without shifting earlier children.
    if is_expanded {
        if pad_close_to_right {
            inner = inner.child(el().grow(1.0).min_w(0.0));
        }
        let close_tab = tab.clone();
        let close_btn = IconButton::new(p, format!("tab-close:{}", tab.key()), &icons::CLOSE, "Close tab")
            .size(IconButtonSize::Sm)
            .inner_radius()
            .aria_label("Close tab")
            .focus_stop()
            .keeps_text_selection()
            .no_window_drag()
            .on_press(move |s: &mut App, tx| {
                s.close_layers(tx);
                s.close_shelved(&close_tab);
                s.reconcile_tab_bar();
            });
        let close_seg = row()
            .key(format!("tab-close-seg:{}", tab.key()))
            .gap(space::PX_2)
            .center_y()
            .transition(motion::modal_fade(motion::InputSource::Pointer))
            .child(bar_sep(p, format!("tab-sep-close:{}", tab.key()), 14.0).mx(space::PX_2))
            .child(close_btn);
        inner = inner.child(close_seg);
    }

    inner
}

/// Inline rename `text_input` mounted inside the expanded active tab when `App::renaming` is `Some`.
fn inline_rename_field(p: &Pal, edit: &TextEdit, is_canvas: bool) -> El {
    let style = styles::control();
    let w = rune::text::measure(&edit.text, &[], style, None).0.ceil().max(56.0) + 18.0;
    let least = 56.0 + 18.0;
    row().key("rename-row").shrink().min_w(0.0).center_y().child(
        input_focus_ring(
            el().key("rename-box")
                .no_window_drag()
                .w(w)
                .shrink()
                .min_w(least)
                .px(space::PX_4)
                .py(2.0)
                .radius(radius::INNER)
                .fill(p.soft),
            p,
        )
        .child(
            super::focus::stop(text_input(edit, style))
                .key("rename")
                .single_line()
                .w_full()
                .color(p.ink)
                .label(if is_canvas { "Canvas name" } else { "Note name" })
                .caret(p.ink, p.sel)
                .on_edit(|s: &mut App| s.renaming.get_or_insert_with(|| TextEdit::new("")))
                .on_input_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                    if is_canvas {
                        if crate::keys::esc_again(ev, tx) {
                            return true;
                        }
                        if ev.mods != Mods::default() {
                            return false;
                        }
                        return match ev.key {
                            Key::Enter => {
                                s.commit_rename(tx);
                                true
                            }
                            Key::Escape => {
                                s.cancel_rename(tx);
                                true
                            }
                            _ => false,
                        };
                    }
                    for a in s.keymap.lookup(Ctx::Field, ev) {
                        match a.id {
                            "field.submit" => {
                                s.commit_rename(tx);
                                return true;
                            }
                            "field.cancel" => {
                                if !s.esc_takes_notice() {
                                    s.cancel_rename(tx);
                                }
                                return true;
                            }
                            _ => {}
                        }
                    }
                    if ev.key == Key::Escape
                        && !ev.mods.logo
                        && s.keymap.chords("field.cancel").contains(&"Esc")
                    {
                        if !s.esc_takes_notice() {
                            s.cancel_rename(tx);
                        }
                        return true;
                    }
                    if ev.key == Key::Tab && !crate::focus::chord(ev) {
                        s.commit_rename_inline();
                        let next = if ev.mods.shift {
                            if s.docked().0 {
                                if s.note_mode() { "foot-settings" } else { "foot-tags" }
                            } else {
                                "toggle-left"
                            }
                        } else {
                            "tabs-menu-btn"
                        };
                        tx.focus(next, true);
                        return true;
                    }
                    false
                })
                .on_window_focus(|_s: &mut App, _f, _tx| {}),
        ),
    )
}

/// Folder-coloured vertical-bar rail pill for hidden tabs.
/// Hidden completely when only 1 tab is open. Clicking `×` closes only the hidden tabs while
/// keeping the active tab open.
fn rail_pill(v: V, model: &TabBarModel) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let menu_open = s.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::OpenTabs));
    let show_close_hidden = menu_open || s.tab_bar.rail_hovered;
    let hovered_hidden = s.tab_bar.hovered_hidden_tab();
    let zen = v.focus();

    let hidden_total = model.hidden_count();
    let compact = hidden_total > 14;
    let line_gap = if compact { 2.0 } else { 3.0 };
    let group_gap = if compact { 4.0 } else { 6.0 };

    let pill_bg_opaque = if menu_open {
        Highlight::active_hover_fill_on(p, p.bg)
    } else {
        Highlight::active_fill_on(p, p.bg)
    };
    let pill_bg = if zen {
        pill_bg_opaque
    } else if menu_open {
        Highlight::active_hover_fill(p)
    } else {
        Highlight::active_fill(p)
    };

    let expand_anim = motion::tab_expand_anim();
    let mut lines_row = row().key("tabs-rail-lines").gap(group_gap).center_y().h(20.0);
    let mut drawn = 0usize;
    for g in &model.groups {
        if drawn >= RAIL_MAX_LINES {
            break;
        }
        let base_col = folder_color(s, &c, &g.key, g.is_views, pill_bg_opaque, 3.2);
        let mut g_row = row().gap(line_gap).center_y();
        for ht in &g.tabs {
            if drawn >= RAIL_MAX_LINES {
                break;
            }
            let is_hot = hovered_hidden == Some(&ht.tab);
            let h = if is_hot { RAIL_LINE_H_HOT } else { RAIL_LINE_H_REST };
            let col = if is_hot {
                folder_color_hot(p, base_col, pill_bg_opaque)
            } else {
                base_col
            };
            let bar = el()
                .key(format!("rail-line:{}", ht.tab.key()))
                .w(RAIL_LINE_W)
                .h(h)
                .radius(radius::SMALL)
                .fill(col)
                .frame_motion(expand_anim);
            g_row = g_row.child(bar);
            drawn += 1;
        }
        lines_row = lines_row.child(g_row);
    }
    if hidden_total > RAIL_MAX_LINES {
        lines_row = lines_row.child(
            label(
                format!("+{}", hidden_total - RAIL_MAX_LINES),
                styles::small().features(styles::INTER_FEATURES_TNUM),
                Roles::panel(p).faint,
            )
            .pl(space::PX_2),
        );
    }

    let rail_rect = Live::new([0.0; 4]);
    let anchor = rail_rect.clone();
    let bar_bottom = v.shell_frame().bar_bottom();
    let tip = format!("Hidden tabs ({hidden_total})");

    let trigger = Button::ghost(p, "tabs-menu-btn", "")
        .sm()
        .compact_px(space::PX_4)
        .inner_radius()
        .leading(lines_row)
        .aria_label("Open hidden tabs")
        .help(tip)
        .expanded(menu_open)
        .focus_stop()
        .keeps_text_selection()
        .on_press(move |s: &mut App, tx| {
            let r = anchor.get();
            let pos = if r[2] > 0.0 && r[3] > 0.0 {
                (r[0], r[1] + r[3] + space::PX_6)
            } else {
                (80.0, bar_bottom + space::PX_6)
            };
            s.toggle_tabs_menu(pos, tx);
        })
        .no_window_drag();

    let mut pill = row()
        .key("tabs-rail")
        .modal_exempt(menu_open)
        .h(TAB_H)
        .pl(space::PX_6)
        .pr(if show_close_hidden { space::PX_4 } else { space::PX_6 })
        .center_y()
        .radius(radius::PILL)
        .fill(pill_bg)
        .border(border::HAIRLINE, Highlight::active_border(p))
        .border_layout()
        .frame_motion(expand_anim)
        .no_window_drag()
        .keeps_text_selection()
        .transition(motion::modal_fade(motion::InputSource::Pointer))
        .on_hover_change(|s: &mut App, inside, _| s.tab_bar_rail_hover(inside))
        .drawn_rect_into(&rail_rect)
        .child(trigger);

    if zen {
        pill = Elevation::Toolbar.apply(pill, p, 1.0);
    }

    if show_close_hidden {
        let close_hidden = IconButton::new(p, "tabs-rail-close-all", &icons::CLOSE, "Close hidden tabs")
            .size(IconButtonSize::Sm)
            .inner_radius()
            .aria_label("Close hidden tabs")
            .focus_stop()
            .keeps_text_selection()
            .no_window_drag()
            .on_press(|s: &mut App, tx| {
                s.tab_bar.rail_hovered = false;
                s.tab_bar.clear_dropdown();
                s.close_layers(tx);
                if let Some(keep) = s.shelved() {
                    s.close_other_shelved(&keep, tx);
                }
                s.reconcile_tab_bar();
            });
        pill = pill
            .child(bar_sep(p, "tabs-rail-sep", 14.0).ml(space::PX_6).mr(space::PX_4))
            .child(close_hidden);
    }

    pill
}

/// Hidden-tabs dropdown (`MenuOf::OpenTabs`) anchored 6 pt below the rail button.
/// Lists hidden tabs only, grouped by folder with sidebar-style curved tree branching, `^2`..`^9`
/// shortcuts that swap to `×` on hover, and a real Canvas-card preview beside the hovered row.
pub(super) fn open_tabs_dropdown(v: V, key: &str, at: (f32, f32)) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let panel_roles = Roles::panel(p);
    let model = s.tab_bar_model();

    let mut groups_col = col().w_full().gap(space::PX_2);
    let mut group_count = 0usize;
    let mut row_count = 0usize;

    for g in &model.groups {
        group_count += 1;
        row_count += g.tabs.len();
        groups_col = groups_col.child(dropdown_group(v, g, &c, &panel_roles));
    }

    let natural_h = (2.0 * DROPDOWN_PAD
        + (group_count + row_count) as f32 * size::MENU_ROW
        + row_count.saturating_sub(group_count) as f32 * space::GAP_MICRO
        + group_count.saturating_sub(1) as f32 * space::PX_2)
        .ceil();
    let max_h = popup_max_h(v.vh);
    let overflows = natural_h > max_h;
    let menu_h = natural_h.min(max_h);
    let (x, y) = if overflows {
        (at.0.min(v.vw - DROPDOWN_W - space::PX_8).max(space::PX_8), space::PX_16)
    } else {
        menu_pos(v.vw, v.vh, at, DROPDOWN_W, menu_h)
    };

    let body = if overflows {
        popup_scroll(format!("{key}-scroll"), (max_h - 2.0 * DROPDOWN_PAD).max(size::MENU_ROW), groups_col)
    } else {
        groups_col
    };

    let mut panel = popup_frame(col(), p)
        .key(key)
        .absolute(x, y)
        .w(DROPDOWN_W)
        .padding(DROPDOWN_PAD)
        .radius(radius::DIALOG)
        .role("menu")
        .label("Hidden tabs")
        .focus_group()
        .on_layout_tx(|s: &mut App, rect, tx| s.tabs_dropdown_record_rect(rect, tx))
        .on_key(|s: &mut App, ev: &KeyEvent, tx| {
            if let Key::Text(ch) = &ev.key
                && ev.mods == Mods::default()
                && let Some(d) = ch.chars().next().filter(|c| ch.len() == 1 && ('1'..='9').contains(c))
            {
                let idx = (d as u8 - b'1') as usize;
                if let Some(target) = s.tab_bar_model().shortcut_target(idx) {
                    s.tab_bar.clear_dropdown();
                    s.close_layer(tx);
                    s.activate_shelved(&target, tx);
                    s.reconcile_tab_bar();
                    return true;
                }
            }
            false
        })
        .child(body);

    if overflows {
        panel = panel.max_h(max_h);
    }

    if let Some((preview_tab, row_rect)) = s.tab_bar.preview_card_target() {
        let live_dd = if s.tab_bar.dropdown_rect[2] > 0.0 {
            s.tab_bar.dropdown_rect
        } else {
            [x, y, DROPDOWN_W, menu_h]
        };
        let card = preview_card(v, preview_tab, live_dd, row_rect, (x, y));
        panel = panel.child(card);
    }

    panel
}

/// Renders one folder group heading + its curved-branch hidden tab rows.
fn dropdown_group(v: V, g: &TabGroup, c: &Roles, panel_roles: &Roles) -> El {
    let p = v.p;
    let dot_col = folder_color(v.s, c, &g.key, g.is_views, p.bg, 3.2);

    let heading = row()
        .key(format!("tabs-group:{}", g.key))
        .w_full()
        .h(size::MENU_ROW)
        .px(space::PX_8)
        .gap(space::PX_8)
        .center_y()
        .child(el().size(7.0, 7.0).radius(radius::PILL).fill(dot_col))
        .child(
            text(g.label.clone())
                .font(styles::control_medium())
                .color(p.ink2)
                .truncate()
                .shrink()
                .min_w(0.0),
        );

    let mut rows_col = col().w_full().gap(space::GAP_MICRO);
    let len = g.tabs.len();
    for (idx, ht) in g.tabs.iter().enumerate() {
        let is_first = idx == 0;
        let has_more = idx + 1 < len;
        let branch = branch_elbow(panel_roles.guide, is_first, has_more);
        let row_el = dropdown_tab_row(v, &ht.tab, &ht.name, ht.shortcut);
        rows_col = rows_col.child(
            row()
                .w_full()
                .h(size::MENU_ROW)
                .pl(DROPDOWN_BRANCH_W)
                .child(branch)
                .child(row_el),
        );
    }

    col().w_full().child(heading).child(rows_col)
}

/// Reuses `ui::sidebar::curved_branch` (`GUIDE_W`, `GUIDE_BEND_R`, `GUIDE_REACH`) to draw the
/// sidebar's exact curved elbow and vertical trunk centered under the 7 pt folder dot (`x = 11.5`).
fn branch_elbow(stroke: Color, first_child: bool, has_more: bool) -> El {
    let x = space::PX_8 + 3.5;
    let mid_y = size::MENU_ROW * 0.5;
    let bottom_y = size::MENU_ROW + space::GAP_MICRO;
    let start_y = if first_child { (mid_y - GUIDE_REACH).max(0.0) } else { 0.0 };

    let mut shape = Shape::new();
    if has_more {
        shape = shape.stroke(vec![[x, mid_y - GUIDE_BEND_R], [x, bottom_y]], GUIDE_W, stroke);
    }
    shape = shape.stroke(curved_branch(x, start_y, mid_y, GUIDE_BEND_R, GUIDE_REACH), GUIDE_W, stroke);

    rune::canvas(shape)
        .pin(Some(0.0), Some(0.0), None, Some(-space::GAP_MICRO))
        .w(DROPDOWN_BRANCH_W)
        .inert()
}

/// One hidden-tab row inside the dropdown: note name, lock/conflict marks, and right-aligned
/// shortcut (`^2`..`^9`) that swaps cleanly to `×` on hover without shifting layout.
fn dropdown_tab_row(v: V, t: &Shelved, name: &str, shortcut: Option<u8>) -> El {
    let p = v.p;
    let s = v.s;
    let row_rect = Live::new([0.0; 4]);
    let hover_rect = row_rect.clone();
    let focus_rect = row_rect.clone();

    let lock_state = match t {
        Shelved::Tab(path) if s.is_locked(path) => Some((path.clone(), s.note_unlocked(path))),
        Shelved::File(path) if s.shelved_locked(t) => Some((path.to_string_lossy().into_owned(), false)),
        _ => None,
    };
    let conflict_path = match t {
        Shelved::Tab(path) if md::conflict_origin(path).is_some() => Some(path.clone()),
        _ => None,
    };
    let status_path = conflict_path
        .as_deref()
        .or_else(|| lock_state.as_ref().map(|(path, _)| path.as_str()));

    let mut name_row = row().grow(1.0).shrink().min_w(0.0).gap(space::PX_6).center_y().child(
        text(name.to_string())
            .font(styles::control())
            .color(p.ink2)
            .group_color(p.ink)
            .truncate()
            .shrink()
            .min_w(0.0)
            .help_when_truncated(name_tip(name)),
    );
    if let Some(sp) = status_path {
        name_row = name_row.children(note_status_icons(
            p,
            "tabs",
            sp,
            conflict_path.is_some(),
            lock_state.as_ref().map(|(_, u)| *u),
        ));
    }

    let close_t = t.clone();
    let close_btn = IconButton::new(p, format!("tabs-close:{}", t.key()), &icons::CLOSE, "Close tab")
        .size(IconButtonSize::Sm)
        .inner_radius()
        .aria_label("Close tab")
        .group_opacity(0.0, 1.0)
        .on_press_pointer(move |s: &mut App, tx| s.close_tab_in_dropdown(&close_t, false, tx));

    let mut trailing = el().size(28.0, size::CONTROL_BAR);
    if let Some(n) = shortcut {
        let cap = Keycap::new(p, format!("Ctrl+{n}"))
            .key(format!("tabs-shortcut:{}", t.key()))
            .ghost()
            .el()
            .group_opacity(1.0, 0.0);
        trailing = trailing.child(
            row()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .justify_end()
                .center_y()
                .pr(space::PX_2)
                .inert()
                .child(cap),
        );
    }
    trailing = trailing.child(
        row()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .justify_end()
            .center_y()
            .child(close_btn),
    );

    let (hover_t, focus_t, press_t, key_t) = (t.clone(), t.clone(), t.clone(), t.clone());
    let r = row()
        .key(format!("tabs-item:{}", t.key()))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(size::MENU_ROW)
        .pl(space::PX_8)
        .pr(space::PX_4)
        .gap(space::PX_8)
        .center_y()
        .radius(radius::CONTROL)
        .role("listitem")
        .label(name.to_string())
        .focusable(true)
        .hover_group()
        .cursor(Cursor::Pointer)
        .pointer_buttons([PointerButton::Primary, PointerButton::Middle])
        .drawn_rect_into(&row_rect)
        .on_hover_change(move |s: &mut App, inside, tx| {
            s.tabs_dropdown_row_hover(hover_t.clone(), hover_rect.get(), inside, tx);
        })
        .on_focus_change(move |s: &mut App, focused, _| {
            if focused {
                s.tabs_dropdown_row_focus(focus_t.clone(), focus_rect.get());
            }
        })
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if tx.button() == PointerButton::Middle {
                s.close_tab_in_dropdown(&press_t, false, tx);
                return;
            }
            s.tab_bar.clear_dropdown();
            s.close_layer(tx);
            s.activate_shelved(&press_t, tx);
            s.reconcile_tab_bar();
        })
        .on_key(move |s: &mut App, ev: &KeyEvent, tx| match (&ev.key, ev.mods) {
            (Key::Enter, m) if m == Mods::default() => {
                s.tab_bar.clear_dropdown();
                s.close_layer(tx);
                s.activate_shelved(&key_t, tx);
                s.reconcile_tab_bar();
                true
            }
            (Key::Text(ch), m) if m == Mods::default() && ch == " " => {
                s.tab_bar.clear_dropdown();
                s.close_layer(tx);
                s.activate_shelved(&key_t, tx);
                s.reconcile_tab_bar();
                true
            }
            (Key::Delete | Key::Backspace, m) if m == Mods::default() => {
                s.close_tab_in_dropdown(&key_t, true, tx);
                true
            }
            _ => false,
        })
        .child(name_row)
        .child(trailing);

    Highlight::menu(p).apply(r)
}

/// Floating non-interactive preview card beside the hovered dropdown row.
/// Renders the real window view using the exact same `NoteViewSpec` / `note_view::render` and
/// `canvas::nested_canvas_miniature` codepaths used by Canvas cards.
fn preview_card(
    v: V,
    tab: &Shelved,
    dropdown_rect: [f32; 4],
    row_rect: [f32; 4],
    panel_origin: (f32, f32),
) -> El {
    let p = v.p;
    let c = Roles::new(p);
    let margin = space::PX_12;

    let right_x = dropdown_rect[0] + dropdown_rect[2] + PREVIEW_GAP;
    let card_x = if right_x + PREVIEW_W <= v.vw - margin {
        right_x
    } else {
        (dropdown_rect[0] - PREVIEW_GAP - PREVIEW_W).max(margin)
    };
    let anchor_y = if row_rect[3] > 0.0 { row_rect[1] } else { dropdown_rect[1] + 45.0 };
    let card_y = (anchor_y - PREVIEW_ROW_OFFSET_Y).clamp(margin, (v.vh - PREVIEW_H - margin).max(margin));

    let inner_w = PREVIEW_W - 2.0 * space::PX_10;
    let inner_h = PREVIEW_H - 2.0 * space::PX_10;
    let content = preview_content(v, tab, inner_w, inner_h);

    let inner = el()
        .key("tabs-preview-inner")
        .w_full()
        .h_full()
        .radius(radius::CONTROL)
        .fill(c.bg)
        .border(border::HAIRLINE, c.hairline)
        .border_layout()
        .clip_rounded(radius::CONTROL)
        .inert()
        .child(content);

    popup_frame(el(), p)
        .key("tabs-preview-card")
        .absolute(card_x - panel_origin.0, card_y - panel_origin.1)
        .size(PREVIEW_W, PREVIEW_H)
        .padding(space::PX_10)
        .radius(radius::DIALOG)
        .paint_order(2)
        .role("region")
        .label("Tab preview")
        .inert()
        .child(inner)
}

/// Renders the real scaled-down view of `tab` using the exact Canvas-card rendering codepaths:
/// - Vault notes (`Shelved::Tab`): `NoteViewSpec::card` + `ui::note_view::render` (covering
///   `Source`, `Edit`, `Preview` Default/Typeset, `Map`, `Board` Columns/Dense/Strips/Lens,
///   and Locked/Missing cards identically to Canvas cards).
/// - Canvases (`Shelved::Canvas`): `ui::canvas::nested_canvas_miniature`.
/// - Attachments (`Shelved::Attachments`): scaled `ui::attachments::gallery`.
/// - Note-mode parked files (`Shelved::File`): locked placeholder or scaled `render_blocks_preview_for`.
fn preview_content(v: V, tab: &Shelved, inner_w: f32, inner_h: f32) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);

    match tab {
        Shelved::Tab(rel) => {
            let text_str = s.note_text_for_preview(tab).unwrap_or_default();
            let mode = s.note_mode_for_preview(rel, &text_str);
            let card_id = format!("tab-preview:{rel}");
            let mut spec = NoteViewSpec::card(
                card_id.clone(),
                rel.clone(),
                mode,
                None,
                [PREVIEW_VIRTUAL_W, PREVIEW_VIRTUAL_H],
            );
            spec.interactive = false;
            let scale = (inner_w / PREVIEW_VIRTUAL_W).min(inner_h / PREVIEW_VIRTUAL_H);

            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::ptr::from_ref(p).hash(&mut h);
            rel.hash(&mut h);
            (mode as u8).hash(&mut h);
            s.note_locked(rel).hash(&mut h);
            s.note_unlocked(rel).hash(&mut h);
            text_str.hash(&mut h);
            s.settings().size.hash(&mut h);
            s.settings().font.hash(&mut h);
            s.settings().code_font.hash(&mut h);
            let host_key = format!("tab-preview-host:{rel}");
            let live = rune::memo(host_key.clone(), h.finish(), || {
                el().key(host_key)
                    .size(PREVIEW_VIRTUAL_W, PREVIEW_VIRTUAL_H)
                    .child(super::note_view::render(v, &spec))
            });
            el().size(PREVIEW_VIRTUAL_W, PREVIEW_VIRTUAL_H)
                .scale(scale)
                .origin(0.0, 0.0)
                .inert()
                .child(live)
        }
        Shelved::Canvas(rel) => {
            super::canvas::nested_canvas_miniature(
                v,
                rel,
                format!("tab-preview-canvas:{rel}"),
                inner_w,
                inner_h,
                None,
            )
        }
        Shelved::Attachments => {
            let saved_cols = s.attachments.grid_cols.get();
            let att_v = V { vw: PREVIEW_VIRTUAL_W, vh: PREVIEW_VIRTUAL_H, ..v };
            let rendered = super::attachments::gallery(att_v);
            s.attachments.grid_cols.set(saved_cols);
            let scale = (inner_w / PREVIEW_VIRTUAL_W).min(inner_h / PREVIEW_VIRTUAL_H);
            el().size(PREVIEW_VIRTUAL_W, PREVIEW_VIRTUAL_H)
                .scale(scale)
                .origin(0.0, 0.0)
                .inert()
                .child(rendered)
        }
        Shelved::File(_) => {
            if s.shelved_locked(tab) {
                return col()
                    .w_full()
                    .h_full()
                    .center()
                    .gap(space::PX_6)
                    .child(icon(&icons::LOCK, 16.0).color(c.faint))
                    .child(label("Locked note", styles::small(), c.dim));
            }
            let Some(note_text) = s.note_text_for_preview(tab) else {
                return el().w_full().h_full();
            };
            let doc = crate::blocks::build(&note_text);
            let cap = doc.blocks.len().min(16);
            let scale = inner_w / PREVIEW_VIRTUAL_W;
            let rendered = super::preview::render_blocks_preview_for(
                v,
                &doc,
                &doc.blocks[..cap],
                PREVIEW_VIRTUAL_W - 48.0,
                None,
            );
            el().size(PREVIEW_VIRTUAL_W, PREVIEW_VIRTUAL_H)
                .px(24.0)
                .py(20.0)
                .scale(scale)
                .origin(0.0, 0.0)
                .inert()
                .child(rendered)
        }
    }
}
