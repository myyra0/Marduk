//! Pure rules for local game tools.
//!
//! Each module names one tool family's reviewed arguments, working directory
//! and output name. It performs no filesystem access and starts no process; the
//! workspace binds the reviewed paths, and the platform adapter runs the exact
//! resulting command.

pub mod skse64;
pub mod xedit;
