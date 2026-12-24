use std::path::Path;

use bondsync_core::model::{KeyKind, MacAddr};
use bondsync_core::windows::scan;

#[test]
fn scans_fixture_hive() {
    let mut adapters = scan(Path::new("../../fixtures/windows")).unwrap();
    assert_eq!(adapters.len(), 1);
    let adapter = adapters.remove(0);
    assert_eq!(adapter.mac, MacAddr([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]));

    let mut devices = adapter.devices;
    assert_eq!(devices.len(), 2);
    devices.sort_by_key(|d| d.mac.0);

    let classic = &devices[0];
    assert_eq!(classic.mac, MacAddr([0x11, 0x22, 0x33, 0x44, 0x55, 0x66]));
    assert!(classic.name.is_none());
    assert_eq!(classic.keys.len(), 1);
    assert_eq!(classic.keys[0].kind, KeyKind::LinkKey);

    let ble = &devices[1];
    assert_eq!(ble.mac, MacAddr([0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC]));
    assert!(ble.name.is_none());
    let ltk = ble
        .keys
        .iter()
        .find(|k| k.kind == KeyKind::LongTermKey)
        .unwrap();
    assert_eq!(ltk.extras.enc_size, Some(16));
    assert_eq!(ltk.extras.ediv, Some(12345));
    assert_eq!(ltk.extras.rand, Some(1_234_567_890_123_456));
}
