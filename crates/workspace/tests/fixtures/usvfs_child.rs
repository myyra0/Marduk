//! Proof child for the Windows private-view tests.
//!
//! The managed route launches the recorded executable with no arguments, so the
//! child learns its task and the two settings paths from the environment the
//! client process passes on. It performs only file work: the parent asserts
//! where every byte landed.
//!
//! The test builds this file with `rustc` and installs it as the fixture game
//! executable. It is not part of any crate.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    // The runtime attaches a hooked child asynchronously after
    // `usvfsCreateProcessHooked` returns. A game lives for minutes; this proof
    // child must live long enough for the controller to observe its attachment
    // before the controller drops its own connection.
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let task = env::var("MARDUK_PROOF_TASK").unwrap_or_default();
    let cwd = env::current_dir().expect("a working directory");
    let data = cwd.join("Data");
    if let Ok(log) = env::var("MARDUK_PROOF_LOG") {
        let announced = format!(
            "pid={} cwd={} task={:?} plugins={:?} ini={:?}\n",
            std::process::id(),
            cwd.display(),
            task,
            env::var("MARDUK_PROOF_PLUGINS"),
            env::var("MARDUK_PROOF_INI")
        );
        let _ = fs::write(log, announced);
    }
    let outcome = match task.as_str() {
        "direct" => direct(&data),
        "identity" => identity(&data),
        "sentinel" => sentinel(&cwd),
        _ => Ok(()),
    };
    if let Err(message) = outcome {
        let _ = fs::write(data.join("child-error.txt"), format!("{message}\n"));
        std::process::exit(1);
    }
}

fn direct(data: &Path) -> Result<(), String> {
    let plugin = PathBuf::from(env::var("MARDUK_PROOF_PLUGINS").map_err(|_| "no plugin role")?);
    let ini = PathBuf::from(env::var("MARDUK_PROOF_INI").map_err(|_| "no ini role")?);
    let winner = read(&data.join("textures/winner.dds"))?;
    let vanilla = read(&data.join("textures/vanilla-only.txt"))?;
    let mod_only = read(&data.join("textures/mod-only.dds"))?;
    let plugins = read(&plugin)?;
    let settings = read(&ini.join("Skyrim.ini"))?;
    fs::write(
        data.join("observed.txt"),
        format!("{winner}|{vanilla}|{mod_only}|{plugins}|{settings}"),
    )
    .map_err(|error| format!("observed: {error}"))?;

    // A mapped winner is the library file: this write changes the mod in place.
    fs::write(data.join("textures/winner.dds"), b"edited\n")
        .map_err(|error| format!("edit winner: {error}"))?;
    // These land in the writable view copy and are captured afterwards.
    fs::write(data.join("textures/vanilla-only.txt"), b"vanilla-edited\n")
        .map_err(|error| format!("edit vanilla: {error}"))?;
    fs::write(data.join("textures/created.txt"), b"created\n")
        .map_err(|error| format!("create: {error}"))?;
    fs::remove_file(data.join("textures/delete-me.txt"))
        .map_err(|error| format!("delete: {error}"))?;
    fs::write(&plugin, b"plugins-edited\n").map_err(|error| format!("plugin write: {error}"))?;
    fs::write(ini.join("SkyrimCustom.ini"), b"ini-created\n")
        .map_err(|error| format!("ini create: {error}"))?;
    Ok(())
}

fn identity(data: &Path) -> Result<(), String> {
    fs::write(data.join("identity.txt"), b"A\n").map_err(|error| format!("identity: {error}"))
}

fn sentinel(cwd: &Path) -> Result<(), String> {
    fs::write(cwd.join("sentinel.txt"), b"ran\n").map_err(|error| format!("sentinel: {error}"))
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("read {}: {error}", path.display()))
}
