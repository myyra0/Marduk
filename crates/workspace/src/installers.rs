//! Installer client boundary for the [installer session contract].
//!
//! Every route decodes its exact arguments and delegates to the accepted
//! storage draft API, the core evaluator and the archive readers. The session
//! object here only holds the inspected definition and the exact entry digests
//! a review needs; it never publishes or resolves outputs on its own.
//!
//! [installer session contract]: ../../../docs/contracts/m3-installer-sessions.md

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use marduk_archive::installers::{detect_bain, detect_fomod_marker, parse_fomod};
use marduk_archive::{M1_ZIP_LIMITS, admit_archive};
use marduk_core::ids::{MemberId, ProfileId};
use marduk_core::import::{ArchiveError, ImportError, ImportTarget, SelectiveMapping};
use marduk_core::installer::{
    FileMapping, GroupCardinality, InstallerDefinition, InstallerFormat, InstallerGroup,
    InstallerInputs, InstallerOption, InstallerProfile, InstallerStep, InstallerView,
    InstallerViolation, MappingPaths, OptionId, OptionState, OptionStateRule, evaluate_installer,
};
use marduk_core::targets::RelativePath;
use marduk_storage::installer_drafts::{
    DraftError, DraftRevision, InstallPlanId, InstallerArchive, InstallerChild,
    InstallerChildOutcome, InstallerChildReceipt, InstallerChildResult as DraftChildResult,
    InstallerChildren, InstallerDraft, InstallerDraftId, InstallerDraftKey, InstallerPlanKey,
    InstallerPlanSource, InstallerScope, ReviewedInstallerPlan,
};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::selection::Source;
use crate::{
    Code, Detail, InstallerApply, InstallerCardinalityDto, InstallerChildOutcomeView,
    InstallerChildResult, InstallerChildView, InstallerClosed, InstallerFormatDto,
    InstallerGroupView, InstallerOptionId, InstallerOptionStateDto, InstallerOptionView,
    InstallerPreview, InstallerPreviewChild, InstallerPreviewFile, InstallerPreviewImage,
    InstallerPreviewUnavailable, InstallerSession, InstallerStepView, InstallerTarget,
    InstallerViolationView, Purpose, Role, SelectionId, Target, WireError, Workspace, json,
};

const PARSER_VERSION: u32 = 1;
/// The bounded front-end preview budget. A larger image is reported as
/// unavailable instead of being returned or decoded.
const IMAGE_BUDGET: u64 = 4 << 20;

/// Data-root names that mark a declared child folder as a mod tree.
const DATA_ROOTS: &[&str] = &[
    "textures",
    "meshes",
    "sound",
    "music",
    "scripts",
    "interface",
    "strings",
    "shaders",
    "materials",
    "video",
    "seq",
    "skse",
    "fonts",
    "menus",
    "grass",
    "lodsettings",
    "facegen",
    "distantlod",
    "source",
    "tools",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenArgs {
    #[serde(default)]
    archive: Option<String>,
    #[serde(default)]
    selection_id: Option<String>,
    profile_id: String,
    at: String,
}

impl OpenArgs {
    fn selection(&self) -> Result<crate::Selection, WireError> {
        match (&self.archive, &self.selection_id) {
            (Some(path), None) if !path.is_empty() => Ok(crate::Selection::CliPath(path.into())),
            (None, Some(id)) => Ok(crate::Selection::Desktop(SelectionId::parse(id)?)),
            _ => Err(WireError::new(Code::InvalidRequest)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SessionArgs {
    session_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OptionArgs {
    step: u16,
    group: u16,
    option: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateArgs {
    session_id: String,
    at: String,
    option: OptionArgs,
    desired: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResumeArgs {
    profile_id: String,
    draft_id: String,
    #[serde(default)]
    archive: Option<String>,
    #[serde(default)]
    selection_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum TargetArgs {
    Append { name: String },
    Replace { member_id: String },
}

impl TargetArgs {
    fn into_target(self) -> Result<ImportTarget, WireError> {
        match self {
            Self::Append { name } => Ok(ImportTarget::Append { display_name: name }),
            Self::Replace { member_id } => Ok(ImportTarget::Replace {
                member: MemberId::new(crate::parse_id(&member_id)?),
            }),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewArgs {
    session_id: String,
    at: String,
    targets: Vec<TargetArgs>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApplyArgs {
    plan_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CloseArgs {
    session_id: String,
    at: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Fomod,
    Bain,
    Bundle,
    MultiMod,
}

impl Format {
    fn dto(self) -> InstallerFormatDto {
        match self {
            Self::Fomod => InstallerFormatDto::Fomod,
            Self::Bain => InstallerFormatDto::Bain,
            Self::Bundle => InstallerFormatDto::Bundle,
            Self::MultiMod => InstallerFormatDto::MultiMod,
        }
    }
}

/// One declared child of an independent multi-mod archive.
struct ChildSpec {
    folder: String,
    label: String,
}

struct Session {
    id: u64,
    profile: ProfileId,
    format: Format,
    /// Opaque session/draft revision required by the next update or close.
    at: u64,
    draft: Option<InstallerDraftKey>,
    definition: InstallerDefinition,
    admitted: Vec<RelativePath>,
    view: InstallerView,
    choices: BTreeMap<OptionId, bool>,
    images: BTreeMap<OptionId, InstallerPreviewImage>,
    /// Content digest of every reviewed entry, in admitted order.
    digests: Vec<Option<(u64, [u8; 32])>>,
    children: Vec<ChildSpec>,
    /// One reviewed mapping per declared child, in publication order.
    multi: Vec<SelectiveMapping>,
    /// The profile document revision bound when the session opened.
    profile_at: String,
    /// The exact admitted bytes for a route without a durable draft.
    source: Option<File>,
    sha256: [u8; 32],
}

impl Session {
    fn hidden_group(&self, id: OptionId) -> bool {
        self.definition
            .steps
            .get(id.step as usize)
            .and_then(|step| step.groups.get(id.group as usize))
            .is_some_and(|group| group_hidden(&group.label))
    }

    fn apply_draft(&mut self, draft: InstallerDraft, view: InstallerView, captured: Captured) {
        self.at = draft.at.get();
        self.choices = draft.choices.clone();
        self.definition = captured
            .definition
            .unwrap_or_else(|| self.definition.clone());
        self.admitted = captured.admitted;
        self.images = captured.images;
        self.digests = captured.digests;
        self.view = view;
    }
}

#[derive(Default)]
struct Captured {
    definition: Option<InstallerDefinition>,
    admitted: Vec<RelativePath>,
    images: BTreeMap<OptionId, InstallerPreviewImage>,
    digests: Vec<Option<(u64, [u8; 32])>>,
}

struct Capture {
    images: BTreeMap<OptionId, InstallerPreviewImage>,
    digests: Vec<Option<(u64, [u8; 32])>>,
}

struct PlanEntry {
    key: InstallerPlanKey,
}

#[derive(Default)]
pub(crate) struct InstallerSessions {
    next_session: u64,
    sessions: BTreeMap<u64, Session>,
    plans: BTreeMap<u64, PlanEntry>,
}

impl InstallerSessions {
    fn mint(&mut self) -> Result<u64, WireError> {
        self.next_session = self
            .next_session
            .checked_add(1)
            .ok_or_else(|| WireError::new(Code::Storage))?;
        Ok(self.next_session)
    }

    fn insert(&mut self, session: Session) {
        self.sessions.insert(session.id, session);
    }

    fn get(&self, id: u64) -> Option<&Session> {
        self.sessions.get(&id)
    }

    fn take(&mut self, id: u64) -> Option<Session> {
        self.sessions.remove(&id)
    }

    fn put(&mut self, session: Session) {
        self.sessions.insert(session.id, session);
    }

    fn plan(&self, id: u64) -> Option<InstallerPlanKey> {
        self.plans.get(&id).map(|entry| entry.key)
    }

    fn remember_plan(&mut self, key: InstallerPlanKey) {
        self.plans.insert(key.id.get(), PlanEntry { key });
    }

    fn profile_at_for_draft(&self, profile: ProfileId, draft: u64) -> Option<String> {
        self.sessions
            .values()
            .find(|session| {
                session.profile == profile && session.draft.is_some_and(|key| key.id.get() == draft)
            })
            .map(|session| session.profile_at.clone())
    }
}

fn unsupported() -> DraftError {
    DraftError::Import(ImportError::UnsupportedInstaller)
}

fn archive_error(error: ArchiveError) -> DraftError {
    DraftError::Import(ImportError::Archive(error))
}

fn storage_error() -> WireError {
    WireError::new(Code::Storage)
}

fn group_hidden(label: &str) -> bool {
    label.trim().eq_ignore_ascii_case("hidden")
}

/// Resolve an image path against the module's enclosing admitted root. A path
/// that is not a valid relative path is outside the stage and is never opened.
fn resolve_entry(
    root: &str,
    path: &str,
    admitted: &[RelativePath],
) -> Result<Option<usize>, InstallerPreviewUnavailable> {
    let normalized = path.replace('\\', "/");
    let full = if root.is_empty() {
        normalized
    } else {
        format!("{root}/{normalized}")
    };
    let parsed =
        RelativePath::parse(&full).map_err(|_| InstallerPreviewUnavailable::OutsideStage)?;
    Ok(admitted
        .iter()
        .position(|name| name.as_str().eq_ignore_ascii_case(parsed.as_str())))
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0] as u32;
        let second = chunk.get(1).copied().unwrap_or(0) as u32;
        let third = chunk.get(2).copied().unwrap_or(0) as u32;
        let value = (first << 16) | (second << 8) | third;
        output.push(ALPHABET[(value >> 18) as usize & 0x3f] as char);
        output.push(ALPHABET[(value >> 12) as usize & 0x3f] as char);
        if chunk.len() > 1 {
            output.push(ALPHABET[(value >> 6) as usize & 0x3f] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(ALPHABET[value as usize & 0x3f] as char);
        } else {
            output.push('=');
        }
    }
    output
}

fn media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

fn xml_text(bytes: &[u8]) -> Option<String> {
    if let Some(body) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return std::str::from_utf8(body).ok().map(str::to_owned);
    }
    if let Some(body) = bytes.strip_prefix(&[0xff, 0xfe]) {
        return decode_utf16(body, true);
    }
    if let Some(body) = bytes.strip_prefix(&[0xfe, 0xff]) {
        return decode_utf16(body, false);
    }
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

fn decode_utf16(body: &[u8], little_endian: bool) -> Option<String> {
    if body.len() % 2 != 0 {
        return None;
    }
    let units = body.chunks_exact(2).map(|pair| {
        if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        }
    });
    let mut text = String::new();
    for decoded in char::decode_utf16(units) {
        text.push(decoded.ok()?);
    }
    Some(text)
}

fn tag_name(start: &BytesStart<'_>) -> String {
    start.local_name().into_inner().to_owned()
}

/// Collect each visible plugin's `<image path>` by document ordinal. The core
/// parser validates the document; this scan only reads the attribute the
/// client needs for a bounded preview.
fn parse_images(xml: &[u8]) -> BTreeMap<OptionId, String> {
    let Some(text) = xml_text(xml) else {
        return BTreeMap::new();
    };
    let mut reader = Reader::from_str(&text);
    reader.config_mut().expand_empty_elements = true;
    let (mut step, mut group, mut plugin) = (-1i32, -1i32, -1i32);
    let mut images = BTreeMap::new();
    loop {
        let event = match reader.read_event() {
            Ok(event) => event,
            Err(_) => return images,
        };
        match event {
            Event::Start(start) => match tag_name(&start).as_str() {
                "installStep" => {
                    step += 1;
                    group = -1;
                    plugin = -1;
                }
                "group" => {
                    group += 1;
                    plugin = -1;
                }
                "plugin" => plugin += 1,
                "image" if step >= 0 && group >= 0 && plugin >= 0 => {
                    if let Some(path) = image_path(&start) {
                        images.insert(
                            OptionId {
                                step: step as u16,
                                group: group as u16,
                                option: plugin as u16,
                            },
                            path,
                        );
                    }
                }
                _ => {}
            },
            Event::End(end) => match tag_name_end(&end).as_str() {
                "installStep" => {
                    step = -1;
                    group = -1;
                    plugin = -1;
                }
                "group" => {
                    group = -1;
                    plugin = -1;
                }
                "plugin" => plugin = -1,
                _ => {}
            },
            Event::Eof => return images,
            _ => {}
        }
    }
}

fn tag_name_end(end: &quick_xml::events::BytesEnd<'_>) -> String {
    end.local_name().into_inner().to_owned()
}

fn image_path(start: &BytesStart<'_>) -> Option<String> {
    for attribute in start.attributes() {
        let Ok(attribute) = attribute else {
            continue;
        };
        if attribute.key.as_ref() == "path" {
            let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
            if !value.is_empty() {
                return Some(value.into_owned());
            }
        }
    }
    None
}

fn enclosing_root(marker: &str) -> String {
    let mut components: Vec<&str> = marker.split('/').collect();
    components.truncate(components.len().saturating_sub(2));
    components.join("/")
}

fn inspect_fomod(
    archive: &mut File,
) -> Result<(InstallerDefinition, Vec<RelativePath>, Vec<u8>, String), DraftError> {
    archive
        .seek(SeekFrom::Start(0))
        .map_err(|_| DraftError::Import(ImportError::StageChanged))?;
    let mut admitted_archive =
        admit_archive(&mut *archive, M1_ZIP_LIMITS).map_err(archive_error)?;
    let admitted: Vec<RelativePath> = admitted_archive
        .entries()
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    let marker = detect_fomod_marker(&admitted)
        .map_err(DraftError::Installer)?
        .ok_or_else(unsupported)?;
    let mut xml = Vec::new();
    admitted_archive
        .stream_entries(|index, reader| {
            if index == marker {
                reader
                    .take(4 * 1024 * 1024 + 1)
                    .read_to_end(&mut xml)
                    .map_err(|_| ArchiveError::Io)?;
            }
            Ok(())
        })
        .map_err(archive_error)?;
    let definition = parse_fomod(&xml, &admitted).map_err(DraftError::Installer)?;
    let root = enclosing_root(admitted[marker].as_str());
    Ok((definition, admitted, xml, root))
}

/// Evaluate a saved or admitted archive and capture everything a review needs.
fn evaluate_fomod(
    archive: &mut File,
    profile: &InstallerProfile,
    choices: &BTreeMap<OptionId, bool>,
    captured: &mut Captured,
) -> Result<InstallerView, DraftError> {
    let (definition, admitted, xml, root) = inspect_fomod(archive)?;
    let inputs = InstallerInputs {
        admitted_names: admitted.clone(),
        profile: profile.clone(),
    };
    let view = evaluate_installer(&definition, &inputs, choices).map_err(DraftError::Installer)?;
    let capture = capture_entries(archive, &admitted, &view, Some((&xml, &root)), false)?;
    captured.definition = Some(definition);
    captured.admitted = admitted;
    captured.images = capture.images;
    captured.digests = capture.digests;
    Ok(view)
}

fn evaluate_declared(
    definition: &InstallerDefinition,
    admitted: &[RelativePath],
    choices: &BTreeMap<OptionId, bool>,
) -> Result<InstallerView, DraftError> {
    // The declared synthetic layouts carry no profile predicates; the core
    // evaluator is still the one resolver for their outputs.
    evaluate_installer(
        definition,
        &InstallerInputs {
            admitted_names: admitted.to_vec(),
            profile: InstallerProfile::default(),
        },
        choices,
    )
    .map_err(DraftError::Installer)
}

fn capture_entries(
    archive: &mut File,
    admitted: &[RelativePath],
    view: &InstallerView,
    images: Option<(&[u8], &str)>,
    capture_all: bool,
) -> Result<Capture, DraftError> {
    let mut image_targets: BTreeMap<usize, Vec<OptionId>> = BTreeMap::new();
    let mut image_unavailable: BTreeMap<OptionId, InstallerPreviewUnavailable> = BTreeMap::new();
    if let Some((xml, root)) = images {
        for (id, path) in parse_images(xml) {
            if !view.visible.contains(&id) {
                continue;
            }
            match resolve_entry(root, &path, admitted) {
                Ok(Some(index)) => image_targets.entry(index).or_default().push(id),
                Ok(None) => {
                    image_unavailable.insert(id, InstallerPreviewUnavailable::Missing);
                }
                Err(reason) => {
                    image_unavailable.insert(id, reason);
                }
            }
        }
    }

    let mut needed = vec![capture_all; admitted.len()];
    if let Some(mapping) = &view.mapping {
        for (index, targets) in mapping.targets_by_entry.iter().enumerate() {
            if !targets.is_empty() {
                needed[index] = true;
            }
        }
    }
    for &index in image_targets.keys() {
        needed[index] = true;
    }

    let mut digests: Vec<Option<(u64, [u8; 32])>> = vec![None; admitted.len()];
    let mut captured_images: BTreeMap<usize, Result<Vec<u8>, InstallerPreviewUnavailable>> =
        BTreeMap::new();
    archive
        .seek(SeekFrom::Start(0))
        .map_err(|_| DraftError::Import(ImportError::StageChanged))?;
    let mut admitted_archive =
        admit_archive(&mut *archive, M1_ZIP_LIMITS).map_err(archive_error)?;
    admitted_archive
        .stream_entries(|index, reader| {
            if !needed[index] {
                return Ok(());
            }
            let is_image = image_targets.contains_key(&index);
            let mut hasher = Sha256::new();
            let mut length = 0u64;
            let mut collected = Vec::new();
            let mut buffer = [0u8; 64 * 1024];
            loop {
                let read = reader.read(&mut buffer).map_err(|_| ArchiveError::Io)?;
                if read == 0 {
                    break;
                }
                length += read as u64;
                hasher.update(&buffer[..read]);
                if is_image && collected.len() <= IMAGE_BUDGET as usize {
                    let room = IMAGE_BUDGET as usize + 1 - collected.len();
                    collected.extend_from_slice(&buffer[..read.min(room)]);
                }
            }
            if capture_all
                || view
                    .mapping
                    .as_ref()
                    .is_some_and(|mapping| !mapping.targets_by_entry[index].is_empty())
            {
                digests[index] = Some((length, hasher.finalize().into()));
            }
            if is_image {
                let captured = if length > IMAGE_BUDGET {
                    Err(InstallerPreviewUnavailable::TooLarge)
                } else {
                    Ok(collected)
                };
                captured_images.insert(index, captured);
            }
            Ok(())
        })
        .map_err(archive_error)?;

    let mut resolved = BTreeMap::new();
    for (index, ids) in image_targets {
        let image = match captured_images.get(&index) {
            Some(Ok(bytes)) => match media_type(bytes) {
                Some(media_type) => InstallerPreviewImage::Available {
                    media_type: media_type.to_owned(),
                    data: base64(bytes),
                },
                None => InstallerPreviewImage::Unavailable {
                    reason: InstallerPreviewUnavailable::Undecodable,
                },
            },
            Some(Err(reason)) => InstallerPreviewImage::Unavailable { reason: *reason },
            None => InstallerPreviewImage::Unavailable {
                reason: InstallerPreviewUnavailable::Missing,
            },
        };
        for id in ids {
            resolved.insert(id, image.clone());
        }
    }
    resolved.extend(
        image_unavailable
            .into_iter()
            .map(|(id, reason)| (id, InstallerPreviewImage::Unavailable { reason })),
    );

    Ok(Capture {
        images: resolved,
        digests,
    })
}

fn archive_sha(file: &mut File) -> Result<[u8; 32], WireError> {
    file.seek(SeekFrom::Start(0))
        .map_err(|error| crate::io_error("read the chosen archive", &error))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| crate::io_error("read the chosen archive", &error))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|error| crate::io_error("read the chosen archive", &error))?;
    Ok(hasher.finalize().into())
}

fn folder_mapping(folder: &str, declaration: u32) -> Result<FileMapping, DraftError> {
    Ok(FileMapping {
        paths: MappingPaths::Folder {
            source: Some(RelativePath::parse(folder).map_err(|_| {
                DraftError::Installer(marduk_core::installer::InstallerError::InvalidPath)
            })?),
            destination: None,
        },
        priority: 0,
        declaration,
        condition: None,
        always_install: false,
        install_if_usable: false,
    })
}

fn bundle_definition(folders: &[String]) -> Result<InstallerDefinition, DraftError> {
    let options = folders
        .iter()
        .enumerate()
        .map(|(index, folder)| {
            Ok(InstallerOption {
                label: folder.clone(),
                display_order: index as u16,
                state: OptionStateRule::Static(OptionState::Optional),
                files: vec![folder_mapping(folder, index as u32)?],
                flags: BTreeMap::new(),
            })
        })
        .collect::<Result<Vec<_>, DraftError>>()?;
    Ok(InstallerDefinition {
        format: InstallerFormat::Bain,
        dependency: None,
        required_files: Vec::new(),
        steps: vec![InstallerStep {
            label: "Variants".to_owned(),
            display_order: 0,
            visible_if: None,
            groups: vec![InstallerGroup {
                label: "Variants".to_owned(),
                display_order: 0,
                cardinality: GroupCardinality::ExactlyOne,
                options,
            }],
        }],
    })
}

fn multi_definition(folders: &[String]) -> Result<InstallerDefinition, DraftError> {
    let required_files = folders
        .iter()
        .enumerate()
        .map(|(index, folder)| folder_mapping(folder, index as u32))
        .collect::<Result<Vec<_>, DraftError>>()?;
    Ok(InstallerDefinition {
        format: InstallerFormat::Bain,
        dependency: None,
        required_files,
        steps: Vec::new(),
    })
}

fn child_mapping(
    folder: &str,
    label: &str,
    admitted: &[RelativePath],
) -> Result<SelectiveMapping, DraftError> {
    let definition = InstallerDefinition {
        format: InstallerFormat::Bain,
        dependency: None,
        required_files: vec![folder_mapping(folder, 0)?],
        steps: Vec::new(),
    };
    let view = evaluate_declared(&definition, admitted, &BTreeMap::new())?;
    let mut mapping = view
        .mapping
        .ok_or(DraftError::Import(ImportError::InvalidPath))?;
    mapping.label = label.to_owned();
    Ok(mapping)
}

fn relabel_packages(definition: &mut InstallerDefinition) {
    for step in &mut definition.steps {
        for group in &mut step.groups {
            for option in &mut group.options {
                if let Some(FileMapping {
                    paths:
                        MappingPaths::Folder {
                            source: Some(folder),
                            ..
                        },
                    ..
                }) = option.files.first()
                {
                    option.label = folder.as_str().to_owned();
                }
            }
        }
    }
}

fn data_entry(name: &str) -> bool {
    let Some((_, rest)) = name.split_once('/') else {
        return false;
    };
    let first = rest
        .split('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    DATA_ROOTS.contains(&first.as_str())
}

enum Detected {
    Fomod,
    Bain(InstallerDefinition),
    Bundle(InstallerDefinition),
    Multi(InstallerDefinition, Vec<ChildSpec>),
}

fn detect_declared(admitted: &[RelativePath]) -> Result<Detected, DraftError> {
    let mut folders: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, name) in admitted.iter().enumerate() {
        match name.as_str().split_once('/') {
            Some((folder, _)) => folders.entry(folder.to_owned()).or_default().push(index),
            None => return Err(unsupported()),
        }
    }
    if folders.len() < 2 {
        return Err(unsupported());
    }
    for entries in folders.values() {
        if !entries
            .iter()
            .any(|&index| data_entry(admitted[index].as_str()))
        {
            return Err(unsupported());
        }
    }
    let names: Vec<String> = folders.keys().cloned().collect();
    if names
        .iter()
        .all(|folder| folder.to_ascii_lowercase().starts_with("variant-"))
    {
        return Ok(Detected::Bundle(bundle_definition(&names)?));
    }
    let children = names
        .iter()
        .map(|folder| ChildSpec {
            folder: folder.clone(),
            label: folder.clone(),
        })
        .collect();
    Ok(Detected::Multi(multi_definition(&names)?, children))
}

fn detect_format(admitted: &[RelativePath]) -> Result<Detected, DraftError> {
    if detect_fomod_marker(admitted)
        .map_err(DraftError::Installer)?
        .is_some()
    {
        return Ok(Detected::Fomod);
    }
    if let Some(mut definition) = detect_bain(admitted).map_err(DraftError::Installer)? {
        relabel_packages(&mut definition);
        return Ok(Detected::Bain(definition));
    }
    detect_declared(admitted)
}

fn admitted_names(file: &mut File) -> Result<Vec<RelativePath>, WireError> {
    file.seek(SeekFrom::Start(0))
        .map_err(|error| crate::io_error("read the chosen archive", &error))?;
    let archive = admit_archive(&mut *file, M1_ZIP_LIMITS)
        .map_err(|error| crate::installer_error(archive_error(error)))?;
    Ok(archive
        .entries()
        .iter()
        .map(|entry| entry.path.clone())
        .collect())
}

fn default_choices(definition: &InstallerDefinition, format: Format) -> BTreeMap<OptionId, bool> {
    let mut choices = BTreeMap::new();
    if format == Format::Bain {
        if let Some(step) = definition.steps.first() {
            if let Some(group) = step.groups.first() {
                if !group.options.is_empty() {
                    choices.insert(
                        OptionId {
                            step: 0,
                            group: 0,
                            option: 0,
                        },
                        true,
                    );
                }
            }
        }
    }
    choices
}

fn open_source(workspace: &mut Workspace, selection: crate::Selection) -> Result<File, WireError> {
    match selection {
        crate::Selection::CliPath(path) => {
            File::open(&path).map_err(|error| crate::io_error("open the chosen archive", &error))
        }
        crate::Selection::Desktop(id) => match workspace.selections.take(id, Purpose::Archive)? {
            Source::Archive(file) => Ok(file),
            Source::Installation(_) => Err(WireError::new(Code::InvalidRequest)),
        },
    }
}

pub(crate) fn open(workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let args: OpenArgs = crate::decode(args)?;
    let profile = ProfileId::new(crate::parse_id(&args.profile_id)?);
    let at = crate::parse_revision(&args.at)?;
    if workspace.current_profile()? != profile {
        return Err(WireError::new(Code::StalePlan));
    }
    let header = workspace
        .catalog
        .profile_view(profile.get())
        .map_err(crate::import_error)?
        .header;
    if header.locked {
        return Err(WireError::new(Code::ProfileLocked));
    }
    let profile_at = header.at;
    if workspace
        .catalog
        .profile_token(profile)
        .map_err(crate::import_error)?
        != at
    {
        return Err(WireError::new(Code::StalePlan));
    }
    let mut file = open_source(workspace, args.selection()?)?;
    let admitted = admitted_names(&mut file)?;
    let detected = detect_format(&admitted).map_err(crate::installer_error)?;

    let mut session = match detected {
        Detected::Fomod => {
            let sha256 = archive_sha(&mut file)?;
            let installation = workspace
                .catalog
                .profile_installation_id(profile.get())
                .map_err(crate::import_error)?;
            let draft = workspace
                .catalog
                .save_installer_draft(
                    InstallerScope {
                        installation,
                        profile,
                    },
                    at,
                    InstallerArchive {
                        format: InstallerFormat::Fomod,
                        sha256,
                        parser_version: PARSER_VERSION,
                    },
                    BTreeMap::new(),
                    &mut file,
                )
                .map_err(crate::installer_error)?;
            let mut captured = Captured::default();
            let resumed = workspace.catalog.resume_installer_draft(
                draft.key,
                PARSER_VERSION,
                None,
                |archive, profile_input, choices| {
                    evaluate_fomod(archive, profile_input, choices, &mut captured)
                },
            );
            let (draft, view) = match resumed {
                Ok(resumed) => resumed,
                Err(error) => {
                    let _ = workspace.catalog.close_installer_draft(draft.key, draft.at);
                    return Err(crate::installer_error(error));
                }
            };
            let definition = captured.definition.ok_or_else(storage_error)?;
            Session {
                id: 0,
                profile,
                format: Format::Fomod,
                at: draft.at.get(),
                draft: Some(draft.key),
                definition,
                admitted: captured.admitted,
                view,
                choices: draft.choices,
                images: captured.images,
                digests: captured.digests,
                children: Vec::new(),
                multi: Vec::new(),
                profile_at,
                source: None,
                sha256: draft.archive.sha256,
            }
        }
        Detected::Bain(definition) => {
            let choices = default_choices(&definition, Format::Bain);
            let view = evaluate_declared(&definition, &admitted, &choices)
                .map_err(crate::installer_error)?;
            let sha256 = archive_sha(&mut file)?;
            let digests = capture_entries(&mut file, &admitted, &view, None, false)
                .map_err(crate::installer_error)?
                .digests;
            Session {
                id: 0,
                profile,
                format: Format::Bain,
                at: 1,
                draft: None,
                definition,
                admitted,
                view,
                choices,
                images: BTreeMap::new(),
                digests,
                children: Vec::new(),
                multi: Vec::new(),
                profile_at,
                source: Some(file),
                sha256,
            }
        }
        Detected::Bundle(definition) => {
            let choices = BTreeMap::new();
            let view = evaluate_declared(&definition, &admitted, &choices)
                .map_err(crate::installer_error)?;
            let sha256 = archive_sha(&mut file)?;
            let digests = capture_entries(&mut file, &admitted, &view, None, false)
                .map_err(crate::installer_error)?
                .digests;
            Session {
                id: 0,
                profile,
                format: Format::Bundle,
                at: 1,
                draft: None,
                definition,
                admitted,
                view,
                choices,
                images: BTreeMap::new(),
                digests,
                children: Vec::new(),
                multi: Vec::new(),
                profile_at,
                source: Some(file),
                sha256,
            }
        }
        Detected::Multi(definition, children) => {
            let choices = BTreeMap::new();
            let view = evaluate_declared(&definition, &admitted, &choices)
                .map_err(crate::installer_error)?;
            let multi = children
                .iter()
                .map(|spec| child_mapping(&spec.folder, &spec.label, &admitted))
                .collect::<Result<Vec<_>, DraftError>>()
                .map_err(crate::installer_error)?;
            let sha256 = archive_sha(&mut file)?;
            let digests = capture_entries(&mut file, &admitted, &view, None, true)
                .map_err(crate::installer_error)?
                .digests;
            Session {
                id: 0,
                profile,
                format: Format::MultiMod,
                at: 1,
                draft: None,
                definition,
                admitted,
                view,
                choices,
                images: BTreeMap::new(),
                digests,
                children,
                multi,
                profile_at,
                source: Some(file),
                sha256,
            }
        }
    };

    session.id = workspace.installer_sessions.mint()?;
    let dto = session_dto(&session);
    workspace.installer_sessions.insert(session);
    Ok(json(dto)?)
}

pub(crate) fn get(workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let args: SessionArgs = crate::decode(args)?;
    let id = crate::parse_id(&args.session_id)?;
    let session = workspace
        .installer_sessions
        .get(id)
        .ok_or_else(|| WireError::new(Code::MissingInput))?;
    Ok(json(session_dto(session))?)
}

pub(crate) fn update(workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let args: UpdateArgs = crate::decode(args)?;
    let id = crate::parse_id(&args.session_id)?;
    let at = crate::parse_id(&args.at)?;
    let option = OptionId {
        step: args.option.step,
        group: args.option.group,
        option: args.option.option,
    };
    let mut session = workspace
        .installer_sessions
        .take(id)
        .ok_or_else(|| WireError::new(Code::MissingInput))?;
    let result = update_session(workspace, &mut session, at, option, args.desired);
    let dto = result.as_ref().ok().map(|()| session_dto(&session));
    workspace.installer_sessions.put(session);
    result?;
    Ok(json(dto.ok_or_else(storage_error)?)?)
}

fn update_session(
    workspace: &mut Workspace,
    session: &mut Session,
    at: u64,
    option: OptionId,
    desired: bool,
) -> Result<(), WireError> {
    if session.at != at {
        return Err(WireError::new(Code::StaleDraft));
    }
    if session.format == Format::Fomod {
        let current = workspace
            .catalog
            .profile_view(session.profile.get())
            .map_err(crate::import_error)?
            .header
            .at;
        if current != session.profile_at {
            return Err(WireError::new(Code::StaleDraft));
        }
    }
    match session.format {
        Format::Fomod => {
            if session.hidden_group(option) {
                return Err(WireError::new(Code::OptionUnavailable));
            }
            let key = session.draft.ok_or_else(storage_error)?;
            let captured = RefCell::new(Captured::default());
            let updated = workspace.catalog.update_installer_draft(
                key,
                DraftRevision::new(at),
                option,
                desired,
                PARSER_VERSION,
                |archive, profile, choices| {
                    evaluate_fomod(archive, profile, choices, &mut captured.borrow_mut())
                },
            );
            let (draft, view) = updated.map_err(crate::installer_error)?;
            session.apply_draft(draft, view, captured.into_inner());
        }
        _ => {
            if !session.view.visible.contains(&option) || session.hidden_group(option) {
                return Err(WireError::new(Code::OptionUnavailable));
            }
            session.choices.insert(option, desired);
            let view = evaluate_declared(&session.definition, &session.admitted, &session.choices)
                .map_err(crate::installer_error)?;
            let source = session.source.as_mut().ok_or_else(storage_error)?;
            let capture = capture_entries(source, &session.admitted, &view, None, false)
                .map_err(crate::installer_error)?;
            session.view = view;
            session.digests = capture.digests;
            session.at = session
                .at
                .checked_add(1)
                .ok_or_else(|| WireError::new(Code::Storage))?;
        }
    }
    Ok(())
}

pub(crate) fn resume(workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let args: ResumeArgs = crate::decode(args)?;
    let profile = ProfileId::new(crate::parse_id(&args.profile_id)?);
    let draft_id = crate::parse_id(&args.draft_id)?;
    let mut replacement = match (&args.archive, &args.selection_id) {
        (Some(path), None) if !path.is_empty() => Some(
            File::open(path).map_err(|error| crate::io_error("open the chosen archive", &error))?,
        ),
        (None, Some(id)) => match workspace
            .selections
            .take(SelectionId::parse(id)?, Purpose::Archive)?
        {
            Source::Archive(file) => Some(file),
            Source::Installation(_) => return Err(WireError::new(Code::InvalidRequest)),
        },
        (None, None) => None,
        _ => return Err(WireError::new(Code::InvalidRequest)),
    };
    if let Some(expected) = workspace
        .installer_sessions
        .profile_at_for_draft(profile, draft_id)
    {
        let current = workspace
            .catalog
            .profile_view(profile.get())
            .map_err(crate::import_error)?
            .header
            .at;
        if current != expected {
            return Err(WireError::new(Code::StaleDraft));
        }
    }
    let key = InstallerDraftKey {
        profile,
        id: InstallerDraftId::new(draft_id),
    };
    let mut captured = Captured::default();
    let resumed = workspace.catalog.resume_installer_draft(
        key,
        PARSER_VERSION,
        replacement.as_mut().map(|file| file as &mut dyn Read),
        |archive, profile_input, choices| {
            evaluate_fomod(archive, profile_input, choices, &mut captured)
        },
    );
    let (draft, view) = resumed.map_err(crate::installer_error)?;
    let definition = captured.definition.ok_or_else(storage_error)?;
    let profile_at = workspace
        .catalog
        .profile_view(profile.get())
        .map_err(crate::import_error)?
        .header
        .at;
    let session = Session {
        id: workspace.installer_sessions.mint()?,
        profile,
        format: Format::Fomod,
        at: draft.at.get(),
        draft: Some(draft.key),
        definition,
        admitted: captured.admitted,
        view,
        choices: draft.choices,
        images: captured.images,
        digests: captured.digests,
        children: Vec::new(),
        multi: Vec::new(),
        profile_at,
        source: None,
        sha256: draft.archive.sha256,
    };
    let dto = session_dto(&session);
    workspace.installer_sessions.insert(session);
    Ok(json(dto)?)
}

fn child_owns(name: &str, folder: &str) -> bool {
    name.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn build_children(
    session: &Session,
    targets: &[ImportTarget],
) -> Result<InstallerChildren, WireError> {
    match session.format {
        Format::MultiMod => {
            if targets.len() != session.children.len() {
                return Err(WireError::new(Code::InvalidRequest));
            }
            if session.multi.len() != targets.len() {
                return Err(WireError::new(Code::InvalidRequest));
            }
            let mut children = Vec::with_capacity(targets.len());
            for (mapping, target) in session.multi.iter().zip(targets) {
                children.push(InstallerChild {
                    target: target.clone(),
                    mapping: mapping.clone(),
                });
            }
            Ok(InstallerChildren::Independent(children))
        }
        _ => {
            if targets.len() != 1 {
                return Err(WireError::new(Code::InvalidRequest));
            }
            let mut mapping = session
                .view
                .mapping
                .clone()
                .ok_or_else(|| WireError::new(Code::InvalidRequest))?;
            if session.format == Format::Bundle {
                mapping.label = "bundle".to_owned();
            }
            Ok(InstallerChildren::Single(InstallerChild {
                target: targets[0].clone(),
                mapping,
            }))
        }
    }
}

enum TargetKey<'a> {
    Append(&'a str),
    Replace(u64),
}

fn duplicate_targets(targets: &[ImportTarget]) -> Option<(usize, usize)> {
    let mut seen: BTreeMap<TargetKey<'_>, usize> = BTreeMap::new();
    for (index, target) in targets.iter().enumerate() {
        let key = match target {
            ImportTarget::Append { display_name } => TargetKey::Append(display_name.as_str()),
            ImportTarget::Replace { member } => TargetKey::Replace(member.get()),
        };
        if let Some(first) = seen.insert(key, index) {
            return Some((first, index));
        }
    }
    None
}

impl PartialEq for TargetKey<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Append(left), Self::Append(right)) => left == right,
            (Self::Replace(left), Self::Replace(right)) => left == right,
            _ => false,
        }
    }
}

impl Eq for TargetKey<'_> {}

impl PartialOrd for TargetKey<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TargetKey<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (Self::Append(left), Self::Append(right)) => left.cmp(right),
            (Self::Replace(left), Self::Replace(right)) => left.cmp(right),
            (Self::Append(_), Self::Replace(_)) => std::cmp::Ordering::Less,
            (Self::Replace(_), Self::Append(_)) => std::cmp::Ordering::Greater,
        }
    }
}

pub(crate) fn preview(workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let args: PreviewArgs = crate::decode(args)?;
    let id = crate::parse_id(&args.session_id)?;
    let at = crate::parse_id(&args.at)?;
    let targets = args
        .targets
        .into_iter()
        .map(TargetArgs::into_target)
        .collect::<Result<Vec<_>, WireError>>()?;
    if let Some((first, second)) = duplicate_targets(&targets) {
        return Err(WireError::with_detail(
            Code::TargetCollision,
            Detail::Pair { first, second },
        ));
    }
    let mut session = workspace
        .installer_sessions
        .take(id)
        .ok_or_else(|| WireError::new(Code::MissingInput))?;
    let result = preview_session(workspace, &mut session, at, &targets);
    workspace.installer_sessions.put(session);
    result
}

fn preview_session(
    workspace: &mut Workspace,
    session: &mut Session,
    at: u64,
    targets: &[ImportTarget],
) -> Result<Value, WireError> {
    if session.at != at {
        return Err(WireError::new(Code::StaleDraft));
    }
    if session.format == Format::Fomod {
        let current = workspace
            .catalog
            .profile_view(session.profile.get())
            .map_err(crate::import_error)?
            .header
            .at;
        if current != session.profile_at {
            return Err(WireError::new(Code::StaleDraft));
        }
    }
    let children = build_children(session, targets)?;
    let plan = match session.format {
        Format::Fomod => {
            let key = session.draft.ok_or_else(storage_error)?;
            workspace
                .catalog
                .preview_installer_plan(
                    InstallerPlanSource::Draft {
                        key,
                        at: DraftRevision::new(at),
                    },
                    children,
                )
                .map_err(crate::installer_error)?
        }
        _ => {
            let expected_revision = workspace
                .catalog
                .profile_token(session.profile)
                .map_err(crate::import_error)?;
            let installation = workspace
                .catalog
                .profile_installation_id(session.profile.get())
                .map_err(crate::import_error)?;
            let source = session.source.as_mut().ok_or_else(storage_error)?;
            source
                .seek(SeekFrom::Start(0))
                .map_err(|_| WireError::new(Code::Io))?;
            workspace
                .catalog
                .preview_installer_plan(
                    InstallerPlanSource::Admitted {
                        scope: InstallerScope {
                            installation,
                            profile: session.profile,
                        },
                        expected_revision,
                        archive_sha256: session.sha256,
                        input: source,
                    },
                    children,
                )
                .map_err(crate::installer_error)?
        }
    };
    let expected_revision = workspace
        .catalog
        .profile_token(session.profile)
        .map_err(crate::import_error)?;
    let plan_id = plan.key.id.get();
    workspace.installer_sessions.remember_plan(plan.key);
    let preview = InstallerPreview {
        plan_id: crate::decimal(plan_id),
        session_id: crate::decimal(session.id),
        profile_id: crate::decimal(session.profile.get()),
        at: crate::decimal(session.at),
        expected_revision: expected_revision.to_hex(),
        children: preview_children(session, &plan)?,
    };
    Ok(json(preview)?)
}

fn preview_children(
    session: &Session,
    plan: &ReviewedInstallerPlan,
) -> Result<Vec<InstallerPreviewChild>, WireError> {
    match &plan.children {
        InstallerChildren::Single(child) => Ok(vec![preview_child(0, child, session)?]),
        InstallerChildren::Independent(children) => children
            .iter()
            .enumerate()
            .map(|(index, child)| preview_child(index, child, session))
            .collect(),
    }
}

fn preview_child(
    index: usize,
    child: &InstallerChild,
    session: &Session,
) -> Result<InstallerPreviewChild, WireError> {
    let mut files = Vec::new();
    for (entry, targets) in child.mapping.targets_by_entry.iter().enumerate() {
        if targets.is_empty() {
            continue;
        }
        let Some((len, sha)) = session.digests.get(entry).and_then(|digest| *digest) else {
            return Err(storage_error());
        };
        let source = session
            .admitted
            .get(entry)
            .ok_or_else(storage_error)?
            .as_str()
            .to_owned();
        for target in targets {
            files.push(InstallerPreviewFile {
                source: source.clone(),
                target: Target {
                    role: Role::Data,
                    path: target.as_str().to_owned(),
                },
                sha256: crate::hex(&sha),
                len,
            });
        }
    }
    Ok(InstallerPreviewChild {
        index,
        target: installer_target(&child.target),
        files,
    })
}

fn find_plan(workspace: &mut Workspace, id: u64) -> Result<InstallerPlanKey, WireError> {
    let installations = workspace.list_installations()?;
    for listed in installations {
        let installation = crate::parse_id(&listed.id)?;
        let headers = workspace
            .catalog
            .profile_headers(installation)
            .map_err(crate::import_error)?;
        for header in headers {
            let key = InstallerPlanKey {
                profile: ProfileId::new(header.id),
                id: InstallPlanId::new(id),
            };
            if workspace.catalog.installer_plan_outcome(key).is_ok() {
                return Ok(key);
            }
        }
    }
    Err(WireError::new(Code::InvalidRequest))
}

pub(crate) fn apply(workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let args: ApplyArgs = crate::decode(args)?;
    let id = crate::parse_id(&args.plan_id)?;
    let key = match workspace.installer_sessions.plan(id) {
        Some(key) => key,
        None => find_plan(workspace, id)?,
    };
    let results = workspace
        .catalog
        .apply_installer_plan(key)
        .map_err(crate::installer_error)?;
    let at = workspace
        .catalog
        .profile_token(key.profile)
        .map_err(crate::import_error)?
        .to_hex();
    let children = results.into_iter().map(child_result).collect();
    Ok(json(InstallerApply {
        plan_id: crate::decimal(id),
        profile_id: crate::decimal(key.profile.get()),
        at,
        children,
    })?)
}

pub(crate) fn close(workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let args: CloseArgs = crate::decode(args)?;
    let id = crate::parse_id(&args.session_id)?;
    let at = crate::parse_id(&args.at)?;
    let session = workspace
        .installer_sessions
        .take(id)
        .ok_or_else(|| WireError::new(Code::MissingInput))?;
    if session.at != at {
        workspace.installer_sessions.put(session);
        return Err(WireError::new(Code::StaleDraft));
    }
    if let Some(key) = session.draft {
        if let Err(error) = workspace
            .catalog
            .close_installer_draft(key, DraftRevision::new(at))
        {
            workspace.installer_sessions.put(session);
            return Err(crate::installer_error(error));
        }
    }
    Ok(json(InstallerClosed { closed: true })?)
}

fn installer_target(target: &ImportTarget) -> InstallerTarget {
    match target {
        ImportTarget::Append { display_name } => InstallerTarget::Append {
            name: display_name.clone(),
        },
        ImportTarget::Replace { member } => InstallerTarget::Replace {
            member_id: crate::decimal(member.get()),
        },
    }
}

fn child_receipt(receipt: &InstallerChildReceipt) -> (String, String, String, String) {
    (
        crate::decimal(receipt.import.get()),
        crate::decimal(receipt.member.get()),
        crate::decimal(receipt.mod_id.get()),
        receipt.revision.to_hex(),
    )
}

fn child_result(row: DraftChildResult) -> InstallerChildResult {
    let outcome = match row.outcome {
        InstallerChildOutcome::Complete(receipt) => {
            let (import_id, member_id, mod_id, revision) = child_receipt(&receipt);
            InstallerChildOutcomeView::Complete {
                import_id,
                member_id,
                mod_id,
                revision,
            }
        }
        InstallerChildOutcome::TargetCommittedSourcePending(receipt) => {
            let (import_id, member_id, mod_id, revision) = child_receipt(&receipt);
            InstallerChildOutcomeView::TargetCommittedSourcePending {
                import_id,
                member_id,
                mod_id,
                revision,
            }
        }
        InstallerChildOutcome::Failed { import, error } => InstallerChildOutcomeView::Failed {
            import_id: import.map(|id| crate::decimal(id.get())),
            error: crate::import_error(error),
        },
        InstallerChildOutcome::Unstarted => InstallerChildOutcomeView::Unstarted,
    };
    InstallerChildResult {
        index: row.index,
        target: installer_target(&row.target),
        outcome,
    }
}

fn option_state(state: OptionState) -> InstallerOptionStateDto {
    match state {
        OptionState::Required => InstallerOptionStateDto::Required,
        OptionState::Recommended => InstallerOptionStateDto::Recommended,
        OptionState::Optional => InstallerOptionStateDto::Optional,
        OptionState::NotUsable => InstallerOptionStateDto::NotUsable,
        OptionState::CouldBeUsable => InstallerOptionStateDto::CouldBeUsable,
    }
}

fn rule_state(rule: &OptionStateRule) -> InstallerOptionStateDto {
    match rule {
        OptionStateRule::Static(state) => option_state(*state),
        OptionStateRule::Conditional { default, .. } => option_state(*default),
    }
}

fn cardinality(rule: GroupCardinality) -> InstallerCardinalityDto {
    match rule {
        GroupCardinality::Any => InstallerCardinalityDto::Any,
        GroupCardinality::All => InstallerCardinalityDto::All,
        GroupCardinality::ExactlyOne => InstallerCardinalityDto::ExactlyOne,
        GroupCardinality::AtMostOne => InstallerCardinalityDto::AtMostOne,
        GroupCardinality::AtLeastOne => InstallerCardinalityDto::AtLeastOne,
    }
}

fn violation(row: &InstallerViolation) -> InstallerViolationView {
    match row {
        InstallerViolation::ModuleDependencyUnsatisfied => {
            InstallerViolationView::ModuleDependencyUnsatisfied
        }
        InstallerViolation::OptionUnavailable { option } => {
            InstallerViolationView::OptionUnavailable {
                option: option_id(*option),
            }
        }
        InstallerViolation::Cardinality {
            step,
            group,
            rule,
            selected,
            available,
        } => InstallerViolationView::Cardinality {
            step: *step,
            group: *group,
            rule: cardinality(*rule),
            selected: *selected,
            available: *available,
        },
        InstallerViolation::NoOutputs => InstallerViolationView::NoOutputs,
    }
}

fn option_id(id: OptionId) -> InstallerOptionId {
    InstallerOptionId {
        step: id.step,
        group: id.group,
        option: id.option,
    }
}

fn child_files(session: &Session, spec: &ChildSpec, index: usize) -> Vec<String> {
    let mapping = match session.format {
        Format::MultiMod => session.multi.get(index),
        _ => session.view.mapping.as_ref(),
    };
    let Some(mapping) = mapping else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for (index, name) in session.admitted.iter().enumerate() {
        if child_owns(name.as_str(), &spec.folder) {
            for target in &mapping.targets_by_entry[index] {
                files.push(target.as_str().to_owned());
            }
        }
    }
    files
}

fn session_dto(session: &Session) -> InstallerSession {
    let mut steps = Vec::new();
    let mut order: Vec<usize> = (0..session.definition.steps.len()).collect();
    order.sort_by_key(|&index| (session.definition.steps[index].display_order, index));
    for step_index in order {
        let step = &session.definition.steps[step_index];
        let mut groups = Vec::new();
        let mut group_order: Vec<usize> = (0..step.groups.len()).collect();
        group_order.sort_by_key(|&index| (step.groups[index].display_order, index));
        for group_index in group_order {
            let group = &step.groups[group_index];
            if group_hidden(&group.label) {
                continue;
            }
            let mut options = Vec::new();
            let mut option_order: Vec<usize> = (0..group.options.len()).collect();
            option_order.sort_by_key(|&index| (group.options[index].display_order, index));
            for option_index in option_order {
                let option = &group.options[option_index];
                let id = OptionId {
                    step: step_index as u16,
                    group: group_index as u16,
                    option: option_index as u16,
                };
                options.push(InstallerOptionView {
                    id: option_id(id),
                    label: option.label.clone(),
                    state: rule_state(&option.state),
                    selected: session.view.selected.get(&id).copied().unwrap_or(false),
                    enabled: session.view.enabled.contains(&id),
                    required: session.view.required.contains(&id),
                    preview: session.images.get(&id).cloned(),
                });
            }
            groups.push(InstallerGroupView {
                label: group.label.clone(),
                cardinality: cardinality(group.cardinality),
                options,
            });
        }
        steps.push(InstallerStepView {
            label: step.label.clone(),
            groups,
        });
    }
    let children = session
        .children
        .iter()
        .enumerate()
        .map(|(index, spec)| InstallerChildView {
            index,
            label: spec.label.clone(),
            files: child_files(session, spec, index),
        })
        .collect();
    InstallerSession {
        session_id: crate::decimal(session.id),
        draft_id: session.draft.map(|key| crate::decimal(key.id.get())),
        profile_id: crate::decimal(session.profile.get()),
        at: crate::decimal(session.at),
        format: session.format.dto(),
        steps,
        children,
        violations: session.view.violations.iter().map(violation).collect(),
    }
}
