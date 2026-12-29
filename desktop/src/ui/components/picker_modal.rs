//! Unified top-anchored command / multiselect picker modal (`PickerModal`).
//!
//! Shared shell for both single-select Command Palette (`palette.rs`) and multiselect Tag Picker
//! (`tag_picker.rs`): `DIALOG_W_PALETTE` width, `11%` top viewport offset, unified header search
//! slot, scrollable `role("listbox")` body with native `.scroll_fade(6.0)`, and `36 pt` footer
//! hosting `key_hint`s and optional trailing action button/counter.

use rune::{El, ScrollSpec, col, el, row};

use super::dialog_frame;
use super::divider::Divider;
use crate::theme::Pal;
use crate::ui::layer::Card;
use crate::ui::tokens::{size, space};

/// Canonical top viewport ratio (`11%`) for all top-anchored picker modals.
pub const PICKER_TOP_FRAC: f32 = 0.11;
/// Canonical footer height (`52 pt` = `16 pt` top + `20 pt` keycap + `16 pt` bottom) so bottom
/// corner keycaps and controls sit `16 × 16 pt` from the bottom-left and bottom-right corners.
pub const PICKER_FOOTER_H: f32 = 52.0;
/// Native scroll-edge fade band inside picker modal listboxes (`6 pt`).
pub const PICKER_SCROLL_FADE: f32 = 6.0;

/// Builder for Tarn's unified top-anchored search & multiselect picker modal.
pub struct PickerModal<'a> {
    p: &'a Pal,
    frame_key: &'static str,
    inner_key: &'static str,
    scroll_key: &'static str,
    footer_key: &'static str,
    aria_label: &'static str,
    max_list_h: f32,
    header: El,
    body: El,
    preview: Option<El>,
    footer_left: Vec<El>,
    footer_right: Option<El>,
}

impl<'a> PickerModal<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        p: &'a Pal,
        frame_key: &'static str,
        inner_key: &'static str,
        scroll_key: &'static str,
        footer_key: &'static str,
        aria_label: &'static str,
        header: El,
        body: El,
    ) -> Self {
        Self {
            p,
            frame_key,
            inner_key,
            scroll_key,
            footer_key,
            aria_label,
            max_list_h: 360.0,
            header,
            body,
            preview: None,
            footer_left: Vec::new(),
            footer_right: None,
        }
    }

    pub fn max_list_h(mut self, h: f32) -> Self {
        self.max_list_h = h;
        self
    }

    /// Attaches a right-hand live preview pane beside the scrollable listbox (e.g. Canvas image
    /// selector preview).
    pub fn preview_pane(mut self, preview: El) -> Self {
        self.preview = Some(preview);
        self
    }

    pub fn footer_hints(mut self, hints: Vec<El>) -> Self {
        self.footer_left = hints;
        self
    }

    pub fn footer_right(mut self, el: El) -> Self {
        self.footer_right = Some(el);
        self
    }

    pub(in crate::ui) fn build(self, vh: f32) -> Card {
        let p = self.p;
        let scroll_list = col()
            .key(self.scroll_key)
            .w_full()
            .max_h(self.max_list_h)
            .scroll(ScrollSpec { stick_bottom: false })
            .scroll_fade(rune::ScrollFade::strength(PICKER_SCROLL_FADE).full_at(1.0).linear())
            .child(self.body);

        let mut foot = row()
            .key(self.footer_key)
            .w_full()
            .h(PICKER_FOOTER_H)
            .px(space::PAD_CARD_MODAL)
            .gap(space::PX_12)
            .center_y()
            .child(Divider::horizontal(p).key(format!("{}-div", self.footer_key)).md().pin_top())
            .children(self.footer_left)
            .child(el().grow(1.0));
        if let Some(right) = self.footer_right {
            foot = foot.child(right);
        }

        let has_preview = self.preview.is_some();
        let content = if let Some(preview) = self.preview {
            row()
                .w_full()
                .h(self.max_list_h.max(220.0))
                .child(scroll_list.grow(1.0).shrink().min_w(0.0).h_full())
                .child(Divider::vertical(p, None).key("picker-preview-div").md().el())
                .child(preview)
        } else {
            scroll_list
        };

        let frame_w = if has_preview {
            size::DIALOG_W_PALETTE + 100.0
        } else {
            size::DIALOG_W_PALETTE
        };

        let frame = dialog_frame(p, self.frame_key, Some(frame_w))
            .role("dialog")
            .label(self.aria_label)
            .child(
                col()
                    .key(self.inner_key)
                    .w_full()
                    .child(self.header)
                    .child(content)
                    .child(foot),
            );

        let top = (vh * PICKER_TOP_FRAC).round();
        let plane = col().px(space::DIALOG_MARGIN).pt(top).items_center();
        Card { el: frame, plane: Some(plane) }
    }
}
