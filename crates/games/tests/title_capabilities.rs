use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use marduk_core::root_identity::{DataRoot, MarkerGroup, MarkerRoot};
use marduk_games::DEFAULT_GAME_KEY;
use marduk_games::saves::BUNDLED_SAVE_PATH_DATA;
use marduk_games::title::{
    ArchiveCapability, ConfigFormat, DeployCapability, GameTarget, InstallerKind, LaunchCapability,
    PluginCapability, SaveCapability, SettingsCapability, StoreSpec, ToolKind,
};
use marduk_games::titles::{MORROWIND_OPENMW_KEY, UnknownTitle, registered_titles, title};

const BUILT_IN_KEYS: &[&str] = &[
    "skyrim_se",
    "Abiotic_Factor",
    "BOTG",
    "BW2",
    "Blade_and_Sorcery",
    "Bloons_TD6",
    "Clair_Obscur__Expedition_33",
    "Crash_Bandicoot_4",
    "DragonSword__Awakening",
    "Dynasty_Warriors_3__Complete_Edition_Remastered",
    "F1_23",
    "FF_XII__The_Zodiac_Age",
    "Final_Fantasy_VII_Rebirth",
    "Final_Fantasy_VII_Remake_Intergrade",
    "Final_Fantasy__Resonance",
    "Gothic_1_Remake",
    "Green_Hell",
    "Grim_Dawn",
    "Grounded",
    "Grounded_2",
    "Halo__Campaign_Evolved",
    "Hogwarts_Legacy",
    "Hollow_Knight_Silksong",
    "ICARUS",
    "Infection_Free_Zone",
    "KOTOR",
    "Kingdom_Hearts_3",
    "Knights_of_the_Old_Republic_II",
    "Lethal_Company",
    "MechWarrior_5__Mercenaries",
    "Monster_Hunter_World",
    "My_Summer_Car",
    "NieR__Automata",
    "Pacific_Drive",
    "Palworld",
    "Payday_2",
    "Planet_Zoo",
    "Pseudoregalia",
    "Ready_or_Not",
    "RuneScape__Dragonwilds",
    "SW__Jedi_Fallen_Order",
    "Schedule_1",
    "Slime_Rancher",
    "Spyro_Reignited_Trilogy",
    "Stalker_2",
    "StarRupture",
    "Star_Wars__Outlaws",
    "Star_Wars__Zero_Company",
    "Stellar_Blade",
    "Subnautica",
    "Subnautica_2",
    "Subnautica_Below_Zero",
    "Supermarket_Simulator",
    "TCG_Card_Shop_Simulator",
    "Tainted_Grail_The_Fall_of_Avalon",
    "The_Blood_of_Dawnwalker",
    "The_First_Berserker_Khazan",
    "The_Last_Caretaker",
    "The_Witcher",
    "Ultrakill",
    "Valheim",
    "Voices_Of_The_Void",
    "Windrose",
    "X4__Foundations",
    "ac",
    "armored_core_6",
    "baldursgate3",
    "control",
    "daggerfall_unity",
    "dark_souls_2",
    "dark_souls_2_sotfs",
    "dark_souls_3",
    "dark_souls_remastered",
    "darkestdungeon",
    "darkmessiahofmightandmagic",
    "darksouls",
    "devil_may_cry_5",
    "dragonage2",
    "dragons_dogma_2",
    "dragonsdogma",
    "dungeonsiege1",
    "dungeonsiegeii",
    "dysonsphereprogram",
    "elden_ring",
    "enderal",
    "enderalse",
    "fallout3",
    "fallout3goty",
    "fallout4",
    "fallout4vr",
    "fallout76",
    "falloutnc",
    "falloutnv",
    "grandtheftautothetrilogy_gta3",
    "grandtheftautothetrilogy_sanandreas",
    "grandtheftautothetrilogy_vicecity",
    "graveyard_keeper_2",
    "inscryption",
    "kerbalspaceprogram",
    "marvel_rivals",
    "masterduel",
    "metalgearsolid2mc",
    "metalgearsolid3mc",
    "mirrorsedge",
    "monster_hunter_rise",
    "monster_hunter_wilds",
    "morrowind",
    "morrowind_openmw",
    "msfs2020",
    "nehrim",
    "nfshs",
    "nightreign",
    "nivalis_nights",
    "oblivion",
    "oblivion_remastered",
    "peak",
    "pragmata",
    "railworks",
    "repo",
    "resident_evil_2",
    "resident_evil_3",
    "resident_evil_4",
    "resident_evil_7",
    "resident_evil_requiem",
    "resident_evil_village",
    "riskofrain2",
    "sekiro",
    "skyrim",
    "skyrimvr",
    "stalkeranomaly",
    "starfield",
    "starsector",
    "starwarsempireatwar_base",
    "starwarsempireatwar_foc",
    "street_fighter_6",
    "tdu",
    "tdu2",
    "thebindingofisaacrebirth",
    "thps3",
    "thps4",
    "thug",
    "thug2",
    "tmuf",
    "ttw",
    "v_rising",
    "vampirebloodlines",
    "vc1",
    "witcher2",
    "xp11",
    "zeusandposeidon",
];

#[test]
fn registry_contains_each_builtin_once_and_rejects_unknown_keys() {
    let registered = registered_titles();
    let keys: Vec<_> = registered.iter().map(|title| title.key()).collect();
    assert_eq!(keys, BUILT_IN_KEYS);
    assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), keys.len());
    for registered_title in registered {
        assert!(std::ptr::eq(
            title(registered_title.key()).unwrap(),
            registered_title
        ));
    }
    for key in ["", "Skyrim_SE", "skyrim_vr", "Pragmata", "unknown"] {
        assert_eq!(title(key).unwrap_err(), UnknownTitle);
    }
}

#[test]
fn every_live_save_root_has_reviewed_data_for_its_exact_title() {
    let mut uncovered = Vec::new();
    for game in registered_titles() {
        let reviewed: Vec<_> = BUNDLED_SAVE_PATH_DATA
            .iter()
            .filter(|row| row.game_key == game.key())
            .map(|row| *row.root)
            .collect();
        let declared = match game.saves() {
            SaveCapability::Documents(roots) | SaveCapability::GameRelative(roots) => {
                roots.to_vec()
            }
            SaveCapability::None => Vec::new(),
        };
        let mismatch = match game.saves() {
            // Bundled rows resolve under Documents; an install-relative root
            // must not gain one.
            SaveCapability::Documents(_) => declared != reviewed,
            SaveCapability::GameRelative(_) | SaveCapability::None => !reviewed.is_empty(),
        };
        if mismatch {
            uncovered.push(game.key());
        }
    }
    assert!(
        uncovered.is_empty(),
        "save capability/data mismatch: {uncovered:?}"
    );
    for record in BUNDLED_SAVE_PATH_DATA {
        assert!(
            title(record.game_key).is_ok(),
            "unregistered save key {}",
            record.game_key
        );
    }
}

#[test]
fn skyrim_uses_files_in_root_play_plugins_txt_and_documents_saves() {
    let title = title(DEFAULT_GAME_KEY).unwrap();
    assert_eq!(title.key(), "skyrim_se");
    assert_eq!(title.display_name(), "Skyrim Special Edition");
    assert_eq!(
        title.stores(),
        &[StoreSpec::Steam(489830), StoreSpec::Manual]
    );
    assert_eq!(title.steam_app_id(), Some(489830));
    assert_eq!(title.layout().data, DataRoot::Child("Data"));
    assert_eq!(title.layout(), &marduk_games::skyrim_se::LAYOUT);
    assert_eq!(
        title.layout().markers,
        &[MarkerGroup {
            root: MarkerRoot::Install,
            any_of: &["SkyrimSELauncher.exe", "SkyrimSE.exe"],
        }]
    );
    assert_eq!(title.installation_target(), GameTarget::Windows);
    assert_eq!(title.deploy(), DeployCapability::Files);
    assert_eq!(title.launch(), LaunchCapability::InRoot("SkyrimSE.exe"));
    assert_eq!(
        title.plugins(),
        PluginCapability::PluginsTxt(marduk_games::BethesdaPlugin::new(
            marduk_games::features::bethesda::PluginText::Starred,
            marduk_games::features::bethesda::OrderSource::Text,
        ))
    );
    assert_eq!(
        title.settings(),
        SettingsCapability::Ini(&["Skyrim.ini", "SkyrimPrefs.ini", "SkyrimCustom.ini"])
    );
    assert_eq!(title.settings_directory(), "Skyrim Special Edition");
    let SaveCapability::Documents(roots) = title.saves() else {
        panic!("Skyrim saves belong under Documents");
    };
    assert_eq!(
        roots.iter().map(|root| root.relative).collect::<Vec<_>>(),
        [
            "My Games/Skyrim Special Edition/Saves",
            "My Games/Skyrim Special Edition GOG/Saves"
        ]
    );
    assert!(roots.iter().all(|root| root.extensions == ["ess", "skse"]));
    assert_eq!(title.archives(), ArchiveCapability::Bsa);
    assert_eq!(title.tools(), &[ToolKind::Skse64, ToolKind::XEdit]);
    assert_eq!(
        title.installers(),
        &[InstallerKind::Fomod, InstallerKind::Bain]
    );
}

#[test]
fn starfield_declares_managed_play_and_file_deploy_route() {
    let title = title("starfield").unwrap();
    assert_eq!(title.deploy(), DeployCapability::Files);
    assert_eq!(title.launch(), LaunchCapability::InRoot("Starfield.exe"));
}

#[test]
fn openmw_uses_config_and_external_play_not_file_deploy_or_managed_launch() {
    let title = title(MORROWIND_OPENMW_KEY).unwrap();
    assert_eq!(title.key(), "morrowind_openmw");
    assert_eq!(title.display_name(), "Morrowind (OpenMW)");
    assert_eq!(
        title.stores(),
        &[StoreSpec::Steam(22320), StoreSpec::Manual]
    );
    assert_eq!(title.steam_app_id(), Some(22320));
    assert_eq!(title.layout().data, DataRoot::Child("Data Files"));
    assert_eq!(title.layout(), &marduk_games::morrowind_openmw::LAYOUT);
    assert_eq!(
        title.layout().markers,
        &[MarkerGroup {
            root: MarkerRoot::Install,
            any_of: &["Morrowind.exe"],
        }]
    );
    assert_eq!(title.installation_target(), GameTarget::Windows);
    let DeployCapability::Config(config) = title.deploy() else {
        panic!("OpenMW must not enter file deployment");
    };
    let LaunchCapability::ExternalProgram(program) = title.launch() else {
        panic!("the Morrowind admission marker must not enter managed launch");
    };
    let PluginCapability::ContentList(content) = title.plugins() else {
        panic!("OpenMW plugins are config entries, not plugins.txt");
    };
    let SettingsCapability::ConfigFile(settings) = title.settings() else {
        panic!("OpenMW settings use its bound config, not INIs");
    };
    assert_eq!(config.format(), ConfigFormat::OpenMw);
    assert_eq!(config.file(), settings);
    assert_eq!(settings.filename(), "openmw.cfg");
    assert_eq!(title.settings_directory(), "OpenMW");
    assert_eq!(
        program.config_arguments(),
        ["--replace", "config", "--config"]
    );
    assert_eq!(content.content_key(), "content");
    assert_eq!(content.groundcover_key(), "groundcover");
    assert_eq!(title.saves(), SaveCapability::None);
    assert_eq!(title.archives(), ArchiveCapability::Bsa);
    assert!(title.tools().is_empty());
    assert_eq!(
        title.installers(),
        &[InstallerKind::Fomod, InstallerKind::Bain]
    );
}

/// Title keys may only be declared behind the built-in title registry.
///
/// Product code asks for a title by the key a client supplied; it never compares
/// that key to a built-in spelling. Fixtures under `app/src/transport/fixtures`
/// are wire examples for the client tests, not engine decisions, so they are
/// allowed to spell a key.
const GUARDED_ROOTS: &[&str] = &["crates/workspace/src", "app/src"];
const FIXTURE_EXCEPTION: &str = "app/src/transport/fixtures";

#[test]
fn builtin_title_keys_stay_behind_the_title_registry() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let quoted_keys: Vec<_> = registered_titles()
        .iter()
        .map(|title| format!("\"{}\"", title.key()))
        .collect();
    let mut offences = Vec::new();
    let mut scanned = 0usize;
    for root in GUARDED_ROOTS {
        let root = repo.join(root);
        let mut files = Vec::new();
        collect_files(&root, &mut files);
        for file in files {
            let relative = file.strip_prefix(&repo).unwrap_or(&file);
            let relative = relative.to_string_lossy().replace('\\', "/");
            if is_test_path(&relative) || relative.starts_with(FIXTURE_EXCEPTION) {
                continue;
            }
            let Ok(text) = fs::read_to_string(&file) else {
                continue;
            };
            scanned += 1;
            let text = if relative.ends_with(".rs") {
                strip_test_modules(&text)
            } else {
                text
            };
            for (number, line) in text.lines().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") || trimmed.starts_with('*') {
                    continue;
                }
                for key in &quoted_keys {
                    if line.contains(key) {
                        offences.push(format!("{relative}:{}: {key}", number + 1));
                    }
                }
            }
        }
    }
    assert!(scanned > 0, "the guard must inspect the guarded trees");
    assert!(
        offences.is_empty(),
        "built-in title keys escaped the title registry:\n{}",
        offences.join("\n")
    );
}

fn is_test_path(relative: &str) -> bool {
    relative.contains("/tests/")
        || relative.ends_with("_tests.rs")
        || relative.ends_with(".test.ts")
        || relative.ends_with(".test.tsx")
        || relative.ends_with(".spec.ts")
        || relative.ends_with(".spec.tsx")
}

fn collect_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, files);
        } else if matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("rs" | "ts" | "tsx" | "js" | "jsx" | "json")
        ) {
            files.push(path);
        }
    }
}

/// Drop `#[cfg(test)] mod ... { ... }` blocks so product text is judged alone.
fn strip_test_modules(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    let mut index = 0;
    let mut in_test = false;
    let mut depth = 0i32;
    while index < lines.len() {
        let line = lines[index];
        if in_test {
            depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            if depth <= 0 {
                in_test = false;
                depth = 0;
            }
            index += 1;
            continue;
        }
        if line.trim() == "#[cfg(test)]" {
            let mut next = index + 1;
            while next < lines.len() && lines[next].trim().is_empty() {
                next += 1;
            }
            if next < lines.len()
                && lines[next].trim_start().starts_with("mod ")
                && lines[next].contains('{')
            {
                in_test = true;
                depth = 0;
                index = next;
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
        index += 1;
    }
    out
}
