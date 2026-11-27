use std::collections::{BTreeMap, BTreeSet};

use super::super::extension;
use super::{super::LoadOrderEntry, InspectedPlugin, PluginSource};

/// A precedence rule from caller-selected local data.
#[derive(Debug, PartialEq, Eq)]
pub struct OrderRule {
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderError {
    MissingMaster { plugin: String, master: String },
    Cycle { plugins: Vec<String> },
    InvalidOrder,
}

/// The plugin identities an order is checked against. Implicit and mounted
/// entries load before every profile row and never become editable rows; a
/// same-name eligible mod record does not claim their identity.
struct Universe<'a> {
    implicit: BTreeSet<String>,
    mounted: BTreeSet<String>,
    eligible: BTreeMap<String, &'a InspectedPlugin>,
    ineligible: BTreeSet<String>,
}

impl<'a> Universe<'a> {
    fn new(plugins: &'a [InspectedPlugin], implicit: &[String]) -> Self {
        let implicit: BTreeSet<String> = implicit.iter().map(|name| key(name)).collect();
        let mut mounted = BTreeSet::new();
        let mut ineligible = BTreeSet::new();
        for plugin in plugins {
            match plugin.source {
                PluginSource::Vanilla | PluginSource::Dlc => {
                    mounted.insert(key(&plugin.name));
                }
                PluginSource::IneligibleMod(_) => {
                    ineligible.insert(key(&plugin.name));
                }
                PluginSource::EligibleMod(_) => {}
            }
        }
        let eligible = plugins
            .iter()
            .filter(|plugin| matches!(plugin.source, PluginSource::EligibleMod(_)))
            .map(|plugin| (key(&plugin.name), plugin))
            .filter(|(name, _)| !implicit.contains(name) && !mounted.contains(name))
            .collect();
        Self {
            implicit,
            mounted,
            eligible,
            ineligible,
        }
    }

    /// Whether the installation itself supplies this name.
    fn loaded(&self, name: &str) -> bool {
        self.implicit.contains(name) || self.mounted.contains(name)
    }

    /// Classify one master name for an enabled dependent.
    fn resolve(&self, master: &str) -> Master<'_> {
        let master = key(master);
        if self.loaded(&master) {
            Master::Loaded
        } else if let Some(plugin) = self.eligible.get(&master) {
            Master::Mod(plugin)
        } else {
            Master::Missing
        }
    }
}

enum Master<'a> {
    Loaded,
    Mod(&'a InspectedPlugin),
    Missing,
}

/// One eligible profile row taking part in sorting, with its canonical plugin
/// facts.
struct Row<'a> {
    key: String,
    name: String,
    enabled: bool,
    /// Position in the supplied sequence, used as the stable tie-break.
    index: usize,
    plugin: &'a InspectedPlugin,
}

impl Row<'_> {
    fn rank(&self) -> u8 {
        let extension = extension(&self.plugin.name);
        let facts = self.plugin.facts.as_ref();
        if extension == "esl" || facts.is_some_and(|facts| facts.esl) {
            1
        } else if extension == "esm" || facts.is_some_and(|facts| facts.master) {
            0
        } else {
            2
        }
    }
}

/// One place in the proposed sequence. Only `Candidate` rows join the sorting
/// graph; a `Fixed` row keeps its supplied place and state outside it.
enum Placement<'a> {
    Candidate(Row<'a>),
    Fixed(LoadOrderEntry),
}

/// Propose profile rows without publishing. `implicit` is from the reviewed
/// installation's settings, not another install's live plugin list. `plugins`
/// must be the caller's inventory order; new candidates take tie indices from
/// that order. The result is a new sequence; the caller's rows are never
/// mutated.
pub fn propose_order(
    current: &[LoadOrderEntry],
    plugins: &[InspectedPlugin],
    implicit: &[String],
    rules: &[OrderRule],
) -> Result<Vec<LoadOrderEntry>, OrderError> {
    let universe = Universe::new(plugins, implicit);
    let mut slots: Vec<Placement<'_>> = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, entry) in current.iter().enumerate() {
        let entry_key = key(&entry.name);
        if universe.loaded(&entry_key) {
            continue;
        }
        if !seen.insert(entry_key.clone()) {
            return Err(OrderError::InvalidOrder);
        }
        match universe.eligible.get(&entry_key) {
            Some(plugin) => slots.push(Placement::Candidate(Row {
                key: entry_key,
                name: plugin.name.clone(),
                enabled: entry.enabled,
                index,
                plugin: *plugin,
            })),
            // An ineligible mod's row survives outside the graph; a name with
            // no source record at all is never proposed.
            None if universe.ineligible.contains(&entry_key) => {
                slots.push(Placement::Fixed(entry.clone()));
            }
            None => {}
        }
    }

    // Newly available mod candidates join the proposed order enabled, matching
    // how an absent managed plugin is treated by plugin generation. Only an
    // eligible record claims a supplied index, so an ineligible same-name
    // record cannot seed the tie-break for an eligible row.
    let mut next_index = current.len();
    for plugin in plugins {
        if !matches!(plugin.source, PluginSource::EligibleMod(_)) {
            continue;
        }
        let plugin_key = key(&plugin.name);
        let Some(candidate) = universe.eligible.get(&plugin_key) else {
            continue;
        };
        if !seen.insert(plugin_key.clone()) {
            continue;
        }
        slots.push(Placement::Candidate(Row {
            key: plugin_key,
            name: candidate.name.clone(),
            enabled: true,
            index: next_index,
            plugin: *candidate,
        }));
        next_index += 1;
    }

    let candidates: Vec<&Row<'_>> = slots
        .iter()
        .filter_map(|slot| match slot {
            Placement::Candidate(row) => Some(row),
            Placement::Fixed(_) => None,
        })
        .collect();
    let mut edges = check_masters(&candidates, &universe)?;
    // Both endpoints must be candidates. A rule naming a fixed or absent row
    // could otherwise influence order through a row the graph does not own.
    // A rule spanning rank groups is clamped by the rank ordering instead, as
    // masters and light plugins load above regular plugins regardless of rules.
    let groups: BTreeMap<&str, u8> = candidates
        .iter()
        .map(|row| (row.key.as_str(), row.rank()))
        .collect();
    for rule in rules {
        let before = key(&rule.before);
        let after = key(&rule.after);
        if let (Some(&before_rank), Some(&after_rank)) =
            (groups.get(before.as_str()), groups.get(after.as_str()))
        {
            if before_rank == after_rank {
                edges.push((before, after));
            }
        }
    }
    if let Some(plugins) = find_cycle(&candidates, &edges) {
        return Err(OrderError::Cycle { plugins });
    }

    let ordered = topological(&candidates, &edges)?;
    let mut ordered = ordered.into_iter();
    let mut proposed = Vec::with_capacity(slots.len());
    for slot in &slots {
        match slot {
            Placement::Candidate(_) => {
                let row = ordered.next().ok_or(OrderError::InvalidOrder)?;
                proposed.push(LoadOrderEntry {
                    name: row.name.clone(),
                    enabled: row.enabled,
                });
            }
            Placement::Fixed(entry) => proposed.push(entry.clone()),
        }
    }
    Ok(proposed)
}

/// Check an order as supplied, before the separate checked settings Apply.
pub fn validate_order(
    order: &[LoadOrderEntry],
    plugins: &[InspectedPlugin],
    implicit: &[String],
) -> Result<(), OrderError> {
    let universe = Universe::new(plugins, implicit);
    let mut rows: Vec<Row<'_>> = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, entry) in order.iter().enumerate() {
        let entry_key = key(&entry.name);
        if universe.loaded(&entry_key) || !seen.insert(entry_key.clone()) {
            return Err(OrderError::InvalidOrder);
        }
        // Only an eligible row takes part in sorting; every entry above still
        // had to pass the identity checks.
        let Some(plugin) = universe.eligible.get(&entry_key) else {
            continue;
        };
        rows.push(Row {
            key: entry_key,
            name: entry.name.clone(),
            enabled: entry.enabled,
            index,
            plugin: *plugin,
        });
    }

    let candidates: Vec<&Row<'_>> = rows.iter().collect();
    let edges = check_masters(&candidates, &universe)?;
    if let Some(plugins) = find_cycle(&candidates, &edges) {
        return Err(OrderError::Cycle { plugins });
    }
    let position: BTreeMap<&str, usize> = rows
        .iter()
        .map(|row| (row.key.as_str(), row.index))
        .collect();
    for (master, dependent) in &edges {
        if position.get(master.as_str()) >= position.get(dependent.as_str()) {
            return Err(OrderError::InvalidOrder);
        }
    }
    Ok(())
}

/// Verify every enabled row's header masters are loaded and enabled, returning
/// the master -> dependent edges among editable rows.
fn check_masters<'a>(
    rows: &[&Row<'a>],
    universe: &Universe<'a>,
) -> Result<Vec<(String, String)>, OrderError> {
    let by_key: BTreeMap<&str, &Row<'a>> =
        rows.iter().map(|row| (row.key.as_str(), *row)).collect();
    let mut edges = Vec::new();
    for row in rows.iter().filter(|row| row.enabled) {
        let Some(facts) = row.plugin.facts.as_ref() else {
            continue;
        };
        for master in &facts.masters {
            match universe.resolve(master) {
                Master::Loaded => {}
                Master::Missing => {
                    return Err(OrderError::MissingMaster {
                        plugin: row.name.clone(),
                        master: master.clone(),
                    });
                }
                Master::Mod(master_plugin) => {
                    let master_key = key(&master_plugin.name);
                    let Some(master_row) = by_key.get(master_key.as_str()) else {
                        return Err(OrderError::MissingMaster {
                            plugin: row.name.clone(),
                            master: master.clone(),
                        });
                    };
                    if !master_row.enabled {
                        return Err(OrderError::MissingMaster {
                            plugin: row.name.clone(),
                            master: master.clone(),
                        });
                    }
                    edges.push((master_key, row.key.clone()));
                }
            }
        }
    }
    Ok(edges)
}

/// Every row that lies on a cycle, using canonical plugin names.
fn find_cycle(rows: &[&Row<'_>], edges: &[(String, String)]) -> Option<Vec<String>> {
    let mut adjacency: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (from, to) in edges {
        adjacency
            .entry(from.as_str())
            .or_default()
            .push(to.as_str());
    }
    let cyclic: Vec<String> = rows
        .iter()
        .filter(|row| reaches(&adjacency, &row.key, &row.key))
        .map(|row| row.name.clone())
        .collect();
    (!cyclic.is_empty()).then_some(cyclic)
}

/// Whether `start` can reach `target` by following at least one edge.
fn reaches(adjacency: &BTreeMap<&str, Vec<&str>>, start: &str, target: &str) -> bool {
    let mut stack: Vec<&str> = adjacency.get(start).cloned().unwrap_or_default();
    let mut visited = BTreeSet::new();
    while let Some(node) = stack.pop() {
        if node == target {
            return true;
        }
        if visited.insert(node) {
            if let Some(next) = adjacency.get(node) {
                stack.extend(next.iter().copied());
            }
        }
    }
    false
}

/// Stable sort: masters first (full masters before light ones), then regular
/// plugins. Ties keep the supplied sequence. Explicit edges apply within a rank
/// group; a cross-group edge is clamped by the rank ordering instead.
fn topological<'a>(
    rows: &[&'a Row<'a>],
    edges: &[(String, String)],
) -> Result<Vec<&'a Row<'a>>, OrderError> {
    let mut indegree: BTreeMap<&str, usize> =
        rows.iter().map(|row| (row.key.as_str(), 0)).collect();
    let mut adjacency: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (from, to) in edges {
        if !indegree.contains_key(from.as_str()) || !indegree.contains_key(to.as_str()) {
            continue;
        }
        *indegree.get_mut(to.as_str()).expect("checked above") += 1;
        adjacency
            .entry(from.as_str())
            .or_default()
            .push(to.as_str());
    }

    let mut ready: BTreeSet<(u8, usize, &str)> = rows
        .iter()
        .filter(|row| indegree[row.key.as_str()] == 0)
        .map(|row| (row.rank(), row.index, row.key.as_str()))
        .collect();
    let mut ordered = Vec::with_capacity(rows.len());
    while let Some(&entry) = ready.iter().next() {
        ready.remove(&entry);
        let node = entry.2;
        let row = rows
            .iter()
            .find(|row| row.key == node)
            .copied()
            .ok_or(OrderError::InvalidOrder)?;
        ordered.push(row);
        for next in adjacency.get(node).cloned().unwrap_or_default() {
            let remaining = indegree.get_mut(next).ok_or(OrderError::InvalidOrder)?;
            *remaining -= 1;
            if *remaining == 0 {
                let next_row = rows
                    .iter()
                    .find(|row| row.key == next)
                    .copied()
                    .ok_or(OrderError::InvalidOrder)?;
                ready.insert((next_row.rank(), next_row.index, next_row.key.as_str()));
            }
        }
    }
    if ordered.len() != rows.len() {
        return Err(OrderError::InvalidOrder);
    }
    Ok(ordered)
}

fn key(name: &str) -> String {
    name.to_ascii_lowercase()
}
