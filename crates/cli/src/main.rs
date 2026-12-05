//! Marduk command-line client.
//!
//! Flags map to the same [`marduk_workspace::Request`] values the desktop
//! shell uses. `--json` prints exactly one envelope on stdout.

mod headless;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process;
use std::time::Duration;

use clap::{Parser, Subcommand};
use marduk_workspace::{
    Code, Detail, Envelope, Op, ReasonDto, Request, WireError, Workspace, app_data_root,
};
use serde_json::{Value, json};

#[derive(Parser)]
#[command(
    name = "marduk",
    version,
    about = "Marduk mod manager workspace client"
)]
struct Cli {
    /// Print one result envelope as JSON on stdout.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Bind the selected game installation. Grants no write authority.
    Setup {
        #[arg(long, value_name = "DIR")]
        game_dir: PathBuf,
        /// The `steamapps` directory that owns the game. It carries verified
        /// Steam metadata for the managed Proton route.
        #[arg(long, value_name = "STEAMAPPS")]
        steam_library: Option<PathBuf>,
    },
    /// Read the authoritative workspace status.
    Status,
    /// Discover Steam library installations.
    Scan,
    /// List registered installations without changing selection.
    Installations,
    /// Select one registered installation for this workspace.
    SelectInstallation {
        #[arg(long, value_name = "ID")]
        installation_id: String,
    },
    /// List profiles registered for an installation.
    Profiles {
        #[arg(long, value_name = "ID")]
        installation_id: String,
    },
    /// Select one profile for an installation.
    SelectProfile {
        #[arg(long, value_name = "ID")]
        installation_id: String,
        #[arg(long, value_name = "ID")]
        profile_id: String,
    },
    /// Review and start the managed route for the selected profile.
    Play {
        #[arg(long, value_name = "ID")]
        installation_id: String,
        #[arg(long, value_name = "REVISION")]
        at_revision: String,
        /// Executable role: `game` or `tool`.
        #[arg(long, default_value = "game")]
        executable: String,
        /// Stay alive until the managed child exits, then clean up and print the
        /// final launch record. This is the default; the flag is accepted for
        /// compatibility.
        #[arg(long)]
        wait: bool,
    },
    /// Prepare or publish an archive import.
    Import {
        #[command(subcommand)]
        command: ImportCommand,
    },
    /// Reorder profile members low to high by membership ID.
    Order {
        #[arg(long, value_name = "REVISION")]
        at_revision: String,
        #[arg(value_name = "MEMBER-ID")]
        member_ids: Vec<String>,
    },
    /// Review or apply a deployment plan.
    Deploy {
        #[command(subcommand)]
        command: DeployCommand,
    },
    /// Restore the recorded deployed generation of one installation.
    Restore {
        #[arg(long, value_name = "ID")]
        installation_id: String,
    },
    /// Reconcile pending work recorded before an interrupted apply or restore.
    Recover {
        #[arg(long, value_name = "ID")]
        installation_id: String,
    },
    /// Review, start, poll or clean up a managed private launch.
    Launch {
        #[command(subcommand)]
        command: LaunchCommand,
    },
    /// Open, review, apply or close an interactive installer draft.
    Installer {
        #[command(subcommand)]
        command: InstallerCommand,
    },
    /// Read one operation's authoritative status.
    Operation { operation_id: String },
    /// Serve newline-delimited JSON workspace requests on stdin/stdout.
    Headless,
}

#[derive(Subcommand)]
enum ImportCommand {
    /// Validate an archive against the current profile revision.
    Preview {
        #[arg(long, value_name = "PATH")]
        archive: PathBuf,
        #[arg(long, value_name = "ID")]
        profile: String,
        #[arg(long, value_name = "REVISION")]
        at: String,
        /// Append a new member with this display name.
        #[arg(long, conflicts_with = "replace_member")]
        name: Option<String>,
        /// Replace this existing member.
        #[arg(long, value_name = "MEMBER-ID", conflicts_with = "name")]
        replace_member: Option<String>,
    },
    /// Reinstall an existing member from a matching source archive.
    Reinstall {
        #[arg(long, value_name = "PATH")]
        archive: PathBuf,
        #[arg(long, value_name = "ID")]
        profile: String,
        #[arg(long, value_name = "REVISION")]
        at: String,
        #[arg(long, value_name = "MEMBER-ID")]
        member: String,
    },
    /// Publish a prepared import by its durable ID.
    Apply { import_id: String },
    /// Abandon an unreleased prepared import.
    Discard { import_id: String },
}

#[derive(Subcommand)]
enum DeployCommand {
    /// Review the exact deployment plan for a profile revision.
    Preview {
        #[arg(long, value_name = "REVISION")]
        at_revision: String,
    },
    /// Apply an approved plan by its durable ID.
    Apply { plan_id: String },
}

#[derive(Subcommand)]
enum LaunchCommand {
    /// Review a managed launch intent without preparing a view or starting a process.
    Preview {
        #[arg(long, value_name = "ID")]
        installation_id: String,
        #[arg(long, value_name = "REVISION")]
        at_revision: String,
        /// Executable role: `game` or `tool`.
        #[arg(long, default_value = "game")]
        executable: String,
        #[arg(long, value_name = "ID")]
        executable_id: Option<String>,
    },
    /// Prepare the reviewed view and start the game or tool.
    Apply { launch_id: String },
    /// Read the recorded launch and cleanup state separately.
    Status { launch_id: String },
    /// Retry capture and cleanup for a recorded launch.
    Cleanup { launch_id: String },
    /// Remove a prepared-but-never-spawned view.
    Discard { launch_id: String },
}

#[derive(Subcommand)]
enum InstallerCommand {
    /// Admit one local archive as an installer draft.
    Open {
        #[arg(long, value_name = "PATH")]
        archive: PathBuf,
        #[arg(long, value_name = "ID")]
        profile: String,
        #[arg(long, value_name = "REVISION")]
        at: String,
    },
    /// Re-read one open session by its opaque ID.
    Get {
        #[arg(long, value_name = "ID")]
        session_id: String,
    },
    /// Set the exact desired state of one stable option ID.
    Update {
        #[arg(long, value_name = "ID")]
        session_id: String,
        #[arg(long, value_name = "REVISION")]
        at: String,
        #[arg(long, value_name = "N")]
        step: u16,
        #[arg(long, value_name = "N")]
        group: u16,
        #[arg(long, value_name = "N")]
        option: u16,
        /// The explicit state; this is never a relative toggle.
        #[arg(long, value_name = "true|false", action = clap::ArgAction::Set)]
        desired: bool,
    },
    /// Reopen a saved draft and re-evaluate its exact inputs.
    Resume {
        #[arg(long, value_name = "ID")]
        profile: String,
        #[arg(long, value_name = "ID")]
        draft_id: String,
        /// Replacement bytes used only when the saved archive is absent.
        #[arg(long, value_name = "PATH")]
        archive: Option<PathBuf>,
    },
    /// Review exact targets and start a plan for one child target.
    Preview {
        #[arg(long, value_name = "ID")]
        session_id: String,
        #[arg(long, value_name = "REVISION")]
        at: String,
        /// Append a new member with this display name.
        #[arg(long, conflicts_with = "replace_member")]
        name: Option<String>,
        /// Replace this existing member.
        #[arg(long, value_name = "MEMBER-ID", conflicts_with = "name")]
        replace_member: Option<String>,
    },
    /// Apply one reviewed plan by its durable ID.
    Apply { plan_id: String },
    /// Close only this draft after checking its revision.
    Close {
        #[arg(long, value_name = "ID")]
        session_id: String,
        #[arg(long, value_name = "REVISION")]
        at: String,
    },
}

fn main() {
    let arguments: Vec<OsString> = std::env::args_os().collect();
    let wants_json = arguments
        .iter()
        .any(|argument| argument.to_string_lossy() == "--json");

    let cli = match Cli::try_parse_from(&arguments) {
        Ok(cli) => cli,
        Err(error) => {
            use clap::error::ErrorKind;
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) {
                let _ = error.print();
                process::exit(0);
            }
            if wants_json {
                emit(&Envelope::<Value>::error(WireError::new(
                    Code::InvalidRequest,
                )));
            } else {
                let _ = error.print();
            }
            process::exit(2);
        }
    };

    process::exit(run(cli));
}

fn resolved_app_data() -> Result<std::path::PathBuf, WireError> {
    app_data_root()
}

fn run(cli: Cli) -> i32 {
    let json_output = cli.json;
    let app_data = match resolved_app_data() {
        Ok(path) => path,
        Err(error) => return report(Envelope::error(error), json_output, None),
    };
    let _instance = match marduk_platform::acquire_instance_guard(&app_data) {
        Ok(guard) => guard,
        Err(marduk_platform::GateError::Busy) => {
            let error =
                WireError::with_message(Code::Busy, "another Marduk client is using this catalog");
            return report(Envelope::error(error), json_output, None);
        }
        Err(error) => {
            let error = WireError::with_message(
                Code::Storage,
                format!("could not take the Marduk instance gate: {error}"),
            );
            return report(Envelope::error(error), json_output, None);
        }
    };
    let mut workspace = match Workspace::open(&app_data) {
        Ok(workspace) => workspace,
        Err(error) => return report(Envelope::error(error), json_output, None),
    };
    if matches!(&cli.command, Command::Headless) {
        return headless::serve_stdio(&mut workspace);
    }
    if let Command::Play {
        installation_id,
        at_revision,
        executable,
        ..
    } = cli.command
    {
        return play(
            &mut workspace,
            json_output,
            installation_id,
            at_revision,
            executable,
        );
    }
    let request = match request(cli.command) {
        Ok(request) => request,
        Err(error) => return report(Envelope::error(error), json_output, None),
    };
    let op = request.op;
    report(workspace.dispatch(request), json_output, Some(op))
}

/// `play` always waits: the process stays the child's parent, so polling
/// in-process observes the exit and cleanup can remove the view. No flag defers
/// cleanup to a later command.
///
/// `capture_failed` is a terminal launch state for the wait decision. Status
/// reconciliation may normalize it to `exited` on the next poll; the arm keeps
/// the wait bounded if a terminal record is observed directly.
fn launch_state_is_terminal(state: Option<&str>) -> bool {
    matches!(state, Some("exited" | "failed" | "capture_failed"))
}

/// The wait loop stops on a terminal launch state, except while a participating
/// child is still alive. The wrapper has exited but cleanup stays
/// `blocked/live_child` until the participant exits and reconciliation releases
/// the view; stopping there would return a blocked cleanup and leak the view.
/// Other blockers stay fail-closed.
fn wait_may_stop(result: &Value) -> bool {
    let launch = result["launch"]["state"].as_str();
    if launch == Some("exited")
        && result["cleanup"]["state"].as_str() == Some("blocked")
        && result["cleanup"]["reason"].as_str() == Some("live_child")
    {
        return false;
    }
    launch_state_is_terminal(launch)
}

/// `play` is the convenient two-step route: review the managed intent, then
/// apply that exact launch ID. A refusal at either step is final.
fn play(
    workspace: &mut Workspace,
    json_output: bool,
    installation_id: String,
    at_revision: String,
    executable: String,
) -> i32 {
    let preview = workspace.dispatch(Request::launch_preview(
        &installation_id,
        &at_revision,
        &executable,
        None,
    ));
    let launch_id = match &preview {
        Envelope::Ok { result } => match result.get("launchId").and_then(Value::as_str) {
            Some(id) => id.to_owned(),
            None => {
                let error = WireError::with_message(
                    Code::InvalidRequest,
                    "launch_preview returned no launchId",
                );
                return report(Envelope::error(error), json_output, Some(Op::LaunchPreview));
            }
        },
        Envelope::Error { .. } => return report(preview, json_output, Some(Op::LaunchPreview)),
    };
    let applied = workspace.dispatch(Request::launch_apply(&launch_id));
    if !matches!(applied, Envelope::Ok { .. }) {
        return report(applied, json_output, Some(Op::LaunchApply));
    }
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let status = workspace.dispatch(Request::launch_status(&launch_id));
        match &status {
            Envelope::Ok { result } => {
                if wait_may_stop(result) {
                    break;
                }
            }
            Envelope::Error { .. } => return report(status, json_output, Some(Op::LaunchStatus)),
        }
    }
    report(
        workspace.dispatch(Request::launch_cleanup(&launch_id)),
        json_output,
        Some(Op::LaunchCleanup),
    )
}

fn request(command: Command) -> Result<Request, WireError> {
    let request = match command {
        Command::Setup {
            game_dir,
            steam_library,
        } => {
            let game_dir = path(&game_dir)?;
            let steam_library = steam_library
                .as_ref()
                .map(|library| path(library))
                .transpose()?;
            Request::setup_from_path(game_dir, steam_library)
        }
        Command::Status => Request::status(),
        Command::Scan => Request::scan_installations(),
        Command::Installations => Request::list_installations(),
        Command::SelectInstallation { installation_id } => {
            Request::select_installation(&installation_id)
        }
        Command::Profiles { installation_id } => Request::list_profiles(&installation_id),
        Command::SelectProfile {
            installation_id,
            profile_id,
        } => Request::select_profile(&installation_id, &profile_id),
        Command::Play { .. } => {
            return Err(WireError::with_message(
                Code::InvalidRequest,
                "play is dispatched directly",
            ));
        }
        Command::Headless => {
            return Err(WireError::with_message(
                Code::InvalidRequest,
                "headless is served directly",
            ));
        }
        Command::Import { command } => match command {
            ImportCommand::Preview {
                archive,
                profile,
                at,
                name,
                replace_member,
            } => {
                let target = match (name, replace_member) {
                    (Some(name), None) => json!({ "kind": "append", "name": name }),
                    (None, Some(member)) => {
                        json!({ "kind": "replace", "memberId": member })
                    }
                    _ => return Err(WireError::new(Code::InvalidRequest)),
                };
                Request::import_preview(None, Some(path(&archive)?), &profile, &at, target)
            }
            ImportCommand::Reinstall {
                archive,
                profile,
                at,
                member,
            } => Request::reinstall_preview(None, Some(path(&archive)?), &profile, &at, &member),
            ImportCommand::Apply { import_id } => Request::import_apply(&import_id),
            ImportCommand::Discard { import_id } => Request::import_discard(&import_id),
        },
        Command::Order {
            at_revision,
            member_ids,
        } => Request::order(&at_revision, member_ids),
        Command::Deploy { command } => match command {
            DeployCommand::Preview { at_revision } => {
                // The installation's one supported physical mode, or a typed
                // refusal. There is no mode flag and no Copy fallback.
                let mode = marduk_workspace::physical_mode()?;
                Request::deploy_preview(&at_revision, mode, marduk_workspace::ASSETS_ONLY)
            }
            DeployCommand::Apply { plan_id } => Request::deploy_apply(&plan_id),
        },
        Command::Restore { installation_id } => Request::restore(&installation_id),
        Command::Recover { installation_id } => Request::recover(&installation_id),
        Command::Launch { command } => match command {
            LaunchCommand::Preview {
                installation_id,
                at_revision,
                executable,
                executable_id,
            } => Request::launch_preview(
                &installation_id,
                &at_revision,
                &executable,
                executable_id.as_deref(),
            ),
            LaunchCommand::Apply { .. } => {
                // The CLI exits after this request, so it cannot own the child's
                // view, capture or cleanup. The desktop lifecycle owner is the
                // only supported route; nothing is spawned here.
                return Err(WireError {
                    code: Code::UnsupportedTarget,
                    detail: Some(Detail::Reason {
                        reason: ReasonDto::Configuration,
                    }),
                    message: Some(
                        "managed launch apply needs a lifecycle owner that outlives this command; the CLI cannot keep the child, view and cleanup record alive after it exits. Use `marduk play` or start Play from the desktop app; otherwise use launch preview, status, cleanup or discard."
                            .to_owned(),
                    ),
                });
            }
            LaunchCommand::Status { launch_id } => Request::launch_status(&launch_id),
            LaunchCommand::Cleanup { launch_id } => Request::launch_cleanup(&launch_id),
            LaunchCommand::Discard { launch_id } => Request::launch_discard(&launch_id),
        },
        Command::Installer { command } => match command {
            InstallerCommand::Open {
                archive,
                profile,
                at,
            } => Request::installer_open(None, Some(path(&archive)?), &profile, &at),
            InstallerCommand::Get { session_id } => Request::installer_get(&session_id),
            InstallerCommand::Update {
                session_id,
                at,
                step,
                group,
                option,
                desired,
            } => Request::installer_update(&session_id, &at, step, group, option, desired),
            InstallerCommand::Resume {
                profile,
                draft_id,
                archive,
            } => Request::installer_resume(
                &profile,
                &draft_id,
                None,
                archive.as_ref().map(path).transpose()?,
            ),
            InstallerCommand::Preview {
                session_id,
                at,
                name,
                replace_member,
            } => {
                let target = match (name, replace_member) {
                    (Some(name), None) => json!({ "kind": "append", "name": name }),
                    (None, Some(member)) => {
                        json!({ "kind": "replace", "memberId": member })
                    }
                    _ => return Err(WireError::new(Code::InvalidRequest)),
                };
                Request::installer_preview(&session_id, &at, vec![target])
            }
            InstallerCommand::Apply { plan_id } => Request::installer_apply(&plan_id),
            InstallerCommand::Close { session_id, at } => {
                Request::installer_close(&session_id, &at)
            }
        },
        Command::Operation { operation_id } => Request::operation(&operation_id),
    };
    Ok(request)
}

fn path(path: &PathBuf) -> Result<&str, WireError> {
    path.to_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| WireError::new(Code::InvalidRequest))
}

fn report(envelope: Envelope<Value>, wants_json: bool, op: Option<Op>) -> i32 {
    if wants_json {
        emit(&envelope);
    } else {
        match &envelope {
            Envelope::Ok { result } => match serde_json::to_string_pretty(result) {
                Ok(text) => println!("{text}"),
                Err(_) => eprintln!("Storage"),
            },
            Envelope::Error { error } => eprintln!("{}", human_error(error)),
        }
    }
    exit_code(&envelope, op)
}

/// Human mode keeps the stable code and the same serialized detail the wire
/// envelope carries, so wording never replaces the typed reason.
fn human_error(error: &WireError) -> String {
    let mut text = match &error.detail {
        None => error.code.as_str().to_owned(),
        Some(detail) => match serde_json::to_string(detail) {
            Ok(text) => format!("{} {text}", error.code.as_str()),
            Err(_) => error.code.as_str().to_owned(),
        },
    };
    if let Some(message) = &error.message {
        text.push_str(": ");
        text.push_str(message);
    }
    text
}

fn emit(envelope: &Envelope<Value>) {
    match serde_json::to_string(envelope) {
        Ok(text) => println!("{text}"),
        Err(_) => println!(r#"{{"ok":false,"error":{{"code":"Storage"}}}}"#),
    }
}

/// A blocked operation is an `Ok` envelope whose recorded operation carries a
/// non-null `blocker`; it exits 1 like a typed refusal because the work did not
/// settle. Apply also fails when the recorded deployment ended unsuccessfully,
/// and launch cleanup fails when the record stays blocked. A discarded launch
/// may leave a terminal `failed`/`capture_failed` launch state behind, so that
/// state alone does not fail a cleanup whose cleanup state settled.
fn exit_code(envelope: &Envelope<Value>, op: Option<Op>) -> i32 {
    match envelope {
        Envelope::Ok { result, .. } => {
            if is_blocked(result)
                || (op == Some(Op::DeployApply)
                    && matches!(result["phase"].as_str(), Some("cancelled" | "rolled_back")))
                || (op == Some(Op::LaunchCleanup)
                    && result["cleanup"]["state"].as_str() == Some("blocked"))
            {
                1
            } else {
                0
            }
        }
        Envelope::Error { error, .. } => {
            if error.code == Code::InvalidRequest {
                2
            } else {
                1
            }
        }
    }
}

fn is_blocked(value: &Value) -> bool {
    let has_blocker = |operation: &Value| {
        operation
            .get("blocker")
            .is_some_and(|blocker| !blocker.is_null())
    };
    has_blocker(value) || value.get("operation").is_some_and(has_blocker)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_is_not_selectable_or_a_fallback() {
        // The CLI exposes no mode flag: `deploy preview` sends the one mode the
        // installation supports, and never a Copy request.
        let preview = Command::Deploy {
            command: DeployCommand::Preview {
                at_revision: "7".to_owned(),
            },
        };
        match marduk_workspace::physical_mode() {
            Ok(mode) => {
                let request = request(preview).expect("a supported physical mode");
                assert_eq!(request.op, Op::DeployPreview);
                assert_eq!(
                    request.args,
                    json!({
                        "atRevision": "7",
                        "mode": mode,
                        "settings": marduk_workspace::ASSETS_ONLY,
                    })
                );
                assert_eq!(request.args["mode"].as_str(), Some(mode));
                assert_eq!(request.args["settings"].as_str(), Some("assets_only"));
                assert!(!request.args.to_string().contains("copy"));
            }
            Err(_) => {
                // A platform without a physical mode refuses before a request
                // exists.
                let error = request(preview).err().expect("no physical mode");
                assert_eq!(error.code, Code::UnsupportedTarget);
            }
        }
        for platform in [
            marduk_workspace::Platform::Linux,
            marduk_workspace::Platform::Windows,
            marduk_workspace::Platform::Other,
        ] {
            let matrix = marduk_workspace::ModeMatrix::for_platform(platform);
            assert!(
                matrix
                    .physical
                    .iter()
                    .chain(matrix.managed.iter())
                    .all(|mode| mode != "copy"),
                "{platform:?} offers Copy"
            );
        }
    }

    #[test]
    fn managed_launch_ops_are_exposed() {
        let preview = request(Command::Launch {
            command: LaunchCommand::Preview {
                installation_id: "9007199254740993".to_owned(),
                at_revision: "9223372036854775807".to_owned(),
                executable: "game".to_owned(),
                executable_id: None,
            },
        })
        .unwrap();
        assert_eq!(preview.op, Op::LaunchPreview);
        assert_eq!(
            preview.args,
            json!({
                "installationId": "9007199254740993",
                "atRevision": "9223372036854775807",
                "executable": { "kind": "game", "id": null, "arguments": [] },
            })
        );

        for (command, op) in [
            (
                Command::Launch {
                    command: LaunchCommand::Status {
                        launch_id: "5".to_owned(),
                    },
                },
                Op::LaunchStatus,
            ),
            (
                Command::Launch {
                    command: LaunchCommand::Cleanup {
                        launch_id: "5".to_owned(),
                    },
                },
                Op::LaunchCleanup,
            ),
            (
                Command::Launch {
                    command: LaunchCommand::Discard {
                        launch_id: "5".to_owned(),
                    },
                },
                Op::LaunchDiscard,
            ),
        ] {
            let request = request(command).unwrap();
            assert_eq!(request.op, op);
            assert_eq!(request.args, json!({ "launchId": "5" }));
        }

        // Raw apply has no lifecycle owner after the CLI exits; `play` supplies
        // one, so apply points there and stays a typed refusal.
        let error = request(Command::Launch {
            command: LaunchCommand::Apply {
                launch_id: "5".to_owned(),
            },
        })
        .expect_err("CLI managed apply must refuse");
        assert_eq!(error.code, Code::UnsupportedTarget);
        assert_eq!(
            error.detail,
            Some(Detail::Reason {
                reason: ReasonDto::Configuration,
            })
        );
        assert!(
            error
                .message
                .as_deref()
                .unwrap_or_default()
                .contains("marduk play")
        );
        assert_eq!(exit_code(&Envelope::error(error), Some(Op::LaunchApply)), 1);
    }

    #[test]
    fn installer_family_keeps_archive_text_out_of_commands_and_paths() {
        let cli = Cli::try_parse_from([
            "marduk",
            "installer",
            "update",
            "--session-id",
            "7",
            "--at",
            "2",
            "--step",
            "0",
            "--group",
            "0",
            "--option",
            "1",
            "--desired",
            "false",
        ])
        .expect("typed installer update");
        let parsed = request(cli.command).unwrap();
        assert_eq!(parsed.op, Op::InstallerUpdate);
        assert_eq!(
            parsed.args,
            json!({
                "sessionId": "7",
                "at": "2",
                "option": { "step": 0, "group": 0, "option": 1 },
                "desired": false,
            })
        );

        // A name supplied by an archive is data for this one append target. It
        // cannot become another flag, a member ID, or a filesystem path.
        let cli = Cli::try_parse_from([
            "marduk",
            "installer",
            "preview",
            "--session-id",
            "7",
            "--at",
            "2",
            "--name=--replace-member=99",
        ])
        .expect("typed installer preview");
        let parsed = request(cli.command).unwrap();
        assert_eq!(parsed.op, Op::InstallerPreview);
        assert_eq!(
            parsed.args,
            json!({
                "sessionId": "7",
                "at": "2",
                "targets": [{ "kind": "append", "name": "--replace-member=99" }],
            })
        );
        assert!(!parsed.args.to_string().contains("memberId"));
        assert!(!parsed.args.to_string().contains("path"));
    }

    #[test]
    fn cli_resolves_the_shared_app_data_root() {
        let root = resolved_app_data().expect("an OS data directory is available");
        assert_eq!(
            root.parent().and_then(std::path::Path::file_name),
            Some(std::ffi::OsStr::new(marduk_workspace::APP_IDENTIFIER))
        );
        assert_eq!(root, app_data_root().unwrap());
    }

    #[test]
    fn play_waits_by_default_and_has_no_no_wait_flag() {
        let cli = Cli::try_parse_from([
            "marduk",
            "play",
            "--installation-id",
            "1",
            "--at-revision",
            "0",
        ])
        .expect("play without flags parses");
        assert!(matches!(cli.command, Command::Play { wait: false, .. }));

        let cli = Cli::try_parse_from([
            "marduk",
            "play",
            "--installation-id",
            "1",
            "--at-revision",
            "0",
            "--wait",
        ])
        .expect("play --wait parses");
        assert!(matches!(cli.command, Command::Play { wait: true, .. }));

        let error = match Cli::try_parse_from([
            "marduk",
            "play",
            "--installation-id",
            "1",
            "--at-revision",
            "0",
            "--no-wait",
        ]) {
            Ok(_) => panic!("--no-wait must no longer parse"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), clap::error::ErrorKind::UnknownArgument);

        let help = match Cli::try_parse_from(["marduk", "play", "--help"]) {
            Ok(_) => panic!("--help is not a runnable command"),
            Err(error) => error,
        };
        assert_eq!(help.kind(), clap::error::ErrorKind::DisplayHelp);
        let help = help.to_string();
        assert!(!help.contains("--no-wait"), "{help}");
        assert!(help.contains("--wait"), "{help}");
        assert!(help.contains("default"), "{help}");
    }

    #[test]
    fn play_polling_stops_only_on_terminal_launch_states() {
        for state in ["exited", "failed", "capture_failed"] {
            assert!(launch_state_is_terminal(Some(state)), "{state}");
        }
        for state in ["prepared", "running", "spawning", "unknown"] {
            assert!(!launch_state_is_terminal(Some(state)), "{state}");
        }
        assert!(!launch_state_is_terminal(None), "no state");
    }

    #[test]
    fn play_polling_waits_through_a_live_participant() {
        let record = |launch: &str, cleanup: &str, reason: Option<&str>| -> Value {
            let mut result = json!({
                "launchId": "5",
                "launch": { "state": launch },
                "cleanup": { "state": cleanup },
                "outputDirectory": "/tmp",
            });
            if let Some(reason) = reason {
                result["cleanup"]["reason"] = json!(reason);
            }
            result
        };
        // The wrapper exited but a participant is live; reconciliation keeps
        // cleanup blocked until that child exits, so polling must continue.
        assert!(!wait_may_stop(&record(
            "exited",
            "blocked",
            Some("live_child")
        )));
        assert!(!wait_may_stop(&record(
            "running",
            "blocked",
            Some("live_child")
        )));
        // Cleanup changed after the participant exited: stop and clean up.
        assert!(wait_may_stop(&record("exited", "pending", None)));
        assert!(wait_may_stop(&record("exited", "complete", None)));
        // Every other blocker stays fail-closed.
        assert!(wait_may_stop(&record(
            "exited",
            "blocked",
            Some("exit_unobserved")
        )));
        assert!(wait_may_stop(&record(
            "exited",
            "blocked",
            Some("participants_unproven")
        )));
        assert!(wait_may_stop(&record("failed", "blocked", Some("io"))));
    }

    #[test]
    fn blocked_launch_cleanup_exits_nonzero() {
        let record = |launch: &str, cleanup: &str, reason: Option<&str>| -> Envelope<Value> {
            let mut result = json!({
                "launchId": "5",
                "launch": { "state": launch },
                "cleanup": { "state": cleanup },
                "outputDirectory": "/tmp",
            });
            if let Some(reason) = reason {
                result["cleanup"]["reason"] = json!(reason);
            }
            Envelope::Ok { result }
        };
        assert_eq!(
            exit_code(
                &record("exited", "blocked", Some("exit_unobserved")),
                Some(Op::LaunchCleanup)
            ),
            1
        );
        assert_eq!(
            exit_code(&record("exited", "complete", None), Some(Op::LaunchCleanup)),
            0
        );
        // A discarded launch keeps a terminal failure state; the cleanup
        // settled, so the command succeeded.
        assert_eq!(
            exit_code(&record("failed", "complete", None), Some(Op::LaunchCleanup)),
            0
        );
        assert_eq!(
            exit_code(
                &record("capture_failed", "complete", None),
                Some(Op::LaunchCleanup)
            ),
            0
        );
    }

    #[test]
    fn blocked_recovery_exits_nonzero() {
        let blocked: Envelope<Value> = Envelope::Ok {
            result: json!({
                "id": "9223372036854775803",
                "kind": "deploy",
                "phase": "rolling_back",
                "blocker": { "code": "RecoveryConflict" },
            }),
        };
        assert_eq!(exit_code(&blocked, Some(Op::Recover)), 1);

        let resolved: Envelope<Value> = Envelope::Ok {
            result: json!({
                "id": "9223372036854775803",
                "kind": "deploy",
                "phase": "rolled_back",
                "blocker": null,
            }),
        };
        assert_eq!(exit_code(&resolved, Some(Op::Recover)), 0);
        assert_eq!(exit_code(&resolved, Some(Op::DeployApply)), 1);
        assert_eq!(exit_code(&resolved, Some(Op::Operation)), 0);

        let nothing: Envelope<Value> = Envelope::Ok {
            result: Value::Null,
        };
        assert_eq!(exit_code(&nothing, Some(Op::Recover)), 0);

        let blocked_restore: Envelope<Value> = Envelope::Ok {
            result: json!({
                "outcome": "operation",
                "operation": {
                    "id": "9223372036854775803",
                    "kind": "restore",
                    "phase": "rolling_back",
                    "blocker": { "code": "RecoveryConflict" },
                },
            }),
        };
        assert_eq!(exit_code(&blocked_restore, Some(Op::Restore)), 1);

        let settled_restore: Envelope<Value> = Envelope::Ok {
            result: json!({
                "outcome": "operation",
                "operation": {
                    "id": "9223372036854775803",
                    "kind": "restore",
                    "phase": "completed",
                    "blocker": null,
                },
            }),
        };
        assert_eq!(exit_code(&settled_restore, Some(Op::Restore)), 0);
    }
}
