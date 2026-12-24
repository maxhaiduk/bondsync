#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::str::FromStr;
use std::time::SystemTime;

use bondsync_core::discovery::{disambiguate_labels, discover_mounts, probe, ProbedSource, SourceKind};
use bondsync_core::divergence::{compare, ComparisonStatus, DeviceSnapshot, SourceView};
use bondsync_core::model::{Adapter, MacAddr};
use bondsync_core::source::{BluezSource, KeyStoreSource, WindowsSource};
use bondsync_core::sync::{apply, build_plan, ApplyOutcome, Mount, PlanInputs};
use bondsync_core::{bluez, windows};
use serde::Serialize;

#[derive(Serialize, Clone)]
struct OsInstall {
    label: String,
    path: String,
    kind: String,
    device_count: usize,
}

#[derive(Serialize, Clone)]
struct KeyLine {
    kind: String,
    // Truncated on purpose: full key material stays opt-in (CLI --show-keys).
    hex_prefix: String,
}

#[derive(Serialize, Clone)]
struct PerSource {
    label: String,
    present: bool,
    keys: Vec<KeyLine>,
    modified_epoch: Option<u64>,
}

#[derive(Serialize, Clone)]
struct DeviceRow {
    adapter: String,
    device: String,
    name: Option<String>,
    status: String,
    newest: Option<String>,
    per_source: Vec<PerSource>,
}

#[derive(Serialize, Clone, Default)]
struct ScanReport {
    installs: Vec<OsInstall>,
    devices: Vec<DeviceRow>,
    diverged_count: usize,
    error: Option<String>,
}

struct LoadedSources {
    mounts: Vec<Mount>,
    installs: Vec<OsInstall>,
    adapters_by_label: Vec<(String, Vec<Adapter>)>,
}

fn load_sources() -> Result<LoadedSources, String> {
    let discovered = discover_mounts();

    let mut probed: Vec<(ProbedSource, PathBuf)> = Vec::new();
    for m in &discovered {
        if let Some(p) = probe(&m.path) {
            probed.push((p, m.path.clone()));
        }
    }
    disambiguate_labels(&mut probed);

    let mut mounts: Vec<Mount> = Vec::new();
    let mut installs: Vec<OsInstall> = Vec::new();
    let mut adapters_by_label: Vec<(String, Vec<Adapter>)> = Vec::new();

    for (p, root) in &probed {
        let src: Box<dyn KeyStoreSource> = match p.kind {
            SourceKind::Bluez => Box::new(BluezSource {
                label: p.label.clone(),
                root: root.clone(),
            }),
            SourceKind::Windows => Box::new(WindowsSource {
                label: p.label.clone(),
                root: root.clone(),
            }),
        };
        let adapters = src
            .load()
            .map_err(|err| format!("{}: {}", p.label, err))?;
        let device_count: usize = adapters.iter().map(|a| a.devices.len()).sum();
        mounts.push(Mount {
            label: p.label.clone(),
            root: root.clone(),
            kind: p.kind,
        });
        installs.push(OsInstall {
            label: p.label.clone(),
            path: root.display().to_string(),
            kind: match p.kind {
                SourceKind::Bluez => "bluez".into(),
                SourceKind::Windows => "windows".into(),
            },
            device_count,
        });
        adapters_by_label.push((p.label.clone(), adapters));
    }

    Ok(LoadedSources {
        mounts,
        installs,
        adapters_by_label,
    })
}

#[tauri::command]
fn scan() -> ScanReport {
    let LoadedSources {
        installs,
        adapters_by_label: loaded,
        ..
    } = match load_sources() {
        Ok(l) => l,
        Err(error) => {
            return ScanReport {
                error: Some(error),
                ..Default::default()
            }
        }
    };

    let views: Vec<SourceView<'_>> = loaded
        .iter()
        .map(|(label, adapters)| SourceView { label, adapters })
        .collect();
    let report = compare(&views);

    let labels: Vec<String> = installs.iter().map(|i| i.label.clone()).collect();
    let mut devices: Vec<DeviceRow> = Vec::new();
    let mut diverged_count = 0usize;

    for dc in &report.devices {
        let (status, newest, snaps): (&str, Option<String>, Vec<&DeviceSnapshot>) = match &dc.status
        {
            ComparisonStatus::InSync { snapshots } => ("in_sync", None, snapshots.iter().collect()),
            ComparisonStatus::Diverged { snapshots, newest } => {
                diverged_count += 1;
                ("diverged", Some(newest.clone()), snapshots.iter().collect())
            }
            ComparisonStatus::Orphan { snapshot } => ("orphan", None, vec![snapshot]),
        };

        let name = snaps.iter().find_map(|s| s.name.clone());
        let per_source: Vec<PerSource> = labels
            .iter()
            .map(|l| match snaps.iter().find(|s| &s.source == l) {
                Some(s) => PerSource {
                    label: l.clone(),
                    present: true,
                    keys: s
                        .keys
                        .iter()
                        .map(|k| KeyLine {
                            kind: k.kind.to_string(),
                            hex_prefix: k.value[..4]
                                .iter()
                                .map(|b| format!("{b:02X}"))
                                .collect(),
                        })
                        .collect(),
                    modified_epoch: s
                        .mtime
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_secs()),
                },
                None => PerSource {
                    label: l.clone(),
                    present: false,
                    keys: Vec::new(),
                    modified_epoch: None,
                },
            })
            .collect();

        devices.push(DeviceRow {
            adapter: dc.adapter.to_string(),
            device: dc.device.to_string(),
            name,
            status: status.into(),
            newest,
            per_source,
        });
    }

    ScanReport {
        installs,
        devices,
        diverged_count,
        error: None,
    }
}

#[derive(Serialize)]
struct PlanEntry {
    device: String,
    name: Option<String>,
    source: String,
    target: String,
    keys: String,
    planned_backup: String,
}

#[derive(Serialize)]
struct PlanPreview {
    entries: Vec<PlanEntry>,
    warnings: Vec<String>,
}

#[derive(Serialize)]
struct ApplyEntry {
    device: String,
    name: Option<String>,
    target: String,
    result: String,
    detail: String,
}

fn parse_only(only: &[String]) -> Result<Vec<MacAddr>, String> {
    only.iter()
        .map(|s| MacAddr::from_str(s).map_err(|_| format!("{s:?} is not a valid MAC address")))
        .collect()
}

fn build_plan_for(
    loaded: &LoadedSources,
    source: &str,
    only_macs: &[MacAddr],
) -> Result<(bondsync_core::sync::SyncPlan, Vec<String>), String> {
    let views: Vec<SourceView<'_>> = loaded
        .adapters_by_label
        .iter()
        .map(|(label, adapters)| SourceView { label, adapters })
        .collect();
    let report = compare(&views);

    let labels: Vec<String> = loaded.mounts.iter().map(|m| m.label.clone()).collect();
    let (plan, warnings) = build_plan(PlanInputs {
        report: &report,
        source,
        only: if only_macs.is_empty() {
            None
        } else {
            Some(only_macs)
        },
        all_labels: &labels,
    })
    .map_err(|e| e.to_string())?;

    Ok((plan, warnings.into_iter().map(|w| w.message).collect()))
}

fn key_kinds(entry: &bondsync_core::sync::DevicePlan) -> String {
    let mut seen = std::collections::BTreeSet::new();
    let mut names: Vec<String> = Vec::new();
    for k in &entry.keys {
        if seen.insert(k.kind as u8) {
            names.push(k.kind.to_string());
        }
    }
    names.join(", ")
}

fn planned_backup(mounts: &[Mount], entry: &bondsync_core::sync::DevicePlan) -> String {
    let Some(mount) = mounts.iter().find(|m| m.label == entry.target) else {
        return String::new();
    };
    match mount.kind {
        SourceKind::Bluez => bluez::device_info_path(&mount.root, entry.adapter, entry.device)
            .with_file_name("info.bak.<timestamp>Z")
            .display()
            .to_string(),
        SourceKind::Windows => windows::system_hive_path(&mount.root)
            .with_file_name("SYSTEM.bondsync-bak.<timestamp>Z")
            .display()
            .to_string(),
    }
}

#[tauri::command]
fn plan_sync(source: String, only: Vec<String>) -> Result<PlanPreview, String> {
    let only_macs = parse_only(&only)?;
    let loaded = load_sources()?;
    let (plan, warnings) = build_plan_for(&loaded, &source, &only_macs)?;

    let entries = plan
        .entries
        .iter()
        .map(|e| PlanEntry {
            device: e.device.to_string(),
            name: e.name.clone(),
            source: e.source.clone(),
            target: e.target.clone(),
            keys: key_kinds(e),
            planned_backup: planned_backup(&loaded.mounts, e),
        })
        .collect();

    Ok(PlanPreview { entries, warnings })
}

#[tauri::command]
fn apply_sync(source: String, only: Vec<String>) -> Result<Vec<ApplyEntry>, String> {
    let only_macs = parse_only(&only)?;
    let loaded = load_sources()?;
    let (plan, _) = build_plan_for(&loaded, &source, &only_macs)?;

    let outcomes = apply(&plan, &loaded.mounts, SystemTime::now()).map_err(|e| e.to_string())?;

    Ok(plan
        .entries
        .iter()
        .zip(&outcomes)
        .map(|(e, o)| {
            let (result, detail) = match o {
                ApplyOutcome::Written { backup } => ("written", backup.display().to_string()),
                ApplyOutcome::Unchanged => ("unchanged", String::new()),
                ApplyOutcome::Failed { error } => ("failed", error.clone()),
            };
            ApplyEntry {
                device: e.device.to_string(),
                name: e.name.clone(),
                target: e.target.clone(),
                result: result.into(),
                detail,
            }
        })
        .collect())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![scan, plan_sync, apply_sync])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
