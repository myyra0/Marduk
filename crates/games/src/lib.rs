//! Game handlers.

pub mod behaviour;
pub mod definitions;
pub mod features;
pub mod morrowind_openmw;
pub mod saves;
pub mod skyrim_se;
pub mod title;
pub mod titles;
pub mod tools;

pub use definitions::{
    CURRENT_DEFINITION_REVISION, DefinitionCandidate, DefinitionError, DefinitionRegistry,
    DefinitionRevision, DefinitionRole, DefinitionSource, GameDefinitionDocument, GameKey,
    InstallationIdentity, LoadedDefinition, StoreId, StoreKind, TargetRoute,
    cached_title_from_document, load_definition, title_from_document,
};
pub use features::openmw;
pub use features::openmw::{
    ConfigPlan, ConfigRenderError, GroundcoverSelection, ManagedCounts as ConfigCounts,
};
pub use title::BethesdaPlugin;
pub use title::{
    ArchiveCapability, ConfigFileSpec, ConfigFormat, ConfigSpec, ContentListSpec, DeployCapability,
    ExternalProgramSpec, GameTarget, InstallerKind, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec, Title, ToolKind,
};
pub use titles::bundled_definition_digest;

/// The game a path-based setup binds until a client can choose one.
pub const DEFAULT_GAME_KEY: &str = titles::DEFAULT_GAME_KEY;
