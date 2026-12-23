//! Pieces the sidebar's lists share: the two-row row of a tab and of a search result, and the
//! label over a section (SB-05, SB-15, SB-61).

use rune::{El, TextStyle, col, el, row, text};

use super::super::styles::{INTER_FEATURES_COUNT, sans, scale, weight};
use crate::roles::Roles;
use crate::theme::Pal;

/// Outer margin of every sidebar row and section label, matching the top bar and footer (SB-07).
pub(super) const INSET: f32 = super::super::tokens::space::PX_8;
/// Left and right padding inside a sidebar row or label.
pub(super) const ROW_PX: f32 = super::super::tokens::space::PX_8;
/// Where a root row's text or icon starts: outer margin plus row padding.
pub(super) const TEXT_X: f32 = INSET + ROW_PX;
/// One column of the sidebar's grid: from the text edge to the name column, where a folder's
/// name, the Notes label and the search text start, and one level of the tree's indent, so a
/// folder's notes start under its name.
pub(super) const COL: f32 = 20.0;
/// How far left of the text edge a leading 14 pt icon starts, so its centre sits on the axis of
/// the top bar's and the footer's 24 pt buttons (20 pt from the sidebar's edge).
pub(super) const ICON_IN: f32 = 3.0;
/// From a trailing count's or label's last glyph to the rows' right edge. A 14 pt icon in a
/// 24 pt button at that edge ends its ink there too, on the axis of the bars' right buttons.
pub(super) const END_TEXT: f32 = 7.0;
/// Room between adjacent rows in a sidebar list.
pub(super) const GAP: f32 = super::super::tokens::space::GAP_MICRO;
/// A single-line row's height, aligned with the outline panel (`SZ-05`, `CONTROL_PANEL`).
pub(super) const ROW_H: f32 = super::super::tokens::size::CONTROL_PANEL;
/// A two-row row's height: 12 pt title and 10 pt caption (`40 pt` on Linear's 4 pt grid, SB-07).
pub(super) const TWO_ROWS_H: f32 = 40.0;
/// A row's corners.
pub(super) const RADIUS: f32 = super::super::tokens::radius::CONTROL;
/// An inner control's corners inside a `RADIUS` row or field (`TYPOPOLISH`).
pub(super) const INNER_RADIUS: f32 = super::super::tokens::radius::INNER;
/// A section label's row: the least pointer target (SB-05, SB-08).
pub(super) const LABEL_H: f32 = super::super::tokens::size::CONTROL_BAR;
/// Single-line row and tab title size (SB-07).
pub(super) const ROW_TEXT: f32 = scale::CONTROL;
/// Folder and tag count size (`.r .m`).
pub(super) const COUNT_TEXT: f32 = scale::SMALL;
/// Outline entry size (SB-07, SB-30).
pub(super) const OUT_TEXT: f32 = scale::SMALL;
/// Line height of a two-row title.
pub(super) const TAB_TITLE_LH: f32 = 14.0;
/// Line height of a two-row caption.
pub(super) const TAB_CAP_LH: f32 = 12.0;

/// The caption's style under a two-row title: Inter Variable, 10 pt at 1.2 leading (SB-07).
pub(super) fn caption_style() -> TextStyle {
    sans(scale::CAPTION, weight::REGULAR).lh(TAB_CAP_LH)
}

/// A row of two rows keyed `key`: `title` over `caption`, at the rows' text edge, the room
/// after them for what the caller adds (SB-15, SB-61).
pub(super) fn two_rows(key: impl Into<String>, title: El, caption: El) -> El {
    let names = col().grow(1.0).shrink().min_w(0.0).gap(1.0).child(title).child(row().w_full().child(caption));
    row().key(key.into()).h(TWO_ROWS_H).mx(INSET).pl(ROW_PX).gap(2.0).center_y().radius(RADIUS).child(names)
}

/// A section's label text and count: 10 pt Inter Variable at line-height 1, uppercase 590 with
/// 0.1 em tracking on the left, 510 tabular count on the right, both in faint (SB-05, SB-07).
fn label_parts(p: &Pal, out: El, name: &str, count: String) -> El {
    let c = Roles::panel(p);
    let out = out
        .child(super::super::components::section_header(p, name, false).truncate().shrink().min_w(0.0))
        .child(el().grow(1.0));
    if count.is_empty() {
        out
    } else {
        out.child(text(count).font(sans(scale::CAPTION, weight::MEDIUM).lh(scale::CAPTION).features(INTER_FEATURES_COUNT)).color(c.faint))
    }
}

/// A section's label keyed `key`: `lead` (a chevron, for a label that folds), then `name` in
/// small capitals and `count` at the right, in faint (SB-05). Clickable labels keep `LABEL_H`
/// (24 pt, SB-08). When `inset` is true it applies `mx(INSET)`; pass false when an outer row
/// already provides horizontal inset (such as the vault header row with its sort trigger).
pub(super) fn label_row(p: &Pal, key: &str, lead: Option<El>, name: &str, count: String, inset: bool) -> El {
    let mut out = row().key(key).h(LABEL_H).px(ROW_PX).gap(8.0).center_y().radius(RADIUS);
    if inset {
        out = out.mx(INSET);
    }
    // The lead sits in a folder icon's place, centred on the icon axis, the name in the name column.
    let out = match lead {
        Some(lead) => out.pl(ROW_PX - ICON_IN).child(row().w(super::ICON).mr(COL - super::ICON + ICON_IN - 8.0).justify_center().center_y().child(lead)),
        None => out,
    };
    label_parts(p, out, name, count)
}

/// A non-interactive section heading in search results (Titles, Text, Tags, Tagged): `12 pt` top
/// and `4 pt` bottom padding on Linear's 4 pt grid (SB-05).
pub(super) fn section_label(p: &Pal, key: &str, name: &str, count: String) -> El {
    let out = row().key(key).mx(INSET).px(ROW_PX).pt(12.0).pb(4.0).gap(8.0).center_y();
    label_parts(p, out, name, count)
}
