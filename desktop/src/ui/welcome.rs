//! The welcome screen: create or open a folder, or pick a recent one.

use rune::{El, ScrollSpec, col, el, row, text, text_input};

use super::components::{
    Hint, Button, Control, Highlight, IconButton, IconButtonSize, MARK, MARK_ON_INK, TagBadge, TagTone, action_card, choice_card, dots, label,
    section_header,
};
use super::icons::CLOSE;
use super::tokens::{Zone, space};
use super::{V, baseline_shift};
use crate::app::App;
use crate::store::tilde;
use super::styles::{caption, literal, sans, scale, weight};

pub fn welcome(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let bar = row()
        .key("welcome-bar")
        .h(super::titlebar::BAR_H)
        .w_full()
        .pl(14.0)
        .center_y()
        .window_drag()
        .child(dots(p))
        .child(el().grow(1.0))
        .child(el().w(v.trailing));

    // The logo's horizontal lockup: the mark, a gap of a quarter of its width, the wordmark.
    let lockup = row()
        .key("lockup")
        .gap(space::PX_16)
        .center_y()
        .label("Tarn")
        .child(rune::icon(if p.dark { &MARK_ON_INK } else { &MARK }, 48.0).a11y_hidden())
        .child(label("tarn", sans(scale::DISPLAY_SM, weight::SEMIBOLD).lh(scale::DISPLAY_SM), p.ink).a11y_hidden());

    let actions = match &s.creating {
        None => col()
            .key("actions")
            .gap(8.0)
            .child(action_card(p, "create", None, "Create a new folder", "Start an empty folder of notes anywhere on your disk.", |s, tx| {
                let mut e = rune::TextEdit::new("");
                e.focused = true;
                s.creating = Some(e);
                tx.focus("new-vault", false);
            }))
            .child(action_card(p, "open", None, "Open a folder…", "Use any folder of .md files you already have.", |s, tx| s.open_folder_dialog(tx))),
        Some(edit) => {
            let path = tilde(&s.new_vault_path());
            col()
                .key("creating")
                .gap(space::PX_12)
                .padding(space::PX_16)
                .border(super::tokens::border::HAIRLINE, p.line)
                .border_layout()
                .radius(super::tokens::radius::DIALOG)
                .child(label("Folder name", sans(scale::CONTROL, weight::MEDIUM), p.ink2))
                .child(
                    super::components::input_frame(p, "new-vault-box", super::components::InputSize::Dialog, false, edit.focused)
                        .px(super::tokens::space::PAD_INPUT_X)
                        .child(
                            text_input(edit, super::styles::field())
                                .key("new-vault")
                                .single_line()
                                .grow(1.0)
                                .color(p.ink)
                                .label("Folder name")
                                .hint("My notes", super::styles::placeholder_ink(p))
                                .caret(p.ink, p.sel)
                                .on_edit(|s: &mut App| s.creating.get_or_insert_with(|| rune::TextEdit::new("")))
                                .on_input_key(|s: &mut App, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
                                    for a in s.keymap.lookup(crate::keymap::Ctx::Field, ev) {
                                        match a.id {
                                            "field.submit" => {
                                                s.create_vault(tx);
                                                return true;
                                            }
                                            "field.cancel" => return s.escape(tx),
                                            _ => {}
                                        }
                                    }
                                    if matches!(ev.key, rune::Key::Escape) && !ev.mods.logo && s.keymap.chords("field.cancel").contains(&"Esc") {
                                        return s.escape(tx);
                                    }
                                    false
                                }),
                        ),
                )
                .child(label(path, literal(scale::SMALL), p.mute))
                .child(
                    row()
                        .key("create-buttons")
                        .gap(8.0)
                        .justify_end()
                        .child(Button::outline(p, "cancel", "Cancel").on_press(|s: &mut App, tx| {
                            s.creating = None;
                            tx.focus("create", tx.by_keys());
                        }))
                        .child(Button::primary(p, "create-go", "Create").on_press(|s, tx| s.create_vault(tx))),
                )
        }
    };

    // The cross sits past the column's edge by its own margin, so its strokes end where the note
    // counts under it do.
    let clear = IconButton::new(p, "recent-clear", &CLOSE, "Clear recent folders")
        .size(IconButtonSize::Sm)
        .focus_stop()
        .on_press(|s: &mut App, tx| s.forget_all_vaults(tx))
        .mr(-space::PX_6);
    let recent_head = row().w_full().center_y().justify_between().pb(space::PX_4).child(caption("recent", false, p)).child(clear);
    let mut recent = col().key("recent").gap(2.0).child(recent_head);
    let name_style = sans(scale::ROW_TITLE, weight::MEDIUM);
    let small = literal(scale::SMALL);
    let shift = baseline_shift(name_style, small);
    for (i, r) in s.persist.vaults.iter().enumerate() {
        let n = s.counts.get(&r.path).copied().unwrap_or(0);
        let path = r.path.clone();
        let forget = r.path.clone();
        let row_key = format!("recent-{i}");
        recent = recent.child(
            Highlight::chrome(p, Zone::Chrome).key(row_key.clone()).apply(
                row()
                    .key(row_key)
                    .gap(space::PX_12)
                    .py(space::PX_8)
                    .px(space::PX_12)
                    .mx(-space::PX_12)
                    .radius(super::tokens::radius::CONTROL)
                    .role("button")
                    .label(r.name.clone())
                    .control(move |s: &mut App, tx| s.open_vault(path.clone(), tx))
                    .on_secondary_press(move |s: &mut App, at, tx| {
                        s.open_menu(crate::layer::MenuOf::RecentVault(forget.clone()), (at.x, at.y), tx);
                    })
                    .child(label(r.name.clone(), name_style, p.ink))
                    .child(text(tilde(&r.path)).font(small).color(p.mute).truncate().grow(1.0).shrink().mt(shift))
                    .child(label(format!("{n} {}", if n == 1 { "note" } else { "notes" }), sans(12.0, 400.0), p.mute).mt(baseline_shift(name_style, sans(12.0, 400.0)))),
            ),
        );
    }

    let mut inner = col().key("welcome-inner").w_full().max_w(440.0).gap(40.0).child(lockup).child(actions);
    if !s.detected_vaults.is_empty() {
        const SUBTITLE: &str = "Open in place — keeps plain Markdown untouched";
        let mut detected = col()
            .key("detected-vaults")
            .gap(space::PX_8)
            .child(section_header(p, "detected vaults", false).pb(space::PX_2));
        for (i, d) in s.detected_vaults.iter().enumerate() {
            let path = d.path.clone();
            let row_key = format!("detected-{i}");
            let aria = format!("{} ({}) — {SUBTITLE}", d.name, d.source.label());
            let head = row()
                .w_full()
                .gap(space::PX_8)
                .center_y()
                .child(text(d.name.clone()).font(super::styles::row_title()).color(p.ink).truncate().shrink().min_w(0.0))
                .child(TagBadge::new(p, d.source.label()).key(format!("detected-src-{i}")).tone(TagTone::Neutral).el())
                .child(el().grow(1.0))
                .child(label("→", sans(scale::PALETTE_INPUT, weight::REGULAR), p.mute));
            let card = choice_card(p, row_key, aria, false, None, move |s: &mut App, tx| s.open_vault(path.clone(), tx))
                .w_full()
                .px(space::PX_16)
                .py(space::PX_12)
                .gap(space::GAP_MICRO)
                .cursor(rune::Cursor::Pointer)
                .child(head)
                .child(text(tilde(&d.path)).font(small).color(p.mute).truncate().min_w(0.0))
                .child(text(SUBTITLE).font(super::styles::desc()).color(p.mute).wrap());
            detected = detected.child(card);
        }
        inner = inner.child(detected);
    }
    let inner = if s.persist.vaults.is_empty() { inner } else { inner.child(recent) };
    let content = col().key("welcome-content").w_full().min_h((v.vh - super::titlebar::BAR_H).max(0.0)).pt(24.0).px(24.0).pb(72.0).center().child(inner);
    col()
        .key("welcome")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .fill(p.bg)
        .child(bar)
        .child(col().key("welcome-scroll").grow(1.0).min_h(0.0).w_full().scroll(ScrollSpec { stick_bottom: false }).child(content))
}
