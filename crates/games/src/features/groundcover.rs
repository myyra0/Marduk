//! Profile groundcover selection adapter.
//!
//! The workspace routes an OpenMW content-list capability here without naming
//! the title family. The rules stay in [`crate::features::openmw`].

pub use crate::features::openmw::{GroundcoverError, classify, parse_selection, render_selection};
