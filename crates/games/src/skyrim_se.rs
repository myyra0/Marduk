//! Skyrim Special Edition layout.
//!
//! The marker witness is only an inert regular-file check; it does not open or
//! validate a game binary and grants no write authority.

use marduk_core::root_identity::{GameLayout, MarkerGroup, MarkerRoot};

pub use crate::features::layout::*;
pub use crate::features::plugins_txt::*;

/// Compatibility helper for callers that bind a Skyrim SE root directly.
pub const LAYOUT: GameLayout = GameLayout::nested(
    "Data",
    &[MarkerGroup {
        root: MarkerRoot::Install,
        any_of: &["SkyrimSELauncher.exe", "SkyrimSE.exe"],
    }],
);
