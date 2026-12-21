//! Unified desktop UI components (one module per component).
//!
//! Every component reads its geometry, radius, elevation, motion and interaction states from
//! `super::tokens` and `super::styles`, so changing a token or component updates every screen.
//! Every sized component is locked to at most two sizes (`Sm` / `Md` or `Panel` / `Dialog`).

pub mod action_card;
pub mod badge;
pub mod button;
pub mod canvas_overview;
pub mod choice;
pub mod chrome;
pub mod connection_dot;
pub mod dialog;
pub mod diff_view;
pub mod empty_state;
pub mod highlight;
pub mod icon_button;
pub mod input;
pub mod kbd;
pub mod menu;
pub mod mini_bar;
pub mod mini_card;
pub mod panel_card;
pub mod picker_modal;
pub mod search_field;
pub mod segmented;
pub mod selection;
pub mod status_toggle;
pub mod stepper;
pub mod switch;
pub mod toast;
pub mod tooltip;
pub mod undo_row;

#[allow(unused_imports)]
pub use action_card::action_card;
#[allow(unused_imports)]
pub use badge::{
    MAX_RAIL_SEGMENTS, MAX_SUBTASK_DOTS, PROGRESS_RAIL_GAP, PROGRESS_RAIL_H, ProgressRailSize, TagBadge, TagTone,
    count_pill, count_pill_on, drag_stack_badge, error_line, note_status_icons, progress_dot, progress_summary,
    segmented_progress_rail, status_dot, subtask_progress, subtask_progress_measure_w, tag_badge, tag_badge_measure_w,
};
#[allow(unused_imports)]
pub use button::{Button, ButtonSize, ButtonVariant};
#[allow(unused_imports)]
pub use canvas_overview::{CanvasOverview, CanvasOverviewSize, OverviewItem};
#[allow(unused_imports)]
pub use choice::{
    CHECKBOX_STROKE_W, CheckboxSize, checkbox_box, checkbox_box_sized, checkbox_box_typeset, checkbox_control, choice_card, choice_pill,
};
#[allow(unused_imports)]
pub use chrome::{Control, DOTS_W, MARK, MARK_ON_INK, bar_sep, dots, label, name_tip, padded};
#[allow(unused_imports)]
pub use connection_dot::{ConnectionDot, ConnectionDotSize};
#[allow(unused_imports)]
pub use dialog::{
    BLOOM_MARGIN, BLOOM_MAX_W, BLOOM_PAD, BloomPlacement, POPUP_SCROLL_FADE, POPUP_VIEWPORT_MARGIN, SCROLL_FADE,
    bar_edge, bloom_pos, dialog_frame, dialog_plane, faded, faded_h, popup_frame, popup_max_h, popup_scroll,
};
#[allow(unused_imports)]
pub use diff_view::{DiffLineKind, DiffRow, DiffView, diff_line_colors};
#[allow(unused_imports)]
pub use empty_state::{EmptyState, EmptyStateSize};
#[allow(unused_imports)]
pub use highlight::{
    GLASS_R, GlassBackdrop, GlassConfig, Highlight, LineType, OUTLINE_W, OutlineConfig, SELECTION_OUTSET_GAP,
    SELECTION_STROKE_W, Selectable, SelectionStyle,
};
#[allow(unused_imports)]
pub use icon_button::{IconButton, IconButtonSize, ToggleKind};
#[allow(unused_imports)]
pub use input::{Hint, InputSize, area_frame, input_frame, literal_field, mono_box, password_field, secret_display};
#[allow(unused_imports)]
pub use kbd::{Keycap, kbd, kbd_measure_w, kbd_spacer, key_hint};
#[allow(unused_imports)]
pub use menu::{
    MENU_ICON, MENU_PAD, MENU_SEP_H, MENU_SUB_GAP, MENU_TRAILING_SLOT, MenuCheck, MenuEntry, MenuItem, MenuSubmenu,
    confirm_popover, menu_item, menu_list, menu_pos, menu_row, menu_sep, picker_head, push_menu_sep, submenu_pos,
};
#[allow(unused_imports)]
pub use mini_bar::{
    MINI_BAR_GAP, MINI_BAR_H, MINI_BAR_PX, MINI_BAR_RADIUS, MINI_BTN, MINI_BTN_RADIUS, MINI_DISABLED_ALPHA, MINI_ICON,
    SEL_BAR_GAP, SelectionBarPlacement, TOOLBAR_GAP, TOOLBAR_H, TOOLBAR_PX, TOOLBAR_RADIUS, TOOLBAR_SEP_H,
    TOOLBAR_SEP_MX, mini_bar, mini_bar_at, mini_bar_w, mini_button, mini_button_at, mini_toggle, mini_toggle_at,
    selection_bar_pos, toolbar_bar, toolbar_bar_w, toolbar_row, toolbar_sep, toolbar_surface,
};
#[allow(unused_imports)]
pub use mini_card::MiniCard;
#[allow(unused_imports)]
pub use panel_card::{
    CARD_BORDER, active_bar, branch_bar, panel_card, panel_scroll, section_header, section_header_row,
};
#[allow(unused_imports)]
pub use picker_modal::{PICKER_FOOTER_H, PICKER_SCROLL_FADE, PICKER_TOP_FRAC, PickerModal};
#[allow(unused_imports)]
pub use search_field::{SearchField, SearchFieldVariant};
#[allow(unused_imports)]
pub use segmented::{
    Seg, SegAction, SegmentedSize, seg, seg_icon, segmented, segmented_sm, segmented_toolbar, segmented_toolbar_width, settings_seg,
    settings_seg_literal,
};
#[allow(unused_imports)]
pub use selection::{
    BarAction, OVERFLOW_DOTS_H, drop_zone, fold_pill, overflow_dots_badge, overflow_dots_row, selection_bar,
    selection_overlay, task_hover_bar,
};
#[allow(unused_imports)]
pub use status_toggle::status_toggle;
#[allow(unused_imports)]
pub use stepper::stepper;
#[allow(unused_imports)]
pub use switch::switch;
#[allow(unused_imports)]
pub use toast::toast_bar;
#[allow(unused_imports)]
pub use tooltip::tooltip_look;
#[allow(unused_imports)]
pub use undo_row::{DRAIN_H, UndoRow, UndoRowSize, drain_fraction, drain_remaining};

/// Consistent focus-within ring for single-line text inputs (`SB-95`, `KBDA11Y`).
pub fn input_focus_ring(e: rune::El, p: &crate::theme::Pal) -> rune::El {
    Highlight::input(p).apply(e)
}

/// Scoped `SB-95` focus-within ring for compound input bars (`find-bar`, `search-box`).
pub fn input_focus_ring_when(e: rune::El, p: &crate::theme::Pal, active: bool) -> rune::El {
    Highlight::input(p).when(active).apply(e)
}
