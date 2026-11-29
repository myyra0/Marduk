use std::collections::BTreeSet;

use marduk_games::title::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec, ToolKind,
};
use marduk_games::titles::{UnknownTitle, registered_titles, title};
use marduk_games::{definition, registered_definitions};

#[test]
fn registry_contains_each_builtin_once_and_rejects_unknown_keys() {
    let registered = registered_titles();
    let keys: Vec<_> = registered.iter().map(|title| title.key()).collect();
    assert_eq!(keys, ["skyrim_se", "morrowind_openmw"]);
    assert_eq!(keys.iter().collect::<BTreeSet<_>>().len(), keys.len());
    for registered_title in registered {
        assert!(std::ptr::eq(
            title(registered_title.key()).unwrap(),
            registered_title
        ));
    }
    for key in ["", "Skyrim_SE", "skyrim_vr", "unknown"] {
        assert_eq!(title(key).unwrap_err(), UnknownTitle);
    }
}

#[test]
fn skyrim_uses_files_in_root_play_plugins_txt_and_documents_saves() {
    let title = title("skyrim_se").unwrap();
    assert_eq!(title.display_name(), "Skyrim Special Edition");
    assert_eq!(
        title.stores(),
        &[StoreSpec::Steam(489830), StoreSpec::Manual]
    );
    assert_eq!(title.steam_app_id(), Some(489830));
    assert_eq!(title.layout().data, "Data");
    assert_eq!(
        title.layout().markers,
        &["SkyrimSELauncher.exe", "SkyrimSE.exe"]
    );
    assert_eq!(title.installation_target(), GameTarget::Windows);
    assert_eq!(title.deploy(), DeployCapability::Files);
    assert_eq!(title.launch(), LaunchCapability::InRoot("SkyrimSE.exe"));
    assert_eq!(title.plugins(), PluginCapability::PluginsTxt);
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
}

#[test]
fn openmw_uses_config_and_external_play_not_file_deploy_or_managed_launch() {
    let title = title("morrowind_openmw").unwrap();
    assert_eq!(title.display_name(), "Morrowind (OpenMW)");
    assert_eq!(
        title.stores(),
        &[StoreSpec::Steam(22320), StoreSpec::Manual]
    );
    assert_eq!(title.steam_app_id(), Some(22320));
    assert_eq!(title.layout().data, "Data Files");
    assert_eq!(title.layout().markers, &["Morrowind.exe"]);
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
    assert_eq!(config.file(), settings);
    assert_eq!(settings.filename(), "openmw.cfg");
    assert_eq!(
        program.config_directory_args(),
        ["--replace", "config", "--config"]
    );
    assert_eq!(content.content_key(), "content");
    assert_eq!(content.groundcover_key(), "groundcover");
    assert_eq!(title.saves(), SaveCapability::None);
    assert_eq!(title.archives(), ArchiveCapability::Bsa);
    assert!(title.tools().is_empty());
}

#[test]
fn compatibility_table_keeps_existing_routes_and_uses_registered_titles() {
    let definitions = registered_definitions();
    assert_eq!(definitions.len(), registered_titles().len());
    for (legacy, title) in definitions.iter().zip(registered_titles()) {
        assert_eq!(legacy.key, title.key());
        assert_eq!(legacy.layout.data, title.layout().data);
        assert_eq!(legacy.layout.markers, title.layout().markers);
        assert_eq!(legacy.steam_app_id, title.steam_app_id().unwrap());
        assert!(std::ptr::eq(definition(title.key()).unwrap(), legacy));
    }
    let skyrim = definition("skyrim_se").unwrap();
    assert!(!skyrim.config_only);
    assert_eq!(skyrim.executable, Some("SkyrimSE.exe"));
    assert_eq!(skyrim.plugin_file, "plugins.txt");
    let openmw = definition("morrowind_openmw").unwrap();
    assert!(openmw.config_only);
    assert_eq!(openmw.executable, None);
    assert_eq!(openmw.settings_directory, "OpenMW");
    assert_eq!(openmw.plugin_file, "");
    assert!(definition("unknown").is_none());
}
