//! Pure RE Engine family policy: wrapper stripping, routing, Steam branch detection,
//! TEX v10->v34 conversion, PAK v2/v4 invalidation planning, and bundle parsing.

pub mod bundle;
pub mod pak;
pub mod tex;

use std::collections::HashSet;

use marduk_core::targets::{RelativePath, RootRole, portable_name_conflict};

use crate::behaviour::{
    BehaviourBlocker, BehaviourDeployPlan, BinaryPatch, DeployContext, ImportOutcome, SocketMeta,
    TransformedPayload,
};
use crate::features::layout::{LayoutError, LayoutMapping, MappedFile};

struct RootSuffix {
    suffix: &'static str,
    directory: &'static str,
    lowercase: bool,
}

impl RootSuffix {
    fn target_name(&self, basename: &str) -> Option<String> {
        let split = basename.len().checked_sub(self.suffix.len())?;
        let tail = basename.get(split..)?;
        if !tail.eq_ignore_ascii_case(self.suffix) {
            return None;
        }
        let name = if self.lowercase {
            format!("{}{}", &basename[..split], self.suffix.to_ascii_lowercase())
        } else {
            basename.to_owned()
        };
        Some(format!("{}/{}", self.directory, name))
    }
}

const LUA_RULE: RootSuffix = RootSuffix {
    suffix: ".lua",
    directory: "reframework/autorun",
    lowercase: true,
};

const INVALIDATION_REQUIRED_DIRS: &[&str] = &["reframework", "natives"];
const LOOSE_REQUIRED_DIRS: &[&str] = &["reframework", "natives", "pak_mods"];
const RT_REMAP_TITLES: &[&str] = &["resident_evil_2", "resident_evil_3", "resident_evil_7"];
const NON_RT_BETA_KEY: &str = "dx11_non-rt";
const MAX_WRAPPER_STRIP_DEPTH: usize = 20;

const RT_X64_PREFIX: &str = "natives/x64/";

fn same_ascii(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

pub fn ends_with_ascii(name: &str, suffix: &str) -> bool {
    name.len()
        .checked_sub(suffix.len())
        .and_then(|start| name.get(start..))
        .is_some_and(|tail| same_ascii(tail, suffix))
}

/// Applies RT-update path (`natives/x64/` -> `natives/STM/`) and texture extension
/// (`.tex.10` -> `.tex.34`) remaps, returning `(remapped, ext_changed)` when changed.
pub fn remap_rt_path(path: &str) -> Option<(String, bool)> {
    let (mut remapped, path_changed) = match path.get(..RT_X64_PREFIX.len()) {
        Some(head) if same_ascii(head, RT_X64_PREFIX) => (
            format!("natives/STM/{}", path.get(RT_X64_PREFIX.len()..)?),
            true,
        ),
        _ => (path.to_owned(), false),
    };
    let ext_changed = if ends_with_ascii(&remapped, ".tex.10") {
        let stem_len = remapped.len() - ".tex.10".len();
        remapped.truncate(stem_len);
        remapped.push_str(".tex.34");
        true
    } else {
        false
    };
    (path_changed || ext_changed).then_some((remapped, ext_changed))
}

pub fn uses_rt_paths(title: &str, appmanifest: Option<&[u8]>) -> bool {
    RT_REMAP_TITLES.contains(&title) && !appmanifest.is_some_and(detect_non_rt_branch)
}

pub fn loose_route(path: &RelativePath, rt_paths: bool) -> Option<(RootRole, RelativePath)> {
    if same_ascii(path.as_str(), "dinput8.dll") {
        return Some((
            RootRole::GameRoot,
            RelativePath::parse("dinput8.dll").expect("valid constant path"),
        ));
    }
    let (remapped, _) = rt_paths.then(|| remap_rt_path(path.as_str())).flatten()?;
    Some((
        RootRole::Data,
        RelativePath::parse(&remapped).expect("remap preserves valid path components"),
    ))
}

fn pak_name(name: &str) -> String {
    match name.rfind('.') {
        Some(index) => format!("{}.pak", &name[..index]),
        None => name.to_owned(),
    }
}

fn is_fomod_marker(path: &str) -> bool {
    path.eq_ignore_ascii_case("fomod/ModuleConfig.xml")
}

fn is_ignored_invalidation(filename: &str) -> bool {
    same_ascii(filename, "modinfo.ini")
        || same_ascii(filename, "readme.txt")
        || ends_with_ascii(filename, ".png")
        || ends_with_ascii(filename, ".jpg")
}

fn is_ignored_loose(filename: &str) -> bool {
    same_ascii(filename, "modinfo.ini")
        || ends_with_ascii(filename, ".txt")
        || ends_with_ascii(filename, ".png")
        || ends_with_ascii(filename, ".jpg")
}

#[derive(Debug, PartialEq, Eq)]
enum VdfToken {
    Str(String),
    LBrace,
    RBrace,
}

fn tokenize_vdf(text: &str) -> Vec<VdfToken> {
    let mut tokens = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => {
                tokens.push(VdfToken::LBrace);
                i += 1;
            }
            b'}' => {
                tokens.push(VdfToken::RBrace);
                i += 1;
            }
            b'"' => {
                i += 1;
                let mut s = String::new();
                while i < bytes.len() {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        if let Some(ch) = text[i + 1..].chars().next() {
                            s.push(ch);
                            i += 1 + ch.len_utf8();
                        } else {
                            i += 1;
                        }
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        let ch = text[i..].chars().next().unwrap();
                        s.push(ch);
                        i += ch.len_utf8();
                    }
                }
                tokens.push(VdfToken::Str(s));
            }
            _ => {
                let start = i;
                while i < bytes.len()
                    && !matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n' | b'{' | b'}' | b'"')
                {
                    i += 1;
                }
                tokens.push(VdfToken::Str(text[start..i].to_owned()));
            }
        }
    }
    tokens
}

/// Parses an `appmanifest_<id>.acf` Steam VDF manifest and returns `true` when
/// the installed `BetaKey` is `"dx11_non-rt"`.
///
/// Prefers `MountedConfig` over `UserConfig`, matching Steam's on-disk depot state.
pub fn detect_non_rt_branch(appmanifest_acf: &[u8]) -> bool {
    let text = String::from_utf8_lossy(appmanifest_acf);
    let tokens = tokenize_vdf(&text);

    let mut stack: Vec<String> = Vec::new();
    let mut mounted: Option<String> = None;
    let mut user: Option<String> = None;
    let mut fallback: Option<String> = None;

    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            VdfToken::RBrace => {
                stack.pop();
                i += 1;
            }
            VdfToken::LBrace => {
                // Unexpected block without preceding key; push anonymous marker to balance RBrace.
                stack.push(String::new());
                i += 1;
            }
            VdfToken::Str(key) => match tokens.get(i + 1) {
                Some(VdfToken::LBrace) => {
                    stack.push(key.clone());
                    i += 2;
                }
                Some(VdfToken::Str(val)) => {
                    if key.eq_ignore_ascii_case("BetaKey") && !val.is_empty() {
                        let section = stack.last().map(String::as_str).unwrap_or("");
                        if section.eq_ignore_ascii_case("MountedConfig") && mounted.is_none() {
                            mounted = Some(val.clone());
                        } else if section.eq_ignore_ascii_case("UserConfig") && user.is_none() {
                            user = Some(val.clone());
                        } else if fallback.is_none() {
                            fallback = Some(val.clone());
                        }
                    }
                    i += 2;
                }
                _ => i += 1,
            },
        }
    }

    mounted.or(user).or(fallback).as_deref() == Some(NON_RT_BETA_KEY)
}

fn auto_strip_until_required(
    kept: &[(usize, &str)],
    required: &[&str],
) -> (Vec<(usize, String)>, bool) {
    let already_has_required = kept.iter().any(|(_, path)| {
        let mut parts = path.split('/');
        let Some(first) = parts.next() else {
            return false;
        };
        parts.next().is_some() && required.iter().any(|req| same_ascii(first, req))
    });
    if already_has_required {
        return (
            kept.iter().map(|&(idx, p)| (idx, p.to_owned())).collect(),
            false,
        );
    }

    for depth in 1..=MAX_WRAPPER_STRIP_DEPTH {
        let mut candidate = Vec::with_capacity(kept.len());
        let mut matched_required = false;
        for &(idx, path) in kept {
            let parts: Vec<&str> = path.split('/').collect();
            if parts.len() <= depth {
                candidate.push((idx, (*parts.last().unwrap_or(&path)).to_owned()));
                continue;
            }
            let stripped = parts[depth..].join("/");
            if parts.len() > depth + 1 && required.iter().any(|req| same_ascii(parts[depth], req)) {
                matched_required = true;
            }
            candidate.push((idx, stripped));
        }
        if matched_required && !candidate.is_empty() {
            return (candidate, true);
        }
    }

    (
        kept.iter().map(|&(idx, p)| (idx, p.to_owned())).collect(),
        false,
    )
}

fn finalize_import(
    mapping: LayoutMapping,
    routed: Vec<(usize, String)>,
    ignored: Vec<usize>,
) -> Result<ImportOutcome, LayoutError> {
    if routed.iter().any(|(_, path)| is_fomod_marker(path)) {
        return Err(LayoutError::UnsupportedInstaller);
    }

    let mut files = Vec::with_capacity(routed.len());
    let mut exact = HashSet::with_capacity(routed.len());
    for (source, spelling) in routed {
        let target = RelativePath::parse(&spelling).map_err(|_| LayoutError::InvalidPath)?;
        if !exact.insert(target.as_str().to_owned()) {
            return Err(LayoutError::InvalidPath);
        }
        files.push(MappedFile { source, target });
    }

    portable_name_conflict(
        files
            .iter()
            .map(|file| (file.source, file.target.as_str(), false)),
    )
    .map_err(|_| LayoutError::InvalidPath)?;

    Ok(ImportOutcome {
        mapping,
        files,
        ignored,
    })
}

fn partition_ignored(
    entries: &[RelativePath],
    ignore_fn: fn(&str) -> bool,
) -> (Vec<(usize, &str)>, Vec<usize>) {
    let mut kept = Vec::with_capacity(entries.len());
    let mut ignored = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let path = entry.as_str();
        let filename = path.rsplit('/').next().unwrap_or(path);
        if ignore_fn(filename) {
            ignored.push(index);
        } else {
            kept.push((index, path));
        }
    }
    (kept, ignored)
}

fn route_invalidation_entries(
    stripped: Vec<(usize, String)>,
    did_strip: bool,
    ignored: Vec<usize>,
) -> Result<ImportOutcome, LayoutError> {
    let mut routed_lua = false;
    let mut routed = Vec::with_capacity(stripped.len());
    for (source, path) in stripped {
        let dest = if !path.contains('/') {
            if same_ascii(&path, "dinput8.dll") {
                "dinput8.dll".to_owned()
            } else if let Some(lua_dest) = LUA_RULE.target_name(&path) {
                routed_lua = true;
                lua_dest
            } else {
                path
            }
        } else {
            path
        };
        routed.push((source, dest));
    }

    let mapping = if did_strip {
        LayoutMapping::Wrapper
    } else if routed_lua {
        LayoutMapping::ReframeworkLua
    } else {
        LayoutMapping::None
    };

    finalize_import(mapping, routed, ignored)
}

pub(crate) fn plan_import_invalidation(
    entries: &[RelativePath],
) -> Result<ImportOutcome, LayoutError> {
    if entries.iter().any(|e| is_fomod_marker(e.as_str())) {
        return Err(LayoutError::UnsupportedInstaller);
    }

    let (kept, ignored) = partition_ignored(entries, is_ignored_invalidation);
    let (stripped, did_strip) = auto_strip_until_required(&kept, INVALIDATION_REQUIRED_DIRS);
    route_invalidation_entries(stripped, did_strip, ignored)
}

fn route_loose_entries(
    socket: &SocketMeta<'_>,
    stripped: Vec<(usize, String)>,
    did_strip: bool,
    ignored: Vec<usize>,
) -> Result<ImportOutcome, LayoutError> {
    let is_mhrise = socket.id == "monster_hunter_rise";
    let mut routed_root_lua = false;
    let mut routed_other = false;
    let mut routed = Vec::with_capacity(stripped.len());

    for (source, path) in stripped {
        let parts: Vec<&str> = path.split('/').collect();
        let filename = *parts.last().unwrap_or(&path.as_str());
        let first = parts[0];

        let dest = if same_ascii(filename, "dinput8.dll") {
            if path != "dinput8.dll" {
                routed_other = true;
            }
            "dinput8.dll".to_owned()
        } else if ends_with_ascii(filename, ".pak") {
            let dest = format!("pak_mods/{}", pak_name(filename));
            if dest != path {
                routed_other = true;
            }
            dest
        } else if ends_with_ascii(filename, ".patch_metadata.json") {
            let dest = format!("pak_mods/{filename}");
            if dest != path {
                routed_other = true;
            }
            dest
        } else if same_ascii(first, "reframework") || same_ascii(first, "natives") {
            path
        } else if let Some(lua_dest) = LUA_RULE.target_name(filename) {
            if !path.contains('/') {
                routed_root_lua = true;
            } else {
                routed_other = true;
            }
            lua_dest
        } else if is_mhrise {
            if let Some(pos) = parts[..parts.len() - 1]
                .iter()
                .position(|seg| same_ascii(seg, "quests"))
            {
                routed_other = true;
                let tail = parts[pos + 1..].join("/");
                format!("reframework/quests/{tail}")
            } else if ends_with_ascii(filename, ".json") {
                routed_other = true;
                format!("reframework/quests/{filename}")
            } else {
                path
            }
        } else {
            path
        };
        routed.push((source, dest));
    }

    let mapping = if routed_other {
        LayoutMapping::FamilyLayout
    } else if did_strip {
        LayoutMapping::Wrapper
    } else if routed_root_lua {
        LayoutMapping::ReframeworkLua
    } else {
        LayoutMapping::None
    };

    finalize_import(mapping, routed, ignored)
}

pub(crate) fn plan_import_loose(
    socket: &SocketMeta<'_>,
    entries: &[RelativePath],
) -> Result<ImportOutcome, LayoutError> {
    if entries.iter().any(|e| is_fomod_marker(e.as_str())) {
        return Err(LayoutError::UnsupportedInstaller);
    }

    let (kept, ignored) = partition_ignored(entries, is_ignored_loose);
    let (stripped, did_strip) = auto_strip_until_required(&kept, LOOSE_REQUIRED_DIRS);
    route_loose_entries(socket, stripped, did_strip, ignored)
}

fn prepare_bundle_entries(
    entries: &[RelativePath],
    modinfos: &[(&str, &[u8])],
) -> Option<Result<(Vec<(usize, String)>, Vec<usize>), LayoutError>> {
    let layout = bundle::detect_bundle(modinfos)?;
    if entries.iter().any(|e| is_fomod_marker(e.as_str())) {
        return Some(Err(LayoutError::UnsupportedInstaller));
    }
    let selected = bundle::default_selected_dirs(&layout);
    let resolved = bundle::resolve_bundle_selection(&layout, &selected, entries);
    let kept_set: HashSet<usize> = resolved.iter().map(|&(idx, _)| idx).collect();
    let ignored = (0..entries.len())
        .filter(|idx| !kept_set.contains(idx))
        .collect();
    let stripped = resolved
        .into_iter()
        .map(|(idx, path)| (idx, path.as_str().to_owned()))
        .collect();
    Some(Ok((stripped, ignored)))
}

pub(crate) fn plan_bundle_import_invalidation(
    entries: &[RelativePath],
    modinfos: &[(&str, &[u8])],
) -> Option<Result<ImportOutcome, LayoutError>> {
    match prepare_bundle_entries(entries, modinfos)? {
        Ok((stripped, ignored)) => Some(route_invalidation_entries(stripped, true, ignored)),
        Err(err) => Some(Err(err)),
    }
}

pub(crate) fn plan_bundle_import_loose(
    socket: &SocketMeta<'_>,
    entries: &[RelativePath],
    modinfos: &[(&str, &[u8])],
) -> Option<Result<ImportOutcome, LayoutError>> {
    match prepare_bundle_entries(entries, modinfos)? {
        Ok((stripped, ignored)) => Some(route_loose_entries(socket, stripped, true, ignored)),
        Err(err) => Some(Err(err)),
    }
}

pub(crate) fn plan_deploy_invalidation(
    ctx: &DeployContext<'_>,
) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
    let mut plan = BehaviourDeployPlan::default();
    let rt_paths = uses_rt_paths(ctx.socket.id, ctx.appmanifest_acf);

    let mut native_hashes: Vec<(u32, u32)> = Vec::new();
    let mut seen_hashes: HashSet<(u32, u32)> = HashSet::new();

    for file in ctx.placed_files {
        let route = loose_route(file.target_path, rt_paths);
        if let Some((root, path)) = &route {
            plan.route_overrides
                .push((file.target_path.clone(), *root, path.clone()));
        }
        let final_path = route.as_ref().map_or(file.target_path, |(_, path)| path);
        if rt_paths
            && ends_with_ascii(file.source_relative.as_str(), ".tex.10")
            && ends_with_ascii(final_path.as_str(), ".tex.34")
            && let Some(bytes) = file.bytes
            && tex::tex_needs_conversion(bytes)
        {
            match tex::convert_tex_v10_to_v34(bytes) {
                Ok(converted) => plan.transforms.push(TransformedPayload {
                    target_root: RootRole::Data,
                    target_path: final_path.clone(),
                    source_package: file.source_package.to_owned(),
                    source_relative: file.source_relative.clone(),
                    source_sha256: <sha2::Sha256 as sha2::Digest>::digest(bytes).into(),
                    bytes: converted,
                }),
                Err(err) => plan.warnings.push(format!(
                    "skipped TEX conversion for {}: {err}",
                    file.target_path.as_str()
                )),
            }
        }

        if final_path
            .as_str()
            .split('/')
            .next()
            .is_some_and(|first| same_ascii(first, "natives"))
        {
            let hash = pak::hash_filepath(&final_path.as_str().to_lowercase());
            if seen_hashes.insert(hash) {
                native_hashes.push(hash);
            }
        }
    }

    if !native_hashes.is_empty() {
        for archive in ctx.pak_archives {
            match pak::scan_pak_matches(archive.header_and_table, &native_hashes) {
                Ok(matches) => {
                    for matched in matches {
                        plan.binary_patches.push(BinaryPatch {
                            path: archive.path.clone(),
                            expected_sha256: archive.sha256,
                            reviewed_len: archive.header_and_table.len(),
                            offset: matched.hash_offset,
                            original: matched.original_bytes.to_vec(),
                            replacement: vec![0; 8],
                        });
                    }
                }
                Err(err) => plan.warnings.push(format!(
                    "skipped PAK invalidation for {}: {err}",
                    archive.path.as_str()
                )),
            }
        }
    }

    Ok(plan)
}

pub(crate) fn plan_deploy_loose(
    ctx: &DeployContext<'_>,
) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
    let mut plan = BehaviourDeployPlan::default();
    for file in ctx.placed_files {
        if let Some((root, path)) = loose_route(file.target_path, false) {
            plan.route_overrides
                .push((file.target_path.clone(), root, path));
        }
    }
    Ok(plan)
}
