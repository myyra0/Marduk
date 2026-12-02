//! P25: literal catalogue rows and exact executable admission, not runtime qualification.

use std::{collections::BTreeMap, fs, path::Path};

use marduk_core::root_identity::{DataRoot, MarkerRoot, RootError, UnsupportedReason};
use marduk_games::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec,
    titles::{TitleSource, title},
};
use marduk_platform::bind_installation;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The P25 batch, which now lives in the compiled catalogue beside the
/// earlier slices.
const P25_KEYS: &[&str] = &[
    "Abiotic_Factor",
    "Clair_Obscur__Expedition_33",
    "Crash_Bandicoot_4",
    "DragonSword__Awakening",
    "Dynasty_Warriors_3__Complete_Edition_Remastered",
    "Final_Fantasy_VII_Rebirth",
    "Final_Fantasy_VII_Remake_Intergrade",
    "Final_Fantasy__Resonance",
    "Gothic_1_Remake",
    "Grounded",
    "Grounded_2",
    "Halo__Campaign_Evolved",
    "Hogwarts_Legacy",
    "ICARUS",
    "Kingdom_Hearts_3",
    "Pacific_Drive",
    "Palworld",
    "Pseudoregalia",
    "Ready_or_Not",
    "RuneScape__Dragonwilds",
    "SW__Jedi_Fallen_Order",
    "Spyro_Reignited_Trilogy",
    "Stalker_2",
    "StarRupture",
    "Star_Wars__Zero_Company",
    "Stellar_Blade",
    "Subnautica_2",
    "The_Blood_of_Dawnwalker",
    "The_First_Berserker_Khazan",
    "The_Last_Caretaker",
    "Voices_Of_The_Void",
    "Windrose",
    "grandtheftautothetrilogy_gta3",
    "grandtheftautothetrilogy_sanandreas",
    "grandtheftautothetrilogy_vicecity",
    "marvel_rivals",
    "oblivion_remastered",
];

/// SHA-256 of each P25 catalogue document, lowercase hex.
const P25_SHA256: [(&str, &str); 37] = [
    (
        "Abiotic_Factor.json",
        "707d42ac9a37cb1158bfb753b90b17ad4e161c19619656705cc4c5e946c84b77",
    ),
    (
        "Clair_Obscur__Expedition_33.json",
        "463c1bea9297a9c8103001ec0c7ddf1d54e7030f4c005f8d76a9a037e03ccf83",
    ),
    (
        "Crash_Bandicoot_4.json",
        "5fcae1b4d91b01e700aaad645f79c05d5f9565a9cb4a0aeb24181db9ec6c0021",
    ),
    (
        "DragonSword__Awakening.json",
        "bbf03f8471726b2869b64e8216910a9731e423d1d8926c62ebdbaa65ffcc6d03",
    ),
    (
        "Dynasty_Warriors_3__Complete_Edition_Remastered.json",
        "259e69e09c7bb0c4690e8a6d859d27cfe60d602e116c8fca009fa7d071053392",
    ),
    (
        "Final_Fantasy_VII_Rebirth.json",
        "4d97d7f1b2e8ae18c5d3353d3eedf4369c1736cf15a9a0997e6f839b92d0136c",
    ),
    (
        "Final_Fantasy_VII_Remake_Intergrade.json",
        "59a5f57b247e19fc14aa8d826e073b283e1a1379787a651c5cae6cd93cf6e4f6",
    ),
    (
        "Final_Fantasy__Resonance.json",
        "511e844947f4f3d48a62150f85b21285428eb82cafe04b2b2b030fa19cf16b1b",
    ),
    (
        "Gothic_1_Remake.json",
        "ba8e7f07529da3d941e7def96d3455c2255ff62e683e816f025a416056da7628",
    ),
    (
        "Grounded.json",
        "ebd549ff671e585be0b8dce039b181fc18f8e9634dc6bcfe3ffb0998eb6de9db",
    ),
    (
        "Grounded_2.json",
        "33df5595458e686fc7f431208ee0bd5b5174a227c5de78177469843ca47d34bc",
    ),
    (
        "Halo__Campaign_Evolved.json",
        "00c43451056096143b44f1eb576464f6dfbc6d1eb8f1be3a69dd8bce0dd428d3",
    ),
    (
        "Hogwarts_Legacy.json",
        "4e50c0e09635b31f1c9bf28c24be4cec6e08f4ae6156454be3e03c8297c2ec53",
    ),
    (
        "ICARUS.json",
        "a38ea77edecd045b5c7d20699537a56dd2b232120909770e8fbb5298b2806c85",
    ),
    (
        "Kingdom_Hearts_3.json",
        "9dabcc4dee44bd4e74e713b1b5f76b90faa88ab4961be7d749b69e81647501b6",
    ),
    (
        "Pacific_Drive.json",
        "98f61395279a6400c8f4243d8d7130ba516a187d9db4d30e821ae207ab3960a9",
    ),
    (
        "Palworld.json",
        "7b4bc325c0d8bcfb194d116057b10fcd6070d654ea291c635b38030419134746",
    ),
    (
        "Pseudoregalia.json",
        "c2923ea6b86b184201f32c28cf31654f25ed6f7a61f50e287462a1a51fcd4410",
    ),
    (
        "Ready_or_Not.json",
        "fd02f726657545f2dd59afa22e836589ef26523a5c338b5eb578d89c87d482bf",
    ),
    (
        "RuneScape__Dragonwilds.json",
        "5467ca7c9b7f112bdb1a1d0e26372b22ecde75d7cc331281461016ef6f368932",
    ),
    (
        "SW__Jedi_Fallen_Order.json",
        "5a5c5134b41cec23bce8f796d9b2e291244d385a3da2db877e2c49692a87ce33",
    ),
    (
        "Spyro_Reignited_Trilogy.json",
        "aeb60132f8c8f757437d2635f8fb3a5427251a1721d941b6a2ab31d6be4a4b33",
    ),
    (
        "Stalker_2.json",
        "c21b2ea701cab08cff987343564cafd5033aa5a3029a77ddd7bc54e2a6552bf8",
    ),
    (
        "StarRupture.json",
        "185a988970c809752ea035d4b91f1e4446ff02a4e785ce8e6097094678b050bd",
    ),
    (
        "Star_Wars__Zero_Company.json",
        "80a8c822d28a91df6b5a95b6bee42711a9738e480c22a08053c9b6c8e178c0a2",
    ),
    (
        "Stellar_Blade.json",
        "125a7437952fd07bfd5a29a32408eeb22ce5db6a3633e1a6d22bccf123ff6af5",
    ),
    (
        "Subnautica_2.json",
        "11d210844e4a820ea925e33a56b4d33160a130e1d7ef51519d93095fa3daeaa3",
    ),
    (
        "The_Blood_of_Dawnwalker.json",
        "ee7ca0b7cf78386441964e78df7f8c31f65d116a48b4a03d364bc16cd4f34bc4",
    ),
    (
        "The_First_Berserker_Khazan.json",
        "27ffeb3b0c81090ca37f3272c8d8a9599513aaf84962ff46d7088e5836b172bb",
    ),
    (
        "The_Last_Caretaker.json",
        "5ba60fab36e18b82ec4ea3f5591ef4565f02e7d7f8b41cc31810905f2891b92a",
    ),
    (
        "Voices_Of_The_Void.json",
        "82e47b10bdbb987165387f2fa405554d3884dbf8b09749a97ecf4beff1718785",
    ),
    (
        "Windrose.json",
        "5763f593ce285b1a5175bca75902d78d481c3b3af399c6bca1e69e4531ea4895",
    ),
    (
        "grandtheftautothetrilogy_gta3.json",
        "2900dbdcbf96689393821e6de46a10647b3905276e975dd5ba75c124f55c62ef",
    ),
    (
        "grandtheftautothetrilogy_sanandreas.json",
        "347718a974bfa0aee61c2613ab82e7e9227463f6a56fc9da6d2ab84e6b4b18db",
    ),
    (
        "grandtheftautothetrilogy_vicecity.json",
        "0dda13d97452e45105b397cf05376a40d0b2a808d563f0f2d1d5efa34db03f1e",
    ),
    (
        "marvel_rivals.json",
        "9758b8520e9b73577fb613b7ee15abd478d1d172845f2ceb5a0090d17f36abcb",
    ),
    (
        "oblivion_remastered.json",
        "32c965c5917430021d1aaa0d61eef07ad1ae284397a23c0cf73f2bdd58870ea7",
    ),
];

const UE5_NO_LAUNCH: &[&str] = &[
    "Abiotic_Factor",
    "Clair_Obscur__Expedition_33",
    "DragonSword__Awakening",
    "Dynasty_Warriors_3__Complete_Edition_Remastered",
    "Final_Fantasy_VII_Rebirth",
    "Final_Fantasy_VII_Remake_Intergrade",
    "Final_Fantasy__Resonance",
    "Gothic_1_Remake",
    "Grounded",
    "Grounded_2",
    "Hogwarts_Legacy",
    "ICARUS",
    "Pacific_Drive",
    "Palworld",
    "Pseudoregalia",
    "RuneScape__Dragonwilds",
    "SW__Jedi_Fallen_Order",
    "Spyro_Reignited_Trilogy",
    "Stalker_2",
    "StarRupture",
    "Star_Wars__Zero_Company",
    "Stellar_Blade",
    "Subnautica_2",
    "The_First_Berserker_Khazan",
    "The_Last_Caretaker",
    "Windrose",
];

fn digest(path: &Path) -> String {
    let digest: [u8; 32] = Sha256::digest(fs::read(path).unwrap()).into();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn cases() -> BTreeMap<String, Value> {
    let mut cases = BTreeMap::new();
    for entry in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let row: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let id = row["id"].as_str().unwrap().to_owned();
        if !P25_KEYS.contains(&id.as_str()) {
            continue;
        }
        assert_eq!(path.file_stem().unwrap().to_str(), Some(id.as_str()));
        assert!(cases.insert(id, row).is_none());
    }
    assert_eq!(cases.len(), 37);
    cases
}

#[test]
fn p25_documents_and_descriptors_match_each_frozen_row() {
    let cases = cases();
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue");
    for (file, frozen) in P25_SHA256 {
        assert_eq!(digest(&directory.join(file)), frozen, "{file}: digest");
    }

    for (id, row) in &cases {
        let obj = row.as_object().unwrap();
        assert!(!obj.contains_key("deploy"), "{id}");
        assert!(!obj.contains_key("preset"), "{id}");
        assert!(!obj.contains_key("launch"), "{id}");

        let game = title(id).unwrap_or_else(|_| panic!("{id}: not registered"));
        let steam = row["steam"].as_u64().map(|app| u32::try_from(app).unwrap());
        let store = steam.map_or(StoreSpec::Manual, StoreSpec::Steam);
        let exe = row["exe"].as_str().unwrap();
        let data = row["data"].as_str().unwrap();
        let (deploy, launch) = match row["behaviour"].as_str().unwrap() {
            "ue5" => (
                DeployCapability::Files,
                if UE5_NO_LAUNCH.contains(&id.as_str()) {
                    None
                } else {
                    Some(exe)
                },
            ),
            "oblivion_remastered" | "marvel_rivals" | "voices_of_the_void" => {
                (DeployCapability::Files, Some(exe))
            }
            "data_only" => (DeployCapability::None, None),
            behaviour => panic!("{id}: unexpected behaviour {behaviour}"),
        };
        assert_eq!(game.source(), TitleSource::Builtin, "{id}: source");
        assert_eq!(
            game.display_name(),
            row["name"].as_str().unwrap(),
            "{id}: name"
        );
        assert_eq!(game.folder(), row["folder"].as_str(), "{id}: folder");
        assert_eq!(game.steam_identity(), steam, "{id}: Steam identity");
        assert_eq!(game.steam_app_id(), steam, "{id}: Steam admission");
        assert_eq!(game.stores(), &[store], "{id}: stores");
        assert_eq!(
            game.installation_target(),
            GameTarget::Windows,
            "{id}: target"
        );
        match game.layout().data {
            DataRoot::Install => assert_eq!(data, "install", "{id}: data root"),
            DataRoot::Child(path) => assert_eq!(path, data, "{id}: data root"),
            other => panic!("{id}: unexpected data root {other:?}"),
        }
        let [marker] = game.layout().markers else {
            panic!("{id}: expected a single executable marker")
        };
        assert_eq!(marker.root, MarkerRoot::Install, "{id}: marker root");
        assert_eq!(marker.any_of, &[exe], "{id}: install-relative executable");
        assert_eq!(game.deploy(), deploy, "{id}: Deploy");
        match game.launch() {
            LaunchCapability::InRoot(program) => assert_eq!(Some(program), launch, "{id}: Play"),
            LaunchCapability::None => assert_eq!(None, launch, "{id}: Play"),
            other => panic!("{id}: unexpected launch {other:?}"),
        }
        if id == "oblivion_remastered" {
            assert_eq!(
                game.plugins(),
                PluginCapability::PluginsTxt(marduk_games::BethesdaPlugin::new(
                    marduk_games::features::bethesda::PluginText::ActiveOnly,
                    marduk_games::features::bethesda::OrderSource::Text,
                )),
                "{id}: plugins"
            );
            assert_eq!(
                game.installers(),
                &[
                    marduk_games::InstallerKind::Fomod,
                    marduk_games::InstallerKind::Bain
                ],
                "{id}: installers"
            );
        } else {
            assert_eq!(game.plugins(), PluginCapability::None, "{id}: plugins");
            assert!(game.installers().is_empty(), "{id}: installers");
        }
        assert_eq!(game.settings(), SettingsCapability::None, "{id}: settings");
        assert_eq!(game.settings_directory(), "", "{id}: settings directory");
        assert_eq!(game.saves(), SaveCapability::None, "{id}: saves");
        assert_eq!(game.archives(), ArchiveCapability::None, "{id}: archives");
        assert!(game.tools().is_empty(), "{id}: tools");
    }
}

#[test]
fn unreal_layouts_require_the_declared_executable_in_the_outer_install() {
    let cases = cases();
    let missing: Vec<_> = cases.keys().filter(|id| title(id).is_err()).collect();
    assert!(missing.is_empty(), "missing P25 descriptors: {missing:?}");
    let fixture = tempfile::tempdir().unwrap();
    let refusal = Some(RootError::UnsupportedTarget(
        UnsupportedReason::Configuration,
    ));
    for (id, row) in &cases {
        let root = fixture.path().join(id);
        let exe = root.join(row["exe"].as_str().unwrap());
        let data = row["data"].as_str().unwrap();
        if data != "install" {
            fs::create_dir_all(root.join(data)).unwrap();
        }
        fs::create_dir_all(&exe).unwrap();
        fs::write(exe.parent().unwrap().join("UE4SS.dll"), []).unwrap();
        fs::write(root.join("OtherEdition.exe"), []).unwrap();
        if exe.parent().unwrap() != root {
            fs::write(root.join(exe.file_name().unwrap()), []).unwrap();
        }
        let layout = title(id).unwrap().layout();
        assert_eq!(bind_installation(&root, layout).err(), refusal, "{id}");
        fs::remove_dir(&exe).unwrap();
        assert_eq!(bind_installation(&root, layout).err(), refusal, "{id}");
        fs::write(&exe, []).unwrap();
        let binding = bind_installation(&root, layout)
            .unwrap_or_else(|error| panic!("{id}: exact layout refused: {error:?}"));
        let (installation, data_root) = binding.identities();
        assert_eq!(installation == data_root, data == "install", "{id}");
    }
}

fn rel_paths(items: &[&str]) -> Vec<marduk_core::targets::RelativePath> {
    items
        .iter()
        .map(|s| marduk_core::targets::RelativePath::parse(s).unwrap())
        .collect()
}

fn deploy_routes<'a>(
    plug: &dyn marduk_games::behaviour::GameBehaviour,
    socket: marduk_games::behaviour::SocketMeta<'a>,
    placed: &[marduk_games::behaviour::DeployInputFile<'a>],
) -> (
    Vec<(String, marduk_core::targets::RootRole, String)>,
    Vec<String>,
) {
    let plan = plug
        .plan_deploy(&marduk_games::behaviour::DeployContext {
            socket,
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();
    let routes = plan
        .route_overrides
        .into_iter()
        .map(|(orig, role, dest)| (orig.as_str().to_owned(), role, dest.as_str().to_owned()))
        .collect();
    (routes, plan.warnings)
}

#[test]
fn oblivion_remastered_plug_capabilities_import_and_deploy_routing() {
    use marduk_core::targets::RootRole;
    use marduk_games::InstallerKind;
    use marduk_games::behaviour::DeployInputFile;
    use marduk_games::features::bethesda::{OrderSource, PluginText};
    use marduk_games::features::layout::LayoutMapping;

    let game = title("oblivion_remastered").unwrap();
    assert_eq!(game.behaviour().tag(), "oblivion_remastered");
    assert_eq!(game.deploy(), DeployCapability::Files);
    assert_eq!(
        game.launch(),
        LaunchCapability::InRoot(
            "OblivionRemastered/Binaries/Win64/OblivionRemastered-Win64-Shipping.exe"
        )
    );
    assert_eq!(
        game.plugins(),
        PluginCapability::PluginsTxt(marduk_games::BethesdaPlugin::new(
            PluginText::ActiveOnly,
            OrderSource::Text,
        ))
    );
    assert_eq!(
        game.installers(),
        &[InstallerKind::Fomod, InstallerKind::Bain]
    );

    let mut intern = |s: &str| Box::leak(s.to_owned().into_boxed_str()) as &'static str;
    let socket = game.socket_meta();
    let caps = game.behaviour().capabilities(&socket, &mut intern);
    assert_eq!(
        caps.wine_dll_overrides,
        &[("dwmapi", "native,builtin"), ("winmm", "native,builtin")]
    );

    let entries = rel_paths(&[
        "OblivionRemastered/Content/Paks/Mod.pak",
        "OblivionRemastered/wingdk/skip.dll",
        "OblivionRemastered/src/main.cpp",
        "OblivionRemastered/True Oblivion.ini Merger/merge.exe",
        "OblivionRemastered/Altar.ini",
        "OblivionRemastered/notes.txt",
        "OblivionRemastered/install_guide.txt",
        "OblivionRemastered/preview.png",
        "OblivionRemastered/readme.html",
        "OblivionRemastered/enabled.txt",
        "OblivionRemastered/mods.txt",
    ]);
    let imported = game
        .behaviour()
        .plan_import(&socket, &entries, None)
        .unwrap();
    assert_eq!(imported.mapping, LayoutMapping::Data);
    assert_eq!(imported.ignored, vec![1, 2, 3, 4, 5, 6, 7, 8]);
    let kept: Vec<&str> = imported.files.iter().map(|f| f.target.as_str()).collect();
    assert_eq!(
        kept,
        vec!["Content/Paks/Mod.pak", "enabled.txt", "mods.txt"]
    );

    // Sibling txt inside a Lua mod folder is not treated as a loose root txt.
    let lua_entries = rel_paths(&["MyLuaMod/Scripts/main.lua", "MyLuaMod/notes.txt"]);
    let lua_imported = game
        .behaviour()
        .plan_import(&socket, &lua_entries, None)
        .unwrap();
    assert!(lua_imported.ignored.is_empty());

    let deploy_paths = rel_paths(&[
        "Mods/Mod.esp",
        "Master.esm",
        "bashtags/tag.txt",
        "sound/voice/line.wem",
        "Data/textures/armor.dds",
        "Data/meshes/armor.nif",
        "Movies/intro.bk2",
        "obse64_loader.exe",
        "obse64_1_511.dll",
        "OBSE/plugins/my.dll",
        "ue4ss/UE4SS.dll",
        "GameSettings/gs.ini",
        "MadConfigs/mc.ini",
        "SkipMessages/sm.ini",
        "Mod.pak",
        "Mod.utoc",
        "Mod.ucas",
        "LogicMods/Bp/bp.pak",
        "MyLuaMod/Scripts/main.lua",
        "MyLuaMod/config.ini",
        "MyLuaMod/enabled.txt",
        "mods.txt",
        "dwmapi.dll",
        "ue4ss-settings.ini",
    ]);
    let placed: Vec<DeployInputFile<'_>> = deploy_paths
        .iter()
        .map(|p| DeployInputFile::new("1", p, p, None))
        .collect();
    let (routes, warnings) = deploy_routes(game.behaviour(), socket, &placed);
    assert!(warnings.is_empty(), "{warnings:?}");

    let route_map: std::collections::BTreeMap<&str, (RootRole, &str)> = routes
        .iter()
        .map(|(orig, role, dest)| (orig.as_str(), (*role, dest.as_str())))
        .collect();
    for (orig, expected) in [
        ("Mods/Mod.esp", "Content/Dev/ObvData/Data/Mod.esp"),
        ("Master.esm", "Content/Dev/ObvData/Data/Master.esm"),
        (
            "bashtags/tag.txt",
            "Content/Dev/ObvData/Data/bashtags/tag.txt",
        ),
        (
            "sound/voice/line.wem",
            "Content/Dev/ObvData/Data/sound/voice/line.wem",
        ),
        (
            "Data/textures/armor.dds",
            "Content/Dev/ObvData/Data/textures/armor.dds",
        ),
        (
            "Data/meshes/armor.nif",
            "Content/Dev/ObvData/Data/meshes/armor.nif",
        ),
        ("Movies/intro.bk2", "Content/Movies/Modern/intro.bk2"),
        ("obse64_loader.exe", "Binaries/Win64/obse64_loader.exe"),
        ("obse64_1_511.dll", "Binaries/Win64/obse64_1_511.dll"),
        ("OBSE/plugins/my.dll", "Binaries/Win64/obse/plugins/my.dll"),
        ("ue4ss/UE4SS.dll", "Binaries/Win64/ue4ss/UE4SS.dll"),
        ("GameSettings/gs.ini", "Binaries/Win64/GameSettings/gs.ini"),
        ("MadConfigs/mc.ini", "Binaries/Win64/MadConfigs/mc.ini"),
        ("SkipMessages/sm.ini", "Binaries/Win64/SkipMessages/sm.ini"),
        ("Mod.pak", "Content/Paks/~mods/Mod.pak"),
        ("Mod.utoc", "Content/Paks/~mods/Mod.utoc"),
        ("Mod.ucas", "Content/Paks/~mods/Mod.ucas"),
        ("LogicMods/Bp/bp.pak", "Content/Paks/LogicMods/Bp/bp.pak"),
        (
            "MyLuaMod/Scripts/main.lua",
            "Binaries/Win64/ue4ss/Mods/MyLuaMod/Scripts/main.lua",
        ),
        (
            "MyLuaMod/config.ini",
            "Binaries/Win64/ue4ss/Mods/MyLuaMod/config.ini",
        ),
        (
            "MyLuaMod/enabled.txt",
            "Binaries/Win64/ue4ss/Mods/MyLuaMod/enabled.txt",
        ),
        ("mods.txt", "Binaries/Win64/ue4ss/Mods/mods.txt"),
        ("dwmapi.dll", "Binaries/Win64/dwmapi.dll"),
        (
            "ue4ss-settings.ini",
            "Binaries/Win64/ue4ss/ue4ss-settings.ini",
        ),
    ] {
        assert_eq!(
            route_map.get(orig).copied(),
            Some((RootRole::Data, expected)),
            "route for {orig}"
        );
    }

    // Plugins.txt from empty loadorder_txt emits routed .esm/.esl/.esp without '*' prefix.
    let plan_no_lo = game
        .behaviour()
        .plan_deploy(&marduk_games::behaviour::DeployContext {
            socket,
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: &placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();
    assert_eq!(plan_no_lo.file_writes.len(), 1);
    assert_eq!(plan_no_lo.file_writes[0].root, RootRole::Data);
    assert_eq!(
        plan_no_lo.file_writes[0].path.as_str(),
        "Content/Dev/ObvData/Data/Plugins.txt"
    );
    assert_eq!(
        String::from_utf8_lossy(&plan_no_lo.file_writes[0].bytes),
        "Master.esm\nMod.esp\n"
    );

    // Plugins.txt with loadorder_txt strips '*' from active lines, preserves vanilla, omits disabled.
    let lo_bytes = b"*Oblivion.esm\nDisabled.esp\n*Mod.esp\n";
    let plan_with_lo = game
        .behaviour()
        .plan_deploy(&marduk_games::behaviour::DeployContext {
            socket,
            appmanifest_acf: None,
            loadorder_txt: Some(lo_bytes),
            placed_files: &placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();
    assert_eq!(plan_with_lo.file_writes.len(), 1);
    assert_eq!(
        String::from_utf8_lossy(&plan_with_lo.file_writes[0].bytes),
        "Oblivion.esm\nMod.esp\nMaster.esm\n"
    );
}

#[test]
fn marvel_rivals_plug_capabilities_import_and_deploy_routing() {
    use marduk_core::targets::RootRole;
    use marduk_games::behaviour::DeployInputFile;
    use marduk_games::features::layout::LayoutMapping;

    let game = title("marvel_rivals").unwrap();
    assert_eq!(game.behaviour().tag(), "marvel_rivals");
    assert_eq!(game.deploy(), DeployCapability::Files);
    assert_eq!(
        game.launch(),
        LaunchCapability::InRoot("MarvelGame/Marvel/Binaries/Win64/Marvel-Win64-Shipping.exe")
    );

    let mut intern = |s: &str| Box::leak(s.to_owned().into_boxed_str()) as &'static str;
    let socket = game.socket_meta();
    let caps = game.behaviour().capabilities(&socket, &mut intern);
    assert_eq!(caps.wine_dll_overrides, &[("dsound", "native,builtin")]);

    let entries = rel_paths(&[
        "MarvelRivals/MarvelGame/Marvel/Content/Paks/hero.pak",
        "MarvelRivals/MarvelGame/Marvel/enabled.txt",
        "MarvelRivals/MarvelGame/Marvel/README.md",
    ]);
    let imported = game
        .behaviour()
        .plan_import(&socket, &entries, None)
        .unwrap();
    assert_eq!(imported.mapping, LayoutMapping::WrapperData);
    assert_eq!(imported.ignored, vec![2]);
    let kept: Vec<&str> = imported.files.iter().map(|f| f.target.as_str()).collect();
    assert_eq!(kept, vec!["Content/Paks/hero.pak", "enabled.txt"]);

    let deploy_paths = rel_paths(&[
        "Mods/MyLua/Scripts/main.lua",
        "MyLua/config.ini",
        "MyLua/data.json",
        "MyLua/enabled.txt",
        "dsound.dll",
        "helper.pdb",
        "plugins/MarvelRivalsUTOCSignatureBypass.asi",
        "LooseBypass.asi",
        "hero.pak",
        "hero.utoc",
        "hero.ucas",
        "Engine.ini",
        "Scalability.ini",
    ]);
    let placed: Vec<DeployInputFile<'_>> = deploy_paths
        .iter()
        .map(|p| DeployInputFile::new("1", p, p, None))
        .collect();
    let (routes, warnings) = deploy_routes(game.behaviour(), socket, &placed);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("Engine.ini")));
    assert!(warnings.iter().any(|w| w.contains("Scalability.ini")));

    let route_map: std::collections::BTreeMap<&str, (RootRole, &str)> = routes
        .iter()
        .map(|(orig, role, dest)| (orig.as_str(), (*role, dest.as_str())))
        .collect();
    for (orig, expected) in [
        (
            "Mods/MyLua/Scripts/main.lua",
            "Binaries/Win64/ue4ss/Mods/MyLua/Scripts/main.lua",
        ),
        (
            "MyLua/config.ini",
            "Binaries/Win64/ue4ss/Mods/MyLua/config.ini",
        ),
        (
            "MyLua/data.json",
            "Binaries/Win64/ue4ss/Mods/MyLua/data.json",
        ),
        (
            "MyLua/enabled.txt",
            "Binaries/Win64/ue4ss/Mods/MyLua/enabled.txt",
        ),
        ("dsound.dll", "Binaries/Win64/dsound.dll"),
        ("helper.pdb", "Binaries/Win64/helper.pdb"),
        (
            "plugins/MarvelRivalsUTOCSignatureBypass.asi",
            "Binaries/Win64/plugins/MarvelRivalsUTOCSignatureBypass.asi",
        ),
        ("LooseBypass.asi", "Binaries/Win64/plugins/LooseBypass.asi"),
        ("hero.pak", "Content/Paks/~mods/hero.pak"),
        ("hero.utoc", "Content/Paks/~mods/hero.utoc"),
        ("hero.ucas", "Content/Paks/~mods/hero.ucas"),
    ] {
        assert_eq!(
            route_map.get(orig).copied(),
            Some((RootRole::Data, expected)),
            "route for {orig}"
        );
    }
    assert!(!route_map.contains_key("Engine.ini"));
    assert!(!route_map.contains_key("Scalability.ini"));

    let full_plan = game
        .behaviour()
        .plan_deploy(&marduk_games::behaviour::DeployContext {
            socket,
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: &placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();
    let skipped: Vec<&str> = full_plan
        .skipped_targets
        .iter()
        .map(|p| p.as_str())
        .collect();
    assert_eq!(skipped, vec!["Engine.ini", "Scalability.ini"]);
}

#[test]
fn voices_of_the_void_plug_capabilities_import_deploy_and_launch_args() {
    use marduk_core::targets::RootRole;
    use marduk_games::behaviour::DeployInputFile;
    use marduk_games::features::layout::LayoutMapping;

    let game = title("Voices_Of_The_Void").unwrap();
    assert_eq!(game.behaviour().tag(), "voices_of_the_void");
    assert_eq!(game.deploy(), DeployCapability::Files);
    assert_eq!(
        game.launch(),
        LaunchCapability::InRoot("WindowsNoEditor/VotV/Binaries/Win64/VotV-Win64-Shipping.exe")
    );

    let mut intern = |s: &str| Box::leak(s.to_owned().into_boxed_str()) as &'static str;
    let socket = game.socket_meta();
    let caps = game.behaviour().capabilities(&socket, &mut intern);
    assert_eq!(caps.wine_dll_overrides, &[("dwmapi", "native,builtin")]);

    let args = game
        .behaviour()
        .launch_args(&socket, "/games/Voices of the Void");
    assert_eq!(
        args,
        vec![
            "--mod-dir",
            "/games/Voices of the Void/WindowsNoEditor/VotV/Marduk/shimloader/mod",
            "--pak-dir",
            "/games/Voices of the Void/WindowsNoEditor/VotV/Marduk/shimloader/pak",
            "--cfg-dir",
            "/games/Voices of the Void/WindowsNoEditor/VotV/Marduk/shimloader/cfg",
            "--overlay-dir",
            "/games/Voices of the Void/WindowsNoEditor/VotV/Marduk/shimloader/overlay",
        ]
    );

    let entries = rel_paths(&[
        "WindowsNoEditor/VotV/Content/Paks/a.pak",
        "WindowsNoEditor/VotV/manifest.json",
        "WindowsNoEditor/VotV/icon.png",
        "WindowsNoEditor/VotV/README.md",
        "WindowsNoEditor/VotV/LICENSE",
    ]);
    let imported = game
        .behaviour()
        .plan_import(&socket, &entries, None)
        .unwrap();
    assert_eq!(imported.mapping, LayoutMapping::Data);
    assert_eq!(imported.ignored, vec![1, 2, 3, 4]);
    assert_eq!(imported.files.len(), 1);
    assert_eq!(imported.files[0].target.as_str(), "Content/Paks/a.pak");

    // Manual & Thunderstore & shimloader & unsafe package_id deploy cases.
    let manual_paths = rel_paths(&[
        "MyPlugin.asi",
        "MyPlugin.ini",
        "ue4ss-settings.ini",
        "Mods/TestMod/scripts/main.lua",
        "OtherMod/scripts/main.lua",
        "OtherMod/config.cfg",
        "NativeMod/dlls/x.dll",
        "enabled.txt",
        "mods.txt",
        "LogicMods/Bp/bp.pak",
        "a.pak",
        "mod/manual.lua",
        "pak/manual.pak",
        "cfg/manual.cfg",
        "overlay/manual.uasset",
    ]);
    let ts_paths = rel_paths(&[
        "mod/Scripts/main.lua",
        "pak/cool.pak",
        "cfg/Author-VotVMod.cfg",
        "overlay/Asset.uasset",
        "Scripts/helper.lua",
        "Binaries/Win64/explicit.dll",
    ]);
    let shim_paths = rel_paths(&[
        "dwmapi.dll",
        "UE4SS/UE4SS.dll",
        "UE4SS/UE4SS-settings.ini",
        "UE4SS/Mods/Core/main.lua",
    ]);
    let bad_paths = rel_paths(&["mod/bad.lua"]);

    let mut placed: Vec<DeployInputFile<'_>> = manual_paths
        .iter()
        .map(|p| DeployInputFile::new("1", p, p, None))
        .collect();
    for p in &ts_paths {
        placed.push(DeployInputFile {
            package_id: Some("Author-VotVMod"),
            ..DeployInputFile::new("2", p, p, None)
        });
    }
    for p in &shim_paths {
        placed.push(DeployInputFile {
            package_id: Some("Thunderstore-unreal_shimloader"),
            ..DeployInputFile::new("3", p, p, None)
        });
    }
    for p in &bad_paths {
        placed.push(DeployInputFile {
            package_id: Some("../evil"),
            ..DeployInputFile::new("4", p, p, None)
        });
    }

    let (routes, warnings) = deploy_routes(game.behaviour(), socket, &placed);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("../evil"), "{warnings:?}");

    let route_check = |orig: &str, expected: &str| {
        assert!(
            routes
                .iter()
                .any(|(o, role, d)| o == orig && *role == RootRole::Data && d == expected),
            "missing route {orig} -> {expected} in {routes:?}"
        );
    };

    for (orig, expected) in [
        ("MyPlugin.asi", "Binaries/Win64/MyPlugin.asi"),
        ("MyPlugin.ini", "Binaries/Win64/MyPlugin.ini"),
        ("ue4ss-settings.ini", "Binaries/Win64/ue4ss-settings.ini"),
        (
            "Mods/TestMod/scripts/main.lua",
            "Binaries/Win64/Mods/TestMod/scripts/main.lua",
        ),
        (
            "OtherMod/scripts/main.lua",
            "Binaries/Win64/Mods/OtherMod/scripts/main.lua",
        ),
        (
            "OtherMod/config.cfg",
            "Binaries/Win64/Mods/OtherMod/config.cfg",
        ),
        (
            "NativeMod/dlls/x.dll",
            "Binaries/Win64/Mods/NativeMod/dlls/x.dll",
        ),
        ("enabled.txt", "Binaries/Win64/Mods/enabled.txt"),
        ("mods.txt", "Binaries/Win64/Mods/mods.txt"),
        ("LogicMods/Bp/bp.pak", "Content/Paks/LogicMods/Bp/bp.pak"),
        ("a.pak", "Content/Paks/~mods/a.pak"),
        ("mod/manual.lua", "Marduk/shimloader/mod/manual.lua"),
        ("pak/manual.pak", "Marduk/shimloader/pak/manual.pak"),
        ("cfg/manual.cfg", "Marduk/shimloader/cfg/manual.cfg"),
        (
            "overlay/manual.uasset",
            "Marduk/shimloader/overlay/manual.uasset",
        ),
    ] {
        route_check(orig, expected);
    }

    for (orig, expected) in [
        (
            "mod/Scripts/main.lua",
            "Marduk/shimloader/mod/Author-VotVMod/Scripts/main.lua",
        ),
        (
            "pak/cool.pak",
            "Marduk/shimloader/pak/Author-VotVMod/cool.pak",
        ),
        (
            "cfg/Author-VotVMod.cfg",
            "Marduk/shimloader/cfg/Author-VotVMod.cfg",
        ),
        (
            "overlay/Asset.uasset",
            "Marduk/shimloader/overlay/Author-VotVMod/Asset.uasset",
        ),
        (
            "Scripts/helper.lua",
            "Marduk/shimloader/mod/Author-VotVMod/Scripts/helper.lua",
        ),
    ] {
        route_check(orig, expected);
    }
    assert!(
        routes
            .iter()
            .all(|(o, _, d)| !(o == "Binaries/Win64/explicit.dll" && d.contains("shimloader"))),
        "explicit Binaries/ layout must stay out of shimloader: {routes:?}"
    );

    for (orig, expected) in [
        ("dwmapi.dll", "Binaries/Win64/dwmapi.dll"),
        ("UE4SS/UE4SS.dll", "Binaries/Win64/UE4SS.dll"),
        (
            "UE4SS/UE4SS-settings.ini",
            "Binaries/Win64/ue4ss-settings.ini",
        ),
        (
            "UE4SS/Mods/Core/main.lua",
            "Marduk/shimloader/mod/Core/main.lua",
        ),
    ] {
        route_check(orig, expected);
    }

    // Unsafe package_id fell back to un-namespaced shimloader path, never traversal.
    route_check("mod/bad.lua", "Marduk/shimloader/mod/bad.lua");
}
