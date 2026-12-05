use marduk_core::targets::{RelativePath, RootRole};
use marduk_games::{
    ToolKind,
    behaviour::{DeployContext, DeployInputFile, PakHeaderInput, SocketMeta, lookup_behaviour},
    features::re_engine::{
        detect_non_rt_branch, ends_with_ascii,
        pak::{
            ENTRY_SIZE_V2, ENTRY_SIZE_V4, HASH_OFFSET_V2, HASH_OFFSET_V4, PAK_HEADER_SIZE,
            PAK_MAGIC, hash_filepath,
        },
        remap_rt_path,
        tex::{TEX_MAGIC, V10_HEADER_SIZE, V34_HEADER_SIZE},
    },
    titles::title,
};

fn rel(path: &str) -> RelativePath {
    RelativePath::parse(path).expect("valid relative fixture path")
}

fn rels(paths: &[&str]) -> Vec<RelativePath> {
    paths.iter().map(|path| rel(path)).collect()
}

fn socket_for(key: &str) -> SocketMeta<'static> {
    title(key)
        .unwrap_or_else(|_| panic!("unknown title {key}"))
        .socket_meta()
}

fn synthetic_v10_tex(extension: u32, mip_count: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&TEX_MAGIC.to_le_bytes());
    out.extend_from_slice(&extension.to_le_bytes());
    out.extend_from_slice(&64u16.to_le_bytes());
    out.extend_from_slice(&64u16.to_le_bytes());
    out.push(1);
    out.push(0);
    out.push(mip_count);
    out.push(1);
    out.extend_from_slice(&71u32.to_le_bytes());
    out.extend_from_slice(&(-1i32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(out.len(), V10_HEADER_SIZE);

    let mut offset = (V10_HEADER_SIZE + (mip_count as usize) * 16) as u64;
    for _ in 0..mip_count {
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&256u32.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        offset += payload.len() as u64;
    }
    out.extend_from_slice(payload);
    out
}

fn synthetic_pak_v4(entries: &[(u32, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&PAK_MAGIC.to_le_bytes());
    out.push(4);
    out.push(0);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(out.len(), PAK_HEADER_SIZE);

    for &(hl, hu) in entries {
        let mut entry = vec![0u8; ENTRY_SIZE_V4];
        entry[HASH_OFFSET_V4..HASH_OFFSET_V4 + 4].copy_from_slice(&hl.to_le_bytes());
        entry[HASH_OFFSET_V4 + 4..HASH_OFFSET_V4 + 8].copy_from_slice(&hu.to_le_bytes());
        out.extend_from_slice(&entry);
    }
    out
}

fn synthetic_pak_v2(entries: &[(u32, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&PAK_MAGIC.to_le_bytes());
    out.push(2);
    out.push(0);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(out.len(), PAK_HEADER_SIZE);

    for &(hl, hu) in entries {
        let mut entry = vec![0u8; ENTRY_SIZE_V2];
        entry[HASH_OFFSET_V2..HASH_OFFSET_V2 + 4].copy_from_slice(&hl.to_le_bytes());
        entry[HASH_OFFSET_V2 + 4..HASH_OFFSET_V2 + 8].copy_from_slice(&hu.to_le_bytes());
        out.extend_from_slice(&entry);
    }
    out
}

#[test]
fn capabilities_expose_dinput8_override_and_re_pak_restore_tool() {
    let re2 = title("resident_evil_2").unwrap();
    let wilds = title("monster_hunter_wilds").unwrap();
    let mut intern = |s: &str| Box::leak(s.to_owned().into_boxed_str()) as &'static str;

    let inv_caps = re2
        .behaviour()
        .capabilities(&re2.socket_meta(), &mut intern);
    assert_eq!(
        inv_caps.wine_dll_overrides,
        &[("dinput8", "native,builtin")]
    );
    assert_eq!(inv_caps.tools, &[ToolKind::RePakRestore]);

    let loose_caps = wilds
        .behaviour()
        .capabilities(&wilds.socket_meta(), &mut intern);
    assert_eq!(
        loose_caps.wine_dll_overrides,
        &[("dinput8", "native,builtin")]
    );
    assert!(loose_caps.tools.is_empty());
}

#[test]
fn invalidation_strips_wrappers_ignores_noise_and_routes_root_lua() {
    let plug = lookup_behaviour("re_engine_invalidation").unwrap();
    let socket = socket_for("resident_evil_2");

    let entries = rels(&[
        "CoolMod/natives/x64/a.tex.10",
        "CoolMod/reframework/autorun/helper.lua",
        "CoolMod/dinput8.dll",
        "CoolMod/modinfo.ini",
        "CoolMod/README.txt",
        "CoolMod/preview.PNG",
        "CoolMod/shot.jpg",
    ]);
    let outcome = plug.plan_import(&socket, &entries, None).unwrap();
    assert_eq!(outcome.ignored, vec![3, 4, 5, 6]);
    let targets: Vec<_> = outcome
        .files
        .iter()
        .map(|f| (f.source, f.target.as_str()))
        .collect();
    assert_eq!(
        targets,
        vec![
            (0, "natives/x64/a.tex.10"),
            (1, "reframework/autorun/helper.lua"),
            (2, "dinput8.dll"),
        ]
    );

    let root_lua = plug
        .plan_import(&socket, &rels(&["MyScript.LUA", "readme.txt"]), None)
        .unwrap();
    assert_eq!(root_lua.ignored, vec![1]);
    assert_eq!(root_lua.files.len(), 1);
    assert_eq!(
        root_lua.files[0].target.as_str(),
        "reframework/autorun/MyScript.lua"
    );
}

#[test]
fn loose_loading_strips_wrappers_routes_paks_lua_dinput8_and_mhrise_quests() {
    let plug = lookup_behaviour("re_engine_loose").unwrap();
    let wilds = socket_for("monster_hunter_wilds");

    let wrapped = plug
        .plan_import(
            &wilds,
            &rels(&[
                "CoolMod/pak_mods/m.pak",
                "CoolMod/notes.txt",
                "CoolMod/pic.jpg",
            ]),
            None,
        )
        .unwrap();
    assert_eq!(wrapped.ignored, vec![1, 2]);
    assert_eq!(wrapped.files.len(), 1);
    assert_eq!(wrapped.files[0].target.as_str(), "pak_mods/m.pak");

    let routed = plug
        .plan_import(
            &wilds,
            &rels(&[
                "nested/sub/mod.pak",
                "nested/sub/mod.patch_metadata.json",
                "nested/dinput8.dll",
                "nested/script.LUA",
                "reframework/autorun/sub/keep.lua",
                "modinfo.ini",
            ]),
            None,
        )
        .unwrap();
    assert_eq!(routed.ignored, vec![5]);
    let targets: Vec<_> = routed
        .files
        .iter()
        .map(|f| (f.source, f.target.as_str()))
        .collect();
    assert_eq!(
        targets,
        vec![
            (0, "pak_mods/mod.pak"),
            (1, "pak_mods/mod.patch_metadata.json"),
            (2, "dinput8.dll"),
            (3, "reframework/autorun/script.lua"),
            (4, "reframework/autorun/sub/keep.lua"),
        ]
    );

    let rise = socket_for("monster_hunter_rise");
    let rise_out = plug
        .plan_import(
            &rise,
            &rels(&[
                "quests/custom.json",
                "loose.json",
                "mod.patch_metadata.json",
                "reframework/data/settings.json",
            ]),
            None,
        )
        .unwrap();
    assert!(rise_out.ignored.is_empty());
    let rise_targets: Vec<_> = rise_out
        .files
        .iter()
        .map(|f| (f.source, f.target.as_str()))
        .collect();
    assert_eq!(
        rise_targets,
        vec![
            (0, "reframework/quests/custom.json"),
            (1, "reframework/quests/loose.json"),
            (2, "pak_mods/mod.patch_metadata.json"),
            (3, "reframework/data/settings.json"),
        ]
    );
}

#[test]
fn detect_non_rt_branch_parses_mounted_and_user_config_beta_key() {
    let non_rt_user = br#"
"AppState"
{
    "appid" "883710"
    "UserConfig"
    {
        "BetaKey" "dx11_non-rt"
    }
}
"#;
    assert!(detect_non_rt_branch(non_rt_user));

    let mounted_wins_over_user = br#"
"AppState"
{
    "MountedConfig"
    {
        "BetaKey" "public"
    }
    "UserConfig"
    {
        "BetaKey" "dx11_non-rt"
    }
}
"#;
    assert!(!detect_non_rt_branch(mounted_wins_over_user));

    let mounted_non_rt = br#"
"AppState"
{
    "MountedConfig"
    {
        "BetaKey" "dx11_non-rt"
    }
}
"#;
    assert!(detect_non_rt_branch(mounted_non_rt));

    let default_branch = br#"
"AppState"
{
    "appid" "883710"
    "UserConfig"
    {
        "language" "english"
    }
}
"#;
    assert!(!detect_non_rt_branch(default_branch));
}

#[test]
fn invalidation_plan_deploy_remaps_rt_converts_tex_and_emits_pak_patches() {
    let plug = lookup_behaviour("re_engine_invalidation").unwrap();
    let tex_src = rel("natives/x64/chara/body.tex.10");
    let mesh_src = rel("natives/x64/chara/body.mesh.1808312334");
    let dinput_src = rel("dinput8.dll");
    let tex_bytes = synthetic_v10_tex(10, 1, b"PIXELDATA");

    let stm_tex_hash = hash_filepath("natives/stm/chara/body.tex.34");
    let stm_mesh_hash = hash_filepath("natives/stm/chara/body.mesh.1808312334");
    let x64_tex_hash = hash_filepath("natives/x64/chara/body.tex.10");

    let pak_v2 = synthetic_pak_v2(&[stm_tex_hash, (1, 2)]);
    let pak_v4 = synthetic_pak_v4(&[stm_mesh_hash, x64_tex_hash]);
    let pak_v2_path = rel("re_chunk_000.pak");
    let pak_v4_path = rel("dlc/re_dlc_stm_001.pak");

    let placed = [
        DeployInputFile {
            source_package: "ModA",
            source_relative: &tex_src,
            target_path: &tex_src,
            bytes: Some(&tex_bytes),
            package_id: None,
        },
        DeployInputFile {
            source_package: "ModA",
            source_relative: &mesh_src,
            target_path: &mesh_src,
            bytes: None,
            package_id: None,
        },
        DeployInputFile {
            source_package: "ModB",
            source_relative: &dinput_src,
            target_path: &dinput_src,
            bytes: None,
            package_id: None,
        },
    ];
    let paks = [
        PakHeaderInput {
            path: &pak_v2_path,
            sha256: [0x11; 32],
            header_and_table: &pak_v2,
        },
        PakHeaderInput {
            path: &pak_v4_path,
            sha256: [0x22; 32],
            header_and_table: &pak_v4,
        },
    ];

    // RT branch (no BetaKey): x64 -> STM, .tex.10 -> .tex.34, Converted TEX + STM PAK patches
    let rt_ctx = DeployContext {
        socket: socket_for("resident_evil_2"),
        appmanifest_acf: Some(br#""AppState" { "appid" "883710" }"#),
        loadorder_txt: None,
        placed_files: &placed,
        pak_archives: &paks,
        target_is_linux: false,
        mod_library: None,
        mod_order: &[],
    };
    let rt_plan = plug.plan_deploy(&rt_ctx).unwrap();
    assert_eq!(
        rt_plan.route_overrides,
        vec![
            (
                rel("natives/x64/chara/body.tex.10"),
                RootRole::Data,
                rel("natives/STM/chara/body.tex.34"),
            ),
            (
                rel("natives/x64/chara/body.mesh.1808312334"),
                RootRole::Data,
                rel("natives/STM/chara/body.mesh.1808312334"),
            ),
            (rel("dinput8.dll"), RootRole::GameRoot, rel("dinput8.dll"),),
        ]
    );
    assert_eq!(rt_plan.transforms.len(), 1);
    assert_eq!(rt_plan.transforms[0].target_root, RootRole::Data);
    assert_eq!(
        rt_plan.transforms[0].target_path,
        rel("natives/STM/chara/body.tex.34")
    );
    assert_eq!(
        rt_plan.transforms[0].bytes.len(),
        V34_HEADER_SIZE + 16 + b"PIXELDATA".len()
    );
    assert_eq!(
        u32::from_le_bytes(rt_plan.transforms[0].bytes[4..8].try_into().unwrap()),
        34
    );

    assert_eq!(rt_plan.binary_patches.len(), 2);
    assert_eq!(rt_plan.binary_patches[0].path, pak_v2_path);
    assert_eq!(rt_plan.binary_patches[0].expected_sha256, [0x11; 32]);
    assert_eq!(rt_plan.binary_patches[0].reviewed_len, pak_v2.len());
    assert_eq!(
        rt_plan.binary_patches[0].offset,
        (PAK_HEADER_SIZE + HASH_OFFSET_V2) as u64
    );
    assert_eq!(rt_plan.binary_patches[0].replacement, vec![0; 8]);
    assert_eq!(rt_plan.binary_patches[1].path, pak_v4_path);
    assert_eq!(rt_plan.binary_patches[1].expected_sha256, [0x22; 32]);
    assert_eq!(
        rt_plan.binary_patches[1].offset,
        (PAK_HEADER_SIZE + HASH_OFFSET_V4) as u64
    );

    // Non-RT beta branch: skips x64->STM and .tex.10->.tex.34, patches x64 hash instead
    let non_rt_acf = br#""AppState" { "UserConfig" { "BetaKey" "dx11_non-rt" } }"#;
    let non_rt_ctx = DeployContext {
        appmanifest_acf: Some(non_rt_acf),
        ..rt_ctx
    };
    let non_rt_plan = plug.plan_deploy(&non_rt_ctx).unwrap();
    assert_eq!(
        non_rt_plan.route_overrides,
        vec![(rel("dinput8.dll"), RootRole::GameRoot, rel("dinput8.dll"))]
    );
    assert!(non_rt_plan.transforms.is_empty());
    assert_eq!(non_rt_plan.binary_patches.len(), 1);
    assert_eq!(non_rt_plan.binary_patches[0].path, pak_v4_path);
    assert_eq!(
        non_rt_plan.binary_patches[0].offset,
        (PAK_HEADER_SIZE + ENTRY_SIZE_V4 + HASH_OFFSET_V4) as u64
    );

    // Non-RT-remapped title (e.g. Village) never remaps x64 -> STM
    let village_ctx = DeployContext {
        socket: socket_for("resident_evil_village"),
        appmanifest_acf: None,
        loadorder_txt: None,
        placed_files: &placed,
        pak_archives: &paks,
        target_is_linux: false,
        mod_library: None,
        mod_order: &[],
    };
    let village_plan = plug.plan_deploy(&village_ctx).unwrap();
    assert!(village_plan.transforms.is_empty());
    assert_eq!(
        village_plan.route_overrides,
        vec![(rel("dinput8.dll"), RootRole::GameRoot, rel("dinput8.dll"))]
    );

    // Invalid/non-KPKA PAK warns cleanly without failing deploy
    let bad_pak_path = rel("re_chunk_bad.pak");
    let bad_paks = [PakHeaderInput {
        path: &bad_pak_path,
        sha256: [0x33; 32],
        header_and_table: b"not a pak",
    }];
    let warn_ctx = DeployContext {
        pak_archives: &bad_paks,
        ..rt_ctx
    };
    let warn_plan = plug.plan_deploy(&warn_ctx).unwrap();
    assert!(warn_plan.binary_patches.is_empty());
    assert_eq!(warn_plan.warnings.len(), 1);
}

#[test]
fn loose_plan_deploy_routes_dinput8_to_game_root_and_rejects_post_route_collisions() {
    use marduk_games::features::layout::LayoutError;

    let plug = lookup_behaviour("re_engine_loose").unwrap();
    let wilds = socket_for("monster_hunter_wilds");

    let dinput_src = rel("dinput8.dll");
    let pak_src = rel("pak_mods/mod.pak");
    let ctx = DeployContext {
        socket: wilds,
        appmanifest_acf: None,
        loadorder_txt: None,
        placed_files: &[
            DeployInputFile {
                source_package: "REFramework",
                source_relative: &dinput_src,
                target_path: &dinput_src,
                bytes: None,
                package_id: None,
            },
            DeployInputFile {
                source_package: "PakMod",
                source_relative: &pak_src,
                target_path: &pak_src,
                bytes: None,
                package_id: None,
            },
        ],
        pak_archives: &[],
        target_is_linux: false,
        mod_library: None,
        mod_order: &[],
    };
    let plan = plug.plan_deploy(&ctx).unwrap();
    assert_eq!(
        plan.route_overrides,
        vec![(rel("dinput8.dll"), RootRole::GameRoot, rel("dinput8.dll"))]
    );
    assert!(plan.binary_patches.is_empty());
    assert!(plan.transforms.is_empty());

    assert_eq!(
        plug.plan_import(&wilds, &rels(&["a/mod.pak", "b/MOD.pak"]), None),
        Err(LayoutError::InvalidPath)
    );
    assert_eq!(
        plug.plan_import(
            &wilds,
            &rels(&["Wrapper/natives/a.bin", "Wrapper/fomod/ModuleConfig.xml"]),
            None,
        ),
        Err(LayoutError::UnsupportedInstaller)
    );
}

#[test]
fn non_ascii_filenames_and_prefixes_crossing_byte_boundaries_do_not_panic() {
    // "説明.tx" is 9 bytes; ".txt" (4 bytes) probes byte offset 5 inside '明' (bytes 3..6).
    assert!(!ends_with_ascii("説明.tx", ".txt"));
    assert!(ends_with_ascii("説明.txt", ".txt"));
    assert!(!ends_with_ascii("ä.pn", ".png"));

    // "natives/x6/" is 11 bytes; "natives/x64/" (12 bytes) probes inside 2-byte 'ä' (bytes 11..13).
    assert_eq!(remap_rt_path("natives/x6/ä.mesh"), None);
    assert_eq!(
        remap_rt_path("natives/x6/ä.tex.10"),
        Some(("natives/x6/ä.tex.34".to_owned(), true))
    );
    assert_eq!(
        remap_rt_path("natives/x64/説明.tex.10"),
        Some(("natives/STM/説明.tex.34".to_owned(), true))
    );

    // Non-ASCII values in VDF appmanifest do not panic or misparse.
    let vdf_non_ascii = "\"AppState\"\n{\n  \"UserConfig\"\n  {\n    \"Note\" \"説明\"\n    \"BetaKey\" \"dx11_non-rt\"\n  }\n}\n";
    assert!(detect_non_rt_branch(vdf_non_ascii.as_bytes()));

    // Backslash escapes followed by multi-byte UTF-8 (including `\"` / `\\` + UTF-8 and `\é`) must not panic.
    let vdf_escaped_utf8 = "\"AppState\"\n{\n  \"UserConfig\"\n  {\n    \"Path\" \"C:\\\\説明\\\\\\\"日本語\\\"\\\\\\é\"\n    \"BetaKey\" \"dx11_non-rt\"\n  }\n}\n";
    assert!(detect_non_rt_branch(vdf_escaped_utf8.as_bytes()));
}
