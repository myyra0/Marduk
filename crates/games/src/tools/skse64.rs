//! SKSE64 artifact map for Skyrim Special Edition.
//!
//! One declared release names every regular file a supplied artifact must
//! contain and the role-relative destination each file occupies. The workspace
//! observes the supplied directory, refuses any other set and publishes only
//! these entries. The release's runtime build is part of the declaration, so a
//! same-version artifact for another store is a different set rather than a
//! substitute.
//!
//! This module performs no filesystem access and starts no process.

use marduk_core::targets::RootRole;

/// The exact local wizard token a reviewed request names.
pub const WIZARD: &str = "skse64";

/// The only detected title this wizard is reviewed for.
pub const GAME: &str = "skyrim_se";

/// One supplied file and the reviewed destination it occupies.
pub struct Entry {
    /// Artifact-root-relative regular file the supplied directory must contain.
    pub source: &'static str,
    /// The root role the target lives under.
    pub role: RootRole,
    /// Role-relative destination spelling.
    pub target: &'static str,
}

/// One reviewed release. `runtime` is the game build the release is pinned to;
/// `distribution` distinguishes builds whose file names are otherwise equal.
pub struct Release {
    pub version: &'static str,
    pub distribution: &'static str,
    pub runtime: &'static str,
    pub entries: &'static [Entry],
}

const STEAM_2_2_6: [Entry; 4] = [
    Entry {
        source: "skse64_loader.exe",
        role: RootRole::GameRoot,
        target: "skse64_loader.exe",
    },
    Entry {
        source: "skse64_1_6_1170.dll",
        role: RootRole::GameRoot,
        target: "skse64_1_6_1170.dll",
    },
    Entry {
        source: "skse64_readme.txt",
        role: RootRole::GameRoot,
        target: "skse64_readme.txt",
    },
    Entry {
        source: "skse64_whatsnew.txt",
        role: RootRole::GameRoot,
        target: "skse64_whatsnew.txt",
    },
];

const GOG_2_2_6: [Entry; 4] = [
    Entry {
        source: "skse64_loader.exe",
        role: RootRole::GameRoot,
        target: "skse64_loader.exe",
    },
    Entry {
        source: "skse64_1_6_1179.dll",
        role: RootRole::GameRoot,
        target: "skse64_1_6_1179.dll",
    },
    Entry {
        source: "skse64_readme.txt",
        role: RootRole::GameRoot,
        target: "skse64_readme.txt",
    },
    Entry {
        source: "skse64_whatsnew.txt",
        role: RootRole::GameRoot,
        target: "skse64_whatsnew.txt",
    },
];

/// Every release this wizard admits. A version or distribution not listed is
/// not inferred from another release or from the supplied file names.
pub static RELEASES: [Release; 2] = [
    Release {
        version: "2.2.6",
        distribution: "steam",
        runtime: "1.6.1170",
        entries: &STEAM_2_2_6,
    },
    Release {
        version: "2.2.6",
        distribution: "gog",
        runtime: "1.6.1179",
        entries: &GOG_2_2_6,
    },
];

/// The exact declared release for a supplied version and distribution.
pub fn release(version: &str, distribution: &str) -> Option<&'static Release> {
    RELEASES
        .iter()
        .find(|release| release.version == version && release.distribution == distribution)
}
