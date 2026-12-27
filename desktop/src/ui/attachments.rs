//! Live Attachments Gallery Tab view (`TabKind::Attachments`, `P-ATT-01`):
//!
//! - Top bar layout-specific controls: Filter dropdown icon button (`All`, `Images`, `Files`,
//!   `Unlinked`) and Sort dropdown icon button (`Name`, `Modified`, `Size`), separated by a
//!   hairline from the right Inspector toggle (matching every other layout's topbar).
//! - Total layout summary (`N items · X MB`) lives in the right Outline/Inspector footer.
//! - Responsive scrollable thumbnail grid (`col` viewport with native throw/fling and floating
//!   thumb matching Preview): `160 pt` tiles, `4:3` (`160 × 120`) fitted thumbnails over tonal
//!   `c.panel`, and a clean middle-elided filename beneath (no duplicate metadata row).
//! - Selection uses `Highlight::spatial` framing only the filename pill beneath the thumbnail;
//!   right-clicking any tile opens `MenuOf::Attachment` (`Preview`, `Open linking note`,
//!   `Copy link`, `Show in folder`, `Move to trash`).

use rune::{Cursor, El, Live, ScrollSpec, Transition, col, el, icon, row, text};

use super::V;
use super::components::{
    Button, ButtonVariant, EmptyState, Highlight, IconButton, IconButtonSize, TagBadge, TagTone,
    ToggleKind,
};
use super::icons::{CIRCLE_DASHED, FILE_TEXT, FUNNEL, IMAGE, SORT};
use super::styles::{INTER_FEATURES_TNUM, control, control_medium, sans, scale, weight};
use super::tokens::{border, motion, radius, space};
use crate::app::App;
use crate::attachments::{
    AttachmentFilter, AttachmentItem, AttachmentSort, elide_middle, filter_and_sort, format_bytes,
    grid_cols, thumb_key, tile_key, unlinked_badge_key,
};
use crate::layer::MenuOf;
use crate::roles::Roles;

/// Tile width in logical points (`160 pt`).
pub const TILE_W: f32 = 160.0;
/// Thumbnail frame height (`4:3` aspect ratio -> `120 pt`).
pub const THUMB_H: f32 = 120.0;
/// Gap between adjacent tiles horizontally and vertically (`32 pt`).
pub const GRID_GAP: f32 = space::PX_32;
/// Outer padding around the gallery grid (`24 pt` in normal mode; Zen mode adds `BAR_H` horizontally
/// so left/right padding matches the distance from the top window edge to the first row of images).
pub const GRID_PAD: f32 = space::PX_24;
/// Vertical gap between thumbnail frame and filename pill (`6 pt`).
pub const LABEL_GAP: f32 = space::PX_6;
/// Filename pill height below each thumbnail (`22 pt`, providing comfortable breathing room inside
/// the `1.5 pt` accent selection outline).
pub const NAME_H: f32 = 22.0;
/// Total uniform cell height (`148 pt`: thumbnail + gap + filename pill).
pub const CELL_H: f32 = THUMB_H + LABEL_GAP + NAME_H;

const FILTER_MENU_W: f32 = 188.0;
const SORT_MENU_W: f32 = 160.0;

/// Titlebar breadcrumb for the live Attachments Gallery Tab.
pub(super) fn crumb(v: V) -> El {
    let p = v.p;
    let c = Roles::new(p);
    row()
        .key("att-crumb")
        .gap(space::PX_6)
        .center_y()
        .shrink()
        .min_w(0.0)
        .child(icon(&IMAGE, 14.0).color(c.dim))
        .child(
            text(crate::attachments::ATTACHMENTS_TAB)
                .font(sans(scale::BODY, weight::MEDIUM))
                .color(p.ink)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
}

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
            let r = filter_anchor.get();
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
            let r = sort_anchor.get();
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
    let cols = grid_cols(avail_w, pad_x, TILE_W, GRID_GAP);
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

    // Selection outline encloses only the filename pill below the thumbnail, leaving the image clean.
    let [sx, sy, _, _] = Highlight::grid_item_rect(sel_idx, cols, TILE_W, CELL_H, GRID_GAP, GRID_GAP);
    let sel_rect = [sx, sy + THUMB_H + LABEL_GAP, TILE_W, NAME_H];
    let lit = if s.layer().is_none() { 1.0 } else { 0.6 };
    let glide = if crate::motion::reduced() {
        rune::Spring::NONE
    } else {
        motion::layout_glide_spring()
    };
    let sel_rim = Highlight::spatial("att", p, &c, sel_rect)
        .rim_key("att-selection")
        .radius(radius::CONTROL)
        .lit(lit)
        .rim_el();
    let sel_layer = el()
        .key("att-selection-layer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .motion(glide)
        .child_exit(Transition::none())
        .paint_order(25)
        .inert()
        .child(sel_rim);

    let grid_inner = col()
        .key("att-grid-inner")
        .w_full()
        .child(rows_col)
        .child(sel_layer);

    let pad_t = if v.focus() { super::titlebar::BAR_H + GRID_PAD } else { GRID_PAD };
    let content = col()
        .key("att-gallery")
        .w_full()
        .px(pad_x)
        .pt(pad_t)
        .pb(pad_x + 48.0)
        .child(grid_inner);

    // Column scroll viewport (`col`, not `el`) so content overflows vertically with native
    // wheel + touchpad fling/throw physics and floating scroll thumb matching Preview (`doc-scroll`).
    let live = s.reader.scroll.clone();
    let activity = s.last_activity.clone();
    let (thumb, shown) = (s.reader.thumb.clone(), s.reader.thumb_shown.clone());
    let scroll = col()
        .key("attachments-scroll")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .transition(Transition::none())
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_fade(super::main_edge_scroll_fade())
        .on_scroll_offset(move |at| {
            let now = [at.offset[1], at.max[1], at.viewport[1], at.viewport[0]];
            let moved = (live.get()[0] - now[0]).abs() > 0.01;
            live.set(now);
            let (_, _, t) = rune::scroll_watch_state();
            if moved && t > activity.get() {
                activity.set(t);
            }
            thumb.set(super::editor::thumb_rect(now));
            if moved {
                shown.pulse(0.5, 0.0, std::time::Duration::from_millis(700));
            }
        })
        .role("grid")
        .label("Attachments gallery")
        .child(content);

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

/// One `160 pt` gallery tile: `4:3` (`160 × 120`) fitted thumbnail over tonal `c.panel`, plus
/// `12 pt` middle-elided filename pill beneath (metadata lives in the right outline inspector).
fn tile(v: V, c: &Roles, item: &AttachmentItem, idx: usize, selected: bool, dimmed: bool) -> El {
    let p = v.p;
    let rel = item.rel.clone();
    let rel_ctx = item.rel.clone();
    let box_w = TILE_W - 2.0;
    let box_h = THUMB_H - 2.0;

    let thumb_body = if item.is_image {
        let abs = v.s.vault.as_ref().map(|vt| vt.path.join(&item.rel));
        let img = abs.as_deref().and_then(|path| v.s.images.thumb(path, item.modified_ns));
        match img.and_then(|im| im.size().filter(|[w, h]| *w > 0 && *h > 0).map(|sz| (im, sz))) {
            Some((im, [nw, nh])) => {
                // Fit (contain, never crop) inside the 4:3 frame over tonal `c.panel`.
                let k = (box_w / nw as f32).min(box_h / nh as f32);
                let w = (nw as f32 * k).round().clamp(1.0, box_w);
                let h = (nh as f32 * k).round().clamp(1.0, box_h);
                el().pixels(im.pixels())
                    .size(w, h)
                    .role("img")
                    .label(item.name.clone())
            }
            None => icon(&IMAGE, 24.0).color(c.faint),
        }
    } else {
        let ext_label = if item.ext.is_empty() { "FILE".to_string() } else { item.ext.to_ascii_uppercase() };
        col()
            .gap(space::PX_6)
            .items_center()
            .child(icon(&FILE_TEXT, 24.0).color(c.dim))
            .child(TagBadge::new(p, ext_label).tone(TagTone::Neutral).el())
    };

    let mut thumb = row()
        .key(thumb_key(&item.rel))
        .size(TILE_W, THUMB_H)
        .radius(radius::FIELD)
        .clip_rounded(radius::FIELD)
        .fill(c.panel)
        .border(border::HAIRLINE, c.hairline)
        .border_layout()
        .center()
        .child(thumb_body);
    if item.is_unlinked() {
        // Quiet neutral pill (`CIRCLE_DASHED` + `Unlinked`, never harsh red) over a subtle
        // surface backing so it stays calm and WCAG-readable over light or dark thumbnails.
        let badge = row()
            .pin(None, Some(space::PX_6), Some(space::PX_6), None)
            .radius(radius::INNER)
            .fill(p.bg.alpha(0.92))
            .border(border::HAIRLINE, c.hairline)
            .border_layout()
            .child(
                TagBadge::new(p, "Unlinked")
                    .key(unlinked_badge_key(&item.rel))
                    .tone(TagTone::Neutral)
                    .leading_icon(&CIRCLE_DASHED)
                    .help("Not referenced by any note or Trash")
                    .el(),
            );
        thumb = thumb.child(badge);
    }

    let name_style = if selected { control_medium() } else { control() };
    let name_max_w = TILE_W - 2.0 * space::PX_8;
    let elided = elide_middle(&item.name, name_max_w, |t| rune::text::measure(t, &[], name_style, None).0);
    let name_row = row()
        .key(format!("att-name-wrap:{idx}"))
        .w_full()
        .h(NAME_H)
        .px(space::PX_8)
        .radius(radius::CONTROL)
        .clip_rounded(radius::CONTROL)
        .center()
        .child(
            text(elided)
                .key(format!("att-name:{idx}"))
                .font(name_style)
                .color(if selected { p.ink } else { c.text })
                .truncate()
                .shrink()
                .min_w(0.0),
        );

    let card = col()
        .key(tile_key(&item.rel))
        .size(TILE_W, CELL_H)
        .cursor(Cursor::Pointer)
        .role("gridcell")
        .label(item.name.clone())
        .help(item.rel.clone())
        .on_press(move |s: &mut App, tx: &mut rune::Tx| s.attachments_select(&rel, tx))
        .on_secondary_press(move |s: &mut App, at, tx| s.open_attachment_menu(&rel_ctx, (at.x, at.y), tx))
        .child(thumb)
        .child(el().h(LABEL_GAP))
        .child(name_row);
    if dimmed { card.opacity(0.32) } else { card }
}
