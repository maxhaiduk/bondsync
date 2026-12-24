//! Regenerates the synthetic Windows SYSTEM hive fixtures.
//!
//! Run from the workspace root:
//!
//!     cargo run -p bondsync-core --example gen_windows_fixtures
//!
//! Writes two hives, differing only in the classic-BT link key, so the
//! divergence test can compare them against the BlueZ fixtures.

use std::path::Path;

use regf_rs::{Hive, RegValue};

const BTHPORT: &str = "ControlSet001\\Services\\BTHPORT\\Parameters\\Keys";
const ADAPTER_MAC: [u8; 6] = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
const CLASSIC_DEV: [u8; 6] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
const BLE_DEV: [u8; 6] = [0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC];

// Matches fixtures/sample/.../11:22:33:44:55:66/info (Test Headphones).
const SAMPLE_LINK_KEY: [u8; 16] = [
    0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF,
];

// Different from the sample key so divergence is detected.
const DIVERGED_LINK_KEY: [u8; 16] = [
    0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77,
];

// Matches fixtures/sample/.../77:88:99:AA:BB:CC/info (Test Mouse LTK).
const SAMPLE_LTK: [u8; 16] = [
    0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32, 0x10, 0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32, 0x10,
];

fn mac_to_12hex(mac: [u8; 6]) -> String {
    mac.iter().map(|b| format!("{b:02x}")).collect()
}

fn build(link_key: [u8; 16]) -> Vec<u8> {
    let mut hive = Hive::new_empty("ROOT");
    hive.create_key(BTHPORT).unwrap();
    let adapter_path = format!("{BTHPORT}\\{}", mac_to_12hex(ADAPTER_MAC));
    hive.create_key(&adapter_path).unwrap();

    hive.set_value(
        &adapter_path,
        &mac_to_12hex(CLASSIC_DEV),
        RegValue::Binary(link_key.to_vec()),
    )
    .unwrap();

    let ble_path = format!("{adapter_path}\\{}", mac_to_12hex(BLE_DEV));
    hive.create_key(&ble_path).unwrap();
    hive.set_value(&ble_path, "LTK", RegValue::Binary(SAMPLE_LTK.to_vec()))
        .unwrap();
    hive.set_value(&ble_path, "KeyLength", RegValue::Dword(16))
        .unwrap();
    // ERand=1234567890123456 and EDIV=12345 match the BlueZ "Test Mouse" fixture.
    hive.set_value(&ble_path, "ERand", RegValue::Qword(1_234_567_890_123_456))
        .unwrap();
    hive.set_value(&ble_path, "EDIV", RegValue::Dword(12345))
        .unwrap();

    hive.to_bytes()
}

fn main() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();

    for (dir, link_key) in [
        ("fixtures/windows", SAMPLE_LINK_KEY),
        ("fixtures/windows-diverged", DIVERGED_LINK_KEY),
    ] {
        let dir = repo_root.join(dir).join("Windows/System32/config");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("SYSTEM");
        std::fs::write(&path, build(link_key)).unwrap();
        println!("wrote {}", path.display());
    }
}
