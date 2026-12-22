//! Browseable `.trash` recovery modal: lists deleted notes and folders with Restore and armed Empty Trash.

use rune::{ScrollSpec, col, el, icon, row, text};

use super::V;
use super::components::{Button, ButtonVariant, EmptyState, UndoRow, dialog_frame, dialog_plane, drain_remaining, label};
use super::icons::{FILE_TEXT, FOLDER, IMAGE, TRASH};
use super::layer::Card;
use super::styles::{self, nav, sans, scale, weight};
use super::tokens::{Zone, radius, size, space};
use crate::app::App;
use crate::layer::{TrashModal, TrashUndoKind, TrashUndoRow};
use crate::md;
use crate::roles::Roles;

fn relative_time(deleted_at_ns: u128) -> String {
    if deleted_at_ns == 0 {
        return "just now".to_string();
    }
    let now_ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let secs = now_ns.saturating_sub(deleted_at_ns) / 1_000_000_000;
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else if secs < 172_800 {
        "yesterday".to_string()
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

pub(super) fn dialog(v: V, modal: &TrashModal) -> Card {
    let p = v.p;
    let c = Roles::panel(p);
    let entries = &v.s.trash_entries;
    let now_t = v.s.now.get();
    let mut undo_rows: Vec<&TrashUndoRow> = modal
        .undo_rows
        .iter()
        .filter(|u| now_t - u.started_at < crate::motion::INLINE_UNDO_SECS)
        .collect();
    undo_rows.sort_by_key(|u| (u.slot, u.id));
    let build_undo = |u: &TrashUndoRow| {
        let uid = u.id;
        let rem = drain_remaining(u.started_at, now_t);
        let (msg, tip) = match &u.kind {
            TrashUndoKind::Restored { .. } => (
                format!("Restored “{}”", u.display),
                format!("Move {} back to trash", u.display),
            ),
            TrashUndoKind::Deleted(_) => (
                format!("Deleted “{}”", u.display),
                format!("Put {} back in trash", u.display),
            ),
        };
        UndoRow::new(p, format!("trash-undo-row:{uid}"), format!("trash-undo-btn:{uid}"), msg, rem)
            .zone(Zone::Chrome)
            .help(tip)
            .on_undo(move |s: &mut App, tx| s.undo_trash_row(uid, tx))
    };
    let body = if entries.is_empty() && undo_rows.is_empty() {
        el().w_full().px(space::PAD_DIALOG).child(EmptyState::compact(p, "trash-list", "Trash is empty.").el())
    } else {
        let mut list = col().w_full().gap(space::PX_4).role("list").label("Trashed items").focus_group();
        let mut undo_i = 0usize;
        for (idx, entry) in entries.iter().enumerate() {
            while undo_i < undo_rows.len() && undo_rows[undo_i].slot.min(entries.len()) <= idx {
                list = list.child(build_undo(undo_rows[undo_i]));
                undo_i += 1;
            }
            let display = if entry.is_dir {
                entry.original_rel.rsplit('/').next().unwrap_or(&entry.name).to_string()
            } else {
                md::base(&entry.original_rel).to_string()
            };
            let when = relative_time(entry.deleted_at);
            let sub = if entry.is_dir {
                let parent = md::dir(&entry.original_rel);
                if parent.is_empty() { format!("Folder · {when}") } else { format!("Folder · {parent} · {when}") }
            } else {
                let parent = md::dir(&entry.original_rel);
                if parent.is_empty() { when } else { format!("{parent} · {when}") }
            };
            let trash_name = entry.name.clone();
            let trash_name_del = entry.name.clone();
            let safe_key = entry.name.replace('/', "|");
            let restore_key = format!("trash-restore:{safe_key}");
            let delete_key = format!("trash-delete:{safe_key}");
            let armed_del = modal.armed_delete.as_deref() == Some(entry.name.as_str());
            let glyph = if entry.is_dir {
                &FOLDER
            } else if md::is_image(&entry.original_rel) {
                &IMAGE
            } else {
                &FILE_TEXT
            };
            let mut info = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(display.clone()).font(sans(scale::BODY, weight::MEDIUM)).color(p.ink).truncate())
                .child(text(sub).font(nav(scale::SMALL, false)).color(c.faint).truncate());
            if !entry.snippet.is_empty() {
                info = info.child(text(entry.snippet.clone()).font(styles::small()).color(p.mute).truncate());
            }
            let mut restore = Button::outline(p, restore_key, "Restore")
                .sm()
                .aria_label(format!("Restore {display}"))
                .help(format!("Restore {display} to {}", entry.original_rel));
            if idx == 0 {
                restore = restore.autofocus();
            }
            let restore = restore.on_press(move |s: &mut App, tx| s.restore_trash(&trash_name, tx));
            let del_btn = Button::new(p, delete_key, if armed_del { "Delete?" } else { "Delete" })
                .variant(if armed_del { ButtonVariant::ArmedDestructive } else { ButtonVariant::Destructive })
                .sm()
                .aria_label(if armed_del {
                    format!("Confirm permanently delete {display}")
                } else {
                    format!("Permanently delete {display}")
                })
                .help(if armed_del {
                    format!("Click again to permanently delete {display}")
                } else {
                    format!("Permanently delete {display} from .trash")
                })
                .on_press(move |s: &mut App, tx| s.delete_trash_item_press(&trash_name_del, tx));
            list = list.child(
                row()
                    .w_full()
                    .px(space::PX_8)
                    .py(space::PX_8)
                    .gap(space::PX_8)
                    .center_y()
                    .radius(radius::CONTROL)
                    .hover(p.hover)
                    .child(icon(glyph, 15.0).color(p.mute))
                    .child(info)
                    .child(restore)
                    .child(del_btn),
            );
        }
        while undo_i < undo_rows.len() {
            list = list.child(build_undo(undo_rows[undo_i]));
            undo_i += 1;
        }
        col()
            .key("trash-list")
            .w_full()
            .px(space::PAD_DIALOG - space::PX_8)
            .max_h(320.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list)
    };
    let empty_btn = if entries.is_empty() {
        Button::outline(p, "trash-empty", "Empty trash").disabled(true).el()
    } else if modal.armed_empty {
        Button::new(p, "trash-empty", "Confirm empty?")
            .variant(ButtonVariant::ArmedDestructive)
            .aria_label("Confirm empty trash")
            .help("Click again to permanently delete every item in .trash")
            .on_press(|s: &mut App, tx| s.empty_trash_press(tx))
    } else {
        Button::destructive(p, "trash-empty", "Empty trash")
            .help("Permanently delete every item in .trash")
            .on_press(|s: &mut App, tx| s.empty_trash_press(tx))
    };
    let head_title = if entries.is_empty() { "Trash".to_string() } else { format!("Trash ({})", entries.len()) };
    let close_btn = if entries.is_empty() {
        Button::outline(p, "trash-close", "Close").autofocus().on_press(|s, tx| s.close_layer(tx))
    } else {
        Button::outline(p, "trash-close", "Close").on_press(|s, tx| s.close_layer(tx))
    };
    let head_desc = match v.s.settings().trash_expiry_days {
        0 => "Deleted notes and folders stay in .trash until you restore them or empty the trash.".to_string(),
        days => format!("Deleted notes and folders are removed automatically after {days} days, or when you empty the trash."),
    };
    let panel = dialog_frame(p, "trash-dialog", Some(size::DIALOG_W_MD))
        .role("dialog")
        .label("Trash")
        .child(
            col()
                .w_full()
                .py(space::PAD_DIALOG)
                .gap(space::GAP_SECTION)
                .child(
                    col()
                        .w_full()
                        .px(space::PAD_DIALOG)
                        .gap(space::GAP_FIELD)
                        .child(
                            row()
                                .gap(space::GAP_CONTROL)
                                .center_y()
                                .child(icon(&TRASH, 18.0).color(p.mute))
                                .child(label(head_title, styles::title(), p.ink)),
                        )
                        .child(label(head_desc, styles::desc(), p.mute).wrap()),
                )
                .child(body)
                .child(
                    row()
                        .w_full()
                        .px(space::PAD_DIALOG)
                        .gap(space::GAP_CONTROL)
                        .mt(space::PX_4)
                        .center_y()
                        .child(empty_btn)
                        .child(el().grow(1.0))
                        .child(close_btn),
                ),
        );
    Card { el: panel, plane: Some(dialog_plane()) }
}
