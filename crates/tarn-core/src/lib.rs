//! UI-free core logic for Tarn.
//!
//! Zero UI, GPU, or windowing dependencies (`rune`, `winit`, `wgpu` stay in `desktop/`).
//! Powers the desktop app, CLI/MCP tools, deterministic fuzzing, and future UniFFI bindings.

pub mod blocks;
pub mod board;
pub mod board_radial;
pub mod canvas;
pub mod disk_sync;
pub mod format;
pub mod front_matter;
pub mod lock;
pub mod map;
pub mod map_fold;
pub mod map_geom;
pub mod md;
pub mod sync;
pub mod vault;
pub mod writer;
