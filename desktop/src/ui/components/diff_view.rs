//! Unified monospace diff viewer (`DiffView`) using `preview::code::diff` tokens.
//!
//! Shared by both Preview fenced `diff` blocks (`ui/preview/code.rs`) and Sync conflict diff
//! panels (`ui/editor.rs`), enforcing identical `+N` / `−M` counters, `c.panel` tonal surface,
//! hairline header, and `green.alpha(0.14)` / `red.alpha(0.14)` line tints.

use rune::{Color, El, ScrollSpec, TextStyle, col, el, row, text};

use crate::roles::{Roles, mix};
use crate::theme::Pal;
use crate::ui::styles;
use crate::ui::tokens::{border, radius, space};

/// Semantic kind of one line inside [`DiffView`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffLineKind {
    Add,
    Del,
    Hunk,
    Meta,
    Ctx,
}

/// One rendered line in [`DiffView`].
pub struct DiffRow {
    pub kind: DiffLineKind,
    pub sign: &'static str,
    pub content: El,
}

/// Returns `(optional_row_fill, text_ink)` matching `preview::code::diff` tokens.
pub fn diff_line_colors(c: &Roles, kind: DiffLineKind) -> (Option<Color>, Color) {
    match kind {
        DiffLineKind::Add => (Some(c.green.alpha(0.14)), mix(c.text, c.green, 0.3)),
        DiffLineKind::Del => (Some(c.red.alpha(0.14)), mix(c.text, c.red, 0.3)),
        DiffLineKind::Hunk => (Some(c.blue.alpha(0.07)), c.blue),
        DiffLineKind::Meta => (None, c.faint),
        DiffLineKind::Ctx => (None, c.text),
    }
}

/// Unified diff viewer: compact tonal panel by default (conflict compare), or background-free
/// top/bottom hairline ruled layout (`.ruled()`) matching regular Preview/Edit code blocks.
pub struct DiffView<'a> {
    p: &'a Pal,
    key: Option<String>,
    added: usize,
    removed: usize,
    head_h: f32,
    pad_x: f32,
    sign_w: f32,
    min_body_w: Option<f32>,
    max_body_h: Option<f32>,
    body_py: f32,
    ruled: bool,
    count_style: TextStyle,
    sign_style: TextStyle,
    head_leading: Option<El>,
    head_trailing: Option<El>,
    rows: Vec<DiffRow>,
}

impl<'a> DiffView<'a> {
    pub fn new(p: &'a Pal, added: usize, removed: usize, rows: Vec<DiffRow>) -> Self {
        let sign_style = styles::mono_code(styles::scale::MONO_SM, styles::mono_line(styles::scale::MONO_SM));
        let count_style = styles::mono(styles::scale::SMALL, 14.0);
        Self {
            p,
            key: None,
            added,
            removed,
            head_h: 32.0,
            pad_x: space::PX_12,
            sign_w: 19.0,
            min_body_w: None,
            max_body_h: None,
            body_py: space::PX_6,
            ruled: false,
            count_style,
            sign_style,
            head_leading: None,
            head_trailing: None,
            rows,
        }
    }

    #[allow(dead_code)]
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn head_h(mut self, h: f32) -> Self {
        self.head_h = h;
        self
    }

    pub fn pad_x(mut self, px: f32) -> Self {
        self.pad_x = px;
        self
    }

    pub fn sign_w(mut self, w: f32) -> Self {
        self.sign_w = w;
        self
    }

    pub fn min_body_w(mut self, w: f32) -> Self {
        self.min_body_w = Some(w);
        self
    }

    pub fn max_body_h(mut self, h: f32) -> Self {
        self.max_body_h = Some(h);
        self
    }

    pub fn body_py(mut self, py: f32) -> Self {
        self.body_py = py;
        self
    }

    /// Background-free top/bottom hairline ruled layout with right-aligned header metadata.
    pub fn ruled(mut self) -> Self {
        self.ruled = true;
        self
    }

    pub fn styles(mut self, count_style: TextStyle, sign_style: TextStyle) -> Self {
        self.count_style = count_style;
        self.sign_style = sign_style;
        self
    }

    pub fn head_leading(mut self, el: El) -> Self {
        self.head_leading = Some(el);
        self
    }

    pub fn head_trailing(mut self, el: El) -> Self {
        self.head_trailing = Some(el);
        self
    }

    pub fn el(self) -> El {
        let c = Roles::new(self.p);
        let added_ink = if self.ruled { Roles::readable_on(c.green, c.bg, 4.8) } else { c.readable_green() };
        let removed_ink = if self.ruled { Roles::readable_on(c.red, c.bg, 4.8) } else { c.readable_red() };
        let head = if self.ruled {
            let mut meta = row()
                .gap(space::PX_8)
                .center_y()
                .child(text(format!("+{}", self.added)).key("added").font(self.count_style).color(added_ink))
                .child(text(format!("\u{2212}{}", self.removed)).key("removed").font(self.count_style).color(removed_ink));
            if let Some(tail) = self.head_trailing {
                meta = meta.child(tail);
            }
            let mut h = row()
                .key("head")
                .w_full()
                .center_y()
                .gap(space::PX_12);
            if let Some(lead) = self.head_leading {
                h = h.child(lead);
            }
            h.child(el().key("space").grow(1.0).min_w(0.0).h(1.0).fill(c.hairline))
                .child(meta)
        } else {
            let mut h = row()
                .key("head")
                .w_full()
                .h(self.head_h)
                .px(self.pad_x)
                .gap(space::PX_8)
                .center_y()
                .border_sides([0.0, 0.0, border::HAIRLINE, 0.0], c.hairline_soft);
            if let Some(lead) = self.head_leading {
                h = h.child(lead);
            }
            h = h
                .child(text(format!("+{}", self.added)).key("added").font(self.count_style).color(added_ink))
                .child(text(format!("\u{2212}{}", self.removed)).key("removed").font(self.count_style).color(removed_ink))
                .child(el().key("space").grow(1.0));
            if let Some(tail) = self.head_trailing {
                h = h.child(tail);
            }
            h
        };

        let body_pt = if self.ruled {
            (self.body_py - self.count_style.line_height * 0.5).max(space::PX_4)
        } else {
            self.body_py
        };
        let mut body = col().key("lines").pt(body_pt).pb(self.body_py);
        if let Some(mw) = self.min_body_w {
            body = body.min_w(mw);
        } else {
            body = body.w_full();
        }
        let row_px = if self.ruled { space::PX_4 } else { self.pad_x };
        for (i, r) in self.rows.into_iter().enumerate() {
            let (band, ink) = diff_line_colors(&c, r.kind);
            let mut rw = row()
                .key(format!("l-{i}"))
                .w_full()
                .px(row_px)
                .child(text(r.sign).key("sign").font(self.sign_style).color(ink).w(self.sign_w))
                .child(r.content);
            if let Some(f) = band {
                rw = rw.fill(f);
            }
            body = body.child(rw);
        }

        let scroller = if let Some(mh) = self.max_body_h {
            col()
                .key("scroll")
                .w_full()
                .max_h(mh)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(body)
        } else {
            el().key("scroll").w_full().scroll_x().child(body)
        };

        let mut panel = if self.ruled {
            col()
                .w_full()
                .child(head)
                .child(scroller)
                .child(el().w_full().h(1.0).fill(c.hairline))
        } else {
            col()
                .w_full()
                .radius(radius::INNER)
                .clip_rounded(radius::INNER)
                .fill(c.panel)
                .child(head)
                .child(scroller)
        };
        if let Some(k) = self.key {
            panel = panel.key(k);
        }
        panel
    }
}
