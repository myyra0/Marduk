//! Additive witnesses for the bounded session-log history oracle.
//!
//! Retention keeps at most `SUPPORT_LOG_HISTORY_KEPT` inactive manager-owned
//! rotated logs and removes only the oldest owned regular `session-<unix>.log`
//! files. A link entry never becomes a candidate, and a stamp that does not fit
//! `u64` is not a rotated-log name.
//!
//! Contract: `docs/contracts/support-diagnostics.md` (frozen log ownership).

#![cfg(target_os = "linux")]

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use marduk_workspace::SUPPORT_LOG_HISTORY_KEPT;
use support::{Fixture, read};

/// Every manager-owned session log starts with this line; ownership is proven
/// by the header, never by a filename or an age.
const LOG_HEADER: &str = "# marduk session log v1";

fn logs(fixture: &Fixture) -> PathBuf {
    let logs = fixture.app.join("logs");
    fs::create_dir_all(&logs).unwrap();
    logs
}

fn write_log(directory: &Path, name: &str, body: &str) {
    fs::write(directory.join(name), format!("{LOG_HEADER}\n{body}")).unwrap();
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// The stamp spelling of `session-<digits>.log`, before any numeric bound.
fn stamp_digits(name: &str) -> Option<&str> {
    let stamp = name.strip_prefix("session-")?.strip_suffix(".log")?;
    if stamp.is_empty() || !stamp.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(stamp)
}

/// A stamp that fits `u64`; an overflowing name is not a rotated-log name.
fn rotated_stamp(name: &str) -> Option<u64> {
    stamp_digits(name)?.parse().ok()
}

fn owned_log(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let first = bytes.split(|byte| *byte == b'\n').next().unwrap_or(&[]);
    first.strip_suffix(b"\r").unwrap_or(first) == LOG_HEADER.as_bytes()
}

/// Inactive manager-owned regular rotated logs, keyed by numeric stamp.
fn owned_rotated(directory: &Path) -> BTreeMap<u64, PathBuf> {
    let mut kept = BTreeMap::new();
    for entry in fs::read_dir(directory).unwrap().flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(stamp) = name.to_str().and_then(rotated_stamp) else {
            continue;
        };
        let path = entry.path();
        if owned_log(&path) {
            kept.insert(stamp, path);
        }
    }
    kept
}

fn stamps(kept: &BTreeMap<u64, PathBuf>) -> BTreeSet<u64> {
    kept.keys().copied().collect()
}

/// Every regular owned entry whose name has the rotated-log spelling, whether
/// or not its stamp fits `u64`.
fn owned_rotated_named(directory: &Path) -> usize {
    fs::read_dir(directory)
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .file_type()
                .map(|kind| kind.is_file())
                .unwrap_or(false)
        })
        .filter(|entry| entry.file_name().to_str().and_then(stamp_digits).is_some())
        .filter(|entry| owned_log(&entry.path()))
        .count()
}

#[cfg(unix)]
#[test]
fn a_symlink_named_like_a_rotated_log_is_never_pruned() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    let directory = logs(&fixture);
    let now = unix_now();
    let seeded: Vec<u64> = (0..10).map(|index| now - 2_000 + index).collect();
    for stamp in &seeded {
        write_log(&directory, &format!("session-{stamp}.log"), "owned-old\n");
    }

    // Owned bytes outside the log set: the link target is the proof that
    // retention neither follows the link nor rewrites what it points at.
    let target = fixture.app.join("outside-owned.log");
    write_log(&fixture.app, "outside-owned.log", "outside\n");
    let target_before = read(&target);

    let link_name = format!("session-{}.log", seeded[0]);
    let link = directory.join(&link_name);
    fs::remove_file(&link).unwrap();
    symlink(&target, &link).unwrap();

    let _reopened = fixture.reopen();

    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink(),
        "a link entry with a rotated-log name is never pruned"
    );
    assert_eq!(
        read(&link),
        target_before,
        "the link target keeps its exact bytes"
    );
    assert_eq!(read(&target), target_before, "the target file is unchanged");

    let kept = owned_rotated(&directory);
    assert_eq!(
        kept.len(),
        SUPPORT_LOG_HISTORY_KEPT,
        "only the newest eight regular owned logs remain: {:?}",
        stamps(&kept)
    );
    assert_eq!(
        stamps(&kept),
        seeded[2..].iter().copied().collect::<BTreeSet<_>>(),
        "the oldest regular owned log is pruned and the link keeps its name"
    );
    assert!(
        !directory
            .join(format!("session-{}.log", seeded[1]))
            .exists(),
        "the oldest regular owned log is the only removal"
    );
}

#[test]
fn an_overflowing_stamp_name_is_never_pruned() {
    let fixture = Fixture::new();
    let directory = logs(&fixture);
    let now = unix_now();

    // `u64::MAX` plus one: digits only, but not a numeric stamp.
    let overflow_name = "session-18446744073709551616.log";
    let overflow = directory.join(overflow_name);
    write_log(&directory, overflow_name, "overflow\n");
    let overflow_before = read(&overflow);

    let seeded: Vec<u64> = (0..10).map(|index| now - 3_000 + index).collect();
    for stamp in &seeded {
        write_log(&directory, &format!("session-{stamp}.log"), "owned-old\n");
    }

    let _reopened = fixture.reopen();

    assert_eq!(
        read(&overflow),
        overflow_before,
        "an overflowing stamp name is not a retention candidate"
    );

    let kept = owned_rotated(&directory);
    assert_eq!(
        kept.len(),
        SUPPORT_LOG_HISTORY_KEPT,
        "only the newest eight valid logs remain: {:?}",
        stamps(&kept)
    );
    assert_eq!(
        stamps(&kept),
        seeded[2..].iter().copied().collect::<BTreeSet<_>>(),
        "the two oldest valid logs are pruned"
    );
    assert_eq!(
        owned_rotated_named(&directory),
        SUPPORT_LOG_HISTORY_KEPT + 1,
        "the overflow name plus exactly the newest eight valid logs are the nine regular owned logs"
    );
}
