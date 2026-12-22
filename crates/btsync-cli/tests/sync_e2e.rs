use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let src = entry.path();
        let dst = to.join(entry.file_name());
        let ft = entry.file_type().unwrap();
        if ft.is_dir() {
            copy_tree(&src, &dst);
        } else if ft.is_file() {
            fs::copy(&src, &dst).unwrap();
        }
    }
}

fn btsync() -> &'static str {
    env!("CARGO_BIN_EXE_btsync")
}

fn count_info_files(root: &Path) -> usize {
    let mut n = 0;
    for entry in walkdir(root) {
        if entry.file_name().unwrap_or_default().to_string_lossy() == "info" {
            n += 1;
        }
    }
    n
}

fn count_backup_files(root: &Path) -> usize {
    let mut n = 0;
    for entry in walkdir(root) {
        let name = entry
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if name.starts_with("info.bak.") {
            n += 1;
        }
    }
    n
}

fn walkdir(root: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let ft = entry.file_type().unwrap();
            if ft.is_dir() {
                stack.push(path);
            } else {
                out.push(path);
            }
        }
    }
    out
}

#[test]
fn sync_dry_run_names_diverged_devices_and_writes_nothing() {
    let tmp = TempDir::new().unwrap();
    let diverged = tmp.path().join("diverged");
    copy_tree(Path::new("../../fixtures/diverged"), &diverged);

    let before = fs::read_to_string(
        diverged.join("var/lib/bluetooth/AA:BB:CC:DD:EE:FF/11:22:33:44:55:66/info"),
    )
    .unwrap();

    let out = Command::new(btsync())
        .args([
            "sync",
            "--from",
            "sample",
            "--dry-run",
            "sample=../../fixtures/sample",
        ])
        .arg(format!("diverged={}", diverged.display()))
        .output()
        .expect("spawn btsync");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("DRY RUN"),
        "expected DRY RUN, got:\n{stdout}"
    );
    assert!(
        stdout.contains("11:22:33:44:55:66"),
        "expected diverged device in output, got:\n{stdout}"
    );

    // Nothing written.
    let after = fs::read_to_string(
        diverged.join("var/lib/bluetooth/AA:BB:CC:DD:EE:FF/11:22:33:44:55:66/info"),
    )
    .unwrap();
    assert_eq!(before, after);
    assert_eq!(count_backup_files(&diverged), 0);
}

#[test]
fn sync_writes_and_is_idempotent() {
    let tmp = TempDir::new().unwrap();
    let diverged = tmp.path().join("diverged");
    copy_tree(Path::new("../../fixtures/diverged"), &diverged);

    // First sync: writes.
    let out = Command::new(btsync())
        .args(["sync", "--from", "sample", "sample=../../fixtures/sample"])
        .arg(format!("diverged={}", diverged.display()))
        .output()
        .expect("spawn btsync");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("SYNCED"), "expected SYNCED, got:\n{stdout}");

    // Divergence is gone -- the diverged info now matches the sample.
    let sample_hp = fs::read_to_string(
        "../../fixtures/sample/var/lib/bluetooth/AA:BB:CC:DD:EE:FF/11:22:33:44:55:66/info",
    )
    .unwrap();
    let after_hp = fs::read_to_string(
        diverged.join("var/lib/bluetooth/AA:BB:CC:DD:EE:FF/11:22:33:44:55:66/info"),
    )
    .unwrap();
    // Parse both and compare the [LinkKey] section specifically.
    assert!(
        after_hp.contains("Key=0123456789ABCDEF0123456789ABCDEF"),
        "expected synced key, got:\n{after_hp}"
    );
    assert!(sample_hp.contains("Key=0123456789ABCDEF0123456789ABCDEF"));

    // At least one backup created.
    let backups_after_first = count_backup_files(&diverged);
    assert!(backups_after_first >= 1);

    // Scan confirms no divergence remains.
    let out = Command::new(btsync())
        .args(["scan", "sample=../../fixtures/sample"])
        .arg(format!("diverged={}", diverged.display()))
        .output()
        .expect("spawn btsync");
    assert!(out.status.success());
    let scan_out = String::from_utf8_lossy(&out.stdout);
    assert!(
        !scan_out.contains("DIVERGED"),
        "expected no divergence after sync, got:\n{scan_out}"
    );

    // Second sync: plan is empty, no new backups.
    let out = Command::new(btsync())
        .args(["sync", "--from", "sample", "sample=../../fixtures/sample"])
        .arg(format!("diverged={}", diverged.display()))
        .output()
        .expect("spawn btsync");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let backups_after_second = count_backup_files(&diverged);
    assert_eq!(
        backups_after_first, backups_after_second,
        "second sync must not create new backups"
    );
    // info file count unchanged.
    assert!(count_info_files(&diverged) >= 2);
}

// is_live_root canonicalization is unit-tested in btsync-core::bluez::writer.
// This CLI-level smoke test exercises the full path but requires that `/` is
// readable enough to scan; on sandboxed CI it isn't. Gated behind --ignored.
#[test]
#[ignore]
fn sync_refuses_live_root_target() {
    let out = Command::new(btsync())
        .args([
            "sync",
            "--from",
            "sample",
            "sample=../../fixtures/sample",
            "live=/",
        ])
        .output()
        .expect("spawn btsync");
    // `/` almost certainly lacks var/lib/bluetooth as a mount we probe. parse_mount
    // either rejects it or we hit live-root refusal. Either way we exit non-zero
    // with a clear message. Only enforce the latter if parse_mount succeeded.
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "should not succeed");
    // Accept either the parse_mount "no recognised OS store" message OR the
    // live-root refusal. On a live Linux system / does have var/lib/bluetooth,
    // in which case the live-root refusal must fire.
    let has_live_refusal = stderr.contains("refusing to write to the running system");
    let has_parse_refusal = stderr.contains("no recognised OS store");
    assert!(
        has_live_refusal || has_parse_refusal,
        "expected live-root refusal or parse rejection, got stderr:\n{stderr}"
    );
}

#[test]
fn sync_requires_source_selection() {
    let out = Command::new(btsync())
        .args(["sync", "sample=../../fixtures/sample"])
        .output()
        .expect("spawn btsync");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--from"),
        "expected --from requirement error, got:\n{stderr}"
    );
}
