//! Kanban card input-multiselect Tag Picker (`Layer::TagPicker`, `t`): a `Ctrl+K`-style modal
//! with removable selected-tag pills, live search/create input, Tab tag completion, Space/click
//! multi-toggling in one pass, and results split into `Board` and `All notes` sections.

use rune::{El, Key, KeyEvent, Tx, col, el, icon, row, text, text_input};

use super::V;
use super::components::{Hint, Button, Highlight, checkbox_box, key_hint, tag_badge};
use super::icons::PLUS;
use super::layer::Card;
use super::styles::{self, nav};
use super::tokens::{radius, size, space};
use crate::app::App;
use crate::board_app::{TagPickerRow, TagRowKind, sanitize_tag_input, tag_picker_rows};
use crate::layer::TagPicker;
use crate::roles::Roles;

const ROW_H: f32 = size::MENU_ROW;
const ROW_GAP: f32 = space::GAP_MICRO;
const LIST_PAD: f32 = space::PAD_CARD_COMPACT;
const LAYER_BOTTOM: f32 = 20.0;

pub(super) fn tag_picker(v: V, tp: &TagPicker) -> Card {
    let p = v.p;
    let c = Roles::new(p);
    let rows = tag_picker_rows(tp);
    let idx = tp.idx.min(rows.len().saturating_sub(1));

    let mut leading_chips = row().gap(space::PX_8).flex_wrap().center_y().child(tag_badge(
        p,
        if tp.targets.len() > 1 { format!("tags · {}", tp.targets.len()) } else { "tags".into() },
    ));
    for (pi, tg) in tp.selected.iter().enumerate() {
        let tg_rm = tg.clone();
        let pill = super::components::TagBadge::new(p, tg.clone())
            .hash()
            .key(format!("tag-picker-pill:{pi}"))
            .removable(format!("tag-picker-pill-rm:{pi}"), format!("Remove #{tg}"), move |s: &mut App, tx| {
                s.tag_picker_toggle(&tg_rm, false);
                tx.focus("tag-picker-input", false);
            });
        leading_chips = leading_chips.child(pill);
    }

    let input_row = super::components::SearchField::header(p, "tag-picker-head")
        .wrap_leading(true)
        .leading(leading_chips)
        .clearable(!tp.q.text.is_empty(), "tag-picker-clear", "Clear tag filter", |s: &mut App, tx| {
            if let Some(tp) = s.tag_picker_mut() {
                tp.q = rune::TextEdit::new("");
                tp.idx = 0;
            }
            tx.focus("tag-picker-input", false);
        })
        .build(
            text_input(&tp.q, nav(styles::scale::CONTROL, false))
                .key("tag-picker-input")
                .single_line()
                .px(2.0)
                .py(1.0)
                .grow(1.0)
                .min_w(140.0)
                .color(p.ink)
                .label("Filter or add tags")
                .hint("Filter or add tags…", super::styles::placeholder_ink(p))
                .caret(p.ink, p.sel)
                .on_edit(tag_field)
                .on_input_change(|s: &mut App, _| {
                    if let Some(tp) = s.tag_picker_mut() {
                        tp.idx = 0;
                    }
                })
                .on_input_key(on_tag_key),
        );

    // Split results list: BOARD section, ALL NOTES section, and optional Create row.
    let mut list = col()
        .key("tag-picker-items")
        .w_full()
        .padding(LIST_PAD)
        .gap(ROW_GAP)
        .role("listbox")
        .label("Tags");

    let mut shown_board_hdr = false;
    let mut shown_all_hdr = false;
    for (i, item) in rows.iter().enumerate() {
        if item.kind == TagRowKind::Board && !shown_board_hdr {
            shown_board_hdr = true;
            list = list.child(section_hdr(p, "tag-sec-board", "Board"));
        } else if item.kind == TagRowKind::All && !shown_all_hdr {
            shown_all_hdr = true;
            list = list.child(section_hdr(p, "tag-sec-all", "All notes"));
        }
        let checked = tp.selected.iter().any(|t| t.eq_ignore_ascii_case(&item.tag));
        let active = i == idx;
        list = list.child(tag_row(p, &c, i, item, checked, active));
    }

    if rows.is_empty() {
        list = list.child(super::components::EmptyState::compact(
            p,
            "tag-picker-empty",
            "Type a tag name and press Enter to add",
        ).el());
    }

    let list_max_h = (v.vh - (v.vh * super::components::PICKER_TOP_FRAC).round() - 90.0 - super::components::PICKER_FOOTER_H - LAYER_BOTTOM).clamp(160.0, 360.0);
    super::components::PickerModal::new(
        p,
        "tag-picker-card",
        "tag-picker",
        "tag-picker-scroll",
        "tag-picker-foot",
        "Edit card tags",
        input_row,
        list,
    )
    .max_list_h(list_max_h)
    .footer_hints(vec![
        key_hint(p, "Tab", "Complete", p.mute),
        key_hint(p, "Space", "Toggle", p.mute),
        key_hint(p, "Enter", "Add / apply", p.mute),
        key_hint(p, "Esc", "Cancel", p.mute),
    ])
    .footer_right(
        Button::primary(p, "tag-picker-apply", "Apply")
            .sm()
            .on_press(|s: &mut App, tx| s.tag_picker_apply(tx)),
    )
    .build(v.vh)
}

fn section_hdr(p: &crate::theme::Pal, key: &'static str, title: &'static str) -> El {
    row()
        .key(key)
        .w_full()
        .h(size::CONTROL_BAR)
        .px(space::PX_8)
        .center_y()
        .child(styles::caption(title, true, p))
}

fn tag_row(
    p: &crate::theme::Pal,
    c: &Roles,
    i: usize,
    item: &TagPickerRow,
    checked: bool,
    active: bool,
) -> El {
    let tg = item.tag.clone();
    let mut inner = row()
        .key(format!("tag-picker-row:{i}"))
        .w_full()
        .h(ROW_H)
        .px(space::PX_8)
        .gap(space::GAP_CONTROL)
        .center_y()
        .radius(radius::CONTROL)
        .cursor(rune::Cursor::Pointer)
        .role("option")
        .focus_selected(checked)
        .label(format!("#{}", item.tag));

    if item.kind == TagRowKind::Create {
        inner = inner
            .child(icon(&PLUS, 13.0).color(p.acc))
            .child(text(format!("Create #{}", item.tag)).font(nav(styles::scale::CONTROL, true)).color(p.acc))
            .child(el().grow(1.0));
    } else {
        inner = inner
            .child(checkbox_box(p, checked))
            .child(tag_badge(p, format!("#{}", item.tag)))
            .child(el().grow(1.0));
        if let Some(n) = item.count {
            inner = inner.child(
                text(n.to_string())
                    .font(styles::small().features(styles::INTER_FEATURES_TNUM))
                    .color(c.faint),
            );
        }
    }

    let tg_click = tg;
    Highlight::controlled(p, active)
        .apply(
            inner
                .on_hover(move |s: &mut App| {
                    if let Some(tp) = s.tag_picker_mut() {
                        tp.idx = i;
                    }
                })
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.tag_picker_toggle(&tg_click, true);
                    tx.focus("tag-picker-input", false);
                }),
        )
}

fn tag_field(s: &mut App) -> &mut rune::TextEdit {
    if s.tag_picker().is_some() {
        return &mut s.tag_picker_mut().expect("checked above").q;
    }
    s.field("tag-picker-closed", String::new)
}

fn on_tag_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    if m.logo {
        return false;
    }
    // Esc clears non-empty search query first, then closes without writing.
    if ev.key == Key::Escape {
        if let Some(tp) = s.tag_picker_mut()
            && !tp.q.text.is_empty()
        {
            tp.q = rune::TextEdit::new("");
            tp.idx = 0;
            return true;
        }
        s.dismiss(tx);
        return true;
    }
    // Ctrl+Enter applies immediately and closes.
    if ev.key == Key::Enter && m.cmd && !m.alt && !m.shift {
        let pending = s.tag_picker().map(|tp| sanitize_tag_input(&tp.q.text)).unwrap_or_default();
        if !pending.is_empty() {
            let rows = s.tag_picker().map(tag_picker_rows).unwrap_or_default();
            let pick = s
                .tag_picker()
                .and_then(|tp| rows.get(tp.idx.min(rows.len().saturating_sub(1))).map(|r| r.tag.clone()))
                .unwrap_or(pending);
            let already = s.tag_picker().is_some_and(|tp| tp.selected.iter().any(|t| t.eq_ignore_ascii_case(&pick)));
            if !already {
                s.tag_picker_toggle(&pick, true);
            }
        }
        s.tag_picker_apply(tx);
        return true;
    }
    if m.cmd || m.alt {
        return false;
    }
    let rows = s.tag_picker().map(tag_picker_rows).unwrap_or_default();
    match &ev.key {
        Key::Down => {
            if let Some(tp) = s.tag_picker_mut()
                && !rows.is_empty()
            {
                tp.idx = (tp.idx + 1) % rows.len();
                tx.scroll_into_view(format!("tag-picker-row:{}", tp.idx));
            }
            true
        }
        Key::Up => {
            if let Some(tp) = s.tag_picker_mut()
                && !rows.is_empty()
            {
                tp.idx = if tp.idx == 0 { rows.len() - 1 } else { tp.idx - 1 };
                tx.scroll_into_view(format!("tag-picker-row:{}", tp.idx));
            }
            true
        }
        Key::Tab => {
            s.tag_picker_tab();
            true
        }
        Key::Text(t) if t == " " => {
            if let Some(tp) = s.tag_picker()
                && let Some(row) = rows.get(tp.idx.min(rows.len().saturating_sub(1)))
            {
                let tg = row.tag.clone();
                s.tag_picker_toggle(&tg, true);
            }
            true
        }
        Key::Enter => {
            let q_empty = s.tag_picker().is_none_or(|tp| tp.q.text.trim().is_empty());
            if q_empty {
                s.tag_picker_apply(tx);
            } else if let Some(tp) = s.tag_picker()
                && let Some(row) = rows.get(tp.idx.min(rows.len().saturating_sub(1)))
            {
                let tg = row.tag.clone();
                s.tag_picker_toggle(&tg, true);
            }
            true
        }
        Key::Backspace => {
            let empty = s.tag_picker().is_some_and(|tp| tp.q.text.is_empty());
            if empty {
                if let Some(tp) = s.tag_picker_mut() {
                    tp.selected.pop();
                }
                true
            } else {
                false
            }
        }
        _ => false,
    }
}
