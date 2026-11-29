//! M3-A03 bounded session-log history oracle.
//!
//! Frozen scope: at most `SUPPORT_LOG_HISTORY_KEPT` inactive manager-owned
//! rotated logs survive. Retention runs after a successful rotation and once
//! from `Workspace::open`, removes only the oldest owned `session-<unix>.log`
//! files by numeric stamp, and never touches the active writer, the recovery
//! journal, a headerless lookalike, an unparseable name or a non-file entry.
//! A pruning failure is skipped and never blocks a request or startup.
//!
//! Contract: `docs/contracts/support-diagnostics.md` (frozen log ownership).

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use marduk_workspace::SUPPORT_LOG_HISTORY_KEPT;
use serde_json::json;
use support::{Fixture, ok, read};

/// Every manager-owned session log starts with this line; ownership is proven
/// by the header, never by a filename or an age.
const LOG_HEADER: &str = "# marduk session log v1";
/// Active log rotation threshold in bytes.
const SESSION_LOG_ROTATE_BYTES: u64 = 1_048_576;

fn logs(fixture: &Fixture) -> PathBuf {
    let logs = fixture.app.join("logs");
    fs::create_dir_all(&logs).unwrap();
    logs
}

fn write_log(directory: &Path, name: &str, body: &str) {
    fs::write(directory.join(name), format!("{LOG_HEADER}\n{body}")).unwrap();
}

/// Active log exactly at the rotation threshold: the next dispatch rotates.
fn write_active_at_threshold(directory: &Path) {
    let filler = "a".repeat(SESSION_LOG_ROTATE_BYTES as usize - LOG_HEADER.len() - 1);
    write_log(directory, "session.log", &filler);
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// `session-<digits>.log` only; any other spelling is not a rotated log name.
fn rotated_stamp(name: &str) -> Option<u64> {
    let stamp = name.strip_prefix("session-")?.strip_suffix(".log")?;
    if stamp.is_empty() || !stamp.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    stamp.parse().ok()
}

fn owned_log(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let first = bytes.split(|byte| *byte == b'\n').next().unwrap_or(&[]);
    first.strip_suffix(b"\r").unwrap_or(first) == LOG_HEADER.as_bytes()
}

/// Inactive manager-owned rotated logs, keyed by their numeric stamp.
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

#[test]
fn rotation_prunes_the_oldest_owned_history() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    let now = unix_now();
    // A burst already above the limit: the collision-free seeds sit just below
    // the rotation stamp, so the freshly rotated log is the newest name.
    let seeded: Vec<u64> = (0..12).map(|index| now - 1_000 + index).collect();
    for (index, stamp) in seeded.iter().enumerate() {
        write_log(
            &directory,
            &format!("session-{stamp}.log"),
            &format!("old-{index}\n"),
        );
    }
    let active = directory.join("session.log");
    write_active_at_threshold(&directory);

    ok(&mut fixture.workspace, "status", json!({}));

    assert!(
        String::from_utf8_lossy(&read(&active)).contains("status ok"),
        "the request still appends to the fresh active log"
    );
    let kept = owned_rotated(&directory);
    assert_eq!(
        kept.len(),
        SUPPORT_LOG_HISTORY_KEPT,
        "rotation leaves exactly the bounded history: {:?}",
        stamps(&kept)
    );

    let newest = *kept.keys().next_back().unwrap();
    assert!(
        newest >= now,
        "the freshly rotated log is the newest by stamp: {newest} < {now}"
    );
    assert_eq!(
        read(kept.get(&newest).unwrap()).len() as u64,
        SESSION_LOG_ROTATE_BYTES,
        "the newest rotated log keeps the rotated bytes"
    );

    let mut expected: BTreeSet<u64> = seeded.iter().rev().take(7).copied().collect();
    expected.insert(newest);
    assert_eq!(stamps(&kept), expected);
    for stamp in &seeded[..5] {
        assert!(
            !directory.join(format!("session-{stamp}.log")).exists(),
            "the oldest owned log {stamp} is pruned"
        );
    }
}

#[test]
fn retention_keeps_the_active_log_and_lookalikes() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    let now = unix_now();
    let seeded: Vec<u64> = (0..10).map(|index| now - 2_000 + index).collect();
    for stamp in &seeded {
        write_log(&directory, &format!("session-{stamp}.log"), "owned-old\n");
    }
    write_log(&directory, "session.log", "active-line\n");

    // A same-named file without the owner header is a user file, even with a
    // stamp old enough to be pruned by name alone.
    let lookalike = directory.join(format!("session-{}.log", now - 500_000));
    fs::write(&lookalike, b"user notes\n").unwrap();
    // Owned bytes but no numeric stamp: not a rotated log name.
    write_log(&directory, "session-abc.log", "unparseable\n");
    // A non-file entry with a rotated name is not a log and not a candidate.
    let folder = directory.join(format!("session-{}.log", now - 600_000));
    fs::create_dir_all(folder.join("inside")).unwrap();
    // A near-miss suffix is not the rotated-log spelling.
    write_log(
        &directory,
        &format!("session-{}.log.bak", now - 700_000),
        "backup\n",
    );

    let _reopened = fixture.reopen();

    assert_eq!(
        read(&directory.join("session.log")),
        format!("{LOG_HEADER}\nactive-line\n").as_bytes(),
        "startup retention never removes or rewrites the active writer"
    );
    let kept = owned_rotated(&directory);
    assert_eq!(kept.len(), SUPPORT_LOG_HISTORY_KEPT);
    assert_eq!(
        stamps(&kept),
        seeded[2..].iter().copied().collect::<BTreeSet<_>>(),
        "only the newest owned rotated logs survive"
    );
    assert_eq!(
        read(&lookalike),
        b"user notes\n",
        "a headerless lookalike is retained"
    );
    assert_eq!(
        read(&directory.join("session-abc.log")),
        format!("{LOG_HEADER}\nunparseable\n").as_bytes(),
        "an unparseable name is not a retention candidate"
    );
    assert!(
        folder.join("inside").is_dir(),
        "a non-file entry is never removed"
    );
    assert_eq!(
        read(&directory.join(format!("session-{}.log.bak", now - 700_000))),
        format!("{LOG_HEADER}\nbackup\n").as_bytes(),
        "a near-miss name is not a retention candidate"
    );
    assert!(
        fixture.app.join("catalog.sqlite3").exists(),
        "retention never removes the recovery journal"
    );
}

#[test]
fn open_prunes_excess_owned_history() {
    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    let now = unix_now();
    let seeded: Vec<u64> = (0..11).map(|index| now - 3_000 + index).collect();
    for stamp in &seeded {
        write_log(&directory, &format!("session-{stamp}.log"), "owned-old\n");
    }
    write_log(&directory, "session.log", "active-line\n");

    let _first = fixture.reopen();

    let kept = owned_rotated(&directory);
    assert_eq!(kept.len(), SUPPORT_LOG_HISTORY_KEPT);
    assert_eq!(
        stamps(&kept),
        seeded[3..].iter().copied().collect::<BTreeSet<_>>(),
        "open keeps the newest owned history and prunes the oldest"
    );
    assert_eq!(
        read(&directory.join("session.log")),
        format!("{LOG_HEADER}\nactive-line\n").as_bytes()
    );

    let _second = fixture.reopen();
    assert_eq!(
        owned_rotated(&directory).len(),
        SUPPORT_LOG_HISTORY_KEPT,
        "retention is idempotent at the limit"
    );
}

#[cfg(unix)]
#[test]
fn retention_failure_does_not_block_a_request() {
    use std::os::unix::fs::PermissionsExt;

    let mut fixture = Fixture::new();
    let directory = logs(&fixture);
    let now = unix_now();
    let seeded: Vec<u64> = (0..9).map(|index| now - 4_000 + index).collect();
    for stamp in &seeded {
        write_log(&directory, &format!("session-{stamp}.log"), "owned-old\n");
    }
    write_active_at_threshold(&directory);
    let active_before = read(&directory.join("session.log"));

    fs::set_permissions(&directory, fs::Permissions::from_mode(0o500)).unwrap();
    // A root or capability-holding test process can write through the mode
    // bits; probe the ordinary denial instead of assuming the user identity.
    let probe = directory.join("access-probe");
    if fs::write(&probe, b"probe").is_ok() {
        fs::remove_file(&probe).ok();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
        eprintln!("skipped: access denial does not apply to this test process");
        return;
    }

    // Rotation and retention are both refused. The refusal is discarded and the
    // request result is unchanged.
    ok(&mut fixture.workspace, "status", json!({}));
    assert_eq!(
        read(&directory.join("session.log")),
        active_before,
        "a refused rotation leaves the active log untouched"
    );
    assert_eq!(
        owned_rotated(&directory).len(),
        seeded.len(),
        "a refused prune reports no deletion and removes nothing"
    );
    assert!(!probe.exists(), "a refused request writes nothing to logs");

    // With access restored, the next open still prunes the excess.
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
    let _reopened = fixture.reopen();
    let kept = owned_rotated(&directory);
    assert_eq!(kept.len(), SUPPORT_LOG_HISTORY_KEPT);
    assert!(
        !directory
            .join(format!("session-{}.log", seeded[0]))
            .exists(),
        "the oldest owned log is pruned once access returns"
    );
    assert!(
        directory
            .join(format!("session-{}.log", seeded[8]))
            .exists(),
        "the newest owned log survives"
    );
}
