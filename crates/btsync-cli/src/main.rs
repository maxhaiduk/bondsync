use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;

use btsync_core::divergence::{
    compare, ComparisonStatus, DeviceComparison, DeviceSnapshot, SourceView,
};
use btsync_core::model::{Adapter, KeyKind};
use btsync_core::source::{BluezSource, KeyStoreSource};
use clap::{Parser, Subcommand};
use comfy_table::presets::UTF8_FULL;
use comfy_table::Table;

#[derive(Parser)]
#[command(
    name = "btsync",
    about = "Bluetooth pairing key cross-OS sync",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Scan one or more mounted partitions and show key divergence
    Scan {
        /// Mount points to scan (partition roots)
        #[arg(required = true)]
        mounts: Vec<PathBuf>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Scan { mounts } => run_scan(mounts),
    }
}

fn run_scan(mounts: Vec<PathBuf>) -> ExitCode {
    let sources: Vec<BluezSource> = mounts.into_iter().map(make_source).collect();

    let mut loaded: Vec<(String, Vec<Adapter>)> = Vec::with_capacity(sources.len());
    for source in &sources {
        match source.load() {
            Ok(adapters) => loaded.push((source.label().to_string(), adapters)),
            Err(err) => {
                eprintln!("{}: {}", source.label(), err);
                return ExitCode::from(2);
            }
        }
    }

    let views: Vec<SourceView<'_>> = loaded
        .iter()
        .map(|(label, adapters)| SourceView { label, adapters })
        .collect();

    let report = compare(&views);

    let mut table = Table::new();
    table.load_preset(UTF8_FULL);
    table.set_header(vec![
        "Adapter", "Device", "Name", "Status", "Keys", "Sources",
    ]);

    let mut has_diverged = false;
    for dc in &report.devices {
        if matches!(dc.status, ComparisonStatus::Diverged { .. }) {
            has_diverged = true;
        }
        table.add_row(row_for(dc));
    }

    println!("{table}");

    if has_diverged {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn make_source(mount: PathBuf) -> BluezSource {
    let label = mount
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| mount.to_string_lossy().into_owned());
    BluezSource { label, root: mount }
}

fn row_for(dc: &DeviceComparison) -> Vec<String> {
    let adapter = dc.adapter.to_string();
    let device = dc.device.to_string();
    let (snapshots, status): (&[DeviceSnapshot], String) = match &dc.status {
        ComparisonStatus::InSync { snapshots } => (snapshots.as_slice(), "in-sync".to_string()),
        ComparisonStatus::Diverged { snapshots, newest } => {
            (snapshots.as_slice(), format!("DIVERGED (newest: {newest})"))
        }
        ComparisonStatus::Orphan { snapshot } => (
            std::slice::from_ref(snapshot),
            format!("orphan ({})", snapshot.source),
        ),
    };

    let name = render_name(snapshots);
    let keys = render_keys(snapshots);
    let sources = snapshots
        .iter()
        .map(|s| s.source.clone())
        .collect::<Vec<_>>()
        .join(", ");

    vec![adapter, device, name, status, keys, sources]
}

fn render_name(snapshots: &[DeviceSnapshot]) -> String {
    let names: Vec<Option<&str>> = snapshots.iter().map(|s| s.name.as_deref()).collect();
    if names.iter().all(|n| n.is_none()) {
        return String::new();
    }
    let first = names[0];
    if names.iter().all(|n| *n == first) {
        return first.unwrap_or("").to_string();
    }
    names
        .iter()
        .map(|n| n.unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" / ")
}

fn render_keys(snapshots: &[DeviceSnapshot]) -> String {
    let mut present: BTreeSet<u8> = BTreeSet::new();
    for snap in snapshots {
        for k in &snap.keys {
            present.insert(k.kind as u8);
        }
    }
    const ORDER: [KeyKind; 4] = [
        KeyKind::LinkKey,
        KeyKind::LongTermKey,
        KeyKind::PeripheralLongTermKey,
        KeyKind::IdentityResolvingKey,
    ];
    ORDER
        .iter()
        .filter(|k| present.contains(&(**k as u8)))
        .map(|k| format!("{k:?}"))
        .collect::<Vec<_>>()
        .join(", ")
}
