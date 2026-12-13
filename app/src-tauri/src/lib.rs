//! Marduk desktop shell.
//!
//! Every command decodes a frozen request, calls the shared [`Workspace`]
//! service and returns the same envelope the CLI prints. The catalog root is the
//! shared `marduk_workspace::app_data_root()` location.

mod commands;

use std::path::PathBuf;

use tauri::Manager;

use commands::DesktopState;

/// The catalog root shared with the CLI. Tauri's own resolver is not used here:
/// one OS resolver in `marduk-workspace` keeps both clients on the same path.
pub fn app_data_root() -> Result<PathBuf, String> {
    marduk_workspace::app_data_root().map_err(|error| format!("{error:?}"))
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let app_data = app_data_root().map_err(std::io::Error::other)?;
            let instance =
                marduk_platform::acquire_instance_guard(&app_data).map_err(
                    |error| match error {
                        marduk_platform::GateError::Busy => std::io::Error::new(
                            std::io::ErrorKind::AddrInUse,
                            "another Marduk client is using this catalog",
                        ),
                        other => std::io::Error::other(format!(
                            "could not take the Marduk instance gate: {other}"
                        )),
                    },
                )?;
            // The bundled private-view runtime is loaded from the packaged
            // resource directory, never from the source tree or a client path.
            let usvfs_artifacts = app
                .path()
                .resource_dir()
                .ok()
                .map(|directory| directory.join("resources").join("usvfs"));
            app.manage(instance);
            app.manage(DesktopState::new(app_data, usvfs_artifacts));
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, position }) = event
            {
                commands::notify_archive_drop(window, paths, position);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::pick_installation,
            commands::pick_archive,
            commands::archive_drop_next,
            commands::archive_drop_cancel,
            commands::pick_relocate_destination,
            commands::register_game,
            commands::status,
            commands::games,
            commands::scan_installations,
            commands::list_installations,
            commands::select_installation,
            commands::import_preview,
            commands::import_apply,
            commands::import_discard,
            commands::reinstall_preview,
            commands::order,
            commands::list_profiles,
            commands::profile_view,
            commands::select_profile,
            commands::create_profile,
            commands::copy_profile,
            commands::edit_profile,
            commands::remove_profile,
            commands::edit_modlist,
            commands::group_preview,
            commands::group_apply,
            commands::profile_transfer_preview,
            commands::profile_transfer_apply,
            commands::plugin_view,
            commands::plugin_edit,
            commands::open_folder,
            commands::deploy_preview,
            commands::deploy_apply,
            commands::restore,
            commands::recover,
            commands::operation,
            commands::launch_preview,
            commands::launch_apply,
            commands::launch_status,
            commands::launch_list,
            commands::overwrite_list,
            commands::overwrite_change_preview,
            commands::overwrite_change_apply,
            commands::launch_cleanup,
            commands::launch_discard,
            commands::launch_tools,
            commands::launch_tool_add,
            commands::tool_actions,
            commands::re_pak_restore,
            commands::file_index,
            commands::archive_view,
            commands::light_flags_preview,
            commands::light_flags_apply,
            commands::groundcover_view,
            commands::groundcover_edit,
            commands::file_map_export,
            commands::file_preview,
            commands::file_mutation_preview,
            commands::file_mutation_apply,
            commands::installer_open,
            commands::installer_get,
            commands::installer_update,
            commands::installer_resume,
            commands::installer_preview,
            commands::installer_apply,
            commands::installer_close,
            commands::save_locations,
            commands::save_entries,
            commands::save_change_preview,
            commands::save_change_apply,
            commands::game_reconfigure_preview,
            commands::game_reconfigure_apply,
            commands::pick_support_export_destination,
            commands::support_snapshot,
            commands::support_export_preview,
            commands::support_export_apply,
            commands::support_exports,
            commands::support_clear,
            commands::pick_game_config,
            commands::pick_external_program,
            commands::pick_tool_executable,
            commands::game_config_status,
            commands::config_bind_preview,
            commands::config_bind_apply,
            commands::config_project_preview,
            commands::external_launch_preview,
            commands::game_play_apply,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the Marduk desktop shell");
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn desktop_resolves_the_shared_app_data_root() {
        let root = app_data_root().expect("an OS data directory is available");
        assert_eq!(
            root.parent().and_then(std::path::Path::file_name),
            Some(OsStr::new(marduk_workspace::APP_IDENTIFIER))
        );
        assert_eq!(root, marduk_workspace::app_data_root().unwrap());
    }

    #[test]
    fn profile_group_commands_are_reachable_from_main() {
        let mut context: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let authority = context.runtime_authority_mut();
        // Inspect the production handler list, not a test-only invoke handler.
        let handlers = include_str!("lib.rs")
            .split_once(".invoke_handler(tauri::generate_handler![")
            .unwrap()
            .1
            .split_once("])")
            .unwrap()
            .0;
        assert!(
            handlers
                .split(',')
                .any(|entry| entry.trim() == "commands::status")
        );
        assert!(
            authority
                .resolve_access("status", "main", "main", &tauri::ipc::Origin::Local)
                .is_some()
        );
        let mut unreachable = Vec::new();
        for command in [
            "group_preview",
            "group_apply",
            "profile_transfer_preview",
            "profile_transfer_apply",
        ] {
            let registered = handlers
                .split(',')
                .any(|entry| entry.trim() == format!("commands::{command}"));
            let allowed = authority
                .resolve_access(command, "main", "main", &tauri::ipc::Origin::Local)
                .is_some();
            if !registered || !allowed {
                unreachable.push((command, registered, allowed));
            }
        }
        assert!(
            unreachable.is_empty(),
            "unreachable commands (name, registered, allowed by generated main ACL): {unreachable:?}"
        );
    }
}
