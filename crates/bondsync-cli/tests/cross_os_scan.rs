use std::process::Command;

#[test]
fn scan_reports_divergence_between_bluez_and_windows_fixtures() {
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
        stdout.contains("DIVERGED"),
        "expected DIVERGED in output, got:\n{stdout}"
    );
}
