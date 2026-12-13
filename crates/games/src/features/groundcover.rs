//! Profile groundcover selection adapter.
//!
//! The workspace routes an OpenMW content-list capability here without naming
//! the title family. The rules stay in [`crate::features::openmw`].

pub use crate::features::openmw::{GroundcoverError, classify, parse_selection, render_selection};

pub fn is_classifiable(name: &str) -> bool {
    use crate::features::openmw::{VANILLA_MASTERS, is_eligible};
    is_eligible(name)
        && !VANILLA_MASTERS
            .iter()
            .any(|master| name.eq_ignore_ascii_case(master))
}
