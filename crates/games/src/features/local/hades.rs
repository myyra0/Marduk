use super::{
    Context, LoaderReview, Package, Plan, Refusal, RelativePath, Root, check, check_loader, place,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Importer,
    ReturnOfModding,
}

fn quoted<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let rest = line.trim_start().strip_prefix(keyword)?.trim_start();
    let start = rest.find('"')? + 1;
    let tail = &rest[start..];
    let end = tail.find('"')?;
    Some(&tail[..end])
}

fn import_path(target: &str, unit: &str, file: &str) -> String {
    let relative = target.strip_prefix("Content/").unwrap_or(target);
    let depth = relative
        .rsplit_once('/')
        .map_or(0, |(directory, _)| directory.split('/').count());
    let prefix = "../".repeat(depth);
    format!("{prefix}Mods/{unit}/{file}")
}

fn importer(
    package: &Package<'_>,
    files: &mut Vec<super::Placement>,
    pending: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Refusal> {
    let units = super::manifest_units(package, "modfile.txt");

    for member in package.members {
        let Some((directory, unit)) = units
            .iter()
            .filter(|(directory, _)| {
                directory.is_empty() || super::starts_with(&member.path, directory)
            })
            .max_by_key(|(directory, _)| directory.len())
        else {
            continue;
        };
        let rest = if directory.is_empty() {
            member.path.as_str()
        } else {
            super::strip_prefix(&member.path, directory).unwrap_or(member.path.as_str())
        };
        files.push(place(
            package,
            member,
            Root::Install,
            super::join(&format!("Content/Mods/{unit}"), rest)?,
        ));
    }

    for (directory, unit) in &units {
        let metadata = package
            .members
            .iter()
            .find(|member| {
                super::file_name(&member.path) == "modfile.txt"
                    && super::parent(&member.path).unwrap_or("") == directory
            })
            .and_then(|member| member.metadata);
        let Some(bytes) = metadata else {
            continue;
        };
        let text = super::text(bytes)?;
        let mut target: Option<&str> = None;
        for line in text.lines() {
            if line.trim_start().starts_with("To ") {
                target = quoted(line, "To");
            } else if line.trim_start().starts_with("Top Import ") {
                if let (Some(target), Some(file)) = (target, quoted(line, "Top Import")) {
                    let destination = format!("Content/{target}");
                    super::rel(&destination)?;
                    super::rel(file)?;
                    let relative = import_path(&destination, unit, file);
                    let import = format!("Import \"{relative}\"\n").into_bytes();
                    match pending.iter_mut().find(|(path, _)| path == &destination) {
                        Some((_, imports)) => imports.extend_from_slice(&import),
                        None => pending.push((destination, import)),
                    }
                }
            }
        }
    }

    Ok(())
}

fn return_of_modding(
    package: &Package<'_>,
    files: &mut Vec<super::Placement>,
) -> Result<(), Refusal> {
    for member in package.members {
        let path = &member.path;
        let Some((lane, rest)) = ["plugins", "plugins_data", "config"]
            .iter()
            .find_map(|lane| super::strip_prefix(path, lane).map(|rest| (*lane, rest)))
        else {
            if super::file_name(path) == "manifest.json" {
                continue;
            }
            return Err(Refusal::InvalidPackage);
        };
        files.push(place(
            package,
            member,
            Root::Install,
            super::join(&format!("Ship/ReturnOfModding/{lane}/{}", package.id), rest)?,
        ));
    }
    Ok(())
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[(Format, Package<'_>)],
    reviewed_loader: Option<&LoaderReview<RelativePath>>,
) -> Result<Plan, Refusal> {
    check(&context)?;

    let mut files = Vec::new();
    let mut effects = Vec::new();
    let mut pending: Vec<(String, Vec<u8>)> = Vec::new();
    let mut needs_loader = false;

    for (format, package) in low_to_high {
        if !package.enabled {
            continue;
        }
        match format {
            Format::Importer => {
                if !matches!(
                    (context.reviewed.app, context.reviewed.executable.as_str()),
                    (Some(1145360), "x64Vk/Hades.exe")
                        | (Some(1145360), "x64/Hades.exe")
                        | (Some(1145360), "x86/Hades.exe")
                ) {
                    return Err(Refusal::WrongVariant);
                }
                importer(package, &mut files, &mut pending)?;
            }
            Format::ReturnOfModding => {
                if !matches!(
                    (context.reviewed.app, context.reviewed.executable.as_str()),
                    (Some(1145350), "Ship/Hades2.exe")
                ) {
                    return Err(Refusal::WrongVariant);
                }
                needs_loader = true;
                return_of_modding(package, &mut files)?;
            }
        }
    }

    if needs_loader {
        let loader = reviewed_loader.ok_or(Refusal::MissingLoader)?;
        check_loader(loader, &context)?;
    }

    // Top imports to one destination compose low-to-high into a single effect
    // with one baseline, so the reversal restores the exact reviewed bytes.
    for (destination, imports) in pending {
        let Some(row) = super::baseline(&context, Root::Install, &destination) else {
            return Err(Refusal::MissingBaseline);
        };
        let Some(original) = row.bytes else {
            return Err(Refusal::MissingBaseline);
        };
        let mut written = imports;
        written.extend_from_slice(original);
        effects.push(super::effect(
            &context,
            Root::Install,
            &destination,
            Some(original),
            written,
        )?);
    }

    Ok(Plan {
        files,
        effects,
        intent: (),
    })
}
