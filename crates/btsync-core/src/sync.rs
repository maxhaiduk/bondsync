use std::collections::{BTreeMap, BTreeSet};

use crate::divergence::{ComparisonStatus, DivergenceReport};
use crate::model::{keys_compatible, MacAddr, PairingKey};

#[derive(Debug)]
pub struct DevicePlan {
    pub adapter: MacAddr,
    pub device: MacAddr,
    pub name: Option<String>,
    pub source: String,
    pub target: String,
    pub keys: Vec<PairingKey>,
}

#[derive(Debug, Default)]
pub struct SyncPlan {
    pub entries: Vec<DevicePlan>,
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("source label {label:?} is not among the provided mounts")]
    UnknownSourceLabel { label: String },

    #[error("--only {mac}: no source contains this device (likely a typo)")]
    OnlyUnknownDevice { mac: MacAddr },

    #[error("--only {mac}: device exists in only one source ({label}); orphans are not synced")]
    OnlyOrphan { mac: MacAddr, label: String },
}

#[derive(Debug, Default)]
pub struct Warning {
    pub message: String,
}

pub struct PlanInputs<'a> {
    pub report: &'a DivergenceReport,
    pub source: &'a str,
    pub only: Option<&'a [MacAddr]>,
    pub all_labels: &'a [String],
}

/// Build the sync plan. Returns the plan plus any non-fatal warnings
/// (e.g. --only device that's already in-sync).
pub fn build_plan(inputs: PlanInputs<'_>) -> Result<(SyncPlan, Vec<Warning>), PlanError> {
    let labels: BTreeSet<&str> = inputs.all_labels.iter().map(String::as_str).collect();

    if !labels.contains(inputs.source) {
        return Err(PlanError::UnknownSourceLabel {
            label: inputs.source.to_string(),
        });
    }

    // Build an index: device-mac -> ComparisonStatus (for --only validation).
    let mut by_device: BTreeMap<[u8; 6], &ComparisonStatus> = BTreeMap::new();
    for dc in &inputs.report.devices {
        by_device.insert(dc.device.0, &dc.status);
    }

    // Validate --only.
    if let Some(onlys) = inputs.only {
        for mac in onlys {
            let Some(status) = by_device.get(&mac.0) else {
                return Err(PlanError::OnlyUnknownDevice { mac: *mac });
            };
            if let ComparisonStatus::Orphan { snapshot } = status {
                return Err(PlanError::OnlyOrphan {
                    mac: *mac,
                    label: snapshot.source.clone(),
                });
            }
        }
    }

    let only_set: Option<BTreeSet<[u8; 6]>> = inputs.only.map(|s| s.iter().map(|m| m.0).collect());

    let mut plan = SyncPlan::default();
    let mut warnings = Vec::new();

    for dc in &inputs.report.devices {
        if let Some(filter) = &only_set {
            if !filter.contains(&dc.device.0) {
                continue;
            }
        }

        match &dc.status {
            ComparisonStatus::InSync { .. } => {
                if only_set.is_some() {
                    warnings.push(Warning {
                        message: format!("--only {}: already in-sync; skipping", dc.device),
                    });
                }
            }
            ComparisonStatus::Orphan { .. } => {
                // Orphans are never synced. (--only on orphan already rejected above.)
            }
            ComparisonStatus::Diverged { snapshots, .. } => {
                // --from must appear as a snapshot for this device.
                if !snapshots.iter().any(|s| s.source == inputs.source) {
                    // The source doesn't contain this diverged device. Skip
                    // with a warning rather than erroring: that's "source
                    // missing a device the targets have", not a user mistake.
                    warnings.push(Warning {
                        message: format!(
                            "{}: source {:?} has no entry for this device; skipping",
                            dc.device, inputs.source
                        ),
                    });
                    continue;
                }
                let source_snap = snapshots
                    .iter()
                    .find(|s| s.source == inputs.source)
                    .expect("source verified to exist");

                // Targets = every other snapshot whose keys differ from source.
                for target in snapshots {
                    if target.source == inputs.source {
                        continue;
                    }
                    if keys_compatible(&target.keys, &source_snap.keys) {
                        // That target already matches source (divergence was
                        // against a third party).
                        continue;
                    }
                    plan.entries.push(DevicePlan {
                        adapter: dc.adapter,
                        device: dc.device,
                        name: source_snap.name.clone().or_else(|| target.name.clone()),
                        source: inputs.source.to_string(),
                        target: target.source.clone(),
                        keys: source_snap.keys.clone(),
                    });
                }
            }
        }
    }

    // Deterministic order: (adapter, device, target).
    plan.entries.sort_by(|a, b| {
        (a.adapter.0, a.device.0, a.target.as_str()).cmp(&(
            b.adapter.0,
            b.device.0,
            b.target.as_str(),
        ))
    });

    Ok((plan, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::divergence::{compare, SourceView};
    use crate::model::{Adapter, Device, KeyExtras, KeyKind, PairingKey};
    use std::time::{Duration, SystemTime};

    const ADAPTER_A: [u8; 6] = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
    const DEV_1: [u8; 6] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
    const DEV_2: [u8; 6] = [0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC];
    const DEV_ORPHAN: [u8; 6] = [0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x01];

    fn key(kind: KeyKind, value: u8) -> PairingKey {
        PairingKey {
            kind,
            value: [value; 16],
            extras: KeyExtras::default(),
        }
    }

    fn device(mac: [u8; 6], name: &str, keys: Vec<PairingKey>, offset: u64) -> Device {
        Device {
            mac: MacAddr(mac),
            name: Some(name.to_string()),
            keys,
            mtime: SystemTime::UNIX_EPOCH + Duration::from_secs(offset),
        }
    }

    fn adapter(mac: [u8; 6], devices: Vec<Device>) -> Adapter {
        Adapter {
            mac: MacAddr(mac),
            devices,
        }
    }

    #[test]
    fn from_label_builds_plan_for_diverged_only() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![
                device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x11)], 10),
                device(DEV_2, "mo", vec![key(KeyKind::LongTermKey, 0x22)], 10),
            ],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![
                // DEV_1 diverges, DEV_2 matches.
                device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x99)], 20),
                device(DEV_2, "mo", vec![key(KeyKind::LongTermKey, 0x22)], 20),
            ],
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
        let labels = vec!["a".to_string(), "b".to_string()];
        let (plan, warns) = build_plan(PlanInputs {
            report: &report,
            source: "a",
            only: None,
            all_labels: &labels,
        })
        .unwrap();
        assert!(warns.is_empty());
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(plan.entries[0].device.0, DEV_1);
        assert_eq!(plan.entries[0].source, "a");
        assert_eq!(plan.entries[0].target, "b");
        assert_eq!(plan.entries[0].keys[0].value, [0x11; 16]);
    }

    #[test]
    fn unknown_from_label_errors() {
        let a = vec![adapter(ADAPTER_A, vec![])];
        let report = compare(&[SourceView {
            label: "a",
            adapters: &a,
        }]);
        let labels = vec!["a".to_string()];
        let err = build_plan(PlanInputs {
            report: &report,
            source: "nope",
            only: None,
            all_labels: &labels,
        })
        .unwrap_err();
        assert!(matches!(err, PlanError::UnknownSourceLabel { .. }));
    }

    #[test]
    fn orphans_are_never_synced() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![
                device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x11)], 10),
                device(DEV_ORPHAN, "kb", vec![key(KeyKind::LinkKey, 0xAA)], 10),
            ],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x99)], 20)],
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
        let labels = vec!["a".to_string(), "b".to_string()];
        let (plan, _) = build_plan(PlanInputs {
            report: &report,
            source: "a",
            only: None,
            all_labels: &labels,
        })
        .unwrap();
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(plan.entries[0].device.0, DEV_1);
    }

    #[test]
    fn only_filters_devices() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![
                device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x11)], 10),
                device(DEV_2, "mo", vec![key(KeyKind::LongTermKey, 0x22)], 10),
            ],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![
                device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x99)], 20),
                device(DEV_2, "mo", vec![key(KeyKind::LongTermKey, 0x88)], 20),
            ],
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
        let labels = vec!["a".to_string(), "b".to_string()];
        let only = [MacAddr(DEV_1)];
        let (plan, _) = build_plan(PlanInputs {
            report: &report,
            source: "a",
            only: Some(&only),
            all_labels: &labels,
        })
        .unwrap();
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(plan.entries[0].device.0, DEV_1);
    }

    #[test]
    fn only_in_sync_device_warns() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x11)], 10)],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x11)], 20)],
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
        let labels = vec!["a".to_string(), "b".to_string()];
        let only = [MacAddr(DEV_1)];
        let (plan, warns) = build_plan(PlanInputs {
            report: &report,
            source: "a",
            only: Some(&only),
            all_labels: &labels,
        })
        .unwrap();
        assert!(plan.entries.is_empty());
        assert_eq!(warns.len(), 1);
        assert!(warns[0].message.contains("in-sync"));
    }

    #[test]
    fn only_unknown_device_errors() {
        let a = vec![adapter(ADAPTER_A, vec![])];
        let report = compare(&[SourceView {
            label: "a",
            adapters: &a,
        }]);
        let labels = vec!["a".to_string()];
        let only = [MacAddr([0xBE, 0xEF, 0, 0, 0, 0])];
        let err = build_plan(PlanInputs {
            report: &report,
            source: "a",
            only: Some(&only),
            all_labels: &labels,
        })
        .unwrap_err();
        assert!(matches!(err, PlanError::OnlyUnknownDevice { .. }));
    }

    #[test]
    fn only_orphan_errors() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(
                DEV_ORPHAN,
                "kb",
                vec![key(KeyKind::LinkKey, 0xAA)],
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
        let labels = vec!["a".to_string(), "b".to_string()];
        let only = [MacAddr(DEV_ORPHAN)];
        let err = build_plan(PlanInputs {
            report: &report,
            source: "a",
            only: Some(&only),
            all_labels: &labels,
        })
        .unwrap_err();
        match err {
            PlanError::OnlyOrphan { mac, .. } => assert_eq!(mac.0, DEV_ORPHAN),
            e => panic!("expected OnlyOrphan, got {e:?}"),
        }
    }

    #[test]
    fn in_sync_devices_never_in_plan() {
        let a = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x11)], 10)],
        )];
        let b = vec![adapter(
            ADAPTER_A,
            vec![device(DEV_1, "hp", vec![key(KeyKind::LinkKey, 0x11)], 20)],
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
        let labels = vec!["a".to_string(), "b".to_string()];
        let (plan, _) = build_plan(PlanInputs {
            report: &report,
            source: "a",
            only: None,
            all_labels: &labels,
        })
        .unwrap();
        assert!(plan.entries.is_empty());
    }
}
