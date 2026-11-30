use super::{Context, Package, Plan, Refusal, RelativePath, Root, check, place};

#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    pub package: Package<'a>,
    pub version: [u32; 3],
}

pub type DirectoryInputs = Vec<(&'static str, RelativePath)>;

fn gate_variant(context: &Context<'_>) -> Result<(), Refusal> {
    if super::file_name(&context.reviewed.executable) == "VotV-Win64-Shipping.exe" {
        Ok(())
    } else {
        Err(Refusal::WrongVariant)
    }
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Entry<'_>],
    private_profile_dir: &RelativePath,
) -> Result<Plan<DirectoryInputs>, Refusal> {
    check(&context)?;
    gate_variant(&context)?;
    let profile = private_profile_dir.as_str();

    let mut files = Vec::new();
    let mut manifest = String::from("mods:\n");

    for entry in low_to_high {
        let package = &entry.package;
        manifest.push_str(&format!("  - name: {}\n", package.id));
        manifest.push_str(&format!(
            "    version: {}.{}.{}\n",
            entry.version[0], entry.version[1], entry.version[2]
        ));
        manifest.push_str(&format!("    enabled: {}\n", package.enabled));

        if !package.enabled {
            continue;
        }
        for member in package.members {
            let lane = super::components(&member.path)[0];
            let rest = super::strip_prefix(&member.path, lane).unwrap_or("");
            let target = match lane {
                "mod" | "pak" | "overlay" => {
                    super::join(&format!("{profile}/shimloader/{lane}/{}", package.id), rest)?
                }
                "cfg" => super::join(&format!("{profile}/shimloader/cfg"), rest)?,
                _ => return Err(Refusal::InvalidPackage),
            };
            files.push(place(package, member, Root::Private, target));
        }
    }

    let manifest_path = format!("{profile}/mods.yml");
    let Some(row) = super::baseline(&context, Root::Private, &manifest_path) else {
        return Err(Refusal::MissingBaseline);
    };
    let original = row.bytes;

    let intent: DirectoryInputs = vec![
        (
            "--mod-dir",
            super::join(&format!("{profile}/shimloader"), "mod")?,
        ),
        (
            "--pak-dir",
            super::join(&format!("{profile}/shimloader"), "pak")?,
        ),
        (
            "--cfg-dir",
            super::join(&format!("{profile}/shimloader"), "cfg")?,
        ),
        (
            "--overlay-dir",
            super::join(&format!("{profile}/shimloader"), "overlay")?,
        ),
    ];

    Ok(Plan {
        files,
        effects: vec![super::effect(
            &context,
            Root::Private,
            &manifest_path,
            original,
            manifest.into_bytes(),
        )?],
        intent,
    })
}
