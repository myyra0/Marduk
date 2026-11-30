//! Morrowind installation layout for the OpenMW config route.
//!
//! `Morrowind.exe` admits a manual root as an inert marker; it is not a launch
//! target. OpenMW reads mods and plugins through its own config projection.

use marduk_core::root_identity::{GameLayout, MarkerGroup, MarkerRoot};

/// Compatibility helper for callers that bind a Morrowind root directly.
pub const LAYOUT: GameLayout = GameLayout::nested(
    "Data Files",
    &[MarkerGroup {
        root: MarkerRoot::Install,
        any_of: &["Morrowind.exe"],
    }],
);
