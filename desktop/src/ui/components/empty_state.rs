//! Unified empty-state block (`EmptyState`) — locked to 2 sizes (`EmptyStateSize::Sm` compact
//! inline message for search/help/trash lists, `EmptyStateSize::Md` centered 32 × 32 icon tile +
//! title + subtitle + optional `Button` CTA for Sidebar search, Empty Vault, and main pane).

use rune::{El, Icon, col, icon, row, text};

use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::styles;
use crate::ui::tokens::{Zone, radius, space};

/// Size preset of [`EmptyState`] — locked to 2 sizes maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyStateSize {
    /// Compact centered caption message (Settings/Help empty matches, empty Trash).
    Sm,
    /// Full empty-state card with 32 × 32 icon tile, title, subtitle, and optional CTA button.
    Md,
}

/// Builder for Tarn's unified empty-state component.
pub struct EmptyState<'a> {
    p: &'a Pal,
    key: String,
    size: EmptyStateSize,
    zone: Zone,
    glyph: Option<&'static Icon>,
    title: String,
    subtitle: Option<String>,
    action: Option<El>,
}

impl<'a> EmptyState<'a> {
    pub fn new(p: &'a Pal, key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            p,
            key: key.into(),
            size: EmptyStateSize::Md,
            zone: Zone::Chrome,
            glyph: None,
            title: title.into(),
            subtitle: None,
            action: None,
        }
    }

    /// Compact empty-state caption (`EmptyStateSize::Sm`).
    pub fn compact(p: &'a Pal, key: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(p, key, message).size(EmptyStateSize::Sm)
    }

    pub fn size(mut self, size: EmptyStateSize) -> Self {
        self.size = size;
        self
    }

    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    pub fn icon(mut self, glyph: &'static Icon) -> Self {
        self.glyph = Some(glyph);
        self
    }

    pub fn subtitle(mut self, sub: impl Into<String>) -> Self {
        self.subtitle = Some(sub.into());
        self
    }

    pub fn action(mut self, btn: El) -> Self {
        self.action = Some(btn);
        self
    }

    pub fn el(self) -> El {
        let p = self.p;
        let c = Roles::panel(p);
        let (title_col, sub_col, tile_bg, tile_ink) = match self.zone {
            Zone::Panel => (c.text, c.faint, c.hover, c.faint),
            Zone::Chrome | Zone::Page => (p.ink, p.mute, p.hover, p.mute),
        };

        match self.size {
            EmptyStateSize::Sm => row()
                .key(self.key)
                .w_full()
                .py(space::PX_24)
                .px(space::PX_16)
                .center()
                .child(text(self.title).font(styles::desc()).color(sub_col).wrap().align(rune::Align::Center)),
            EmptyStateSize::Md => {
                let mut box_el = col()
                    .key(self.key)
                    .w_full()
                    .px(space::PX_16)
                    .py(28.0)
                    .gap(space::PX_8)
                    .items_center();
                if let Some(ic) = self.glyph {
                    box_el = box_el.child(
                        row()
                            .size(32.0, 32.0)
                            .radius(radius::FIELD)
                            .fill(tile_bg)
                            .center()
                            .child(icon(ic, 16.0).color(crate::ui::icons::themed_icon_ink(p, tile_bg, ic, tile_ink, true))),
                    );
                }
                box_el = box_el.child(
                    text(self.title)
                        .font(styles::sans(styles::scale::BODY, styles::weight::MEDIUM))
                        .color(title_col)
                        .align(rune::Align::Center),
                );
                if let Some(sub) = self.subtitle {
                    box_el = box_el.child(
                        text(sub)
                            .font(styles::desc())
                            .color(sub_col)
                            .wrap()
                            .align(rune::Align::Center),
                    );
                }
                if let Some(btn) = self.action {
                    box_el = box_el.child(row().pt(space::PX_4).child(btn));
                }
                box_el
            }
        }
    }
}
