//! Application UI icons from Phosphor Icons (https://phosphoricons.com, MIT license).
//! Paths come from `@phosphor-icons/core` on its 256×256 viewBox (Regular weight, with Bold
//! for small chevrons and checkmarks so their stroke matches at 10–12 pt).

use std::sync::atomic::{AtomicU8, Ordering};

use rune::{Color, Icon};

use crate::roles::{Roles, mix};
use crate::store::{IconColor, IconStyle};
use crate::theme::Pal;

#[path = "icons_weights.rs"]
mod weights;

static APPLIED_STYLE: AtomicU8 = AtomicU8::new(0);
static APPLIED_COLOR: AtomicU8 = AtomicU8::new(0);

/// Activates the Phosphor icon weight swap (`Regular`, `Bold`, `Fill`, or `Duotone`) globally via
/// `rune::text::set_icon_swap`. Cheap no-op when the style has not changed.
pub fn sync_icon_style(style: IconStyle) {
    let code = match style {
        IconStyle::Regular => 0,
        IconStyle::Bold => 1,
        IconStyle::Fill => 2,
        IconStyle::Duotone => 3,
    };
    if APPLIED_STYLE.load(Ordering::Relaxed) == code {
        return;
    }
    APPLIED_STYLE.store(code, Ordering::Release);
    let swap: Option<fn(&Icon) -> Option<&'static Icon>> = match style {
        IconStyle::Regular => None,
        IconStyle::Bold => Some(weights::swap_bold),
        IconStyle::Fill => Some(weights::swap_fill),
        IconStyle::Duotone => Some(weights::swap_duotone),
    };
    rune::text::set_icon_swap(swap);
}

/// Syncs the active icon color mode (`Neutral`, `Accent`, or `Theme`) for the current frame.
pub fn sync_icon_color(mode: IconColor) {
    let code = match mode {
        IconColor::Neutral => 0,
        IconColor::Accent => 1,
        IconColor::Theme => 2,
    };
    if APPLIED_COLOR.load(Ordering::Relaxed) != code {
        APPLIED_COLOR.store(code, Ordering::Release);
    }
}

/// Returns the active icon color mode for the current frame.
#[inline]
pub fn icon_color_mode() -> IconColor {
    match APPLIED_COLOR.load(Ordering::Relaxed) {
        1 => IconColor::Accent,
        2 => IconColor::Theme,
        _ => IconColor::Neutral,
    }
}

/// Picks the theme palette hue for an icon in `IconColor::Theme` mode.
fn semantic_hue(p: &Pal, icon: &Icon) -> Color {
    let r = Roles::new(p);
    match icon.name {
        "FOLDER" | "FOLDER_OPEN" | "FOLDER_PLUS" | "LIGHT_BULB" | "CALENDAR" | "CLOCK" | "STICKY" => r.yellow,
        "CANVAS" | "DIAGRAM" | "LAYERS" | "DRAW_TO_SHAPE" | "MINIMAP" => r.magenta,
        "KANBAN" | "ROWS" | "LAYOUT_COLUMNS" | "LAYOUT_DITHER" | "LAYOUT_AMOEBA" | "HIGHLIGHTER" | "IMPORTANT" => r.orange,
        "MAP" | "LAYOUT_RIGHT" | "LAYOUT_LEFT" | "LAYOUT_BOTH" | "LAYOUT_DOWN" | "LAYOUT_UP" | "LINK" | "WIKI" => r.cyan,
        "IMAGE" | "TASK" | "CHECK" | "CIRCLE_DASHED" | "PLAY" | "PLUS" | "FILE_PLUS" => r.green,
        "CODE" | "SEARCH" | "EYE" | "PENCIL" | "PEN" | "FILE_TEXT" | "LAYOUT_PREVIEW_DEFAULT" | "LAYOUT_PREVIEW_TYPESET" | "INFO" | "HELP" => r.blue,
        "TRASH" | "WARNING" | "CAUTION" | "LOCK" | "LOCK_OPEN" | "KEY" => r.red,
        _ => p.acc,
    }
}

/// Resolves `(rest, hot)` icon colors for `icon` on surface `bg`, returning `(rest_neutral, hot_neutral)`
/// unchanged when `IconColor::Neutral` is active, and contrast-checked theme hues otherwise.
pub fn themed_tint(p: &Pal, bg: Color, icon: &Icon, rest_neutral: Color, hot_neutral: Color) -> (Color, Color) {
    let base = match icon_color_mode() {
        IconColor::Neutral => return (rest_neutral, hot_neutral),
        IconColor::Accent => p.acc,
        IconColor::Theme => semantic_hue(p, icon),
    };
    let rest = Roles::readable_on(mix(rest_neutral, base, 0.72), bg, 3.2);
    let hot = Roles::readable_on(base, bg, 4.5);
    (rest, hot)
}

/// Resolves a single static icon color on surface `bg` (`active` lifts to full readable hue).
pub fn themed_icon_ink(p: &Pal, bg: Color, icon: &Icon, fallback: Color, active: bool) -> Color {
    let base = match icon_color_mode() {
        IconColor::Neutral => return fallback,
        IconColor::Accent => p.acc,
        IconColor::Theme => semantic_hue(p, icon),
    };
    if active {
        Roles::readable_on(base, bg, 4.5)
    } else {
        Roles::readable_on(mix(fallback, base, 0.75), bg, 3.2)
    }
}

macro_rules! phosphor {
    ($name:ident, $d:expr) => {
        pub static $name: Icon = Icon { name: stringify!($name), view: 256.0, body: concat!(r#"<path d=""#, $d, r#"" fill="currentColor"/>"#) };
    };
}

// sidebar-simple (regular)
phosphor!(SIDEBAR_LEFT, "M216,40H40A16,16,0,0,0,24,56V200a16,16,0,0,0,16,16H216a16,16,0,0,0,16-16V56A16,16,0,0,0,216,40ZM40,56H80V200H40ZM216,200H96V56H216V200Z");
// sidebar-simple (regular, mirrored horizontally)
phosphor!(SIDEBAR_RIGHT, "M216,40H40A16,16,0,0,0,24,56V200a16,16,0,0,0,16,16H216a16,16,0,0,0,16-16V56A16,16,0,0,0,216,40ZM40,56H160V200H40ZM216,200H176V56H216V200Z");
// magnifying-glass (regular)
phosphor!(SEARCH, "M229.66,218.34l-50.07-50.06a88.11,88.11,0,1,0-11.31,11.31l50.06,50.07a8,8,0,0,0,11.32-11.32ZM40,112a72,72,0,1,1,72,72A72.08,72.08,0,0,1,40,112Z");
// plus (regular)
phosphor!(PLUS, "M224,128a8,8,0,0,1-8,8H136v80a8,8,0,0,1-16,0V136H40a8,8,0,0,1,0-16h80V40a8,8,0,0,1,16,0v80h80A8,8,0,0,1,224,128Z");
// minus (regular)
phosphor!(MINUS, "M224,128a8,8,0,0,1-8,8H40a8,8,0,0,1,0-16H216A8,8,0,0,1,224,128Z");
// x (regular)
phosphor!(CLOSE, "M205.66,194.34a8,8,0,0,1-11.32,11.32L128,139.31,61.66,205.66a8,8,0,0,1-11.32-11.32L116.69,128,50.34,61.66A8,8,0,0,1,61.66,50.34L128,116.69l66.34-66.35a8,8,0,0,1,11.32,11.32L139.31,128Z");
// x-circle (regular)
phosphor!(X_CIRCLE, "M165.66,101.66,139.31,128l26.35,26.34a8,8,0,0,1-11.32,11.32L128,139.31l-26.34,26.35a8,8,0,0,1-11.32-11.32L116.69,128,90.34,101.66a8,8,0,0,1,11.32-11.32L128,116.69l26.34-26.35a8,8,0,0,1,11.32,11.32ZM232,128A104,104,0,1,1,128,24,104.11,104.11,0,0,1,232,128Zm-16,0a88,88,0,1,0-88,88A88.1,88.1,0,0,0,216,128Z");
// dots-three (bold — matches optical weight at 14-16 pt)
phosphor!(DOTS_THREE, "M144,128a16,16,0,1,1-16-16A16,16,0,0,1,144,128Zm52-16a16,16,0,1,0,16,16A16,16,0,0,0,196,112ZM60,112a16,16,0,1,0,16,16A16,16,0,0,0,60,112Z");
// caret-down (regular, optically centered at y=128)
phosphor!(CHEVRON_DOWN, "M213.66,93.66l-80,80a8,8,0,0,1-11.32,0l-80-80a8,8,0,0,1,11.32-11.32L128,156.69l74.34-74.35a8,8,0,0,1,11.32,11.32Z");
// caret-up (regular, optically centered at y=128)
phosphor!(CHEVRON_UP, "M213.66,162.34a8,8,0,0,1-11.32,11.32L128,99.31,53.66,173.66a8,8,0,0,1-11.32-11.32l80-80a8,8,0,0,1,11.32,0Z");
// caret-right (regular, optically centered at y=128)
phosphor!(CHEVRON_RIGHT, "M181.66,133.66l-80,80a8,8,0,0,1-11.32-11.32L164.69,128,90.34,53.66a8,8,0,0,1,11.32-11.32l80,80A8,8,0,0,1,181.66,133.66Z");
// caret-left (regular, optically centered at y=128)
phosphor!(CHEVRON_LEFT, "M165.66,202.34a8,8,0,0,1-11.32,11.32l-80-80a8,8,0,0,1,0-11.32l80-80a8,8,0,0,1,11.32,11.32L91.31,128Z");
// arrow-square-out (regular)
phosphor!(EXTERNAL, "M224,104a8,8,0,0,1-16,0V59.32l-66.33,66.34a8,8,0,0,1-11.32-11.32L196.68,48H152a8,8,0,0,1,0-16h64a8,8,0,0,1,8,8Zm-40,24a8,8,0,0,0-8,8v72H48V80h72a8,8,0,0,0,0-16H48A16,16,0,0,0,32,80V208a16,16,0,0,0,16,16H176a16,16,0,0,0,16-16V136A8,8,0,0,0,184,128Z");
// folder-simple (regular)
phosphor!(FOLDER, "M216,72H130.67L102.93,51.2a16.12,16.12,0,0,0-9.6-3.2H40A16,16,0,0,0,24,64V200a16,16,0,0,0,16,16H216.89A15.13,15.13,0,0,0,232,200.89V88A16,16,0,0,0,216,72Zm0,128H40V64H93.33L123.2,86.4A8,8,0,0,0,128,88h88Z");
// folder-open (regular)
phosphor!(FOLDER_OPEN, "M245,110.64A16,16,0,0,0,232,104H216V88a16,16,0,0,0-16-16H130.67L102.94,51.2a16.14,16.14,0,0,0-9.6-3.2H40A16,16,0,0,0,24,64V208h0a8,8,0,0,0,8,8H211.1a8,8,0,0,0,7.59-5.47l28.49-85.47A16.05,16.05,0,0,0,245,110.64ZM93.34,64,123.2,86.4A8,8,0,0,0,128,88h72v16H69.77a16,16,0,0,0-15.18,10.94L40,158.7V64Zm112,136H43.1l26.67-80H232Z");
// tag (regular)
phosphor!(TAG, "M243.31,136,144,36.69A15.86,15.86,0,0,0,132.69,32H40a8,8,0,0,0-8,8v92.69A15.86,15.86,0,0,0,36.69,144L136,243.31a16,16,0,0,0,22.63,0l84.68-84.68a16,16,0,0,0,0-22.63Zm-96,96L48,132.69V48h84.69L232,147.31ZM96,84A12,12,0,1,1,84,72,12,12,0,0,1,96,84Z");
// gear-six (regular)
phosphor!(GEAR, "M128,80a48,48,0,1,0,48,48A48.05,48.05,0,0,0,128,80Zm0,80a32,32,0,1,1,32-32A32,32,0,0,1,128,160Zm109.94-52.79a8,8,0,0,0-3.89-5.4l-29.83-17-.12-33.62a8,8,0,0,0-2.83-6.08,111.91,111.91,0,0,0-36.72-20.67,8,8,0,0,0-6.46.59L128,41.85,97.88,25a8,8,0,0,0-6.47-.6A112.1,112.1,0,0,0,54.73,45.15a8,8,0,0,0-2.83,6.07l-.15,33.65-29.83,17a8,8,0,0,0-3.89,5.4,106.47,106.47,0,0,0,0,41.56,8,8,0,0,0,3.89,5.4l29.83,17,.12,33.62a8,8,0,0,0,2.83,6.08,111.91,111.91,0,0,0,36.72,20.67,8,8,0,0,0,6.46-.59L128,214.15,158.12,231a7.91,7.91,0,0,0,3.9,1,8.09,8.09,0,0,0,2.57-.42,112.1,112.1,0,0,0,36.68-20.73,8,8,0,0,0,2.83-6.07l.15-33.65,29.83-17a8,8,0,0,0,3.89-5.4A106.47,106.47,0,0,0,237.94,107.21Zm-15,34.91-28.57,16.25a8,8,0,0,0-3,3c-.58,1-1.19,2.06-1.81,3.06a7.94,7.94,0,0,0-1.22,4.21l-.15,32.25a95.89,95.89,0,0,1-25.37,14.3L134,199.13a8,8,0,0,0-3.91-1h-.19c-1.21,0-2.43,0-3.64,0a8.08,8.08,0,0,0-4.1,1l-28.84,16.1A96,96,0,0,1,67.88,201l-.11-32.2a8,8,0,0,0-1.22-4.22c-.62-1-1.23-2-1.8-3.06a8.09,8.09,0,0,0-3-3.06l-28.6-16.29a90.49,90.49,0,0,1,0-28.26L61.67,97.63a8,8,0,0,0,3-3c.58-1,1.19-2.06,1.81-3.06a7.94,7.94,0,0,0,1.22-4.21l.15-32.25a95.89,95.89,0,0,1,25.37-14.3L122,56.87a8,8,0,0,0,4.1,1c1.21,0,2.43,0,3.64,0a8.08,8.08,0,0,0,4.1-1l28.84-16.1A96,96,0,0,1,188.12,55l.11,32.2a8,8,0,0,0,1.22,4.22c.62,1,1.23,2,1.8,3.06a8.09,8.09,0,0,0,3,3.06l28.6,16.29A90.49,90.49,0,0,1,222.9,142.12Z");
// eye (regular)
phosphor!(EYE, "M247.31,124.76c-.35-.79-8.82-19.58-27.65-38.41C194.57,61.26,162.88,48,128,48S61.43,61.26,36.34,86.35C17.51,105.18,9,124,8.69,124.76a8,8,0,0,0,0,6.5c.35.79,8.82,19.57,27.65,38.4C61.43,194.74,93.12,208,128,208s66.57-13.26,91.66-38.34c18.83-18.83,27.3-37.61,27.65-38.4A8,8,0,0,0,247.31,124.76ZM128,192c-30.78,0-57.67-11.19-79.93-33.25A133.47,133.47,0,0,1,25,128,133.33,133.33,0,0,1,48.07,97.25C70.33,75.19,97.22,64,128,64s57.67,11.19,79.93,33.25A133.46,133.46,0,0,1,231.05,128C223.84,141.46,192.43,192,128,192Zm0-112a48,48,0,1,0,48,48A48.05,48.05,0,0,0,128,80Zm0,80a32,32,0,1,1,32-32A32,32,0,0,1,128,160Z");
// code (regular)
phosphor!(CODE, "M69.12,94.15,28.5,128l40.62,33.85a8,8,0,1,1-10.24,12.29l-48-40a8,8,0,0,1,0-12.29l48-40a8,8,0,0,1,10.24,12.3Zm176,27.7-48-40a8,8,0,1,0-10.24,12.3L227.5,128l-40.62,33.85a8,8,0,1,0,10.24,12.29l48-40a8,8,0,0,0,0-12.29ZM162.73,32.48a8,8,0,0,0-10.25,4.79l-64,176a8,8,0,0,0,4.79,10.26A8.14,8.14,0,0,0,96,224a8,8,0,0,0,7.52-5.27l64-176A8,8,0,0,0,162.73,32.48Z");
// corners-out (regular)
phosphor!(FOCUS, "M216,48V88a8,8,0,0,1-16,0V56H168a8,8,0,0,1,0-16h40A8,8,0,0,1,216,48ZM88,200H56V168a8,8,0,0,0-16,0v40a8,8,0,0,0,8,8H88a8,8,0,0,0,0-16Zm120-40a8,8,0,0,0-8,8v32H168a8,8,0,0,0,0,16h40a8,8,0,0,0,8-8V168A8,8,0,0,0,208,160ZM88,40H48a8,8,0,0,0-8,8V88a8,8,0,0,0,16,0V56H88a8,8,0,0,0,0-16Z");
// arrows-out-line-horizontal (regular)
phosphor!(WIDEN, "M136,40V216a8,8,0,0,1-16,0V40a8,8,0,0,1,16,0ZM96,120H35.31l18.35-18.34A8,8,0,0,0,42.34,90.34l-32,32a8,8,0,0,0,0,11.32l32,32a8,8,0,0,0,11.32-11.32L35.31,136H96a8,8,0,0,0,0-16Zm149.66,2.34-32-32a8,8,0,0,0-11.32,11.32L220.69,120H160a8,8,0,0,0,0,16h60.69l-18.35,18.34a8,8,0,0,0,11.32,11.32l32-32A8,8,0,0,0,245.66,122.34Z");
// arrows-in-line-horizontal (regular)
phosphor!(NARROW, "M136,40V216a8,8,0,0,1-16,0V40a8,8,0,0,1,16,0ZM69.66,90.34a8,8,0,0,0-11.32,11.32L76.69,120H16a8,8,0,0,0,0,16H76.69L58.34,154.34a8,8,0,0,0,11.32,11.32l32-32a8,8,0,0,0,0-11.32ZM240,120H179.31l18.35-18.34a8,8,0,0,0-11.32-11.32l-32,32a8,8,0,0,0,0,11.32l32,32a8,8,0,0,0,11.32-11.32L179.31,136H240a8,8,0,0,0,0-16Z");
// question (regular)
phosphor!(HELP, "M140,180a12,12,0,1,1-12-12A12,12,0,0,1,140,180ZM128,72c-22.06,0-40,16.15-40,36v4a8,8,0,0,0,16,0v-4c0-11,10.77-20,24-20s24,9,24,20-10.77,20-24,20a8,8,0,0,0-8,8v8a8,8,0,0,0,16,0v-.72c18.24-3.35,32-17.9,32-35.28C168,88.15,150.06,72,128,72Zm104,56A104,104,0,1,1,128,24,104.11,104.11,0,0,1,232,128Zm-16,0a88,88,0,1,0-88,88A88.1,88.1,0,0,0,216,128Z");
// tree-structure (regular)
phosphor!(MAP, "M160,112h48a16,16,0,0,0,16-16V48a16,16,0,0,0-16-16H160a16,16,0,0,0-16,16V64H128a24,24,0,0,0-24,24v32H72v-8A16,16,0,0,0,56,96H24A16,16,0,0,0,8,112v32a16,16,0,0,0,16,16H56a16,16,0,0,0,16-16v-8h32v32a24,24,0,0,0,24,24h16v16a16,16,0,0,0,16,16h48a16,16,0,0,0,16-16V160a16,16,0,0,0-16-16H160a16,16,0,0,0-16,16v16H128a8,8,0,0,1-8-8V88a8,8,0,0,1,8-8h16V96A16,16,0,0,0,160,112ZM56,144H24V112H56v32Zm104,16h48v48H160Zm0-112h48V96H160Z");
// kanban (regular)
phosphor!(KANBAN, "M216,48H40a8,8,0,0,0-8,8V208a16,16,0,0,0,16,16H88a16,16,0,0,0,16-16V160h48v16a16,16,0,0,0,16,16h40a16,16,0,0,0,16-16V56A8,8,0,0,0,216,48ZM160,64h48v48H160ZM88,64v48H48V64Zm0,144H48V128H88Zm16-64V64h40v80Zm104,32H168V128h40Z");
// graph (regular — canvas icon)
phosphor!(CANVAS, "M200,152a31.84,31.84,0,0,0-19.53,6.68l-23.11-18A31.65,31.65,0,0,0,160,128c0-.74,0-1.48-.08-2.21l13.23-4.41A32,32,0,1,0,168,104c0,.74,0,1.48.08,2.21l-13.23,4.41A32,32,0,0,0,128,96a32.59,32.59,0,0,0-5.27.44L115.89,81A32,32,0,1,0,96,88a32.59,32.59,0,0,0,5.27-.44l6.84,15.4a31.92,31.92,0,0,0-8.57,39.64L73.83,165.44a32.06,32.06,0,1,0,10.63,12l25.71-22.84a31.91,31.91,0,0,0,37.36-1.24l23.11,18A31.65,31.65,0,0,0,168,184a32,32,0,1,0,32-32Zm0-64a16,16,0,1,1-16,16A16,16,0,0,1,200,88ZM80,56A16,16,0,1,1,96,72,16,16,0,0,1,80,56ZM56,208a16,16,0,1,1,16-16A16,16,0,0,1,56,208Zm72-64a16,16,0,1,1,16-16A16,16,0,0,1,128,144Zm72,56a16,16,0,1,1,16-16A16,16,0,0,1,200,200Z");
// rows (regular)
phosphor!(ROWS, "M208,136H48a16,16,0,0,0-16,16v40a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V152A16,16,0,0,0,208,136Zm0,56H48V152H208ZM208,48H48A16,16,0,0,0,32,64v40a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V64A16,16,0,0,0,208,48Zm0,56H48V64H208Z");
// circle-dashed (regular — unfinished / open tasks only, Linear style)
pub static CIRCLE_DASHED: Icon = Icon {
    name: "CIRCLE_DASHED",
    view: 256.0,
    body: r#"<path d="M222.24,109.68A96,96 0 0,1 222.24,146.32M207.59,181.68A96,96 0 0,1 181.68,207.59M146.32,222.24A96,96 0 0,1 109.68,222.24M74.32,207.59A96,96 0 0,1 48.41,181.68M33.76,146.32A96,96 0 0,1 33.76,109.68M48.41,74.32A96,96 0 0,1 74.32,48.41M109.68,33.76A96,96 0 0,1 146.32,33.76M181.68,48.41A96,96 0 0,1 207.59,74.32" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round"/>"#,
};
// dots-six-vertical (regular)
phosphor!(GRIP, "M104,60A12,12,0,1,1,92,48,12,12,0,0,1,104,60Zm60,12a12,12,0,1,0-12-12A12,12,0,0,0,164,72ZM92,116a12,12,0,1,0,12,12A12,12,0,0,0,92,116Zm72,0a12,12,0,1,0,12,12A12,12,0,0,0,164,116ZM92,184a12,12,0,1,0,12,12A12,12,0,0,0,92,184Zm72,0a12,12,0,1,0,12,12A12,12,0,0,0,164,184Z");
// corners-in (regular)
phosphor!(FIT, "M152,96V48a8,8,0,0,1,16,0V88h40a8,8,0,0,1,0,16H160A8,8,0,0,1,152,96ZM96,152H48a8,8,0,0,0,0,16H88v40a8,8,0,0,0,16,0V160A8,8,0,0,0,96,152Zm112,0H160a8,8,0,0,0-8,8v48a8,8,0,0,0,16,0V168h40a8,8,0,0,0,0-16ZM96,40a8,8,0,0,0-8,8V88H48a8,8,0,0,0,0,16H96a8,8,0,0,0,8-8V48A8,8,0,0,0,96,40Z");
// arrow-counter-clockwise (regular)
phosphor!(RESET, "M224,128a96,96,0,0,1-94.71,96H128A95.38,95.38,0,0,1,62.1,197.8a8,8,0,0,1,11-11.63A80,80,0,1,0,71.43,71.39a3.07,3.07,0,0,1-.26.25L44.59,96H72a8,8,0,0,1,0,16H24a8,8,0,0,1-8-8V56a8,8,0,0,1,16,0V85.8L60.25,60A96,96,0,0,1,224,128Z");
// copy (regular)
phosphor!(COPY, "M216,32H88a8,8,0,0,0-8,8V80H40a8,8,0,0,0-8,8V216a8,8,0,0,0,8,8H168a8,8,0,0,0,8-8V176h40a8,8,0,0,0,8-8V40A8,8,0,0,0,216,32ZM160,208H48V96H160Zm48-48H176V88a8,8,0,0,0-8-8H96V48H208Z");
// paragraph (regular)
phosphor!(PARAGRAPH, "M208,40H96a64,64,0,0,0,0,128h40v40a8,8,0,0,0,16,0V56h24V208a8,8,0,0,0,16,0V56h16a8,8,0,0,0,0-16ZM136,152H96a48,48,0,0,1,0-96h40Z");
// arrows-in-line-vertical (regular)
phosphor!(TYPEWRITER, "M224,128a8,8,0,0,1-8,8H40a8,8,0,0,1,0-16H216A8,8,0,0,1,224,128ZM122.34,101.66a8,8,0,0,0,11.32,0l32-32a8,8,0,0,0-11.32-11.32L136,76.69V16a8,8,0,0,0-16,0V76.69L101.66,58.34A8,8,0,0,0,90.34,69.66Zm11.32,52.68a8,8,0,0,0-11.32,0l-32,32a8,8,0,0,0,11.32,11.32L120,179.31V240a8,8,0,0,0,16,0V179.31l18.34,18.35a8,8,0,0,0,11.32-11.32Z");
// text-aa (regular, shifted up by 20 units to optically center the Aa baseline mass)
pub static FONT: Icon = Icon {
    name: "FONT",
    view: 256.0,
    body: r#"<g transform="translate(0,-20)"><path d="M87.24,52.59a8,8,0,0,0-14.48,0l-64,136a8,8,0,1,0,14.48,6.81L39.9,160h80.2l16.66,35.4a8,8,0,1,0,14.48-6.81ZM47.43,144,80,74.79,112.57,144ZM200,96c-12.76,0-22.73,3.47-29.63,10.32a8,8,0,0,0,11.26,11.36c3.8-3.77,10-5.68,18.37-5.68,13.23,0,24,9,24,20v3.22A42.76,42.76,0,0,0,200,128c-22.06,0-40,16.15-40,36s17.94,36,40,36a42.73,42.73,0,0,0,24-7.25,8,8,0,0,0,16-.75V132C240,112.15,222.06,96,200,96Zm0,88c-13.23,0-24-9-24-20s10.77-20,24-20,24,9,24,20S213.23,184,200,184Z" fill="currentColor"/></g>"#,
};
// text-b (regular)
phosphor!(BOLD, "M178.48,115.7A44,44,0,0,0,148,40H80a8,8,0,0,0-8,8V200a8,8,0,0,0,8,8h80a48,48,0,0,0,18.48-92.3ZM88,56h60a28,28,0,0,1,0,56H88Zm72,136H88V128h72a32,32,0,0,1,0,64Z");
// text-italic (regular)
phosphor!(ITALIC, "M200,56a8,8,0,0,1-8,8H157.77L115.1,192H144a8,8,0,0,1,0,16H64a8,8,0,0,1,0-16H98.23L140.9,64H112a8,8,0,0,1,0-16h80A8,8,0,0,1,200,56Z");
// text-strikethrough (regular)
phosphor!(STRIKE, "M224,128a8,8,0,0,1-8,8H175.93c9.19,7.11,16.07,17.2,16.07,32,0,13.34-7,25.7-19.75,34.79C160.33,211.31,144.61,216,128,216s-32.33-4.69-44.25-13.21C71,193.7,64,181.34,64,168a8,8,0,0,1,16,0c0,17.35,22,32,48,32s48-14.65,48-32c0-14.85-10.54-23.58-38.77-32H40a8,8,0,0,1,0-16H216A8,8,0,0,1,224,128ZM76.33,104a8,8,0,0,0,7.61-10.49A17.3,17.3,0,0,1,83.11,88c0-18.24,19.3-32,44.89-32,18.84,0,34.16,7.42,41,19.85a8,8,0,0,0,14-7.7C173.33,50.52,152.77,40,128,40,93.29,40,67.11,60.63,67.11,88a33.73,33.73,0,0,0,1.62,10.49A8,8,0,0,0,76.33,104Z");
// text-h (regular)
phosphor!(HEADING, "M208,56V200a8,8,0,0,1-16,0V136H64v64a8,8,0,0,1-16,0V56a8,8,0,0,1,16,0v64H192V56a8,8,0,0,1,16,0Z");
// link-simple (regular)
phosphor!(LINK, "M165.66,90.34a8,8,0,0,1,0,11.32l-64,64a8,8,0,0,1-11.32-11.32l64-64A8,8,0,0,1,165.66,90.34ZM215.6,40.4a56,56,0,0,0-79.2,0L106.34,70.45a8,8,0,0,0,11.32,11.32l30.06-30a40,40,0,0,1,56.57,56.56l-30.07,30.06a8,8,0,0,0,11.31,11.32L215.6,119.6a56,56,0,0,0,0-79.2ZM138.34,174.22l-30.06,30.06a40,40,0,1,1-56.56-56.57l30.05-30.05a8,8,0,0,0-11.32-11.32L40.4,136.4a56,56,0,0,0,79.2,79.2l30.06-30.07a8,8,0,0,0-11.32-11.31Z");
// brackets-square (regular)
phosphor!(WIKI, "M48,48V208H80a8,8,0,0,1,0,16H40a8,8,0,0,1-8-8V40a8,8,0,0,1,8-8H80a8,8,0,0,1,0,16ZM216,32H176a8,8,0,0,0,0,16h32V208H176a8,8,0,0,0,0,16h40a8,8,0,0,0,8-8V40A8,8,0,0,0,216,32Z");
// list-bullets (regular)
phosphor!(BULLETS, "M80,64a8,8,0,0,1,8-8H216a8,8,0,0,1,0,16H88A8,8,0,0,1,80,64Zm136,56H88a8,8,0,0,0,0,16H216a8,8,0,0,0,0-16Zm0,64H88a8,8,0,0,0,0,16H216a8,8,0,0,0,0-16ZM44,52A12,12,0,1,0,56,64,12,12,0,0,0,44,52Zm0,64a12,12,0,1,0,12,12A12,12,0,0,0,44,116Zm0,64a12,12,0,1,0,12,12A12,12,0,0,0,44,180Z");
// list-numbers (regular)
phosphor!(NUMBERS, "M224,128a8,8,0,0,1-8,8H104a8,8,0,0,1,0-16H216A8,8,0,0,1,224,128ZM104,72H216a8,8,0,0,0,0-16H104a8,8,0,0,0,0,16ZM216,184H104a8,8,0,0,0,0,16H216a8,8,0,0,0,0-16ZM43.58,55.16,48,52.94V104a8,8,0,0,0,16,0V40a8,8,0,0,0-11.58-7.16l-16,8a8,8,0,0,0,7.16,14.32ZM79.77,156.72a23.73,23.73,0,0,0-9.6-15.95,24.86,24.86,0,0,0-34.11,4.7,23.63,23.63,0,0,0-3.57,6.46,8,8,0,1,0,15,5.47,7.84,7.84,0,0,1,1.18-2.13,8.76,8.76,0,0,1,12-1.59A7.91,7.91,0,0,1,63.93,159a7.64,7.64,0,0,1-1.57,5.78,1,1,0,0,0-.08.11L33.59,203.21A8,8,0,0,0,40,216H72a8,8,0,0,0,0-16H56l19.08-25.53A23.47,23.47,0,0,0,79.77,156.72Z");
// check-square (regular)
phosphor!(TASK, "M173.66,98.34a8,8,0,0,1,0,11.32l-56,56a8,8,0,0,1-11.32,0l-24-24a8,8,0,0,1,11.32-11.32L112,148.69l50.34-50.35A8,8,0,0,1,173.66,98.34ZM224,48V208a16,16,0,0,1-16,16H48a16,16,0,0,1-16-16V48A16,16,0,0,1,48,32H208A16,16,0,0,1,224,48ZM208,208V48H48V208H208Z");
// quotes (regular)
phosphor!(QUOTE, "M100,56H40A16,16,0,0,0,24,72v64a16,16,0,0,0,16,16h60v8a32,32,0,0,1-32,32,8,8,0,0,0,0,16,48.05,48.05,0,0,0,48-48V72A16,16,0,0,0,100,56Zm0,80H40V72h60ZM216,56H156a16,16,0,0,0-16,16v64a16,16,0,0,0,16,16h60v8a32,32,0,0,1-32,32,8,8,0,0,0,0,16,48.05,48.05,0,0,0,48-48V72A16,16,0,0,0,216,56Zm0,80H156V72h60Z");
// image (regular)
phosphor!(IMAGE, "M216,40H40A16,16,0,0,0,24,56V200a16,16,0,0,0,16,16H216a16,16,0,0,0,16-16V56A16,16,0,0,0,216,40Zm0,16V158.75l-26.07-26.06a16,16,0,0,0-22.63,0l-20,20-44-44a16,16,0,0,0-22.62,0L40,149.37V56ZM40,172l52-52,80,80H40Zm176,28H194.63l-36-36,20-20L216,181.38V200ZM144,100a12,12,0,1,1,12,12A12,12,0,0,1,144,100Z");
// lock-simple (regular)
phosphor!(LOCK, "M208,80H176V56a48,48,0,0,0-96,0V80H48A16,16,0,0,0,32,96V208a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V96A16,16,0,0,0,208,80ZM96,56a32,32,0,0,1,64,0V80H96ZM208,208H48V96H208V208Z");
// info (regular)
phosphor!(INFO, "M128,24A104,104,0,1,0,232,128,104.11,104.11,0,0,0,128,24Zm0,192a88,88,0,1,1,88-88A88.1,88.1,0,0,1,128,216Zm16-40a8,8,0,0,1-8,8,16,16,0,0,1-16-16V128a8,8,0,0,1,0-16,16,16,0,0,1,16,16v40A8,8,0,0,1,144,176ZM112,84a12,12,0,1,1,12,12A12,12,0,0,1,112,84Z");
// lightbulb (regular)
phosphor!(LIGHT_BULB, "M176,232a8,8,0,0,1-8,8H88a8,8,0,0,1,0-16h80A8,8,0,0,1,176,232Zm40-128a87.55,87.55,0,0,1-33.64,69.21A16.24,16.24,0,0,0,176,186v6a16,16,0,0,1-16,16H96a16,16,0,0,1-16-16v-6a16,16,0,0,0-6.23-12.66A87.59,87.59,0,0,1,40,104.49C39.74,56.83,78.26,17.14,125.88,16A88,88,0,0,1,216,104Zm-16,0a72,72,0,0,0-73.74-72c-39,.92-70.47,33.39-70.26,72.39a71.65,71.65,0,0,0,27.64,56.3A32,32,0,0,1,96,186v6h64v-6a32.15,32.15,0,0,1,12.47-25.35A71.65,71.65,0,0,0,200,104Zm-16.11-9.34a57.6,57.6,0,0,0-46.56-46.55,8,8,0,0,0-2.66,15.78c16.57,2.79,30.63,16.85,33.44,33.45A8,8,0,0,0,176,104a9,9,0,0,0,1.35-.11A8,8,0,0,0,183.89,94.66Z");
// warning-diamond (regular)
phosphor!(IMPORTANT, "M128,72a8,8,0,0,1,8,8v56a8,8,0,0,1-16,0V80A8,8,0,0,1,128,72ZM116,172a12,12,0,1,0,12-12A12,12,0,0,0,116,172Zm124-44a15.85,15.85,0,0,1-4.67,11.28l-96.05,96.06a16,16,0,0,1-22.56,0h0l-96-96.06a16,16,0,0,1,0-22.56l96.05-96.06a16,16,0,0,1,22.56,0l96.05,96.06A15.85,15.85,0,0,1,240,128Zm-16,0L128,32,32,128,128,224h0Z");
// warning (regular)
phosphor!(WARNING, "M236.8,188.09,149.35,36.22h0a24.76,24.76,0,0,0-42.7,0L19.2,188.09a23.51,23.51,0,0,0,0,23.72A24.35,24.35,0,0,0,40.55,224h174.9a24.35,24.35,0,0,0,21.33-12.19A23.51,23.51,0,0,0,236.8,188.09ZM222.93,203.8a8.5,8.5,0,0,1-7.48,4.2H40.55a8.5,8.5,0,0,1-7.48-4.2,7.59,7.59,0,0,1,0-7.72L120.52,44.21a8.75,8.75,0,0,1,15,0l87.45,151.87A7.59,7.59,0,0,1,222.93,203.8ZM120,144V104a8,8,0,0,1,16,0v40a8,8,0,0,1-16,0Zm20,36a12,12,0,1,1-12-12A12,12,0,0,1,140,180Z");
// warning-octagon (regular)
phosphor!(CAUTION, "M120,136V80a8,8,0,0,1,16,0v56a8,8,0,0,1-16,0ZM232,91.55v72.9a15.86,15.86,0,0,1-4.69,11.31l-51.55,51.55A15.86,15.86,0,0,1,164.45,232H91.55a15.86,15.86,0,0,1-11.31-4.69L28.69,175.76A15.86,15.86,0,0,1,24,164.45V91.55a15.86,15.86,0,0,1,4.69-11.31L80.24,28.69A15.86,15.86,0,0,1,91.55,24h72.9a15.86,15.86,0,0,1,11.31,4.69l51.55,51.55A15.86,15.86,0,0,1,232,91.55Zm-16,0L164.45,40H91.55L40,91.55v72.9L91.55,216h72.9L216,164.45ZM128,160a12,12,0,1,0,12,12A12,12,0,0,0,128,160Z");
// calendar-blank (regular)
phosphor!(CALENDAR, "M208,32H184V24a8,8,0,0,0-16,0v8H88V24a8,8,0,0,0-16,0v8H48A16,16,0,0,0,32,48V208a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V48A16,16,0,0,0,208,32ZM72,48v8a8,8,0,0,0,16,0V48h80v8a8,8,0,0,0,16,0V48h24V80H48V48ZM208,208H48V96H208V208Z");
// check (bold)
phosphor!(CHECK, "M232.49,80.49l-128,128a12,12,0,0,1-17,0l-56-56a12,12,0,1,1,17-17L96,183,215.51,63.51a12,12,0,0,1,17,17Z");
// pencil-simple (regular)
phosphor!(PENCIL, "M227.31,73.37,182.63,28.68a16,16,0,0,0-22.63,0L36.69,152A15.86,15.86,0,0,0,32,163.31V208a16,16,0,0,0,16,16H92.69A15.86,15.86,0,0,0,104,219.31L227.31,96a16,16,0,0,0,0-22.63ZM92.69,208H48V163.31l88-88L180.69,120ZM192,108.68,147.31,64l24-24L216,84.68Z");
// pen (regular)
phosphor!(PEN, "M227.32,73.37,182.63,28.69a16,16,0,0,0-22.63,0L36.69,152A15.86,15.86,0,0,0,32,163.31V208a16,16,0,0,0,16,16H92.69A15.86,15.86,0,0,0,104,219.31l83.67-83.66,3.48,13.9-36.8,36.79a8,8,0,0,0,11.31,11.32l40-40a8,8,0,0,0,2.11-7.6l-6.9-27.61L227.32,96A16,16,0,0,0,227.32,73.37ZM48,179.31,76.69,208H48Zm48,25.38L51.31,160,136,75.31,180.69,120Zm96-96L147.32,64l24-24L216,84.69Z");
// arrows-out-simple (regular)
phosphor!(EXPAND, "M216,48V96a8,8,0,0,1-16,0V67.31l-42.34,42.35a8,8,0,0,1-11.32-11.32L188.69,56H160a8,8,0,0,1,0-16h48A8,8,0,0,1,216,48ZM98.34,146.34,56,188.69V160a8,8,0,0,0-16,0v48a8,8,0,0,0,8,8H96a8,8,0,0,0,0-16H67.31l42.35-42.34a8,8,0,0,0-11.32-11.32Z");
// trash (regular)
phosphor!(TRASH, "M216,48H176V40a24,24,0,0,0-24-24H104A24,24,0,0,0,80,40v8H40a8,8,0,0,0,0,16h8V208a16,16,0,0,0,16,16H192a16,16,0,0,0,16-16V64h8a8,8,0,0,0,0-16ZM96,40a8,8,0,0,1,8-8h48a8,8,0,0,1,8,8v8H96Zm96,168H64V64H192ZM112,104v64a8,8,0,0,1-16,0V104a8,8,0,0,1,16,0Zm48,0v64a8,8,0,0,1-16,0V104a8,8,0,0,1,16,0Z");
// file-text (regular)
phosphor!(FILE_TEXT, "M213.66,82.34l-56-56A8,8,0,0,0,152,24H56A16,16,0,0,0,40,40V216a16,16,0,0,0,16,16H200a16,16,0,0,0,16-16V88A8,8,0,0,0,213.66,82.34ZM160,51.31,188.69,80H160ZM200,216H56V40h88V88a8,8,0,0,0,8,8h48V216Zm-32-80a8,8,0,0,1-8,8H96a8,8,0,0,1,0-16h64A8,8,0,0,1,168,136Zm0,32a8,8,0,0,1-8,8H96a8,8,0,0,1,0-16h64A8,8,0,0,1,168,168Z");
// scissors (regular)
phosphor!(SCISSORS, "M157.73,113.13A36,36,0,1,0,136,128a36.26,36.26,0,0,0,2.54-13.28l23.62-16.16,69.37-47.46a8,8,0,0,0-9.06-13.2L147.62,89.1A36,36,0,0,0,60,76a36,36,0,1,0,68.61,15.46L143.91,102,128.61,112.54A36,36,0,1,0,60,180a36,36,0,0,0,70.2-11.24l23.69-16.2,68.58,46.94a8,8,0,0,0,9.06-13.2ZM60,96A20,20,0,1,1,80,76,20,20,0,0,1,60,96Zm0,104a20,20,0,1,1,20-20A20,20,0,0,1,60,200Zm76-72a20,20,0,1,1,20-20A20,20,0,0,1,136,128Z");
// clipboard (regular)
phosphor!(CLIPBOARD, "M200,32H163.74a47.92,47.92,0,0,0-71.48,0H56A16,16,0,0,0,40,48V216a16,16,0,0,0,16,16H200a16,16,0,0,0,16-16V48A16,16,0,0,0,200,32Zm-72,0a32,32,0,0,1,32,32H96A32,32,0,0,1,128,32Zm72,184H56V48H82.75A47.93,47.93,0,0,0,80,64v8a8,8,0,0,0,8,8h80a8,8,0,0,0,8-8V64a47.93,47.93,0,0,0-2.75-16H200Z");
// arrow-clockwise (regular)
phosphor!(REDO, "M240,56v48a8,8,0,0,1-8,8H184a8,8,0,0,1,0-16H211.4L184.81,71.64l-.25-.24a80,80,0,1,0-1.67,114.78,8,8,0,0,1,11,11.63A95.44,95.44,0,0,1,128,224h-1.32A96,96,0,1,1,195.75,60L224,85.8V56a8,8,0,1,1,16,0Z");
// selection-all (regular)
phosphor!(SELECTION_ALL, "M104,40a8,8,0,0,1,8-8h32a8,8,0,0,1,0,16H112A8,8,0,0,1,104,40Zm40,168H112a8,8,0,0,0,0,16h32a8,8,0,0,0,0-16Zm64-176H184a8,8,0,0,0,0,16h24V72a8,8,0,0,0,16,0V48A16,16,0,0,0,208,32Zm8,72a8,8,0,0,0-8,8v32a8,8,0,0,0,16,0V112A8,8,0,0,0,216,104Zm0,72a8,8,0,0,0-8,8v24H184a8,8,0,0,0,0,16h24a16,16,0,0,0,16-16V184A8,8,0,0,0,216,176ZM40,152a8,8,0,0,0,8-8V112a8,8,0,0,0-16,0v32A8,8,0,0,0,40,152Zm32,56H48V184a8,8,0,0,0-16,0v24a16,16,0,0,0,16,16H72a8,8,0,0,0,0-16ZM72,32H48A16,16,0,0,0,32,48V72a8,8,0,0,0,16,0V48H72a8,8,0,0,0,0-16ZM176,80H80v96h96Z");
// file-plus (regular)
phosphor!(FILE_PLUS, "M213.66,82.34l-56-56A8,8,0,0,0,152,24H56A16,16,0,0,0,40,40V216a16,16,0,0,0,16,16H200a16,16,0,0,0,16-16V88A8,8,0,0,0,213.66,82.34ZM160,51.31,188.69,80H160ZM200,216H56V40h88V88a8,8,0,0,0,8,8h48V216Zm-40-64a8,8,0,0,1-8,8H136v16a8,8,0,0,1-16,0V160H104a8,8,0,0,1,0-16h16V128a8,8,0,0,1,16,0v16h16A8,8,0,0,1,160,152Z");
// folder-plus (regular)
phosphor!(FOLDER_PLUS, "M216,72H130.67L102.93,51.2a16.12,16.12,0,0,0-9.6-3.2H40A16,16,0,0,0,24,64V200a16,16,0,0,0,16,16H216.89A15.13,15.13,0,0,0,232,200.89V88A16,16,0,0,0,216,72Zm0,128H40V64H93.33L123.2,86.4A8,8,0,0,0,128,88h88ZM160,144a8,8,0,0,1-8,8H136v16a8,8,0,0,1-16,0V152H104a8,8,0,0,1,0-16h16V120a8,8,0,0,1,16,0v16h16A8,8,0,0,1,160,144Z");
// arrow-right (regular)
phosphor!(ARROW_RIGHT, "M221.66,133.66l-72,72a8,8,0,0,1-11.32-11.32L196.69,136H40a8,8,0,0,1,0-16H196.69L138.34,61.66a8,8,0,0,1,11.32-11.32l72,72A8,8,0,0,1,221.66,133.66Z");
// lock-simple-open (regular)
phosphor!(LOCK_OPEN, "M208,80H96V56a32,32,0,0,1,32-32c15.37,0,29.2,11,32.16,25.59a8,8,0,0,0,15.68-3.18C171.32,24.15,151.2,8,128,8A48.05,48.05,0,0,0,80,56V80H48A16,16,0,0,0,32,96V208a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V96A16,16,0,0,0,208,80Zm0,128H48V96H208V208Z");
// key (regular)
phosphor!(KEY, "M216.57,39.43A80,80,0,0,0,83.91,120.78L28.69,176A15.86,15.86,0,0,0,24,187.31V216a16,16,0,0,0,16,16H72a8,8,0,0,0,8-8V208H96a8,8,0,0,0,8-8V184h16a8,8,0,0,0,5.66-2.34l9.56-9.57A79.73,79.73,0,0,0,160,176h.1A80,80,0,0,0,216.57,39.43ZM224,98.1c-1.09,34.09-29.75,61.86-63.89,61.9H160a63.7,63.7,0,0,1-23.65-4.51,8,8,0,0,0-8.84,1.68L116.69,168H96a8,8,0,0,0-8,8v16H72a8,8,0,0,0-8,8v16H40V187.31l58.83-58.82a8,8,0,0,0,1.68-8.84A63.72,63.72,0,0,1,96,95.92c0-34.14,27.81-62.8,61.9-63.89A64,64,0,0,1,224,98.1ZM192,76a12,12,0,1,1-12-12A12,12,0,0,1,192,76Z");
// push-pin (regular outline, 16-unit stroke on 256×256)
pub static PIN: Icon = Icon {
    name: "PIN",
    view: 256.0,
    body: r#"<path d="M144,40 L216,112 M152,48 L108,92 C92,88 74,92 62,104 L152,194 C164,182 168,164 164,148 L208,104 M107,149 L48,208" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
// arrows-down-up (regular outline, 16-unit stroke on 256×256)
pub static SORT: Icon = Icon {
    name: "SORT",
    view: 256.0,
    body: r#"<path d="M88,48 V208 M56,176 L88,208 L120,176 M168,208 V48 M136,80 L168,48 L200,80" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
// funnel (regular outline, 16-unit stroke on 256×256)
pub static FUNNEL: Icon = Icon {
    name: "FUNNEL",
    view: 256.0,
    body: r#"<path d="M40,48 H216 L152,128 V192 L104,216 V128 Z" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
// clock (regular outline, 16-unit stroke on 256×256)
pub static CLOCK: Icon = Icon {
    name: "CLOCK",
    view: 256.0,
    body: r#"<path d="M216,128 A88,88 0 1,1 40,128 A88,88 0 1,1 216,128 M128,76 V128 L168,148" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
// highlighter (regular outline, 16-unit stroke on 256×256)
pub static HIGHLIGHTER: Icon = Icon {
    name: "HIGHLIGHTER",
    view: 256.0,
    body: r#"<path d="M172,40 L216,84 L116,184 L72,140 Z M72,140 L44,188 L68,212 L116,184 M120,212 H216" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
// text-wrap (regular outline, 16-unit stroke on 256×256)
pub static WRAP: Icon = Icon {
    name: "WRAP",
    view: 256.0,
    body: r#"<path d="M32,64 H224 M32,128 H192 A32,32 0 0,1 192,192 H128 M152,168 L128,192 L152,216 M32,192 H88" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
// table (regular)
phosphor!(TABLE, "M224,48H32a8,8,0,0,0-8,8V192a16,16,0,0,0,16,16H216a16,16,0,0,0,16-16V56A8,8,0,0,0,224,48ZM40,112H80v32H40Zm56,0H216v32H96ZM216,64V96H40V64ZM40,160H80v32H40Zm176,32H96V160H216v32Z");
// graph (regular)
phosphor!(DIAGRAM, "M200,152a31.84,31.84,0,0,0-19.53,6.68l-23.11-18A31.65,31.65,0,0,0,160,128c0-.74,0-1.48-.08-2.21l13.23-4.41A32,32,0,1,0,168,104c0,.74,0,1.48.08,2.21l-13.23,4.41A32,32,0,0,0,128,96a32.59,32.59,0,0,0-5.27.44L115.89,81A32,32,0,1,0,96,88a32.59,32.59,0,0,0,5.27-.44l6.84,15.4a31.92,31.92,0,0,0-8.57,39.64L73.83,165.44a32.06,32.06,0,1,0,10.63,12l25.71-22.84a31.91,31.91,0,0,0,37.36-1.24l23.11,18A31.65,31.65,0,0,0,168,184a32,32,0,1,0,32-32Zm0-64a16,16,0,1,1-16,16A16,16,0,0,1,200,88ZM80,56A16,16,0,1,1,96,72,16,16,0,0,1,80,56ZM56,208a16,16,0,1,1,16-16A16,16,0,0,1,56,208Zm56-80a16,16,0,1,1,16,16A16,16,0,0,1,112,128Zm88,72a16,16,0,1,1,16-16A16,16,0,0,1,200,200Z");

// Unified geometric keycap symbols on 256×256: uniform 20-unit rounded stroke, centered at
// (128, 128) with exact [28..228] outer ink extent on the dominant axis so every keycap symbol
// sits at the exact same distance from its square sides and matches Inter Variable Medium cap ink.
macro_rules! keycap_svg {
    ($name:ident, $d:expr) => {
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 256.0,
            body: concat!(
                r#"<path d=""#,
                $d,
                r#"" fill="none" stroke="currentColor" stroke-width="20" stroke-linecap="round" stroke-linejoin="round"/>"#
            ),
        };
    };
}

// Control ⌃ (x: 38..218, y: 84..172)
keycap_svg!(KEY_CTRL, "M38,172 L128,84 L218,172");
// Command ⌘ (x: 38..218, y: 38..218)
keycap_svg!(KEY_CMD, "M98,158 V68 A30,30 0 1,0 68,98 H188 A30,30 0 1,0 158,68 V188 A30,30 0 1,0 188,158 H68 A30,30 0 1,0 98,188 Z");
// Option / Alt ⌥ (x: 38..218, y: 68..188)
keycap_svg!(KEY_ALT, "M38,68 H92 L164,188 H218 M154,68 H218");
// Shift ⇧ (x: 38..218, y: 38..218)
keycap_svg!(KEY_SHIFT, "M128,38 L218,130 H168 V218 H88 V130 H38 Z");
// Return / Enter ⏎ (x: 38..218, y: 46..210)
keycap_svg!(KEY_ENTER, "M218,46 V156 H38 M92,102 L38,156 L92,210");
// Tab ⇥ (x: 38..218, y: 52..204)
keycap_svg!(KEY_TAB, "M38,128 H170 M118,76 L170,128 L118,180 M218,52 V204");
// Backspace ⌫ (x: 38..218, y: 58..198)
keycap_svg!(KEY_BACKSPACE, "M86,58 H218 V198 H86 L38,128 Z M126,100 L182,156 M182,100 L126,156");
// Forward Delete ⌦ (x: 38..218, y: 58..198)
keycap_svg!(KEY_DELETE, "M170,58 H38 V198 H170 L218,128 Z M74,100 L130,156 M130,100 L74,156");
// Arrow Up ↑ (x: 58..198, y: 38..218)
keycap_svg!(KEY_UP, "M128,218 V38 M58,108 L128,38 L198,108");
// Arrow Down ↓ (x: 58..198, y: 38..218)
keycap_svg!(KEY_DOWN, "M128,38 V218 M58,148 L128,218 L198,148");
// Arrow Left ← (x: 38..218, y: 58..198)
keycap_svg!(KEY_LEFT, "M218,128 H38 M108,58 L38,128 L108,198");
// Arrow Right → (x: 38..218, y: 58..198)
keycap_svg!(KEY_RIGHT, "M38,128 H218 M148,58 L218,128 L148,198");
// Home ↖ (x: 38..218, y: 38..218)
keycap_svg!(KEY_HOME, "M218,218 L38,38 M136,38 H38 V136");
// End ↘ (x: 38..218, y: 38..218)
keycap_svg!(KEY_END, "M38,38 L218,218 M120,218 H218 V120");
// Page Up ⇞ (x: 48..208, y: 38..218)
keycap_svg!(KEY_PGUP, "M48,118 L128,38 L208,118 M48,218 L128,138 L208,218");
// Page Down ⇟ (x: 48..208, y: 38..218)
keycap_svg!(KEY_PGDN, "M48,38 L128,118 L208,38 M48,138 L128,218 L208,138");
// Escape ⎋ (ISO 9995-7, x: 38..218, y: 38..218)
keycap_svg!(KEY_ESC, "M118,75 A74,74 0 1,1 75,118 M144,144 L38,38 M94,38 H38 V94");
// Space ␣ (x: 38..218, y: 98..158)
keycap_svg!(KEY_SPACE, "M38,98 V158 H218 V98");

/// Maps a symbolic keycap token (from `keymap::label_of`) to its centered geometric keycap icon.
pub fn keycap_icon(tok: &str) -> Option<&'static Icon> {
    match tok {
        "⌃" => Some(&KEY_CTRL),
        "⌘" => Some(&KEY_CMD),
        "⌥" => Some(&KEY_ALT),
        "⇧" => Some(&KEY_SHIFT),
        "⏎" | "↵" => Some(&KEY_ENTER),
        "⇥" => Some(&KEY_TAB),
        "⎋" => Some(&KEY_ESC),
        "␣" => Some(&KEY_SPACE),
        "⌫" => Some(&KEY_BACKSPACE),
        "⌦" => Some(&KEY_DELETE),
        "↑" => Some(&KEY_UP),
        "↓" => Some(&KEY_DOWN),
        "←" => Some(&KEY_LEFT),
        "→" => Some(&KEY_RIGHT),
        "↖" => Some(&KEY_HOME),
        "↘" => Some(&KEY_END),
        "⇞" => Some(&KEY_PGUP),
        "⇟" => Some(&KEY_PGDN),
        _ => None,
    }
}

// Layout icons: the root a block, its branches blocks at the ends of the curves that join them,
// drawn to Phosphor's regular weight (14 units of stroke on 256). One per map layout (MAP-089).
pub static LAYOUT_RIGHT: Icon = Icon {
    name: "LAYOUT_RIGHT",
    view: 256.0,
    body: r#"<g fill="currentColor"><rect x="16" y="104" width="56" height="48" rx="12"/><rect x="160" y="32" width="80" height="32" rx="10"/><rect x="160" y="112" width="80" height="32" rx="10"/><rect x="160" y="192" width="80" height="32" rx="10"/></g><path d="M72 128C116 128 116 48 160 48M72 128C116 128 116 128 160 128M72 128C116 128 116 208 160 208" fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round"/>"#,
};
pub static LAYOUT_LEFT: Icon = Icon {
    name: "LAYOUT_LEFT",
    view: 256.0,
    body: r#"<g fill="currentColor"><rect x="184" y="104" width="56" height="48" rx="12"/><rect x="16" y="32" width="80" height="32" rx="10"/><rect x="16" y="112" width="80" height="32" rx="10"/><rect x="16" y="192" width="80" height="32" rx="10"/></g><path d="M184 128C140 128 140 48 96 48M184 128C140 128 140 128 96 128M184 128C140 128 140 208 96 208" fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round"/>"#,
};
pub static LAYOUT_BOTH: Icon = Icon {
    name: "LAYOUT_BOTH",
    view: 256.0,
    body: r#"<g fill="currentColor"><rect x="96" y="104" width="64" height="48" rx="12"/><rect x="176" y="36" width="64" height="32" rx="10"/><rect x="176" y="188" width="64" height="32" rx="10"/><rect x="16" y="36" width="64" height="32" rx="10"/><rect x="16" y="188" width="64" height="32" rx="10"/></g><path d="M160 128C172 128 168 52 176 52M160 128C172 128 168 204 176 204M96 128C84 128 88 52 80 52M96 128C84 128 88 204 80 204" fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round"/>"#,
};
pub static LAYOUT_DOWN: Icon = Icon {
    name: "LAYOUT_DOWN",
    view: 256.0,
    body: r#"<g fill="currentColor"><rect x="88" y="24" width="80" height="48" rx="12"/><rect x="16" y="192" width="64" height="32" rx="10"/><rect x="96" y="192" width="64" height="32" rx="10"/><rect x="176" y="192" width="64" height="32" rx="10"/></g><path d="M128 72C128 132 48 132 48 192M128 72C128 132 128 132 128 192M128 72C128 132 208 132 208 192" fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round"/>"#,
};
pub static LAYOUT_UP: Icon = Icon {
    name: "LAYOUT_UP",
    view: 256.0,
    body: r#"<g fill="currentColor"><rect x="88" y="184" width="80" height="48" rx="12"/><rect x="16" y="32" width="64" height="32" rx="10"/><rect x="96" y="32" width="64" height="32" rx="10"/><rect x="176" y="32" width="64" height="32" rx="10"/></g><path d="M128 184C128 124 48 124 48 64M128 184C128 124 128 124 128 64M128 184C128 124 208 124 208 64" fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round"/>"#,
};

/// The icon for a map layout, which the title bar's button shows for the note's own.
pub fn icon_of(layout: crate::map::Layout) -> &'static Icon {
    use crate::map::Layout;
    match layout {
        Layout::Right => &LAYOUT_RIGHT,
        Layout::Left => &LAYOUT_LEFT,
        Layout::Both => &LAYOUT_BOTH,
        Layout::Down => &LAYOUT_DOWN,
        Layout::Up => &LAYOUT_UP,
    }
}

// Board layout icons: drawn to Phosphor's regular weight (14 units of stroke on 256).
pub static LAYOUT_COLUMNS: Icon = Icon {
    name: "LAYOUT_COLUMNS",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round" stroke-linejoin="round"><rect x="28" y="40" width="52" height="160" rx="12"/><rect x="102" y="40" width="52" height="116" rx="12"/><rect x="176" y="40" width="52" height="176" rx="12"/></g>"#,
};
pub static LAYOUT_DITHER: Icon = Icon {
    name: "LAYOUT_DITHER",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round"><circle cx="128" cy="128" r="96" stroke-dasharray="20 22"/><circle cx="128" cy="128" r="56" stroke-dasharray="16 20"/><path d="M128 32V72M224 128H184M128 224V184M32 128H72"/></g><circle cx="128" cy="128" r="22" fill="currentColor"/>"#,
};
pub static LAYOUT_AMOEBA: Icon = Icon {
    name: "LAYOUT_AMOEBA",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round" stroke-linejoin="round"><path d="M132 34C186 30 226 70 220 124C214 176 178 224 122 220C68 216 30 174 36 122C42 74 78 38 132 34Z"/><path d="M130 74C162 72 184 96 180 128C176 160 156 184 124 180C94 176 74 152 78 122C82 94 98 76 130 74Z" stroke-dasharray="2 22"/></g><circle cx="128" cy="128" r="22" fill="currentColor"/>"#,
};

/// The icon for a board layout, shown in the title bar's Layout button.
pub fn board_icon_of(layout: crate::board::Layout) -> &'static Icon {
    use crate::board::Layout;
    match layout {
        Layout::Columns => &LAYOUT_COLUMNS,
        Layout::Dither => &LAYOUT_DITHER,
        Layout::Amoeba => &LAYOUT_AMOEBA,
    }
}

// Preview layout icons: Default (clean reading column) and Typeset (Onyx book page + right sidenotes).
pub static LAYOUT_PREVIEW_DEFAULT: Icon = Icon {
    name: "LAYOUT_PREVIEW_DEFAULT",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round" stroke-linejoin="round"><rect x="40" y="28" width="176" height="200" rx="16"/><path d="M76 76H156M76 116H180M76 148H180M76 180H140"/></g>"#,
};
pub static LAYOUT_PREVIEW_TYPESET: Icon = Icon {
    name: "LAYOUT_PREVIEW_TYPESET",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="14" stroke-linecap="round" stroke-linejoin="round"><rect x="28" y="28" width="200" height="200" rx="16"/><path d="M72 68H152M58 108H146M58 140H146M58 172H132M174 108H200M174 128H196M174 166H200"/></g>"#,
};

// Canvas toolbar icons (Phosphor-style 256x256 geometric strokes)
pub static CURSOR: Icon = Icon {
    name: "CURSOR",
    view: 256.0,
    body: r#"<path d="M52,40 L108,212 L134,146 L202,120 Z" fill="none" stroke="currentColor" stroke-width="16" stroke-linejoin="round"/>"#,
};
pub static HAND: Icon = Icon {
    name: "HAND",
    view: 256.0,
    body: r#"<path d="M88,124V56a12,12,0,0,1,24,0V116M112,116V44a12,12,0,0,1,24,0V116M136,116V56a12,12,0,0,1,24,0V124M160,124V84a12,12,0,0,1,24,0V152a64,64,0,0,1-128,0V108a12,12,0,0,1,24,0v24" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static STICKY: Icon = Icon {
    name: "STICKY",
    view: 256.0,
    body: r#"<path d="M48,48H208V156L156,208H48ZM156,208V156H208" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static RECTANGLE: Icon = Icon {
    name: "RECTANGLE",
    view: 256.0,
    body: r#"<rect x="36" y="56" width="184" height="144" rx="16" fill="none" stroke="currentColor" stroke-width="16"/>"#,
};
pub static CIRCLE: Icon = Icon {
    name: "CIRCLE",
    view: 256.0,
    body: r#"<circle cx="128" cy="128" r="88" fill="none" stroke="currentColor" stroke-width="16"/>"#,
};
pub static DIAMOND: Icon = Icon {
    name: "DIAMOND",
    view: 256.0,
    body: r#"<path d="M128,32 L224,128 L128,224 L32,128 Z" fill="none" stroke="currentColor" stroke-width="16" stroke-linejoin="round"/>"#,
};
pub static LINE_SEGMENT: Icon = Icon {
    name: "LINE_SEGMENT",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round"><circle cx="64" cy="192" r="20"/><circle cx="192" cy="64" r="20"/><path d="M78,178 L178,78"/></g>"#,
};
pub static SCRIBBLE: Icon = Icon {
    name: "SCRIBBLE",
    view: 256.0,
    body: r#"<path d="M40,180 C68,68 112,68 120,136 C128,204 168,200 184,116 C194,68 212,96 220,148" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round"/>"#,
};
pub static PLAY: Icon = Icon {
    name: "PLAY",
    view: 256.0,
    body: r#"<path d="M76,48 L208,128 L76,208 Z" fill="currentColor" stroke="currentColor" stroke-width="12" stroke-linejoin="round"/>"#,
};
// Canvas minimap / overview toggle (viewport frame with bottom-left minimap card)
pub static MINIMAP: Icon = Icon {
    name: "MINIMAP",
    view: 256.0,
    body: r#"<rect x="28" y="44" width="200" height="168" rx="16" fill="none" stroke="currentColor" stroke-width="16"/><rect x="56" y="132" width="68" height="52" rx="8" fill="currentColor"/>"#,
};

// Excalidraw-style vertical formatting & layer icons (256x256 geometric strokes)
pub static STROKE_THIN: Icon = Icon {
    name: "STROKE_THIN",
    view: 256.0,
    body: r#"<path d="M44,128 H212" fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round"/>"#,
};
pub static STROKE_BOLD: Icon = Icon {
    name: "STROKE_BOLD",
    view: 256.0,
    body: r#"<path d="M44,128 H212" fill="none" stroke="currentColor" stroke-width="30" stroke-linecap="round"/>"#,
};
pub static STROKE_EXTRA: Icon = Icon {
    name: "STROKE_EXTRA",
    view: 256.0,
    body: r#"<path d="M44,128 H212" fill="none" stroke="currentColor" stroke-width="46" stroke-linecap="round"/>"#,
};
pub static FONT_SERIF: Icon = Icon {
    name: "FONT_SERIF",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M64,200 L128,48 L192,200"/><path d="M84,152 H172"/><path d="M44,200 H88M168,200 H212M110,48 H146"/></g>"#,
};
pub static FRAME_OFF: Icon = Icon {
    name: "FRAME_OFF",
    view: 256.0,
    body: r#"<rect x="44" y="56" width="168" height="144" rx="20" fill="none" stroke="currentColor" stroke-width="16" stroke-dasharray="28 24" stroke-linecap="round"/>"#,
};
pub static FRAME_ON: Icon = Icon {
    name: "FRAME_ON",
    view: 256.0,
    body: r#"<rect x="44" y="56" width="168" height="144" rx="20" fill="none" stroke="currentColor" stroke-width="16"/>"#,
};
pub static LAYERS: Icon = Icon {
    name: "LAYERS",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M32,96 L128,44 L224,96 L128,148 Z"/><path d="M32,140 L128,192 L224,140"/><path d="M32,180 L128,232 L224,180"/></g>"#,
};
pub static LAYER_BACK: Icon = Icon {
    name: "LAYER_BACK",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M128,40 V176"/><path d="M76,128 L128,176 L180,128"/><path d="M56,216 H200"/></g>"#,
};
pub static LAYER_BACKWARD: Icon = Icon {
    name: "LAYER_BACKWARD",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M128,48 V204"/><path d="M76,152 L128,204 L180,152"/></g>"#,
};
pub static LAYER_FORWARD: Icon = Icon {
    name: "LAYER_FORWARD",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M128,208 V52"/><path d="M76,104 L128,52 L180,104"/></g>"#,
};
pub static LAYER_FRONT: Icon = Icon {
    name: "LAYER_FRONT",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M56,40 H200"/><path d="M128,216 V80"/><path d="M76,128 L128,80 L180,128"/></g>"#,
};
// Excalidraw Fill style icons (Hachure, Cross-hatch, Solid)
pub static FILL_HACHURE: Icon = Icon {
    name: "FILL_HACHURE",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><rect x="40" y="40" width="176" height="176" rx="20"/><path d="M48,112 L112,48 M48,176 L176,48 M80,208 L208,80 M144,208 L208,144"/></g>"#,
};
pub static FILL_CROSSHATCH: Icon = Icon {
    name: "FILL_CROSSHATCH",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><rect x="40" y="40" width="176" height="176" rx="20"/><path d="M48,120 L120,48 M48,200 L200,48 M136,208 L208,136 M136,48 L208,120 M56,48 L208,200 M48,136 L120,208"/></g>"#,
};
pub static FILL_SOLID: Icon = Icon {
    name: "FILL_SOLID",
    view: 256.0,
    body: r#"<rect x="40" y="40" width="176" height="176" rx="24" fill="currentColor"/>"#,
};
// Excalidraw Stroke style icons (Dashed, Dotted; Solid reuses STROKE_THIN)
pub static STROKE_DASHED: Icon = Icon {
    name: "STROKE_DASHED",
    view: 256.0,
    body: r#"<path d="M36,128 H84 M104,128 H152 M172,128 H220" fill="none" stroke="currentColor" stroke-width="22" stroke-linecap="round"/>"#,
};
pub static STROKE_DOTTED: Icon = Icon {
    name: "STROKE_DOTTED",
    view: 256.0,
    body: r#"<g fill="currentColor"><circle cx="48" cy="128" r="14"/><circle cx="101" cy="128" r="14"/><circle cx="155" cy="128" r="14"/><circle cx="208" cy="128" r="14"/></g>"#,
};
// Excalidraw Sloppiness icons (Architect, Artist, Cartoonist)
pub static ROUGH_ARCHITECT: Icon = Icon {
    name: "ROUGH_ARCHITECT",
    view: 256.0,
    body: r#"<path d="M40,168 L108,88 L156,164 L216,88" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static ROUGH_ARTIST: Icon = Icon {
    name: "ROUGH_ARTIST",
    view: 256.0,
    body: r#"<path d="M36,152 C72,72 112,72 128,128 C144,184 184,184 220,104" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>"#,
};
pub static ROUGH_CARTOONIST: Icon = Icon {
    name: "ROUGH_CARTOONIST",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round"><path d="M36,156 C64,68 112,68 128,128 C144,188 188,184 220,96"/><path d="M40,174 C76,92 120,88 134,142 C152,196 196,178 222,116"/></g>"#,
};
// Excalidraw Edges icons (Sharp, Round)
pub static EDGE_SHARP: Icon = Icon {
    name: "EDGE_SHARP",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M48,144 V48 H144"/><path d="M180,48 H208 V208 H48 V180" stroke-dasharray="16 24"/></g>"#,
};
pub static EDGE_ROUND: Icon = Icon {
    name: "EDGE_ROUND",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M48,144 V96 A48,48 0 0,1 96,48 H144"/><path d="M180,48 H192 A16,16 0 0,1 208,64 V192 A16,16 0 0,1 192,208 H64 A16,16 0 0,1 48,192 V180" stroke-dasharray="16 24"/></g>"#,
};
// Excalidraw Text align icons (Left, Center, Right)
pub static ALIGN_LEFT: Icon = Icon {
    name: "ALIGN_LEFT",
    view: 256.0,
    body: r#"<path d="M40,64 H216 M40,112 H164 M40,160 H200 M40,208 H140" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>"#,
};
pub static ALIGN_CENTER: Icon = Icon {
    name: "ALIGN_CENTER",
    view: 256.0,
    body: r#"<path d="M40,64 H216 M68,112 H188 M48,160 H208 M80,208 H176" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>"#,
};
pub static ALIGN_RIGHT: Icon = Icon {
    name: "ALIGN_RIGHT",
    view: 256.0,
    body: r#"<path d="M40,64 H216 M92,112 H216 M56,160 H216 M116,208 H216" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>"#,
};
// Excalidraw Arrow type & Arrowhead icons
pub static ARROW_SHARP: Icon = Icon {
    name: "ARROW_SHARP",
    view: 256.0,
    body: r#"<path d="M44,188 L208,68 M152,64 L208,68 L194,122" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static ARROW_CURVED: Icon = Icon {
    name: "ARROW_CURVED",
    view: 256.0,
    body: r#"<path d="M44,188 C68,84 136,76 208,76 M162,46 L208,76 L166,112" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static ARROW_ELBOW: Icon = Icon {
    name: "ARROW_ELBOW",
    view: 256.0,
    body: r#"<path d="M44,184 H128 V76 H208 M168,44 L208,76 L168,108" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static HEAD_NONE: Icon = Icon {
    name: "HEAD_NONE",
    view: 256.0,
    body: r#"<path d="M44,128 H212" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>"#,
};
pub static HEAD_ARROW: Icon = Icon {
    name: "HEAD_ARROW",
    view: 256.0,
    body: r#"<path d="M44,128 H208 M152,80 L208,128 L152,176" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub static HEAD_DOT: Icon = Icon {
    name: "HEAD_DOT",
    view: 256.0,
    body: r#"<path d="M44,128 H172" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/><circle cx="192" cy="128" r="24" fill="currentColor"/>"#,
};
pub static HEAD_BAR: Icon = Icon {
    name: "HEAD_BAR",
    view: 256.0,
    body: r#"<path d="M44,128 H196 M196,72 V184" fill="none" stroke="currentColor" stroke-width="18" stroke-linecap="round"/>"#,
};
// sliders-horizontal (regular — Excalidraw compact style properties icon)
pub static SLIDERS: Icon = Icon {
    name: "SLIDERS",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round"><path d="M40,72 H120 M168,72 H216"/><circle cx="144" cy="72" r="20"/><path d="M40,128 H76 M124,128 H216"/><circle cx="100" cy="128" r="20"/><path d="M40,184 H152 M200,184 H216"/><circle cx="176" cy="184" r="20"/></g>"#,
};
// polyline / multi-point line tool (Excalidraw Line / Multiline)
pub static POLYLINE: Icon = Icon {
    name: "POLYLINE",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M52,188 L108,84 L164,152 L208,68"/><circle cx="52" cy="188" r="14" fill="currentColor"/><circle cx="108" cy="84" r="14" fill="currentColor"/><circle cx="164" cy="152" r="14" fill="currentColor"/><circle cx="208" cy="68" r="14" fill="currentColor"/></g>"#,
};
// draw-to-shape (Excalidraw autoshape: geometric shape with 4-point sparkle)
pub static DRAW_TO_SHAPE: Icon = Icon {
    name: "DRAW_TO_SHAPE",
    view: 256.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="16" stroke-linecap="round" stroke-linejoin="round"><path d="M44,120 V196 A16,16 0 0,0 60,212 H152 A16,16 0 0,0 168,196 V140"/><path d="M44,120 A16,16 0 0,1 60,104 H104"/><path d="M180,36 L190,68 L222,78 L190,88 L180,120 L170,88 L138,78 L170,68 Z" fill="currentColor" stroke-width="10"/></g>"#,
};

/// The icon for a preview layout, shown in the title bar's Layout button.
pub fn preview_icon_of(layout: crate::front_matter::PreviewLayout) -> &'static Icon {
    use crate::front_matter::PreviewLayout;
    match layout {
        PreviewLayout::Default => &LAYOUT_PREVIEW_DEFAULT,
        PreviewLayout::Typeset => &LAYOUT_PREVIEW_TYPESET,
    }
}

/// The icon for a sidebar note sort order, shared by the sort trigger and sort menu.
pub fn note_sort_icon_of(sort: crate::sidebar::NoteSort) -> &'static Icon {
    use crate::sidebar::NoteSort;
    match sort {
        NoteSort::Name => &SORT,
        NoteSort::Modified => &CLOCK,
        NoteSort::Created => &CALENDAR,
    }
}
