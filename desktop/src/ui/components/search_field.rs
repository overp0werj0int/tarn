//! Unified search and filter input (`SearchField`) — locked to 2 variants:
//! - **Framed** (`InputSize::Panel` 28 pt or `InputSize::Dialog` 32 pt): bordered `input_frame`
//!   with leading `SEARCH` icon, inline input slot, optional clear `IconButton(Sm)`, and optional
//!   trailing slot (Sidebar search, Settings Shortcuts filter, Find bar).
//! - **Header** (borderless bottom-hairline 40–46 pt modal search row): leading `SEARCH` icon or
//!   custom leading slot (mode badge / selected tag chips), inline input slot, optional clear
//!   `IconButton(Sm)`, and optional trailing hint (Command Palette, Tag Picker, Help Sheet).

use rune::{Color, El, Tx, icon, row};

use super::{IconButton, IconButtonSize, InputSize, input_frame};
use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::icons::{CLOSE, SEARCH};
use crate::ui::tokens::{FocusRing, Zone, border, size, space};

/// Style variant of [`SearchField`] — strictly 2 variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchFieldVariant {
    /// Bordered `input_frame` search input (Sidebar, Settings, Find Bar).
    Framed(InputSize),
    /// Borderless bottom-hairline modal header search row (Palette, Tag Picker, Help Sheet).
    Header,
}

/// Callback invoked when the inline search clear button is pressed.
type ClearAction = Box<dyn Fn(&mut App, &mut Tx)>;

/// Builder for Tarn's unified search/filter input shell.
pub struct SearchField<'a> {
    p: &'a Pal,
    box_key: String,
    variant: SearchFieldVariant,
    zone: Zone,
    focused: bool,
    has_query: bool,
    fill_override: Option<Color>,
    leading: Option<El>,
    trailing: Option<El>,
    clear_key: Option<String>,
    clear_aria: &'static str,
    clear_action: Option<ClearAction>,
    wrap_leading: bool,
    min_h: Option<f32>,
}

impl<'a> SearchField<'a> {
    /// Bordered `input_frame` search input (`InputSize::Panel` 28 pt or `InputSize::Dialog` 32 pt).
    pub fn framed(p: &'a Pal, box_key: impl Into<String>, sz: InputSize, focused: bool) -> Self {
        Self {
            p,
            box_key: box_key.into(),
            variant: SearchFieldVariant::Framed(sz),
            zone: if matches!(sz, InputSize::Panel) { Zone::Panel } else { Zone::Chrome },
            focused,
            has_query: false,
            fill_override: None,
            leading: None,
            trailing: None,
            clear_key: None,
            clear_aria: "Clear search",
            clear_action: None,
            wrap_leading: false,
            min_h: None,
        }
    }

    /// Borderless bottom-hairline modal header search row (Palette, Tag Picker, Help Sheet).
    pub fn header(p: &'a Pal, box_key: impl Into<String>) -> Self {
        Self {
            p,
            box_key: box_key.into(),
            variant: SearchFieldVariant::Header,
            zone: Zone::Chrome,
            focused: false,
            has_query: false,
            fill_override: None,
            leading: None,
            trailing: None,
            clear_key: None,
            clear_aria: "Clear search",
            clear_action: None,
            wrap_leading: false,
            min_h: None,
        }
    }

    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    pub fn fill(mut self, color: Color) -> Self {
        self.fill_override = Some(color);
        self
    }

    /// Custom leading content (replaces default `SEARCH` icon in `Header` variant, e.g. Palette
    /// mode badge or Tag Picker selected tag chips).
    pub fn leading(mut self, el: El) -> Self {
        self.leading = Some(el);
        self
    }

    /// Trailing slot (for example `<kbd>` hint in Sidebar search or Help `key_hint`).
    pub fn trailing(mut self, el: El) -> Self {
        self.trailing = Some(el);
        self
    }

    /// Enables wrapping for multiselect chip headers (Tag Picker).
    pub fn wrap_leading(mut self, on: bool) -> Self {
        self.wrap_leading = on;
        self
    }

    /// Optional minimum height for `Header` variant (defaults to `46.0` pt).
    pub fn min_h(mut self, h: f32) -> Self {
        self.min_h = Some(h);
        self
    }

    /// Shows a unified clear `×` `IconButton(Sm)` when `has_query` is true.
    pub fn clearable(
        mut self,
        has_query: bool,
        key: impl Into<String>,
        aria: &'static str,
        on_clear: impl Fn(&mut App, &mut Tx) + 'static,
    ) -> Self {
        self.has_query = has_query;
        self.clear_key = Some(key.into());
        self.clear_aria = aria;
        self.clear_action = Some(Box::new(on_clear));
        self
    }

    /// Completes the search field around the caller's `text_input` element.
    pub fn build(self, input_el: El) -> El {
        let p = self.p;
        let c = Roles::panel(p);
        let search_col = if matches!(self.zone, Zone::Panel) { c.faint } else { p.mute };
        let clear_btn = if self.has_query {
            if let (Some(ck), Some(act)) = (self.clear_key, self.clear_action) {
                Some(
                    IconButton::new(p, ck, &CLOSE, self.clear_aria)
                        .size(IconButtonSize::Sm)
                        .inner_radius()
                        .ring(FocusRing::Inset)
                        .zone(self.zone)
                        .focus_stop()
                        .on_press(move |s, tx| act(s, tx)),
                )
            } else {
                None
            }
        } else {
            None
        };

        match self.variant {
            SearchFieldVariant::Framed(sz) => {
                let mut box_el = input_frame(p, self.box_key, sz, false, self.focused)
                    .pl(space::PX_8)
                    .pr(space::PX_4)
                    .gap(space::PX_8);
                if let Some(bg) = self.fill_override {
                    box_el = box_el.fill(bg);
                }
                let lead = self
                    .leading
                    .unwrap_or_else(|| icon(&SEARCH, 13.0).color(crate::ui::icons::themed_icon_ink(p, p.side, &SEARCH, search_col, false)));
                box_el = box_el.child(lead).child(input_el);
                if let Some(btn) = clear_btn {
                    box_el = box_el.child(btn);
                }
                if let Some(tail) = self.trailing {
                    box_el = box_el.child(tail);
                }
                box_el
            }
            SearchFieldVariant::Header => {
                let h = self.min_h.unwrap_or(48.0);
                let mut r = row()
                    .key(self.box_key)
                    .w_full()
                    .px(space::PX_16)
                    .gap(space::PX_8)
                    .center_y()
                    .border_sides([0.0, 0.0, border::HAIRLINE, 0.0], p.line)
                    .border_layout();
                if self.wrap_leading {
                    r = r.min_h(h).py(space::PX_8).flex_wrap();
                } else {
                    r = r.h(h);
                }
                let lead = self
                    .leading
                    .unwrap_or_else(|| icon(&SEARCH, size::CONTROL_BAR - 10.0).color(crate::ui::icons::themed_icon_ink(p, p.bg, &SEARCH, search_col, false)));
                r = r.child(lead).child(input_el);
                if let Some(btn) = clear_btn {
                    // Align the 12 pt × glyph's right ink inside its 24 pt target with the 16 pt right axis.
                    r = r.child(btn.mr(-space::PX_6));
                }
                if let Some(tail) = self.trailing {
                    r = r.child(tail);
                }
                r
            }
        }
    }
}
