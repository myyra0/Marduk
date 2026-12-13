//! SQLite-backed catalog for registrations, selections, import receipts and
//! publication results.
//!
//! Current profile state lives in `profiles/<id>/{profile.toml,modlist.toml}`
//! and payload lives directly in `mods/<id>/`. This catalog registers the
//! stable identities, owns the import protocol and records immutable evidence;
//! it never mirrors editable membership, order, names or enabled bits.

use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::fs;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

#[cfg(test)]
use std::fs::OpenOptions;
#[cfg(test)]
use std::io::Write as _;

#[cfg(test)]
use marduk_archive::{admit_archive_file, M1_ZIP_LIMITS};
use marduk_core::ids::{InstalledRevisionId, MemberId, ModId, ProfileId, ProfileRevision};
#[cfg(test)]
use marduk_core::import::ArchiveError;
#[cfg(test)]
use marduk_core::import::OutputSelection;
use marduk_core::import::{
    BeginImport, ImportError, ImportId, ImportMapping, ImportTarget, NamedProfile, PreparedImport,
    ProfileEditError, SelectiveMapping,
};
use marduk_core::import::{ImportAllocation, PayloadFile, StageEvidence};
use marduk_core::profiles::{ProfileMember, ProfileSnapshot};
use marduk_core::resolve::ResolvedInputs;
#[cfg(test)]
use marduk_core::root_identity::NativeIdentity;
use marduk_core::root_identity::RootIdentity;
use marduk_core::targets::RelativePath;
use marduk_core::targets::{RootRole, TargetFile};
use marduk_platform::library_stage::NativeStage;
use marduk_platform::{GateError, WriterGate, WriterGuard};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};

use crate::mod_folders::{ModFolderError, ModInventory, MODS_DIR};
use crate::profile_files::{
    read_modlist, read_profile, revision_token, validate_name, write_modlist, write_profile,
    Document, ModlistDocument, ProfileDocument, ProfileFileError, Row, StagedProfileDir,
    GROUP_FILE, LOADORDER_FILE, MODLIST_FILE, PENDING_TRANSFER_FILE, PROFILES_DIR, PROFILE_FILE,
};
use crate::profile_groups::{
    reviewed_scope, GroupMemberKeyRecord, GroupRecord, MoveMethod, PendingTransfer,
    ProfileTransferKind, ProfileTransferPlan, ProfileTransferRequest, TransferApply,
    TransferBoundary,
};

#[cfg(test)]
mod boundary_tests;
#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod extra_contract_tests;
#[cfg(test)]
mod manifest_tests;
#[cfg(test)]
mod stage_tests;

const REVISIONS_DIR: &str = "revisions";
const PAYLOAD_DIR: &str = "payload";
pub const FILE_RULES_FILE: &str = ".file-rules.json";
#[cfg(test)]
const ARCHIVE_FILE: &str = "archive";

/// Typed result of [`Catalog::reconcile`], shaped for display rather than for
/// control flow. `prepared` keeps the historical meaning: the prepared imports
/// whose private stage still matched its recorded evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Prepared imports re-observed intact and still pending publication.
    pub prepared: Vec<ImportId>,
    /// Imports whose abandoned private snapshot was reclaimed by this call.
    pub reclaimed: Vec<ImportId>,
    /// Imports left in place because the catalog could not prove them.
    pub quarantined: Vec<QuarantinedImport>,
}

impl ReconcileReport {
    /// Whether no intact prepared import was retained. Matches the value the
    /// pre-report API returned as a bare vector.
    pub fn is_empty(&self) -> bool {
        self.prepared.is_empty()
    }

    fn quarantine(&mut self, id: ImportId, reason: QuarantineReason) {
        self.quarantined.push(QuarantinedImport { id, reason });
    }
}

/// One import left untouched by reconciliation, with the reason it was not
/// reclaimed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuarantinedImport {
    pub id: ImportId,
    pub reason: QuarantineReason,
}

/// Why reconciliation refused to reclaim an abandoned import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuarantineReason {
    /// The row records no owner receipt and the stage is not provably empty.
    OwnershipMissing,
    /// Recorded ownership or staged shape no longer matches the bytes present.
    StageChanged,
    /// This volume has no qualified private stage adapter.
    StageUnavailable,
    /// The import is already referenced by a published revision.
    Published,
}

impl QuarantineReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OwnershipMissing => "ownership_missing",
            Self::StageChanged => "stage_changed",
            Self::StageUnavailable => "stage_unavailable",
            Self::Published => "published",
        }
    }
}

impl PartialEq<Vec<ImportId>> for ReconcileReport {
    fn eq(&self, other: &Vec<ImportId>) -> bool {
        self.prepared == *other
    }
}

impl<const N: usize> PartialEq<[ImportId; N]> for ReconcileReport {
    fn eq(&self, other: &[ImportId; N]) -> bool {
        self.prepared.as_slice() == other.as_slice()
    }
}

pub struct Catalog {
    root: PathBuf,
    id: [u8; 16],
    /// Pins the verified app-owned directory for this catalog's lifetime.
    root_handle: File,
    /// Pins the catalog leaf so a later reopen cannot substitute it.
    _catalog: marduk_platform::PrivateFile,
    connection: Connection,
    gate: WriterGate,
    stage: StageAdapter,
}

impl Catalog {
    /// Open the local catalog, creating its root, `profiles/` and `mods/`
    /// directories.
    ///
    /// Configuration and migration run under the library writer gate. PRAGMAs
    /// are read back from the live connection and a mismatch is an error.
    pub fn open(root: &Path) -> Result<Self, ImportError> {
        // Prove the app-owned root before creating anything beneath it. The
        // handle refuses a final symlink/junction, so a redirect cannot turn a
        // later `profiles/`, `mods/`, lock or SQLite write into a game-tree write.
        let root_handle =
            marduk_platform::open_private_directory(root).map_err(|_| ImportError::Storage)?;

        let gate =
            WriterGate::open_at(&root_handle, crate::schema::LOCK_FILE).map_err(gate_error)?;
        let _guard = gate.try_lock().map_err(gate_error)?;

        let catalog =
            marduk_platform::open_or_create_private_file(&root_handle, crate::schema::CATALOG_FILE)
                .map_err(|_| ImportError::Storage)?;
        let catalog_path = catalog
            .path(&root_handle)
            .map_err(|_| ImportError::Storage)?;
        // The pathname starts at the pinned directory descriptor, so our own
        // opens follow no substituted ancestor. SQLite resolves the leaf and
        // sidecars itself; the substitution residual is owned by
        // `docs/contracts/m1-recovery.md` (catalog file containment).
        let mut connection = Connection::open_with_flags(&catalog_path, OpenFlags::default())
            .map_err(storage_error)?;
        crate::schema::verify_pinned(root, &root_handle, &catalog)
            .map_err(|_| ImportError::Storage)?;
        // A previous layout is refused here, before any directory is created or
        // the connection is configured. The refused tree keeps its bytes.
        let id = crate::schema::prepare(&mut connection).map_err(|error| match error {
            crate::schema::SchemaError::UnsupportedLayout => ImportError::UnsupportedCatalog,
            crate::schema::SchemaError::Failed => ImportError::Storage,
        })?;
        crate::schema::verify_pinned(root, &root_handle, &catalog)
            .map_err(|_| ImportError::Storage)?;

        // Private staging, editable profile documents and direct mod folders are
        // app-owned siblings under the same pinned root.
        for directory in [REVISIONS_DIR, PROFILES_DIR, MODS_DIR] {
            marduk_platform::open_private_child_directory(&root_handle, directory)
                .map_err(|_| ImportError::Storage)?;
        }

        Ok(Self {
            root: root.to_path_buf(),
            id,
            root_handle,
            _catalog: catalog,
            connection,
            gate,
            stage: Self::select_stage(marduk_platform::library_volume_qualified(root), root),
        })
    }

    /// Connect native staging only where the availability record
    /// (`marduk_core::qualification`) proves the catalog layer. A qualified
    /// volume whose private boundary will not bind stays refused; the bind is
    /// the final gate, never a downgrade to a weaker write.
    fn select_stage(qualified: bool, root: &Path) -> StageAdapter {
        if !qualified {
            return StageAdapter::Unavailable(UnavailableStage);
        }
        match NativeStage::open(root) {
            Ok(stage) => StageAdapter::Native(stage),
            Err(_) => StageAdapter::Unavailable(UnavailableStage),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn id(&self) -> [u8; 16] {
        self.id
    }

    /// Whether this catalog can write a private staged payload at all.
    pub fn stage_available(&self) -> bool {
        self.stage.available()
    }

    /// The profile snapshot and display names from the editable documents.
    pub fn named_profile(&mut self, profile: ProfileId) -> Result<NamedProfile, ImportError> {
        let registration = self.registration(profile.get())?;
        let directory = self.profile_directory(&registration)?;
        let (_, modlist, _, digest) =
            crate::profile_files::read_members(&directory).map_err(profile_error)?;
        Ok(named_profile(
            profile,
            ProfileRevision::from_bytes(revision_token(profile.get(), &digest)),
            &modlist,
        ))
    }

    pub fn snapshot(&mut self, profile: ProfileId) -> Result<ProfileSnapshot, ImportError> {
        Ok(self.named_profile(profile)?.snapshot)
    }

    /// Registered profiles of one installation, ascending ID, hidden included.
    pub fn profile_headers(
        &mut self,
        installation_id: u64,
    ) -> Result<Vec<ProfileHeaderRecord>, ImportError> {
        let mut headers = Vec::new();
        for registration in self.registrations(installation_id)? {
            let directory = self.profile_directory(&registration)?;
            let document = read_profile(&directory).map_err(profile_error)?;
            headers.push(header_record(&registration, &document));
        }
        Ok(headers)
    }

    pub fn profile_view(&mut self, profile_id: u64) -> Result<ProfileViewRecord, ImportError> {
        let registration = self.registration(profile_id)?;
        let directory = self.profile_directory(&registration)?;
        let profile = read_profile(&directory).map_err(profile_error)?;
        let modlist = read_modlist(&directory).map_err(profile_error)?;
        Ok(view_record(&registration, &profile, &modlist))
    }

    /// Create an empty profile directory with the supplied opaque INIs and
    /// register it. The installation's first profile is its Default and becomes
    /// the selection.
    pub fn create_profile(
        &mut self,
        installation_id: u64,
        name: &str,
        inis: &[(String, Vec<u8>)],
    ) -> Result<ProfileViewRecord, ImportError> {
        validate_name(name).map_err(|_| ImportError::InvalidName)?;
        let _guard = self.lock()?;
        let default = self.installations_without_profile(installation_id)?;
        let id = allocate(&mut self.connection, "profile", 0)?;

        let staged =
            StagedProfileDir::new(&self.root, &self.root_handle, id).map_err(profile_error)?;
        let document = ProfileDocument {
            name: name.trim().to_owned(),
            hidden: false,
            locked: false,
        };
        staged
            .write(
                PROFILE_FILE,
                &crate::profile_files::render_profile(&document),
            )
            .map_err(profile_error)?;
        staged
            .write(
                MODLIST_FILE,
                &crate::profile_files::render_modlist(&ModlistDocument::default()),
            )
            .map_err(profile_error)?;
        staged.write(LOADORDER_FILE, b"").map_err(profile_error)?;
        for (ini, bytes) in inis {
            staged.write(ini, bytes).map_err(profile_error)?;
        }
        let directory = staged.publish(id).map_err(profile_error)?;
        let identity =
            crate::profile_files::directory_identity(&directory).map_err(profile_error)?;

        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        transaction
            .execute(
                "INSERT INTO profiles (id, installation_id, directory_identity, is_default, removed) \
                 VALUES (?1, ?2, ?3, ?4, 0)",
                params![sql_id(id)?, sql_id(installation_id)?, identity, i64::from(default)],
            )
            .map_err(storage_error)?;
        if default {
            transaction
                .execute(
                    "INSERT INTO profile_selections (installation_id, profile_id) VALUES (?1, ?2)",
                    params![sql_id(installation_id)?, sql_id(id)?],
                )
                .map_err(storage_error)?;
        }
        transaction.commit().map_err(storage_error)?;
        self.profile_view(id)
    }

    /// Create a new profile from an existing one: fresh row IDs, the same mod
    /// IDs, order and metadata, and the source's own INI bytes.
    pub fn copy_profile(
        &mut self,
        source_id: u64,
        name: &str,
    ) -> Result<ProfileViewRecord, ImportError> {
        validate_name(name).map_err(|_| ImportError::InvalidName)?;
        let _guard = self.lock()?;
        let source = self.registration(source_id)?;
        let source_directory = self.profile_directory(&source)?;
        if file_edit_batch_pending(&self.connection, source_id)?
            && crate::profile_files::read_group(&source_directory)
                .map_err(profile_error)?
                .is_some()
        {
            return Err(ImportError::StalePlan);
        }
        let _source_profile = read_profile(&source_directory)
            .map_err(profile_error)?
            .value;
        let source_modlist = read_modlist(&source_directory)
            .map_err(profile_error)?
            .value;

        let id = allocate(&mut self.connection, "profile", 0)?;
        let mut floor = 0;
        for row in &source_modlist.rows {
            floor = floor.max(row.member_id());
        }
        let mut rows = Vec::with_capacity(source_modlist.rows.len());
        for row in source_modlist.rows {
            let member_id = allocate(&mut self.connection, "member", floor)?;
            floor = floor.max(member_id);
            rows.push(match row {
                Row::Mod {
                    mod_id,
                    name,
                    enabled,
                    notes,
                    url,
                    properties,
                    ..
                } => Row::Mod {
                    member_id,
                    mod_id,
                    name,
                    enabled,
                    notes,
                    url,
                    properties,
                },
                Row::Separator { name, locked, .. } => Row::Separator {
                    member_id,
                    name,
                    locked,
                },
            });
        }

        let staged =
            StagedProfileDir::new(&self.root, &self.root_handle, id).map_err(profile_error)?;
        let document = ProfileDocument {
            name: name.trim().to_owned(),
            hidden: false,
            locked: false,
        };
        staged
            .write(
                PROFILE_FILE,
                &crate::profile_files::render_profile(&document),
            )
            .map_err(profile_error)?;
        staged
            .write(
                MODLIST_FILE,
                &crate::profile_files::render_modlist(&ModlistDocument { rows }),
            )
            .map_err(profile_error)?;
        copy_profile_extras(&source_directory, &staged).map_err(profile_error)?;
        let directory = staged.publish(id).map_err(profile_error)?;
        let identity =
            crate::profile_files::directory_identity(&directory).map_err(profile_error)?;

        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        transaction
            .execute(
                "INSERT INTO profiles (id, installation_id, directory_identity, is_default, removed) \
                 VALUES (?1, ?2, ?3, 0, 0)",
                params![sql_id(id)?, sql_id(source.installation_id)?, identity],
            )
            .map_err(storage_error)?;
        transaction.commit().map_err(storage_error)?;
        self.profile_view(id)
    }

    /// Apply one header patch. Unlocking is its own request: a locked profile
    /// accepts only `locked = false` alone.
    pub fn edit_profile(
        &mut self,
        profile_id: u64,
        expected_at: &str,
        patch: HeaderPatch,
    ) -> Result<ProfileHeaderRecord, ProfileEditError> {
        let _guard = self.lock_edit()?;
        let registration = self.edit_registration(profile_id)?;
        let directory = self
            .profile_directory(&registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let mut current = read_profile(&directory).map_err(edit_file_error)?;
        if current.at != expected_at {
            return Err(ProfileEditError::StalePlan);
        }
        if registration.is_default && patch.hidden == Some(true) {
            return Err(ProfileEditError::InvalidRequest);
        }
        let unlocking = current.value.locked && patch.locked == Some(false);
        if current.value.locked && !(unlocking && patch.name.is_none() && patch.hidden.is_none()) {
            return Err(ProfileEditError::ProfileLocked);
        }
        if let Some(name) = &patch.name {
            validate_name(name).map_err(|_| ProfileEditError::InvalidRequest)?;
            current.value.name = name.trim().to_owned();
        }
        if let Some(hidden) = patch.hidden {
            current.value.hidden = hidden;
        }
        if let Some(locked) = patch.locked {
            current.value.locked = locked;
        }
        write_profile(&directory, &current.at, &current.value).map_err(edit_file_error)?;
        let document = read_profile(&directory).map_err(edit_file_error)?;
        Ok(header_record(&registration, &document))
    }

    /// Remove a non-default, unused profile. The registration is kept so journal
    /// references resolve; the directory and payload are never reclaimed.
    ///
    /// A profile still named by another profile's `group.toml` is refused as
    /// `ProfileInUse`; the refused owner keeps its directory and bytes.
    pub fn remove_profile(
        &mut self,
        profile_id: u64,
        expected_at: &str,
    ) -> Result<(u64, u64), ProfileEditError> {
        let _guard = self.lock_edit()?;
        let registration = self.edit_registration(profile_id)?;
        if registration.is_default {
            return Err(ProfileEditError::InvalidRequest);
        }
        let directory = self
            .profile_directory(&registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let current = read_profile(&directory).map_err(edit_file_error)?;
        if current.at != expected_at {
            return Err(ProfileEditError::StalePlan);
        }
        if current.value.locked {
            return Err(ProfileEditError::ProfileLocked);
        }
        if self
            .profile_referenced(profile_id)
            .map_err(|_| ProfileEditError::Storage)?
        {
            return Err(ProfileEditError::ProfileInUse);
        }

        let installation =
            sql_id(registration.installation_id).map_err(|_| ProfileEditError::Storage)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| ProfileEditError::Storage)?;
        let selected: Option<i64> = transaction
            .query_row(
                "SELECT profile_id FROM profile_selections WHERE installation_id = ?1",
                [installation],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| ProfileEditError::Storage)?;
        let mut selected_after = selected
            .and_then(|value| u64::try_from(value).ok())
            .unwrap_or(profile_id);
        if selected_after == profile_id {
            let default: i64 = transaction
                .query_row(
                    "SELECT id FROM profiles WHERE installation_id = ?1 AND is_default = 1 \
                     AND removed = 0",
                    [installation],
                    |row| row.get(0),
                )
                .map_err(|_| ProfileEditError::Storage)?;
            transaction
                .execute(
                    "UPDATE profile_selections SET profile_id = ?1 WHERE installation_id = ?2",
                    params![default, installation],
                )
                .map_err(|_| ProfileEditError::Storage)?;
            selected_after = u64::try_from(default).map_err(|_| ProfileEditError::Storage)?;
        }
        transaction
            .execute(
                "UPDATE profiles SET removed = 1 WHERE id = ?1 AND removed = 0",
                [sql_id(profile_id).map_err(|_| ProfileEditError::Storage)?],
            )
            .map_err(|_| ProfileEditError::Storage)?;
        transaction
            .commit()
            .map_err(|_| ProfileEditError::Storage)?;
        Ok((profile_id, selected_after))
    }

    /// Create a group profile: a fresh profile registration with the additive
    /// `group.toml`, published in one step so a half-created group is never
    /// visible.
    ///
    /// Members are ordered normal profiles of `installation_id`. An empty list,
    /// a duplicate member, a nested group member or a foreign profile is
    /// `InvalidRequest`; nothing is allocated or published.
    pub fn create_group_profile(
        &mut self,
        installation_id: u64,
        name: &str,
        member_profile_ids: &[u64],
    ) -> Result<GroupRecord, ImportError> {
        self.create_group_profile_seeded(installation_id, name, member_profile_ids, b"")
    }

    pub fn create_group_profile_seeded(
        &mut self,
        installation_id: u64,
        name: &str,
        member_profile_ids: &[u64],
        loadorder: &[u8],
    ) -> Result<GroupRecord, ImportError> {
        validate_name(name).map_err(|_| ImportError::InvalidName)?;
        let _guard = self.lock()?;
        self.validate_group_members(installation_id, member_profile_ids)?;
        let default = self.installations_without_profile(installation_id)?;
        let id = allocate(&mut self.connection, "profile", 0)?;

        let staged =
            StagedProfileDir::new(&self.root, &self.root_handle, id).map_err(profile_error)?;
        let document = ProfileDocument {
            name: name.trim().to_owned(),
            hidden: false,
            locked: false,
        };
        staged
            .write(
                PROFILE_FILE,
                &crate::profile_files::render_profile(&document),
            )
            .map_err(profile_error)?;
        staged
            .write(
                MODLIST_FILE,
                &crate::profile_files::render_modlist(&ModlistDocument::default()),
            )
            .map_err(profile_error)?;
        staged
            .write(LOADORDER_FILE, loadorder)
            .map_err(profile_error)?;
        let group = crate::profile_groups::GroupDocument {
            members: member_profile_ids.to_vec(),
            exclusions: Vec::new(),
        };
        staged
            .write(GROUP_FILE, &crate::profile_groups::render_group(&group))
            .map_err(profile_error)?;
        let directory = staged.publish(id).map_err(profile_error)?;
        let identity =
            crate::profile_files::directory_identity(&directory).map_err(profile_error)?;

        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        transaction
            .execute(
                "INSERT INTO profiles (id, installation_id, directory_identity, is_default, removed) \
                 VALUES (?1, ?2, ?3, ?4, 0)",
                params![sql_id(id)?, sql_id(installation_id)?, identity, i64::from(default)],
            )
            .map_err(storage_error)?;
        if default {
            transaction
                .execute(
                    "INSERT INTO profile_selections (installation_id, profile_id) VALUES (?1, ?2)",
                    params![sql_id(installation_id)?, sql_id(id)?],
                )
                .map_err(storage_error)?;
        }
        transaction.commit().map_err(storage_error)?;
        let registration = self.registration(id)?;
        self.group_record(&registration)
    }

    /// The group profile's registration and `group.toml` content.
    pub fn group_view(&mut self, group_id: u64) -> Result<GroupRecord, ImportError> {
        let registration = self.registration(group_id)?;
        self.group_record(&registration)
    }

    /// Replace a group's ordered members and exclusions in one checked
    /// `group.toml` publication.
    ///
    /// Every ordered member's profile documents and token are read before the
    /// write, so a missing or unreadable member source refuses the edit as
    /// `InvalidProfileFile` and leaves the previous bytes at their name.
    pub fn edit_group(
        &mut self,
        group_id: u64,
        expected_at: &str,
        member_profile_ids: &[u64],
        exclusions: &[GroupMemberKeyRecord],
    ) -> Result<GroupRecord, ProfileEditError> {
        let _guard = self.lock_edit()?;
        let registration = self.edit_registration(group_id)?;
        let directory = self
            .profile_directory(&registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let current = crate::profile_files::read_group(&directory)
            .map_err(edit_file_error)?
            .ok_or(ProfileEditError::InvalidRequest)?;
        if current.at != expected_at {
            return Err(ProfileEditError::StalePlan);
        }
        self.require_unlocked(&registration)?;
        self.validate_group_members(registration.installation_id, member_profile_ids)
            .map_err(group_edit_error)?;
        // Every member source is read before the group document is written, so
        // a lost or malformed member refuses the edit instead of publishing a
        // spec that cannot be composed.
        for member in member_profile_ids {
            let member_registration = self.edit_registration(*member)?;
            let member_directory = self
                .profile_directory(&member_registration)
                .map_err(|_| ProfileEditError::Storage)?;
            crate::profile_files::read_members(&member_directory).map_err(edit_file_error)?;
        }
        let declared: BTreeSet<u64> = member_profile_ids.iter().copied().collect();
        for key in exclusions {
            if key.member_id == 0 || !declared.contains(&key.profile_id) {
                return Err(ProfileEditError::InvalidRequest);
            }
        }
        let next = crate::profile_groups::GroupDocument {
            members: member_profile_ids.to_vec(),
            exclusions: exclusions.to_vec(),
        };
        crate::profile_files::write_group(&directory, &current.at, &next)
            .map_err(edit_file_error)?;
        self.group_record(&registration).map_err(group_edit_error)
    }

    /// Validate a proposed ordered member list: non-empty, unique, registered
    /// normal profiles of one installation, never another group.
    fn validate_group_members(
        &self,
        installation_id: u64,
        members: &[u64],
    ) -> Result<(), ImportError> {
        if members.is_empty() {
            return Err(ImportError::InvalidRequest);
        }
        let mut seen = BTreeSet::new();
        for member in members {
            if !seen.insert(*member) {
                return Err(ImportError::InvalidRequest);
            }
            let registration = self.registration(*member).map_err(|error| match error {
                ImportError::UnknownProfile => ImportError::InvalidRequest,
                other => other,
            })?;
            if registration.installation_id != installation_id {
                return Err(ImportError::InvalidRequest);
            }
            if self.group_document(&registration)?.is_some() {
                return Err(ImportError::InvalidRequest);
            }
        }
        Ok(())
    }

    fn group_document(
        &self,
        registration: &Registration,
    ) -> Result<Option<Document<crate::profile_groups::GroupDocument>>, ImportError> {
        let directory = self.profile_directory(registration)?;
        crate::profile_files::read_group(&directory).map_err(profile_error)
    }

    fn group_record(&self, registration: &Registration) -> Result<GroupRecord, ImportError> {
        let directory = self.profile_directory(registration)?;
        let profile = read_profile(&directory).map_err(profile_error)?;
        let document = crate::profile_files::read_group(&directory)
            .map_err(profile_error)?
            .ok_or(ImportError::InvalidRequest)?;
        Ok(GroupRecord {
            header: header_record(registration, &profile),
            group_at: document.at,
            members: document.value.members,
            exclusions: document.value.exclusions,
        })
    }

    /// Read and freeze one transfer candidate against both documents.
    ///
    /// The returned plan binds the source row, the source revision, the target
    /// document token and the reviewed placement and row metadata.
    pub fn review_profile_transfer(
        &mut self,
        request: &ProfileTransferRequest,
    ) -> Result<ProfileTransferPlan, ProfileEditError> {
        let _guard = self.lock_edit()?;
        if request.source_profile == request.target_profile {
            return Err(ProfileEditError::InvalidRequest);
        }
        let source_registration = self.edit_registration(request.source_profile)?;
        let source_directory = self
            .profile_directory(&source_registration)
            .map_err(|_| ProfileEditError::Storage)?;
        self.require_unlocked(&source_registration)?;
        let (_, source_modlist, _, digest) =
            crate::profile_files::read_members(&source_directory).map_err(edit_file_error)?;
        let source_row = source_modlist
            .rows
            .iter()
            .find(|row| row.member_id() == request.source_member)
            .ok_or(ProfileEditError::InvalidRequest)?;
        let Row::Mod {
            mod_id,
            name,
            enabled,
            notes,
            url,
            properties,
            ..
        } = source_row
        else {
            return Err(ProfileEditError::InvalidRequest);
        };

        let target_registration = self.edit_registration(request.target_profile)?;
        if target_registration.installation_id != source_registration.installation_id {
            return Err(ProfileEditError::InvalidRequest);
        }
        if self
            .group_document(&target_registration)
            .map_err(group_edit_error)?
            .is_some()
        {
            return Err(ProfileEditError::InvalidRequest);
        }
        self.require_unlocked(&target_registration)?;
        let target_directory = self
            .profile_directory(&target_registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let target_modlist = read_modlist(&target_directory).map_err(edit_file_error)?;
        if let Some(before) = request.before_member {
            if !target_modlist
                .value
                .rows
                .iter()
                .any(|row| row.member_id() == before)
            {
                return Err(ProfileEditError::InvalidRequest);
            }
        }
        // Every kind needs the source folder to resolve now; a Copy additionally
        // needs it readable when it publishes the checked copy.
        self.mod_path_for(*mod_id)
            .map_err(|_| ProfileEditError::Storage)?;
        let mut plan = ProfileTransferPlan {
            kind: request.kind,
            source_profile: request.source_profile,
            source_member: request.source_member,
            source_revision: ProfileRevision::from_bytes(revision_token(
                request.source_profile,
                &digest,
            )),
            source_mod: *mod_id,
            target_profile: request.target_profile,
            target_at: target_modlist.at,
            before_member: request.before_member,
            name: name.clone(),
            enabled: *enabled,
            notes: notes.clone(),
            url: url.clone(),
            properties: properties.clone(),
            scope: crate::profile_groups::PlanScope::ZERO,
        };
        plan.scope = reviewed_scope(&plan);
        Ok(plan)
    }

    /// Apply one reviewed transfer.
    ///
    /// A Link adds a row sharing the exact source `ModId`. A Copy allocates a
    /// fresh `ModId` and publishes a checked copied folder before membership. A
    /// Move does the reviewed Link or Copy and then removes the exact source
    /// row. For a Move the durable [`PendingTransfer`] is written before target
    /// membership is published, so an interrupted publish or a refused source
    /// removal is reconciled from that exact intent. No step deletes backing
    /// payload.
    pub fn apply_profile_transfer(
        &mut self,
        plan: &ProfileTransferPlan,
    ) -> Result<TransferApply, ProfileEditError> {
        self.run_profile_transfer(plan, None)
    }

    #[doc(hidden)]
    pub fn proof_apply_profile_transfer(
        &mut self,
        plan: &ProfileTransferPlan,
        mut at_boundary: impl FnMut(TransferBoundary) -> Result<(), ProfileEditError>,
    ) -> Result<TransferApply, ProfileEditError> {
        self.run_profile_transfer(plan, Some(&mut at_boundary))
    }

    fn run_profile_transfer(
        &mut self,
        plan: &ProfileTransferPlan,
        proof: Option<&mut dyn FnMut(TransferBoundary) -> Result<(), ProfileEditError>>,
    ) -> Result<TransferApply, ProfileEditError> {
        let inject_receipt_cut = proof.is_some();
        let mut no_cut = |_| Ok(());
        let boundary = proof.unwrap_or(&mut no_cut);
        let _guard = self.lock_edit()?;
        if plan.scope != reviewed_scope(plan) {
            return Err(ProfileEditError::StalePlan);
        }
        let source_registration = self.edit_registration(plan.source_profile)?;
        let source_directory = self
            .profile_directory(&source_registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let (_, source_modlist, source_at, digest) =
            crate::profile_files::read_members(&source_directory).map_err(edit_file_error)?;
        let source_revision =
            ProfileRevision::from_bytes(revision_token(plan.source_profile, &digest));
        if source_revision != plan.source_revision {
            return Err(ProfileEditError::StalePlan);
        }
        match source_modlist
            .rows
            .iter()
            .find(|row| row.member_id() == plan.source_member)
        {
            Some(Row::Mod { mod_id, .. }) if *mod_id == plan.source_mod => {}
            _ => return Err(ProfileEditError::StalePlan),
        }

        let target_registration = self.edit_registration(plan.target_profile)?;
        if target_registration.installation_id != source_registration.installation_id {
            return Err(ProfileEditError::StalePlan);
        }
        if self
            .group_document(&target_registration)
            .map_err(group_edit_error)?
            .is_some()
        {
            return Err(ProfileEditError::InvalidRequest);
        }
        let target_directory = self
            .profile_directory(&target_registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let target_modlist = read_modlist(&target_directory).map_err(edit_file_error)?;
        if target_modlist.at != plan.target_at {
            return Err(ProfileEditError::StalePlan);
        }
        self.require_unlocked(&source_registration)?;
        self.require_unlocked(&target_registration)?;
        let insert_at = match plan.before_member {
            None => target_modlist.value.rows.len(),
            Some(before) => target_modlist
                .value
                .rows
                .iter()
                .position(|row| row.member_id() == before)
                .ok_or(ProfileEditError::StalePlan)?,
        };

        let copy_source = match plan.kind {
            ProfileTransferKind::Copy
            | ProfileTransferKind::Move {
                method: MoveMethod::Copy,
            } => Some(
                self.mod_path_for(plan.source_mod)
                    .map_err(|_| ProfileEditError::Storage)?,
            ),
            ProfileTransferKind::Link
            | ProfileTransferKind::Move {
                method: MoveMethod::Link,
            } => {
                self.mod_path_for(plan.source_mod)
                    .map_err(|_| ProfileEditError::Storage)?;
                None
            }
        };
        let new_mod = match copy_source {
            Some(_) => Some(
                allocate(&mut self.connection, "mod", 0).map_err(|_| ProfileEditError::Storage)?,
            ),
            None => None,
        };
        let floor = target_modlist
            .value
            .rows
            .iter()
            .map(Row::member_id)
            .max()
            .unwrap_or(0);
        let member_id = allocate(&mut self.connection, "member", floor)
            .map_err(|_| ProfileEditError::Storage)?;
        let mod_id = new_mod.unwrap_or(plan.source_mod);
        let is_move = matches!(plan.kind, ProfileTransferKind::Move { .. });

        // Persist the exact intent before publishing target membership. A cut
        // after this point is reconciled from the receipt, never re-copied.
        let receipt = if is_move {
            let record = PendingTransfer {
                source_profile: plan.source_profile,
                source_member: plan.source_member,
                source_revision: plan.source_revision,
                target_profile: plan.target_profile,
                target_member: member_id,
                target_mod: mod_id,
            };
            let mut during_write = || {
                boundary(TransferBoundary::FirstReceiptWriteStarted)
                    .map_err(|_| ProfileFileError::Io)
            };
            self.append_pending(
                &target_directory,
                &record,
                inject_receipt_cut.then_some(&mut during_write),
            )?;
            Some(record)
        } else {
            None
        };
        if let (Some(source_folder), Some(id)) = (copy_source.as_deref(), new_mod) {
            if let Err(error) = self.publish_copied_mod(id, source_folder, boundary) {
                if let Some(record) = &receipt {
                    // Nothing was published: the intent cannot be completed and
                    // is removed rather than adopted on the next open.
                    let _ = self.remove_pending(&target_directory, record);
                }
                return Err(error);
            }
        }

        let mut next = target_modlist.value.clone();
        next.rows.insert(
            insert_at,
            Row::Mod {
                member_id,
                mod_id,
                name: plan.name.clone(),
                enabled: plan.enabled,
                notes: plan.notes.clone(),
                url: plan.url.clone(),
                properties: plan.properties.clone(),
            },
        );
        write_modlist(&target_directory, &target_modlist.at, &next).map_err(edit_file_error)?;
        boundary(TransferBoundary::TargetPublished)?;

        if !is_move {
            return self
                .profile_view(plan.target_profile)
                .map(TransferApply::Complete)
                .map_err(|_| ProfileEditError::Storage);
        }
        let receipt = receipt.expect("a Move wrote its receipt");

        let mut source_next = source_modlist;
        source_next
            .rows
            .retain(|row| row.member_id() != plan.source_member);
        if boundary(TransferBoundary::BeforeSourceRemoval).is_err() {
            return Ok(TransferApply::TargetCommittedSourcePending(receipt));
        }
        match write_modlist(&source_directory, &source_at, &source_next) {
            Ok(_) => {
                boundary(TransferBoundary::SourceRemoved)?;
                self.remove_pending(&target_directory, &receipt)?;
                self.profile_view(plan.target_profile)
                    .map(TransferApply::Complete)
                    .map_err(|_| ProfileEditError::Storage)
            }
            // Both a refused and an unconfirmed source write keep the record:
            // finish reconciles from exact membership instead of copying again.
            Err(_) => Ok(TransferApply::TargetCommittedSourcePending(receipt)),
        }
    }

    /// Every durable target-committed/source-pending record of one installation.
    pub fn pending_transfers(
        &mut self,
        installation_id: u64,
    ) -> Result<Vec<PendingTransfer>, ImportError> {
        let mut records = Vec::new();
        for registration in self.registrations(installation_id)? {
            let directory = self.profile_directory(&registration)?;
            if let Some(document) =
                crate::profile_files::read_pending(&directory).map_err(profile_error)?
            {
                records.extend(document.value);
            }
        }
        Ok(records)
    }

    /// Finish a committed Move by removing its exact source row.
    ///
    /// The persisted receipt is required first. A recorded target row that is
    /// absent is reconciled away as `StalePlan` without copying again. An
    /// already-removed source row completes and clears the receipt. Otherwise,
    /// removing the row requires the reviewed source token, the registered
    /// target folder, and an unlocked source. A refusal keeps the receipt.
    pub fn finish_profile_transfer(
        &mut self,
        pending: &PendingTransfer,
    ) -> Result<ProfileViewRecord, ProfileEditError> {
        let _guard = self.lock_edit()?;
        let target_registration = self.edit_registration(pending.target_profile)?;
        let target_directory = self
            .profile_directory(&target_registration)
            .map_err(|_| ProfileEditError::Storage)?;
        // A discarded or already-cleaned Move must never remove a source row.
        let receipt = crate::profile_files::read_pending(&target_directory)
            .map_err(edit_file_error)?
            .ok_or(ProfileEditError::StalePlan)?;
        if !receipt.value.iter().any(|record| record == pending) {
            return Err(ProfileEditError::StalePlan);
        }

        let target_view = self
            .profile_view(pending.target_profile)
            .map_err(|_| ProfileEditError::Storage)?;
        let target_present = target_view.rows.iter().any(|row| {
            row.member_id == pending.target_member && row.mod_id == Some(pending.target_mod)
        });
        if !target_present {
            self.remove_pending(&target_directory, pending)?;
            return Err(ProfileEditError::StalePlan);
        }

        let source_registration = self.edit_registration(pending.source_profile)?;
        let source_directory = self
            .profile_directory(&source_registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let (_, source_modlist, source_at, digest) =
            crate::profile_files::read_members(&source_directory).map_err(edit_file_error)?;
        // A previous attempt already removed the reviewed row: the target is
        // confirmed and the move is complete even though the token moved.
        if !source_modlist
            .rows
            .iter()
            .any(|row| row.member_id() == pending.source_member)
        {
            self.remove_pending(&target_directory, pending)?;
            return Ok(target_view);
        }
        let source_revision =
            ProfileRevision::from_bytes(revision_token(pending.source_profile, &digest));
        if source_revision != pending.source_revision {
            return Err(ProfileEditError::StalePlan);
        }
        self.mod_path_for(pending.target_mod)
            .map_err(|_| ProfileEditError::Storage)?;
        self.require_unlocked(&source_registration)?;
        let mut next = source_modlist;
        next.rows
            .retain(|row| row.member_id() != pending.source_member);
        write_modlist(&source_directory, &source_at, &next).map_err(edit_file_error)?;
        self.remove_pending(&target_directory, pending)?;
        Ok(target_view)
    }

    /// Discard a pending record without touching either profile. Both rows and
    /// all backing bytes stay; the caller re-reviews if it still wants the move.
    pub fn discard_pending_transfer(
        &mut self,
        pending: &PendingTransfer,
    ) -> Result<(), ProfileEditError> {
        let _guard = self.lock_edit()?;
        let target_registration = self.edit_registration(pending.target_profile)?;
        let target_directory = self
            .profile_directory(&target_registration)
            .map_err(|_| ProfileEditError::Storage)?;
        self.remove_pending(&target_directory, pending)
    }

    fn append_pending(
        &self,
        directory: &Path,
        record: &PendingTransfer,
        during_create: Option<&mut dyn FnMut() -> Result<(), ProfileFileError>>,
    ) -> Result<(), ProfileEditError> {
        let current = crate::profile_files::read_pending(directory).map_err(edit_file_error)?;
        let mut records = current
            .as_ref()
            .map(|document| document.value.clone())
            .unwrap_or_default();
        records.push(record.clone());
        let expected = current.as_ref().map(|document| document.at.as_str());
        crate::profile_files::write_pending(directory, expected, &records, during_create)
            .map_err(edit_file_error)?;
        Ok(())
    }

    fn remove_pending(
        &self,
        directory: &Path,
        record: &PendingTransfer,
    ) -> Result<(), ProfileEditError> {
        let current = crate::profile_files::read_pending(directory)
            .map_err(edit_file_error)?
            .ok_or(ProfileEditError::StalePlan)?;
        let mut records = current.value;
        let before = records.len();
        records.retain(|candidate| candidate != record);
        if records.len() == before {
            return Err(ProfileEditError::StalePlan);
        }
        crate::profile_files::write_pending(directory, Some(&current.at), &records, None)
            .map_err(edit_file_error)?;
        Ok(())
    }

    /// A profile lock is a write refusal even though it never changes the
    /// modlist token a transfer plan binds.
    fn require_unlocked(&self, registration: &Registration) -> Result<(), ProfileEditError> {
        let directory = self
            .profile_directory(registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let document = read_profile(&directory).map_err(edit_file_error)?;
        if document.value.locked {
            return Err(ProfileEditError::ProfileLocked);
        }
        Ok(())
    }

    /// Stage, check and publish one copied mod folder, then register it. A
    /// failure before publication removes the private staging folder, so no
    /// partial mod is visible or registered and a retry starts clean.
    fn publish_copied_mod(
        &mut self,
        id: u64,
        source: &Path,
        boundary: &mut dyn FnMut(TransferBoundary) -> Result<(), ProfileEditError>,
    ) -> Result<(), ProfileEditError> {
        let mods = marduk_platform::open_private_child_directory(&self.root_handle, MODS_DIR)
            .map_err(|_| ProfileEditError::Storage)?;
        let mods_path = self.root.join(MODS_DIR);
        let final_path = mods_path.join(id.to_string());
        if std::fs::symlink_metadata(&final_path).is_ok() {
            return Err(ProfileEditError::Storage);
        }
        let name = format!(".{id}.{}.copy", crate::profile_files::nonce());
        let staging_path = mods_path.join(&name);
        std::fs::create_dir(&staging_path).map_err(|_| ProfileEditError::Storage)?;
        if let Err(error) = copy_mod_payload(source, &staging_path, &mut || {
            boundary(TransferBoundary::CopyFileWritten)
        }) {
            let _ = std::fs::remove_dir_all(&staging_path);
            return Err(error);
        }
        if marduk_platform::effects::move_directory_noreplace(
            &mods,
            &name,
            &mods,
            &id.to_string(),
            &staging_path,
            &final_path,
        )
        .is_err()
        {
            let _ = std::fs::remove_dir_all(&staging_path);
            return Err(ProfileEditError::Storage);
        }
        marduk_platform::effects::sync_bound_directory(&mods, &mods_path)
            .map_err(|_| ProfileEditError::Storage)?;
        let identity = crate::profile_files::directory_identity(&final_path)
            .map_err(|_| ProfileEditError::Storage)?;
        self.connection
            .execute(
                "INSERT INTO mods (id, directory_identity) VALUES (?1, ?2)",
                params![sql_id(id).map_err(|_| ProfileEditError::Storage)?, identity],
            )
            .map_err(|_| ProfileEditError::Storage)?;
        Ok(())
    }

    pub fn select_profile(
        &mut self,
        installation_id: u64,
        profile_id: u64,
    ) -> Result<ProfileViewRecord, ImportError> {
        let _guard = self.lock()?;
        let registration = self.registration(profile_id)?;
        if registration.installation_id != installation_id {
            return Err(ImportError::InvalidRequest);
        }
        self.connection
            .execute(
                "INSERT INTO profile_selections (installation_id, profile_id) VALUES (?1, ?2) \
                 ON CONFLICT (installation_id) DO UPDATE SET profile_id = excluded.profile_id",
                params![sql_id(installation_id)?, sql_id(profile_id)?],
            )
            .map_err(storage_error)?;
        self.profile_view(profile_id)
    }

    /// The installation's selected profile, or its Default when no selection row
    /// exists yet.
    pub fn selected_profile(&self, installation_id: u64) -> Result<Option<u64>, ImportError> {
        let selected: Option<i64> = self
            .connection
            .query_row(
                "SELECT profile_id FROM profile_selections WHERE installation_id = ?1",
                [sql_id(installation_id)?],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        if let Some(value) = selected {
            return u64::try_from(value)
                .map(Some)
                .map_err(|_| ImportError::Storage);
        }
        let default: Option<i64> = self
            .connection
            .query_row(
                "SELECT id FROM profiles WHERE installation_id = ?1 AND is_default = 1 \
                 AND removed = 0",
                [sql_id(installation_id)?],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        Ok(default.and_then(|value| u64::try_from(value).ok()))
    }

    /// Every enabled registered mod folder plus the sealed inventory digest.
    pub fn deployment_inputs(&mut self, profile: ProfileId) -> Result<ResolvedInputs, ImportError> {
        Ok(live_inputs(&self.root, &self.root_handle, &self.connection, profile)?.1)
    }

    /// Every registered mod folder, enabled or disabled, sealed as one
    /// inventory. Installer file predicates need the disabled contribution to
    /// distinguish `Inactive` from `Missing`.
    pub(crate) fn installer_inventory(
        &mut self,
        profile: ProfileId,
    ) -> Result<ResolvedInputs, ImportError> {
        Ok(live_inputs_of(
            &self.root,
            &self.root_handle,
            &self.connection,
            profile,
            false,
        )?
        .1)
    }
    /// The same profile, inventory and rule bytes used for a reviewed view.
    pub fn file_inputs(
        &self,
        profile: ProfileId,
    ) -> Result<(NamedProfile, ResolvedInputs, Option<Vec<u8>>), ImportError> {
        live_file_inputs(
            &self.root,
            &self.root_handle,
            &self.connection,
            profile,
            true,
        )
    }

    pub(crate) fn require_file_edit_profile(&mut self, profile: u64) -> Result<bool, ImportError> {
        let directory = self.profile_path_for(profile)?;
        if read_profile(&directory)
            .map_err(profile_error)?
            .value
            .locked
        {
            return Err(ImportError::ProfileLocked);
        }
        self.file_edit_profile_is_group(profile)
    }

    pub(crate) fn file_edit_profile_is_group(&self, profile: u64) -> Result<bool, ImportError> {
        let registration = self.registration(profile)?;
        let directory = self.profile_directory(&registration)?;
        match std::fs::symlink_metadata(directory.join(GROUP_FILE)) {
            Ok(_) => crate::profile_files::read_group(&directory)
                .map(|document| document.is_some())
                .map_err(profile_error),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(ImportError::Io),
        }
    }

    fn group_publication_uncommitted(&self, profile: u64) -> Result<bool, ImportError> {
        // Only group publications use profile-owned steps other than file rules.
        self.connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM file_edit_batches b \
                 JOIN file_edit_steps s ON s.batch_id = b.id \
                 WHERE b.profile_id = ?1 AND b.committed = 0 AND s.mod_id IS NULL AND s.source != ?2)",
                params![sql_id(profile)?, FILE_RULES_FILE],
                |row| row.get(0),
            )
            .map_err(storage_error)
    }

    /// The verified directory of one registered profile.
    pub fn profile_path_for(&mut self, profile_id: u64) -> Result<PathBuf, ImportError> {
        let registration = self.registration(profile_id)?;
        self.profile_directory(&registration)
    }

    pub fn profile_export_directory(&mut self, profile: u64) -> Result<PathBuf, ImportError> {
        let path = self.profile_path_for(profile)?;
        let handle =
            marduk_platform::effects::open_directory(&path).map_err(|_| ImportError::Io)?;
        marduk_platform::open_private_child_directory(&handle, "exports")
            .map_err(|_| ImportError::Io)?;
        marduk_platform::private_child_path(&handle, "exports").map_err(|_| ImportError::Io)
    }

    /// The installation one registered profile belongs to.
    pub fn profile_installation_id(&self, profile_id: u64) -> Result<u64, ImportError> {
        Ok(self.registration(profile_id)?.installation_id)
    }

    /// Whether any other registered profile of the same installation still
    /// names `mod_id`. Mod folders are shared library state: rewriting a file
    /// another profile reads would change that profile too.
    pub fn mod_shared_with_other_profile(
        &self,
        profile_id: u64,
        mod_id: u64,
    ) -> Result<bool, ImportError> {
        let installation_id = self.registration(profile_id)?.installation_id;
        for registration in self.registrations(installation_id)? {
            if registration.id == profile_id {
                continue;
            }
            let directory = self.profile_directory(&registration)?;
            let modlist = crate::profile_files::read_modlist(&directory).map_err(profile_error)?;
            if modlist.value.rows.iter().any(|row| {
                matches!(
                    row,
                    crate::profile_files::Row::Mod { mod_id: id, .. } if *id == mod_id
                )
            }) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The verified directory of one registered mod folder.
    pub fn mod_path_for(&self, mod_id: u64) -> Result<PathBuf, ImportError> {
        let identity: Vec<u8> = self
            .connection
            .query_row(
                "SELECT directory_identity FROM mods WHERE id = ?1",
                [sql_id(mod_id)?],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?
            .ok_or(ImportError::TargetUnavailable)?;
        let path = self.root.join(MODS_DIR).join(mod_id.to_string());
        let expected =
            crate::operation_journal::decode_root(&identity).map_err(|_| ImportError::Storage)?;
        let actual = marduk_platform::effects::directory_identity(&path)
            .map_err(|_| ImportError::TargetUnavailable)?;
        if actual != expected {
            return Err(ImportError::TargetUnavailable);
        }
        Ok(path)
    }

    /// The exact bytes of the profile's `loadorder.txt`.
    pub fn read_loadorder(&mut self, profile_id: u64) -> Result<Vec<u8>, ImportError> {
        let directory = self.profile_path_for(profile_id)?;
        crate::profile_files::read_checked(&directory.join(LOADORDER_FILE)).map_err(profile_error)
    }

    /// Publish a complete `loadorder.txt`, checking the profile lock and the
    /// caller's exact byte token. It never touches the live game file.
    pub fn write_loadorder(
        &mut self,
        profile_id: u64,
        expected_at: &str,
        bytes: &[u8],
    ) -> Result<(), ProfileEditError> {
        let _guard = self.lock_edit()?;
        let registration = self.edit_registration(profile_id)?;
        if self
            .group_publication_uncommitted(profile_id)
            .map_err(|_| ProfileEditError::Storage)?
        {
            return Err(ProfileEditError::StalePlan);
        }
        let directory = self
            .profile_directory(&registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let profile = read_profile(&directory).map_err(edit_file_error)?;
        if profile.value.locked {
            return Err(ProfileEditError::ProfileLocked);
        }
        crate::profile_files::write_loadorder(&directory, expected_at, bytes)
            .map_err(edit_file_error)?;
        Ok(())
    }

    /// Publish one profile document by name, checking the caller's exact token
    /// at the bytes about to be displaced. `expected_at` is `None` only while
    /// the document is absent, in which case the write creates it.
    ///
    /// The caller holds the library lock. A refused token or failed write
    /// leaves the previous document at its name; nothing is truncated.
    pub fn write_profile_document(
        &mut self,
        profile_id: u64,
        name: &str,
        expected_at: Option<&str>,
        bytes: &[u8],
    ) -> Result<(), ProfileEditError> {
        if name.is_empty()
            || name == "."
            || name == ".."
            || name.contains(['/', '\\'])
            || name.chars().any(char::is_control)
        {
            return Err(ProfileEditError::InvalidRequest);
        }
        let registration = self.edit_registration(profile_id)?;
        let directory = self
            .profile_directory(&registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let profile = read_profile(&directory).map_err(edit_file_error)?;
        if profile.value.locked {
            return Err(ProfileEditError::ProfileLocked);
        }
        crate::profile_files::write_optional_document(&directory, name, expected_at, bytes, None)
            .map_err(document_error)?;
        Ok(())
    }

    /// The scoped token of the profile's current `modlist.toml`.
    pub fn profile_token(&self, profile: ProfileId) -> Result<ProfileRevision, ImportError> {
        let registration = self.registration(profile.get())?;
        let directory = self.profile_directory(&registration)?;
        let raw = crate::profile_files::read_checked(&directory.join(MODLIST_FILE))
            .map_err(profile_error)?;
        Ok(ProfileRevision::from_bytes(revision_token(
            profile.get(),
            &crate::profile_files::sha256(&raw),
        )))
    }

    /// The retained `order` route over file-backed membership: a complete
    /// permutation of the current mod rows, with every separator left in its
    /// slot and every locked separator's prefix unchanged.
    pub fn order(
        &mut self,
        profile: ProfileId,
        expected: ProfileRevision,
        member_ids: &[MemberId],
    ) -> Result<NamedProfile, ProfileEditError> {
        let _guard = self.lock_edit()?;
        let registration = self.edit_registration(profile.get())?;
        let directory = self
            .profile_directory(&registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let profile_document = read_profile(&directory).map_err(edit_file_error)?;
        if profile_document.value.locked {
            return Err(ProfileEditError::ProfileLocked);
        }
        let current = read_modlist(&directory).map_err(edit_file_error)?;
        let raw = crate::profile_files::read_checked(&directory.join(MODLIST_FILE))
            .map_err(edit_file_error)?;
        let token = revision_token(profile.get(), &crate::profile_files::sha256(&raw));
        if ProfileRevision::from_bytes(token) != expected {
            return Err(ProfileEditError::StalePlan);
        }

        let mut reordered = current.value.clone();
        let mod_slots: Vec<usize> = reordered
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| !row.is_separator())
            .map(|(index, _)| index)
            .collect();
        if mod_slots.len() != member_ids.len() {
            return Err(ProfileEditError::InvalidOrder);
        }
        let names: BTreeMap<u64, Row> = reordered
            .rows
            .iter()
            .filter(|row| !row.is_separator())
            .map(|row| (row.member_id(), row.clone()))
            .collect();
        let mut seen = BTreeSet::new();
        for member in member_ids {
            if !seen.insert(member.get()) || !names.contains_key(&member.get()) {
                return Err(ProfileEditError::InvalidOrder);
            }
        }
        for (slot, member) in mod_slots.iter().zip(member_ids) {
            reordered.rows[*slot] = names[&member.get()].clone();
        }
        if !locked_prefixes_preserved(&current.value, &reordered) {
            return Err(ProfileEditError::InvalidOrder);
        }
        if reordered == current.value {
            // A byte-identical no-op is not a write and keeps the token.
            return Ok(named_profile(
                profile,
                ProfileRevision::from_bytes(token),
                &current.value,
            ));
        }
        write_modlist(&directory, &current.at, &reordered).map_err(edit_file_error)?;
        let written = read_modlist(&directory).map_err(edit_file_error)?;
        let raw = crate::profile_files::read_checked(&directory.join(MODLIST_FILE))
            .map_err(edit_file_error)?;
        Ok(named_profile(
            profile,
            ProfileRevision::from_bytes(revision_token(
                profile.get(),
                &crate::profile_files::sha256(&raw),
            )),
            &written.value,
        ))
    }

    /// Apply one tagged modlist edit and return the reread view.
    pub fn edit_modlist(
        &mut self,
        profile_id: u64,
        expected_at: &str,
        edit: ModlistEdit,
    ) -> Result<ProfileViewRecord, ProfileEditError> {
        let _guard = self.lock_edit()?;
        let registration = self.edit_registration(profile_id)?;
        let directory = self
            .profile_directory(&registration)
            .map_err(|_| ProfileEditError::Storage)?;
        let profile = read_profile(&directory).map_err(edit_file_error)?;
        if profile.value.locked {
            return Err(ProfileEditError::ProfileLocked);
        }
        let current = read_modlist(&directory).map_err(edit_file_error)?;
        if current.at != expected_at {
            return Err(ProfileEditError::StalePlan);
        }
        let mut next = current.value.clone();
        let floor = next.rows.iter().map(Row::member_id).max().unwrap_or(0);

        let create_enabled = matches!(&edit, ModlistEdit::CreateEmpty { .. });
        match edit {
            ModlistEdit::SetMember { member_id, patch } => {
                let index = mod_index(&next, member_id)?;
                let Row::Mod {
                    name,
                    enabled,
                    notes,
                    url,
                    properties,
                    ..
                } = &mut next.rows[index]
                else {
                    return Err(ProfileEditError::InvalidRequest);
                };
                if let Some(value) = patch.name {
                    validate_name(&value).map_err(|_| ProfileEditError::InvalidRequest)?;
                    *name = value.trim().to_owned();
                }
                if let Some(value) = patch.enabled {
                    *enabled = value;
                }
                if let Some(value) = patch.notes {
                    *notes = value;
                }
                if let Some(value) = patch.url {
                    *url = value;
                }
                if let Some(value) = patch.properties {
                    *properties = value;
                }
            }
            ModlistEdit::SetEnabled {
                member_ids,
                enabled,
            } => {
                for index in mod_indices(&next, &member_ids)? {
                    if let Row::Mod { enabled: flag, .. } = &mut next.rows[index] {
                        *flag = enabled;
                    }
                }
            }
            ModlistEdit::Remove { member_ids } => {
                let indices = mod_indices(&next, &member_ids)?;
                let mut kept = Vec::with_capacity(next.rows.len() - indices.len());
                for (index, row) in std::mem::take(&mut next.rows).into_iter().enumerate() {
                    if !indices.contains(&index) {
                        kept.push(row);
                    }
                }
                next.rows = kept;
            }
            ModlistEdit::CreateEmpty { name } | ModlistEdit::CreateDisabled { name } => {
                validate_name(&name).map_err(|_| ProfileEditError::InvalidRequest)?;
                let member_id = allocate(&mut self.connection, "member", floor)
                    .map_err(|_| ProfileEditError::Storage)?;
                let mod_id = allocate(&mut self.connection, "mod", 0)
                    .map_err(|_| ProfileEditError::Storage)?;
                self.create_mod_folder(mod_id)
                    .map_err(|_| ProfileEditError::Storage)?;
                next.rows.push(Row::Mod {
                    member_id,
                    mod_id,
                    name: name.trim().to_owned(),
                    enabled: create_enabled,
                    notes: String::new(),
                    url: String::new(),
                    properties: BTreeMap::new(),
                });
            }
            ModlistEdit::AddSeparator { name } => {
                validate_name(&name).map_err(|_| ProfileEditError::InvalidRequest)?;
                let member_id = allocate(&mut self.connection, "member", floor)
                    .map_err(|_| ProfileEditError::Storage)?;
                next.rows.push(Row::Separator {
                    member_id,
                    name: name.trim().to_owned(),
                    locked: false,
                });
            }
            ModlistEdit::SetSeparator { member_id, patch } => {
                let index = separator_index(&next, member_id)?;
                let Row::Separator { name, locked, .. } = &mut next.rows[index] else {
                    return Err(ProfileEditError::InvalidRequest);
                };
                if let Some(value) = patch.name {
                    validate_name(&value).map_err(|_| ProfileEditError::InvalidRequest)?;
                    *name = value.trim().to_owned();
                }
                if let Some(value) = patch.locked {
                    *locked = value;
                }
            }
            ModlistEdit::RemoveSeparator { member_id } => {
                let index = separator_index(&next, member_id)?;
                next.rows.remove(index);
            }
            ModlistEdit::Reorder { member_ids } => {
                if member_ids.len() != next.rows.len() {
                    return Err(ProfileEditError::InvalidOrder);
                }
                let by_id: BTreeMap<u64, Row> = next
                    .rows
                    .iter()
                    .map(|row| (row.member_id(), row.clone()))
                    .collect();
                let mut seen = BTreeSet::new();
                let mut rows = Vec::with_capacity(member_ids.len());
                for member in &member_ids {
                    if !seen.insert(*member) {
                        return Err(ProfileEditError::InvalidOrder);
                    }
                    let row = by_id.get(member).ok_or(ProfileEditError::InvalidOrder)?;
                    rows.push(row.clone());
                }
                let reordered = ModlistDocument { rows };
                if !locked_prefixes_preserved(&next, &reordered) {
                    return Err(ProfileEditError::InvalidOrder);
                }
                next = reordered;
            }
        }

        write_modlist(&directory, &current.at, &next).map_err(edit_file_error)?;
        let document = read_profile(&directory).map_err(edit_file_error)?;
        let modlist = read_modlist(&directory).map_err(edit_file_error)?;
        Ok(view_record(&registration, &document, &modlist))
    }

    /// Whether a recorded operation, active generation or unresolved private
    /// launch still names this profile.
    fn profile_referenced(&self, profile_id: u64) -> Result<bool, ImportError> {
        let value = sql_id(profile_id)?;
        let pending: Option<i64> = self
            .connection
            .query_row(
                "SELECT 1 FROM operations AS op \
                 LEFT JOIN deployment_plans AS plan ON plan.id = op.plan_id \
                 LEFT JOIN generations AS gen ON gen.id = op.from_generation \
                 LEFT JOIN operations AS deploy ON deploy.id = gen.deploy_op \
                 LEFT JOIN deployment_plans AS deploy_plan ON deploy_plan.id = deploy.plan_id \
                 WHERE op.phase NOT IN ('completed', 'rolled_back', 'cancelled') \
                   AND (plan.profile_id = ?1 OR deploy_plan.profile_id = ?1) \
                 UNION ALL SELECT 1 FROM file_edit_batches WHERE profile_id = ?1 \
                 LIMIT 1",
                [value],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        if pending.is_some() {
            return Ok(true);
        }
        let active: Option<i64> = self
            .connection
            .query_row(
                "SELECT 1 FROM root_leases AS lease \
                 JOIN generations AS gen ON gen.id = lease.active_generation \
                 JOIN operations AS deploy ON deploy.id = gen.deploy_op \
                 JOIN deployment_plans AS plan ON plan.id = deploy.plan_id \
                 WHERE plan.profile_id = ?1 LIMIT 1",
                [value],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        if active.is_some() {
            return Ok(true);
        }
        let private: Option<i64> = self
            .connection
            .query_row(
                "SELECT 1 FROM private_views WHERE profile_id = ?1 \
                 AND spawn_state IN ('previewed', 'spawning', 'spawned') \
                 AND cleanup_state != 'complete' LIMIT 1",
                [value],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        if private.is_some() {
            return Ok(true);
        }
        let installation_id = self.registration(profile_id)?.installation_id;
        self.named_by_group_or_pending(profile_id, installation_id)
    }

    /// Whether a group or a pending Move receipt of this installation names the
    /// profile. Documents of other installations are never read here.
    fn named_by_group_or_pending(
        &self,
        profile_id: u64,
        installation_id: u64,
    ) -> Result<bool, ImportError> {
        for registration in self.registrations(installation_id)? {
            let directory = self.profile_directory(&registration)?;
            if crate::profile_files::read_group(&directory)
                .map_err(profile_error)?
                .is_some_and(|document| document.value.members.contains(&profile_id))
            {
                return Ok(true);
            }
            if crate::profile_files::read_pending(&directory)
                .map_err(profile_error)?
                .is_some_and(|document| {
                    document.value.iter().any(|record| {
                        record.source_profile == profile_id || record.target_profile == profile_id
                    })
                })
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn registrations(&self, installation_id: u64) -> Result<Vec<Registration>, ImportError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT id, installation_id, directory_identity, is_default \
                 FROM profiles WHERE installation_id = ?1 AND removed = 0 ORDER BY id ASC",
            )
            .map_err(storage_error)?;
        let rows = statement
            .query_map([sql_id(installation_id)?], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(storage_error)?;
        let mut registrations = Vec::new();
        for row in rows {
            let (id, installation_id, identity, is_default) = row.map_err(storage_error)?;
            registrations.push(Registration {
                id: u64::try_from(id).map_err(|_| ImportError::Storage)?,
                installation_id: u64::try_from(installation_id)
                    .map_err(|_| ImportError::Storage)?,
                directory_identity: identity,
                is_default: is_default == 1,
            });
        }
        Ok(registrations)
    }

    /// The edit routes report an unknown or removed profile as a request error,
    /// never as a storage failure.
    fn edit_registration(&self, profile_id: u64) -> Result<Registration, ProfileEditError> {
        self.registration(profile_id).map_err(|error| match error {
            ImportError::UnknownProfile => ProfileEditError::UnknownProfile,
            _ => ProfileEditError::Storage,
        })
    }

    fn registration(&self, profile_id: u64) -> Result<Registration, ImportError> {
        let row = self
            .connection
            .query_row(
                "SELECT id, installation_id, directory_identity, is_default \
                 FROM profiles WHERE id = ?1 AND removed = 0",
                [sql_id(profile_id)?],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(storage_error)?
            .ok_or(ImportError::UnknownProfile)?;
        Ok(Registration {
            id: u64::try_from(row.0).map_err(|_| ImportError::Storage)?,
            installation_id: u64::try_from(row.1).map_err(|_| ImportError::Storage)?,
            directory_identity: row.2,
            is_default: row.3 == 1,
        })
    }

    fn profile_directory(&self, registration: &Registration) -> Result<PathBuf, ImportError> {
        let profiles =
            marduk_platform::open_private_child_directory_existing(&self.root_handle, PROFILES_DIR)
                .map_err(|_| ImportError::Storage)?;
        let id = registration.id.to_string();
        marduk_platform::open_private_child_directory_existing(&profiles, &id)
            .map_err(|_| ImportError::Storage)?;
        let path = crate::profile_files::profile_path(&self.root, registration.id);
        let expected = crate::operation_journal::decode_root(&registration.directory_identity)
            .map_err(|_| ImportError::Storage)?;
        let actual = marduk_platform::effects::directory_identity(&path)
            .map_err(|_| ImportError::Storage)?;
        if actual != expected {
            return Err(ImportError::Storage);
        }
        Ok(path)
    }

    fn installations_without_profile(&self, installation_id: u64) -> Result<bool, ImportError> {
        let exists: Option<i64> = self
            .connection
            .query_row(
                "SELECT 1 FROM installations WHERE id = ?1",
                [sql_id(installation_id)?],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        if exists.is_none() {
            return Err(ImportError::Storage);
        }
        let profiles: Option<i64> = self
            .connection
            .query_row(
                "SELECT 1 FROM profiles WHERE installation_id = ?1 AND removed = 0 LIMIT 1",
                [sql_id(installation_id)?],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        Ok(profiles.is_none())
    }

    /// Publish an empty registered mod folder under a fresh ID.
    fn create_mod_folder(&mut self, mod_id: u64) -> Result<(), ImportError> {
        let mods = marduk_platform::open_private_child_directory(&self.root_handle, MODS_DIR)
            .map_err(|_| ImportError::Storage)?;
        let name = mod_id.to_string();
        let path = self.root.join(MODS_DIR).join(&name);
        if std::fs::symlink_metadata(&path).is_ok() {
            return Err(ImportError::Storage);
        }
        std::fs::create_dir(&path).map_err(|_| ImportError::Storage)?;
        marduk_platform::effects::sync_bound_directory(&mods, &self.root.join(MODS_DIR))
            .map_err(|_| ImportError::Storage)?;
        let identity = crate::profile_files::directory_identity(&path).map_err(profile_error)?;
        self.connection
            .execute(
                "INSERT INTO mods (id, directory_identity) VALUES (?1, ?2)",
                params![sql_id(mod_id)?, identity],
            )
            .map_err(storage_error)?;
        Ok(())
    }

    pub fn prepare_import(
        &mut self,
        input: impl Read,
        plan: BeginImport,
    ) -> Result<PreparedImport, ImportError> {
        self.prepare_import_mapped(input, plan, identity_mapping)
    }

    /// Prepare an import with the caller's format-neutral layout mapper. The
    /// mapper runs after admission and returns one target per admitted source.
    pub fn prepare_import_mapped<M>(
        &mut self,
        input: impl Read,
        plan: BeginImport,
        map: M,
    ) -> Result<PreparedImport, ImportError>
    where
        M: FnMut(&[RelativePath]) -> Result<ImportMapping, ImportError>,
    {
        self.prepare_mapped(input, plan, None, map)
    }

    pub fn prepare_import_selected(
        &mut self,
        input: impl Read,
        plan: BeginImport,
        expected_archive_sha256: [u8; 32],
        map: impl FnMut(&[RelativePath]) -> Result<SelectiveMapping, ImportError>,
    ) -> Result<PreparedImport, ImportError> {
        let guard = self.lock()?;
        self.prepare_import_selected_with_guard(&guard, input, plan, expected_archive_sha256, map)
    }

    pub(crate) fn prepare_import_selected_with_guard(
        &mut self,
        guard: &WriterGuard,
        mut input: impl Read,
        plan: BeginImport,
        expected_archive_sha256: [u8; 32],
        map: impl FnMut(&[RelativePath]) -> Result<SelectiveMapping, ImportError>,
    ) -> Result<PreparedImport, ImportError> {
        let target = validated_import_target(&plan.target)?;

        let expected = self.check_import_plan(&plan)?;

        match &mut self.stage {
            StageAdapter::Unavailable(stage) => stage.prepare(),
            StageAdapter::Native(stage) => {
                let id = reserve_import(&mut self.connection, plan.profile, expected, &target)?;
                let allocation = ImportAllocation {
                    id,
                    revision: marduk_core::ids::InstalledRevisionId::new(id.get()),
                };
                // The adapter validates the bound archive digest before the
                // reviewed mapper runs; a refusal leaves only an unreceipted
                // reservation for `reconcile` to reclaim.
                let receipt = {
                    let mut record_owner = owner_recorder(&mut self.connection, id);
                    stage.stage_selected(
                        guard,
                        allocation,
                        &mut input,
                        expected_archive_sha256,
                        map,
                        &mut record_owner,
                    )?
                };
                finish_prepared(
                    &mut self.connection,
                    &plan,
                    id,
                    receipt.evidence(),
                    receipt.mapping().to_owned(),
                )
            }
            #[cfg(test)]
            StageAdapter::Fixture(stage) => stage.prepare_selected(
                &mut self.connection,
                &self.root,
                &mut input,
                plan.profile,
                plan.expected_revision,
                target,
                expected_archive_sha256,
                map,
            ),
        }
    }

    /// Validate a begin-import plan against the live profile documents and
    /// return the token the reservation must bind. The editable document is the
    /// token authority: a preview and an apply both compare the scoped token,
    /// never a SQL counter.
    fn check_import_plan(&mut self, plan: &BeginImport) -> Result<[u8; 32], ImportError> {
        // No qualified private stage means no preview can bind an archive at
        // all; report that before token or member refusals.
        if !self.stage.available() {
            return Err(ImportError::StageUnavailable);
        }
        // A locked profile refuses before any stage reservation.
        let registration = self.registration(plan.profile.get())?;
        let directory = self.profile_directory(&registration)?;
        if read_profile(&directory)
            .map_err(profile_error)?
            .value
            .locked
        {
            return Err(ImportError::ProfileLocked);
        }
        // Both editable documents must be readable before a stage is reserved.
        let modlist = read_modlist(&directory).map_err(profile_error)?;
        let token = self.profile_token(plan.profile)?;
        if token != plan.expected_revision {
            return Err(ImportError::StalePlan);
        }
        match &plan.target {
            ImportTarget::Append { .. } => {}
            ImportTarget::InsertBefore { anchor, .. } => {
                import_anchor(&modlist.value, *anchor)?;
            }
            ImportTarget::Replace { member } => self.ensure_member(plan.profile, member.get())?,
        }
        Ok(*token.as_bytes())
    }

    /// Prepare a reinstall bound to the member's latest committed source digest.
    pub fn prepare_reinstall_mapped<M>(
        &mut self,
        input: impl Read,
        plan: BeginImport,
        expected_archive_sha256: [u8; 32],
        map: M,
    ) -> Result<PreparedImport, ImportError>
    where
        M: FnMut(&[RelativePath]) -> Result<ImportMapping, ImportError>,
    {
        self.prepare_mapped(input, plan, Some(expected_archive_sha256), map)
    }

    fn prepare_mapped<M>(
        &mut self,
        input: impl Read,
        plan: BeginImport,
        expected_archive_sha256: Option<[u8; 32]>,
        map: M,
    ) -> Result<PreparedImport, ImportError>
    where
        M: FnMut(&[RelativePath]) -> Result<ImportMapping, ImportError>,
    {
        let target = validated_import_target(&plan.target)?;

        let _guard = self.lock()?;
        let expected = self.check_import_plan(&plan)?;
        let mut input = input;

        let prepared = match &mut self.stage {
            StageAdapter::Unavailable(stage) => stage.prepare(),
            StageAdapter::Native(stage) => {
                let id = reserve_import(&mut self.connection, plan.profile, expected, &target)?;
                let allocation = ImportAllocation {
                    id,
                    revision: marduk_core::ids::InstalledRevisionId::new(id.get()),
                };
                let receipt = {
                    let mut record_owner = owner_recorder(&mut self.connection, id);
                    stage.stage_mapped(&_guard, allocation, &mut input, map, &mut record_owner)?
                };
                finish_prepared(
                    &mut self.connection,
                    &plan,
                    id,
                    receipt.evidence(),
                    receipt.mapping().to_owned(),
                )
            }
            #[cfg(test)]
            StageAdapter::Fixture(stage) => stage.prepare(
                &mut self.connection,
                &self.root,
                &mut input,
                plan.profile,
                plan.expected_revision,
                target,
                map,
            ),
        }?;

        if let Some(expected) = expected_archive_sha256 {
            if prepared.archive_sha256 != expected {
                self.abandon_prepared(&_guard, prepared.id)?;
                return Err(ImportError::StageChanged);
            }
        }
        Ok(prepared)
    }

    /// Remove a stage whose source digest no longer matches the reinstall
    /// binding, and tombstone its row so a stray apply cannot publish it.
    fn abandon_prepared(&mut self, guard: &WriterGuard, id: ImportId) -> Result<(), ImportError> {
        let record = load_import(&self.connection, id)?;
        let stage = StageRecord {
            id,
            archive_sha256: record.archive_sha256,
            owner: record.owner.clone(),
            files: stored_files(&self.connection, id)?,
        };
        let _ = self.stage.reclaim(guard, &self.root, &stage);
        self.connection
            .execute(
                "UPDATE imports SET state = 'discarded' \
                 WHERE id = ?1 AND state = 'prepared'",
                [sql_import_id(id)?],
            )
            .map_err(storage_error)?;
        Ok(())
    }

    /// The archive digest recorded by the member's latest committed import.
    pub fn member_import_digest(
        &self,
        profile: ProfileId,
        member: MemberId,
    ) -> Result<[u8; 32], ImportError> {
        // The digest belongs to the import that produced the member's current
        // payload (`imports.mod_id`), not to a profile-local receipt that merely
        // snapshotted the row. A copied profile shares the modId without owning
        // the import, and only the writer's archive may reinstall those bytes.
        let registration = self.registration(profile.get())?;
        let directory = self.profile_directory(&registration)?;
        let modlist = read_modlist(&directory).map_err(profile_error)?;
        let mod_id = modlist
            .value
            .rows
            .iter()
            .find_map(|row| match row {
                Row::Mod {
                    member_id, mod_id, ..
                } if *member_id == member.get() => Some(*mod_id),
                _ => None,
            })
            .ok_or(ImportError::InvalidRequest)?;
        let digest: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT archive_sha FROM imports \
                 WHERE mod_id = ?1 AND state = 'committed' \
                 ORDER BY id ASC LIMIT 1",
                [sql_id(mod_id)?],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?;
        digest
            .ok_or(ImportError::StageChanged)?
            .try_into()
            .map_err(|_| ImportError::StageChanged)
    }

    /// Publish a prepared ZIP append.
    ///
    /// The payload directory moves to a freshly allocated `mods/<modId>` before
    /// the row becomes visible, and only `modlist.toml` is the visibility point.
    /// A cut after the recorded intent and before the success receipt is
    /// `ImportNotPrepared` on retry: it is never resumed or inferred.
    pub fn publish_import(&mut self, id: ImportId) -> Result<ProfileSnapshot, ImportError> {
        let guard = self.lock()?;
        self.publish_import_with_guard(&guard, id)
    }

    pub(crate) fn publish_import_with_guard(
        &mut self,
        guard: &WriterGuard,
        id: ImportId,
    ) -> Result<ProfileSnapshot, ImportError> {
        let record = load_import(&self.connection, id)?;

        // Replay precedence: a committed ID reports its recorded result even
        // when the profile has moved on since.
        if record.state == ImportState::Committed {
            return read_result_snapshot(&self.connection, id);
        }
        if record.state != ImportState::Prepared || record.publication == Publication::Intended {
            return Err(ImportError::ImportNotPrepared);
        }

        let stage = StageRecord {
            id,
            archive_sha256: record.archive_sha256,
            owner: record.owner.clone(),
            files: stored_files(&self.connection, id)?,
        };
        self.stage.reobserve(guard, &self.root, &stage)?;

        if self.profile_token(record.profile)? != record.expected_revision {
            return Err(ImportError::StalePlan);
        }
        if self
            .profile_view(record.profile.get())
            .map(|view| view.header.locked)?
        {
            return Err(ImportError::ProfileLocked);
        }
        let target = record.target.clone();
        let registration = self.registration(record.profile.get())?;
        // Apply belongs to the profile selected when the import was previewed.
        // A moved selection is a stale plan, refused before an ID is burned or
        // the staged folder moves.
        if self.selected_profile(registration.installation_id)? != Some(record.profile.get()) {
            return Err(ImportError::StalePlan);
        }
        let directory = self.profile_directory(&registration)?;
        let current = read_modlist(&directory).map_err(profile_error)?;
        let insertion = match &target {
            ImportTarget::InsertBefore { anchor, .. } => import_anchor(&current.value, *anchor)?,
            _ => current.value.rows.len(),
        };

        // A non-replayable intent before the move: a later attempt for this ID
        // reports `ImportNotPrepared` instead of adopting the moved folder.
        let mod_id = allocate(&mut self.connection, "mod", 0)?;
        self.mark_publication_intent(id, mod_id)?;

        self.move_stage_payload(id, mod_id)?;
        let identity = match crate::profile_files::directory_identity(
            &self.root.join(MODS_DIR).join(mod_id.to_string()),
        ) {
            Ok(identity) => identity,
            Err(_) => return Err(ImportError::Storage),
        };
        self.connection
            .execute(
                "INSERT INTO mods (id, directory_identity) VALUES (?1, ?2)",
                params![sql_id(mod_id)?, identity],
            )
            .map_err(storage_error)?;

        // The visibility point: one complete `modlist.toml` write.
        let mut next = current.value.clone();
        match target {
            ImportTarget::Append { display_name }
            | ImportTarget::InsertBefore { display_name, .. } => {
                let floor = next.rows.iter().map(Row::member_id).max().unwrap_or(0);
                let member_id = allocate(&mut self.connection, "member", floor)?;
                next.rows.insert(
                    insertion,
                    Row::Mod {
                        member_id,
                        mod_id,
                        name: display_name,
                        enabled: true,
                        notes: String::new(),
                        url: String::new(),
                        properties: BTreeMap::new(),
                    },
                );
            }
            ImportTarget::Replace { member } => {
                let row = next
                    .rows
                    .iter_mut()
                    .find(|row| row.member_id() == member.get())
                    .ok_or(ImportError::MemberNotFound)?;
                match row {
                    Row::Mod {
                        mod_id: existing, ..
                    } => *existing = mod_id,
                    Row::Separator { .. } => return Err(ImportError::InvalidRequest),
                }
            }
        }
        write_modlist(&directory, &current.at, &next).map_err(profile_error)?;

        let raw = crate::profile_files::read_checked(&directory.join(MODLIST_FILE))
            .map_err(profile_error)?;
        let result = revision_token(record.profile.get(), &crate::profile_files::sha256(&raw));
        self.commit_receipt(id, record.profile, result)?;
        read_result_snapshot(&self.connection, id)
    }

    /// Recorded display names from the publication receipt, independent of the
    /// live document the profile may have edited since.
    pub fn import_result_names(
        &self,
        id: ImportId,
    ) -> Result<BTreeMap<MemberId, String>, ImportError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT member_id, display_name FROM import_result_members \
                 WHERE import_id = ?1 ORDER BY ordinal ASC",
            )
            .map_err(storage_error)?;
        let rows = statement
            .query_map([sql_import_id(id)?], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(storage_error)?;
        let mut names = BTreeMap::new();
        for row in rows {
            let (member, name) = row.map_err(storage_error)?;
            names.insert(MemberId::new(positive_id(member)?), name);
        }
        Ok(names)
    }

    fn mark_publication_intent(&mut self, id: ImportId, mod_id: u64) -> Result<(), ImportError> {
        let changed = self
            .connection
            .execute(
                "UPDATE imports SET publication = 'intended', mod_id = ?1 \
                 WHERE id = ?2 AND state = 'prepared' AND publication = 'none'",
                params![sql_id(mod_id)?, sql_import_id(id)?],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err(ImportError::ImportNotPrepared);
        }
        Ok(())
    }

    /// Move the complete staged payload directory to its new mod name without
    /// replacing an existing one, then verify the moved bytes against the
    /// staged receipt.
    fn move_stage_payload(&mut self, id: ImportId, mod_id: u64) -> Result<(), ImportError> {
        let revisions_path = self.root.join(REVISIONS_DIR);
        let mods_path = self.root.join(MODS_DIR);
        let revisions = marduk_platform::open_private_child_directory_existing(
            &self.root_handle,
            REVISIONS_DIR,
        )
        .map_err(|_| ImportError::StageUnavailable)?;
        let mods = marduk_platform::open_private_child_directory(&self.root_handle, MODS_DIR)
            .map_err(|_| ImportError::Storage)?;
        let import_name = id.get().to_string();
        let revision =
            marduk_platform::open_private_child_directory_existing(&revisions, &import_name)
                .map_err(|_| ImportError::StageUnavailable)?;
        let payload =
            marduk_platform::open_private_child_directory_existing(&revision, PAYLOAD_DIR)
                .map_err(|_| ImportError::StageUnavailable)?;
        drop(payload);
        let destination = mods_path.join(mod_id.to_string());
        if std::fs::symlink_metadata(&destination).is_ok() {
            return Err(ImportError::Storage);
        }
        marduk_platform::effects::move_directory_noreplace(
            &revision,
            PAYLOAD_DIR,
            &mods,
            &mod_id.to_string(),
            &revisions_path.join(&import_name).join(PAYLOAD_DIR),
            &destination,
        )
        .map_err(|_| ImportError::Storage)?;
        marduk_platform::effects::sync_bound_directory(&mods, &mods_path)
            .map_err(|_| ImportError::Storage)?;

        for file in stored_files(&self.connection, id)? {
            let path = crate::mod_folders::source_path(&self.root, mod_id, file.path.as_str());
            let bytes = std::fs::read(&path).map_err(|_| ImportError::StageChanged)?;
            if bytes.len() as u64 != file.len || crate::profile_files::sha256(&bytes) != file.sha {
                return Err(ImportError::StageChanged);
            }
        }
        Ok(())
    }

    fn commit_receipt(
        &mut self,
        id: ImportId,
        profile: ProfileId,
        result: [u8; 32],
    ) -> Result<(), ImportError> {
        let registration = self.registration(profile.get())?;
        let directory = self.profile_directory(&registration)?;
        let modlist = read_modlist(&directory).map_err(profile_error)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_error)?;
        for (ordinal, row) in modlist.value.rows.iter().filter_map(mod_member).enumerate() {
            transaction
                .execute(
                    "INSERT INTO import_result_members \
                     (import_id, ordinal, member_id, mod_id, enabled, display_name) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        sql_import_id(id)?,
                        i64::try_from(ordinal).map_err(|_| ImportError::Storage)?,
                        sql_id(row.member_id)?,
                        sql_id(row.mod_id)?,
                        i64::from(row.enabled),
                        row.name,
                    ],
                )
                .map_err(storage_error)?;
        }
        let changed = transaction
            .execute(
                "UPDATE imports SET state = 'committed', result_revision = ?1 \
                 WHERE id = ?2 AND state = 'prepared' AND publication = 'intended'",
                params![result.as_slice(), sql_import_id(id)?],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err(ImportError::Storage);
        }
        transaction.commit().map_err(storage_error)
    }

    /// Whether one row's mod identity is registered, for a preview target.
    pub fn ensure_member(&self, profile: ProfileId, member_id: u64) -> Result<(), ImportError> {
        let registration = self.registration(profile.get())?;
        let directory = self.profile_directory(&registration)?;
        let modlist = read_modlist(&directory).map_err(profile_error)?;
        match modlist
            .value
            .rows
            .iter()
            .find(|row| row.member_id() == member_id)
        {
            Some(Row::Mod { .. }) => Ok(()),
            Some(Row::Separator { .. }) => Err(ImportError::InvalidRequest),
            None => Err(ImportError::MemberNotFound),
        }
    }

    pub fn discard_import(&mut self, id: ImportId) -> Result<(), ImportError> {
        let _guard = self.lock()?;
        let record = load_import(&self.connection, id)?;
        match record.state {
            ImportState::Committed => return Err(ImportError::ImportNotPrepared),
            ImportState::Writing | ImportState::Prepared | ImportState::Discarded => {}
        }

        // Without a stage adapter there is no ownership receipt, so nothing can
        // be proven or removed; leave the row untouched.
        if !self.stage.available() {
            return Err(ImportError::StageUnavailable);
        }

        if record.state != ImportState::Discarded {
            // Tombstone before any reclamation so an interruption is retryable.
            let changed = self
                .connection
                .execute(
                    "UPDATE imports SET state = 'discarded' \
                     WHERE id = ?1 AND state IN ('writing', 'prepared')",
                    [sql_import_id(id)?],
                )
                .map_err(storage_error)?;
            if changed != 1 {
                return Err(ImportError::Storage);
            }
        }

        if is_published(&self.connection, id)? {
            return Err(ImportError::ImportNotPrepared);
        }

        match (record.archive_sha256, record.owner.as_deref()) {
            (Some(archive_sha256), Some(owner)) => {
                let stage = StageRecord {
                    id,
                    archive_sha256: Some(archive_sha256),
                    owner: Some(owner.to_vec()),
                    files: stored_files(&self.connection, id)?,
                };
                self.stage.reclaim(&_guard, &self.root, &stage).map(|_| ())
            }
            // A partial reservation has no complete receipt; its directory
            // identity is the only proof, and the adapter refuses when that is
            // missing or the directory is not empty.
            (_, owner) => self
                .stage
                .reclaim_reservation(&_guard, &self.root, id, owner)
                .map(|_| ()),
        }
    }

    /// Verify prepared stages and account for abandoned reservations.
    ///
    /// Only stages that the private adapter re-observes intact are reported as
    /// pending. A changed or unavailable stage stays `prepared` in the catalog
    /// but is not presented as intact. Owned `writing` reservations are
    /// tombstoned before the adapter reclaims them; non-empty unowned ones stay
    /// quarantined, while an empty unowned directory is removed because it
    /// holds no bytes. Committed and prepared bytes are never reclaimed here.
    ///
    /// A reservation owns `revisions/<id>` from the moment its row commits: the
    /// row is the path authority and the adapter records the native directory
    /// identity before it writes the first archive byte. A crash before that
    /// identity write therefore leaves an empty owned directory, which the
    /// adapter removes without needing a receipt; any directory with bytes and
    /// no receipt is quarantined, never guessed at.
    pub fn reconcile(&mut self) -> Result<ReconcileReport, ImportError> {
        let _guard = self.lock()?;

        let prepared = import_ids_in_state(&self.connection, "prepared")?;
        let writing = import_ids_in_state(&self.connection, "writing")?;
        let discarded = import_ids_in_state(&self.connection, "discarded")?;
        let mut report = ReconcileReport::default();

        // A tombstone may survive a crash or a failed reclaim. Retry cleanup
        // for rows whose ownership receipt is intact (or whose stage is
        // provably empty); committed and unprovable entries are never touched.
        for id in discarded {
            let record = load_import(&self.connection, id)?;
            if is_published(&self.connection, id)? {
                report.quarantine(id, QuarantineReason::Published);
                continue;
            }
            match self.reclaim_abandoned(&_guard, &record) {
                Ok(true) => report.reclaimed.push(id),
                Ok(false) => {}
                Err(ImportError::StageChanged) => {
                    report.quarantine(id, QuarantineReason::StageChanged)
                }
                Err(ImportError::StageUnavailable) => {
                    report.quarantine(id, QuarantineReason::StageUnavailable)
                }
                Err(error) => return Err(error),
            }
        }

        for id in writing {
            let record = load_import(&self.connection, id)?;
            if is_published(&self.connection, id)? {
                report.quarantine(id, QuarantineReason::Published);
                continue;
            }
            if record.owner.is_none() {
                // No identity receipt: the adapter removes this reservation only
                // when the directory is empty, otherwise it refuses and the
                // bytes stay.
                match self
                    .stage
                    .reclaim_reservation(&_guard, &self.root, id, None)
                {
                    Ok(_) => {
                        self.tombstone(id)?;
                        report.reclaimed.push(id);
                    }
                    Err(ImportError::StageChanged) => {
                        report.quarantine(id, QuarantineReason::OwnershipMissing)
                    }
                    Err(ImportError::StageUnavailable) => {
                        report.quarantine(id, QuarantineReason::StageUnavailable)
                    }
                    Err(error) => return Err(error),
                }
                continue;
            }

            // Tombstone before reclamation so an interruption is retryable.
            self.tombstone(id)?;
            match self
                .stage
                .reclaim_reservation(&_guard, &self.root, id, record.owner.as_deref())
            {
                Ok(_) => report.reclaimed.push(id),
                Err(ImportError::StageChanged) => {
                    report.quarantine(id, QuarantineReason::StageChanged)
                }
                Err(ImportError::StageUnavailable) => {
                    report.quarantine(id, QuarantineReason::StageUnavailable)
                }
                Err(error) => return Err(error),
            }
        }

        for id in prepared {
            let record = load_import(&self.connection, id)?;
            let stage = StageRecord {
                id,
                archive_sha256: record.archive_sha256,
                owner: record.owner,
                files: stored_files(&self.connection, id)?,
            };
            match self.stage.reobserve(&_guard, &self.root, &stage) {
                Ok(()) => report.prepared.push(id),
                Err(ImportError::StageChanged) => {
                    report.quarantine(id, QuarantineReason::StageChanged)
                }
                Err(ImportError::StageUnavailable) => {
                    report.quarantine(id, QuarantineReason::StageUnavailable)
                }
                Err(error) => return Err(error),
            }
        }
        Ok(report)
    }

    /// Tombstone a still-`writing` reservation before its bytes are reclaimed.
    fn tombstone(&mut self, id: ImportId) -> Result<(), ImportError> {
        let changed = self
            .connection
            .execute(
                "UPDATE imports SET state = 'discarded' \
                 WHERE id = ?1 AND state = 'writing'",
                [sql_import_id(id)?],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err(ImportError::Storage);
        }
        Ok(())
    }

    /// Reclaim one abandoned import. A complete receipt re-observes the exact
    /// staged files; a partial reservation proves only its directory identity.
    /// Returns whether a directory was actually removed.
    fn reclaim_abandoned(
        &mut self,
        guard: &WriterGuard,
        record: &ImportRecord,
    ) -> Result<bool, ImportError> {
        match (record.archive_sha256, record.owner.as_deref()) {
            (Some(archive_sha256), Some(owner)) => {
                let stage = StageRecord {
                    id: record.id,
                    archive_sha256: Some(archive_sha256),
                    owner: Some(owner.to_vec()),
                    files: stored_files(&self.connection, record.id)?,
                };
                self.stage.reclaim(guard, &self.root, &stage)
            }
            (_, owner) => self
                .stage
                .reclaim_reservation(guard, &self.root, record.id, owner),
        }
    }

    /// Pin library revision and source files during deployment validation.
    /// Journal writes take a separate gate and can run inside this guard.
    pub fn lock(&self) -> Result<WriterGuard, ImportError> {
        self.gate.try_lock().map_err(gate_error)
    }

    /// Read-only catalog access for evidence queries owned by another storage
    /// module. Draft and plan documents own their own state; SQL rows here are
    /// the existing import receipts, never a mirror of the documents.
    pub(crate) fn connection(&self) -> &Connection {
        &self.connection
    }

    pub(crate) fn import_is_pre_intent(&self, id: ImportId) -> Result<bool, ImportError> {
        let record = load_import(&self.connection, id)?;
        Ok(record.state == ImportState::Prepared && record.publication == Publication::None)
    }

    /// Allocate an identity for a profile-owned installer document. It shares
    /// the existing mod high-water sequence so IDs stay monotonic across a
    /// reopened catalog without a schema change; a burned value leaves a gap,
    /// never a reused name.
    pub(crate) fn allocate_installer_identity(&mut self) -> Result<u64, ImportError> {
        allocate(&mut self.connection, "mod", 0)
    }

    /// The root writer gate for app-owned writes outside the catalog tables.
    ///
    /// Baseline capture takes this before the library gate so it composes with
    /// the deploy adapter's root gate rather than racing it.
    pub fn root_lock(&self) -> Result<WriterGuard, ImportError> {
        let gate = WriterGate::open_at(&self.root_handle, crate::schema::ROOT_LOCK_FILE)
            .map_err(gate_error)?;
        gate.try_lock().map_err(gate_error)
    }

    fn lock_edit(&self) -> Result<WriterGuard, ProfileEditError> {
        self.gate.try_lock().map_err(|error| match error {
            GateError::Busy => ProfileEditError::Busy,
            GateError::Unavailable | GateError::Io => ProfileEditError::Storage,
        })
    }

    /// Proof-lane installation row so a witness can register profiles without a
    /// real game tree. No client request reaches this.
    #[doc(hidden)]
    pub fn proof_seed_installation(&mut self) {
        self.connection
            .execute(
                "INSERT OR IGNORE INTO installations \
                 (id, selected, location, installation, data, game_key) \
                 VALUES (1, 1, x'00', x'00', x'00', 'skyrim_se')",
                [],
            )
            .unwrap();
    }

    /// Test-only constructor used by the frozen library contract oracle.
    #[cfg(test)]
    pub(crate) fn open_for_test(root: &Path) -> Result<Self, ImportError> {
        let mut catalog = Self::open(root)?;
        catalog.stage = StageAdapter::Fixture(FixtureStage);
        Ok(catalog)
    }

    /// Test-only constructor for the refused stage configuration: the same
    /// adapter an unqualified volume selects, with no test fake behind it.
    #[cfg(test)]
    pub(crate) fn open_unqualified_for_test(root: &Path) -> Result<Self, ImportError> {
        let mut catalog = Self::open(root)?;
        catalog.stage = Self::select_stage(false, root);
        Ok(catalog)
    }
}

/// Re-prove the root by pathname and handle.
pub(crate) fn verify_root_path(
    root: &Path,
    handle: &File,
) -> Result<(), marduk_core::root_identity::RootError> {
    marduk_platform::verify_private_directory(root, handle)
}

struct StageRecord {
    id: ImportId,
    archive_sha256: Option<[u8; 32]>,
    owner: Option<Vec<u8>>,
    files: Vec<StoredFile>,
}

/// Private stage seam. There is no public constructor or product feature that
/// can substitute another adapter.
enum StageAdapter {
    Unavailable(UnavailableStage),
    Native(NativeStage),
    #[cfg(test)]
    Fixture(FixtureStage),
}

impl StageAdapter {
    fn available(&self) -> bool {
        match self {
            Self::Unavailable(_) => false,
            Self::Native(_) => true,
            #[cfg(test)]
            Self::Fixture(_) => true,
        }
    }

    fn reobserve(
        &mut self,
        guard: &WriterGuard,
        _root: &Path,
        stage: &StageRecord,
    ) -> Result<(), ImportError> {
        match self {
            Self::Unavailable(adapter) => adapter.reobserve(),
            Self::Native(adapter) => {
                let evidence = native_evidence(stage)?;
                adapter.reobserve(guard, &evidence)
            }
            #[cfg(test)]
            Self::Fixture(adapter) => adapter.reobserve(_root, stage),
        }
    }

    fn reclaim(
        &mut self,
        guard: &WriterGuard,
        _root: &Path,
        stage: &StageRecord,
    ) -> Result<bool, ImportError> {
        match self {
            Self::Unavailable(adapter) => adapter.reclaim(),
            Self::Native(adapter) => {
                let evidence = native_evidence(stage)?;
                adapter.reclaim(guard, &evidence)
            }
            #[cfg(test)]
            Self::Fixture(adapter) => adapter.reclaim(_root, stage),
        }
    }

    /// Reclaim a reservation that has no complete stage receipt. The recorded
    /// owner (when present) is the only accepted proof; without it the adapter
    /// removes the directory only if it is empty.
    fn reclaim_reservation(
        &mut self,
        guard: &WriterGuard,
        _root: &Path,
        id: ImportId,
        owner: Option<&[u8]>,
    ) -> Result<bool, ImportError> {
        match self {
            Self::Unavailable(adapter) => adapter.reclaim_reservation(),
            Self::Native(adapter) => {
                let owner = match owner {
                    Some(blob) => Some(
                        crate::operation_journal::decode_root(blob)
                            .map_err(|_| ImportError::StageChanged)?,
                    ),
                    None => None,
                };
                adapter.reclaim_reservation(guard, id, owner.as_ref())
            }
            #[cfg(test)]
            Self::Fixture(adapter) => adapter.reclaim_reservation(_root, id, owner),
        }
    }
}

/// Refusal seam for unqualified volumes. Every prepare, re-observe and reclaim
/// is refused rather than faked, and no persisted stage can be treated as
/// intact.
struct UnavailableStage;

impl UnavailableStage {
    fn prepare(&mut self) -> Result<PreparedImport, ImportError> {
        Err(ImportError::StageUnavailable)
    }

    fn reobserve(&mut self) -> Result<(), ImportError> {
        Err(ImportError::StageUnavailable)
    }

    fn reclaim(&mut self) -> Result<bool, ImportError> {
        Err(ImportError::StageUnavailable)
    }

    fn reclaim_reservation(&mut self) -> Result<bool, ImportError> {
        Err(ImportError::StageUnavailable)
    }
}

/// Test-only fixture seam. Its owner record is synthetic and derived from the
/// staged archive bytes; it is not native evidence.
#[cfg(test)]
struct FixtureStage;

#[cfg(test)]
impl FixtureStage {
    fn prepare(
        &mut self,
        connection: &mut Connection,
        root: &Path,
        input: &mut dyn Read,
        profile: ProfileId,
        expected_revision: ProfileRevision,
        target: ImportTarget,
        mut map: impl FnMut(&[RelativePath]) -> Result<ImportMapping, ImportError>,
    ) -> Result<PreparedImport, ImportError> {
        self.prepare_outputs(
            connection,
            root,
            input,
            profile,
            expected_revision,
            target,
            None,
            OutputSelection::Legacy,
            |entries| {
                map(entries).map(|mapping| SelectiveMapping {
                    label: mapping.label,
                    targets_by_entry: mapping
                        .targets
                        .into_iter()
                        .map(|target| vec![target])
                        .collect(),
                })
            },
        )
    }

    fn prepare_selected(
        &mut self,
        connection: &mut Connection,
        root: &Path,
        input: &mut dyn Read,
        profile: ProfileId,
        expected_revision: ProfileRevision,
        target: ImportTarget,
        expected_archive_sha256: [u8; 32],
        map: impl FnMut(&[RelativePath]) -> Result<SelectiveMapping, ImportError>,
    ) -> Result<PreparedImport, ImportError> {
        self.prepare_outputs(
            connection,
            root,
            input,
            profile,
            expected_revision,
            target,
            Some(expected_archive_sha256),
            OutputSelection::Reviewed,
            map,
        )
    }

    fn prepare_outputs(
        &mut self,
        connection: &mut Connection,
        root: &Path,
        input: &mut dyn Read,
        profile: ProfileId,
        expected_revision: ProfileRevision,
        target: ImportTarget,
        expected_archive_sha256: Option<[u8; 32]>,
        selection: OutputSelection,
        mut map: impl FnMut(&[RelativePath]) -> Result<SelectiveMapping, ImportError>,
    ) -> Result<PreparedImport, ImportError> {
        let id = reserve_import(connection, profile, *expected_revision.as_bytes(), &target)?;
        let directory = revision_dir(root, id);
        fs::create_dir(&directory).map_err(|_| ImportError::Storage)?;

        let archive_sha256 = copy_archive(input, &directory.join(ARCHIVE_FILE))?;
        let owner = synthetic_owner(id, &archive_sha256);
        let owner_bytes = crate::operation_journal::encode_root(&owner);
        let changed = connection
            .execute(
                "UPDATE imports SET owner = ?1, archive_sha = ?2 \
                 WHERE id = ?3 AND state = 'writing'",
                params![
                    owner_bytes.as_slice(),
                    archive_sha256.as_slice(),
                    sql_import_id(id)?
                ],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err(ImportError::Storage);
        }
        // The fixture mirrors the native seam: the bound digest is checked
        // before the mapper runs, and the recorded owner makes the refused
        // reservation reclaimable.
        if let Some(expected) = expected_archive_sha256 {
            if archive_sha256 != expected {
                return Err(ImportError::StalePlan);
            }
        }

        let mut archive = File::open(directory.join(ARCHIVE_FILE))
            .map_err(|_| ImportError::Archive(ArchiveError::Io))?;
        let mut admitted =
            admit_archive_file(&mut archive, M1_ZIP_LIMITS).map_err(ImportError::Archive)?;
        let sources = admitted
            .entries()
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>();
        let lengths = admitted
            .entries()
            .iter()
            .map(|entry| entry.uncompressed_len)
            .collect::<Vec<_>>();
        let mapping = map(&sources)?;
        let outputs = match selection {
            OutputSelection::Reviewed => mapping.resolve_outputs(
                &lengths,
                M1_ZIP_LIMITS.max_file_bytes,
                M1_ZIP_LIMITS.max_total_bytes,
            )?,
            OutputSelection::Legacy => {
                if mapping.targets_by_entry.len() != sources.len() {
                    return Err(ImportError::InvalidPath);
                }
                mapping
                    .targets_by_entry
                    .iter()
                    .enumerate()
                    .flat_map(|(source, targets)| {
                        targets.iter().map(move |target| (source, target.clone()))
                    })
                    .collect()
            }
        };
        let mapping_label = mapping.label.clone();

        let mut writers: Vec<Option<HashingWriter>> = (0..sources.len()).map(|_| None).collect();
        let mut first_output: Vec<Option<String>> = vec![None; sources.len()];
        for (source, relative) in &outputs {
            if writers[*source].is_some() {
                continue;
            }
            let path = payload_file(&directory, relative.as_str());
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|_| ImportError::Storage)?;
            }
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|_| ImportError::Storage)?;
            writers[*source] = Some(HashingWriter::new(file));
            first_output[*source] = Some(relative.as_str().to_owned());
        }

        let mut buffer = [0u8; 64 * 1024];
        admitted
            .stream_entries(|index, reader| {
                let Some(writer) = writers.get_mut(index).and_then(Option::as_mut) else {
                    return Ok(());
                };
                loop {
                    let read = reader
                        .read(&mut buffer)
                        .map_err(|error| stream_error(selection, error, index))?;
                    if read == 0 {
                        break;
                    }
                    writer
                        .write_all(&buffer[..read])
                        .map_err(|_| ArchiveError::Io)?;
                }
                Ok(())
            })
            .map_err(ImportError::Archive)?;

        let mut staged: Vec<Option<([u8; 32], u64)>> = vec![None; sources.len()];
        let mut payload_files = Vec::with_capacity(outputs.len());
        for (source, relative) in outputs {
            let (sha256, len) = match writers[source].take() {
                Some(mut writer) => {
                    writer.flush().map_err(|_| ImportError::Storage)?;
                    let (sha256, file) = writer.finish();
                    let len = file.metadata().map_err(|_| ImportError::Storage)?.len();
                    file.sync_all().map_err(|_| ImportError::Storage)?;
                    staged[source] = Some((sha256, len));
                    (sha256, len)
                }
                None => {
                    let first = first_output[source]
                        .as_deref()
                        .ok_or(ImportError::StageChanged)?;
                    let source_path = payload_file(&directory, first);
                    let path = payload_file(&directory, relative.as_str());
                    if let Some(parent) = path.parent() {
                        fs::create_dir_all(parent).map_err(|_| ImportError::Storage)?;
                    }
                    fs::copy(&source_path, &path).map_err(|_| ImportError::Storage)?;
                    let (sha256, len) = hash_file(&path).map_err(|_| ImportError::Storage)?;
                    if staged[source] != Some((sha256, len)) {
                        return Err(ImportError::StageChanged);
                    }
                    (sha256, len)
                }
            };
            payload_files.push(PayloadFile {
                target: TargetFile {
                    root: RootRole::Data,
                    relative,
                },
                len,
                sha256,
            });
        }

        // Flush every new payload parent up through the library root. Native
        // directory durability on Windows remains Task 5.
        sync_parent_chain(&directory.join(ARCHIVE_FILE), root)?;
        for file in &payload_files {
            let path = payload_file(&directory, file.target.relative.as_str());
            sync_parent_chain(&path, root)?;
        }

        let evidence = StageEvidence {
            allocation: ImportAllocation {
                id,
                revision: InstalledRevisionId::new(id.get()),
            },
            archive_sha256,
            files: payload_files,
            owner,
        };

        let expected = evidence
            .files
            .iter()
            .map(|file| ExpectedFile {
                path: file.target.relative.as_str().to_owned(),
                len: file.len,
                sha: file.sha256,
            })
            .collect::<Vec<_>>();
        verify_files(&directory, &evidence.archive_sha256, &expected)?;

        persist_stage(
            connection,
            id,
            &evidence.archive_sha256,
            &owner_bytes,
            &evidence.files,
        )?;

        Ok(PreparedImport {
            id,
            profile,
            expected_revision,
            archive_sha256: evidence.archive_sha256,
            files: evidence.files.into_iter().map(|file| file.target).collect(),
            mapping: mapping_label,
        })
    }

    fn reobserve(&mut self, root: &Path, stage: &StageRecord) -> Result<(), ImportError> {
        let archive_sha256 = verified_owner(stage)?;
        verify_files(
            &revision_dir(root, stage.id),
            archive_sha256,
            &expected_files(&stage.files),
        )
    }

    fn reclaim(&mut self, root: &Path, stage: &StageRecord) -> Result<bool, ImportError> {
        let directory = revision_dir(root, stage.id);
        if !directory.exists() {
            return Ok(false);
        }

        verified_owner(stage)?;

        remove_file_if_present(&directory.join(ARCHIVE_FILE))?;
        for file in &stage.files {
            remove_file_if_present(&payload_file(&directory, file.path.as_str()))?;
        }
        prune_known_directories(&directory, &stage.files)?;
        if directory.exists() {
            return Err(ImportError::StageChanged);
        }
        Ok(true)
    }

    /// Fixture counterpart of the native reservation reclaim. The synthetic
    /// owner has no live identity to compare, so a recorded owner is the whole
    /// proof; without one the directory is removed only while empty.
    fn reclaim_reservation(
        &mut self,
        root: &Path,
        id: ImportId,
        owner: Option<&[u8]>,
    ) -> Result<bool, ImportError> {
        let directory = revision_dir(root, id);
        if !directory.exists() {
            return Ok(false);
        }
        if owner.is_none() {
            let empty = fs::read_dir(&directory)
                .map_err(|_| ImportError::Storage)?
                .next()
                .is_none();
            if !empty {
                return Err(ImportError::StageChanged);
            }
        }
        fs::remove_dir_all(&directory).map_err(|_| ImportError::Storage)?;
        if directory.exists() {
            return Err(ImportError::StageChanged);
        }
        Ok(true)
    }
}

#[cfg(test)]
fn verified_owner(stage: &StageRecord) -> Result<&[u8; 32], ImportError> {
    let (archive_sha256, owner) = fixture_receipt(stage)?;
    let expected_owner =
        crate::operation_journal::encode_root(&synthetic_owner(stage.id, archive_sha256));
    if owner != expected_owner.as_slice() {
        return Err(ImportError::StageChanged);
    }
    Ok(archive_sha256)
}

fn identity_mapping(entries: &[RelativePath]) -> Result<ImportMapping, ImportError> {
    Ok(ImportMapping {
        label: "none".to_owned(),
        targets: entries.to_vec(),
    })
}

fn validate_label(raw: &str) -> Result<String, ImportError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 120 || trimmed.chars().any(char::is_control) {
        return Err(ImportError::InvalidName);
    }
    Ok(trimmed.to_owned())
}

/// Record the adapter-issued stage owner on the reserved `writing` row. The
/// owner is the only proof that lets `reconcile` reclaim the revision.
fn owner_recorder(
    connection: &mut Connection,
    id: ImportId,
) -> impl FnMut(&RootIdentity) -> Result<(), ImportError> + '_ {
    move |owner| {
        let owner = crate::operation_journal::encode_root(owner);
        let changed = connection
            .execute(
                "UPDATE imports SET owner = ?1 \
                 WHERE id = ?2 AND state = 'writing'",
                params![owner.as_slice(), sql_import_id(id)?],
            )
            .map_err(storage_error)?;
        if changed != 1 {
            return Err(ImportError::Storage);
        }
        Ok(())
    }
}

/// Persist a complete stage receipt and shape the caller-visible preparation.
fn finish_prepared(
    connection: &mut Connection,
    plan: &BeginImport,
    id: ImportId,
    evidence: &StageEvidence,
    mapping: String,
) -> Result<PreparedImport, ImportError> {
    persist_stage(
        connection,
        id,
        &evidence.archive_sha256,
        &crate::operation_journal::encode_root(&evidence.owner),
        &evidence.files,
    )?;
    Ok(PreparedImport {
        id,
        profile: plan.profile,
        expected_revision: plan.expected_revision,
        archive_sha256: evidence.archive_sha256,
        files: evidence
            .files
            .iter()
            .map(|file| file.target.clone())
            .collect(),
        mapping,
    })
}

fn import_anchor(modlist: &ModlistDocument, anchor: MemberId) -> Result<usize, ImportError> {
    modlist
        .rows
        .iter()
        .position(|row| row.member_id() == anchor.get())
        .ok_or(ImportError::MemberNotFound)
}

fn validated_import_target(target: &ImportTarget) -> Result<ImportTarget, ImportError> {
    Ok(match target {
        ImportTarget::Append { display_name } => ImportTarget::Append {
            display_name: validate_label(display_name)?,
        },
        ImportTarget::InsertBefore {
            display_name,
            anchor,
        } => ImportTarget::InsertBefore {
            display_name: validate_label(display_name)?,
            anchor: *anchor,
        },
        ImportTarget::Replace { member } => ImportTarget::Replace { member: *member },
    })
}

fn reserve_import(
    connection: &mut Connection,
    profile: ProfileId,
    expected_revision: [u8; 32],
    target: &ImportTarget,
) -> Result<ImportId, ImportError> {
    let profile_value = sql_profile_id(profile)?;
    let (kind, display_name, member_id) = match target {
        ImportTarget::Append { display_name } => ("append", Some(display_name.as_str()), None),
        ImportTarget::InsertBefore {
            display_name,
            anchor,
        } => (
            "insert_before",
            Some(display_name.as_str()),
            Some(sql_member_id(*anchor)?),
        ),
        ImportTarget::Replace { member } => ("replace", None, Some(sql_member_id(*member)?)),
    };

    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;

    let registered: Option<i64> = transaction
        .query_row(
            "SELECT 1 FROM profiles WHERE id = ?1 AND removed = 0",
            [profile_value],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    if registered.is_none() {
        return Err(ImportError::Storage);
    }

    // The reserved id is the ownership authority for `revisions/<id>`. The
    // adapter records the native directory identity before it writes the first
    // archive byte, so every state after this commit is either reclaimable from
    // a recorded receipt or provably empty.
    transaction
        .execute(
            "INSERT INTO imports \
             (profile_id, expected_revision, target, display_name, member_id, state) \
             VALUES (?1, ?2, ?3, ?4, ?5, 'writing')",
            params![
                profile_value,
                expected_revision.as_slice(),
                kind,
                display_name,
                member_id
            ],
        )
        .map_err(storage_error)?;

    let rowid = transaction.last_insert_rowid();
    let id = ImportId::try_from_u64(u64::try_from(rowid).map_err(|_| ImportError::Storage)?)?;
    transaction.commit().map_err(storage_error)?;
    Ok(id)
}

#[cfg(test)]
fn copy_archive(input: &mut dyn Read, path: &Path) -> Result<[u8; 32], ImportError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| ImportError::Storage)?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|_| ImportError::Archive(ArchiveError::Io))?;
        if read == 0 {
            break;
        }
        total = total.checked_add(read as u64).ok_or(ImportError::Archive(
            ArchiveError::LimitExceeded {
                kind: marduk_core::import::LimitKind::ArchiveBytes,
            },
        ))?;
        if total > M1_ZIP_LIMITS.max_archive_bytes {
            return Err(ImportError::Archive(ArchiveError::LimitExceeded {
                kind: marduk_core::import::LimitKind::ArchiveBytes,
            }));
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|_| ImportError::Storage)?;
    }

    file.sync_all().map_err(|_| ImportError::Storage)?;
    Ok(hasher.finalize().into())
}

#[cfg(test)]
struct HashingWriter {
    file: File,
    hasher: Sha256,
}

#[cfg(test)]
impl HashingWriter {
    fn new(file: File) -> Self {
        Self {
            file,
            hasher: Sha256::new(),
        }
    }

    fn finish(self) -> ([u8; 32], File) {
        (self.hasher.finalize().into(), self.file)
    }
}

#[cfg(test)]
impl std::io::Write for HashingWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let written = self.file.write(buffer)?;
        self.hasher.update(&buffer[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn persist_stage(
    connection: &mut Connection,
    id: ImportId,
    archive_sha256: &[u8; 32],
    owner: &[u8],
    files: &[PayloadFile],
) -> Result<(), ImportError> {
    let import_value = sql_import_id(id)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;

    for (ordinal, file) in files.iter().enumerate() {
        let ordinal = i64::try_from(ordinal).map_err(|_| ImportError::Storage)?;
        let len = i64::try_from(file.len).map_err(|_| ImportError::Storage)?;
        transaction
            .execute(
                "INSERT INTO staged_files (import_id, ordinal, role, path, len, sha) \
                 VALUES (?1, ?2, 'data', ?3, ?4, ?5)",
                params![
                    import_value,
                    ordinal,
                    file.target.relative.as_str(),
                    len,
                    file.sha256.as_slice()
                ],
            )
            .map_err(storage_error)?;
    }

    let changed = transaction
        .execute(
            "UPDATE imports SET state = 'prepared', archive_sha = ?1, owner = ?2 \
             WHERE id = ?3 AND state = 'writing'",
            params![archive_sha256.as_slice(), owner, import_value],
        )
        .map_err(storage_error)?;
    if changed != 1 {
        return Err(ImportError::Storage);
    }
    transaction.commit().map_err(storage_error)
}

/// Build the resolver snapshot from a parsed modlist.
fn named_profile(
    profile: ProfileId,
    revision: ProfileRevision,
    modlist: &ModlistDocument,
) -> NamedProfile {
    let mut members = Vec::new();
    let mut names = BTreeMap::new();
    for row in &modlist.rows {
        if let Row::Mod {
            member_id,
            mod_id,
            name,
            enabled,
            ..
        } = row
        {
            let member = MemberId::new(*member_id);
            members.push(ProfileMember {
                id: member,
                mod_id: ModId::new(*mod_id),
                enabled: *enabled,
            });
            names.insert(member, name.clone());
        }
    }
    NamedProfile {
        snapshot: ProfileSnapshot {
            id: profile,
            revision,
            members,
        },
        names,
    }
}

fn header_record(
    registration: &Registration,
    profile: &Document<ProfileDocument>,
) -> ProfileHeaderRecord {
    ProfileHeaderRecord {
        id: registration.id,
        installation_id: registration.installation_id,
        name: profile.value.name.clone(),
        hidden: profile.value.hidden,
        locked: profile.value.locked,
        is_default: registration.is_default,
        at: profile.at.clone(),
    }
}

fn view_record(
    registration: &Registration,
    profile: &Document<ProfileDocument>,
    modlist: &Document<ModlistDocument>,
) -> ProfileViewRecord {
    ProfileViewRecord {
        header: header_record(registration, profile),
        modlist_at: modlist.at.clone(),
        rows: modlist
            .value
            .rows
            .iter()
            .map(|row| match row {
                Row::Mod {
                    member_id,
                    mod_id,
                    name,
                    enabled,
                    notes,
                    url,
                    properties,
                } => ProfileRowRecord {
                    member_id: *member_id,
                    mod_id: Some(*mod_id),
                    kind: ProfileRowKind::Mod,
                    name: name.clone(),
                    enabled: *enabled,
                    notes: notes.clone(),
                    url: url.clone(),
                    properties: properties.clone(),
                    locked: false,
                },
                Row::Separator {
                    member_id,
                    name,
                    locked,
                } => ProfileRowRecord {
                    member_id: *member_id,
                    mod_id: None,
                    kind: ProfileRowKind::Separator,
                    name: name.clone(),
                    enabled: false,
                    notes: String::new(),
                    url: String::new(),
                    properties: BTreeMap::new(),
                    locked: *locked,
                },
            })
            .collect(),
    }
}

fn mod_member(row: &Row) -> Option<ModMember<'_>> {
    match row {
        Row::Mod {
            member_id,
            mod_id,
            name,
            enabled,
            ..
        } => Some(ModMember {
            member_id: *member_id,
            mod_id: *mod_id,
            name,
            enabled: *enabled,
        }),
        Row::Separator { .. } => None,
    }
}

struct ModMember<'a> {
    member_id: u64,
    mod_id: u64,
    name: &'a str,
    enabled: bool,
}

/// Index of one mod row, or `InvalidRequest` for a missing row or separator.
fn mod_index(modlist: &ModlistDocument, member_id: u64) -> Result<usize, ProfileEditError> {
    modlist
        .rows
        .iter()
        .position(|row| row.member_id() == member_id && !row.is_separator())
        .ok_or(ProfileEditError::InvalidRequest)
}

/// Indices of the named mod rows, rejecting duplicates and any separator.
fn mod_indices(
    modlist: &ModlistDocument,
    member_ids: &[u64],
) -> Result<Vec<usize>, ProfileEditError> {
    let mut seen = BTreeSet::new();
    let mut indices = Vec::with_capacity(member_ids.len());
    for member in member_ids {
        if !seen.insert(*member) {
            return Err(ProfileEditError::InvalidRequest);
        }
        indices.push(mod_index(modlist, *member)?);
    }
    Ok(indices)
}

fn separator_index(modlist: &ModlistDocument, member_id: u64) -> Result<usize, ProfileEditError> {
    modlist
        .rows
        .iter()
        .position(|row| row.member_id() == member_id && row.is_separator())
        .ok_or(ProfileEditError::InvalidRequest)
}

/// Every locked separator keeps its index and the set of row IDs before it.
fn locked_prefixes_preserved(before: &ModlistDocument, after: &ModlistDocument) -> bool {
    if before.rows.len() != after.rows.len() {
        return false;
    }
    for (index, row) in before.rows.iter().enumerate() {
        let Row::Separator { locked: true, .. } = row else {
            continue;
        };
        if after.rows[index].member_id() != row.member_id() {
            return false;
        }
        let prefix = |document: &ModlistDocument| {
            document.rows[..index]
                .iter()
                .map(Row::member_id)
                .collect::<BTreeSet<_>>()
        };
        if prefix(before) != prefix(after) {
            return false;
        }
    }
    true
}

/// Copy every opaque file a profile owns except the three editable documents and
/// the private capture directory.
fn copy_profile_extras(source: &Path, staged: &StagedProfileDir) -> Result<(), ProfileFileError> {
    let mut entries: Vec<_> = std::fs::read_dir(source)
        .map_err(|_| ProfileFileError::Io)?
        .map(|entry| entry.map_err(|_| ProfileFileError::Io))
        .collect::<Result<_, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| ProfileFileError::Io)?;
        if matches!(name.as_str(), PROFILE_FILE | MODLIST_FILE | LOADORDER_FILE)
            || name == PENDING_TRANSFER_FILE
            || name.starts_with('.')
        {
            // Document pre-images and another profile's pending Move receipt are
            // never part of a copied profile.
            continue;
        }
        let metadata = std::fs::symlink_metadata(entry.path()).map_err(|_| ProfileFileError::Io)?;
        if !metadata.is_file() {
            // The private capture directory is not copied.
            continue;
        }
        staged.copy(&name, &entry.path())?;
    }
    staged.copy(LOADORDER_FILE, &source.join(LOADORDER_FILE))?;
    Ok(())
}

/// Publish an independent local export without replacing an existing file.
pub fn publish_file_map(directory: &Path, bytes: &[u8]) -> Result<PathBuf, ImportError> {
    let dir = std::path::absolute(directory).map_err(|_| ImportError::InvalidPath)?;
    marduk_platform::effects::directory_identity(&dir).map_err(|_| ImportError::InvalidPath)?;
    let handle =
        marduk_platform::effects::open_directory(&dir).map_err(|_| ImportError::InvalidPath)?;
    let nonce = crate::profile_files::nonce();
    let name = format!("file-map-{nonce}.json");
    let stage = format!(".{name}.tmp");
    let stage_path = dir.join(&stage);
    crate::profile_files::write_checked_sibling(&stage_path, bytes).map_err(profile_error)?;
    if marduk_platform::effects::move_noreplace_in(&handle, &dir, &stage, &name).is_err() {
        let _ = marduk_platform::effects::discard_document_retain(&handle, &dir, &stage);
        return Err(ImportError::Io);
    }
    marduk_platform::effects::sync_bound_directory(&handle, &dir).map_err(|_| ImportError::Io)?;
    Ok(dir.join(name))
}

/// The spelling seal of a manifest set, independent of file rules.
pub fn inventory_seal(inputs: &ResolvedInputs) -> [u8; 32] {
    crate::mod_folders::seal(&inputs.manifests)
}

pub(crate) fn file_edit_batch_pending(
    connection: &Connection,
    profile: u64,
) -> Result<bool, ImportError> {
    connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM file_edit_batches WHERE profile_id = ?1)",
            [sql_id(profile)?],
            |row| row.get(0),
        )
        .map_err(storage_error)
}

/// Exact leaf spellings owned by a recoverable file-edit batch. Only these
/// names are hidden from the mod payload inventory.
fn hidden_file_edit_artifacts(
    connection: &Connection,
) -> Result<BTreeSet<(u64, String)>, ImportError> {
    let rows = {
        let mut query = connection
            .prepare(
                "SELECT batch_id, ordinal, mod_id, source FROM file_edit_steps \
                 WHERE mod_id IS NOT NULL",
            )
            .map_err(storage_error)?;
        query
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(storage_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage_error)?
    };
    let mut hidden = BTreeSet::new();
    for (batch, ordinal, mod_id, source) in rows {
        let mod_id = u64::try_from(mod_id).map_err(|_| ImportError::Storage)?;
        let prefix = source
            .rsplit_once('/')
            .map(|(parent, _)| format!("{parent}/"))
            .unwrap_or_default();
        for suffix in ["", ".stage", ".rollback"] {
            hidden.insert((
                mod_id,
                format!("{prefix}.marduk-edit-{batch}-{ordinal}{suffix}"),
            ));
        }
    }
    Ok(hidden)
}

pub(crate) fn profile_error(error: ProfileFileError) -> ImportError {
    match error {
        ProfileFileError::InvalidProfileFile { path } => ImportError::InvalidProfileFile {
            path: path.display().to_string(),
        },
        ProfileFileError::Uncertain {
            path,
            retained_output,
        } => ImportError::ProfileUncertain {
            path: path.display().to_string(),
            retained_output: retained_output.display().to_string(),
        },
        ProfileFileError::Stale | ProfileFileError::Io => ImportError::Storage,
    }
}

fn mod_folder_error(error: ModFolderError) -> ImportError {
    match error {
        ModFolderError::Unavailable | ModFolderError::Rebound => ImportError::TargetUnavailable,
        ModFolderError::InvalidPath => ImportError::InvalidPath,
        ModFolderError::Io => ImportError::Io,
    }
}

/// A document write reports the same uncertainty on the edit routes as it does
/// on import: the published path plus the spelling that retains the previous
/// bytes. Other document failures stay `Storage`.
fn edit_file_error(error: ProfileFileError) -> ProfileEditError {
    match error {
        ProfileFileError::InvalidProfileFile { path } => ProfileEditError::InvalidProfileFile {
            path: path.display().to_string(),
        },
        ProfileFileError::Uncertain {
            path,
            retained_output,
        } => ProfileEditError::Uncertain {
            path: path.display().to_string(),
            retained_output: retained_output.display().to_string(),
        },
        _ => ProfileEditError::Storage,
    }
}

/// A stale token on the document write route is an edit plan refusal.
fn document_error(error: ProfileFileError) -> ProfileEditError {
    match error {
        ProfileFileError::Stale => ProfileEditError::StalePlan,
        other => edit_file_error(other),
    }
}

/// A refused member set keeps its exact document diagnostic on the edit route.
fn group_edit_error(error: ImportError) -> ProfileEditError {
    match error {
        ImportError::InvalidRequest => ProfileEditError::InvalidRequest,
        ImportError::InvalidProfileFile { path } => ProfileEditError::InvalidProfileFile { path },
        ImportError::ProfileUncertain {
            path,
            retained_output,
        } => ProfileEditError::Uncertain {
            path,
            retained_output,
        },
        _ => ProfileEditError::Storage,
    }
}

/// Allocate the next positive identity and burn it in the same commit.
fn allocate(
    connection: &mut Connection,
    name: &'static str,
    floor: u64,
) -> Result<u64, ImportError> {
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)?;
    let current: i64 = transaction
        .query_row(
            "SELECT high_water FROM id_allocator WHERE name = ?1",
            [name],
            |row| row.get(0),
        )
        .map_err(storage_error)?;
    let current = u64::try_from(current).map_err(|_| ImportError::Storage)?;
    let next = current
        .max(floor)
        .checked_add(1)
        .ok_or(ImportError::Storage)?;
    if next > i64::MAX as u64 {
        return Err(ImportError::Storage);
    }
    transaction
        .execute(
            "UPDATE id_allocator SET high_water = ?1 WHERE name = ?2",
            params![i64::try_from(next).map_err(|_| ImportError::Storage)?, name],
        )
        .map_err(storage_error)?;
    transaction.commit().map_err(storage_error)?;
    Ok(next)
}

fn sql_id(value: u64) -> Result<i64, ImportError> {
    if value == 0 || value > i64::MAX as u64 {
        return Err(ImportError::Storage);
    }
    Ok(value as i64)
}

fn read_result_snapshot(
    connection: &Connection,
    id: ImportId,
) -> Result<ProfileSnapshot, ImportError> {
    let import_value = sql_import_id(id)?;
    let row: Option<(i64, Option<Vec<u8>>)> = connection
        .query_row(
            "SELECT profile_id, result_revision FROM imports WHERE id = ?1",
            [import_value],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage_error)?;
    let (profile_value, result_revision) = row.ok_or(ImportError::UnknownImport)?;
    let result_revision: [u8; 32] = result_revision
        .ok_or(ImportError::Storage)?
        .try_into()
        .map_err(|_| ImportError::Storage)?;

    let rows = {
        let mut statement = connection
            .prepare(
                "SELECT member_id, mod_id, enabled FROM import_result_members \
                 WHERE import_id = ?1 ORDER BY ordinal ASC",
            )
            .map_err(storage_error)?;
        let rows = statement
            .query_map([import_value], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(storage_error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)?
    };

    let mut members = Vec::with_capacity(rows.len());
    for (member, mod_id, enabled) in rows {
        members.push(ProfileMember {
            id: MemberId::new(positive_id(member)?),
            mod_id: ModId::new(positive_id(mod_id)?),
            enabled: enabled_flag(enabled)?,
        });
    }

    Ok(ProfileSnapshot {
        id: ProfileId::new(positive_id(profile_value)?),
        revision: ProfileRevision::from_bytes(result_revision),
        members,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImportState {
    Writing,
    Prepared,
    Committed,
    Discarded,
}

impl ImportState {
    fn parse(value: &str) -> Result<Self, ImportError> {
        match value {
            "writing" => Ok(Self::Writing),
            "prepared" => Ok(Self::Prepared),
            "committed" => Ok(Self::Committed),
            "discarded" => Ok(Self::Discarded),
            _ => Err(ImportError::Storage),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Publication {
    None,
    Intended,
}

struct ImportRecord {
    id: ImportId,
    profile: ProfileId,
    expected_revision: ProfileRevision,
    target: ImportTarget,
    state: ImportState,
    publication: Publication,
    owner: Option<Vec<u8>>,
    archive_sha256: Option<[u8; 32]>,
}

fn load_import(connection: &Connection, id: ImportId) -> Result<ImportRecord, ImportError> {
    let import_value = sql_import_id(id)?;
    let row = connection
        .query_row(
            "SELECT profile_id, expected_revision, target, display_name, member_id, \
             state, publication, owner, archive_sha FROM imports WHERE id = ?1",
            [import_value],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, Option<Vec<u8>>>(7)?,
                    row.get::<_, Option<Vec<u8>>>(8)?,
                ))
            },
        )
        .optional()
        .map_err(storage_error)?
        .ok_or(ImportError::UnknownImport)?;

    let (
        profile,
        expected_revision,
        target,
        display_name,
        member_id,
        state,
        publication,
        owner,
        archive_sha,
    ) = row;
    let target = match target.as_str() {
        "append" => ImportTarget::Append {
            display_name: display_name.ok_or(ImportError::Storage)?,
        },
        "insert_before" => ImportTarget::InsertBefore {
            display_name: display_name.ok_or(ImportError::Storage)?,
            anchor: MemberId::new(positive_id(member_id.ok_or(ImportError::Storage)?)?),
        },
        "replace" => ImportTarget::Replace {
            member: MemberId::new(positive_id(member_id.ok_or(ImportError::Storage)?)?),
        },
        _ => return Err(ImportError::Storage),
    };
    let archive_sha256 = match archive_sha {
        Some(bytes) => Some(sha_from_blob(bytes)?),
        None => None,
    };
    let expected_revision: [u8; 32] = expected_revision
        .try_into()
        .map_err(|_| ImportError::Storage)?;
    let publication = match publication.as_str() {
        "none" => Publication::None,
        "intended" => Publication::Intended,
        _ => return Err(ImportError::Storage),
    };

    Ok(ImportRecord {
        id,
        profile: ProfileId::new(positive_id(profile)?),
        expected_revision: ProfileRevision::from_bytes(expected_revision),
        target,
        state: ImportState::parse(&state)?,
        publication,
        owner,
        archive_sha256,
    })
}

#[cfg_attr(not(test), allow(dead_code))]
struct StoredFile {
    path: RelativePath,
    len: u64,
    sha: [u8; 32],
}

fn stored_files(connection: &Connection, id: ImportId) -> Result<Vec<StoredFile>, ImportError> {
    let import_value = sql_import_id(id)?;
    let rows = {
        let mut statement = connection
            .prepare(
                "SELECT path, len, sha FROM staged_files \
                 WHERE import_id = ?1 ORDER BY ordinal ASC",
            )
            .map_err(storage_error)?;
        let rows = statement
            .query_map([import_value], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                ))
            })
            .map_err(storage_error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)?
    };

    let mut files = Vec::with_capacity(rows.len());
    for (path, len, sha) in rows {
        files.push(StoredFile {
            path: RelativePath::parse(&path).map_err(|_| ImportError::Storage)?,
            len: nonnegative_value(len)?,
            sha: sha_from_blob(sha)?,
        });
    }
    Ok(files)
}

#[cfg(test)]
struct ExpectedFile {
    path: String,
    len: u64,
    sha: [u8; 32],
}

#[cfg(test)]
fn verify_files(
    directory: &Path,
    archive_sha256: &[u8; 32],
    files: &[ExpectedFile],
) -> Result<(), ImportError> {
    let archive_path = directory.join(ARCHIVE_FILE);
    let (actual, _) = hash_file(&archive_path).map_err(|_| ImportError::StageChanged)?;
    if actual != *archive_sha256 {
        return Err(ImportError::StageChanged);
    }

    // The private snapshot is still a bounded, admissible container, not just
    // bytes with a matching digest.
    let mut archive = File::open(&archive_path).map_err(|_| ImportError::StageChanged)?;
    admit_archive_file(&mut archive, M1_ZIP_LIMITS).map_err(|_| ImportError::StageChanged)?;

    let payload_root = directory.join(PAYLOAD_DIR);
    let entries = fs::read_dir(directory).map_err(|_| ImportError::StageChanged)?;
    for entry in entries {
        let entry = entry.map_err(|_| ImportError::StageChanged)?;
        let name = entry.file_name();
        let kind = entry.file_type().map_err(|_| ImportError::StageChanged)?;
        match name.to_str() {
            Some(ARCHIVE_FILE) if kind.is_file() => {}
            Some(PAYLOAD_DIR) if kind.is_dir() => {}
            _ => return Err(ImportError::StageChanged),
        }
    }

    let mut found = BTreeSet::new();
    if payload_root.is_dir() {
        collect_payload_files(&payload_root, "", &mut found)?;
    } else if !files.is_empty() {
        return Err(ImportError::StageChanged);
    }

    let mut expected = BTreeSet::new();
    for file in files {
        if !expected.insert(file.path.clone()) {
            return Err(ImportError::StageChanged);
        }
        let path = payload_file(directory, &file.path);
        let (sha, len) = hash_file(&path).map_err(|_| ImportError::StageChanged)?;
        if sha != file.sha || len != file.len {
            return Err(ImportError::StageChanged);
        }
    }

    if found != expected {
        return Err(ImportError::StageChanged);
    }
    Ok(())
}

#[cfg(test)]
fn collect_payload_files(
    root: &Path,
    prefix: &str,
    found: &mut BTreeSet<String>,
) -> Result<(), ImportError> {
    let entries = fs::read_dir(root).map_err(|_| ImportError::StageChanged)?;
    for entry in entries {
        let entry = entry.map_err(|_| ImportError::StageChanged)?;
        let name = entry
            .file_name()
            .to_str()
            .map(str::to_owned)
            .ok_or(ImportError::StageChanged)?;
        let relative = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let kind = entry.file_type().map_err(|_| ImportError::StageChanged)?;
        if kind.is_dir() {
            collect_payload_files(&entry.path(), &relative, found)?;
        } else if kind.is_file() {
            found.insert(relative);
        } else {
            return Err(ImportError::StageChanged);
        }
    }
    Ok(())
}

/// Fixture counterpart of the native stream classification: reviewed staging
/// reports the same typed corruption as the skipped-member drain, while the
/// legacy seam keeps `Io`.
#[cfg(test)]
fn stream_error(selection: OutputSelection, error: std::io::Error, index: usize) -> ArchiveError {
    match selection {
        OutputSelection::Legacy => ArchiveError::Io,
        OutputSelection::Reviewed => match error.kind() {
            std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::InvalidData => {
                ArchiveError::CorruptEntry { index }
            }
            _ => ArchiveError::Io,
        },
    }
}

fn hash_file(path: &Path) -> std::io::Result<([u8; 32], u64)> {
    hash_reader(File::open(path)?)
}

pub(crate) fn hash_reader(mut file: impl Read) -> std::io::Result<([u8; 32], u64)> {
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or_else(|| std::io::Error::other("file too large"))?;
        hasher.update(&buffer[..read]);
    }
    Ok((hasher.finalize().into(), total))
}

/// Publish one checked copy of a mod folder into a private staging directory.
/// Every copied file is reread and compared by digest, and the source folder is
/// never modified.
fn copy_mod_payload(
    source: &Path,
    target: &Path,
    after_file: &mut dyn FnMut() -> Result<(), ProfileEditError>,
) -> Result<(), ProfileEditError> {
    for entry in std::fs::read_dir(source).map_err(|_| ProfileEditError::Storage)? {
        let entry = entry.map_err(|_| ProfileEditError::Storage)?;
        let from = entry.path();
        let to = target.join(entry.file_name());
        let kind = entry.file_type().map_err(|_| ProfileEditError::Storage)?;
        if kind.is_dir() {
            std::fs::create_dir(&to).map_err(|_| ProfileEditError::Storage)?;
            copy_mod_payload(&from, &to, after_file)?;
        } else if kind.is_file() {
            let mut source_file = File::open(&from).map_err(|_| ProfileEditError::Storage)?;
            let mut staged_file = File::create_new(&to).map_err(|_| ProfileEditError::Storage)?;
            std::io::copy(&mut source_file, &mut staged_file)
                .and_then(|_| staged_file.set_permissions(source_file.metadata()?.permissions()))
                .and_then(|_| staged_file.sync_all())
                .map_err(|_| ProfileEditError::Storage)?;
            drop(staged_file);
            if hash_file(&from).map_err(|_| ProfileEditError::Storage)?
                != hash_file(&to).map_err(|_| ProfileEditError::Storage)?
            {
                return Err(ProfileEditError::Storage);
            }
            after_file()?;
        } else {
            return Err(ProfileEditError::Storage);
        }
    }
    marduk_platform::effects::sync_directory(target).map_err(|_| ProfileEditError::Storage)?;
    Ok(())
}

fn is_published(connection: &Connection, id: ImportId) -> Result<bool, ImportError> {
    let import_value = sql_import_id(id)?;
    let found: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM imports WHERE id = ?1 AND state = 'committed'",
            [import_value],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage_error)?;
    Ok(found.is_some())
}

fn import_ids_in_state(connection: &Connection, state: &str) -> Result<Vec<ImportId>, ImportError> {
    let rows = {
        let mut statement = connection
            .prepare("SELECT id FROM imports WHERE state = ?1 ORDER BY id")
            .map_err(storage_error)?;
        let rows = statement
            .query_map([state], |row| row.get::<_, i64>(0))
            .map_err(storage_error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)?
    };

    let mut ids = Vec::with_capacity(rows.len());
    for value in rows {
        let value = u64::try_from(value).map_err(|_| ImportError::Storage)?;
        ids.push(ImportId::try_from_u64(value)?);
    }
    Ok(ids)
}

#[cfg(test)]
fn fixture_receipt(stage: &StageRecord) -> Result<(&[u8; 32], &[u8]), ImportError> {
    match (stage.archive_sha256.as_ref(), stage.owner.as_deref()) {
        (Some(archive_sha256), Some(owner)) => Ok((archive_sha256, owner)),
        _ => Err(ImportError::StageChanged),
    }
}

#[cfg(test)]
fn expected_files(files: &[StoredFile]) -> Vec<ExpectedFile> {
    files
        .iter()
        .map(|file| ExpectedFile {
            path: file.path.as_str().to_owned(),
            len: file.len,
            sha: file.sha,
        })
        .collect()
}

#[cfg(test)]
fn remove_file_if_present(path: &Path) -> Result<(), ImportError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ImportError::Storage),
    }
}

#[cfg(test)]
fn prune_known_directories(directory: &Path, files: &[StoredFile]) -> Result<(), ImportError> {
    // Allowed directories are exactly the payload root and the parents of
    // staged files. The archive's parent is the revision root itself.
    let mut allowed = BTreeSet::new();
    allowed.insert(PAYLOAD_DIR.to_owned());
    for file in files {
        let components = file.path.as_str().split('/').collect::<Vec<_>>();
        let mut prefix = String::new();
        for component in &components[..components.len().saturating_sub(1)] {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(component);
            allowed.insert(format!("{PAYLOAD_DIR}/{prefix}"));
        }
    }

    prune_children(directory, "", &allowed)?;
    match fs::remove_dir(directory) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
            Err(ImportError::StageChanged)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ImportError::Storage),
    }
}

#[cfg(test)]
fn prune_children(
    directory: &Path,
    relative: &str,
    allowed: &BTreeSet<String>,
) -> Result<(), ImportError> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(ImportError::Storage),
    };

    for entry in entries {
        let entry = entry.map_err(|_| ImportError::Storage)?;
        let name = entry
            .file_name()
            .to_str()
            .map(str::to_owned)
            .ok_or(ImportError::StageChanged)?;
        let child = if relative.is_empty() {
            name
        } else {
            format!("{relative}/{name}")
        };
        let kind = entry.file_type().map_err(|_| ImportError::Storage)?;

        if kind.is_dir() {
            if !allowed.contains(&child) {
                // Unexpected directory: refuse and leave it untouched.
                return Err(ImportError::StageChanged);
            }
            prune_children(&entry.path(), &child, allowed)?;
            match fs::remove_dir(entry.path()) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
                    return Err(ImportError::StageChanged);
                }
                Err(_) => return Err(ImportError::Storage),
            }
        } else {
            // Known files were removed before pruning; a remaining entry is
            // unexpected and must be preserved.
            return Err(ImportError::StageChanged);
        }
    }
    Ok(())
}

#[cfg(test)]
fn sync_parent_chain(path: &Path, root: &Path) -> Result<(), ImportError> {
    let mut current = path.parent();
    while let Some(directory) = current {
        sync_directory(directory)?;
        if directory == root {
            break;
        }
        current = directory.parent();
    }
    Ok(())
}

#[cfg(all(test, unix))]
fn sync_directory(directory: &Path) -> Result<(), ImportError> {
    File::open(directory)
        .and_then(|file| file.sync_all())
        .map_err(|_| ImportError::Storage)
}

#[cfg(all(test, not(unix)))]
fn sync_directory(_directory: &Path) -> Result<(), ImportError> {
    // Windows does not expose directory handles through std; best-effort only.
    // Native namespace durability is a Task 5 qualification, not claimed here.
    Ok(())
}

#[cfg(test)]
#[cfg(test)]
fn revision_dir(root: &Path, id: ImportId) -> PathBuf {
    root.join(REVISIONS_DIR).join(id.get().to_string())
}

#[cfg(test)]
fn payload_file(revision_directory: &Path, relative: &str) -> PathBuf {
    let mut path = revision_directory.join(PAYLOAD_DIR);
    for component in relative.split('/') {
        path.push(component);
    }
    path
}

#[cfg(test)]
fn synthetic_owner(id: ImportId, archive_sha256: &[u8; 32]) -> RootIdentity {
    let mut fs_id = [0u8; 16];
    fs_id.copy_from_slice(&archive_sha256[..16]);
    let mut birth_bytes = [0u8; 8];
    birth_bytes.copy_from_slice(&archive_sha256[16..24]);
    let birth = i64::from_le_bytes(birth_bytes);

    #[cfg(windows)]
    {
        RootIdentity::from_adapter_evidence(NativeIdentity::Windows {
            volume_serial: id.get(),
            file_id: fs_id,
            creation_100ns: birth,
        })
    }
    #[cfg(not(windows))]
    {
        RootIdentity::from_adapter_evidence(NativeIdentity::Linux {
            fs_magic: 0x4d31_0001, // synthetic fixture marker, not a native filesystem
            fs_id,
            tree_id: Some(id.get()),
            ino: id.get(),
            birth: (birth, 0),
        })
    }
}

fn native_evidence(stage: &StageRecord) -> Result<StageEvidence, ImportError> {
    let archive_sha256 = stage.archive_sha256.ok_or(ImportError::StageChanged)?;
    let owner = crate::operation_journal::decode_root(
        stage.owner.as_deref().ok_or(ImportError::StageChanged)?,
    )
    .map_err(|_| ImportError::StageChanged)?;
    let files = stage
        .files
        .iter()
        .map(|file| PayloadFile {
            target: TargetFile {
                root: RootRole::Data,
                relative: file.path.clone(),
            },
            len: file.len,
            sha256: file.sha,
        })
        .collect();
    Ok(StageEvidence {
        allocation: ImportAllocation {
            id: stage.id,
            revision: InstalledRevisionId::new(stage.id.get()),
        },
        archive_sha256,
        files,
        owner,
    })
}

fn sha_from_blob(blob: Vec<u8>) -> Result<[u8; 32], ImportError> {
    blob.try_into().map_err(|_| ImportError::Storage)
}

fn positive_id(value: i64) -> Result<u64, ImportError> {
    match u64::try_from(value) {
        Ok(value) if value > 0 => Ok(value),
        _ => Err(ImportError::Storage),
    }
}

fn nonnegative_value(value: i64) -> Result<u64, ImportError> {
    u64::try_from(value).map_err(|_| ImportError::Storage)
}

fn enabled_flag(value: i64) -> Result<bool, ImportError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(ImportError::Storage),
    }
}

fn sql_profile_id(profile: ProfileId) -> Result<i64, ImportError> {
    if profile.get() == 0 {
        return Err(ImportError::Storage);
    }
    nonnegative_sql(profile.get())
}

fn sql_member_id(member: MemberId) -> Result<i64, ImportError> {
    if member.get() == 0 {
        return Err(ImportError::Storage);
    }
    nonnegative_sql(member.get())
}

fn sql_import_id(id: ImportId) -> Result<i64, ImportError> {
    nonnegative_sql(id.get())
}

fn nonnegative_sql(value: u64) -> Result<i64, ImportError> {
    i64::try_from(value).map_err(|_| ImportError::Storage)
}

fn gate_error(error: GateError) -> ImportError {
    match error {
        GateError::Busy => ImportError::Busy,
        GateError::Unavailable | GateError::Io => ImportError::Storage,
    }
}

fn storage_error(_error: rusqlite::Error) -> ImportError {
    ImportError::Storage
}

/// One registered profile. The identity is the checked directory that was
/// published, so a substituted directory is refused instead of adopted.
#[derive(Clone, Debug)]
struct Registration {
    id: u64,
    installation_id: u64,
    directory_identity: Vec<u8>,
    is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileHeaderRecord {
    pub id: u64,
    pub installation_id: u64,
    pub name: String,
    pub hidden: bool,
    pub locked: bool,
    pub is_default: bool,
    pub at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileRowKind {
    Mod,
    Separator,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRowRecord {
    pub member_id: u64,
    pub mod_id: Option<u64>,
    pub kind: ProfileRowKind,
    pub name: String,
    pub enabled: bool,
    pub notes: String,
    pub url: String,
    pub properties: BTreeMap<String, String>,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileViewRecord {
    pub header: ProfileHeaderRecord,
    pub modlist_at: String,
    pub rows: Vec<ProfileRowRecord>,
}

/// A header patch. `None` means the field was not supplied.
#[derive(Clone, Debug, Default)]
pub struct HeaderPatch {
    pub name: Option<String>,
    pub hidden: Option<bool>,
    pub locked: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct RowPatch {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub notes: Option<String>,
    pub url: Option<String>,
    pub properties: Option<BTreeMap<String, String>>,
}

#[derive(Clone, Debug, Default)]
pub struct SeparatorPatch {
    pub name: Option<String>,
    pub locked: Option<bool>,
}

/// One tagged modlist mutation. The wire decides the variant; storage applies
/// it to a complete document.
#[derive(Clone, Debug)]
pub enum ModlistEdit {
    SetMember {
        member_id: u64,
        patch: RowPatch,
    },
    SetEnabled {
        member_ids: Vec<u64>,
        enabled: bool,
    },
    Remove {
        member_ids: Vec<u64>,
    },
    CreateEmpty {
        name: String,
    },
    CreateDisabled {
        name: String,
    },
    AddSeparator {
        name: String,
    },
    SetSeparator {
        member_id: u64,
        patch: SeparatorPatch,
    },
    RemoveSeparator {
        member_id: u64,
    },
    Reorder {
        member_ids: Vec<u64>,
    },
}

/// One validated file-backed snapshot: the enabled mod rows, their live
/// inventory and the reviewed seal.
pub(crate) fn live_inputs(
    root: &Path,
    root_handle: &File,
    connection: &Connection,
    profile: ProfileId,
) -> Result<(NamedProfile, ResolvedInputs), ImportError> {
    live_inputs_of(root, root_handle, connection, profile, true)
}

/// The same snapshot over every registered folder, which installer file
/// predicates use to distinguish an inactive contribution from a missing one.
fn live_inputs_of(
    root: &Path,
    root_handle: &File,
    connection: &Connection,
    profile: ProfileId,
    enabled_only: bool,
) -> Result<(NamedProfile, ResolvedInputs), ImportError> {
    let (profile, inputs, _) =
        live_file_inputs(root, root_handle, connection, profile, enabled_only)?;
    Ok((profile, inputs))
}

type FileInputs = (NamedProfile, ResolvedInputs, Option<Vec<u8>>);

fn live_file_inputs(
    root: &Path,
    root_handle: &File,
    connection: &Connection,
    profile: ProfileId,
    enabled_only: bool,
) -> Result<FileInputs, ImportError> {
    let row = connection
        .query_row(
            "SELECT id, installation_id, directory_identity, is_default \
             FROM profiles WHERE id = ?1 AND removed = 0",
            [sql_id(profile.get())?],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()
        .map_err(storage_error)?
        .ok_or(ImportError::Storage)?;
    let registration = Registration {
        id: u64::try_from(row.0).map_err(|_| ImportError::Storage)?,
        installation_id: u64::try_from(row.1).map_err(|_| ImportError::Storage)?,
        directory_identity: row.2,
        is_default: row.3 == 1,
    };
    let profiles_handle =
        marduk_platform::open_private_child_directory_existing(root_handle, PROFILES_DIR)
            .map_err(|_| ImportError::Storage)?;
    let id = registration.id.to_string();
    marduk_platform::open_private_child_directory_existing(&profiles_handle, &id)
        .map_err(|_| ImportError::Storage)?;
    let directory = crate::profile_files::profile_path(root, registration.id);
    let expected = crate::operation_journal::decode_root(&registration.directory_identity)
        .map_err(|_| ImportError::Storage)?;
    let actual = marduk_platform::effects::directory_identity(&directory)
        .map_err(|_| ImportError::Storage)?;
    if actual != expected {
        return Err(ImportError::Storage);
    }
    let (_, modlist, _, digest) =
        crate::profile_files::read_members(&directory).map_err(profile_error)?;
    let mut registered = Vec::new();
    for row in &modlist.rows {
        let Row::Mod {
            mod_id, enabled, ..
        } = row
        else {
            continue;
        };
        if enabled_only && !enabled {
            continue;
        }
        let identity: Vec<u8> = connection
            .query_row(
                "SELECT directory_identity FROM mods WHERE id = ?1",
                [sql_id(*mod_id)?],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_error)?
            .ok_or(ImportError::Storage)?;
        registered.push((*mod_id, identity));
    }
    let hidden = hidden_file_edit_artifacts(connection)?;
    let inventory = crate::mod_folders::read_inventory_hidden(root_handle, &registered, &hidden)
        .map_err(mod_folder_error)?;
    let ModInventory { manifests, seal } = inventory;
    let rules_path = directory.join(FILE_RULES_FILE);
    let rules = if enabled_only {
        match std::fs::symlink_metadata(&rules_path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err(ImportError::Io),
            Ok(_) => Some(crate::profile_files::read_checked(&rules_path).map_err(profile_error)?),
        }
    } else {
        None
    };
    // Deploy must re-observe the effective rule document, so a rule-only edit
    // invalidates a reviewed plan even when no payload path changed.
    let seal = match &rules {
        None => seal,
        Some(bytes) => {
            let mut digest = Sha256::new();
            digest.update(b"marduk-file-rules-v1");
            digest.update(seal);
            digest.update(bytes);
            digest.finalize().into()
        }
    };
    Ok((
        named_profile(
            profile,
            ProfileRevision::from_bytes(revision_token(profile.get(), &digest)),
            &modlist,
        ),
        ResolvedInputs {
            manifests,
            inventory: Some(seal),
        },
        rules,
    ))
}
