//! Front matter in Preview (`P-PRV-01`, `BLK-85` to `BLK-99`): collapses by default into a single
//! borderless `24 pt` metadata line directly above the note title and unfolds smoothly downward
//! (`Travel::Down`) into the full tonal property grid on click or `Enter`.

use rune::{Color, El, Icon, Spring, TextCase, TextStyle, col, el, row, text};

use super::{Cx, Rich};
use crate::blocks::{Field, FieldKind, Link, Run, front_matter_summary, front_matter_tags, is_front_matter_date};
use crate::page::{line, r, step};
use crate::ui::components::{Button, TagBadge, TagTone};
use crate::ui::icons;
use crate::ui::styles;
use crate::ui::tokens::{Zone, motion, size, space};

/// The tone of a `status` or `state` value (BLK-94).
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

/// Canonical tag/metadata chip in front matter, delegating to [`TagBadge`].
fn front_badge(cx: &Cx, label: &str, tone: Option<Color>, glyph: Option<&'static Icon>) -> El {
    let mut b = TagBadge::new(cx.v.p, label.to_string()).tone(match tone {
        None => TagTone::Neutral,
        Some(col) => TagTone::Tinted(col),
    });
    if let Some(g) = glyph {
        b = b.leading_icon(g);
    }
    b.el()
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
fn typeset_dot(c: &crate::roles::Roles, sz: f32) -> El {
    text("\u{00b7}")
        .font(TextStyle::new(sz, 400.0).family(crate::theme::LATIN_MODERN).lh(line(sz, 1.35)))
        .color(c.faint)
}

/// Top file front-matter section (`P-PRV-01`): a single borderless `24 pt` metadata line (tag
/// chips, optional status pill, mono date, and `· N more` button) that unfolds smoothly downward
/// (`Travel::Down`) into the tonal property grid. In `Typeset` layout, renders directly on the
/// bare page in Latin Modern small caps and italics with booktabs rules when expanded.
pub(super) fn section(cx: &Cx, title: &str, fields: &[Field]) -> El {
    let summary = front_matter_summary(title, fields);
    let has_inline = !summary.tags.is_empty() || summary.status.is_some() || summary.date.is_some();
    if !has_inline && summary.more == 0 {
        return el();
    }

    let typeset = cx.look.typeset;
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
        .gap(if typeset { space::PX_4 } else { space::PX_6 });
    if typeset {
        bar = bar.justify_center();
    }
    if interactive {
        bar = bar.key(cx.v.key("fm-bar"));
    }

    let mut need_dot = false;
    for (ti, tag) in summary.tags.iter().enumerate() {
        if typeset && ti > 0 {
            bar = bar.child(typeset_dot(c, meta_sz));
        }
        let mut badge = if typeset {
            TagBadge::new(cx.v.p, tag.clone())
                .aria_label(format!("Search #{tag}"))
                .help(format!("Search #{tag}"))
                .typeset(meta_sz)
        } else {
            TagBadge::tag(cx.v.p, tag.clone())
                .aria_label(format!("Search {tag}"))
                .help(format!("Search {tag}"))
        };
        if interactive {
            badge = badge.key(cx.v.key(&format!("fm-tag:{tag}")));
        }
        bar = bar.child(if clickable_tags {
            let click_tag = tag.clone();
            badge.on_press("button", move |s: &mut crate::app::App, tx| s.search_tag(&click_tag, tx))
        } else {
            badge.el()
        });
        need_dot = true;
    }

    if let Some((ref key, ref val)) = summary.status {
        if typeset && need_dot {
            bar = bar.child(typeset_dot(c, meta_sz));
        }
        let mut badge = TagBadge::new(cx.v.p, val.clone()).tone(match status_tone(cx, key, val) {
            Some(col) => TagTone::Tinted(col),
            None => TagTone::Neutral,
        });
        if typeset {
            badge = badge.typeset(meta_sz);
        }
        if interactive {
            badge = badge.key("fm-status");
        }
        bar = bar.child(badge.el());
        need_dot = true;
    }

    if let Some(ref date) = summary.date {
        if typeset && need_dot {
            bar = bar.child(typeset_dot(c, meta_sz));
        }
        let date_font = if typeset {
            TextStyle::new(meta_sz, 400.0)
                .family(crate::theme::LATIN_MODERN)
                .italic()
                .lh(line(meta_sz, 1.35))
                .features("'lnum' 1, 'tnum' 1")
        } else {
            styles::literal(styles::scale::MONO_SM)
        };
        let mut d = text(date.clone()).font(date_font).color(c.readable_dim());
        if typeset {
            d = d.px(space::PX_2);
        }
        if interactive {
            d = d.key("fm-date");
        }
        bar = bar.child(d);
        need_dot = true;
    }

    if summary.more > 0 {
        if need_dot {
            bar = bar.child(if typeset {
                typeset_dot(c, meta_sz)
            } else {
                text("\u{00b7}").font(styles::control()).color(c.faint)
            });
        }
        let more_label = if expanded {
            if has_inline {
                if typeset { "hide".to_string() } else { "Hide".to_string() }
            } else if typeset {
                "hide metadata".to_string()
            } else {
                "Hide properties".to_string()
            }
        } else if has_inline {
            format!("{} more", summary.more)
        } else if typeset {
            format!("metadata ({})", summary.more)
        } else {
            format!("Properties ({})", summary.more)
        };
        if interactive {
            let aria = if expanded {
                "Collapse front matter".to_string()
            } else {
                format!(
                    "Show {} more front matter {}",
                    summary.more,
                    if summary.more == 1 { "property" } else { "properties" }
                )
            };
            let sc = cx.v.scope();
            let mut btn = Button::ghost(cx.v.p, cx.v.key("fm-toggle"), more_label)
                .sm()
                .zone(Zone::Page)
                .focus_stop()
                .expanded(expanded)
                .aria_label(aria.clone())
                .help(aria);
            if typeset {
                btn = btn.typeset(meta_sz);
            }
            bar = bar.child(btn.on_press(move |s: &mut crate::app::App, _tx| s.in_view(&sc, |s| s.toggle_front_matter())));
        } else {
            let lbl_font = if typeset {
                TextStyle::new(meta_sz, 400.0)
                    .family(crate::theme::LATIN_MODERN)
                    .italic()
                    .lh(line(meta_sz, 1.35))
            } else {
                styles::control()
            };
            bar = bar.child(text(more_label).font(lbl_font).color(c.readable_dim()));
        }
    }

    if !interactive || summary.more == 0 {
        return bar;
    }

    let glide = if crate::motion::reduced() { Spring::NONE } else { motion::layout_glide_spring() };
    let t = motion::slide_reversible(motion::Travel::Down, glide, true);
    let grid_wrap = expanded.then(|| {
        el().key("fm-card-wrap")
            .w_full()
            .pt(space::PX_8)
            .transition(t)
            .child(card(cx, title, fields).key("fm-card"))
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

/// Booktabs-ruled scholarly colophon for expanded front matter in Preview `Typeset` layout:
/// bare paper background (no grey card fill or rounded UI pills), cap-and-small-caps keys, and
/// Latin Modern prose/tag values.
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
                badge.on_press("button", move |s: &mut crate::app::App, tx| s.search_tag(&click_tag, tx))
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
                    let ink = crate::roles::Roles::readable_on(col, cx.v.p.bg, 4.5);
                    row().w_full().min_h(rh).center_y().child(
                        cx.selectable_text(
                            text(typeset_key_label(&f.value))
                                .font(key_style)
                                .color(ink),
                        ),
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

pub(super) fn card(cx: &Cx, title: &str, fields: &[Field]) -> El {
    if cx.look.typeset {
        return typeset_card(cx, title, fields);
    }
    let look = cx.look;
    let c = &look.c;
    let b = look.b;
    let pad = r(b * 1.2);
    let ks = r(b * 0.74);
    let key_style = TextStyle::new(ks, 400.0).family(look.mono).lh(line(ks, 1.3)).tracking(0.8);
    let widest = fields.iter().map(|f| rune::text::advance(&f.key.to_uppercase(), key_style)).fold(0.0, f32::max);
    let key_w = widest.min(9.0 * b).ceil() + r(b * 1.2);
    let vs = r(b * 0.9);
    // The title, then the rows, a row gap apart (BLK-91).
    let gap = r(b * 0.55);
    let mut body = col().key("body").w_full().gap(gap);
    if !title.is_empty() {
        let ts = step(b, 1.5);
        body = body.child(cx.selectable_text(text(title.to_string()).key("title").font(TextStyle::new(ts, 700.0).family(look.family).lh(line(ts, 1.3))).color(c.strong).wrap()).w_full().pb(r(b * 0.6)));
    }
    // Rows sit at the top, each key centred in a box a row tall, as are one-line values; text
    // and lists start a little down so their first line meets the key (BLK-92 to BLK-98).
    let rh = r(b * 1.55);
    let one_line = |e: El| row().w_full().h(rh).center_y().child(e);
    let mut rows = col().key("rows").w_full().gap(gap);
    for (i, f) in fields.iter().enumerate() {
        let is_tags = matches!(f.key.to_ascii_lowercase().as_str(), "tags" | "tag") && cx.doc.is_some();
        let clickable_tags = is_tags && cx.selectable && !cx.v.s.note_mode();
        let make_tag = |j: usize, clean: String| {
            let badge = TagBadge::tag(cx.v.p, clean.clone())
                .on_surface(c.on_page(c.card))
                .key(format!("fm-grid-tag:{i}-{j}"))
                .aria_label(format!("Search {clean}"))
                .help(format!("Search {clean}"));
            if clickable_tags {
                let click_tag = clean;
                badge.on_press("button", move |s: &mut crate::app::App, tx| s.search_tag(&click_tag, tx))
            } else {
                badge.el()
            }
        };
        let value: El = match f.kind {
            FieldKind::Pill if is_tags => {
                let parts = front_matter_tags(f);
                if parts.len() > 1 {
                    let mut r_ = row().w_full().flex_wrap().gap(r(b * 0.35)).pt(((b * 1.55 - 20.0) / 2.0).round().max(0.0));
                    for (j, clean) in parts.into_iter().enumerate() {
                        r_ = r_.child(make_tag(j, clean));
                    }
                    r_
                } else {
                    let clean = parts.into_iter().next().unwrap_or_else(|| f.value.trim().trim_start_matches('#').to_string());
                    one_line(make_tag(0, clean))
                }
            }
            FieldKind::Pill => {
                let glyph = is_front_matter_date(&f.value).then_some(&icons::CALENDAR);
                one_line(front_badge(cx, &f.value, status_tone(cx, &f.key, &f.value), glyph))
            }
            FieldKind::List => {
                let mut r_ = row().w_full().flex_wrap().gap(r(b * 0.35)).pt(((b * 1.55 - 20.0) / 2.0).round().max(0.0));
                if is_tags {
                    for (j, clean) in front_matter_tags(f).into_iter().enumerate() {
                        r_ = r_.child(make_tag(j, clean));
                    }
                } else {
                    for (j, it) in f.items.iter().enumerate() {
                        r_ = r_.child(front_badge(cx, it, None, None).key(format!("v-{j}")));
                    }
                }
                r_
            }
            FieldKind::Link => {
                let mut rich = Rich::default();
                let run = Run { t: f.value.clone(), link: Some(Link::Url(f.value.clone())), ..Run::default() };
                rich.runs(&[run], cx, super::Tone { color: c.link, size: vs, lead: 1.5, contained: true, quote_depth: 0 });
                // One line, cut in the middle when it is wider than the value column.
                one_line(rich.el(look.prose(vs, 1.5), c.link, cx.sel()).truncate_middle())
            }
            FieldKind::Empty => one_line(text("\u{2014}").font(look.prose(vs, 1.5)).color(c.ghost)),
            FieldKind::Text => cx.selectable_text(text(f.value.clone()).font(look.prose(vs, 1.5)).color(c.text).wrap()).w_full().pt(((b * 1.55 - vs * 1.5) / 2.0).round().max(0.0)),
        };
        let key = text(f.key.clone()).key("key").font(key_style).color(c.faint).text_case(TextCase::Uppercase).truncate().w(key_w - b);
        let key = el().w(key_w).h(rh).center_y().child(key);
        rows = rows.child(row().key(format!("f-{i}")).w_full().items_start().child(key).child(el().key("value").grow(1.0).min_w(0.0).child(value)));
    }
    body = body.child(rows);
    el().w_full().padding(pad).radius(6.0).fill(c.card).child(body)
}
