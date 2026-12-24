use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::model::{keys_compatible, Adapter, MacAddr, PairingKey};

pub struct SourceView<'a> {
    pub label: &'a str,
    pub adapters: &'a [Adapter],
}

#[derive(Debug)]
pub struct DeviceSnapshot {
    pub source: String,
    pub name: Option<String>,
    pub keys: Vec<PairingKey>,
    pub mtime: SystemTime,
}

#[derive(Debug)]
pub enum ComparisonStatus {
    InSync {
        snapshots: Vec<DeviceSnapshot>,
    },
    Diverged {
        snapshots: Vec<DeviceSnapshot>,
        newest: String,
    },
    Orphan {
        snapshot: DeviceSnapshot,
    },
}

#[derive(Debug)]
pub struct DeviceComparison {
    pub adapter: MacAddr,
    pub device: MacAddr,
    pub status: ComparisonStatus,
}

#[derive(Debug)]
pub struct DivergenceReport {
    pub devices: Vec<DeviceComparison>,
}

pub fn compare(views: &[SourceView<'_>]) -> DivergenceReport {
    let mut grouped: BTreeMap<([u8; 6], [u8; 6]), Vec<DeviceSnapshot>> = BTreeMap::new();

    for view in views {
        for adapter in view.adapters {
            for device in &adapter.devices {
                let mut keys = device.keys.clone();
                keys.sort_by(|a, b| (a.kind as u8, a.value).cmp(&(b.kind as u8, b.value)));
                let snapshot = DeviceSnapshot {
                    source: view.label.to_string(),
                    name: device.name.clone(),
                    keys,
                    mtime: device.mtime,
                };
                grouped
                    .entry((adapter.mac.0, device.mac.0))
                    .or_default()
                    .push(snapshot);
            }
        }
    }

    let mut devices = Vec::with_capacity(grouped.len());
    for ((adapter_bytes, device_bytes), snapshots) in grouped {
        let status = if snapshots.len() == 1 {
            let mut iter = snapshots.into_iter();
            ComparisonStatus::Orphan {
                snapshot: iter.next().expect("len == 1"),
            }
        } else {
            // All-pairs (not adjacent-pair) because `keys_compatible` is
            // not transitive: A ~ B and B ~ C do not imply A ~ C.
            let all_agree = snapshots.iter().enumerate().all(|(i, a)| {
                snapshots[i + 1..]
                    .iter()
                    .all(|b| keys_compatible(&a.keys, &b.keys))
            });
            if all_agree {
                ComparisonStatus::InSync { snapshots }
            } else {
                let newest = pick_newest(&snapshots);
                ComparisonStatus::Diverged { snapshots, newest }
            }
        };
        devices.push(DeviceComparison {
            adapter: MacAddr(adapter_bytes),
            device: MacAddr(device_bytes),
            status,
        });
    }

    DivergenceReport { devices }
}

// Tie-break rationale: fixture files written in a single git checkout share mtime,
// so ties are common. Lexicographic smallest label gives deterministic output.
fn pick_newest(snapshots: &[DeviceSnapshot]) -> String {
    let mut best: &DeviceSnapshot = &snapshots[0];
    for snap in &snapshots[1..] {
        if snap.mtime > best.mtime || (snap.mtime == best.mtime && snap.source < best.source) {
            best = snap;
        }
    }
    best.source.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Device, KeyExtras, KeyKind};
    use std::time::Duration;

    fn mac(bytes: [u8; 6]) -> MacAddr {
        MacAddr(bytes)
    }

    fn key(kind: KeyKind, value: u8) -> PairingKey {
        PairingKey {
            kind,
            value: [value; 16],
            extras: KeyExtras::default(),
        }
    }

    fn device(mac_bytes: [u8; 6], name: &str, keys: Vec<PairingKey>, offset: u64) -> Device {
        Device {
            mac: mac(mac_bytes),
            name: Some(name.to_string()),
            keys,
            mtime: SystemTime::UNIX_EPOCH + Duration::from_secs(offset),
        }
    }

    fn adapter(mac_bytes: [u8; 6], devices: Vec<Device>) -> Adapter {
        Adapter {
            mac: mac(mac_bytes),
            devices,
        }
    }

    const ADAPTER_A: [u8; 6] = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
    const ADAPTER_B: [u8; 6] = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06];
    const DEV_1: [u8; 6] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
    const DEV_2: [u8; 6] = [0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC];
    const DEV_3: [u8; 6] = [0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x01];

    #[test]
    fn two_sources_agree_is_in_sync() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x11)],
                10,
            )],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x11)],
                20,
            )],
        )];
        let report = compare(&[
            SourceView {
                label: "a",
                adapters: &a,
            },
            SourceView {
                label: "b",
                adapters: &b,
            },
        ]);
        assert_eq!(report.devices.len(), 1);
        match &report.devices[0].status {
            ComparisonStatus::InSync { snapshots } => {
                assert_eq!(snapshots.len(), 2);
                assert_eq!(snapshots[0].source, "a");
                assert_eq!(snapshots[1].source, "b");
            }
            other => panic!("expected InSync, got {other:?}"),
        }
    }

    #[test]
    fn different_key_order_still_in_sync() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x11), key(KeyKind::LongTermKey, 0x22)],
                10,
            )],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LongTermKey, 0x22), key(KeyKind::LinkKey, 0x11)],
                20,
            )],
        )];
        let report = compare(&[
            SourceView {
                label: "a",
                adapters: &a,
            },
            SourceView {
                label: "b",
                adapters: &b,
            },
        ]);
        match &report.devices[0].status {
            ComparisonStatus::InSync { snapshots } => {
                assert_eq!(snapshots[0].keys[0].kind, KeyKind::LinkKey);
                assert_eq!(snapshots[1].keys[0].kind, KeyKind::LinkKey);
            }
            other => panic!("expected InSync, got {other:?}"),
        }
    }

    #[test]
    fn different_value_is_diverged_newest_by_mtime() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x11)],
                10,
            )],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x22)],
                500,
            )],
        )];
        let report = compare(&[
            SourceView {
                label: "a",
                adapters: &a,
            },
            SourceView {
                label: "b",
                adapters: &b,
            },
        ]);
        match &report.devices[0].status {
            ComparisonStatus::Diverged { snapshots, newest } => {
                assert_eq!(snapshots.len(), 2);
                assert_eq!(newest, "b");
            }
            other => panic!("expected Diverged, got {other:?}"),
        }
    }

    #[test]
    fn extra_key_in_one_source_is_diverged() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x11)],
                10,
            )],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x11), key(KeyKind::LongTermKey, 0x22)],
                20,
            )],
        )];
        let report = compare(&[
            SourceView {
                label: "a",
                adapters: &a,
            },
            SourceView {
                label: "b",
                adapters: &b,
            },
        ]);
        match &report.devices[0].status {
            ComparisonStatus::Diverged { newest, .. } => assert_eq!(newest, "b"),
            other => panic!("expected Diverged, got {other:?}"),
        }
    }

    #[test]
    fn missing_extras_on_one_side_is_in_sync() {
        // BlueZ carries Authenticated / PINLength extras; Windows has no
        // analogue and reads back None. Same key material + None-vs-Some on
        // extras must be in-sync, not diverged.
        let bluez_key = PairingKey {
            kind: KeyKind::LinkKey,
            value: [0x42; 16],
            extras: KeyExtras {
                authenticated: Some(0),
                enc_size: None,
                ediv: None,
                rand: None,
                pin_length: Some(0),
            },
        };
        let windows_key = PairingKey {
            kind: KeyKind::LinkKey,
            value: [0x42; 16],
            extras: KeyExtras::default(),
        };
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "thing", vec![bluez_key], 10)],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "thing", vec![windows_key], 20)],
        )];
        let report = compare(&[
            SourceView {
                label: "bluez",
                adapters: &a,
            },
            SourceView {
                label: "windows",
                adapters: &b,
            },
        ]);
        match &report.devices[0].status {
            ComparisonStatus::InSync { .. } => {}
            other => panic!("expected InSync, got {other:?}"),
        }
    }

    #[test]
    fn three_way_with_none_wildcard_in_middle_still_diverged() {
        // Guards against non-transitive compatibility: bluez_a has Some(0),
        // windows has None, bluez_b has Some(1). Pairwise: a~win, win~b; but
        // a and b genuinely disagree. All-pairs check must catch it.
        let mk_bluez = |auth: u32| PairingKey {
            kind: KeyKind::LinkKey,
            value: [0x42; 16],
            extras: KeyExtras {
                authenticated: Some(auth),
                enc_size: None,
                ediv: None,
                rand: None,
                pin_length: None,
            },
        };
        let windows_key = PairingKey {
            kind: KeyKind::LinkKey,
            value: [0x42; 16],
            extras: KeyExtras::default(),
        };
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "thing", vec![mk_bluez(0)], 10)],
        )];
        let w = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "thing", vec![windows_key], 20)],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "thing", vec![mk_bluez(1)], 30)],
        )];
        let report = compare(&[
            SourceView {
                label: "a",
                adapters: &a,
            },
            SourceView {
                label: "w",
                adapters: &w,
            },
            SourceView {
                label: "b",
                adapters: &b,
            },
        ]);
        match &report.devices[0].status {
            ComparisonStatus::Diverged { .. } => {}
            other => panic!("expected Diverged, got {other:?}"),
        }
    }

    #[test]
    fn single_source_is_orphan() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x11)],
                10,
            )],
        )];
        let b: Vec<Adapter> = vec![];
        let report = compare(&[
            SourceView {
                label: "a",
                adapters: &a,
            },
            SourceView {
                label: "b",
                adapters: &b,
            },
        ]);
        assert_eq!(report.devices.len(), 1);
        match &report.devices[0].status {
            ComparisonStatus::Orphan { snapshot } => assert_eq!(snapshot.source, "a"),
            other => panic!("expected Orphan, got {other:?}"),
        }
    }

    #[test]
    fn report_is_sorted_by_adapter_then_device() {
        let a = vec![
            adapter(
                ADAPTER_B,
                vec![device(DEV_2, "d2", vec![key(KeyKind::LinkKey, 1)], 1)],
            ),
            adapter(
                ADAPTER_A,
                vec![
                    device(DEV_3, "d3", vec![key(KeyKind::LinkKey, 1)], 1),
                    device(DEV_1, "d1", vec![key(KeyKind::LinkKey, 1)], 1),
                ],
            ),
        ];
        let report = compare(&[SourceView {
            label: "a",
            adapters: &a,
        }]);
        let pairs: Vec<_> = report
            .devices
            .iter()
            .map(|d| (d.adapter.0, d.device.0))
            .collect();
        assert_eq!(
            pairs,
            vec![(ADAPTER_B, DEV_2), (ADAPTER_A, DEV_1), (ADAPTER_A, DEV_3)]
        );
    }

    #[test]
    fn diverged_tiebreak_picks_lexicographically_smallest_label() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x11)],
                42,
            )],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![key(KeyKind::LinkKey, 0x22)],
                42,
            )],
        )];
        let report = compare(&[
            SourceView {
                label: "zulu",
                adapters: &a,
            },
            SourceView {
                label: "alpha",
                adapters: &b,
            },
        ]);
        match &report.devices[0].status {
            ComparisonStatus::Diverged { newest, .. } => assert_eq!(newest, "alpha"),
            other => panic!("expected Diverged, got {other:?}"),
        }
    }

    #[test]
    fn three_sources_all_agree_is_in_sync() {
        let make = |t| {
            vec![adapter(
                ADAPTER_A,
                vec![device(DEV_1, "thing", vec![key(KeyKind::LinkKey, 0x11)], t)],
            )]
        };
        let a = make(1);
        let b = make(2);
        let c = make(3);
        let report = compare(&[
            SourceView {
                label: "a",
                adapters: &a,
            },
            SourceView {
                label: "b",
                adapters: &b,
            },
            SourceView {
                label: "c",
                adapters: &c,
            },
        ]);
        match &report.devices[0].status {
            ComparisonStatus::InSync { snapshots } => assert_eq!(snapshots.len(), 3),
            other => panic!("expected InSync, got {other:?}"),
        }
    }

    #[test]
    fn snapshots_keys_are_sorted_in_output() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_1,
                "thing",
                vec![
                    key(KeyKind::IdentityResolvingKey, 0x33),
                    key(KeyKind::LinkKey, 0x11),
                    key(KeyKind::LongTermKey, 0x22),
                ],
                10,
            )],
        )];
        let report = compare(&[SourceView {
            label: "a",
            adapters: &a,
        }]);
        match &report.devices[0].status {
            ComparisonStatus::Orphan { snapshot } => {
                let kinds: Vec<_> = snapshot.keys.iter().map(|k| k.kind).collect();
                assert_eq!(
                    kinds,
                    vec![
                        KeyKind::LinkKey,
                        KeyKind::LongTermKey,
                        KeyKind::IdentityResolvingKey,
                    ]
                );
            }
            other => panic!("expected Orphan, got {other:?}"),
        }
    }
}
