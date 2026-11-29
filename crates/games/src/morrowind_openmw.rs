//! Morrowind installation layout for the OpenMW config route.
//!
//! `Morrowind.exe` admits a manual root as an inert marker; it is not a launch
//! target. OpenMW reads mods and plugins through its own config projection.

use marduk_core::root_identity::GameLayout;

pub const LAYOUT: GameLayout = GameLayout {
    data: "Data Files",
    markers: &["Morrowind.exe"],
};
