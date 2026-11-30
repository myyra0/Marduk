use std::collections::HashSet;

use super::{Context, Package, Plan, Refusal, Root, check, element_text, place, strip_prefix};

const SETTINGS: &str = "Ludeon Studios/RimWorld by Ludeon Studios/Config/ModsConfig.xml";

fn edition(context: &Context<'_>) -> Result<(), Refusal> {
    if context.reviewed.app == Some(294100)
        && super::file_name(&context.reviewed.executable) == "RimWorldWin64.exe"
    {
        Ok(())
    } else {
        Err(Refusal::WrongVariant)
    }
}

fn entries(inner: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = inner;
    while let Some(start) = rest.find("<li>") {
        let tail = &rest[start + 4..];
        let Some(end) = tail.find("</li>") else {
            break;
        };
        out.push(tail[..end].to_owned());
        rest = &tail[end + 5..];
    }
    out
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    previously_managed_ids: &[&str],
) -> Result<Plan, Refusal> {
    check(&context)?;
    edition(&context)?;

    let mut files = Vec::new();
    let mut enabled_ids: Vec<String> = Vec::new();

    for package in low_to_high.iter().filter(|package| package.enabled) {
        let mut units: Vec<String> = Vec::new();
        for member in package.members {
            let path = &member.path;
            if path.as_str().ends_with("About/About.xml") {
                let about = super::parent(path).unwrap_or("");
                let unit = super::parent(&super::rel(about)).unwrap_or("").to_owned();
                if !units.contains(&unit) {
                    units.push(unit.clone());
                }
                let id = member
                    .metadata
                    .and_then(|bytes| std::str::from_utf8(bytes).ok())
                    .and_then(|text| element_text(text, "packageId"))
                    .map(|id| id.trim().to_owned())
                    .or_else(|| {
                        unit.rsplit('/')
                            .next()
                            .filter(|name| !name.is_empty())
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| package.id.to_owned());
                if !enabled_ids.iter().any(|existing| existing == &id) {
                    enabled_ids.push(id);
                }
            }
        }
        for member in package.members {
            let Some(unit) = units
                .iter()
                .filter(|unit| unit.is_empty() || super::starts_with(&member.path, unit))
                .max_by_key(|unit| unit.len())
            else {
                return Err(Refusal::InvalidPackage);
            };
            let rest = if unit.is_empty() {
                member.path.as_str()
            } else {
                strip_prefix(&member.path, unit).unwrap_or(member.path.as_str())
            };
            files.push(place(
                package,
                member,
                Root::Install,
                super::join("Mods", &format!("{unit}/{rest}")),
            ));
        }
    }

    let Some(row) = super::baseline(&context, Root::LocalLow, SETTINGS) else {
        return Err(Refusal::MissingBaseline);
    };
    let Some(bytes) = row.bytes else {
        return Err(Refusal::MissingBaseline);
    };
    let original = String::from_utf8_lossy(bytes).into_owned();
    let Some(open) = original.find("<activeMods>") else {
        return Err(Refusal::InvalidPackage);
    };
    let Some(close) = original.find("</activeMods>") else {
        return Err(Refusal::InvalidPackage);
    };
    let inner = &original[open + "<activeMods>".len()..close];
    let mut removal: HashSet<String> = enabled_ids
        .iter()
        .map(|id| id.to_ascii_lowercase())
        .collect();
    removal.extend(
        previously_managed_ids
            .iter()
            .map(|id| id.to_ascii_lowercase()),
    );

    let mut active: Vec<String> = entries(inner)
        .into_iter()
        .filter(|id| !removal.contains(&id.to_ascii_lowercase()))
        .collect();
    active.extend(enabled_ids);

    let rendered: String = active.iter().map(|id| format!("<li>{id}</li>")).collect();
    let written = format!(
        "{}{}{}",
        &original[..open + "<activeMods>".len()],
        rendered,
        &original[close..]
    );

    Ok(Plan {
        files,
        effects: vec![super::effect(
            &context,
            Root::LocalLow,
            SETTINGS,
            Some(bytes),
            written.into_bytes(),
        )],
        intent: (),
    })
}
