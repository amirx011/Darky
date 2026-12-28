//! Security regression tests for Starship archive verification (QA-4).

use darky_app::integrations::verify_starship_archive;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "darky-archive-test-{tag}-{}-{nanos}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(cmd: &str, args: &[&OsStr]) -> Vec<u8> {
    let output = Command::new(cmd)
        .args(args)
        .output()
        .expect("spawn command");
    assert!(
        output.status.success(),
        "{cmd} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn write_checksum(archive: &Path, checksum: &Path) {
    let stdout = run("sha256sum", &[archive.as_os_str()]);
    let text = String::from_utf8(stdout).expect("sha256sum utf8");
    let hash = text.split_whitespace().next().expect("checksum hash");
    fs::write(checksum, format!("{hash}  starship.tar.gz\n")).expect("write checksum");
}

struct ArchiveBundle {
    archive: PathBuf,
    checksum: PathBuf,
}

fn build_valid(dir: &TempDir, entry: &str) -> ArchiveBundle {
    let payload = dir.path().join("payload");
    fs::create_dir_all(&payload).expect("payload dir");
    let file = payload.join("starship");
    fs::write(&file, b"#!/bin/sh\necho starship\n").expect("write starship");
    let archive = dir.path().join("starship.tar.gz");
    let args: Vec<&OsStr> = vec![
        OsStr::new("-czf"),
        archive.as_os_str(),
        OsStr::new("-C"),
        payload.as_os_str(),
        OsStr::new(entry),
    ];
    run("tar", &args);
    let checksum = dir.path().join("starship.sha256");
    write_checksum(&archive, &checksum);
    ArchiveBundle { archive, checksum }
}

fn assert_rejected(dir: &TempDir, archive: &Path, checksum: &Path, label: &str) {
    let _ = dir;
    let err = verify_starship_archive(archive, checksum)
        .expect_err(&format!("{label} archive must be rejected"));
    assert!(!err.is_empty());
}

#[test]
fn accepts_exact_regular_starship_and_dot_slash_starship() {
    for entry in ["starship", "./starship"] {
        let dir = TempDir::new("valid");
        let bundle = build_valid(&dir, entry);
        let verified = verify_starship_archive(&bundle.archive, &bundle.checksum)
            .unwrap_or_else(|err| panic!("{entry} rejected: {err}"));
        assert_eq!(verified, entry);
    }
}

#[test]
fn rejects_path_traversal_and_absolute_entries() {
    for (entry, transform) in [
        ("../evil", "s|^starship$|../evil|"),
        ("/etc/passwd", "s|^starship$|/etc/passwd|"),
    ] {
        let dir = TempDir::new("path");
        let payload = dir.path().join("payload");
        fs::create_dir_all(&payload).expect("payload dir");
        fs::write(payload.join("starship"), b"payload").expect("write payload");
        let archive = dir.path().join("starship.tar.gz");
        let mut args: Vec<&OsStr> = vec![OsStr::new("-czf"), archive.as_os_str()];
        if entry.starts_with('/') {
            args.push(OsStr::new("-P"));
        }
        args.extend([
            OsStr::new("--transform"),
            OsStr::new(transform),
            OsStr::new("-C"),
            payload.as_os_str(),
            OsStr::new("starship"),
        ]);
        run("tar", &args);
        let checksum = dir.path().join("starship.sha256");
        write_checksum(&archive, &checksum);
        assert_rejected(&dir, &archive, &checksum, entry);
    }
}

#[test]
fn rejects_symlink_directory_and_extra_entries() {
    let dir = TempDir::new("symlink");
    let payload = dir.path().join("payload");
    fs::create_dir_all(&payload).expect("payload dir");
    std::os::unix::fs::symlink("/etc/passwd", payload.join("starship")).expect("symlink");
    let archive = dir.path().join("starship.tar.gz");
    run(
        "tar",
        &[
            OsStr::new("-czf"),
            archive.as_os_str(),
            OsStr::new("-C"),
            payload.as_os_str(),
            OsStr::new("starship"),
        ],
    );
    let checksum = dir.path().join("starship.sha256");
    write_checksum(&archive, &checksum);
    assert_rejected(&dir, &archive, &checksum, "symlink");

    // Directory entry named starship.
    let dir2 = TempDir::new("directory");
    let payload2 = dir2.path().join("payload");
    fs::create_dir_all(payload2.join("starship")).expect("payload dir");
    let archive2 = dir2.path().join("starship.tar.gz");
    run(
        "tar",
        &[
            OsStr::new("-czf"),
            archive2.as_os_str(),
            OsStr::new("-C"),
            payload2.as_os_str(),
            OsStr::new("starship"),
        ],
    );
    let checksum2 = dir2.path().join("starship.sha256");
    write_checksum(&archive2, &checksum2);
    assert_rejected(&dir2, &archive2, &checksum2, "directory");

    // A second file in an otherwise valid archive.
    let dir3 = TempDir::new("extra");
    let payload3 = dir3.path().join("payload");
    fs::create_dir_all(&payload3).expect("payload dir");
    fs::write(payload3.join("starship"), b"payload").expect("write starship");
    fs::write(payload3.join("extra"), b"extra").expect("write extra");
    let archive3 = dir3.path().join("starship.tar.gz");
    run(
        "tar",
        &[
            OsStr::new("-czf"),
            archive3.as_os_str(),
            OsStr::new("-C"),
            payload3.as_os_str(),
            OsStr::new("starship"),
            OsStr::new("extra"),
        ],
    );
    let checksum3 = dir3.path().join("starship.sha256");
    write_checksum(&archive3, &checksum3);
    assert_rejected(&dir3, &archive3, &checksum3, "extra entry");
}

#[test]
fn rejects_checksum_mismatch_and_malformed_checksum() {
    let dir = TempDir::new("checksum");
    let bundle = build_valid(&dir, "starship");
    // Malformed checksum file.
    let bad = dir.path().join("bad.sha256");
    fs::write(&bad, "not-a-hash\n").expect("write bad checksum");
    assert_rejected(&dir, &bundle.archive, &bad, "malformed checksum");
    // Valid format but wrong hash.
    let wrong = dir.path().join("wrong.sha256");
    fs::write(&wrong, format!("{}  starship.tar.gz\n", "0".repeat(64))).expect("write wrong");
    assert_rejected(&dir, &bundle.archive, &wrong, "wrong checksum");
}
