use std::collections::{HashMap, HashSet};

use super::{Context, Package, Plan, Refusal, Root, check, place};

fn edition(context: &Context<'_>) -> Result<(), Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(1361210), "binaries/Darktide.exe") => Ok(()),
        _ => Err(Refusal::WrongVariant),
    }
}

fn protected(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.eq_ignore_ascii_case("dtkit-patch.exe")
        || name.eq_ignore_ascii_case("toggle_darktide_mods.bat")
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[Package<'_>],
    dependencies: &[(&str, &str)],
) -> Result<Plan, Refusal> {
    check(&context)?;
    edition(&context)?;

    if low_to_high.iter().any(|package| {
        package
            .members
            .iter()
            .any(|member| protected(member.path.as_str()))
    }) {
        return Err(Refusal::ProtectedMember);
    }

    let mut files = Vec::new();
    let mut units: Vec<String> = Vec::new();
    let mut seen = HashSet::new();

    for package in low_to_high.iter().filter(|package| package.enabled) {
        let mut package_units: Vec<String> = Vec::new();
        for member in package.members {
            let path = &member.path;
            let folder = super::components(path)[0];
            if super::file_name(path).ends_with(".mod")
                && !package_units.iter().any(|unit| unit == folder)
            {
                package_units.push(folder.to_owned());
            }
            files.push(place(
                package,
                member,
                Root::Install,
                super::join("mods", path.as_str())?,
            ));
        }
        for unit in package_units {
            if seen.insert(unit.clone()) {
                units.push(unit);
            }
        }
    }

    let framework = |id: &str| id.eq_ignore_ascii_case("base") || id.eq_ignore_ascii_case("dmf");
    let active: Vec<String> = units
        .iter()
        .filter(|unit| !framework(unit))
        .cloned()
        .collect();

    let mut graph: HashMap<&str, Vec<&str>> = HashMap::new();
    for (dependent, dependency) in dependencies {
        graph.entry(dependent).or_default().push(dependency);
    }

    let mut ordered: Vec<String> = Vec::new();
    let mut visiting = HashSet::new();
    let mut done = HashSet::new();
    fn visit<'a>(
        unit: &'a str,
        active: &[String],
        graph: &HashMap<&'a str, Vec<&'a str>>,
        visiting: &mut HashSet<String>,
        done: &mut HashSet<String>,
        ordered: &mut Vec<String>,
    ) -> Result<(), Refusal> {
        if done.contains(unit) {
            return Ok(());
        }
        if !visiting.insert(unit.to_owned()) {
            return Err(Refusal::InvalidPackage);
        }
        if let Some(deps) = graph.get(unit) {
            for dependency in deps {
                if active.iter().any(|candidate| candidate == dependency) {
                    visit(dependency, active, graph, visiting, done, ordered)?;
                }
            }
        }
        visiting.remove(unit);
        if done.insert(unit.to_owned()) {
            ordered.push(unit.to_owned());
        }
        Ok(())
    }

    for unit in &active {
        visit(
            unit,
            &active,
            &graph,
            &mut visiting,
            &mut done,
            &mut ordered,
        )?;
    }

    let Some(row) = super::baseline(&context, Root::Install, "mods/mod_load_order.txt") else {
        return Err(Refusal::MissingBaseline);
    };
    let mut written = String::new();
    for unit in &ordered {
        written.push_str(unit);
        written.push('\n');
    }

    Ok(Plan {
        files,
        effects: vec![super::effect(
            &context,
            Root::Install,
            "mods/mod_load_order.txt",
            row.bytes,
            written.into_bytes(),
        )?],
        intent: (),
    })
}
