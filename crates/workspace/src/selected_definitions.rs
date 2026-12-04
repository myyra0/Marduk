//! Native composition surface for selecting and reviewing an installation definition.
//!
//! Selection is exact: a source, a portable key and the digest of the admitted
//! bytes. Schema revision and locator are separate facts, so a later source
//! change is detected rather than adopted, and the last known-good definition
//! keeps serving its route.

use std::fs;
use std::path::{Path, PathBuf};

use marduk_core::root_identity::RootIdentity;
use marduk_games::{
    DefinitionError, DefinitionRegistry, DefinitionSource, Title, bundled_definition_digest,
    cached_title_from_document, load_definition, titles,
};
use marduk_storage::operation_journal::{StoredDefinition, StoredDefinitionSource};
use sha2::{Digest, Sha256};

use crate::{
    Code, GameCapabilities, WireError, Workspace, deploy_error, parse_revision, root_error,
};

/// Native inputs, not a request or a deserializable renderer argument.
#[derive(Clone, Copy, Debug)]
pub enum DefinitionInput<'a> {
    BuiltIn,
    UserLocal(&'a Path),
    /// An exact entry supplied by trusted verified-cache composition, not a cache scan.
    VerifiedCache(&'a Path),
}

/// Definition identity, independent of schema revision, locator and installation id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinitionPin {
    pub source: DefinitionSource,
    pub key: String,
    pub sha256: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct DefinitionStatus {
    pub pin: DefinitionPin,
    /// The last accepted capabilities, including when the source needs attention.
    pub capabilities: GameCapabilities,
    pub issue: Option<Code>,
}

#[derive(Clone, Debug)]
pub struct DefinitionChangeReview {
    pub id: u64,
    pub pin: DefinitionPin,
}

/// One admitted definition, before or after it is published.
struct AdmittedDefinition {
    pin: DefinitionPin,
    title: &'static Title,
    locator: Option<PathBuf>,
    document: Option<Vec<u8>>,
}

/// The one reviewed definition change held until Apply.
pub(crate) struct DefinitionReviewPlan {
    id: u64,
    installation_id: u64,
    revision: [u8; 32],
    selection_generation: u64,
    pin: DefinitionPin,
    locator: Option<PathBuf>,
    installation: RootIdentity,
    data: RootIdentity,
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn stored_source(source: DefinitionSource) -> StoredDefinitionSource {
    match source {
        DefinitionSource::BuiltIn => StoredDefinitionSource::BuiltIn,
        DefinitionSource::UserLocal => StoredDefinitionSource::UserLocal,
        DefinitionSource::VerifiedCache => StoredDefinitionSource::VerifiedCache,
    }
}

fn definition_source(source: StoredDefinitionSource) -> DefinitionSource {
    match source {
        StoredDefinitionSource::BuiltIn => DefinitionSource::BuiltIn,
        StoredDefinitionSource::UserLocal => DefinitionSource::UserLocal,
        StoredDefinitionSource::VerifiedCache => DefinitionSource::VerifiedCache,
    }
}

fn stored_pin(record: &StoredDefinition) -> DefinitionPin {
    DefinitionPin {
        source: definition_source(record.source),
        key: record.key.clone(),
        sha256: record.sha256,
    }
}

/// Map a document refusal onto its stable client code without changing which
/// documents are admitted.
fn definition_error(error: DefinitionError) -> WireError {
    match error {
        DefinitionError::DuplicateKey => WireError::new(Code::TargetCollision),
        DefinitionError::InvalidPath => WireError::new(Code::InvalidPath),
        DefinitionError::InvalidKey => WireError::new(Code::TargetUnavailable),
        DefinitionError::InvalidDocument => WireError::new(Code::InvalidRequest),
    }
}

/// Re-check a pin against its source. `BuiltIn` is re-resolved from the compiled
/// table; a local or cached document is re-read from its recorded locator. A
/// missing source and changed bytes are distinct typed issues, and neither
/// changes the pin or the route.
fn pin_issue(pin: &DefinitionPin, locator: Option<&Path>) -> Option<Code> {
    match pin.source {
        DefinitionSource::BuiltIn => match bundled_definition_digest(&pin.key) {
            Some(current) if current == pin.sha256 => None,
            Some(_) => Some(Code::StalePlan),
            None => Some(Code::TargetUnavailable),
        },
        DefinitionSource::UserLocal | DefinitionSource::VerifiedCache => {
            let path = locator?;
            match fs::read(path) {
                Ok(bytes) if digest(&bytes) == pin.sha256 => None,
                Ok(_) => Some(Code::StalePlan),
                Err(_) => Some(Code::TargetUnavailable),
            }
        }
    }
}

impl Workspace {
    /// The exact pin of one compiled definition, or a typed refusal for an
    /// unknown key. A lookalike key is never substituted.
    pub fn bundled_definition_pin(key: &str) -> Result<DefinitionPin, WireError> {
        titles::title(key).map_err(|_| WireError::new(Code::TargetUnavailable))?;
        let sha256 = bundled_definition_digest(key)
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        Ok(DefinitionPin {
            source: DefinitionSource::BuiltIn,
            key: key.to_owned(),
            sha256,
        })
    }

    /// Admit the exact selected definition and register its installation.
    ///
    /// Every refusal happens before a row is written. The installation takes
    /// the definition's own layout and marker, so a missing pinned marker
    /// cannot fall back to a compiled title with a similar name.
    pub fn setup_with_definition(
        &mut self,
        installation: &Path,
        input: DefinitionInput<'_>,
        key: &str,
        sha256: [u8; 32],
    ) -> Result<u64, WireError> {
        let admitted = self.admit_definition(input, key, sha256, None)?;
        let locator =
            std::path::absolute(installation).map_err(|_| WireError::new(Code::InvalidPath))?;
        let binding = marduk_platform::bind_installation(&locator, admitted.title.layout())
            .map_err(root_error)?;
        let (installation, data) = binding.identities();
        let previous = self.journal.selected_installation().map_err(deploy_error)?;
        let stored = StoredDefinition {
            installation_id: 0,
            source: stored_source(admitted.pin.source),
            key: admitted.pin.key.clone(),
            sha256: admitted.pin.sha256,
            locator: admitted.locator.clone(),
            document: admitted.document.clone(),
        };
        let selected = self
            .journal
            .select_verified_definition_installation(
                &locator,
                &admitted.pin.key,
                None,
                installation,
                data,
                binding.data_directory(),
                &stored,
            )
            .map_err(deploy_error)?;
        self.definitions
            .insert(admitted.pin.key.clone(), admitted.title);
        self.selection_changed(previous.as_ref(), &selected);
        self.ensure_default_profile(&selected)?;
        Ok(selected.id)
    }

    /// The persisted pin and last accepted capabilities of one installation.
    pub fn definition_status(
        &mut self,
        installation_id: u64,
    ) -> Result<DefinitionStatus, WireError> {
        let record = self
            .journal
            .installation_definition(installation_id)
            .map_err(deploy_error)?;
        let (pin, title) = match &record {
            Some(record) => (stored_pin(record), self.game(&record.key)?),
            None => {
                let selected = self.installation(installation_id)?;
                let sha256 = bundled_definition_digest(&selected.game_key)
                    .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
                let title = self.game(&selected.game_key)?;
                (
                    DefinitionPin {
                        source: DefinitionSource::BuiltIn,
                        key: selected.game_key,
                        sha256,
                    },
                    title,
                )
            }
        };
        let issue = pin_issue(
            &pin,
            record.as_ref().and_then(|record| record.locator.as_deref()),
        );
        Ok(DefinitionStatus {
            pin,
            capabilities: GameCapabilities::from(title),
            issue,
        })
    }

    /// Review an exact definition change against the recorded installation
    /// revision and the current selection generation.
    pub fn preview_definition_change(
        &mut self,
        installation_id: u64,
        at: &str,
        input: DefinitionInput<'_>,
        key: &str,
        sha256: [u8; 32],
    ) -> Result<DefinitionChangeReview, WireError> {
        let selected = self.installation(installation_id)?;
        let revision = self
            .journal
            .installation_revision(installation_id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if revision != *parse_revision(at)?.as_bytes() {
            return Err(WireError::new(Code::StalePlan));
        }
        self.reconfigure_work_state(installation_id, &selected)?;
        let admitted = self.admit_definition(input, key, sha256, Some(installation_id))?;
        // Bind the reviewed candidate now. Apply compares this pair again, so
        // replacing the directory between review and publication is stale.
        let candidate =
            marduk_platform::bind_installation(&selected.locator, admitted.title.layout())
                .map_err(root_error)?;
        let (installation, data) = candidate.identities();
        // A directory substituted at the recorded path is another installation,
        // not this row's. Publishing it would give this row that installation's
        // install-wide marker, so the review is refused instead.
        if installation != &selected.installation {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        let id = self.next_definition_review();
        let pin = admitted.pin.clone();
        self.definition_plan = Some(DefinitionReviewPlan {
            id,
            installation_id,
            revision,
            selection_generation: self.selection_generation,
            pin: pin.clone(),
            locator: admitted.locator,
            installation: installation.clone(),
            data: data.clone(),
        });
        Ok(DefinitionChangeReview { id, pin })
    }

    /// Publish one reviewed definition change. The candidate is re-read from
    /// its exact source, the reviewed revision and selection generation are
    /// rechecked, and the hook runs before the journal row becomes visible.
    pub fn apply_definition_change(
        &mut self,
        installation_id: u64,
        review_id: u64,
    ) -> Result<(), WireError> {
        let plan = match self.definition_plan.take() {
            Some(plan) if plan.id == review_id && plan.installation_id == installation_id => plan,
            _ => return Err(WireError::new(Code::StalePlan)),
        };
        let selected = self.installation(installation_id)?;
        let revision = self
            .journal
            .installation_revision(installation_id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if revision != plan.revision || self.selection_generation != plan.selection_generation {
            return Err(WireError::new(Code::StalePlan));
        }
        // Recheck the source bytes after review. A changed candidate is stale,
        // never adopted from its current digest.
        let admitted = self.revalidate(&plan)?;
        self.reconfigure_work_state(installation_id, &selected)?;
        let binding =
            marduk_platform::bind_installation(&selected.locator, admitted.title.layout())
                .map_err(root_error)?;
        let (installation, data) = binding.identities();
        if installation != &plan.installation || data != &plan.data {
            return Err(WireError::new(Code::StalePlan));
        }
        let previous_key = self
            .journal
            .installation_definition(installation_id)
            .map_err(deploy_error)?
            .map(|record| record.key);
        if let Some(hook) = self.proof.before_reconfigure_publish {
            hook();
        }
        let stored = StoredDefinition {
            installation_id,
            source: stored_source(admitted.pin.source),
            key: admitted.pin.key.clone(),
            sha256: admitted.pin.sha256,
            locator: admitted.locator,
            document: admitted.document,
        };
        self.journal
            .publish_definition(
                installation_id,
                &admitted.pin.key,
                installation,
                data,
                binding.data_directory(),
                &stored,
            )
            .map_err(deploy_error)?;
        if let Some(previous) = previous_key
            && previous != admitted.pin.key
        {
            // The old title still serves any other installation on the same
            // pin. Drop the entry only once no record references it.
            let referenced = self
                .journal
                .definitions()
                .map_err(deploy_error)?
                .iter()
                .any(|record| record.key == previous);
            if !referenced {
                self.definitions.remove(&previous);
            }
        }
        self.definitions
            .insert(admitted.pin.key.clone(), admitted.title);
        Ok(())
    }

    /// Rebuild the admitted definition view from the stored documents. This is
    /// the last known-good route and is independent of a live source.
    pub(crate) fn load_definitions(&mut self) -> Result<(), WireError> {
        let records = self.journal.definitions().map_err(deploy_error)?;
        for record in records {
            let Some(bytes) = record.document.as_deref() else {
                continue;
            };
            let loaded =
                load_definition(definition_source(record.source), bytes).map_err(|error| {
                    match error {
                        DefinitionError::InvalidPath => WireError::new(Code::InvalidPath),
                        DefinitionError::InvalidDocument
                        | DefinitionError::InvalidKey
                        | DefinitionError::DuplicateKey => WireError::new(Code::TargetUnavailable),
                    }
                })?;
            if loaded.key() != record.key || loaded.sha256() != record.sha256 {
                return Err(WireError::new(Code::TargetUnavailable));
            }
            let title = cached_title_from_document(&loaded);
            self.definitions.insert(record.key, title);
        }
        Ok(())
    }

    /// The selected title and any declared data-root override, for mapping a
    /// new archive. An unknown selected key refuses instead of becoming the
    /// default title. A recorded pinned definition keeps its own key and
    /// named child root.
    pub(crate) fn selected_import_layout(
        &mut self,
    ) -> Result<(&'static Title, Option<&'static str>), WireError> {
        let selected = self.selected_pair()?;
        let title = match self
            .journal
            .installation_definition(selected.id)
            .map_err(deploy_error)?
        {
            Some(record) => self.game(&record.key)?,
            None => self.game(&selected.game_key)?,
        };
        Ok((title, title.layout().data.child_name()))
    }

    /// Refuse a new deployment when the selected definition's source no longer
    /// matches its pin. Restore reads the recorded route and does not call this.
    pub(crate) fn require_definition_current(
        &mut self,
        selected: &marduk_storage::operation_journal::SelectedInstallation,
    ) -> Result<(), WireError> {
        let Some(record) = self
            .journal
            .installation_definition(selected.id)
            .map_err(deploy_error)?
        else {
            return Ok(());
        };
        let pin = stored_pin(&record);
        match pin_issue(&pin, record.locator.as_deref()) {
            Some(issue) => Err(WireError::new(issue)),
            None => Ok(()),
        }
    }

    fn next_definition_review(&mut self) -> u64 {
        self.definition_review_seq = self.definition_review_seq.wrapping_add(1);
        self.definition_review_seq
    }

    fn revalidate(&mut self, plan: &DefinitionReviewPlan) -> Result<AdmittedDefinition, WireError> {
        let input = match plan.pin.source {
            DefinitionSource::BuiltIn => DefinitionInput::BuiltIn,
            DefinitionSource::UserLocal | DefinitionSource::VerifiedCache => {
                let path = plan
                    .locator
                    .as_deref()
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                if plan.pin.source == DefinitionSource::VerifiedCache {
                    DefinitionInput::VerifiedCache(path)
                } else {
                    DefinitionInput::UserLocal(path)
                }
            }
        };
        self.admit_definition(
            input,
            &plan.pin.key,
            plan.pin.sha256,
            Some(plan.installation_id),
        )
    }

    fn admit_definition(
        &mut self,
        input: DefinitionInput<'_>,
        key: &str,
        sha256: [u8; 32],
        existing_installation: Option<u64>,
    ) -> Result<AdmittedDefinition, WireError> {
        match input {
            DefinitionInput::BuiltIn => {
                let title =
                    titles::title(key).map_err(|_| WireError::new(Code::TargetUnavailable))?;
                let expected = bundled_definition_digest(key)
                    .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
                if sha256 != expected {
                    return Err(WireError::new(Code::StalePlan));
                }
                Ok(AdmittedDefinition {
                    pin: DefinitionPin {
                        source: DefinitionSource::BuiltIn,
                        key: key.to_owned(),
                        sha256,
                    },
                    title,
                    locator: None,
                    document: None,
                })
            }
            DefinitionInput::UserLocal(path) | DefinitionInput::VerifiedCache(path) => {
                let bytes = fs::read(path).map_err(|_| WireError::new(Code::TargetUnavailable))?;
                if digest(&bytes) != sha256 {
                    return Err(WireError::new(Code::StalePlan));
                }
                let source = match input {
                    DefinitionInput::UserLocal(_) => DefinitionSource::UserLocal,
                    DefinitionInput::VerifiedCache(_) => DefinitionSource::VerifiedCache,
                    DefinitionInput::BuiltIn => unreachable!("the built-in arm returned above"),
                };
                // The registry's admission rules include the built-in key
                // collision, so a local document can never shadow one.
                let mut registry = DefinitionRegistry::new();
                let loaded = registry
                    .register(source, &bytes)
                    .map_err(definition_error)?;
                if loaded.key() != key {
                    return Err(WireError::new(Code::TargetUnavailable));
                }
                let title = cached_title_from_document(loaded);
                self.require_definition_key_free(key, source, sha256, existing_installation)?;
                let locator =
                    std::path::absolute(path).map_err(|_| WireError::new(Code::InvalidPath))?;
                Ok(AdmittedDefinition {
                    pin: DefinitionPin {
                        source,
                        key: key.to_owned(),
                        sha256,
                    },
                    title,
                    locator: Some(locator),
                    document: Some(bytes),
                })
            }
        }
    }

    /// A key may be reused only by the installation that already owns it or by
    /// an installation selecting the identical pin. A different source, even at
    /// an equal digest, or any collision with `<app-data>/games/*.json`, is a
    /// collision.
    fn require_definition_key_free(
        &mut self,
        key: &str,
        source: DefinitionSource,
        sha256: [u8; 32],
        existing_installation: Option<u64>,
    ) -> Result<(), WireError> {
        if self
            .user_catalogue
            .keys()
            .any(|existing| existing.eq_ignore_ascii_case(key))
        {
            return Err(WireError::new(Code::TargetCollision));
        }
        for record in self.journal.definitions().map_err(deploy_error)? {
            if record.key != key || Some(record.installation_id) == existing_installation {
                continue;
            }
            if definition_source(record.source) != source || record.sha256 != sha256 {
                return Err(WireError::new(Code::TargetCollision));
            }
        }
        Ok(())
    }
}
