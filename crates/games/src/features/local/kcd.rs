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

fn unit_id(edition: Edition, folder: &str, manifest: Option<&[u8]>) -> Option<String> {
    match edition {
        Edition::One => Some(folder.to_owned()),
        Edition::Two => {
            let metadata = std::str::from_utf8(manifest?).ok()?;
            element_text(metadata, "modid")
                .or_else(|| element_text(metadata, "name"))
                .map(|id| id.trim().to_owned())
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

    for package in low_to_high {
        let mut units: Vec<Unit<'_>> = Vec::new();
        for member in package.members {
            if super::file_name(&member.path) != "mod.manifest" {
                continue;
            }
            let dir = super::parent(&member.path).unwrap_or("");
            let folder = dir.rsplit('/').next().unwrap_or(dir);
            let Some(id) = unit_id(edition, folder, member.metadata) else {
                return Err(Refusal::InvalidPackage);
            };
            if units.iter().any(|unit| unit.dir == dir) {
                continue;
            }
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
                enabled_ids.push(unit.id.clone());
            }
            if !managed.iter().any(|id| id == &unit.id) {
                managed.push(unit.id.clone());
            }
            if !package.enabled {
                continue;
            }
            for member in package.members {
                let Some(rest) = strip_prefix(&member.path, unit.dir) else {
                    continue;
                };
                files.push(place(
                    package,
                    member,
                    Root::Install,
                    super::join(&format!("Mods/{}", unit.folder), rest),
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
    ));

    Ok(Plan {
        files,
        effects,
        intent: (),
    })
}
