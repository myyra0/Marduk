use super::{Context, Package, Plan, Refusal, Root, attribute, check, place, strip_prefix};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Loose,
    Override,
    Dazip,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Lane {
    AddIns,
    Offers,
}

impl Lane {
    fn dir(self) -> &'static str {
        match self {
            Lane::AddIns => "AddIns",
            Lane::Offers => "Offers",
        }
    }

    fn contents(self) -> &'static str {
        match self {
            Lane::AddIns => "Contents/AddIns",
            Lane::Offers => "Contents/Offers",
        }
    }

    fn registry(self) -> (&'static str, &'static str) {
        match self {
            Lane::AddIns => ("BioWare/Dragon Age/Settings/AddIns.xml", "AddInItem"),
            Lane::Offers => ("BioWare/Dragon Age/Settings/Offers.xml", "OfferItem"),
        }
    }
}

const ROOT: &str = "BioWare/Dragon Age";

fn edition(context: &Context<'_>) -> Result<(), Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(47810), "bin_ship/DAOrigins.exe") => Ok(()),
        _ => Err(Refusal::WrongVariant),
    }
}

fn manifest(text: &str) -> Option<(Lane, String)> {
    let lane = match attribute(text, "Type")? {
        "AddIn" => Lane::AddIns,
        "Offer" => Lane::Offers,
        _ => return None,
    };
    Some((lane, attribute(text, "UID")?.to_owned()))
}

fn merge_registry(mut original: String, lane: Lane, uids: &[String]) -> String {
    for uid in uids {
        let item = format!("<{} UID=\"{uid}\"/>", lane.registry().1);
        let close = match lane {
            Lane::AddIns => "</AddInsList>",
            Lane::Offers => "</OfferList>",
        };
        if let Some(position) = original.find(close) {
            original.insert_str(position, &item);
            continue;
        }
        let empty = match lane {
            Lane::AddIns => "<AddInsList/>",
            Lane::Offers => "<OfferList/>",
        };
        if let Some(position) = original.find(empty) {
            let open = match lane {
                Lane::AddIns => "<AddInsList>",
                Lane::Offers => "<OfferList>",
            };
            let replacement = format!("{open}{item}{close}");
            original.replace_range(position..position + empty.len(), &replacement);
            continue;
        }
        original.push_str(&item);
    }
    original
}

fn insert_before(original: &str, marker: &str, addition: &str) -> String {
    match original.find(marker) {
        Some(position) => {
            let mut out = String::with_capacity(original.len() + addition.len());
            out.push_str(&original[..position]);
            out.push_str(addition);
            out.push_str(&original[position..]);
            out
        }
        None => format!("{original}{addition}"),
    }
}

fn resources(fragment: &str) -> String {
    let mut out = String::new();
    let mut rest = fragment;
    while let Some(start) = rest.find("<resource") {
        let tail = &rest[start..];
        let Some(end) = tail.find("/>") else {
            break;
        };
        out.push_str(&tail[..end + 2]);
        rest = &tail[end + 2..];
    }
    out
}

pub fn plan(context: Context<'_>, low_to_high: &[(Format, Package<'_>)]) -> Result<Plan, Refusal> {
    check(&context)?;
    edition(&context)?;

    let mut files = Vec::new();
    let mut addins: Vec<String> = Vec::new();
    let mut offers: Vec<String> = Vec::new();
    let mut chargen = String::new();

    for (format, package) in low_to_high {
        if !package.enabled {
            continue;
        }
        match format {
            Format::Dazip => {
                let Some(manifest_member) = package
                    .members
                    .iter()
                    .find(|member| super::file_name(&member.path) == "Manifest.xml")
                else {
                    return Err(Refusal::InvalidPackage);
                };
                let Some(bytes) = manifest_member.metadata else {
                    return Err(Refusal::InvalidPackage);
                };
                let text = std::str::from_utf8(bytes).map_err(|_| Refusal::InvalidPackage)?;
                let Some((lane, uid)) = manifest(text) else {
                    return Err(Refusal::InvalidPackage);
                };
                for member in package.members {
                    let path = &member.path;
                    let rest = if super::file_name(path) == "Manifest.xml" {
                        "Manifest.xml"
                    } else if let Some(rest) = strip_prefix(path, lane.contents()) {
                        let mut parts = rest.splitn(2, '/');
                        let content_uid = parts.next().unwrap_or("");
                        if content_uid != uid {
                            return Err(Refusal::InvalidPackage);
                        }
                        parts.next().unwrap_or("")
                    } else {
                        return Err(Refusal::InvalidPackage);
                    };
                    files.push(place(
                        package,
                        member,
                        Root::Documents,
                        super::join(&format!("{ROOT}/{}/{uid}", lane.dir()), rest),
                    ));
                }
                match lane {
                    Lane::AddIns => addins.push(uid),
                    Lane::Offers => offers.push(uid),
                }
            }
            Format::Loose | Format::Override => {
                for member in package.members {
                    if super::file_name(&member.path) == "chargenmorphcfg.xml"
                        && super::starts_with(&member.path, "packages/core/override")
                    {
                        let bytes = member.metadata.unwrap_or(&[]);
                        let fragment =
                            std::str::from_utf8(bytes).map_err(|_| Refusal::InvalidPackage)?;
                        chargen.push_str(&resources(fragment));
                        continue;
                    }
                    let path = if super::starts_with(&member.path, "packages/core/override") {
                        super::join(ROOT, member.path.as_str())
                    } else {
                        super::join(
                            &format!("{ROOT}/packages/core/override"),
                            member.path.as_str(),
                        )
                    };
                    files.push(place(package, member, Root::Documents, path));
                }
            }
        }
    }

    let mut effects = Vec::new();
    for (lane, uids) in [(Lane::AddIns, &addins), (Lane::Offers, &offers)] {
        if uids.is_empty() {
            continue;
        }
        let (path, _) = lane.registry();
        let Some(row) = super::baseline(&context, Root::Documents, path) else {
            return Err(Refusal::MissingBaseline);
        };
        let Some(bytes) = row.bytes else {
            return Err(Refusal::MissingBaseline);
        };
        let text = String::from_utf8_lossy(bytes);
        let written = merge_registry(text.into_owned(), lane, uids);
        effects.push(super::effect(
            &context,
            Root::Documents,
            path,
            Some(bytes),
            written.into_bytes(),
        ));
    }

    if !chargen.is_empty() {
        const CFG: &str = "BioWare/Dragon Age/packages/core/override/chargenmorphcfg.xml";
        let Some(row) = super::baseline(&context, Root::Documents, CFG) else {
            return Err(Refusal::MissingBaseline);
        };
        let Some(bytes) = row.bytes else {
            return Err(Refusal::MissingBaseline);
        };
        let original = String::from_utf8_lossy(bytes).into_owned();
        let mut written = insert_before(&original, "</human_male>", &chargen);
        if written == original {
            written = insert_before(&original, "</morph_config>", &chargen);
        }
        effects.push(super::effect(
            &context,
            Root::Documents,
            CFG,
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
