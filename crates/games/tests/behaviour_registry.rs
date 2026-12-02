use marduk_games::behaviour::{SocketMeta, lookup_behaviour, registered_behaviour_tags};

#[test]
fn registry_exposes_all_phase1_and_family_plug_tags() {
    let tags = registered_behaviour_tags();
    for required in [
        "plain_files",
        "data_only",
        "bethesda_classic",
        "bethesda_modern",
        "openmw",
        "re_engine_invalidation",
        "re_engine_loose",
        "bepinex",
        "ue5",
        "oblivion_remastered",
        "marvel_rivals",
        "voices_of_the_void",
        "fromsoftware_me3",
        "fromsoftware_loose",
        "larian_bg3",
    ] {
        assert!(tags.contains(&required), "missing behaviour tag {required}");
        assert!(lookup_behaviour(required).is_some());
    }
    assert!(lookup_behaviour("unknown_plug").is_none());
}

#[test]
fn plain_files_plug_derives_capabilities_from_socket_exe_and_data() {
    let plug = lookup_behaviour("plain_files").unwrap();
    let socket = SocketMeta {
        id: "mhw",
        name: "Monster Hunter World",
        folder: "Monster Hunter World",
        exe: Some("MonsterHunterWorld.exe"),
        data: Some("nativePC"),
        steam: Some(582010),
    };
    let caps = plug.capabilities(&socket, &mut |s| Box::leak(s.to_owned().into_boxed_str()));
    assert_eq!(caps.default_data_root, "nativePC");
}
