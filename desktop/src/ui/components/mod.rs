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
pub mod divider;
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
pub mod progress_circle;
pub mod search_field;
pub mod segmented;
pub mod selection;
pub mod status_toggle;
pub mod stepper;
pub mod switch;
pub mod toast;
pub mod tooltip;
pub mod undo_row;

pub use action_card::action_card;
pub use badge::{
    COMPACT_PROGRESS_W, MAX_SUBTASK_DOTS, ProgressRailSize, RailTick, RailTicksSize, TAG_PILL_H, TAG_PILL_SIDES, TagBadge, TagTone,
    card_hairline_border, compact_progress_bar, compact_progress_bar_with_key, compact_progress_inline,
    count_pill, count_pill_on, drag_stack_badge, error_line, note_status_icons, progress_dot, progress_summary,
    rail_ticks, segmented_progress_rail, segmented_progress_rail_full, stage_pips, status_dot,
    subtask_progress, tag_badge, tag_hue_color, tag_pill, tag_pill_measure_w,
};
pub use button::{Button, ButtonSize, ButtonVariant};
pub use canvas_overview::{CanvasOverview, CanvasOverviewSize, OverviewItem};
pub use choice::{
    CheckboxSize, checkbox_box, checkbox_box_sized, checkbox_box_typeset, checkbox_control, choice_card, choice_pill,
    tonal_card_bg, tonal_choice_card,
};
pub use chrome::{Control, DOTS_W, MARK, MARK_ON_INK, bar_sep, dots, label, name_tip};
pub use connection_dot::ConnectionDot;
pub use dialog::{
    BLOOM_MAX_W, BLOOM_PAD, SCROLL_FADE,
    bar_edge, bloom_pos, dialog_frame, dialog_plane, faded, popup_frame, popup_max_h, popup_scroll,
};
pub use diff_view::{DiffLineKind, DiffRow, DiffView, diff_line_colors};
pub use divider::Divider;
pub use empty_state::EmptyState;
pub use highlight::{GLASS_R, Highlight, Selectable, SelectionStyle};
pub use icon_button::{IconButton, IconButtonSize, ToggleKind};
pub use input::{Hint, InputSize, area_frame, input_frame, literal_field, mono_box, password_field, secret_display};
pub use kbd::{Keycap, KeycapGroup, kbd, kbd_measure_w, kbd_spacer, key_hint};
pub use menu::{
    MENU_PAD, MENU_ROW_PX, MenuAction, MenuCheck, MenuEntry, MenuItem, MenuSubmenu,
    confirm_popover, menu_item, menu_list, menu_row, menu_row_frame, menu_rows, menu_rows_width,
    menu_surface, picker_head, push_menu_sep,
};
pub use mini_bar::{
    MINI_BAR_GAP, MINI_BAR_H, MINI_BAR_PX, MINI_BAR_RADIUS, MINI_BTN, MINI_BTN_RADIUS,
    TOOLBAR_H, TOOLBAR_RADIUS, mini_bar, mini_bar_at, mini_bar_w, mini_button, mini_button_at,
    selection_bar_pos, toolbar_bar, toolbar_bar_w, toolbar_row, toolbar_sep, toolbar_surface,
};
pub use mini_card::{MINI_CARD_BAR_INSET, MINI_CARD_FOOTER_H, MINI_CARD_HEADER_H, MINI_CARD_PAD, MiniCard};
pub use panel_card::{
    CARD_BORDER, active_bar, branch_bar, panel_card, panel_scroll, section_header,
};
pub use picker_modal::{PICKER_FOOTER_H, PICKER_TOP_FRAC, PickerModal};
pub use progress_circle::{
    ProgressCircleSize, column_progress_color, progress_circle, progress_circle_labeled, progress_circle_toggle,
    progress_pct_label, task_progress_color,
};
pub use search_field::SearchField;
pub use segmented::{SegmentedSize, seg, segmented, segmented_sm, settings_seg, settings_seg_literal};
pub use selection::{
    BarAction, OVERFLOW_DOTS_H, drop_zone, fold_pill, overflow_dots_badge, overflow_dots_row, selection_bar,
    selection_overlay,
};
pub use status_toggle::status_toggle;
pub use stepper::stepper;
pub use switch::switch;
pub use toast::toast_bar;
pub use tooltip::tooltip_look;
pub use undo_row::{UndoRow, drain_remaining};

/// Consistent focus-within ring for single-line text inputs (`SB-95`, `KBDA11Y`).
pub fn input_focus_ring(e: rune::El, p: &crate::theme::Pal) -> rune::El {
    Highlight::input(p).apply(e)
}

/// Scoped `SB-95` focus-within ring for compound input bars (`find-bar`, `search-box`).
pub fn input_focus_ring_when(e: rune::El, p: &crate::theme::Pal, active: bool) -> rune::El {
    Highlight::input(p).when(active).apply(e)
}
