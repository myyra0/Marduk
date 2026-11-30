use super::{Context, Package, Plan, Refusal, Root, check, place, strip_prefix};

fn gate_variant(context: &Context<'_>) -> Result<(), Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(251570), "7DaysToDie.exe") => Ok(()),
        _ => Err(Refusal::WrongVariant),
    }
}

fn numbered(name: &str, number: u32) -> String {
    let base = name
        .split_once('_')
        .filter(|(prefix, _)| {
            !prefix.is_empty() && prefix.bytes().all(|byte| byte.is_ascii_digit())
        })
        .map_or(name, |(_, rest)| rest);
    format!("{number}_{base}")
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    number_units: bool,
) -> Result<Plan, Refusal> {
    check(&context)?;
    gate_variant(&context)?;

    let mut files = Vec::new();
    let mut next_number = 10_001;

    for package in low_to_high.iter().filter(|package| package.enabled) {
        let mut units = super::manifest_units(package, "ModInfo.xml");
        units.sort_by_key(|(directory, _)| std::cmp::Reverse(directory.len()));

        let mut names: Vec<(String, String)> = Vec::new();
        for (directory, name) in &units {
            let target_name = if number_units {
                let value = numbered(name, next_number);
                next_number += 1;
                value
            } else {
                name.to_owned()
            };
            names.push((directory.clone(), target_name));
        }

        for member in package.members {
            let unit = units.iter().find(|(directory, _)| {
                directory.is_empty() || super::starts_with(&member.path, directory)
            });
            if let Some((directory, _)) = unit {
                let target_name = names
                    .iter()
                    .find(|(candidate, _)| candidate == directory)
                    .map(|(_, name)| name.as_str())
                    .unwrap_or(package.id);
                let rest = if directory.is_empty() {
                    member.path.as_str()
                } else {
                    strip_prefix(&member.path, directory).unwrap_or(member.path.as_str())
                };
                files.push(place(
                    package,
                    member,
                    Root::Install,
                    super::join(&format!("Mods/{target_name}"), rest)?,
                ));
            } else if super::starts_with(&member.path, "Data") {
                files.push(place(package, member, Root::Install, member.path.clone()));
            } else {
                return Err(Refusal::InvalidPackage);
            }
        }
    }

    Ok(Plan {
        files,
        effects: Vec::new(),
        intent: (),
    })
}
