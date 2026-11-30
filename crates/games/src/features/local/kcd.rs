use super::{Context, Package, Plan, Refusal, Root, check, element_text, place, strip_prefix};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Edition {
    One,
    Two,
}

struct Unit<'a> {
    folder: &'a str,
    dir: &'a str,
    id: String,
}

fn edition(context: &Context<'_>) -> Result<Edition, Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(379430), "bin/win64/KingdomCome.exe") => Ok(Edition::One),
        (Some(1771300), "bin/Win64MasterMasterSteamPGO/KingdomCome.exe") => Ok(Edition::Two),
        _ => Err(Refusal::WrongVariant),
    }
}

fn valid_manifest_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn unit_id(edition: Edition, folder: &str, manifest: Option<&[u8]>) -> Option<String> {
    match edition {
        Edition::One => Some(folder.to_owned()),
        Edition::Two => {
            let metadata = std::str::from_utf8(manifest?).ok()?;
            let id = element_text(metadata, "modid").or_else(|| element_text(metadata, "name"))?;
            let id = id.trim().to_owned();
            valid_manifest_id(&id).then_some(id)
        }
    }
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    external_ids: &[&str],
) -> Result<Plan, Refusal> {
    check(&context)?;
    let edition = edition(&context)?;

    let mut files = Vec::new();
    let mut enabled_ids: Vec<String> = Vec::new();
    let mut managed: Vec<String> = Vec::new();
    let mut seen_enabled: Vec<String> = Vec::new();
    let mut seen_folders: Vec<String> = Vec::new();

    for package in low_to_high {
        let roots = super::manifest_units(package, "mod.manifest");
        let mut units: Vec<Unit<'_>> = Vec::new();
        for (dir, name) in &roots {
            let manifest = package
                .members
                .iter()
                .find(|member| {
                    super::file_name(&member.path) == "mod.manifest"
                        && super::parent(&member.path).unwrap_or("") == dir
                })
                .and_then(|member| member.metadata);
            let folder = if dir.is_empty() {
                name.as_str()
            } else {
                dir.rsplit('/').next().unwrap_or(dir)
            };
            let Some(id) = unit_id(edition, folder, manifest) else {
                return Err(Refusal::InvalidPackage);
            };
            units.push(Unit { folder, dir, id });
        }
        if units.is_empty() {
            return Err(Refusal::InvalidPackage);
        }

        for unit in &units {
            if package.enabled {
                if seen_enabled.iter().any(|id| id == &unit.id) {
                    return Err(Refusal::Collision);
                }
                seen_enabled.push(unit.id.clone());
                let folder = unit.folder.to_lowercase();
                if seen_folders.contains(&folder) {
                    return Err(Refusal::Collision);
                }
                seen_folders.push(folder);
                enabled_ids.push(unit.id.clone());
            }
            if !managed.iter().any(|id| id == &unit.id) {
                managed.push(unit.id.clone());
            }
            if !package.enabled {
                continue;
            }
            for member in package.members {
                let rest = if unit.dir.is_empty() {
                    member.path.as_str()
                } else {
                    let Some(rest) = strip_prefix(&member.path, unit.dir) else {
                        continue;
                    };
                    rest
                };
                files.push(place(
                    package,
                    member,
                    Root::Install,
                    super::join(&format!("Mods/{}", unit.folder), rest)?,
                ));
            }
        }
    }

    let mut effects = Vec::new();
    let Some(row) = super::baseline(&context, Root::Install, "Mods/mod_order.txt") else {
        return Err(Refusal::MissingBaseline);
    };
    let existing: Vec<String> = match row.bytes {
        Some(bytes) => std::str::from_utf8(bytes)
            .map_err(|_| Refusal::InvalidPackage)?
            .split('\n')
            .map(|line| line.trim_end_matches('\r'))
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_owned)
            .collect(),
        None => external_ids.iter().map(|id| (*id).to_owned()).collect(),
    };

    let mut lines: Vec<String> = existing
        .into_iter()
        .filter(|line| !managed.iter().any(|id| id.eq_ignore_ascii_case(line)))
        .collect();
    lines.extend(enabled_ids);

    let mut written = lines.join("\n");
    if !written.is_empty() {
        written.push('\n');
    }

    effects.push(super::effect(
        &context,
        Root::Install,
        "Mods/mod_order.txt",
        row.bytes,
        written.into_bytes(),
    )?);

    Ok(Plan {
        files,
        effects,
        intent: (),
    })
}
