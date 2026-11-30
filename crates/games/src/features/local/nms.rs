use super::{Context, Package, Plan, Refusal, Root, check, place};

const SETTINGS: &str = "Binaries/SETTINGS/GCMODSETTINGS.MXML";
const MODS: &str = "GAMEDATA/MODS";

fn edition(context: &Context<'_>) -> Result<(), Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(275850), "Binaries/NMS.exe") => Ok(()),
        _ => Err(Refusal::WrongVariant),
    }
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    disable_all: Option<bool>,
) -> Result<Plan, Refusal> {
    check(&context)?;
    edition(&context)?;

    let mut files = Vec::new();
    let mut mods: Vec<String> = Vec::new();

    for package in low_to_high.iter().filter(|package| package.enabled) {
        for member in package.members {
            let Some(rest) = super::strip_prefix(&member.path, MODS) else {
                return Err(Refusal::InvalidPackage);
            };
            let Some(name) = rest.split('/').next().filter(|name| !name.is_empty()) else {
                return Err(Refusal::InvalidPackage);
            };
            if !mods.iter().any(|existing| existing == name) {
                mods.push(name.to_owned());
            }
            files.push(place(package, member, Root::Install, member.path.clone()));
        }
    }

    let Some(row) = super::baseline(&context, Root::Install, SETTINGS) else {
        return Err(Refusal::MissingBaseline);
    };
    let Some(bytes) = row.bytes else {
        return Err(Refusal::MissingBaseline);
    };
    let original = super::text(bytes)?;

    let mut output = String::new();
    output.push('\u{feff}');
    let mut body = original
        .strip_prefix('\u{feff}')
        .unwrap_or(original)
        .to_owned();
    if let Some(value) = disable_all {
        let value = if value { "true" } else { "false" };
        if let Some(start) = body.find("<Property name=\"DisableAllMods\"") {
            if let Some(tail) = body[start..].find("/>") {
                let end = start + tail + 2;
                body.replace_range(
                    start..end,
                    &format!("<Property name=\"DisableAllMods\" value=\"{value}\"/>"),
                );
            }
        }
    }

    let mut data = String::from("<Property name=\"Data\">\r\n");
    for (priority, name) in mods.iter().rev().enumerate() {
        data.push_str(&format!(
            "<Property name=\"Name\" value=\"{}\"/>\r\n",
            name.to_ascii_uppercase()
        ));
        data.push_str(&format!(
            "<Property name=\"ModPriority\" value=\"{priority}\"/>\r\n"
        ));
    }
    data.push_str("</Property>");

    if let Some(position) = body.find("<Property name=\"Data\"/>") {
        body.replace_range(
            position..position + "<Property name=\"Data\"/>".len(),
            &data,
        );
    } else if let Some(position) = body.find("<Property name=\"Data\">") {
        let tail = &body[position..];
        if let Some(end) = tail.find("</Property>") {
            let stop = position + end + "</Property>".len();
            body.replace_range(position..stop, &data);
        }
    }

    output.push_str(&body);

    Ok(Plan {
        files,
        effects: vec![super::effect(
            &context,
            Root::Install,
            SETTINGS,
            Some(bytes),
            output.into_bytes(),
        )?],
        intent: (),
    })
}
