use std::path::Path;

use bondsync_core::bluez::scan;
use bondsync_core::model::{KeyKind, MacAddr};

#[test]
fn scans_fixture_tree() {
    let mut adapters = scan(Path::new("../../fixtures/sample")).unwrap();
    assert_eq!(adapters.len(), 1);
    let adapter = adapters.remove(0);
    assert_eq!(adapter.mac, MacAddr([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]));

    let mut devices = adapter.devices;
    assert_eq!(devices.len(), 2);
    devices.sort_by_key(|d| d.mac.0);

    let headphones = &devices[0];
    assert_eq!(
        headphones.mac,
        MacAddr([0x11, 0x22, 0x33, 0x44, 0x55, 0x66])
    );
    assert_eq!(headphones.name.as_deref(), Some("Test Headphones"));
    assert_eq!(headphones.keys.len(), 1);
    assert_eq!(headphones.keys[0].kind, KeyKind::LinkKey);

    let mouse = &devices[1];
    assert_eq!(mouse.mac, MacAddr([0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC]));
    assert_eq!(mouse.name.as_deref(), Some("Test Mouse"));
    assert_eq!(mouse.keys.len(), 1);
    assert_eq!(mouse.keys[0].kind, KeyKind::LongTermKey);
}
