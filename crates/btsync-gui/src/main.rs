#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use btsync_core::discovery::{disambiguate_labels, discover_mounts, probe, ProbedSource, SourceKind};
use btsync_core::divergence::{compare, ComparisonStatus, SourceView};
use btsync_core::model::Adapter;
use btsync_core::source::{BluezSource, KeyStoreSource, WindowsSource};
use serde::Serialize;

#[derive(Serialize, Clone)]
struct OsInstall {
    label: String,
    path: String,
    kind: String,
    device_count: usize,
}

#[derive(Serialize, Clone)]
struct PerSource {
    label: String,
    present: bool,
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

#[tauri::command]
fn scan() -> ScanReport {
    let mounts = discover_mounts();

    let mut probed: Vec<(ProbedSource, PathBuf)> = Vec::new();
    for m in &mounts {
        if let Some(p) = probe(&m.path) {
            probed.push((p, m.path.clone()));
        }
    }
    disambiguate_labels(&mut probed);

    let mut installs: Vec<OsInstall> = Vec::new();
    let mut loaded: Vec<(String, Vec<Adapter>)> = Vec::new();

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
        match src.load() {
            Ok(adapters) => {
                let device_count: usize = adapters.iter().map(|a| a.devices.len()).sum();
                installs.push(OsInstall {
                    label: p.label.clone(),
                    path: root.display().to_string(),
                    kind: match p.kind {
                        SourceKind::Bluez => "bluez".into(),
                        SourceKind::Windows => "windows".into(),
                    },
                    device_count,
                });
                loaded.push((p.label.clone(), adapters));
            }
            Err(err) => {
                return ScanReport {
                    installs,
                    devices: Vec::new(),
                    diverged_count: 0,
                    error: Some(format!("{}: {}", p.label, err)),
                };
            }
        }
    }

    let views: Vec<SourceView<'_>> = loaded
        .iter()
        .map(|(label, adapters)| SourceView { label, adapters })
        .collect();
    let report = compare(&views);

    let labels: Vec<String> = installs.iter().map(|i| i.label.clone()).collect();
    let mut devices: Vec<DeviceRow> = Vec::new();
    let mut diverged_count = 0usize;

    for dc in &report.devices {
        let mut per_source: Vec<PerSource> = labels
            .iter()
            .map(|l| PerSource {
                label: l.clone(),
                present: false,
            })
            .collect();

        let (status, newest, name, present_sources) = match &dc.status {
            ComparisonStatus::InSync { snapshots } => (
                "in_sync",
                None,
                snapshots.iter().find_map(|s| s.name.clone()),
                snapshots.iter().map(|s| s.source.clone()).collect::<Vec<_>>(),
            ),
            ComparisonStatus::Diverged { snapshots, newest } => {
                diverged_count += 1;
                (
                    "diverged",
                    Some(newest.clone()),
                    snapshots.iter().find_map(|s| s.name.clone()),
                    snapshots.iter().map(|s| s.source.clone()).collect::<Vec<_>>(),
                )
            }
            ComparisonStatus::Orphan { snapshot } => (
                "orphan",
                None,
                snapshot.name.clone(),
                vec![snapshot.source.clone()],
            ),
        };

        for src_label in &present_sources {
            if let Some(ps) = per_source.iter_mut().find(|p| &p.label == src_label) {
                ps.present = true;
            }
        }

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

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![scan])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
