use std::collections::HashSet;

use super::{Context, Package, Plan, Refusal, RelativePath, Root, check, place};

const MODS: &str = "Jagged Alliance 3/Mods";

fn edition(context: &Context<'_>) -> Result<(), Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(1084160), "JA3.exe") => Ok(()),
        _ => Err(Refusal::WrongVariant),
    }
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    stock_packs: &[RelativePath],
) -> Result<Plan, Refusal> {
    check(&context)?;
    edition(&context)?;

    let mut files = Vec::new();

    for package in low_to_high.iter().filter(|package| package.enabled) {
        let mut units = HashSet::new();
        for member in package.members {
            if super::file_name(&member.path) == "ModContent.hpk" {
                units.insert(super::components(&member.path)[0].to_owned());
            }
        }

        for member in package.members {
            let folder = super::components(&member.path)[0];
            if units.contains(folder) {
                let rest = super::strip_prefix(&member.path, folder).unwrap_or("");
                files.push(place(
                    package,
                    member,
                    Root::Roaming,
                    super::join(&format!("{MODS}/{folder}"), rest)?,
                ));
                continue;
            }
            if super::extension(&member.path).as_deref() != Some("hpk") {
                return Err(Refusal::InvalidPackage);
            }
            let name = super::file_name(&member.path);
            let matches: Vec<&RelativePath> = stock_packs
                .iter()
                .filter(|stock| super::file_name(stock) == name)
                .collect();
            match matches.as_slice() {
                [stock] => files.push(place(package, member, Root::Install, (*stock).clone())),
                [] => return Err(Refusal::InvalidPackage),
                _ => return Err(Refusal::Collision),
            }
        }
    }

    Ok(Plan {
        files,
        effects: Vec::new(),
        intent: (),
    })
}
