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
        let mut units: Vec<String> = Vec::new();
        for member in package.members {
            if super::file_name(&member.path) == "ModInfo.xml" {
                let directory = super::parent(&member.path).unwrap_or("").to_owned();
                if !units.contains(&directory) {
                    units.push(directory);
                }
            }
        }
        units.sort_by_key(|unit| std::cmp::Reverse(unit.len()));

        let mut names: Vec<(String, String)> = Vec::new();
        for unit in &units {
            let name = unit.rsplit('/').next().unwrap_or(unit);
            let name = if name.is_empty() { package.id } else { name };
            let target_name = if number_units {
                let value = numbered(name, next_number);
                next_number += 1;
                value
            } else {
                name.to_owned()
            };
            names.push((unit.clone(), target_name));
        }

        for member in package.members {
            let unit = units.iter().find(|unit| {
                super::starts_with(&member.path, unit) || member.path.as_str() == *unit
            });
            if let Some(unit) = unit {
                let target_name = names
                    .iter()
                    .find(|(candidate, _)| candidate == unit)
                    .map(|(_, name)| name.as_str())
                    .unwrap_or(package.id);
                let rest = if unit.is_empty() {
                    member.path.as_str()
                } else {
                    strip_prefix(&member.path, unit).unwrap_or(member.path.as_str())
                };
                files.push(place(
                    package,
                    member,
                    Root::Install,
                    super::join(&format!("Mods/{target_name}"), rest),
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
