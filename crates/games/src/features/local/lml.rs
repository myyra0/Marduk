use super::{Context, Package, Plan, Refusal, RelativePath, Root, check, place};

/// Root loader files reviewed for the LML bootstrap lane. Everything else
/// outside `lml/**`, `stream/**` or `replace/**` is refused.
const COMPANIONS: &[&str] = &[
    "dinput8.dll",
    "ScriptHookRDR2.dll",
    "ScriptHookRDRNetAPI.dll",
    "ModManager.Core.dll",
    "ModManager.NativeInterop.dll",
    "NLog.dll",
    "lml.ini",
    "vfs.asi",
    "version.dll",
];

fn edition(context: &Context<'_>) -> Result<(), Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(1174180), "RDR2.exe") => Ok(()),
        _ => Err(Refusal::WrongVariant),
    }
}

fn companion(path: &RelativePath) -> bool {
    let spelling = path.as_str();
    !spelling.contains('/')
        && COMPANIONS
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(spelling))
}

fn target(path: &RelativePath) -> Result<RelativePath, Refusal> {
    if super::starts_with(path, "lml") {
        Ok(path.clone())
    } else if super::starts_with(path, "stream") || super::starts_with(path, "replace") {
        super::join("lml", path.as_str())
    } else if companion(path) {
        Ok(path.clone())
    } else {
        Err(Refusal::InvalidPackage)
    }
}

fn remove_managed(text: &str, units: &[String]) -> String {
    let mut out = text.to_owned();
    for unit in units {
        out = out.replace(&format!("<Mod folder=\"{unit}\"/>"), "");
        out = out.replace(&format!("<Mod>{unit}</Mod>"), "");
    }
    out
}

fn insert_into(text: &str, open: &str, close: &str, additions: &str) -> Option<String> {
    if additions.is_empty() {
        return Some(text.to_owned());
    }
    let empty = format!("{open}{close}");
    if let Some(position) = text.find(&empty) {
        let mut out = String::with_capacity(text.len() + additions.len());
        out.push_str(&text[..position]);
        out.push_str(open);
        out.push_str(additions);
        out.push_str(close);
        out.push_str(&text[position + empty.len()..]);
        return Some(out);
    }
    let self_closing = format!("{}/>", open.trim_end_matches('>'));
    if let Some(position) = text.find(&self_closing) {
        let mut out = String::with_capacity(text.len() + additions.len());
        out.push_str(&text[..position]);
        out.push_str(open);
        out.push_str(additions);
        out.push_str(close);
        out.push_str(&text[position + self_closing.len()..]);
        return Some(out);
    }
    text.find(close).map(|position| {
        let mut out = String::with_capacity(text.len() + additions.len());
        out.push_str(&text[..position]);
        out.push_str(additions);
        out.push_str(&text[position..]);
        out
    })
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    manage_order: bool,
) -> Result<Plan, Refusal> {
    check(&context)?;
    edition(&context)?;

    let mut files = Vec::new();
    let mut units: Vec<String> = Vec::new();

    for package in low_to_high.iter().filter(|package| package.enabled) {
        for member in package.members {
            let path = &member.path;
            if let Some(rest) = super::strip_prefix(path, "lml") {
                let folder = rest.split('/').next().filter(|folder| !folder.is_empty());
                if let (Some(folder), true) = (folder, super::file_name(path) == "install.xml") {
                    if !units.iter().any(|unit| unit == folder) {
                        units.push(folder.to_owned());
                    }
                }
            }
            files.push(place(package, member, Root::Install, target(path)?));
        }
    }

    let mut effects = Vec::new();
    if manage_order {
        const MANIFEST: &str = "lml/mods.xml";
        let Some(row) = super::baseline(&context, Root::Install, MANIFEST) else {
            return Err(Refusal::MissingBaseline);
        };
        let Some(bytes) = row.bytes else {
            return Err(Refusal::MissingBaseline);
        };
        let original = remove_managed(super::text(bytes)?, &units);
        let mut mods = String::new();
        let mut order = String::new();
        for unit in &units {
            mods.push_str(&format!("<Mod folder=\"{unit}\"/>"));
            order.push_str(&format!("<Mod>{unit}</Mod>"));
        }
        let with_mods =
            insert_into(&original, "<Mods>", "</Mods>", &mods).ok_or(Refusal::InvalidPackage)?;
        let written = insert_into(&with_mods, "<LoadOrder>", "</LoadOrder>", &order)
            .ok_or(Refusal::InvalidPackage)?;
        effects.push(super::effect(
            &context,
            Root::Install,
            MANIFEST,
            Some(bytes),
            written.into_bytes(),
        )?);
    }

    Ok(Plan {
        files,
        effects,
        intent: (),
    })
}
