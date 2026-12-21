//! Live native Rune component gallery (`tarn --components` / `--scene components`, `P-ENG-08`).
//!
//! Renders Tarn's real canonical components from `ui/components/` directly on Rune so GPU
//! rendering, contrast, elevation, typography, and interactive state transitions can be verified
//! live in both Light and Dark themes.

use rune::{El, TextEdit, Tx, col, el, icon, row, text, text_input};

use super::V;
use super::components::{
    Hint, Button, ButtonSize, CheckboxSize, DiffLineKind, DiffRow, DiffView, EmptyState, IconButton,
    IconButtonSize, InputSize, Keycap, MiniCard, ProgressRailSize, SearchField, SegmentedSize, Selectable, TagBadge,
    TagTone, ToggleKind, UndoRow, checkbox_box_sized, checkbox_control, choice_card, choice_pill, count_pill, dialog_frame,
    diff_line_colors, error_line, input_frame, kbd, key_hint, label, mini_bar, mini_button, mono_box, panel_card,
    panel_scroll, popup_frame, progress_dot, progress_summary, section_header, seg, segmented,
    segmented_progress_rail, segmented_sm, status_dot, status_toggle, stepper, switch, toast_bar,
};
use super::icons::{CHECK, COPY, EXPAND, EYE, FILE_TEXT, FOLDER, PENCIL, PLUS, SEARCH, TAG, TRASH};
use super::styles;
use super::tokens::{Elevation, Zone, radius, space};
use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;

/// Renders a single specimen section card with a canonical uppercase `section_header`.
fn specimen_card(p: &Pal, key: &str, title: &str, subtitle: &str, body: El) -> El {
    let head = col()
        .gap(space::PX_4)
        .child(section_header(p, title, false))
        .child(text(subtitle).font(styles::desc()).color(p.mute).wrap());
    let inner = col().w_full().padding(space::PX_16).gap(space::GAP_GROUP).child(head).child(body);
    panel_card(p, key, Elevation::Card, inner).w_full().bg_or_transparent(p)
}

trait CardSurface {
    fn bg_or_transparent(self, p: &Pal) -> El;
}

impl CardSurface for El {
    fn bg_or_transparent(self, p: &Pal) -> El {
        self.fill(p.bg)
    }
}

fn sub_label(p: &Pal, caption: &str) -> El {
    label(caption, styles::small(), p.mute)
}

/// Top header bar with title, interactive Light/Dark/System theme switcher, and press counter.
fn header_bar(v: V) -> El {
    let p = v.p;
    let theme = v.s.persist.settings.theme.as_str();
    let theme_seg = segmented_sm(
        p,
        "gallery-theme-seg",
        "Theme",
        vec![
            seg("Light", theme == "light", |s: &mut App, _: &mut Tx| {
                s.persist.settings.theme = "light".into();
                if s.palette(false).dark {
                    s.persist.settings.light_theme = Some("paper".into());
                }
            })
            .key("gallery-theme-light"),
            seg("Dark", theme == "dark", |s: &mut App, _: &mut Tx| {
                s.persist.settings.theme = "dark".into();
                if !s.palette(true).dark {
                    s.persist.settings.dark_theme = Some("ink".into());
                }
            })
            .key("gallery-theme-dark"),
            seg("System", theme != "light" && theme != "dark", |s: &mut App, _: &mut Tx| {
                s.persist.settings.theme = "system".into();
            })
            .key("gallery-theme-system"),
        ],
    );

    let mode_tag = TagBadge::new(p, if v.dark { "Dark surface" } else { "Light surface" })
        .key("gallery-surface-badge")
        .tone(TagTone::Accent)
        .el();

    let count_badge = count_pill(p, "gallery-press-count", v.s.gallery.press_count);

    let toast_btn = Button::outline(
        p,
        "gallery-toggle-toast",
        if v.s.gallery.show_toast { "Hide toast" } else { "Show toast" },
    )
    .sm()
    .on_press(|s: &mut App, _: &mut Tx| s.gallery.show_toast = !s.gallery.show_toast);

    col()
        .key("gallery-header")
        .w_full()
        .fill(p.bg)
        .child(
            row()
                .w_full()
                .px(space::PX_24)
                .py(space::PX_12)
                .gap(space::GAP_GROUP)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(space::PX_2)
                        .child(text("Tarn Component Gallery").font(styles::title()).color(p.ink))
                        .child(
                            text("Live Rune specimens backed by ui/components/, ui/tokens.rs, and ui/styles.rs")
                                .font(styles::desc())
                                .color(p.mute),
                        ),
                )
                .child(mode_tag)
                .child(row().gap(space::PX_6).center_y().child(sub_label(p, "Clicks")).child(count_badge))
                .child(toast_btn)
                .child(theme_seg),
        )
        .child(el().w_full().h(1.0).fill(p.line))
}

fn buttons_section(v: V) -> El {
    let p = v.p;
    let md_row = row()
        .gap(space::GAP_CONTROL)
        .center_y()
        .wrap()
        .child(Button::primary(p, "gallery-btn-primary", "Primary").on_press(|s, _| s.gallery.press_count += 1))
        .child(Button::outline(p, "gallery-btn-outline", "Outline").on_press(|s, _| s.gallery.press_count += 1))
        .child(Button::ghost(p, "gallery-btn-ghost", "Ghost").on_press(|s, _| s.gallery.press_count += 1))
        .child(
            Button::ghost_accent(p, "gallery-btn-ghost-accent", "Ghost accent")
                .on_press(|s, _| s.gallery.press_count += 1),
        )
        .child(Button::pill(p, "gallery-btn-pill", "Pill action").on_press(|s, _| s.gallery.press_count += 1))
        .child(
            Button::destructive(p, "gallery-btn-destructive", "Delete")
                .on_press(|s, _| s.gallery.press_count += 1),
        );

    let sm_row = row()
        .gap(space::GAP_CONTROL)
        .center_y()
        .wrap()
        .child(
            Button::primary(p, "gallery-btn-sm-primary", "Primary Sm")
                .size(ButtonSize::Sm)
                .on_press(|s, _| s.gallery.press_count += 1),
        )
        .child(
            Button::outline(p, "gallery-btn-sm-outline", "Outline Sm")
                .sm()
                .on_press(|s, _| s.gallery.press_count += 1),
        )
        .child(
            Button::primary(p, "gallery-btn-disabled", "Disabled")
                .sm()
                .disabled(true)
                .on_press(|_, _| {}),
        )
        .child(
            Button::primary(p, "gallery-btn-busy", "Syncing…")
                .sm()
                .busy(true)
                .on_press(|_, _| {}),
        );

    specimen_card(
        p,
        "gallery-sec-buttons",
        "Buttons",
        "Canonical Button variants locked to Md (32 pt) and Sm (24 pt), plus Disabled and Busy states.",
        col()
            .gap(space::GAP_CONTROL)
            .child(sub_label(p, "Md · 32 pt"))
            .child(md_row)
            .child(sub_label(p, "Sm · 24 pt & states"))
            .child(sm_row),
    )
}

fn icon_buttons_and_minibar_section(v: V) -> El {
    let p = v.p;
    let active = v.s.gallery.toggle_active;

    let sm_icons = row()
        .gap(space::GAP_CONTROL)
        .center_y()
        .child(
            IconButton::new(p, "gallery-ib-sm-rest", &PLUS, "New item (Sm 24 pt)")
                .size(IconButtonSize::Sm)
                .on_press(|s, _| s.gallery.press_count += 1),
        )
        .child(
            IconButton::new(p, "gallery-ib-sm-toggle", &EYE, "Active toggle")
                .size(IconButtonSize::Sm)
                .toggle(ToggleKind::Switch(active))
                .on_press(|s, _| s.gallery.toggle_active = !s.gallery.toggle_active),
        )
        .child(
            IconButton::new(p, "gallery-ib-sm-accent", &TAG, "AccentSwitch toggle")
                .size(IconButtonSize::Sm)
                .toggle(ToggleKind::AccentSwitch(active))
                .on_press(|s, _| s.gallery.toggle_active = !s.gallery.toggle_active),
        )
        .child(
            IconButton::new(p, "gallery-ib-sm-outlined", &FOLDER, "Outlined button")
                .size(IconButtonSize::Sm)
                .outlined()
                .on_press(|s, _| s.gallery.press_count += 1),
        )
        .child(
            IconButton::new(p, "gallery-ib-sm-disabled", &TRASH, "Disabled icon button")
                .size(IconButtonSize::Sm)
                .disabled(true)
                .on_press(|_, _| {}),
        );

    let md_icons = row()
        .gap(space::GAP_CONTROL)
        .center_y()
        .child(
            IconButton::new(p, "gallery-ib-md-rest", &PENCIL, "Edit (Md 28 pt)")
                .size(IconButtonSize::Md)
                .on_press(|s, _| s.gallery.press_count += 1),
        )
        .child(
            IconButton::new(p, "gallery-ib-md-active", &CHECK, "Checked toggle (Md 28 pt)")
                .size(IconButtonSize::Md)
                .toggle(ToggleKind::AccentSwitch(active))
                .on_press(|s, _| s.gallery.toggle_active = !s.gallery.toggle_active),
        )
        .child(IconButton::close(p, "gallery-ib-md-close", "Close").on_press(|s, _| s.gallery.press_count += 1));

    let bar = mini_bar(p, "gallery-mini-bar")
        .child(mini_button(p, "gallery-mini-edit", &PENCIL, "Edit block", None).on_press(|s: &mut App| s.gallery.press_count += 1))
        .child(mini_button(p, "gallery-mini-copy", &COPY, "Copy source", None).on_press(|s: &mut App| s.gallery.press_count += 1))
        .child(mini_button(p, "gallery-mini-expand", &EXPAND, "Expand", None).on_press(|s: &mut App| s.gallery.press_count += 1));

    specimen_card(
        p,
        "gallery-sec-icons",
        "Icon Buttons & Floating Mini-Bar",
        "IconButton locked to Sm (24×24) and Md (28×28) plus the shared 28 pt floating mini_bar.",
        row()
            .gap(space::PX_24)
            .wrap()
            .child(col().gap(space::PX_6).child(sub_label(p, "Sm · 24×24")).child(sm_icons))
            .child(col().gap(space::PX_6).child(sub_label(p, "Md · 28×28")).child(md_icons))
            .child(col().gap(space::PX_6).child(sub_label(p, "mini_bar · 28 pt")).child(bar)),
    )
}

fn inputs_section(v: V) -> El {
    let p = v.p;
    let search_q = &v.s.gallery.search;
    let search_input = text_input(search_q, styles::field())
        .key("gallery-search-input")
        .label("Filter components")
        .single_line()
        .color(p.ink)
        .hint("Filter components…", styles::placeholder_ink(p))
        .grow(1.0)
        .min_w(0.0)
        .on_edit(|s: &mut App| &mut s.gallery.search);

    let search_box = SearchField::framed(p, "gallery-search-box", InputSize::Panel, search_q.focused)
        .leading(icon(&SEARCH, 13.0).color(Zone::Chrome.icon_rest(p)))
        .clearable(
            !search_q.text.is_empty(),
            "gallery-search-clear",
            "Clear search",
            |s: &mut App, _: &mut Tx| s.gallery.search = TextEdit::new(""),
        )
        .build(search_input);

    let text_val = &v.s.gallery.input_text;
    let field_el = input_frame(p, "gallery-input-dialog", InputSize::Dialog, false, text_val.focused)
        .px(space::PAD_INPUT_X)
        .child(
            text_input(text_val, styles::field())
                .key("gallery-input-edit")
                .label("Dialog input specimen")
                .single_line()
                .color(p.ink)
                .caret(p.ink, p.sel)
                .hint("Type here…", styles::placeholder_ink(p))
                .grow(1.0)
                .min_w(0.0)
                .on_edit(|s: &mut App| &mut s.gallery.input_text),
        );

    let bad_field = input_frame(p, "gallery-input-error", InputSize::Panel, true, false)
        .px(space::PAD_INPUT_X)
        .child(label("invalid/path/..", styles::field(), p.ink));

    let mono_sample = mono_box(p, "gallery-mono-box", "tarn --components --snap gallery.png", false);

    specimen_card(
        p,
        "gallery-sec-inputs",
        "Inputs & Search",
        "SearchField::framed (Panel 28 pt), input_frame (Dialog 32 pt & error state), and mono_box.",
        col()
            .gap(space::GAP_GROUP)
            .child(
                row()
                    .gap(space::GAP_GROUP)
                    .wrap()
                    .child(col().w(280.0).gap(space::PX_6).child(sub_label(p, "SearchField · Panel 28 pt")).child(search_box))
                    .child(col().w(280.0).gap(space::PX_6).child(sub_label(p, "input_frame · Dialog 32 pt")).child(field_el))
                    .child(
                        col()
                            .w(240.0)
                            .gap(space::PX_6)
                            .child(sub_label(p, "input_frame · Error state"))
                            .child(bad_field)
                            .child(error_line(p, "Path traversal is not allowed.")),
                    ),
            )
            .child(col().gap(space::PX_6).child(sub_label(p, "mono_box · Literal value")).child(mono_sample)),
    )
}

fn choices_and_toggles_section(v: V) -> El {
    let p = v.p;
    let g = &v.s.gallery;
    let c = Roles::new(p);

    let cards = row()
        .gap(space::GAP_CONTROL)
        .child(
            choice_card(p, "gallery-choice-0", "Editorial card", g.choice_idx == 0, None, |s, _| {
                s.gallery.choice_idx = 0;
            })
            .px(space::PX_12)
            .py(space::PX_10)
            .w(180.0)
            .child(label("Editorial", styles::control_medium(), p.ink))
            .child(label("Inter Variable + paper", styles::small(), p.mute)),
        )
        .child(
            choice_card(p, "gallery-choice-1", "Compact card", g.choice_idx == 1, None, |s, _| {
                s.gallery.choice_idx = 1;
            })
            .px(space::PX_12)
            .py(space::PX_10)
            .w(180.0)
            .child(label("Compact", styles::control_medium(), p.ink))
            .child(label("Dense sidebar rhythm", styles::small(), p.mute)),
        );

    let pills = row()
        .gap(space::GAP_CONTROL)
        .center_y()
        .child(
            choice_pill(p, "gallery-pill-0", "Option A", g.choice_idx == 0, true, |s, _| {
                s.gallery.choice_idx = 0;
            })
            .child(label("Option A", styles::control(), p.ink)),
        )
        .child(
            choice_pill(p, "gallery-pill-1", "Option B", g.choice_idx == 1, true, |s, _| {
                s.gallery.choice_idx = 1;
            })
            .child(label("Option B", styles::control(), p.ink)),
        );

    let checks = row()
        .gap(space::GAP_GROUP)
        .center_y()
        .child(
            row()
                .gap(space::PX_6)
                .center_y()
                .child(checkbox_control(
                    p,
                    "gallery-checkbox",
                    "Auto-save notes",
                    g.checkbox_on,
                    CheckboxSize::Md,
                    1.0,
                    Zone::Chrome,
                    |s: &mut App, _: &mut Tx| s.gallery.checkbox_on = !s.gallery.checkbox_on,
                ))
                .child(label("Auto-save notes", styles::control(), p.ink)),
        )
        .child(row().gap(space::PX_6).center_y().child(checkbox_box_sized(p, true, CheckboxSize::Sm, 1.0)).child(sub_label(p, "Sm 14 pt")))
        .child(row().gap(space::PX_6).center_y().child(checkbox_box_sized(p, false, CheckboxSize::Md, 1.0)).child(sub_label(p, "Md 16 pt")))
        .child(status_toggle(
            p,
            "gallery-status-toggle",
            g.checkbox_on,
            None,
            false,
            if g.checkbox_on { p.acc } else { p.mute },
            c.text,
            |s, _| s.gallery.checkbox_on = !s.gallery.checkbox_on,
        ));

    let seg_sm = segmented_sm(
        p,
        "gallery-seg-sm",
        "Compact view selector",
        vec![
            seg("Source", g.seg_idx == 0, |s, _| s.gallery.seg_idx = 0).key("gallery-seg-sm-0"),
            seg("Preview", g.seg_idx == 1, |s, _| s.gallery.seg_idx = 1).key("gallery-seg-sm-1"),
            seg("Map", g.seg_idx == 2, |s, _| s.gallery.seg_idx = 2).key("gallery-seg-sm-2"),
        ],
    );

    let seg_md = segmented(
        p,
        "gallery-seg-md",
        Some("Standard segmented control"),
        vec![
            seg("Compact", g.seg_idx == 0, |s, _| s.gallery.seg_idx = 0).key("gallery-seg-md-0"),
            seg("Standard", g.seg_idx == 1, |s, _| s.gallery.seg_idx = 1).key("gallery-seg-md-1"),
            seg("Relaxed", g.seg_idx == 2, |s, _| s.gallery.seg_idx = 2).key("gallery-seg-md-2"),
        ],
        SegmentedSize::Md,
        SegmentedSize::Md.default_pad_x(),
        styles::control_medium(),
        p.side,
    );

    let sw = row()
        .gap(space::GAP_CONTROL)
        .center_y()
        .child(switch(v, "gallery-switch", g.switch_on, "Quiet while typing", |s, _| {
            s.gallery.switch_on = !s.gallery.switch_on;
        }))
        .child(label(if g.switch_on { "Enabled" } else { "Disabled" }, styles::control(), p.ink));

    let stp = stepper(
        p,
        "gallery-stepper",
        "gallery-step-dec",
        "gallery-step-inc",
        "gallery-step-val",
        format!("{} px", g.stepper_val),
        "Decrease font size",
        "Increase font size",
        g.stepper_val > 12,
        g.stepper_val < 24,
        |s, _| s.gallery.stepper_val = (s.gallery.stepper_val - 1).max(12),
        |s, _| s.gallery.stepper_val = (s.gallery.stepper_val + 1).min(24),
    );

    specimen_card(
        p,
        "gallery-sec-choices",
        "Choices, Switches, Segmented & Stepper",
        "choice_card, choice_pill, checkbox_control, status_toggle, switch, segmented (Sm/Md), and stepper.",
        col()
            .gap(space::GAP_GROUP)
            .child(row().gap(space::PX_24).wrap().center_y().child(cards).child(pills))
            .child(checks)
            .child(
                row()
                    .gap(space::PX_24)
                    .wrap()
                    .center_y()
                    .child(col().gap(space::PX_6).child(sub_label(p, "Switch · 50×28")).child(sw))
                    .child(col().gap(space::PX_6).child(sub_label(p, "Stepper · 24 pt buttons")).child(stp))
                    .child(col().gap(space::PX_6).child(sub_label(p, "Segmented · Sm 24 pt")).child(seg_sm))
                    .child(col().gap(space::PX_6).child(sub_label(p, "Segmented · Md 28 pt")).child(seg_md)),
            ),
    )
}

fn badges_and_keycaps_section(v: V) -> El {
    let p = v.p;
    let c = Roles::new(p);

    let mut tag_row = row()
        .gap(space::GAP_CONTROL)
        .center_y()
        .wrap()
        .child(TagBadge::new(p, "design").key("gallery-tag-accent").hash().tone(TagTone::Accent).el())
        .child(TagBadge::new(p, "neutral").key("gallery-tag-neutral").tone(TagTone::Neutral).el())
        .child(TagBadge::new(p, "Active").key("gallery-tag-tinted").leading_icon(&TAG).tone(TagTone::Tinted(c.green)).el())
        .child(count_pill(p, "gallery-count-pill", 42))
        .child(row().gap(space::PX_6).center_y().child(status_dot(p.acc)).child(sub_label(p, "status_dot")));

    if !v.s.gallery.tag_removed {
        tag_row = tag_row.child(
            TagBadge::new(p, "removable")
                .key("gallery-tag-removable")
                .hash()
                .tone(TagTone::Accent)
                .removable("gallery-tag-rm", "Remove tag", |s, _| s.gallery.tag_removed = true),
        );
    }

    let progress_row = row()
        .gap(space::PX_24)
        .center_y()
        .wrap()
        .child(
            row()
                .gap(space::PX_4)
                .center_y()
                .child(progress_dot(p.acc, true))
                .child(progress_dot(p.acc, true))
                .child(progress_dot(p.acc, false))
                .child(sub_label(p, "progress_dot")),
        )
        .child(
            row()
                .gap(space::PX_8)
                .center_y()
                .child(segmented_progress_rail(p, "gallery-rail-sm", 3, 5, ProgressRailSize::Sm))
                .child(sub_label(p, "Sm 72×2")),
        )
        .child(progress_summary(
            p,
            "gallery-progress-md",
            7,
            10,
            c.dim,
            ProgressRailSize::Md,
            "7 of 10 done",
        ));

    let kbd_row = row()
        .gap(space::GAP_GROUP)
        .center_y()
        .wrap()
        .child(Keycap::new(p, "Ctrl+K").key("gallery-kbd-cmdk").el())
        .child(kbd(p, "Tab"))
        .child(kbd(p, "Enter"))
        .child(kbd(p, "Esc"))
        .child(key_hint(p, "Up Down", "Navigate", p.mute))
        .child(key_hint(p, "Space", "Toggle", p.mute));

    specimen_card(
        p,
        "gallery-sec-badges",
        "Badges, Progress & Keycaps",
        "TagBadge tones & removable chip, count_pill, status_dot, segmented_progress_rail, and Keycap / key_hint.",
        col()
            .gap(space::GAP_GROUP)
            .child(tag_row)
            .child(progress_row)
            .child(kbd_row),
    )
}

fn surfaces_and_elevation_section(v: V) -> El {
    let p = v.p;
    let elev_items = [
        ("Toolbar", Elevation::Toolbar),
        ("Card", Elevation::Card),
        ("Popup", Elevation::Popup),
        ("Dialog", Elevation::Dialog),
        ("Segment", Elevation::Segment),
        ("Knob", Elevation::Knob),
        ("SelectionGlass", Elevation::SelectionGlass),
    ];

    let mut elev_row = row().gap(space::GAP_GROUP).wrap();
    for (name, elev) in elev_items {
        let swatch = elev.apply(
            col()
                .key(format!("gallery-elev-{name}"))
                .w(118.0)
                .h(58.0)
                .padding(space::PX_10)
                .radius(radius::FIELD)
                .fill(p.bg)
                .border(1.0, p.line)
                .justify_center()
                .gap(space::PX_2)
                .child(label(name, styles::control_medium(), p.ink))
                .child(label("Elevation", styles::small(), p.mute)),
            p,
            1.0,
        );
        elev_row = elev_row.child(swatch);
    }

    let hl_card = row()
        .key("gallery-hl-chrome")
        .gap(space::GAP_CONTROL)
        .flex_wrap()
        .child(
            row()
                .key("gallery-hl-focusable")
                .px(space::PX_12)
                .py(space::PX_8)
                .radius(radius::CONTROL)
                .border(1.0, p.line)
                .hover(p.hover)
                .focusable(true)
                .label("Selectable chrome")
                .selection(p, Zone::Chrome)
                .child(label("Selectable (Tab focus)", styles::control(), p.ink)),
        )
        .child(
            row()
                .key("gallery-hl-active")
                .px(space::PX_12)
                .py(space::PX_8)
                .radius(radius::CONTROL)
                .selection_when(p, Zone::Chrome, true)
                .child(label("Selected (Fey/Linear accent)", styles::control(), p.ink)),
        );

    let popup_demo = popup_frame(
        col()
            .key("gallery-popup-demo")
            .w(240.0)
            .padding(space::PX_12)
            .gap(space::PX_4)
            .child(label("popup_frame", styles::control_medium(), p.ink))
            .child(text("Popover surface with Elevation::Popup and radius::FIELD.").font(styles::desc()).color(p.mute).wrap()),
        p,
    );

    let dialog_demo = dialog_frame(p, "gallery-dialog-demo", Some(280.0))
        .padding(space::PX_16)
        .gap(space::PX_6)
        .child(label("dialog_frame", styles::row_title(), p.ink))
        .child(text("Modal card surface with Elevation::Dialog and radius::DIALOG.").font(styles::desc()).color(p.mute).wrap());

    let mini_card_demo = MiniCard::new(p, "gallery-minicard", "gallery-minicard-hover", "MiniCard specimen")
        .width(300.0)
        .pin_actions(true)
        .action(mini_button(p, "gallery-mc-edit", &PENCIL, "Edit", None).on_press(|s: &mut App| s.gallery.press_count += 1))
        .close(mini_button(p, "gallery-mc-copy", &COPY, "Copy", None).on_press(|s: &mut App| s.gallery.press_count += 1))
        .build(
            col()
                .w_full()
                .child(
                    row()
                        .w_full()
                        .px(space::PX_16)
                        .py(space::PX_10)
                        .child(label("MiniCard header", styles::control_medium(), p.ink)),
                )
                .child(el().w_full().h(1.0).fill(p.line)),
            col()
                .w_full()
                .padding(space::PX_16)
                .child(text("Shared header / body / footer modal frame with top-right mini_bar.").font(styles::desc()).color(p.mute).wrap()),
            col()
                .w_full()
                .child(el().w_full().h(1.0).fill(p.line))
                .child(
                    row()
                        .w_full()
                        .px(space::PX_16)
                        .py(space::PX_8)
                        .child(key_hint(p, "Esc", "Close", p.mute)),
                ),
        );

    specimen_card(
        p,
        "gallery-sec-surfaces",
        "Elevation, Highlight & Modal Frames",
        "All 7 theme-aware Elevation shadow tiers, unified Highlight, popup_frame, dialog_frame, and MiniCard.",
        col()
            .gap(space::GAP_SECTION)
            .child(elev_row)
            .child(row().gap(space::GAP_GROUP).center_y().child(hl_card))
            .child(row().gap(space::PX_16).wrap().child(popup_demo).child(dialog_demo).child(mini_card_demo)),
    )
}

fn data_and_feedback_section(v: V) -> El {
    let p = v.p;
    let c = Roles::new(p);
    let code_font = styles::mono_code(styles::scale::MONO_SM, styles::mono_line(styles::scale::MONO_SM));
    let diff_row = |kind: DiffLineKind, sign: &'static str, line: &str| {
        let (_, ink) = diff_line_colors(&c, kind);
        DiffRow { kind, sign, content: text(line).font(code_font).color(ink) }
    };
    let diff = DiffView::new(
        p,
        2,
        1,
        vec![
            diff_row(DiffLineKind::Ctx, " ", "pub mod blocks;"),
            diff_row(DiffLineKind::Del, "-", "use rune::Color;"),
            diff_row(DiffLineKind::Add, "+", "pub use tarn_core::blocks;"),
            diff_row(DiffLineKind::Add, "+", "pub use tarn_core::writer;"),
        ],
    )
    .key("gallery-diff-view")
    .el();

    let undo_sm = UndoRow::new(p, "gallery-undo-sm", "gallery-undo-sm-btn", "Moved Draft.md to Trash", 0.65)
        .sm()
        .on_undo(|s, _| s.gallery.press_count += 1);

    let undo_md = UndoRow::new(p, "gallery-undo-md", "gallery-undo-md-btn", "Deleted Kanban card", 0.40)
        .on_undo(|s, _| s.gallery.press_count += 1);

    let empty_md = EmptyState::new(p, "gallery-empty-md", "No matching notes")
        .icon(&FILE_TEXT)
        .subtitle("Try clearing filters or create a fresh Markdown note.")
        .action(
            Button::outline(p, "gallery-empty-cta", "New note")
                .sm()
                .on_press(|s, _| s.gallery.press_count += 1),
        )
        .el();

    let empty_sm = EmptyState::compact(p, "gallery-empty-sm", "No shortcuts match this filter.").el();

    specimen_card(
        p,
        "gallery-sec-feedback",
        "DiffView, UndoRow & EmptyState",
        "Canonical line diff table, inline no-hole draining UndoRow (Sm 28 / Md 36), and EmptyState (Sm / Md).",
        col()
            .gap(space::GAP_GROUP)
            .child(diff)
            .child(
                row()
                    .gap(space::GAP_GROUP)
                    .wrap()
                    .child(col().w(340.0).gap(space::PX_8).child(sub_label(p, "UndoRow · Sm 28 pt")).child(undo_sm))
                    .child(col().w(340.0).gap(space::PX_8).child(sub_label(p, "UndoRow · Md 36 pt")).child(undo_md)),
            )
            .child(
                row()
                    .gap(space::GAP_GROUP)
                    .wrap()
                    .child(
                        col()
                            .w(320.0)
                            .radius(radius::FIELD)
                            .border(1.0, p.line)
                            .child(empty_md),
                    )
                    .child(
                        col()
                            .w(260.0)
                            .radius(radius::FIELD)
                            .border(1.0, p.line)
                            .child(empty_sm),
                    ),
            ),
    )
}

/// Renders the live native Rune component gallery (`Screen::Components`).
pub fn gallery(v: V) -> El {
    let p = v.p;
    let body = col()
        .key("gallery-content")
        .w_full()
        .max_w(1120.0)
        .px(space::PX_24)
        .py(space::PX_24)
        .gap(space::PX_24)
        .child(buttons_section(v))
        .child(icon_buttons_and_minibar_section(v))
        .child(inputs_section(v))
        .child(choices_and_toggles_section(v))
        .child(badges_and_keycaps_section(v))
        .child(surfaces_and_elevation_section(v))
        .child(data_and_feedback_section(v))
        .child(el().h(56.0));

    let scroller = panel_scroll("gallery-scroll", row().w_full().justify_center().child(body));

    let mut page = col()
        .key("gallery-root")
        .w_full()
        .h_full()
        .fill(p.side)
        .child(header_bar(v))
        .child(scroller);

    if v.s.gallery.show_toast {
        let toast_content = row()
            .gap(space::GAP_CONTROL)
            .center_y()
            .child(label("Live Rune gallery ready · Press theme toggle to compare surfaces", styles::popup(), p.ink))
            .child(
                Button::ghost_accent(p, "gallery-toast-dismiss", "Dismiss")
                    .sm()
                    .on_press(|s, _| s.gallery.show_toast = false),
            );
        page = page.child(toast_bar(
            p,
            "gallery-toast-row",
            "gallery-toast",
            0.0,
            0.0,
            14.0,
            radius::PILL,
            space::PX_12,
            space::PX_6,
            space::PX_4,
            toast_content,
        ));
    }

    page
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use crate::app::{App, Screen};

    fn gallery_runtime() -> (Runtime<App>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("tarn-gallery-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: callers hold `crate::scroll_tests::ENV`.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        }
        let mut app = crate::app::init();
        app.screen = Screen::Components;
        app.persist.settings.theme = "light".into();
        app.persist.settings.light_theme = Some("paper".into());
        let mut rt = Runtime::new(app, crate::ui::view, (1280.0, 900.0), Env { system_dark: false, scale: 1.0 });
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        (rt, dir)
    }

    fn rect_of(rt: &Runtime<App>, key: &str) -> Option<[f32; 4]> {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect)
    }

    fn click_key(rt: &mut Runtime<App>, key: &str) {
        let r = rect_of(rt, key).unwrap_or_else(|| panic!("click_key: `{key}` missing from layout"));
        let (cx, cy) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn gallery_renders_all_canonical_sections_and_interacts_in_light_and_dark() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (mut rt, dir) = gallery_runtime();

        // Every major specimen section and header must be laid out with non-zero bounds.
        for key in [
            "gallery-root",
            "gallery-header",
            "gallery-theme-seg",
            "gallery-sec-buttons",
            "gallery-btn-primary",
            "gallery-sec-icons",
            "gallery-mini-bar",
            "gallery-sec-inputs",
            "gallery-search-box",
            "gallery-sec-choices",
            "gallery-switch",
            "gallery-stepper",
            "gallery-sec-badges",
            "gallery-kbd-cmdk",
            "gallery-sec-surfaces",
            "gallery-elev-Card",
            "gallery-elev-Dialog",
            "gallery-popup-demo",
            "gallery-dialog-demo",
            "gallery-minicard",
            "gallery-sec-feedback",
            "gallery-diff-view",
            "gallery-undo-sm",
            "gallery-empty-md",
            "gallery-toast",
        ] {
            let rect = rect_of(&rt, key).unwrap_or_else(|| panic!("gallery element `{key}` missing from layout"));
            assert!(rect[2] > 0.0 && rect[3] > 0.0, "gallery element `{key}` had zero size: {rect:?}");
        }

        // Interactive Button increments press_count.
        assert_eq!(rt.state.gallery.press_count, 0);
        click_key(&mut rt, "gallery-btn-primary");
        assert_eq!(rt.state.gallery.press_count, 1);

        // Live Light -> Dark theme toggle flips the active theme and re-renders cleanly.
        assert!(!rt.state.palette(false).dark);
        click_key(&mut rt, "gallery-theme-dark");
        assert_eq!(rt.state.persist.settings.theme, "dark");
        assert!(rt.state.palette(false).dark);
        let dark_root = rect_of(&rt, "gallery-root").expect("gallery-root laid out in dark mode");
        assert!(dark_root[2] >= 1200.0 && dark_root[3] >= 800.0);

        drop(rt);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
