use super::{Context, Package, Plan, Refusal, Root, check, place};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Build {
    B41,
    B42,
}

fn edition(context: &Context<'_>) -> Result<(), Refusal> {
    if context.reviewed.app == Some(108600)
        && super::file_name(&context.reviewed.executable)
            .eq_ignore_ascii_case("ProjectZomboid64.exe")
    {
        Ok(())
    } else {
        Err(Refusal::WrongVariant)
    }
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    build: Build,
) -> Result<Plan, Refusal> {
    check(&context)?;
    edition(&context)?;

    fn under_mods(path: &str) -> Option<&str> {
        if let Some(rest) = path.strip_prefix("mods/") {
            return Some(rest);
        }
        let marker = path.find("/mods/")?;
        Some(&path[marker + "/mods/".len()..])
    }

    let mut files = Vec::new();

    for package in low_to_high.iter().filter(|package| package.enabled) {
        // (member, path relative to the bundle's `mods` root, was under `mods`)
        let mut normalized: Vec<(&super::Member<'_>, String, bool)> = Vec::new();
        for member in package.members {
            match under_mods(member.path.as_str()) {
                Some(rest) => normalized.push((member, rest.to_owned(), true)),
                None => normalized.push((member, member.path.as_str().to_owned(), false)),
            }
        }

        match build {
            Build::B41 => {
                let mut units: Vec<String> = Vec::new();
                for (_, path, _) in &normalized {
                    let unit = path.split('/').next().unwrap_or(path).to_owned();
                    if !units.contains(&unit) {
                        units.push(unit);
                    }
                }
                for unit in &units {
                    let manifest = format!("{unit}/mod.info");
                    if !normalized.iter().any(|(_, path, _)| path == &manifest) {
                        return Err(Refusal::WrongVariant);
                    }
                }
                for (member, path, _) in &normalized {
                    let unit = path.split('/').next().unwrap_or(path);
                    let rest = path
                        .strip_prefix(unit)
                        .unwrap_or(path)
                        .trim_start_matches('/');
                    files.push(place(
                        package,
                        member,
                        Root::UserCache,
                        super::join(&format!("mods/{unit}"), rest)?,
                    ));
                }
            }
            Build::B42 => {
                let mut any = false;
                for (member, path, in_mods) in &normalized {
                    if !in_mods {
                        continue;
                    }
                    any = true;
                    files.push(place(
                        package,
                        member,
                        Root::UserCache,
                        super::join("mods", path)?,
                    ));
                }
                if !any {
                    return Err(Refusal::WrongVariant);
                }
            }
        }
    }

    Ok(Plan {
        files,
        effects: Vec::new(),
        intent: (),
    })
}
