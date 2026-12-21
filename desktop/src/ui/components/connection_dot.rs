//! Canvas Connection Dot (`ConnectionDot`) — the third and final canonical Canvas Mode
//! component (`SPEC.md`).
//!
//! Renders a circular drag-to-connect port handle on the edge of a canvas card or group.
//! Locked to two sizes: `ConnectionDotSize::Sm` (8 pt diameter) and `ConnectionDotSize::Md`
//! (12 pt diameter, default).

use rune::{Cursor, Drag, El, Tx, el};

use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;

type DragHandler = Box<dyn Fn(&mut App, &mut Drag, &mut Tx)>;

/// Size preset for [`ConnectionDot`] — locked to 2 sizes maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionDotSize {
    /// Compact 8 pt port dot.
    #[allow(dead_code)]
    Sm,
    /// Standard 12 pt port dot (default canvas card handle).
    Md,
}

impl ConnectionDotSize {
    pub const fn diameter(self) -> f32 {
        match self {
            ConnectionDotSize::Sm => 8.0,
            ConnectionDotSize::Md => 12.0,
        }
    }
}

/// Builder for a canvas card connection handle dot.
pub struct ConnectionDot<'a> {
    p: &'a Pal,
    key: String,
    size: ConnectionDotSize,
    active: bool,
    aria_label: String,
    on_drag: Option<DragHandler>,
}

impl<'a> ConnectionDot<'a> {
    pub fn new(p: &'a Pal, key: impl Into<String>, aria_label: impl Into<String>) -> Self {
        Self {
            p,
            key: key.into(),
            size: ConnectionDotSize::Md,
            active: false,
            aria_label: aria_label.into(),
            on_drag: None,
        }
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn on_drag(mut self, f: impl Fn(&mut App, &mut Drag, &mut Tx) + 'static) -> Self {
        self.on_drag = Some(Box::new(f));
        self
    }

    pub fn el(self) -> El {
        let p = self.p;
        let c = Roles::new(p);
        let d = self.size.diameter();
        let fill = if self.active { c.accent } else { p.bg };
        let mut dot = el()
            .key(self.key)
            .size(d, d)
            .radius(d * 0.5)
            .fill(fill)
            .border(1.5, c.accent)
            .border_layout()
            .cursor(Cursor::Pointer)
            .role("button")
            .label(self.aria_label);

        if let Some(f) = self.on_drag {
            dot = dot.on_drag(move |s: &mut App, dr: &mut Drag, tx: &mut Tx| (f)(s, dr, tx));
        }
        dot
    }
}
