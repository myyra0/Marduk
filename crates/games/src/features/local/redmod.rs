use std::collections::HashSet;

use super::{
    Context, LoaderReview, Package, Plan, Refusal, RelativePath, Root, check, check_loader, place,
    strip_prefix,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Intent {
    pub tool: RelativePath,
    pub deploy_ids: Vec<String>,
    pub launch_arg: &'static str,
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    manage_loose_archive_order: bool,
    reviewed_tool: Option<&LoaderReview<RelativePath>>,
) -> Result<Plan<Option<Intent>>, Refusal> {
    check(&context)?;

    let mut files = Vec::new();
    let mut red_units: Vec<String> = Vec::new();
    let mut archive_names: Vec<String> = Vec::new();

    for package in low_to_high.iter().filter(|package| package.enabled) {
        let mut redmod_folders: Vec<String> = Vec::new();
        for member in package.members {
            let path = &member.path;
            if let Some(rest) = strip_prefix(path, "mods") {
                let Some(folder) = rest.split('/').next().filter(|folder| !folder.is_empty())
                else {
                    return Err(Refusal::InvalidPackage);
                };
                if super::file_name(path) == "info.json"
                    && !redmod_folders.iter().any(|unit| unit == folder)
                {
                    redmod_folders.push(folder.to_owned());
                }
                files.push(place(
                    package,
                    member,
                    Root::Install,
                    super::join("mods", rest)?,
                ));
            } else if let Some(rest) = strip_prefix(path, "archive/pc/patch") {
                files.push(place(
                    package,
                    member,
                    Root::Install,
                    super::join("archive/pc/mod", rest)?,
                ));
                if super::file_name(path).ends_with(".archive") {
                    archive_names.push(super::file_name(path).to_owned());
                }
            } else if let Some(rest) = strip_prefix(path, "archive/pc/mod") {
                files.push(place(
                    package,
                    member,
                    Root::Install,
                    super::join("archive/pc/mod", rest)?,
                ));
                if super::file_name(path).ends_with(".archive") {
                    archive_names.push(super::file_name(path).to_owned());
                }
            } else {
                return Err(Refusal::ProtectedMember);
            }
        }
        red_units.extend(redmod_folders);
    }

    let mut effects = Vec::new();
    if manage_loose_archive_order {
        let Some(row) = super::baseline(&context, Root::Install, "archive/pc/mod/modlist.txt")
        else {
            return Err(Refusal::MissingBaseline);
        };
        if row.bytes.is_none() {
            let mut seen = HashSet::new();
            let mut rendered = String::new();
            for name in archive_names.iter().rev() {
                if seen.insert(name.clone()) {
                    rendered.push_str(name);
                    rendered.push('\n');
                }
            }
            effects.push(super::effect(
                &context,
                Root::Install,
                "archive/pc/mod/modlist.txt",
                None,
                rendered.into_bytes(),
            )?);
        }
    }

    let intent = if red_units.is_empty() {
        None
    } else {
        let tool = reviewed_tool.ok_or(Refusal::MissingLoader)?;
        check_loader(tool, &context)?;
        Some(Intent {
            tool: tool.selected.clone(),
            deploy_ids: red_units.iter().rev().cloned().collect(),
            launch_arg: "-modded",
        })
    };

    Ok(Plan {
        files,
        effects,
        intent,
    })
}
