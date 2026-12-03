use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use marduk_core::deployment::SettingsPayload;
use marduk_core::resolve::ResolvedFiles;
use marduk_core::targets::{RelativePath, RootRole};
use marduk_games::features::larian::{
    BALDURS_GATE_3 as POLICY, Module, OrderBaseline, PakContent, PakEvidence, PakModule, PakOrigin,
    Patch, PlacedPak, ProfileScope, Runtime, Store, Variant, builtin_folders, builtin_ids,
    is_campaign, is_override, plan_modsettings, serialize_modsettings,
};
use marduk_platform::InstallationBinding;
use marduk_storage::operation_journal::SelectedInstallation;
use quick_xml::{
    Reader, XmlVersion,
    events::{BytesStart, Event},
};
use sha2::{Digest, Sha256};

use crate::{Code, WireError, Workspace, deploy_error, root_error};

const PROFILE: &str = "PlayerProfiles/Public/modsettings.lsx";
const MAX_PROFILE_BYTES: u64 = 4 * 1024 * 1024;
pub(crate) const NATIVE_EXE: &str = "bin/bg3";
pub(crate) const DX11_EXE: &str = "bin/bg3_dx11.exe";

#[cfg(target_os = "linux")]
pub(crate) fn native_build(root: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    let resolve = |relative| marduk_platform::effects::resolve_existing_spelling(root, relative);
    // Windows is the catalogue target for a dual-binary installation. A missing
    // Proton prerequisite is not evidence that the title selected native mode.
    matches!(
        resolve("bin/bg3.exe"),
        Err(marduk_core::root_identity::RootError::MissingParent)
    ) && matches!(
        resolve(DX11_EXE),
        Err(marduk_core::root_identity::RootError::MissingParent)
    ) && resolve(NATIVE_EXE)
        .ok()
        .and_then(|path| path.symlink_metadata().ok())
        .is_some_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

impl Workspace {
    pub(crate) fn recorded_larian_user_data(
        &self,
        selected: &SelectedInstallation,
    ) -> Result<(String, InstallationBinding), WireError> {
        let (runtime, path, identity) = self
            .journal
            .user_data(selected)
            .map_err(deploy_error)?
            .ok_or_else(user_root_unavailable)?;
        let bound = marduk_platform::reopen_user_data(&path, &identity)
            .map_err(|_| user_root_unavailable())?;
        Ok((runtime, bound))
    }

    pub(crate) fn bind_larian_user_data(
        &mut self,
        selected: &SelectedInstallation,
    ) -> Result<InstallationBinding, WireError> {
        let title = self.game(&selected.game_key)?;
        #[cfg(target_os = "linux")]
        let (runtime, path) = match self.launch_target(title, &selected.locator) {
            marduk_games::GameTarget::Windows => (
                "proton",
                Some(marduk_platform::steam::proton_user_data(
                    &crate::launch::discover_proton(self, selected)?,
                    POLICY.user_dir,
                )),
            ),
            marduk_games::GameTarget::Native => (
                "native",
                marduk_platform::steam::native_user_data(POLICY.user_dir),
            ),
        };
        #[cfg(windows)]
        let (runtime, path) = (
            "windows",
            marduk_platform::steam::native_user_data(POLICY.user_dir),
        );
        let path = path.ok_or_else(user_root_unavailable)?;
        if let Some((recorded_runtime, recorded_path, identity)) =
            self.journal.user_data(selected).map_err(deploy_error)?
        {
            if runtime != recorded_runtime || path != recorded_path {
                return Err(user_root_unavailable());
            }
            return marduk_platform::reopen_user_data(&recorded_path, &identity)
                .map_err(|_| user_root_unavailable());
        }
        let binding =
            marduk_platform::open_user_data(&path).map_err(|_| user_root_unavailable())?;
        if self
            .journal
            .user_data_owner_other_than(selected.id, &path, binding.identities().0)
            .map_err(deploy_error)?
            .is_some()
        {
            return Err(refusal(
                Code::Busy,
                "BG3 user-data directory is already bound by another installation",
            ));
        }
        self.journal
            .bind_user_data(selected, runtime, &path, binding.identities().0)
            .map_err(deploy_error)?;
        Ok(binding)
    }
}

fn user_root_unavailable() -> WireError {
    refusal(
        Code::TargetUnavailable,
        "BG3 user-data directory for the selected runtime is unavailable",
    )
}

fn refusal(code: Code, message: &str) -> WireError {
    WireError {
        code,
        message: Some(message.to_owned()),
        detail: None,
    }
}

pub(crate) fn route_and_generate(
    app_data: &Path,
    selected: &SelectedInstallation,
    user: &InstallationBinding,
    runtime: &str,
    resolved: &mut ResolvedFiles,
    mod_order: &[u64],
) -> Result<Option<(RelativePath, SettingsPayload)>, WireError> {
    let mut paks = Vec::new();
    for entry in &mut resolved.entries {
        let path = entry.target.relative.as_str();
        let Some((top, rest)) = path.split_once('/') else {
            continue;
        };
        if top.eq_ignore_ascii_case("Mods")
            && !rest.contains('/')
            && rest.to_ascii_lowercase().ends_with(".pak")
        {
            entry.target.root = RootRole::UserData;
            let winner = entry
                .winner()
                .ok_or_else(|| WireError::new(Code::StalePlan))?;
            let source =
                crate::launch::payload_path(app_data, winner.mod_id.get(), &winner.input.relative);
            let evidence = inspect_pak(&source)?;
            let priority = mod_order
                .iter()
                .position(|id| *id == winner.mod_id.get())
                .ok_or_else(|| WireError::new(Code::StalePlan))?;
            paks.push((
                priority,
                PlacedPak {
                    path: entry.target.relative.clone(),
                    evidence,
                    origin: PakOrigin::Managed,
                },
            ));
        } else if top.eq_ignore_ascii_case("bin") {
            entry.target.root = RootRole::GameRoot;
        }
    }
    if paks.iter().all(|(_, pak)| {
        matches!(
            pak.evidence,
            PakEvidence::Lspk {
                content: PakContent::Override,
                ..
            }
        )
    }) {
        return Ok(None);
    }
    paks.sort_by_key(|(priority, _)| *priority);
    let mut paks: Vec<_> = paks.into_iter().map(|(_, pak)| pak).collect();
    let relative = RelativePath::parse(PROFILE).expect("static profile path");
    let target = marduk_platform::resolve_existing_parent(user, &relative).map_err(root_error)?;
    let profile = target.public_path();
    let fail = || {
        refusal(
            Code::MissingPrerequisite,
            "BG3 requires a readable Public profile with a recognized Patch 6, 7 or 8 campaign",
        )
    };
    let mut bytes = Vec::new();
    let observed = marduk_platform::observe_target(&target).map_err(root_error)?;
    if !matches!(
        observed,
        marduk_core::root_identity::TargetObservation::Regular { .. }
    ) {
        return Err(fail());
    }
    File::open(&profile)
        .and_then(|file| file.take(MAX_PROFILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| fail())?;
    if bytes.len() as u64 > MAX_PROFILE_BYTES {
        return Err(fail());
    }
    let (version, mut rows) = read_profile(&bytes).ok_or_else(fail)?;
    let patch = match version {
        [4, 0, _, _] => Patch::Six,
        [4, 7, _, _] => Patch::Seven,
        [4, 8, _, _] => Patch::Eight,
        _ => return Err(fail()),
    };
    if rows.is_empty() {
        return Err(fail());
    }
    let campaign = rows.remove(0);
    if !is_campaign(&campaign) {
        return Err(fail());
    }
    let managed_uuids = paks
        .iter()
        .filter_map(|pak| module_uuid(&pak.evidence))
        .collect::<Vec<_>>();
    let builtins = builtin_ids(&campaign);
    let external_order = rows
        .into_iter()
        .filter(|module| {
            !is_campaign(module)
                && !builtins
                    .iter()
                    .any(|uuid| uuid.eq_ignore_ascii_case(&module.uuid))
        })
        .map(|module| module.uuid)
        .filter(|uuid| {
            !managed_uuids
                .iter()
                .any(|managed| managed.eq_ignore_ascii_case(uuid))
        })
        .collect::<Vec<_>>();
    if !external_order.is_empty() {
        observe_external_paks(user, &external_order, &mut paks)?;
    }
    let scope = ProfileScope {
        variant: Variant {
            store: if selected.steam_app_id.is_some() {
                Store::Steam
            } else {
                Store::Gog
            },
            runtime: match runtime {
                "native" => Runtime::DeckNative,
                "windows" => Runtime::Windows,
                _ => Runtime::Proton,
            },
            patch,
            // The observed LSX header selects the serializer, not a guessed game build.
            build: "",
            executable: "",
        },
        game_root: selected.locator.clone(),
        user_root: user.data_path(),
    };
    let baseline = OrderBaseline {
        scope: scope.clone(),
        version,
        campaign,
        builtins,
        external_order,
    };
    let settings =
        plan_modsettings(&POLICY, &scope, &baseline, &paks, None, None).map_err(|reason| {
            refusal(
                Code::InvalidOrder,
                &format!("BG3 mod list refused: {reason:?}"),
            )
        })?;
    let bytes = serialize_modsettings(&settings).into_bytes();
    let payload = SettingsPayload {
        sha256: Sha256::digest(&bytes).into(),
        len: bytes.len() as u64,
        bytes,
    };
    Ok(Some((relative, payload)))
}

fn inspect_pak(path: &Path) -> Result<PakEvidence, WireError> {
    let read = || {
        let file = File::open(path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        marduk_archive::inspect_lspk_with_builtin_folders(
            file,
            marduk_archive::ArchiveLimits {
                max_file_bytes: MAX_PROFILE_BYTES,
                ..marduk_archive::M1_ZIP_LIMITS
            },
            &builtin_folders(),
        )
        .ok()
    };
    let pak = read().ok_or_else(|| {
        refusal(
            Code::UnsupportedTarget,
            &format!("cannot inspect BG3 package {}", path.display()),
        )
    })?;
    let content = match pak.metadata.module {
        Some(module) if !is_override(&module.folder, &pak.entries) => {
            PakContent::Module(PakModule {
                description: Module {
                    uuid: module.uuid,
                    folder: module.folder,
                    name: module.name,
                    md5: pak.details.md5,
                    version64: module.version64.unwrap_or(0),
                    publish_handle: pak.details.publish_handle,
                },
                dependencies: pak.details.dependencies,
                adventure: pak.details.adventure,
                extender_minimum: extender_minimum(pak.extender_config.as_deref())?,
            })
        }
        _ => PakContent::Override,
    };
    Ok(PakEvidence::Lspk {
        version: pak.metadata.version,
        content,
    })
}

fn extender_minimum(bytes: Option<&[u8]>) -> Result<Option<u32>, WireError> {
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let invalid = || {
        refusal(
            Code::UnsupportedTarget,
            "BG3 package has an unreadable extender configuration",
        )
    };
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let json: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    match json.as_object().ok_or_else(invalid)?.get("RequiredVersion") {
        None => Ok(None),
        Some(value) if value.as_i64() == Some(-1) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .map(Some)
            .ok_or_else(invalid),
    }
}

fn module_uuid(evidence: &PakEvidence) -> Option<&str> {
    let PakEvidence::Lspk {
        content: PakContent::Module(module),
        ..
    } = evidence
    else {
        return None;
    };
    Some(&module.description.uuid)
}

fn observe_external_paks(
    user: &InstallationBinding,
    external_order: &[String],
    paks: &mut Vec<PlacedPak>,
) -> Result<(), WireError> {
    let root =
        marduk_platform::effects::resolve_existing_spelling(&user.data_path(), POLICY.mods_dir)
            .map_err(root_error)?;
    for (n, item) in fs::read_dir(root)
        .map_err(|_| WireError::new(Code::Io))?
        .enumerate()
    {
        if n >= marduk_archive::M1_ZIP_LIMITS.max_entries {
            return Err(WireError::new(Code::UnsupportedTarget));
        }
        let item = item.map_err(|_| WireError::new(Code::Io))?;
        let name = item.file_name();
        let Some(name) = name
            .to_str()
            .filter(|name| name.to_ascii_lowercase().ends_with(".pak"))
        else {
            continue;
        };
        let path = RelativePath::parse(&format!("Mods/{name}"))
            .map_err(|_| WireError::new(Code::InvalidPath))?;
        if paks
            .iter()
            .any(|pak| pak.path.as_str().eq_ignore_ascii_case(path.as_str()))
        {
            continue;
        }
        let resolved = marduk_platform::resolve_existing_parent(user, &path).map_err(root_error)?;
        if !marduk_platform::existing_file_leaf(&resolved).map_err(root_error)? {
            continue;
        }
        let evidence = inspect_pak(&resolved.public_path())?;
        if module_uuid(&evidence).is_some_and(|uuid| {
            external_order
                .iter()
                .any(|external| external.eq_ignore_ascii_case(uuid))
        }) {
            paks.push(PlacedPak {
                path,
                evidence,
                origin: PakOrigin::External,
            });
        }
    }
    Ok(())
}

fn field(event: &BytesStart<'_>, key: &str) -> Option<String> {
    event
        .try_get_attribute(key)
        .ok()??
        .normalized_value(XmlVersion::Implicit1_0)
        .ok()
        .map(|value| value.into_owned())
}

fn read_profile(bytes: &[u8]) -> Option<([u32; 4], Vec<Module>)> {
    let mut reader = Reader::from_reader(bytes);
    let mut version = None;
    let mut rows = Vec::new();
    let mut row = BTreeMap::new();
    let mut nodes: Vec<String> = Vec::new();
    loop {
        match reader.read_event().ok()? {
            Event::Empty(event) if event.name().as_ref() == "version" => {
                version = Some([
                    field(&event, "major")?.parse().ok()?,
                    field(&event, "minor")?.parse().ok()?,
                    field(&event, "revision")?.parse().ok()?,
                    field(&event, "build")?.parse().ok()?,
                ]);
            }
            Event::Start(event) if event.name().as_ref() == "node" => {
                nodes.push(field(&event, "id")?);
            }
            Event::Empty(event)
                if event.name().as_ref() == "attribute"
                    && nodes.last().is_some_and(|id| id == "ModuleShortDesc")
                    && nodes.iter().any(|id| id == "Mods")
                    && !nodes.iter().any(|id| id == "Dependencies") =>
            {
                if row
                    .insert(field(&event, "id")?, field(&event, "value")?)
                    .is_some()
                {
                    return None;
                }
            }
            Event::End(event) if event.name().as_ref() == "node" => {
                let closing = nodes.pop()?;
                if closing == "ModuleShortDesc" && nodes.iter().any(|id| id == "Mods") {
                    rows.push(Module {
                        uuid: row.remove("UUID")?,
                        folder: row.remove("Folder")?,
                        name: row.remove("Name")?,
                        md5: row.remove("MD5").unwrap_or_default(),
                        version64: row
                            .remove("Version64")
                            .or_else(|| row.remove("Version"))?
                            .parse()
                            .ok()?,
                        publish_handle: row
                            .remove("PublishHandle")
                            .and_then(|value| value.parse().ok()),
                    });
                    row.clear();
                }
            }
            Event::DocType(_) => return None,
            Event::Eof => break,
            _ => {}
        }
    }
    Some((version?, rows))
}
