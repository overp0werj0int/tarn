//! Desktop sync wrapper: re-exports the UI-free sync engine from `tarn_core::sync` and wires
//! desktop `store::dirs()` plus the `App`-coupled `sync::app` controller.

pub mod app;

use std::path::Path;

pub use tarn_core::sync::*;

/// One sync of the folder at `root`, persisting the last-sync base record in Tarn's config dir.
pub fn run(r: &Remote, root: &Path, device: &str) -> Result<Outcome, String> {
    let cfg = crate::store::dirs().map(|d| d.config().to_path_buf());
    tarn_core::sync::run_in(r, root, device, cfg.as_deref())
}

#[cfg(test)]
mod tests;
