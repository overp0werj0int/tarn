//! Front matter in Preview (`P-PRV-01`, `BLK-85` to `BLK-99`): renders in one of two layouts
//! depending on available left margin (`page::FRONT_RAIL_THRESHOLD` = `200 pt`):
//! - Margin rail (`rail`): `176 pt` right-aligned column in the left margin with a `0.5 pt` right
//!   hairline, separated from the text column by a `24 pt` gap. Expanding/collapsing never moves
//!   or resizes the text column.
//! - Property rows (`rows`): full-width rows sitting between the note heading and body, outdented
//!   by `8 pt` so row content aligns with the text edge while hover fills extend past it.
//!
//! In `Typeset` layout, keeps the bare-paper Latin Modern colophon (`typeset_section`).

use rune::{Align, Color, Cursor, El, Icon, Spring, TextCase, TextStyle, Tx, col, el, icon, row, text};

use super::{Cx, Pic, Rich};
use crate::app::App;
use crate::blocks::{
    Field, FieldKind, Link, Run, front_matter_model, front_matter_summary, front_matter_tags,
};
use crate::front_matter::{FrontMatterModel, FrontProp, PropKind, PropRawValue, relative_date, today_civil_days};
use crate::md::Img;
use crate::page::{self, line, r};
use crate::roles::{Roles, mix};
use crate::ui::components::{
    Button, Control, Highlight, IconButton, IconButtonSize, TagBadge, TagTone, checkbox_box,
    tag_hue_color,
};
use crate::ui::focus;
use crate::ui::icons;
use crate::ui::styles;
use crate::ui::tokens::{Zone, border, motion, radius, size, space};

/// Contrast-lifted ink palette for frontmatter display derived strictly from `Roles` (WCAG AA
/// across every light and dark theme, zero hardcoded colors).
struct FmInk {
    ink: Color,
    second: Color,
    muted: Color,
    faint: Color,
    link: Color,
    hairline: Color,
    chip_bg: Color,
    chip_ink: Color,
}

impl FmInk {
    fn new(cx: &Cx) -> Self {
        let c = &cx.look.c;
        let second = Roles::readable_on(mix(c.text, c.dim, 0.35), c.bg, 6.0);
        let muted = c.readable_dim();
        let faint = Roles::readable_on(c.faint, c.bg, 4.75);
        let link = c.readable_link();
        let chip_surface = c.on_page(c.hover);
        let chip_ink = Roles::readable_on(c.text, chip_surface, 4.8);
        Self {
            ink: c.text,
            second,
            muted,
            faint,
            link,
            hairline: c.hairline,
            chip_bg: c.hover,
            chip_ink,
        }
    }
}

fn caption_style() -> TextStyle {
    styles::ui(styles::scale::CAPTION, styles::weight::MEDIUM, 12.0).tracking(1.0)
}

fn prop_count_label(n: usize) -> String {
    if n == 1 { "1 property".to_string() } else { format!("{n} properties") }
}

fn checkbox_label(key: &str, checked: bool) -> &'static str {
    if key.eq_ignore_ascii_case("publish") {
        if checked { "Published" } else { "Unpublished" }
    } else if checked {
        "True"
    } else {
        "False"
    }
}

fn unique_prop_key(props: &[FrontProp], idx: usize) -> String {
    let k = &props[idx].key;
    if props[..idx].iter().any(|p| p.key == *k) {
        format!("{k}-{idx}")
    } else {
        k.clone()
    }
}

fn prop_icon(prop: &FrontProp) -> &'static Icon {
    match prop.kind {
        PropKind::Author(_) => &icons::USER,
        PropKind::Handle(_) => &icons::AT,
        PropKind::Link { .. } => &icons::LINK,
        PropKind::Date { .. } => {
            if prop.key.eq_ignore_ascii_case("saved") {
                &icons::BOOKMARK
            } else {
                &icons::CALENDAR
            }
        }
        PropKind::Tags(_) => &icons::TAG,
        PropKind::Aliases(_) => &icons::BULLETS,
        PropKind::CssClasses(_) => &icons::CODE,
        PropKind::Description(_) => &icons::FILE_TEXT,
        PropKind::Cover(_) => &icons::IMAGE,
        PropKind::Checkbox(_) => &icons::TASK,
        PropKind::Number(_) => &icons::HASH,
        PropKind::Unrecognised(_) => &icons::FILE_TEXT,
    }
}

fn mono_chip(ink: &FmInk, label: &str) -> El {
    row()
        .h(20.0)
        .px(space::PX_6)
        .center_y()
        .radius(radius::INNER)
        .fill(ink.chip_bg)
        .child(text(label.to_string()).font(styles::literal(styles::scale::MONO_SM)).color(ink.chip_ink))
}

fn cover_thumb(cx: &Cx, ink: &FmInk, src: &str) -> El {
    let img = Img { src: src.to_string(), alt: String::new(), embed: false };
    match cx.pic(&img) {
        Pic::Ready(i) => el()
            .size(32.0, 20.0)
            .pixels(i.pixels())
            .radius(radius::INNER)
            .clip_rounded(radius::INNER)
            .border(border::HAIRLINE, ink.hairline)
            .role("img")
            .label("Cover image"),
        Pic::Loading | Pic::Missing(_) => el()
            .size(32.0, 20.0)
            .radius(radius::INNER)
            .fill(ink.chip_bg)
            .border(border::HAIRLINE, ink.hairline),
    }
}

/// Renders a frontmatter `title:` value as the note's top H1 heading inside the text column.
pub(super) fn title_heading(cx: &Cx, title: &str) -> El {
    let look = cx.look;
    let (sz, lead) = page::heading_type(look.b, 1);
    let style = look.prose_weighted(sz, 700.0, lead);
    cx.selectable_text(text(title.to_string()).font(style).color(look.c.strong).wrap_anywhere())
        .key(cx.v.key("fm-title"))
        .w_full()
        .role("heading")
        .level(1)
        .label(title.to_string())
}

/// Renders a single right-aligned tag line (`name` + `8 pt` gap + `6 pt` hue dot) for the margin rail.
fn rail_tag_line(cx: &Cx, ink: &FmInk, tag: &str, key: String, clickable: bool) -> El {
    let p = cx.v.p;
    let c = &cx.look.c;
    let dot = el()
        .size(space::PX_6, space::PX_6)
        .radius(radius::PILL)
        .fill(tag_hue_color(c, tag, c.bg));
    let lbl = text(tag.to_string())
        .font(styles::control())
        .color(ink.second)
        .truncate()
        .shrink()
        .min_w(0.0);
    let max_w = page::FRONT_RAIL_W - space::PX_16;
    if clickable {
        let sc = cx.v.scope();
        let click_tag = tag.to_string();
        let r = focus::stop(row())
            .key(key.clone())
            .h(20.0)
            .max_w(max_w)
            .px(space::PX_4)
            .mr(-space::PX_4)
            .center_y()
            .justify_end()
            .gap(space::PX_8)
            .radius(radius::INNER)
            .cursor(Cursor::Pointer)
            .role("link")
            .label(format!("Search {tag}"))
            .help(format!("Search {tag}"))
            .child(lbl)
            .child(dot);
        Highlight::chrome(p, Zone::Page)
            .hover_fill(Zone::Page.hover(p))
            .key(key)
            .apply(r)
            .control(move |s: &mut App, tx: &mut Tx| {
                s.in_view(&sc, |s| s.search_tag(&click_tag, tx));
            })
    } else {
        row()
            .key(key)
            .h(20.0)
            .max_w(max_w)
            .center_y()
            .justify_end()
            .gap(space::PX_8)
            .child(lbl)
            .child(dot)
    }
}

/// Margin rail layout (`176 pt` wide, right-aligned, `0.5 pt` right hairline, `24 pt` gap to text).
pub(super) fn rail(cx: &Cx, model: &FrontMatterModel, fm_line: usize) -> El {
    if model.props.is_empty() {
        return el();
    }
    let p = cx.v.p;
    let ink = FmInk::new(cx);
    let interactive = cx.selectable && cx.doc.is_some();
    let expanded = interactive && cx.v.s.front_matter_expanded_of(cx.v.view);
    let clickable_tags = interactive && !cx.v.s.note_mode();
    let editable = interactive && !cx.v.s.active_locked();
    let has_collapsed_visible = !model.collapsed_tags.is_empty() || model.collapsed_date.is_some();
    let only_unrecognised = model.props.iter().all(|pr| !pr.recognised);
    let mono_style = styles::literal(styles::scale::MONO_SM);
    let control_style = styles::control();
    let body_style = styles::body();
    let cap_style = caption_style();
    let sc_menu = cx.v.scope();

    let mut box_el = col()
        .key(cx.v.key("fm-rail"))
        .w(page::FRONT_RAIL_W)
        .items_end()
        .pt(space::PX_10)
        .pr(space::PX_16)
        .pb(space::PX_4)
        .border_sides([0.0, border::HAIRLINE, 0.0, 0.0], ink.hairline)
        .on_secondary_press(move |s: &mut App, at, tx| {
            s.in_view(&sc_menu, |s| s.open_menu(crate::layer::MenuOf::Block(fm_line), (at.x, at.y), tx));
        });

    if !expanded {
        box_el = box_el.gap(space::PX_4);
        if !model.collapsed_tags.is_empty() {
            let mut tag_col = col().w_full().items_end().gap(0.0);
            for tag in &model.collapsed_tags {
                tag_col = tag_col.child(rail_tag_line(
                    cx,
                    &ink,
                    tag,
                    cx.v.key(&format!("fm-tag:{tag}")),
                    clickable_tags,
                ));
            }
            box_el = box_el.child(tag_col);
        }
        if let Some(iso) = &model.collapsed_date {
            box_el = box_el.child(
                row()
                    .key(cx.v.key("fm-date"))
                    .h(20.0)
                    .center_y()
                    .child(text(iso.clone()).font(mono_style).color(ink.muted)),
            );
        }
        if model.hidden_count > 0 {
            let toggle_label = if has_collapsed_visible {
                format!("{} more", model.hidden_count)
            } else {
                prop_count_label(model.hidden_count)
            };
            let aria = format!("Expand properties, {toggle_label}");
            let sc = cx.v.scope();
            let btn = Button::ghost(p, cx.v.key("fm-toggle"), toggle_label)
                .sm()
                .zone(Zone::Page)
                .focus_stop()
                .compact_px(space::PX_6)
                .text_color(ink.muted)
                .expanded(false)
                .aria_label(aria.clone())
                .help(aria)
                .trailing(icon(&icons::CHEVRON_DOWN, 10.0).color(ink.muted));
            let btn_el = if interactive {
                btn.on_press(move |s: &mut App, tx: &mut Tx| {
                    s.in_view(&sc, |s| s.toggle_front_matter(tx.by_keys()));
                })
            } else {
                btn.el()
            };
            box_el = box_el.child(
                col()
                    .key(cx.v.key("fm-rail-footer"))
                    .w_full()
                    .items_end()
                    .gap(0.0)
                    .child(btn_el.mr(-space::PX_6)),
            );
        }
        return box_el;
    }

    let today = today_civil_days();
    let has_author = model.props.iter().any(|pr| matches!(pr.kind, PropKind::Author(_)));
    let paired_handle = model.props.iter().find_map(|pr| match &pr.kind {
        PropKind::Handle(h) => Some(h.as_str()),
        _ => None,
    });
    box_el = box_el.gap(if only_unrecognised { space::PX_8 } else { space::PX_16 });

    for (idx, prop) in model.props.iter().enumerate() {
        if has_author && matches!(prop.kind, PropKind::Handle(_)) {
            continue;
        }
        let pkey = unique_prop_key(&model.props, idx);
        let group_key = cx.v.key(&format!("fm-prop:{pkey}"));

        let group = match &prop.kind {
            PropKind::Tags(tags) => {
                let mut g = col()
                    .key(group_key)
                    .w_full()
                    .items_end()
                    .gap(0.0)
                    .child(
                        text(prop.label.clone())
                            .font(cap_style)
                            .text_case(TextCase::Uppercase)
                            .color(ink.muted)
                            .mb(space::PX_4),
                    );
                if tags.is_empty() {
                    g = g.child(text("\u{2014}").font(body_style).color(ink.faint));
                } else {
                    for (ti, tag) in tags.iter().enumerate() {
                        g = g.child(rail_tag_line(
                            cx,
                            &ink,
                            tag,
                            cx.v.key(&format!("fm-grid-tag:{idx}-{ti}")),
                            clickable_tags,
                        ));
                    }
                }
                g
            }
            PropKind::Author(name) => {
                let mut g = col()
                    .key(group_key)
                    .w_full()
                    .items_end()
                    .gap(space::PX_2)
                    .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                    .child(text(name.clone()).font(body_style).color(ink.ink).align(Align::End).wrap());
                if let Some(handle) = paired_handle {
                    g = g.child(text(handle.to_string()).font(mono_style).color(ink.muted).truncate());
                }
                g
            }
            PropKind::Handle(h) => col()
                .key(group_key)
                .w_full()
                .items_end()
                .gap(space::PX_2)
                .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                .child(text(h.clone()).font(mono_style).color(ink.muted).truncate()),
            PropKind::Link { url, domain, .. } => {
                let link_key = cx.v.key(&format!("fm-link:{pkey}"));
                let inner = row()
                    .center_y()
                    .justify_end()
                    .gap(space::PX_4)
                    .child(text(domain.clone()).font(body_style).color(ink.link).truncate().shrink().min_w(0.0))
                    .child(icon(&icons::ARROW_UP_RIGHT, 10.0).color(ink.link));
                let link_el = if interactive {
                    let u = url.clone();
                    let r = focus::stop(inner)
                        .key(link_key.clone())
                        .min_h(size::CONTROL_BAR)
                        .px(space::PX_4)
                        .mr(-space::PX_4)
                        .radius(radius::INNER)
                        .cursor(Cursor::Pointer)
                        .role("link")
                        .label(format!("Open {domain}"))
                        .help(url.clone());
                    Highlight::chrome(p, Zone::Page)
                        .hover_fill(Zone::Page.hover(p))
                        .key(link_key)
                        .apply(r)
                        .control(move |s: &mut App, tx: &mut Tx| s.follow(&u, tx))
                } else {
                    inner.key(link_key)
                };
                col()
                    .key(group_key)
                    .w_full()
                    .items_end()
                    .gap(space::PX_2)
                    .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                    .child(link_el)
            }
            PropKind::Date { iso, .. } => {
                let mut g = col()
                    .key(group_key)
                    .w_full()
                    .items_end()
                    .gap(space::PX_2)
                    .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                    .child(text(iso.clone()).font(mono_style).color(ink.ink));
                if let Some(rel) = relative_date(iso, today) {
                    g = g.child(text(rel).font(control_style).color(ink.faint));
                }
                g
            }
            PropKind::Aliases(items) => {
                let mut chips = row().w_full().flex_wrap().justify_end().gap(space::PX_4);
                for it in items {
                    chips = chips.child(TagBadge::new(p, it.clone()).tone(TagTone::Neutral).el());
                }
                col()
                    .key(group_key)
                    .w_full()
                    .items_end()
                    .gap(space::PX_2)
                    .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                    .child(chips)
            }
            PropKind::CssClasses(items) => {
                let mut chips = row().w_full().flex_wrap().justify_end().gap(space::PX_4);
                for it in items {
                    chips = chips.child(mono_chip(&ink, it));
                }
                col()
                    .key(group_key)
                    .w_full()
                    .items_end()
                    .gap(space::PX_2)
                    .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                    .child(chips)
            }
            PropKind::Description(desc) => col()
                .key(group_key)
                .w_full()
                .items_end()
                .gap(space::PX_2)
                .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                .child(text(desc.clone()).font(control_style).color(ink.muted).align(Align::End).wrap()),
            PropKind::Cover(src) => col()
                .key(group_key)
                .w_full()
                .items_end()
                .gap(space::PX_2)
                .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                .child(cover_thumb(cx, &ink, src)),
            PropKind::Checkbox(checked) => col()
                .key(group_key)
                .w_full()
                .items_end()
                .gap(space::PX_2)
                .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                .child(
                    row()
                        .center_y()
                        .gap(space::PX_6)
                        .child(text(checkbox_label(&prop.key, *checked)).font(control_style).color(ink.ink))
                        .child(checkbox_box(p, *checked)),
                ),
            PropKind::Number(num) => col()
                .key(group_key)
                .w_full()
                .items_end()
                .gap(space::PX_2)
                .child(text(prop.label.clone()).font(cap_style).text_case(TextCase::Uppercase).color(ink.muted))
                .child(text(num.clone()).font(mono_style).color(ink.ink)),
            PropKind::Unrecognised(raw) => {
                let val_el = match raw {
                    PropRawValue::Text(v) => text(v.clone()).font(body_style).color(ink.ink).align(Align::End).wrap(),
                    PropRawValue::List(items) => {
                        text(items.join(", ")).font(body_style).color(ink.ink).align(Align::End).wrap()
                    }
                    PropRawValue::Empty => text("\u{2014}").font(body_style).color(ink.faint),
                };
                col()
                    .key(group_key)
                    .w_full()
                    .items_end()
                    .gap(space::PX_2)
                    .child(text(prop.key.clone()).font(mono_style).color(ink.muted).truncate())
                    .child(val_el)
            }
        };
        box_el = box_el.child(group);
    }

    let mut footer = col().key(cx.v.key("fm-rail-footer")).w_full().items_end().gap(0.0);
    if editable {
        let sc_add = cx.v.scope();
        let add_btn = Button::ghost(p, cx.v.key("fm-add"), "Add property")
            .sm()
            .zone(Zone::Page)
            .focus_stop()
            .compact_px(space::PX_6)
            .text_color(ink.muted)
            .leading(icon(&icons::PLUS, 12.0).color(ink.muted))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.in_view(&sc_add, |s| s.add_front_matter_property(fm_line, tx));
            })
            .mr(-space::PX_6);
        footer = footer.child(add_btn);
    }
    let sc_tog = cx.v.scope();
    let collapse_btn = Button::ghost(p, cx.v.key("fm-toggle"), "Collapse")
        .sm()
        .zone(Zone::Page)
        .focus_stop()
        .compact_px(space::PX_6)
        .text_color(ink.muted)
        .expanded(true)
        .aria_label("Collapse properties")
        .help("Collapse properties")
        .trailing(icon(&icons::CHEVRON_UP, 10.0).color(ink.muted))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            s.in_view(&sc_tog, |s| s.toggle_front_matter(tx.by_keys()));
        })
        .mr(-space::PX_6);
    footer = footer.child(collapse_btn);

    box_el.child(footer)
}

/// Property rows layout: sits between the heading and body in the text column, outdented by
/// `8 pt` so content aligns with the text edge while row hover fills extend past it.
pub(super) fn rows(cx: &Cx, model: &FrontMatterModel, fm_line: usize) -> El {
    if model.props.is_empty() {
        return el();
    }
    let p = cx.v.p;
    let ink = FmInk::new(cx);
    let interactive = cx.selectable && cx.doc.is_some();
    let expanded = interactive && cx.v.s.front_matter_expanded_of(cx.v.view);
    let clickable_tags = interactive && !cx.v.s.note_mode();
    let editable = interactive && !cx.v.s.active_locked();
    let has_collapsed_visible = !model.collapsed_tags.is_empty() || model.collapsed_date.is_some();
    let mono_style = styles::literal(styles::scale::MONO_SM);
    let control_style = styles::control();

    let bar = if !expanded {
        let mut r = row()
            .key(cx.v.key("fm-bar"))
            .w_full()
            .min_h(size::CONTROL_PANEL)
            .px(space::PX_8)
            .gap(space::PX_8)
            .flex_wrap()
            .center_y()
            .radius(radius::CONTROL);
        if model.hidden_count > 0 {
            let sc = cx.v.scope();
            if has_collapsed_visible {
                let aria = format!("Expand properties, {} more", model.hidden_count);
                let btn = Button::ghost(p, cx.v.key("fm-toggle"), "")
                    .sm()
                    .zone(Zone::Page)
                    .focus_stop()
                    .compact_px(space::PX_6)
                    .text_color(ink.muted)
                    .expanded(false)
                    .aria_label(aria.clone())
                    .help(aria)
                    .leading(icon(&icons::CHEVRON_RIGHT, 10.0).color(ink.muted));
                let btn_el = if interactive {
                    btn.on_press(move |s: &mut App, tx: &mut Tx| {
                        s.in_view(&sc, |s| s.toggle_front_matter(tx.by_keys()));
                    })
                } else {
                    btn.el()
                };
                r = r.child(btn_el.min_w(size::CONTROL_BAR).ml(-7.0).mr(-space::PX_4));
            } else {
                let lbl = prop_count_label(model.hidden_count);
                let aria = format!("Expand {lbl}");
                let btn = Button::ghost(p, cx.v.key("fm-toggle"), lbl)
                    .sm()
                    .zone(Zone::Page)
                    .focus_stop()
                    .compact_px(space::PX_4)
                    .text_color(ink.muted)
                    .expanded(false)
                    .aria_label(aria.clone())
                    .help(aria)
                    .leading(icon(&icons::CHEVRON_RIGHT, 10.0).color(ink.muted));
                let btn_el = if interactive {
                    btn.on_press(move |s: &mut App, tx: &mut Tx| {
                        s.in_view(&sc, |s| s.toggle_front_matter(tx.by_keys()));
                    })
                } else {
                    btn.el()
                };
                r = r.child(btn_el.ml(-space::PX_4));
            }
        }
        if !model.collapsed_tags.is_empty() {
            let mut pills = row().flex_wrap().center_y().gap(space::PX_6);
            for tag in &model.collapsed_tags {
                let badge = TagBadge::tag(p, tag.clone())
                    .key(cx.v.key(&format!("fm-tag:{tag}")))
                    .aria_label(format!("Search {tag}"))
                    .help(format!("Search {tag}"));
                pills = pills.child(if clickable_tags {
                    let sc = cx.v.scope();
                    let click_tag = tag.clone();
                    badge.on_press("button", move |s: &mut App, tx| {
                        s.in_view(&sc, |s| s.search_tag(&click_tag, tx));
                    })
                } else {
                    badge.el()
                });
            }
            r = r.child(pills);
        }
        if let Some(iso) = &model.collapsed_date {
            r = r.child(text(iso.clone()).key(cx.v.key("fm-date")).font(mono_style).color(ink.muted));
        }
        if model.hidden_count > 0 && has_collapsed_visible {
            r = r.child(
                text(format!("\u{00b7} {} more", model.hidden_count))
                    .font(control_style)
                    .color(ink.faint),
            );
        }
        r
    } else {
        let total_lbl = prop_count_label(model.total_count);
        let sc = cx.v.scope();
        let toggle = Button::ghost(p, cx.v.key("fm-toggle"), total_lbl)
            .sm()
            .zone(Zone::Page)
            .focus_stop()
            .compact_px(space::PX_4)
            .text_color(ink.muted)
            .expanded(true)
            .aria_label("Collapse properties")
            .help("Collapse properties")
            .leading(icon(&icons::CHEVRON_DOWN, 10.0).color(ink.muted))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.in_view(&sc, |s| s.toggle_front_matter(tx.by_keys()));
            })
            .ml(-space::PX_4);
        row()
            .key(cx.v.key("fm-bar"))
            .w_full()
            .min_h(size::CONTROL_PANEL)
            .px(space::PX_8)
            .gap(space::PX_8)
            .center_y()
            .radius(radius::CONTROL)
            .child(toggle)
    };

    let instant = crate::motion::reduced()
        || cx.v.s.reader_of(cx.v.view).fm_toggle_source == motion::InputSource::Keyboard;
    let glide = if instant { Spring::NONE } else { motion::swap_spring() };
    let t = motion::slide_reversible(motion::Travel::Down, glide, true);

    let expanded_body = expanded.then(|| {
        let today = today_civil_days();
        let mut list = col().key(cx.v.key("fm-rows-body")).w_full().pt(space::PX_2).gap(space::PX_2).transition(t);
        for (idx, prop) in model.props.iter().enumerate() {
            let pkey = unique_prop_key(&model.props, idx);
            let row_key = cx.v.key(&format!("fm-prop:{pkey}"));

            let key_col = if prop.recognised {
                row()
                    .w(112.0)
                    .center_y()
                    .gap(space::PX_8)
                    .child(icon(prop_icon(prop), 14.0).color(ink.muted))
                    .child(text(prop.label.clone()).font(control_style).color(ink.muted).truncate().shrink().min_w(0.0))
            } else {
                row()
                    .w(112.0)
                    .center_y()
                    .child(text(prop.key.clone()).font(mono_style).color(ink.muted).truncate().shrink().min_w(0.0))
            };

            let mut is_link_row = false;
            let val_el: El = match &prop.kind {
                PropKind::Author(name) => {
                    text(name.clone()).font(control_style).color(ink.ink).truncate().shrink().min_w(0.0)
                }
                PropKind::Handle(h) => {
                    text(h.clone()).font(mono_style).color(ink.second).truncate().shrink().min_w(0.0)
                }
                PropKind::Link { url, display, .. } => {
                    is_link_row = true;
                    let link_key = cx.v.key(&format!("fm-link:{pkey}"));
                    let link_inner = row()
                        .center_y()
                        .gap(space::PX_4)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(display.clone())
                                .font(control_style)
                                .color(ink.link)
                                .truncate_middle()
                                .shrink()
                                .min_w(0.0),
                        )
                        .child(icon(&icons::ARROW_UP_RIGHT, 10.0).color(ink.link));
                    let link_el = if interactive {
                        let u = url.clone();
                        let r = focus::stop(link_inner)
                            .key(link_key.clone())
                            .min_h(size::CONTROL_BAR)
                            .px(space::PX_4)
                            .ml(-space::PX_4)
                            .radius(radius::INNER)
                            .cursor(Cursor::Pointer)
                            .role("link")
                            .label(format!("Open {display}"))
                            .help(url.clone());
                        Highlight::chrome(p, Zone::Page)
                            .hover_fill(Color::TRANSPARENT)
                            .key(link_key)
                            .apply(r)
                            .control(move |s: &mut App, tx: &mut Tx| s.follow(&u, tx))
                    } else {
                        link_inner.key(link_key)
                    };
                    let mut r = row().w_full().min_w(0.0).center_y().gap(space::PX_8).child(link_el).child(el().grow(1.0));
                    if interactive {
                        let sc_cp = cx.v.scope();
                        let u_copy = url.clone();
                        let copy_btn = IconButton::new(
                            p,
                            cx.v.key(&format!("fm-copy:{pkey}")),
                            &icons::COPY,
                            "Copy link",
                        )
                        .size(IconButtonSize::Sm)
                        .zone(Zone::Page)
                        .focus_stop()
                        .group_opacity(0.0, 1.0)
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            s.in_view(&sc_cp, |s| s.copy_front_matter_link(&u_copy, tx));
                        })
                        .mr(-space::PX_4);
                        r = r.child(copy_btn);
                    }
                    r
                }
                PropKind::Date { iso, .. } => {
                    let mut r = row()
                        .center_y()
                        .gap(space::PX_8)
                        .child(text(iso.clone()).font(mono_style).color(ink.ink));
                    if let Some(rel) = relative_date(iso, today) {
                        r = r.child(text(rel).font(control_style).color(ink.faint));
                    }
                    r
                }
                PropKind::Tags(tags) => {
                    if tags.is_empty() {
                        text("\u{2014}").font(control_style).color(ink.faint)
                    } else {
                        let mut pills = row().w_full().flex_wrap().center_y().gap(space::PX_6);
                        for (ti, tag) in tags.iter().enumerate() {
                            let badge = TagBadge::tag(p, tag.clone())
                                .key(cx.v.key(&format!("fm-grid-tag:{idx}-{ti}")))
                                .aria_label(format!("Search {tag}"))
                                .help(format!("Search {tag}"));
                            pills = pills.child(if clickable_tags {
                                let sc = cx.v.scope();
                                let click_tag = tag.clone();
                                badge.on_press("button", move |s: &mut App, tx| {
                                    s.in_view(&sc, |s| s.search_tag(&click_tag, tx));
                                })
                            } else {
                                badge.el()
                            });
                        }
                        pills
                    }
                }
                PropKind::Aliases(items) => {
                    let mut chips = row().w_full().flex_wrap().center_y().gap(space::PX_6);
                    for it in items {
                        chips = chips.child(TagBadge::new(p, it.clone()).tone(TagTone::Neutral).el());
                    }
                    chips
                }
                PropKind::CssClasses(items) => {
                    let mut chips = row().w_full().flex_wrap().center_y().gap(space::PX_6);
                    for it in items {
                        chips = chips.child(mono_chip(&ink, it));
                    }
                    chips
                }
                PropKind::Description(desc) => {
                    text(desc.clone()).font(control_style).color(ink.muted).wrap().w_full()
                }
                PropKind::Cover(src) => row()
                    .w_full()
                    .min_w(0.0)
                    .center_y()
                    .gap(space::PX_8)
                    .child(cover_thumb(cx, &ink, src))
                    .child(text(src.clone()).font(control_style).color(ink.muted).truncate().shrink().min_w(0.0)),
                PropKind::Checkbox(checked) => row()
                    .center_y()
                    .gap(space::PX_6)
                    .child(checkbox_box(p, *checked))
                    .child(text(checkbox_label(&prop.key, *checked)).font(control_style).color(ink.ink)),
                PropKind::Number(num) => text(num.clone()).font(mono_style).color(ink.ink),
                PropKind::Unrecognised(raw) => match raw {
                    PropRawValue::Text(v) => text(v.clone()).font(control_style).color(ink.ink).wrap().w_full(),
                    PropRawValue::List(items) => {
                        text(items.join(", ")).font(control_style).color(ink.ink).wrap().w_full()
                    }
                    PropRawValue::Empty => text("\u{2014}").font(control_style).color(ink.faint),
                },
            };

            let mut prop_row = row()
                .key(row_key)
                .w_full()
                .min_h(size::CONTROL_PANEL)
                .px(space::PX_8)
                .py(space::PX_2)
                .gap(space::PX_8)
                .center_y()
                .radius(radius::CONTROL)
                .hover(Zone::Page.hover(p))
                .child(key_col)
                .child(el().grow(1.0).min_w(0.0).child(val_el));
            if is_link_row {
                let hover_a = motion::hover_reveal();
                prop_row = prop_row.hover_group().hover_motion(hover_a, hover_a);
            }
            list = list.child(prop_row);
        }

        if editable {
            let sc_add = cx.v.scope();
            let add_btn = Button::ghost(p, cx.v.key("fm-add"), "Add property")
                .sm()
                .zone(Zone::Page)
                .focus_stop()
                .compact_px(space::PX_4)
                .text_color(ink.faint)
                .leading(icon(&icons::PLUS, 14.0).color(ink.faint))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.in_view(&sc_add, |s| s.add_front_matter_property(fm_line, tx));
                })
                .ml(-space::PX_4);
            list = list.child(
                row()
                    .w_full()
                    .min_h(size::CONTROL_PANEL)
                    .px(space::PX_8)
                    .center_y()
                    .radius(radius::CONTROL)
                    .child(add_btn),
            );
        }
        list
    });

    let clip = el()
        .key(cx.v.key("fm-rows-clip"))
        .w_full()
        .clip_soft(0.0)
        .motion(glide)
        .child_exit(t)
        .children(expanded_body);

    let sc_menu = cx.v.scope();
    col()
        .key(cx.v.key("fm-rows"))
        .w(cx.look.width + 2.0 * space::PX_8)
        .ml(-space::PX_8)
        .gap(0.0)
        .child(bar)
        .child(clip)
        .on_secondary_press(move |s: &mut App, at, tx| {
            s.in_view(&sc_menu, |s| s.open_menu(crate::layer::MenuOf::Block(fm_line), (at.x, at.y), tx));
        })
}

/// Top file front-matter block entry point used by `Cx::block` (WYSIWYM, mounted cards, and
/// Typeset Preview). Primary non-Typeset Preview routes directly to [`rail`] or [`rows`].
pub(super) fn section(cx: &Cx, title: &str, fields: &[Field], fm_line: usize) -> El {
    if cx.look.typeset {
        return typeset_section(cx, title, fields);
    }
    let model = front_matter_model(title, fields);
    let has_title = !model.title.is_empty();
    let has_props = !model.props.is_empty();
    match (has_title, has_props) {
        (false, false) => el(),
        (true, false) => title_heading(cx, &model.title),
        (false, true) => rows(cx, &model, fm_line),
        (true, true) => col()
            .w_full()
            .gap(space::PX_16)
            .child(title_heading(cx, &model.title))
            .child(rows(cx, &model, fm_line)),
    }
}

/// The tone of a `status` or `state` value for Typeset colophon display (BLK-94).
fn status_tone(cx: &Cx, key: &str, value: &str) -> Option<Color> {
    if !matches!(key.to_ascii_lowercase().as_str(), "status" | "state") {
        return None;
    }
    let v = value.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| v.contains(w));
    let c = &cx.look.c;
    if any(&["accept", "approv", "done", "complete", "shipped", "merged", "final", "publish", "active", "ready", "resolved", "live"]) {
        Some(c.green)
    } else if any(&["draft", "propos", "wip", "progress", "pending", "review", "open", "todo", "planned", "exploring"]) {
        Some(c.yellow)
    } else if any(&["reject", "deprecat", "supersed", "block", "abandon", "closed", "cancel", "obsolete", "failed"]) {
        Some(c.red)
    } else {
        None
    }
}

/// Title-cases a front-matter key (`preview-layout` -> `Preview-Layout`) so `Latin Modern Roman
/// Caps` renders authentic cap-and-small-caps colophon labels.
fn typeset_key_label(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    let mut cap_next = true;
    for ch in key.chars() {
        if ch == '-' || ch == '_' || ch == ' ' {
            out.push(if ch == '_' { ' ' } else { ch });
            cap_next = true;
        } else if cap_next {
            for up in ch.to_uppercase() {
                out.push(up);
            }
            cap_next = false;
        } else {
            for lo in ch.to_lowercase() {
                out.push(lo);
            }
        }
    }
    out
}

/// Delicate middot separator matching Latin Modern editorial typography.
fn typeset_dot(c: &Roles, sz: f32) -> El {
    text("\u{00b7}")
        .font(TextStyle::new(sz, 400.0).family(crate::theme::LATIN_MODERN).lh(line(sz, 1.35)))
        .color(c.faint)
}

/// Editorial Latin Modern front-matter bar + booktabs colophon for Preview `Typeset` layout.
fn typeset_section(cx: &Cx, title: &str, fields: &[Field]) -> El {
    let summary = front_matter_summary(title, fields);
    let has_inline = !summary.tags.is_empty() || summary.status.is_some() || summary.date.is_some();
    if !has_inline && summary.more == 0 {
        return el();
    }

    let c = &cx.look.c;
    let meta_sz = r(cx.look.b * 0.78);
    let interactive = cx.selectable && cx.doc.is_some();
    let expanded = interactive && cx.v.s.front_matter_expanded_of(cx.v.view);
    let clickable_tags = interactive && !cx.v.s.note_mode();

    let mut bar = row()
        .w_full()
        .min_h(size::CONTROL_BAR)
        .flex_wrap()
        .center_y()
        .justify_center()
        .gap(space::PX_4);
    if interactive {
        bar = bar.key(cx.v.key("fm-bar"));
    }

    let mut need_dot = false;
    for (ti, tag) in summary.tags.iter().enumerate() {
        if ti > 0 {
            bar = bar.child(typeset_dot(c, meta_sz));
        }
        let mut badge = TagBadge::new(cx.v.p, tag.clone())
            .aria_label(format!("Search #{tag}"))
            .help(format!("Search #{tag}"))
            .typeset(meta_sz);
        if interactive {
            badge = badge.key(cx.v.key(&format!("fm-tag:{tag}")));
        }
        bar = bar.child(if clickable_tags {
            let click_tag = tag.clone();
            badge.on_press("button", move |s: &mut App, tx| s.search_tag(&click_tag, tx))
        } else {
            badge.el()
        });
        need_dot = true;
    }

    if let Some((ref key, ref val)) = summary.status {
        if need_dot {
            bar = bar.child(typeset_dot(c, meta_sz));
        }
        let mut badge = TagBadge::new(cx.v.p, val.clone())
            .tone(match status_tone(cx, key, val) {
                Some(col) => TagTone::Tinted(col),
                None => TagTone::Neutral,
            })
            .typeset(meta_sz);
        if interactive {
            badge = badge.key("fm-status");
        }
        bar = bar.child(badge.el());
        need_dot = true;
    }

    if let Some(ref date) = summary.date {
        if need_dot {
            bar = bar.child(typeset_dot(c, meta_sz));
        }
        let date_font = TextStyle::new(meta_sz, 400.0)
            .family(crate::theme::LATIN_MODERN)
            .italic()
            .lh(line(meta_sz, 1.35))
            .features("'lnum' 1, 'tnum' 1");
        let mut d = text(date.clone()).font(date_font).color(c.readable_dim()).px(space::PX_2);
        if interactive {
            d = d.key("fm-date");
        }
        bar = bar.child(d);
        need_dot = true;
    }

    if summary.more > 0 {
        if need_dot {
            bar = bar.child(typeset_dot(c, meta_sz));
        }
        let more_label = if expanded {
            if has_inline { "hide".to_string() } else { "hide metadata".to_string() }
        } else if has_inline {
            format!("{} more", summary.more)
        } else {
            format!("metadata ({})", summary.more)
        };
        if interactive {
            let aria = if expanded {
                "Collapse properties".to_string()
            } else {
                format!("Show {} more {}", summary.more, if summary.more == 1 { "property" } else { "properties" })
            };
            let sc = cx.v.scope();
            let btn = Button::ghost(cx.v.p, cx.v.key("fm-toggle"), more_label)
                .sm()
                .zone(Zone::Page)
                .focus_stop()
                .expanded(expanded)
                .aria_label(aria.clone())
                .help(aria)
                .typeset(meta_sz);
            bar = bar.child(btn.on_press(move |s: &mut App, tx: &mut Tx| {
                s.in_view(&sc, |s| s.toggle_front_matter(tx.by_keys()));
            }));
        } else {
            let lbl_font = TextStyle::new(meta_sz, 400.0)
                .family(crate::theme::LATIN_MODERN)
                .italic()
                .lh(line(meta_sz, 1.35));
            bar = bar.child(text(more_label).font(lbl_font).color(c.readable_dim()));
        }
    }

    if !interactive || summary.more == 0 {
        return bar;
    }

    let instant = crate::motion::reduced()
        || cx.v.s.reader_of(cx.v.view).fm_toggle_source == motion::InputSource::Keyboard;
    let glide = if instant { Spring::NONE } else { motion::swap_spring() };
    let t = motion::slide_reversible(motion::Travel::Down, glide, true);
    let grid_wrap = expanded.then(|| {
        el().key("fm-card-wrap")
            .w_full()
            .pt(space::PX_8)
            .transition(t)
            .child(typeset_card(cx, title, fields).key("fm-card"))
    });
    let grid_clip = el()
        .key("fm-card-clip")
        .w_full()
        .clip_soft(0.0)
        .motion(glide)
        .child_exit(t)
        .children(grid_wrap);

    col().key("fm").w_full().child(bar).child(grid_clip)
}

/// Booktabs-ruled scholarly colophon for expanded front matter in Preview `Typeset` layout.
fn typeset_card(cx: &Cx, title: &str, fields: &[Field]) -> El {
    let look = cx.look;
    let c = &look.c;
    let b = look.b;
    let ks = r(b * 0.78);
    let vs = r(b * 0.88);
    let key_style = TextStyle::new(ks, 400.0)
        .family(crate::theme::LATIN_MODERN_CAPS)
        .lh(line(ks, 1.4))
        .tracking(0.5);
    let val_style = TextStyle::new(vs, 400.0)
        .family(crate::theme::LATIN_MODERN)
        .lh(line(vs, 1.45))
        .features("'lnum' 1, 'tnum' 1, 'kern' 1, 'liga' 1");
    let widest = fields
        .iter()
        .map(|f| rune::text::advance(&typeset_key_label(&f.key), key_style))
        .fold(0.0, f32::max);
    let key_w = widest.min(8.5 * b).ceil() + r(b * 1.4);
    let row_gap = r(b * 0.35);
    let rule_col = c.strong.alpha(0.45);
    let mid_col = c.hairline;

    let mut body = col().key("body").w_full().gap(row_gap);
    if !title.is_empty() {
        let ts = r(b * 0.86);
        let title_style = TextStyle::new(ts, 400.0)
            .family(crate::theme::LATIN_MODERN_CAPS)
            .lh(line(ts, 1.35))
            .tracking(0.8);
        body = body
            .child(
                cx.selectable_text(text(title.to_string()).key("title").font(title_style).color(c.strong).wrap())
                    .w_full()
                    .pb(r(b * 0.35)),
            )
            .child(el().w_full().h(0.5).fill(mid_col).mb(r(b * 0.2)));
    }

    let rh = line(vs, 1.45);
    let mut rows = col().key("rows").w_full().gap(row_gap);
    for (i, f) in fields.iter().enumerate() {
        let is_tags = matches!(f.key.to_ascii_lowercase().as_str(), "tags" | "tag") && cx.doc.is_some();
        let clickable_tags = is_tags && cx.selectable && !cx.v.s.note_mode();
        let make_tag = |j: usize, clean: String| {
            let badge = TagBadge::new(cx.v.p, clean.clone())
                .typeset(ks)
                .key(format!("fm-grid-tag:{i}-{j}"))
                .aria_label(format!("Search #{clean}"))
                .help(format!("Search #{clean}"));
            if clickable_tags {
                let click_tag = clean;
                badge.on_press("button", move |s: &mut App, tx| s.search_tag(&click_tag, tx))
            } else {
                badge.el()
            }
        };

        let value: El = match f.kind {
            FieldKind::Pill if is_tags => {
                let parts = front_matter_tags(f);
                let mut r_ = row().w_full().min_h(rh).flex_wrap().center_y().gap(space::PX_4).ml(-space::PX_4);
                for (j, clean) in parts.into_iter().enumerate() {
                    if j > 0 {
                        r_ = r_.child(typeset_dot(c, ks));
                    }
                    r_ = r_.child(make_tag(j, clean));
                }
                r_
            }
            FieldKind::Pill => {
                if let Some(col) = status_tone(cx, &f.key, &f.value) {
                    let ink = Roles::readable_on(col, cx.v.p.bg, 4.5);
                    row().w_full().min_h(rh).center_y().child(
                        cx.selectable_text(text(typeset_key_label(&f.value)).font(key_style).color(ink)),
                    )
                } else {
                    row().w_full().min_h(rh).center_y().child(
                        cx.selectable_text(text(f.value.clone()).font(val_style).color(c.text).wrap()),
                    )
                }
            }
            FieldKind::List if is_tags => {
                let mut r_ = row().w_full().min_h(rh).flex_wrap().center_y().gap(space::PX_4).ml(-space::PX_4);
                for (j, clean) in front_matter_tags(f).into_iter().enumerate() {
                    if j > 0 {
                        r_ = r_.child(typeset_dot(c, ks));
                    }
                    r_ = r_.child(make_tag(j, clean));
                }
                r_
            }
            FieldKind::List => {
                let mut r_ = row().w_full().min_h(rh).flex_wrap().center_y().gap(space::PX_6);
                for (j, it) in f.items.iter().enumerate() {
                    if j > 0 {
                        r_ = r_.child(typeset_dot(c, vs));
                    }
                    r_ = r_.child(cx.selectable_text(text(it.clone()).key(format!("v-{j}")).font(val_style).color(c.text)));
                }
                r_
            }
            FieldKind::Link => {
                let mut rich = Rich::default();
                let run = Run { t: f.value.clone(), link: Some(Link::Url(f.value.clone())), ..Run::default() };
                rich.runs(&[run], cx, super::Tone { color: c.text, size: vs, lead: 1.45, contained: true, quote_depth: 0 });
                row().w_full().min_h(rh).center_y().child(rich.el(val_style, c.text, cx.sel()).truncate_middle())
            }
            FieldKind::Empty => row().w_full().min_h(rh).center_y().child(text("\u{2014}").font(val_style).color(c.ghost)),
            FieldKind::Text => cx.selectable_text(text(f.value.clone()).font(val_style).color(c.text).wrap()).w_full(),
        };

        let key = text(typeset_key_label(&f.key))
            .key("key")
            .font(key_style)
            .color(c.readable_dim())
            .truncate()
            .w(key_w - b);
        let key_box = row().w(key_w).min_h(rh).center_y().child(key);
        rows = rows.child(
            row()
                .key(format!("f-{i}"))
                .w_full()
                .items_start()
                .child(key_box)
                .child(el().key("value").grow(1.0).min_w(0.0).child(value)),
        );
    }
    body = body.child(rows);

    col()
        .w_full()
        .child(el().w_full().h(1.0).fill(rule_col))
        .child(el().w_full().py(r(b * 0.7)).px(r(b * 0.2)).child(body))
        .child(el().w_full().h(1.0).fill(rule_col))
}
