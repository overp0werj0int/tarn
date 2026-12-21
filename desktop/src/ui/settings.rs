//! The settings sheet.

use rune::{Color, El, Key, ScrollSpec, Tx, col, el, row, text, text_input};

use super::V;
use super::components::{
    Hint, Button, ButtonVariant, Control, EmptyState, InputSize, SCROLL_FADE, SearchField, choice_pill, dialog_frame, faded,
    kbd, label, section_header, seg, segmented_sm, settings_seg, stepper, switch, tag_badge,
};
use super::layer::Card;
use super::tokens::{radius, size, space};
use super::{settings_mcp, settings_sync};
use crate::app::{App, FontSlot, SECS, Sec};
use super::styles::{self, literal, note, sans};
use crate::store::LineHeight;
use crate::theme::{self, EDITOR_FONTS};

/// Settings, a box in the middle of the window (`super::layer`).
pub(super) fn settings(v: V) -> Card {
    let p = v.p;
    let s = v.s;
    // The sections are tabs: Tab stops on the open one, and the arrow keys open the others.
    let mut tabs = col().key("set-tabs").gap(space::PX_2).role("tablist").focus_group();
    for (id, lbl) in SECS {
        let on = s.set_sec == id;
        let tab_key = format!("nav-{lbl}");
        let mut tab = row().key(tab_key.clone());
        // The open section's tab takes the focus, so no text field shows a caret unasked.
        if on {
            tab = tab.autofocus();
        }
        tabs = tabs.child(
            super::components::Selectable::selection(
                tab.h(size::MENU_ROW)
                    .px(space::PX_8)
                    .center_y()
                    .radius(radius::CONTROL)
                    .fill(if on { super::components::Highlight::active_fill(p) } else { Color::TRANSPARENT })
                    .hover(if on {
                        super::components::Highlight::active_hover_fill(p)
                    } else {
                        super::components::Highlight::active_fill(p)
                    })
                    .hover_group()
                    .role("tab")
                    .control(move |s: &mut App, _: &mut Tx| s.set_settings_sec(id))
                    .focus_selected(on)
                    .child(
                        label(
                            lbl,
                            if on { styles::control_medium() } else { styles::control() },
                            if on { p.ink } else { p.ink2 },
                        )
                        .group_color(p.ink),
                    ),
                p,
                super::tokens::Zone::Panel,
            ),
        );
    }
    let nav = col().key("set-nav").w(nav_w(v)).h_full().py(18.0).px(space::PX_10).fill(p.side).child(styles::caption("settings", false, p).px(space::PX_8).pb(space::PX_10)).child(tabs);
    let title = SECS.iter().find(|x| x.0 == s.set_sec).map_or("", |x| x.1);
    // Align the 14 pt × glyph inside its 28 pt target (7 pt right hitbox inset) flush with the
    // content column's right edge `pad(v)`.
    let close_pr = (pad(v) - 7.0).max(space::PX_8);
    let head = row()
        .key("set-head")
        .h(58.0)
        .w_full()
        .pl(pad(v))
        .pr(close_pr)
        .center_y()
        .justify_between()
        .child(label(title, styles::title(), p.ink))
        .child(super::components::IconButton::close(p, "set-close", "Close").on_press(|s: &mut App, tx: &mut Tx| s.close_layer(tx)));
    let body = match s.set_sec {
        Sec::Appearance => appearance(v),
        Sec::Editor => editor(v),
        Sec::Files => files(v),
        Sec::Sync => settings_sync::sync(v),
        Sec::Mcp => settings_mcp::mcp(v),
        Sec::Keys => keys(v),
    };
    let scroll = col()
        .key("set-scroll")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_margin(SCROLL_FADE)
        .child(faded("set", v.p.bg, col().key(format!("set-body-{title}")).w_full().px(pad(v)).pb(28.0).child(body)));
    let (set_enter, set_exit) = super::slide_transition_v(s.set_slide);
    let page = col()
        .key(format!("set-page:{}", s.set_gen))
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .fill(p.bg)
        .transition(set_enter)
        .child_exit(rune::Transition::none())
        .child(scroll);
    let stage = col()
        .key("set-stage")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .clip_soft(0.0)
        .child_exit(set_exit)
        .child(page);
    let content = col()
        .key("set-content")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(head)
        .child(stage);
    // Fixed height across sections so switching tabs never resizes the dialog. The shadow sits on
    // an outer box: a rounded clip would cut it off.
    let panel = dialog_frame(p, "settings-frame", Some(size::DIALOG_W_SETTINGS))
        .h(max_h(v))
        .child(
            row()
                .key("settings")
                .w_full()
                .h_full()
                .radius(radius::DIALOG)
                .clip_rounded(radius::DIALOG)
                .role("dialog")
                .label("Settings")
                .child(nav)
                .child(content),
        );
    Card { el: panel, plane: Some(col().px(space::DIALOG_MARGIN).pt((v.vh - max_h(v)) / 2.0).items_center()) }
}

/// The tallest the settings box grows: the window less a 24 point margin, up to 720 points.
fn max_h(v: V) -> f32 {
    (v.vh - space::DIALOG_MARGIN_BOTH).min(720.0)
}

/// Whether the window is small: the section list and the page's margins narrow in it.
fn small(v: V) -> bool {
    v.vw < size::NARROW_NOTE_W
}

/// The section list's width.
fn nav_w(v: V) -> f32 {
    if small(v) { 150.0 } else { 190.0 }
}

/// The page's side margin.
fn pad(v: V) -> f32 {
    if small(v) { space::PAD_DIALOG } else { space::PAD_DIALOG_WIDE }
}

/// The width of the settings body, for grids that fit columns to it.
pub fn body_width(v: V) -> f32 {
    (v.vw - space::DIALOG_MARGIN_BOTH).min(size::DIALOG_W_SETTINGS) - nav_w(v) - 2.0 * pad(v)
}

/// Whether a row stacks its control under its title and description: when the body is too
/// narrow for both side by side with a readable description.
pub fn stacked(v: V) -> bool {
    body_width(v) < 460.0
}

/// A settings row: a title and description on the left, a control on the right.
pub fn row_(v: V, key: &str, title: &str, desc: Option<&str>, control: El) -> El {
    let mut left = col().key("text").child(label(title, styles::row_title(), v.p.ink));
    if let Some(d) = desc {
        left = left.child(desc_text(v, d));
    }
    pair(v, key, left, control)
}

/// A settings row of `left` (its title and description) and `control`: side by side, or one
/// over the other when the body is narrow (`stacked`).
pub fn pair(v: V, key: &str, left: El, control: El) -> El {
    let r = if stacked(v) {
        col().gap(10.0).child(left.w_full()).child(control.self_start().max_w(body_width(v)))
    } else {
        row().gap(24.0).center_y().child(left.grow(1.0).shrink().min_w(0.0)).child(control)
    };
    r.key(key).w_full().py(16.0).border_sides([1.0, 0.0, 0.0, 0.0], v.p.line).border_layout()
}

pub fn desc_text(v: V, d: &str) -> El {
    text(d).font(super::styles::desc()).color(v.p.mute).wrap().mt(3.0).w_full()
}

/// A block with a title and description over its own content.
pub fn block(v: V, key: &str, title: &str, desc: Option<&str>) -> El {
    let p = v.p;
    let mut c = col().key(key).w_full().py(16.0).border_sides([1.0, 0.0, 0.0, 0.0], p.line).border_layout().child(label(title, super::styles::row_title(), p.ink));
    if let Some(d) = desc {
        c = c.child(desc_text(v, d));
    }
    c
}

fn appearance(v: V) -> El {
    let set = v.s.settings();
    let theme_seg = |id: &'static str, l: &str| seg(l, set.theme == id, move |s, _| s.set_theme(id));
    let prose_sys = theme::is_system_font(&set.preview_font);
    let prose_id = if prose_sys { "" } else { theme::pick(&theme::PROSE_FONTS, &set.preview_font).id };
    let prev = |f: &theme::FontChoice| {
        let id = f.id;
        seg(f.label, prose_id == id, move |s, _| s.settings_mut().preview_font = id.into())
    };
    let mode_desc = if theme::omarchy().is_some() {
        "Match system follows the light or dark mode of your Omarchy theme."
    } else {
        "Match system follows the light or dark setting of your OS."
    };
    col()
        .key("appearance")
        .w_full()
        .child(row_(v, "theme", "Mode", Some(mode_desc), settings_seg(v, "theme-seg", vec![theme_seg("light", "Light"), theme_seg("dark", "Dark"), theme_seg("system", "Match system")])))
        .child(theme_grid(v, false))
        .child(theme_grid(v, true))
        .child(accent_block(v))
        .child(row_(v, "prev-font", "Preview typeface", Some("Used when reading a note in preview."), settings_seg(v, "prev-seg", theme::PROSE_FONTS.iter().map(prev).collect())))
        .child(system_font_picker(v, FontSlot::Preview))
        .child(row_(
            v,
            "quiet-typing",
            "Quiet chrome while typing",
            Some("Fade surrounding chrome and hints while typing in zen mode or paragraph focus."),
            switch(v, "quiet-typing-switch", set.quiet_while_typing, "Quiet chrome while typing", |s, _| {
                let on = s.settings().quiet_while_typing;
                s.settings_mut().quiet_while_typing = !on;
                if !s.quiet_typing_enabled() {
                    s.wake_quiet_typing(false);
                }
            }),
        ))
        .child(row_(
            v,
            "outline-blur",
            "Outline blur",
            Some("Add a soft inner glow to selection outlines. Off keeps outlines crisp."),
            switch(v, "outline-blur-switch", set.outline_blur, "Outline blur", |s, _| {
                let on = s.settings().outline_blur;
                s.settings_mut().outline_blur = !on;
            }),
        ))
        .child(row_(
            v,
            "canvas-sketchy",
            "Canvas shapes and lines",
            Some("Draw shapes and lines on every canvas crisply or with a hand-drawn stroke."),
            settings_seg(
                v,
                "canvas-style",
                vec![
                    seg("Crisp", !set.canvas_sketchy, |s: &mut App, _| {
                        s.settings_mut().canvas_sketchy = false;
                    }),
                    seg("Hand-drawn", set.canvas_sketchy, |s: &mut App, _| {
                        s.settings_mut().canvas_sketchy = true;
                    }),
                ],
            ),
        ))
}

/// Inline searchable system font picker for Preview or Source mode (`P-MD-08`).
/// Built solely from canonical components (`Button`, `SearchField`, `segmented_sm`, `choice_pill`,
/// `tag_badge`, `EmptyState`), populated from off-thread `theme::system_fonts_loaded()`.
fn system_font_picker(v: V, slot: FontSlot) -> El {
    const MAX_SHOWN: usize = 80;
    let p = v.p;
    let s = v.s;
    let set = s.settings();
    let (slot_key, title, current_id, bundled_fallback) = match slot {
        FontSlot::Preview => ("prev-sys-font", "System preview font", set.preview_font.as_str(), "quattro"),
        FontSlot::Editor => ("ed-sys-font", "System editor font", set.font.as_str(), "quattro"),
    };
    let expanded = s.sys_font_picker == Some(slot);
    let requested = theme::system_font_name(current_id);
    let resolved = match slot {
        FontSlot::Preview => theme::resolve_prose_font(current_id),
        FontSlot::Editor => theme::resolve_editor_font(current_id),
    };
    let desc = match requested {
        Some(name) if resolved.is_system => format!("Using {name} (installed system font)."),
        Some(name) if theme::system_fonts_loaded().is_none() => format!("Loading {name}…"),
        Some(name) => format!("{name} is not installed on this device — falling back to {}.", resolved.label),
        None => "Pick any font installed on this device instead of the bundled typeface.".to_string(),
    };
    let mut actions = row().gap(space::PX_6).center_y();
    if requested.is_some() {
        actions = actions.child(
            Button::outline(p, format!("{slot_key}-reset"), "Use bundled")
                .sm()
                .on_press(move |s: &mut App, _| match slot {
                    FontSlot::Preview => s.settings_mut().preview_font = bundled_fallback.into(),
                    FontSlot::Editor => s.settings_mut().font = bundled_fallback.into(),
                }),
        );
    }
    actions = actions.child(
        Button::outline(p, format!("{slot_key}-toggle"), if expanded { "Hide" } else { "Choose…" })
            .sm()
            .on_press(move |s: &mut App, tx| s.toggle_system_font_picker(slot, tx)),
    );
    if !expanded {
        return row_(v, slot_key, title, Some(&desc), actions);
    }

    let mut content = col().key(format!("{slot_key}-panel")).w_full().gap(10.0).mt(12.0);
    match theme::system_fonts_loaded() {
        None => {
            content = content.child(label("Loading installed system fonts…", styles::desc(), p.mute));
        }
        Some(all) if all.is_empty() => {
            content = content.child(EmptyState::compact(p, format!("{slot_key}-none"), "No system fonts available.").el());
        }
        Some(all) => {
            let query_empty = s.sys_font_query.text.is_empty();
            let search = SearchField::framed(p, "sys-font-search-box", InputSize::Dialog, s.sys_font_query.focused)
                .clearable(!query_empty, "sys-font-search-clear", "Clear font filter", |s: &mut App, tx: &mut Tx| {
                    s.sys_font_query = rune::TextEdit::new("");
                    s.sys_font_query.focused = true;
                    tx.focus("sys-font-search", false);
                })
                .build(
                    text_input(&s.sys_font_query, super::styles::field())
                        .key("sys-font-search")
                        .single_line()
                        .grow(1.0)
                        .min_w(0.0)
                        .color(p.ink)
                        .hint("Filter installed fonts…", super::styles::placeholder_ink(p))
                        .caret(p.ink, p.sel)
                        .label("Filter installed system fonts")
                        .on_edit(|s: &mut App| &mut s.sys_font_query)
                        .on_input_key(|s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
                            if crate::keys::esc_again(ev, tx) {
                                return true;
                            }
                            if ev.key == Key::Escape && !s.sys_font_query.text.is_empty() {
                                s.sys_font_query = rune::TextEdit::new("");
                                s.sys_font_query.focused = true;
                                return true;
                            }
                            false
                        }),
                );
            let mono_only = s.sys_font_mono_only;
            let filter_seg = segmented_sm(
                p,
                "sys-font-kind",
                "Filter system fonts by kind",
                vec![
                    seg("All", !mono_only, |s, _| s.sys_font_mono_only = false).key("sys-font-kind-all"),
                    seg("Monospace", mono_only, |s, _| s.sys_font_mono_only = true).key("sys-font-kind-mono"),
                ],
            );
            let controls = if stacked(v) {
                col().w_full().gap(8.0).child(search).child(filter_seg.self_start())
            } else {
                row().w_full().gap(10.0).center_y().child(search.grow(1.0).min_w(0.0)).child(filter_seg)
            };
            content = content.child(controls);

            let filtered = theme::filter_system_fonts(all, &s.sys_font_query.text, mono_only);
            if filtered.is_empty() {
                content = content.child(EmptyState::compact(p, "sys-font-empty", "No matching system fonts.").el());
            } else {
                let total = filtered.len();
                let mut pills = row().key("sys-font-list").w_full().gap(8.0).flex_wrap().role("radiogroup").focus_group();
                for f in filtered.iter().take(MAX_SHOWN) {
                    let name = f.name;
                    let on = requested.is_some_and(|req| req.eq_ignore_ascii_case(name));
                    let mut pill = choice_pill(p, format!("sys-font-{slot_key}-{name}"), name, on, true, move |s: &mut App, _| {
                        let id = theme::system_font_id(name);
                        match slot {
                            FontSlot::Preview => s.settings_mut().preview_font = id,
                            FontSlot::Editor => s.settings_mut().font = id,
                        }
                    })
                    .child(label(name, note(theme::system_font_family(name), 13.0, 19.5), if on { p.ink } else { p.ink2 }));
                    if f.monospace {
                        pill = pill.child(tag_badge(p, "mono"));
                    }
                    pills = pills.child(pill);
                }
                let list_box = col()
                    .key("sys-font-scroll")
                    .w_full()
                    .max_h(210.0)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(pills);
                content = content.child(list_box);
                if total > MAX_SHOWN {
                    content = content.child(label(format!("Showing {MAX_SHOWN} of {total} fonts — type to filter."), styles::small(), p.mute));
                }
            }
        }
    }

    let head = pair(
        v,
        &format!("{slot_key}-head"),
        col().key("text").child(label(title, styles::row_title(), p.ink)).child(desc_text(v, &desc)),
        actions,
    );
    col().key(slot_key).w_full().child(head).child(content.pb(8.0))
}

/// The themes for light or dark mode as cards, each with a small picture of its colours.
fn theme_grid(v: V, dark: bool) -> El {
    let p = v.p;
    let s = v.s;
    let picked = s.theme_id(dark);
    let accent = s.settings().accent.clone();
    let mut items: Vec<(&'static str, &'static str)> = theme::THEMES.iter().filter(|t| t.dark == dark).map(|t| (t.id, t.name)).collect();
    // The Omarchy theme is one theme, so it sits in the list of its own mode.
    if theme::omarchy().is_some_and(|o| o.dark == dark) {
        items.push(("omarchy", "Omarchy"));
    }
    const THEME_CARD_H: f32 = 93.0;
    let cols = if body_width(v) >= 380.0 { 3 } else { 2 };
    let cw = ((body_width(v) - 10.0 * (cols as f32 - 1.0)) / cols as f32).floor();
    let slot = if dark { "dark" } else { "light" };
    let mut grid = col().key(format!("{slot}-themes")).w_full().gap(10.0).mt(14.0).role("radiogroup").focus_group();
    let card_border = crate::roles::mix(p.bg, p.ink, if p.dark { 0.16 } else { 0.18 });
    for chunk in items.chunks(cols) {
        let mut r = row().w_full().gap(10.0);
        for &(id, name) in chunk {
            let tp = theme::themed(id, dark, &accent);
            let on = picked == id;
            let pic_border = crate::roles::mix(tp.bg, tp.ink, if tp.dark { 0.18 } else { 0.16 });
            let picture = row()
                .key("picture")
                .w_full()
                .h(54.0)
                .radius(6.0)
                .fill(tp.bg)
                .border(1.0, pic_border)
                .border_layout()
                .clip_rounded(6.0)
                .child(el().w(20.0).h_full().fill(tp.side))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .px(10.0)
                        .pt(11.0)
                        .gap(6.0)
                        .child(el().w(44.0).h(5.0).radius(2.5).fill(tp.ink))
                        .child(el().w(62.0).h(4.0).radius(2.0).fill(tp.mute))
                        .child(row().gap(4.0).child(el().w(20.0).h(4.0).radius(2.0).fill(tp.acc)).child(el().w(28.0).h(4.0).radius(2.0).fill(tp.mark))),
                );
            let inner = col()
                .w_full()
                .gap(space::GAP_CONTROL)
                .child(picture)
                .child(label(name, if on { styles::control_medium() } else { styles::control() }, if on { p.ink } else { p.ink2 }).truncate());
            let card = super::components::choice_card(p, format!("theme-{slot}-{id}"), name, on, Some(card_border), move |s: &mut App, _: &mut Tx| {
                let set = s.settings_mut();
                if dark {
                    set.dark_theme = Some(id.into());
                } else {
                    set.light_theme = Some(id.into());
                }
                // A pick in the other mode's list switches to that mode, so the change shows.
                if set.theme != "system" {
                    set.theme = if dark { "dark".into() } else { "light".into() };
                }
            })
            .size(cw, THEME_CARD_H)
            .padding(space::PX_6)
            .pb(space::PX_8)
            .child(inner);
            r = r.child(card);
        }
        grid = grid.child(r);
    }
    let (title, desc) = if dark { ("Dark theme", "Used in dark mode.") } else { ("Light theme", "Used in light mode.") };
    block(v, &format!("{slot}-theme"), title, Some(desc)).child(grid)
}

/// The accent: the theme's own, a set of swatches, or any `#rrggbb` value.
fn accent_block(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let current = s.settings().accent.trim().to_lowercase();
    let own = theme::theme_pal(&s.theme_id(v.dark), v.dark).acc;
    let set_accent = |s: &mut App, hex: &str| {
        s.settings_mut().accent = hex.to_string();
        if let Some(e) = s.fields.get_mut("accent-hex") {
            e.replace_text(hex.to_string());
            let n = hex.len();
            e.set_selection(n, n);
        }
    };
    let mut swatches = row().key("swatches").w_full().gap(8.0).center_y().flex_wrap().role("radiogroup").focus_group();
    for &(hex, name) in theme::ACCENTS {
        let on = current == hex;
        if hex.is_empty() {
            swatches = swatches.child(
                choice_pill(p, "accent-theme", name, on, true, move |s: &mut App, _: &mut Tx| set_accent(s, ""))
                    .help(name)
                    .child(el().size(14.0, 14.0).radius(7.0).fill(own))
                    .child(label("Theme", if on { styles::control_medium() } else { styles::control() }, if on { p.ink } else { p.ink2 })),
            );
            continue;
        }
        let mut dot = el()
            .key(format!("accent-{}", name.to_lowercase()))
            .size(24.0, 24.0)
            .radius(12.0)
            .fill(theme::hex(hex))
            .label(name)
            .help(format!("{name} {hex}"))
            .choice(on, move |s: &mut App, _: &mut Tx| set_accent(s, hex));
        if on {
            dot = dot.box_shadow(rune::Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 4.0, color: p.ink2, inset: false }).box_shadow(rune::Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: p.bg, inset: false });
        }
        swatches = swatches.child(dot);
    }
    let typed = s.fields.get("accent-hex").map_or_else(|| current.clone(), |e| e.text.clone());
    let bad = !typed.trim().is_empty() && theme::parse_accent(&typed).is_none();
    let field = super::components::literal_field(v, "accent-hex", "Accent colour", current.clone(), "#7a4fba", false, bad, 120.0, |s, t| {
        let t = t.trim().to_lowercase();
        if t.is_empty() {
            s.settings_mut().accent = String::new();
        } else if theme::parse_accent(&t).is_some() {
            s.settings_mut().accent = if t.starts_with('#') { t } else { format!("#{t}") };
        }
    });
    let custom = row().key("accent-custom").gap(10.0).center_y().mt(12.0).child(label("Custom", styles::control(), p.ink2)).child(el().w(120.0).child(field));
    block(v, "accent", "Accent colour", Some("Links, tags, buttons and the selection use it.")).child(swatches.mt(14.0)).child(custom)
}

fn editor(v: V) -> El {
    let p = v.p;
    let set = v.s.settings();
    let editor_sys = theme::is_system_font(&set.font);
    let editor_id = if editor_sys { "" } else { theme::editor_font(&set.font).id };
    const FONT_CARD_H: f32 = 98.0;
    let mut cards = col().key("font-cards").w_full().gap(10.0).mt(14.0).role("radiogroup").focus_group();
    // As many columns as fit cards wide enough for their sample line, up to three.
    let cols = ((body_width(v) + 10.0) / 178.0).floor().clamp(1.0, 3.0) as usize;
    let card_w = (body_width(v) - 10.0 * (cols as f32 - 1.0)) / cols as f32;
    let mut card_row = row().w_full().gap(10.0);
    for (i, f) in EDITOR_FONTS.iter().enumerate() {
        let on = editor_id == f.id;
        let id = f.id;
        let inner = col()
            .w_full()
            .gap(space::GAP_CONTROL)
            .child(label(f.label, super::styles::small(), if on { p.acc } else { p.mute }))
            .child(label("## Field notes", note(f.family, 15.0, 22.5), p.ink))
            .child(label("Rain until 14:00.", note(f.family, 13.0, 19.5), p.ink2));
        let b = super::components::choice_card(p, format!("font-{id}"), f.label, on, None, move |s: &mut App, _: &mut Tx| {
            s.settings_mut().font = id.into();
        })
        .size(card_w, FONT_CARD_H)
        .pt(space::PX_12)
        .px(14.0)
        .pb(14.0)
        .child(inner);
        card_row = card_row.child(b);
        if i % cols == cols - 1 || i + 1 == EDITOR_FONTS.len() {
            cards = cards.child(std::mem::replace(&mut card_row, row().w_full().gap(10.0)));
        }
    }
    let code_id = theme::pick(&theme::CODE_FONTS, &set.code_font).id;
    let code = |f: &theme::FontChoice| {
        let id = f.id;
        seg(f.label, code_id == id, move |s: &mut App, tx: &mut Tx| {
            s.settings_mut().code_font = id.into();
            tx.set_font_families("Inter Variable", theme::pick(&theme::CODE_FONTS, id).name);
        })
    };
    let size = set.size;
    let size_ctl = stepper(
        p,
        "size-ctl",
        "size-down",
        "size-up",
        "size-label",
        format!("{size} px"),
        "Smaller",
        "Larger",
        size > crate::store::SIZE_MIN,
        size < crate::store::SIZE_MAX,
        |s: &mut App, tx: &mut Tx| {
            let n = (s.settings().size as i32 - 1).clamp(crate::store::SIZE_MIN as i32, crate::store::SIZE_MAX as i32) as u32;
            s.set_text_size(n, tx);
        },
        |s: &mut App, tx: &mut Tx| {
            let n = (s.settings().size as i32 + 1).clamp(crate::store::SIZE_MIN as i32, crate::store::SIZE_MAX as i32) as u32;
            s.set_text_size(n, tx);
        },
    );
    let lh_cur = set.line_height;
    let lh_opt = |step: LineHeight, key: &'static str| {
        seg(step.label(), lh_cur == step, move |s, _| s.settings_mut().line_height = step).key(key)
    };
    let lh_ctl = settings_seg(
        v,
        "set-line-height",
        vec![
            lh_opt(LineHeight::Compact, "set-line-height-compact"),
            lh_opt(LineHeight::Default, "set-line-height-default"),
            lh_opt(LineHeight::Relaxed, "set-line-height-relaxed"),
        ],
    )
    .label("Line height");
    let width = |id: &'static str, l: &str| seg(l, set.width == id, move |s, _| s.settings_mut().width = id.into());
    let mut c = col()
        .key("editor-set")
        .w_full()
        .child(block(v, "font", "Editor font", Some("The font of a note in source mode.")).child(cards))
        .child(system_font_picker(v, FontSlot::Editor))
        .child(row_(v, "code-font", "Code font", Some("Code blocks and inline code, in both modes."), settings_seg(v, "code-seg", theme::CODE_FONTS.iter().map(code).collect())))
        .child(row_(v, "size", "Font size", Some("The size of the note's text. Headings and code scale with it."), size_ctl))
        .child(row_(v, "line-height", "Line height", Some("Vertical spacing between lines in preview and source mode."), lh_ctl))
        .child(row_(v, "width", "Line width", Some("Readable keeps lines to about 72 characters."), settings_seg(v, "width-seg", vec![width("readable", "Readable"), width("full", "Full width")])));
    type Get = fn(&crate::store::Settings) -> bool;
    type Set = fn(&mut crate::store::Settings);
    let toggles: [(&str, &str, &str, Get, Set); 5] = [
        ("toolbar", "Formatting toolbar", "Buttons for bold, links, lists and images above the note.", |s| s.toolbar, |s| s.toolbar = !s.toolbar),
        ("spell", "Spell check", "Underline misspelled words while you type.", |s| s.spellcheck, |s| s.spellcheck = !s.spellcheck),
        ("lists", "Continue lists", "Pressing Enter in a list starts the next item.", |s| s.continue_lists, |s| s.continue_lists = !s.continue_lists),
        ("dim", "Paragraph focus", "Only the paragraph you are writing stays at full strength.", |s| s.paragraph_focus, |s| s.paragraph_focus = !s.paragraph_focus),
        ("typewriter", "Typewriter scrolling", "Keeps the line you are typing at the middle of the window.", |s| s.typewriter_scroll, |s| s.typewriter_scroll = !s.typewriter_scroll),
    ];
    for (key, t, d, get, flip) in toggles {
        c = c.child(row_(v, key, t, Some(d), switch(v, &format!("{key}-switch"), get(set), t, move |s, _| flip(s.settings_mut()))));
    }
    c
}

fn files(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let path = s.vault.as_ref().map_or(String::new(), |x| crate::store::tilde(&x.path));
    let loc = pair(
        v,
        "location",
        col().key("text").child(label("Folder location", styles::row_title(), p.ink)).child(text(path).font(literal(styles::scale::MONO_SM)).color(p.mute).wrap().wrap_anywhere().mt(4.0).w_full()),
        Button::outline(p, "switch", "Switch folder…").on_press(|s, tx| s.go_welcome(tx)),
    );
    let upd = s.settings().update_links;
    let al = s.settings().auto_lock_mins;
    let al_opt = |mins: u32, lbl: &str| seg(lbl, al == mins, move |s, _| s.settings_mut().auto_lock_mins = mins);
    let te = s.settings().trash_expiry_days;
    let te_opt = |days: u16, key: &'static str, lbl: &str| {
        seg(lbl, te == days, move |s, _| s.set_trash_expiry_days(days)).key(key)
    };
    let inv = s.attachments_inventory();
    let unlinked_n = inv.unlinked_count;
    let clean_desc = if s.note_mode() {
        "Available when editing a notes folder.".to_string()
    } else if unlinked_n == 0 {
        "Every file in Attachments/ is referenced by a note or Trash.".to_string()
    } else {
        format!(
            "{} not referenced by any note or Trash. Cleaned files move to .trash/ for recovery.",
            crate::attachments::format_bytes(inv.unlinked_bytes),
        )
    };
    let clean_btn = if s.note_mode() || unlinked_n == 0 {
        Button::outline(p, "set-clean-attachments", "Clean unused attachments (0)")
            .disabled(true)
            .el()
    } else if s.attachments.clean_armed() {
        let noun = if unlinked_n == 1 { "attachment" } else { "attachments" };
        Button::new(p, "set-clean-attachments", format!("Confirm clean ({unlinked_n})?"))
            .variant(ButtonVariant::ArmedDestructive)
            .aria_label(format!("Confirm move {unlinked_n} unused {noun} to trash"))
            .help("Click again to move unreferenced attachments into .trash/")
            .on_press(|s: &mut App, tx| s.clean_unused_attachments_press(tx))
    } else {
        Button::destructive(p, "set-clean-attachments", format!("Clean unused attachments ({unlinked_n})"))
            .help("Move unreferenced attachments into .trash/ for safe recovery")
            .on_press(|s: &mut App, tx| s.clean_unused_attachments_press(tx))
    };
    col()
        .key("files-set")
        .w_full()
        .child(loc)
        .child(row_(
            v,
            "links",
            "Update links when renaming",
            Some("Rewrites [[links]] in other notes so they still point to the renamed file."),
            switch(v, "links-switch", upd, "Update links when renaming", |s, _| {
                let u = s.settings().update_links;
                s.settings_mut().update_links = !u;
            }),
        ))
        .child(row_(
            v,
            "autolock",
            "Auto-lock unlocked notes",
            Some("Re-locks unlocked notes after a period of inactivity."),
            settings_seg(v, "set-autolock", vec![al_opt(0, "Off"), al_opt(5, "5m"), al_opt(15, "15m"), al_opt(30, "30m")]),
        ))
        .child(row_(
            v,
            "trash-expiry",
            "Trash auto-expiry",
            Some("Automatically remove items from .trash after the chosen number of days."),
            settings_seg(
                v,
                "set-trash-expiry",
                vec![
                    te_opt(0, "set-trash-expiry-off", "Off"),
                    te_opt(7, "set-trash-expiry-7d", "7d"),
                    te_opt(14, "set-trash-expiry-14d", "14d"),
                    te_opt(30, "set-trash-expiry-30d", "30d"),
                ],
            )
            .label("Trash auto-expiry"),
        ))
        .child(row_(v, "clean-attachments", "Unused attachments", Some(&clean_desc), clean_btn))
        .child(row_(
            v,
            "sample",
            "Sample notes",
            Some("Create a fresh Field Notes (sample) folder without overwriting your existing notes."),
            Button::outline(p, "restore", "Restore").on_press(|s, tx| s.reset_sample(tx)),
        ))
}

struct ShortcutGroup {
    ctx: crate::keymap::Ctx,
    title: &'static str,
    keywords: &'static str,
}

const SHORTCUT_GROUPS: &[ShortcutGroup] = &[
    ShortcutGroup { ctx: crate::keymap::Ctx::Global, title: "Everywhere", keywords: "global everywhere app window" },
    ShortcutGroup { ctx: crate::keymap::Ctx::Reader, title: "In preview", keywords: "reader preview read" },
    ShortcutGroup { ctx: crate::keymap::Ctx::Writer, title: "In the editor", keywords: "writer source editor write" },
    ShortcutGroup { ctx: crate::keymap::Ctx::Sheet, title: "In the edit sheet", keywords: "sheet edit sheet modal" },
    ShortcutGroup { ctx: crate::keymap::Ctx::Map, title: "In the map", keywords: "map mindmap canvas" },
    ShortcutGroup { ctx: crate::keymap::Ctx::MapEdit, title: "Naming a map node", keywords: "mapedit map edit inline node naming" },
    ShortcutGroup { ctx: crate::keymap::Ctx::Board, title: "On the board", keywords: "board kanban card column" },
    ShortcutGroup { ctx: crate::keymap::Ctx::Find, title: "In find", keywords: "find search replace match" },
    ShortcutGroup { ctx: crate::keymap::Ctx::Palette, title: "In the palette", keywords: "palette command quick switcher" },
    ShortcutGroup { ctx: crate::keymap::Ctx::Field, title: "In name fields", keywords: "field rename input" },
    ShortcutGroup { ctx: crate::keymap::Ctx::Help, title: "In keyboard help", keywords: "help shortcuts" },
];

const SIDEBAR_TITLE: &str = "Sidebar & Open shelf";
const SIDEBAR_KEYWORDS: &str = "sidebar open shelf tree lists outline tabs";

/// Reference shortcuts for sidebar tree, Open shelf, and outline focus groups.
const SIDEBAR_KEYS: &[(&str, &[&str])] = &[
    ("Move selection", &["Up", "Down"]),
    ("First / last row", &["Home", "End"]),
    ("Expand or collapse folder / tab outline", &["Right", "Left"]),
    ("Open focused row", &["Enter", "Space"]),
    ("Rename focused note in tree", &["F2"]),
    ("Move focused tab up / down", &["Alt+Up", "Alt+Down"]),
    ("Close focused tab in Open shelf", &["Delete", "Backspace"]),
    ("Row context menu", &["Shift+F10"]),
    ("Return keyboard to note", &["Esc"]),
];

fn shortcut_query_words(q: &str) -> Vec<String> {
    q.split_whitespace().map(str::to_lowercase).collect()
}

fn filter_group_actions(km: &crate::keymap::Overrides, group: &ShortcutGroup, words: &[String]) -> Vec<&'static crate::keymap::Action> {
    use crate::keymap::{self, Status};
    keymap::TABLE
        .iter()
        .filter(|a| a.ctx.first() == Some(&group.ctx) && !matches!(a.status, Status::Deferred | Status::Dropped) && a.id != "app.escape")
        .filter(|a| {
            if words.is_empty() {
                return true;
            }
            let hay = [group.title, group.keywords, a.name, a.id]
                .into_iter()
                .map(str::to_string)
                .chain(km.chords(a.id).into_iter().map(str::to_string))
                .chain(km.display_labels(a.id))
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

fn filter_sidebar_shortcuts(words: &[String]) -> Vec<(usize, &'static str, &'static [&'static str])> {
    SIDEBAR_KEYS
        .iter()
        .enumerate()
        .filter(|&(_, &(name, chords))| {
            if words.is_empty() {
                return true;
            }
            let hay = [SIDEBAR_TITLE, SIDEBAR_KEYWORDS, name]
                .into_iter()
                .map(str::to_string)
                .chain(chords.iter().flat_map(|ch| [(*ch).to_string(), crate::keymap::label_of(ch)]))
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .map(|(i, &(name, chords))| (i, name, chords))
        .collect()
}

fn keys(v: V) -> El {
    use crate::keymap;
    let p = v.p;
    let km = &v.s.keymap;
    let editing = v.s.key_edit.as_ref();
    let path_note = crate::store::keybindings_path()
        .map(|pp| format!("Saved in {}. Click any shortcut to rebind it.", crate::store::tilde(&pp)))
        .unwrap_or_else(|| "Click any shortcut to rebind it.".to_string());
    let reset_all = if km.is_empty() {
        el()
    } else {
        Button::outline(p, "keys-reset-all", "Reset all").sm().on_press(|s: &mut App, _: &mut Tx| s.reset_all_key_bindings())
    };
    let mut c = col().key("keys").w_full().child(row_(v, "keybindings-head", "Keybindings", Some(&path_note), reset_all));
    let query_empty = v.s.keys_query.text.is_empty();
    let search_bar = SearchField::framed(p, "keys-search-box", InputSize::Dialog, v.s.keys_query.focused)
        .clearable(!query_empty, "keys-search-clear", "Clear shortcut filter", |s: &mut App, tx: &mut Tx| {
            s.keys_query = rune::TextEdit::new("");
            s.keys_query.focused = true;
            tx.focus("keys-search", false);
        })
        .build(
            text_input(&v.s.keys_query, super::styles::field())
                .key("keys-search")
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(p.ink)
                .hint("Filter shortcuts by name, group, or key…", super::styles::placeholder_ink(p))
                .caret(p.ink, p.sel)
                .label("Filter shortcuts")
                .on_edit(|s: &mut App| &mut s.keys_query)
                .on_input_change(|s: &mut App, _| {
                    s.key_edit = None;
                })
                .on_input_key(|s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
                    if crate::keys::esc_again(ev, tx) {
                        return true;
                    }
                    if ev.key == Key::Escape && !s.keys_query.text.is_empty() {
                        s.keys_query = rune::TextEdit::new("");
                        s.keys_query.focused = true;
                        return true;
                    }
                    false
                }),
        );
    c = c.child(el().w_full().pb(6.0).child(search_bar));

    let words = shortcut_query_words(&v.s.keys_query.text);
    let mut total_shown = 0usize;
    for group in SHORTCUT_GROUPS {
        let title = group.title;
        let shown = filter_group_actions(km, group, &words);
        if shown.is_empty() {
            continue;
        }
        total_shown += shown.len();
        c = c.child(section_header(p, title, false).key(format!("keys-{title}")).pt(18.0).pb(6.0));
        for a in shown {
            let id = a.id;
            let mouse_only = a.default_chords().iter().all(|s| s.contains("click"));
            let is_editing = editing.is_some_and(|e| e.action_id == id);
            let err = editing.filter(|e| e.action_id == id).and_then(|e| e.error.as_deref());
            let custom = km.is_custom(id);
            let mut left = col().grow(1.0).shrink().min_w(0.0).gap(2.0);
            let mut title_row = row().gap(space::PX_6).center_y().child(label(a.name, styles::control(), p.ink).wrap().shrink().min_w(0.0));
            if custom {
                title_row = title_row.child(tag_badge(p, "custom"));
            }
            left = left.child(title_row);
            if let Some(msg) = err {
                left = left.child(super::components::error_line(p, msg));
            }
            let right = if is_editing {
                let rec_key = format!("key-rec-{id}");
                row()
                    .gap(6.0)
                    .center_y()
                    .child(
                        super::components::Selectable::selection(
                            row()
                                .key(rec_key)
                                .h(26.0)
                                .px(10.0)
                                .center_y()
                                .radius(6.0)
                                .fill(p.soft)
                                .border(1.0, p.acc)
                                .focusable(true)
                                .role("button")
                                .label(format!("Recording shortcut for {}", a.name))
                                .child(label("Press shortcut…", styles::control_medium(), p.acc)),
                            p,
                            super::tokens::Zone::Chrome,
                        ),
                    )
                    .child(Button::outline(p, format!("key-clear-{id}"), "Clear").sm().on_press(move |s: &mut App, _: &mut Tx| s.clear_key_binding(id)))
                    .child(Button::outline(p, format!("key-cancel-{id}"), "Cancel").sm().on_press(|s: &mut App, _: &mut Tx| s.cancel_key_edit()))
            } else {
                let mut chips = row().gap(5.0).center_y().flex_wrap();
                let labels = km.display_labels(id);
                if labels.is_empty() {
                    chips = chips.child(label("Unbound", sans(12.0, 400.0), p.mute));
                } else {
                    let sep = if labels.len() == 2 { "or" } else { "," };
                    for (idx, kb) in labels.into_iter().enumerate() {
                        if idx > 0 {
                            chips = chips.child(text(sep).font(styles::small()).color(p.mute));
                        }
                        chips = chips.child(kbd(p, kb));
                    }
                }
                let trigger = if mouse_only {
                    chips
                } else {
                    let edit_key = format!("key-edit-{id}");
                    super::components::Highlight::chrome(p, super::tokens::Zone::Chrome)
                        .key(edit_key.clone())
                        .apply(
                            chips
                                .key(edit_key)
                                .px(space::PX_6)
                                .py(3.0)
                                .radius(radius::CONTROL)
                                .role("button")
                                .label(format!("Change shortcut for {}", a.name))
                                .help("Click to rebind")
                                .control(move |s: &mut App, tx: &mut Tx| s.start_key_edit(id, tx)),
                        )
                };
                let mut r = row().gap(6.0).center_y().child(trigger);
                if custom {
                    r = r.child(Button::outline(p, format!("key-reset-{id}"), "Reset").sm().on_press(move |s: &mut App, _: &mut Tx| s.reset_key_binding(id)));
                } else if !mouse_only {
                    // Compensate the click-to-rebind hover pill's right padding so keycaps sit flush with the column grid.
                    r = r.mr(-space::PX_6);
                }
                r
            };
            c = c.child(
                row()
                    .key(format!("key-{id}"))
                    .w_full()
                    .gap(16.0)
                    .py(10.0)
                    .center_y()
                    .justify_between()
                    .border_sides([1.0, 0.0, 0.0, 0.0], p.line)
                    .border_layout()
                    .child(left)
                    .child(right),
            );
        }
    }
    let sb_shown = filter_sidebar_shortcuts(&words);
    if !sb_shown.is_empty() {
        total_shown += sb_shown.len();
        c = c.child(section_header(p, SIDEBAR_TITLE, false).key("keys-sidebar").pt(18.0).pb(6.0));
        for (i, name, chords) in sb_shown {
            let mut chips = row().gap(5.0).center_y().flex_wrap();
            for ch in chords {
                chips = chips.child(kbd(p, keymap::label_of(ch)));
            }
            c = c.child(
                row()
                    .key(format!("key-sidebar-{i}"))
                    .w_full()
                    .gap(16.0)
                    .py(10.0)
                    .center_y()
                    .justify_between()
                    .border_sides([1.0, 0.0, 0.0, 0.0], p.line)
                    .border_layout()
                    .child(label(name, styles::control(), p.ink).wrap().shrink().min_w(0.0))
                    .child(chips),
            );
        }
    }
    if total_shown == 0 {
        c = c.child(EmptyState::compact(p, "keys-empty", "No matching shortcuts.").el());
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{Ctx, Overrides, Status, TABLE};

    #[test]
    fn every_live_action_is_exposed_in_settings_shortcuts() {
        let km = Overrides::default();
        let shown: Vec<&str> = SHORTCUT_GROUPS
            .iter()
            .flat_map(|g| filter_group_actions(&km, g, &[]).into_iter().map(|a| a.id))
            .collect();
        let missing: Vec<&str> = TABLE
            .iter()
            .filter(|a| !matches!(a.status, Status::Deferred | Status::Dropped) && a.id != "app.escape")
            .filter(|a| !shown.contains(&a.id))
            .map(|a| a.id)
            .collect();
        assert!(missing.is_empty(), "live actions missing from Settings -> Shortcuts: {missing:?}");
        for ctx in [Ctx::Global, Ctx::Reader, Ctx::Writer, Ctx::Sheet, Ctx::Map, Ctx::MapEdit, Ctx::Board, Ctx::Find, Ctx::Palette, Ctx::Field, Ctx::Help] {
            assert!(SHORTCUT_GROUPS.iter().any(|g| g.ctx == ctx), "missing Settings -> Shortcuts group for {ctx:?}");
        }
    }

    #[test]
    fn shortcut_filter_matches_contexts_multi_word_queries_and_secondary_chords() {
        let km = Overrides::default();
        let ids_for = |q: &str| -> Vec<&'static str> {
            let words = shortcut_query_words(q);
            SHORTCUT_GROUPS
                .iter()
                .flat_map(|g| filter_group_actions(&km, g, &words).into_iter().map(|a| a.id))
                .collect()
        };

        assert!(ids_for("global").contains(&"app.command-palette"));
        assert_eq!(ids_for("sheet save"), vec!["sheet.save"]);
        assert!(ids_for("find next").contains(&"find.next"));
        assert!(ids_for("find next").contains(&"reader.find-next"));
        assert!(ids_for("palette").contains(&"palette.run"));
        assert!(ids_for("mapedit commit").contains(&"mapedit.commit"));
        assert!(ids_for("f3").contains(&"reader.find-next"));
        assert!(ids_for("ctrl+g").contains(&"writer.find-next"));
        assert!(ids_for("pagedown").contains(&"reader.page-down"));
        assert!(ids_for("ctrl+pagedown").contains(&"app.next-tab"));
        assert!(ids_for("ctrl+pageup").contains(&"app.previous-tab"));
        assert!(ids_for("shift+f10").contains(&"reader.block-menu"));

        let sb_lists = filter_sidebar_shortcuts(&shortcut_query_words("lists"));
        assert_eq!(sb_lists.len(), SIDEBAR_KEYS.len());
        let sb_rename = filter_sidebar_shortcuts(&shortcut_query_words("sidebar rename"));
        assert_eq!(sb_rename.len(), 1);
        assert_eq!(sb_rename[0].1, "Rename focused note in tree");
    }

    #[test]
    fn settings_exposes_line_height_steps_and_system_font_picker() {
        let mut rt = rune::Runtime::new(
            crate::app::init(),
            crate::ui::view,
            (1200.0, 820.0),
            rune::Env { system_dark: false, scale: 1.0 },
        );
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| {
            s.open_settings(tx);
            s.set_settings_sec(Sec::Editor);
        });
        rt.frame(1.0 / 60.0);

        let has_key = |rt: &rune::Runtime<App>, k: &str| {
            rt.elements().iter().any(|e| e.key.as_deref() == Some(k) && !e.exiting)
        };
        let click_key = |rt: &mut rune::Runtime<App>, k: &str| {
            let rect = rt
                .elements()
                .iter()
                .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
                .map(|e| e.rect)
                .unwrap_or_else(|| panic!("missing element key {k}"));
            let (x, y) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };

        assert!(has_key(&rt, "set-line-height"), "Editor settings must mount set-line-height settings_seg");
        assert!(has_key(&rt, "set-line-height-compact"));
        assert!(has_key(&rt, "set-line-height-default"));
        assert!(has_key(&rt, "set-line-height-relaxed"));
        assert_eq!(rt.state.settings().line_height, LineHeight::Default);

        click_key(&mut rt, "set-line-height-relaxed");
        assert_eq!(rt.state.settings().line_height, LineHeight::Relaxed);
        click_key(&mut rt, "set-line-height-compact");
        assert_eq!(rt.state.settings().line_height, LineHeight::Compact);
        click_key(&mut rt, "set-line-height-default");
        assert_eq!(rt.state.settings().line_height, LineHeight::Default);

        // System font picker expands in Editor and Appearance without blocking UI
        assert!(has_key(&rt, "ed-sys-font-toggle"));
        click_key(&mut rt, "ed-sys-font-toggle");
        assert_eq!(rt.state.sys_font_picker, Some(FontSlot::Editor));

        rt.update(|s, _| s.set_settings_sec(Sec::Appearance));
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.update(|_, tx| tx.scroll_to_instant("set-scroll", 0.0, 9999.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.sys_font_picker, None);
        assert!(has_key(&rt, "prev-sys-font-toggle"));
        click_key(&mut rt, "prev-sys-font-toggle");
        assert_eq!(rt.state.sys_font_picker, Some(FontSlot::Preview));
    }

    #[test]
    fn settings_appearance_toggles_outline_blur() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-set-outline-blur-{}", std::process::id()));
        let (mut rt, _) = crate::bench::open(&dir, "# Note\n", crate::app::Mode::Source);
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| {
            s.open_settings(tx);
            s.set_settings_sec(Sec::Appearance);
        });
        rt.frame(crate::bench::DT);
        rt.update(|_, tx| tx.scroll_to_instant("set-scroll", 0.0, 9999.0));
        rt.frame(crate::bench::DT);

        let click_key = |rt: &mut rune::Runtime<App>, k: &str| {
            let rect = rt
                .elements()
                .iter()
                .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
                .map(|e| e.rect)
                .unwrap_or_else(|| panic!("missing element key {k}"));
            let (x, y) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(crate::bench::DT);
        };

        assert!(!rt.state.settings().outline_blur);
        assert!(!crate::ui::components::highlight::outline_blur());

        click_key(&mut rt, "outline-blur-switch");
        assert!(rt.state.settings().outline_blur);
        assert!(crate::ui::components::highlight::outline_blur());

        click_key(&mut rt, "outline-blur-switch");
        assert!(!rt.state.settings().outline_blur);
        assert!(!crate::ui::components::highlight::outline_blur());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
