use super::{Context, Package, Plan, Refusal, Root, check, place};

fn edition(context: &Context<'_>) -> Result<(), Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(1174180), "RDR2.exe") => Ok(()),
        _ => Err(Refusal::WrongVariant),
    }
}

fn insert_into(text: &str, open: &str, close: &str, additions: &str) -> String {
    if additions.is_empty() {
        return text.to_owned();
    }
    let empty = format!("{open}{close}");
    if let Some(position) = text.find(&empty) {
        let mut out = String::with_capacity(text.len() + additions.len());
        out.push_str(&text[..position]);
        out.push_str(open);
        out.push_str(additions);
        out.push_str(close);
        out.push_str(&text[position + empty.len()..]);
        return out;
    }
    let self_closing = format!("{}/>", open.trim_end_matches('>'));
    if let Some(position) = text.find(&self_closing) {
        let mut out = String::with_capacity(text.len() + additions.len());
        out.push_str(&text[..position]);
        out.push_str(open);
        out.push_str(additions);
        out.push_str(close);
        out.push_str(&text[position + self_closing.len()..]);
        return out;
    }
    if let Some(position) = text.find(close) {
        let mut out = String::with_capacity(text.len() + additions.len());
        out.push_str(&text[..position]);
        out.push_str(additions);
        out.push_str(&text[position..]);
        return out;
    }
    text.to_owned()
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
                let folder = rest.split('/').next().unwrap_or(rest);
                if super::file_name(path) == "install.xml"
                    && !units.iter().any(|unit| unit == folder)
                {
                    units.push(folder.to_owned());
                }
            }
            files.push(place(package, member, Root::Install, path.clone()));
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
        let original = String::from_utf8_lossy(bytes).into_owned();
        let mut mods = String::new();
        let mut order = String::new();
        for unit in &units {
            mods.push_str(&format!("<Mod folder=\"{unit}\"/>"));
            order.push_str(&format!("<Mod>{unit}</Mod>"));
        }
        let written = insert_into(
            &insert_into(&original, "<Mods>", "</Mods>", &mods),
            "<LoadOrder>",
            "</LoadOrder>",
            &order,
        );
        effects.push(super::effect(
            &context,
            Root::Install,
            MANIFEST,
            Some(bytes),
            written.into_bytes(),
        ));
    }

    Ok(Plan {
        files,
        effects,
        intent: (),
    })
}
