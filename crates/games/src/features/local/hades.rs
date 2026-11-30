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
    context: &Context<'_>,
    package: &Package<'_>,
    files: &mut Vec<super::Placement>,
    effects: &mut Vec<super::Effect>,
) -> Result<(), Refusal> {
    let mut units: Vec<(String, String, Option<&[u8]>)> = Vec::new();
    for member in package.members {
        if super::file_name(&member.path) != "modfile.txt" {
            continue;
        }
        let directory = super::parent(&member.path).unwrap_or("");
        let name = directory
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(package.id);
        units.push((directory.to_owned(), name.to_owned(), member.metadata));
    }

    for member in package.members {
        let Some((directory, unit, _)) = units
            .iter()
            .filter(|(directory, _, _)| {
                directory.is_empty() || super::starts_with(&member.path, directory)
            })
            .max_by_key(|(directory, _, _)| directory.len())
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
            super::join(&format!("Content/Mods/{unit}"), rest),
        ));
    }

    for (_, unit, metadata) in &units {
        let Some(bytes) = metadata else {
            continue;
        };
        let text = std::str::from_utf8(bytes).map_err(|_| Refusal::InvalidPackage)?;
        let mut target: Option<&str> = None;
        let mut imports: Vec<(String, String)> = Vec::new();
        for line in text.lines() {
            if line.trim_start().starts_with("To ") {
                target = quoted(line, "To");
            } else if line.trim_start().starts_with("Top Import ") {
                if let (Some(target), Some(file)) = (target, quoted(line, "Top Import")) {
                    let destination = format!("Content/{target}");
                    let relative = import_path(&destination, unit, file);
                    imports.push((destination, format!("Import \"{relative}\"\n")));
                }
            }
        }
        for (destination, import) in imports {
            let Some(row) = super::baseline(&context, Root::Install, &destination) else {
                return Err(Refusal::MissingBaseline);
            };
            let Some(original) = row.bytes else {
                return Err(Refusal::MissingBaseline);
            };
            let mut written = import.into_bytes();
            written.extend_from_slice(original);
            effects.push(super::effect(
                &context,
                Root::Install,
                &destination,
                Some(original),
                written,
            ));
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
            super::join(&format!("Ship/ReturnOfModding/{lane}/{}", package.id), rest),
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
                importer(&context, package, &mut files, &mut effects)?;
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

    Ok(Plan {
        files,
        effects,
        intent: (),
    })
}
