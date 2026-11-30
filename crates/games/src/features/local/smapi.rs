use std::collections::HashSet;

use super::{
    Context, LoaderReview, Package, Plan, Refusal, RelativePath, Root, check, check_loader, place,
    strip_prefix,
};

const AT: &str = "PeacefulEnd.AlternativeTextures";

fn edition(context: &Context<'_>) -> Result<(), Refusal> {
    if context.reviewed.app == Some(413150)
        && super::file_name(&context.reviewed.executable) == "Stardew Valley.exe"
    {
        Ok(())
    } else {
        Err(Refusal::WrongVariant)
    }
}

fn alternative_textures(metadata: Option<&[u8]>) -> bool {
    let Some(bytes) = metadata else {
        return false;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return false;
    };
    value
        .get("ContentPackFor")
        .and_then(|pack| pack.get("UniqueID"))
        .and_then(|id| id.as_str())
        == Some(AT)
}

fn recase(path: &str) -> String {
    let mut parts: Vec<String> = path.split('/').map(str::to_owned).collect();
    if let Some(last) = parts.last_mut() {
        *last = last.to_ascii_lowercase();
    }
    let directories = parts.len().saturating_sub(1);
    for part in &mut parts[..directories] {
        if part.eq_ignore_ascii_case("textures") {
            *part = "Textures".to_owned();
        }
    }
    parts.join("/")
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    reviewed_loader: &LoaderReview<RelativePath>,
) -> Result<Plan, Refusal> {
    check(&context)?;
    edition(&context)?;
    check_loader(reviewed_loader, &context)?;

    let mut files = Vec::new();
    let mut claimed: HashSet<String> = HashSet::new();

    for package in low_to_high.iter().filter(|package| package.enabled) {
        let mut units: Vec<(String, String, bool)> = Vec::new();
        for (directory, name) in super::manifest_units(package, "manifest.json") {
            let at = package
                .members
                .iter()
                .find(|member| {
                    super::file_name(&member.path) == "manifest.json"
                        && super::parent(&member.path).unwrap_or("") == directory
                })
                .is_some_and(|member| alternative_textures(member.metadata));
            if !claimed.insert(name.to_ascii_lowercase()) {
                return Err(Refusal::Collision);
            }
            units.push((directory, name, at));
        }

        for member in package.members {
            let Some((directory, unit, at)) = units
                .iter()
                .filter(|(directory, _, _)| {
                    directory.is_empty() || super::starts_with(&member.path, directory)
                })
                .max_by_key(|(directory, _, _)| directory.len())
            else {
                return Err(Refusal::InvalidPackage);
            };
            let rest = if directory.is_empty() {
                member.path.as_str()
            } else {
                strip_prefix(&member.path, directory).unwrap_or(member.path.as_str())
            };
            let rest = if *at { recase(rest) } else { rest.to_owned() };
            files.push(place(
                package,
                member,
                Root::Install,
                super::join(&format!("Mods/{unit}"), &rest)?,
            ));
        }
    }

    Ok(Plan {
        files,
        effects: Vec::new(),
        intent: (),
    })
}
