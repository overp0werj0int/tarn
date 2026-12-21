//! Unified top-anchored command / multiselect picker modal (`PickerModal`).
//!
//! Shared shell for both single-select Command Palette (`palette.rs`) and multiselect Tag Picker
//! (`tag_picker.rs`): `DIALOG_W_PALETTE` width, `11%` top viewport offset, unified header search
//! slot, scrollable `role("listbox")` body with native `.scroll_fade(6.0)`, and `36 pt` footer
//! hosting `key_hint`s and optional trailing action button/counter.

use rune::{El, ScrollSpec, col, el, row};

use super::dialog_frame;
use crate::theme::Pal;
use crate::ui::layer::Card;
use crate::ui::tokens::{size, space};

/// Canonical top viewport ratio (`11%`) for all top-anchored picker modals.
pub const PICKER_TOP_FRAC: f32 = 0.11;
/// Canonical footer height (`36 pt`) fitting both `key_hint`s and `Button::sm()` (`28 pt`).
pub const PICKER_FOOTER_H: f32 = 36.0;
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
    footer_left: Vec<El>,
    footer_right: Option<El>,
    overlay: Option<El>,
    overlay_exit: Option<rune::Transition>,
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
            footer_left: Vec::new(),
            footer_right: None,
            overlay: None,
            overlay_exit: None,
        }
    }

    pub fn max_list_h(mut self, h: f32) -> Self {
        self.max_list_h = h;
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

    /// Optional child overlay anchored to the frame.
    #[allow(dead_code)]
    pub fn overlay(mut self, el: El) -> Self {
        self.overlay = Some(el);
        self
    }

    /// Optional child exit transition override for the frame's overlay (e.g. `Transition::none()`
    /// on keyboard `Esc` dismissal).
    #[allow(dead_code)]
    pub fn overlay_exit(mut self, t: rune::Transition) -> Self {
        self.overlay_exit = Some(t);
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
            .px(space::PX_16)
            .gap(space::PX_12)
            .center_y()
            .border_sides([1.0, 0.0, 0.0, 0.0], p.line)
            .border_layout()
            .children(self.footer_left)
            .child(el().grow(1.0));
        if let Some(right) = self.footer_right {
            foot = foot.child(right);
        }

        let mut frame = dialog_frame(p, self.frame_key, Some(size::DIALOG_W_PALETTE))
            .role("dialog")
            .label(self.aria_label)
            .child(
                col()
                    .key(self.inner_key)
                    .w_full()
                    .child(self.header)
                    .child(scroll_list)
                    .child(foot),
            );
        if let Some(ov) = self.overlay {
            frame = frame.child(ov);
        }
        if let Some(exit) = self.overlay_exit {
            frame = frame.child_exit(exit);
        }

        let top = (vh * PICKER_TOP_FRAC).round();
        let plane = col().px(space::DIALOG_MARGIN).pt(top).items_center();
        Card { el: frame, plane: Some(plane) }
    }
}
