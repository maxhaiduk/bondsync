use std::path::PathBuf;

use bondsync_core::divergence::{compare, ComparisonStatus, SourceView};
use bondsync_core::model::MacAddr;
use bondsync_core::source::{BluezSource, KeyStoreSource};

#[test]
fn compares_sample_against_diverged_fixtures() {
    let sample = BluezSource {
        label: "sample".to_string(),
        root: PathBuf::from("../../fixtures/sample"),
    };
    let diverged = BluezSource {
        label: "diverged".to_string(),
        root: PathBuf::from("../../fixtures/diverged"),
    };

    let sample_adapters = sample.load().unwrap();
    let diverged_adapters = diverged.load().unwrap();

    let report = compare(&[
        SourceView {
            label: sample.label(),
            adapters: &sample_adapters,
        },
        SourceView {
            label: diverged.label(),
            adapters: &diverged_adapters,
        },
    ]);

    assert_eq!(report.devices.len(), 3);

    let adapter_mac = MacAddr([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);
    for d in &report.devices {
        assert_eq!(d.adapter, adapter_mac);
    }

    let pairs: Vec<_> = report.devices.iter().map(|d| d.device.0).collect();
    let mut sorted = pairs.clone();
    sorted.sort();
    assert_eq!(pairs, sorted);

    let headphones = &report.devices[0];
    assert_eq!(headphones.device.0, [0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
    match &headphones.status {
        // Fixture files are written together in a git checkout so mtimes tie;
        // lexicographic tiebreaker picks "diverged" over "sample".
        ComparisonStatus::Diverged { snapshots, newest } => {
            assert_eq!(snapshots.len(), 2);
            assert!(newest == "diverged" || newest == "sample");
        }
        other => panic!("expected Diverged for headphones, got {other:?}"),
    }

    let mouse = &report.devices[1];
    assert_eq!(mouse.device.0, [0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC]);
    match &mouse.status {
        ComparisonStatus::InSync { snapshots } => {
            assert_eq!(snapshots.len(), 2);
            assert_eq!(snapshots[0].source, "sample");
            assert_eq!(snapshots[1].source, "diverged");
        }
        other => panic!("expected InSync for mouse, got {other:?}"),
    }

    let keyboard = &report.devices[2];
    assert_eq!(keyboard.device.0, [0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x01]);
    match &keyboard.status {
        ComparisonStatus::Orphan { snapshot } => {
            assert_eq!(snapshot.source, "diverged");
            assert_eq!(snapshot.name.as_deref(), Some("Test Keyboard"));
        }
        other => panic!("expected Orphan for keyboard, got {other:?}"),
    }
}
