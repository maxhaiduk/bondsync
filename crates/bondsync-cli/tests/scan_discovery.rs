use std::process::Command;

// Explicit paths still work and the scan runs cleanly with probe-derived
// labels. (Divergence rows carry the label; the sample fixture has no
// etc/os-release so the Linux label falls back to basename "sample".)
#[test]
fn scan_explicit_mode_uses_probe_labels() {
    let bin = env!("CARGO_BIN_EXE_bondsync");
    let out = Command::new(bin)
        .args([
            "scan",
            "../../fixtures/sample",
            "../../fixtures/windows-diverged",
        ])
        .output()
        .expect("spawn bondsync");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("sample") || stdout.contains("windows-diverged"),
        "expected a probed label in output:\n{stdout}"
    );
}

// Discovery mode. Guarded so CI doesn't depend on host /proc/mounts state.
#[test]
#[ignore]
fn scan_discovery_mode_runs() {
    let bin = env!("CARGO_BIN_EXE_bondsync");
    let out = Command::new(bin)
        .arg("scan")
        .output()
        .expect("spawn bondsync");
    // Either success (something was found) or exit 2 with the actionable
    // message is acceptable; we just assert the shape.
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        assert!(
            stderr.contains("no OS installs found"),
            "unexpected stderr:\n{stderr}"
        );
    }
}
