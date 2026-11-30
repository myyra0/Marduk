use std::collections::HashSet;

use super::{Context, Package, Plan, Refusal, Root, check, place};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edition {
    Classic,
    NextGen,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Order {
    Preserve,
    Profile,
}

const SETTINGS: &str = "The Witcher 3/mods.settings";
const DX11: &str = "bin/config/r4game/user_config_matrix/pc/dx11filelist.txt";
const DX12: &str = "bin/config/r4game/user_config_matrix/pc/dx12filelist.txt";

fn gate_variant(context: &Context<'_>) -> Result<(), Refusal> {
    if matches!(context.reviewed.app, Some(292030) | Some(499450))
        && super::file_name(&context.reviewed.executable).eq_ignore_ascii_case("witcher3.exe")
    {
        Ok(())
    } else {
        Err(Refusal::WrongVariant)
    }
}

fn remove_sections(text: &str, managed: &HashSet<String>) -> String {
    let mut output = String::new();
    let mut removing = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let name = &trimmed[1..trimmed.len() - 1];
            removing = managed.contains(name);
        }
        if !removing {
            output.push_str(line);
        }
    }
    output
}

fn authored_priority(text: &str, name: &str) -> Option<u32> {
    let header = format!("[{name}]");
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with('[') && line.ends_with(']') {
            inside = line == header;
            continue;
        }
        if inside {
            if let Some(value) = line.strip_prefix("Priority=") {
                return value.trim().parse().ok();
            }
        }
    }
    None
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    edition: Edition,
    order: Order,
    _external_menu_xmls: &[&str],
) -> Result<Plan, Refusal> {
    check(&context)?;
    gate_variant(&context)?;

    let mut files = Vec::new();
    let mut mods: Vec<String> = Vec::new();
    let mut menus: Vec<String> = Vec::new();

    for package in low_to_high.iter().filter(|package| package.enabled) {
        for member in package.members {
            let path = &member.path;
            let stripped = super::strip_prefix(path, "wrapper").unwrap_or(path.as_str());
            if let Some(folder) = super::strip_prefix(&super::rel(stripped), "mods") {
                let name = folder.split('/').next().unwrap_or(folder);
                if !mods.iter().any(|existing| existing == name) {
                    mods.push(name.to_owned());
                }
                files.push(place(package, member, Root::Install, super::rel(stripped)));
            } else if super::starts_with(&super::rel(stripped), "dlc")
                || super::starts_with(
                    &super::rel(stripped),
                    "bin/config/r4game/user_config_matrix/pc",
                )
            {
                if super::starts_with(
                    &super::rel(stripped),
                    "bin/config/r4game/user_config_matrix/pc",
                ) && super::extension(&super::rel(stripped)).as_deref() == Some("xml")
                    && !menus
                        .iter()
                        .any(|name| name == super::file_name(&super::rel(stripped)))
                {
                    menus.push(super::file_name(&super::rel(stripped)).to_owned());
                }
                files.push(place(package, member, Root::Install, super::rel(stripped)));
            } else {
                return Err(Refusal::InvalidPackage);
            }
        }
    }

    let mut effects = Vec::new();

    if !mods.is_empty() {
        let Some(row) = super::baseline(&context, Root::Documents, SETTINGS) else {
            return Err(Refusal::MissingBaseline);
        };
        let original_bytes = row.bytes;
        let original = original_bytes
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_default();
        let newline = if original.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let managed: HashSet<String> = mods.iter().cloned().collect();
        let mut written = remove_sections(&original, &managed);

        let ordinary: Vec<&String> = mods
            .iter()
            .filter(|name| !name.starts_with("mod0000"))
            .collect();
        for name in &mods {
            let priority = if name.starts_with("mod0000") {
                0
            } else {
                match order {
                    Order::Profile => ordinary
                        .iter()
                        .position(|candidate| *candidate == name)
                        .map_or(ordinary.len() as u32 + 1, |index| {
                            (ordinary.len() - index) as u32
                        }),
                    Order::Preserve => authored_priority(&original, name).unwrap_or_else(|| {
                        ordinary
                            .iter()
                            .position(|candidate| *candidate == name)
                            .map_or(ordinary.len() as u32 + 1, |index| {
                                (ordinary.len() - index) as u32
                            })
                    }),
                }
            };
            written.push_str(&format!(
                "[{name}]{newline}Enabled=1{newline}Priority={priority}{newline}"
            ));
        }

        effects.push(super::effect(
            &context,
            Root::Documents,
            SETTINGS,
            original_bytes,
            written.into_bytes(),
        ));
    }

    if edition == Edition::NextGen && !menus.is_empty() {
        for list in [DX11, DX12] {
            let Some(row) = super::baseline(&context, Root::Install, list) else {
                return Err(Refusal::MissingBaseline);
            };
            let Some(bytes) = row.bytes else {
                return Err(Refusal::MissingBaseline);
            };
            let original = String::from_utf8_lossy(bytes).into_owned();
            let newline = if original.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            let mut written = original.clone();
            for menu in &menus {
                if !original.contains(&format!("{menu};")) {
                    written.push_str(&format!("{menu};{newline}"));
                }
            }
            if written != original {
                effects.push(super::effect(
                    &context,
                    Root::Install,
                    list,
                    Some(bytes),
                    written.into_bytes(),
                ));
            }
        }
    }

    Ok(Plan {
        files,
        effects,
        intent: (),
    })
}
