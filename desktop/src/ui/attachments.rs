//! Live Attachments Gallery Tab view (`TabKind::Attachments`, `P-ATT-01`):
//!
//! - Top bar layout-specific controls: Filter dropdown icon button (`All`, `Images`, `Files`,
//!   `Unlinked`) and Sort dropdown icon button (`Name`, `Modified`, `Size`), separated by a
//!   hairline from the right Inspector toggle (matching every other layout's topbar).
//! - Total layout summary (`N items · X MB`) lives in the right Outline/Inspector footer.
//! - Reuses the Canvas-style preview card gallery layout from `ui/trash.rs`: centered scrollable
//!   `220 × 165` (`4:3`) `radius::DIALOG` cards over `c.panel` with hairline border, hover
//!   top-right `mini_bar` quick actions (`Preview`, `Copy link`, `Move to trash`), quiet top-left
//!   `Unlinked` pill when unreferenced, and a clean middle-elided filename pill beneath.
//! - Selection uses `Highlight::spatial` framing only the filename pill beneath the card;
//!   right-clicking any card opens `MenuOf::Attachment` (`Preview`, `Open linking note`,
//!   `Copy link`, `Show in folder`, `Move to trash`).

use rune::{Cursor, El, Live, col, el, icon, row, text};

use super::V;
use super::components::{
    Button, ButtonVariant, Control, EmptyState, IconButton, IconButtonSize, TagBadge, TagTone,
    ToggleKind, mini_bar, mini_button,
};
use super::icons::{CIRCLE_DASHED, COPY, EYE, FUNNEL, IMAGE, SORT, TRASH};
use super::styles::{INTER_FEATURES_TNUM, control};
use super::tokens::{border, motion, radius, space};
use super::trash::{
    CARD_W, GRID_GAP, GRID_PAD, LABEL_GAP, NAME_H, PREVIEW_H, canvas_card_grid_scroll,
    card_file_body, card_image_body, card_surface, card_title_row,
};
use crate::app::App;
use crate::attachments::{
    AttachmentFilter, AttachmentItem, AttachmentSort, filter_and_sort, format_bytes, grid_cols,
    thumb_key, tile_key, unlinked_badge_key,
};
use crate::layer::MenuOf;
use crate::roles::Roles;

/// Total uniform cell height (`193 pt`: `165 pt` Canvas card + `6 pt` gap + `22 pt` filename pill).
pub const CELL_H: f32 = PREVIEW_H + LABEL_GAP + NAME_H;

const FILTER_MENU_W: f32 = 188.0;
const SORT_MENU_W: f32 = 160.0;

/// Layout-specific Section 1 tools for the Attachments layout (`[Filter dropdown, Sort dropdown]`),
/// appended into the shared `titlebar::actions` 3-section bar and Zen floating pill.
pub(super) fn layout_tools(v: V, r: El) -> El {
    let p = v.p;
    let s = v.s;
    let filter_open = s.menu().is_some_and(|m| matches!(m.of, MenuOf::AttachmentFilter));
    let sort_open = s.menu().is_some_and(|m| matches!(m.of, MenuOf::AttachmentSort));

    let filter_active = filter_open || s.attachments.filter != AttachmentFilter::All;
    let filter_tip = if s.attachments.filter == AttachmentFilter::All {
        "Filter attachments".to_string()
    } else {
        format!("Filter attachments: {}", s.attachments.filter.label())
    };
    let bar_bottom = v.shell_frame().bar_bottom();
    let filter_rect = Live::new([0.0; 4]);
    let filter_anchor = filter_rect.clone();
    let filter_btn = IconButton::new(p, "att-filter-btn", &FUNNEL, filter_tip)
        .size(IconButtonSize::Sm)
        .toggle(ToggleKind::Switch(filter_active))
        .expanded(filter_open)
        .focus_stop()
        .keeps_text_selection()
        .no_window_drag()
        .on_press(move |s: &mut App, tx| {
            let r = IconButtonSize::Sm.rest_rect(filter_anchor.get());
            let pos = if r[2] > 0.0 && r[3] > 0.0 {
                (r[0] + r[2] - FILTER_MENU_W, r[1] + r[3] + space::PX_4)
            } else {
                (s.view_w.get() - FILTER_MENU_W - 8.0, bar_bottom + space::PX_4)
            };
            s.toggle_attachment_filter_menu(pos, tx);
        })
        .drawn_rect_into(&filter_rect);

    let sort_active = sort_open || s.attachments.sort != AttachmentSort::Name;
    let sort_tip = format!("Sort attachments: {}", s.attachments.sort.label());
    let sort_rect = Live::new([0.0; 4]);
    let sort_anchor = sort_rect.clone();
    let sort_btn = IconButton::new(p, "att-sort-btn", &SORT, sort_tip)
        .size(IconButtonSize::Sm)
        .toggle(ToggleKind::Switch(sort_active))
        .expanded(sort_open)
        .focus_stop()
        .keeps_text_selection()
        .no_window_drag()
        .on_press(move |s: &mut App, tx| {
            let r = IconButtonSize::Sm.rest_rect(sort_anchor.get());
            let pos = if r[2] > 0.0 && r[3] > 0.0 {
                (r[0] + r[2] - SORT_MENU_W, r[1] + r[3] + space::PX_4)
            } else {
                (s.view_w.get() - SORT_MENU_W - 8.0, bar_bottom + space::PX_4)
            };
            s.toggle_attachment_sort_menu(pos, tx);
        })
        .drawn_rect_into(&sort_rect);

    r.child(filter_btn).child(sort_btn)
}

/// Main Gallery Tab body: responsive scrollable thumbnail grid (`col` viewport with native throw
/// and floating thumb matching Preview) with filename-only `Highlight::spatial` selection.
pub(super) fn gallery(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let inv = s.attachments_inventory();
    let vis = filter_and_sort(&inv.items, s.attachments.filter, s.attachments.sort);
    let avail_w = super::editor::doc_width(v);
    let pad_x = if v.focus() { super::titlebar::BAR_H + GRID_PAD } else { GRID_PAD };
    let cols = grid_cols(avail_w, pad_x, CARD_W, GRID_GAP);
    s.attachments.grid_cols.set(cols);

    if inv.items.is_empty() {
        let empty = EmptyState::new(p, "att-empty", "No attachments yet")
            .icon(&IMAGE)
            .subtitle("Paste, drop, or insert images into a note to collect them in Attachments/.")
            .el();
        return col()
            .key("att-gallery")
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .w_full()
            .h_full()
            .center()
            .child(empty);
    }

    if vis.is_empty() {
        let (title, sub) = match s.attachments.filter {
            AttachmentFilter::Images => ("No images", "No image files are in Attachments/."),
            AttachmentFilter::Files => ("No other files", "All attachments in this folder are images."),
            AttachmentFilter::Unlinked => ("No unlinked attachments", "Every attachment is referenced by a note or Trash."),
            AttachmentFilter::All => ("No attachments", "Add files to Attachments/ to see them here."),
        };
        let reset = Button::outline(p, "att-show-all", "Show all")
            .sm()
            .focus_stop()
            .on_press(|s: &mut App, tx| {
                s.set_attachment_filter(AttachmentFilter::All);
                s.keys_to_note(tx);
            });
        let empty = EmptyState::new(p, "att-empty-filter", title)
            .icon(&IMAGE)
            .subtitle(sub)
            .action(reset)
            .el();
        return col()
            .key("att-gallery")
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .w_full()
            .h_full()
            .center()
            .child(empty);
    }

    let sel_idx = s
        .attachments
        .selected
        .as_deref()
        .and_then(|sel| vis.iter().position(|i| i.rel == sel))
        .unwrap_or(0);
    let find_hits: Option<std::collections::HashSet<String>> =
        s.find_query().map(|_| s.attachments_hits().into_iter().collect());

    let mut rows_col = col().key("att-grid-rows").gap(GRID_GAP);
    for (row_i, chunk) in vis.chunks(cols).enumerate() {
        let mut line = row().key(format!("att-row:{row_i}")).gap(GRID_GAP);
        for (col_i, item) in chunk.iter().enumerate() {
            let idx = row_i * cols + col_i;
            let dimmed = find_hits.as_ref().is_some_and(|hits| !hits.contains(&item.rel));
            line = line.child(tile(v, &c, item, idx, idx == sel_idx, dimmed));
        }
        rows_col = rows_col.child(line);
    }

    let scroll = canvas_card_grid_scroll(
        v,
        &c,
        "attachments-scroll",
        "att-gallery",
        "att-grid-inner",
        "att",
        "att-selection",
        "att-selection-layer",
        "Attachments gallery",
        rows_col,
        vis.len(),
        cols,
        sel_idx,
        CELL_H,
        pad_x,
    );

    if s.attachments.filter == AttachmentFilter::Unlinked && inv.unlinked_count > 0 {
        let n = inv.unlinked_count;
        let noun = if n == 1 { "attachment" } else { "attachments" };
        let summary_txt = format!(
            "{n} unused {noun} · {} not referenced by any note or Trash.",
            format_bytes(inv.unlinked_bytes),
        );
        let armed = s.attachments.clean_armed();
        let clean_btn = if armed {
            Button::new(p, "att-clean-unlinked", format!("Confirm clean ({n})?"))
                .variant(ButtonVariant::ArmedDestructive)
                .sm()
                .focus_stop()
                .aria_label(format!("Confirm move {n} unused {noun} to trash"))
                .help("Click again to move unreferenced attachments to .trash/")
                .on_press(|s: &mut App, tx| s.clean_unused_attachments_press(tx))
        } else {
            Button::destructive(p, "att-clean-unlinked", format!("Clean unused attachments ({n})"))
                .sm()
                .focus_stop()
                .help("Move unreferenced attachments into .trash/ for safe recovery")
                .on_press(|s: &mut App, tx| s.clean_unused_attachments_press(tx))
        };
        let bar = row()
            .key("att-unlinked-bar")
            .w_full()
            .px(pad_x)
            .py(space::PX_8)
            .gap(space::PX_12)
            .center_y()
            .justify_between()
            .fill(c.wash)
            .border_sides([0.0, 0.0, border::HAIRLINE, 0.0], c.hairline)
            .border_layout()
            .child(
                row()
                    .gap(space::PX_8)
                    .center_y()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(icon(&CIRCLE_DASHED, 14.0).color(c.dim))
                    .child(
                        text(summary_txt)
                            .key("att-unlinked-summary")
                            .font(control().features(INTER_FEATURES_TNUM))
                            .color(c.dim)
                            .truncate()
                            .shrink()
                            .min_w(0.0),
                    ),
            )
            .child(clean_btn);
        col()
            .key("att-gallery-wrap")
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .min_h(0.0)
            .w_full()
            .h_full()
            .child(bar)
            .child(scroll)
    } else {
        scroll
    }
}

/// One `220 pt` Canvas-style attachment preview card (`4:3`, `220 × 165`) reusing `ui/trash.rs`'s
/// card surface, hover action `mini_bar`, and middle-elided filename pill beneath.
fn tile(v: V, c: &Roles, item: &AttachmentItem, idx: usize, selected: bool, dimmed: bool) -> El {
    let p = v.p;
    let rel = item.rel.clone();
    let rel_ctx = item.rel.clone();
    let rel_preview = item.rel.clone();
    let rel_copy = item.rel.clone();
    let rel_del = item.rel.clone();

    let body = if item.is_image {
        let abs = v.s.vault.as_ref().map(|vt| vt.path.join(&item.rel));
        let img = abs.as_deref().and_then(|path| v.s.images.thumb(path, item.modified_ns));
        let ext_label = if item.ext.is_empty() {
            "IMAGE".to_string()
        } else {
            item.ext.to_ascii_uppercase()
        };
        card_image_body(p, img, item.name.clone(), ext_label, c)
    } else {
        let ext_label = if item.ext.is_empty() {
            "FILE".to_string()
        } else {
            item.ext.to_ascii_uppercase()
        };
        card_file_body(p, c, item.name.clone(), ext_label)
    };

    let surface = card_surface(c, c.panel, body);

    let hover = motion::hover_reveal();
    let mut actions = mini_bar(p, &format!("att-bar:{}", item.rel));
    if item.is_image {
        actions = actions.child(
            mini_button(p, &format!("att-preview-btn:{}", item.rel), &EYE, "Preview", None)
                .control(move |s: &mut App, tx| {
                    s.attachments.selected = Some(rel_preview.clone());
                    s.attachments_open_lightbox(tx);
                }),
        );
    }
    actions = actions
        .child(
            mini_button(p, &format!("att-copy-btn:{}", item.rel), &COPY, "Copy link", None)
                .control(move |s: &mut App, tx| {
                    s.attachments.selected = Some(rel_copy.clone());
                    s.attachments_copy_link(tx);
                }),
        )
        .child(
            mini_button(
                p,
                &format!("att-delete-btn:{}", item.rel),
                &TRASH,
                "Move to trash",
                Some((c.dim, c.red)),
            )
            .control(move |s: &mut App, tx| {
                s.attachments.selected = Some(rel_del.clone());
                s.attachments_delete_selected(tx);
            }),
        )
        .pin(None, Some(space::PX_8), Some(space::PX_8), None)
        .hover_motion(hover, hover)
        .group_opacity(0.0, 1.0)
        .paint_order(10);

    let mut frame = el()
        .key(thumb_key(&item.rel))
        .size(CARD_W, PREVIEW_H)
        .child(surface)
        .child(actions);
    if item.is_unlinked() {
        // Quiet neutral pill pinned top-left so it never overlaps the hover `mini_bar` at top-right.
        let badge = row()
            .pin(Some(space::PX_8), Some(space::PX_8), None, None)
            .radius(radius::INNER)
            .fill(p.bg.alpha(0.92))
            .border(border::HAIRLINE, c.hairline)
            .border_layout()
            .paint_order(8)
            .child(
                TagBadge::new(p, "Unlinked")
                    .key(unlinked_badge_key(&item.rel))
                    .tone(TagTone::Neutral)
                    .leading_icon(&CIRCLE_DASHED)
                    .help("Not referenced by any note or Trash")
                    .el(),
            );
        frame = frame.child(badge);
    }

    let name_row = card_title_row(
        p,
        c,
        format!("att-name-wrap:{idx}"),
        format!("att-name:{idx}"),
        &item.name,
        selected,
        Some(item.rel.clone()),
    );

    let card = col()
        .key(tile_key(&item.rel))
        .size(CARD_W, CELL_H)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("gridcell")
        .label(item.name.clone())
        .help(item.rel.clone())
        .on_press(move |s: &mut App, tx: &mut rune::Tx| s.attachments_select(&rel, tx))
        .on_secondary_press(move |s: &mut App, at, tx| s.open_attachment_menu(&rel_ctx, (at.x, at.y), tx))
        .child(frame)
        .child(el().h(LABEL_GAP))
        .child(name_row);
    if dimmed { card.opacity(0.32) } else { card }
}
