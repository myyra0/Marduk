use std::collections::HashSet;

use super::{Context, Package, Plan, Refusal, Root, check, place};

const SIMS3: &str = "Electronic Arts/The Sims 3";
const SIMS4: &str = "Electronic Arts/The Sims 4";

#[derive(Clone, Copy, Eq, PartialEq)]
enum Edition {
    Three,
    Four,
}

fn edition(context: &Context<'_>) -> Result<Edition, Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(47890), "Game/Bin/TS3W.exe") => Ok(Edition::Three),
        (Some(1222670), "Game/Bin/TS4_x64.exe") => Ok(Edition::Four),
        _ => Err(Refusal::WrongVariant),
    }
}

fn tray_extension(extension: &str) -> bool {
    matches!(
        extension,
        "trayitem" | "blueprint" | "bpi" | "hhi" | "sgi" | "householdbinary" | "room" | "rmi"
    )
}

pub fn plan(context: Context<'_>, low_to_high: &[Package<'_>]) -> Result<Plan, Refusal> {
    check(&context)?;
    let edition = edition(&context)?;

    let mut files = Vec::new();
    let mut tray_names = HashSet::new();
    let mut mods_placement = false;

    for package in low_to_high.iter().filter(|package| package.enabled) {
        for member in package.members {
            let path = &member.path;
            let extension = super::extension(path);
            match edition {
                Edition::Three => {
                    let target = if super::starts_with(path, "Mods")
                        || super::starts_with(path, "SavedSims")
                    {
                        super::join(SIMS3, path.as_str())?
                    } else {
                        match extension.as_deref() {
                            Some("sims3pack") => return Err(Refusal::ExternalImport),
                            Some("sim") => {
                                super::join(&format!("{SIMS3}/SavedSims"), super::file_name(path))?
                            }
                            Some("package") => {
                                mods_placement = true;
                                super::join(
                                    &format!("{SIMS3}/Mods/Packages"),
                                    super::file_name(path),
                                )?
                            }
                            _ => return Err(Refusal::InvalidPackage),
                        }
                    };
                    if super::starts_with(path, "Mods") {
                        mods_placement = true;
                    }
                    files.push(place(package, member, Root::Documents, target));
                }
                Edition::Four => {
                    if let Some(extension) = extension.as_deref() {
                        if tray_extension(extension) {
                            let name = super::file_name(path);
                            if !tray_names.insert(name.to_ascii_lowercase()) {
                                return Err(Refusal::Collision);
                            }
                            files.push(place(
                                package,
                                member,
                                Root::Documents,
                                super::join(&format!("{SIMS4}/Tray"), name)?,
                            ));
                            continue;
                        }
                    }
                    let Some(rest) = super::strip_prefix(path, "Mods") else {
                        return Err(Refusal::InvalidPackage);
                    };
                    if extension.as_deref() == Some("ts4script") {
                        let depth = rest.split('/').count().saturating_sub(1);
                        if depth > 1 {
                            return Err(Refusal::InvalidPackage);
                        }
                    }
                    mods_placement = true;
                    files.push(place(
                        package,
                        member,
                        Root::Documents,
                        super::join(SIMS4, path.as_str())?,
                    ));
                }
            }
        }
    }

    let mut effects = Vec::new();
    if edition == Edition::Three && mods_placement {
        const CFG: &str = "Electronic Arts/The Sims 3/Mods/Resource.cfg";
        let Some(row) = super::baseline(&context, Root::Documents, CFG) else {
            return Err(Refusal::MissingBaseline);
        };
        if row.bytes.is_none() {
            let written = "\
Priority 500
PackedFile Packages/*.package
PackedFile Packages/*.dbc
PackedFile Packages/*.ebc
Priority 1000
PackedFile Overrides/*.package
PackedFile Overrides/*.dbc
PackedFile Overrides/*.ebc
";
            effects.push(super::effect(
                &context,
                Root::Documents,
                CFG,
                None,
                written.as_bytes().to_vec(),
            )?);
        }
    }

    Ok(Plan {
        files,
        effects,
        intent: (),
    })
}
