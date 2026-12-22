use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use btsync_core::divergence::{
    compare, ComparisonStatus, DeviceComparison, DeviceSnapshot, DivergenceReport, SourceView,
};
use btsync_core::model::{Adapter, KeyExtras, KeyKind, PairingKey};
use btsync_core::source::{BluezSource, KeyStoreSource, WindowsSource};
use clap::{Parser, Subcommand, ValueEnum};
use comfy_table::presets::UTF8_FULL;
use comfy_table::Table;
use serde::Serialize;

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
        /// Mount points to scan. Each arg is a path, or `label=path` to override the auto-derived label.
        #[arg(required = true)]
        mounts: Vec<String>,
        #[arg(long, value_enum, default_value_t = Format::Table)]
        format: Format,
    },
}

#[derive(Copy, Clone, ValueEnum)]
enum Format {
    Table,
    Json,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Scan { mounts, format } => run_scan(mounts, format),
    }
}

fn run_scan(mounts: Vec<String>, format: Format) -> ExitCode {
    let sources: Vec<Box<dyn KeyStoreSource>> = match mounts.into_iter().map(parse_source).collect()
    {
        Ok(s) => s,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };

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

    match format {
        Format::Table => print_table(&report),
        Format::Json => print_json(&report),
    }

    ExitCode::SUCCESS
}

fn parse_source(arg: String) -> Result<Box<dyn KeyStoreSource>, String> {
    let (label_override, root) = if let Some((label, path)) = arg.split_once('=') {
        if label.is_empty() {
            return Err(format!("empty label in {arg:?}"));
        }
        if path.is_empty() {
            return Err(format!("empty path in {arg:?}"));
        }
        (Some(label.to_string()), PathBuf::from(path))
    } else {
        (None, PathBuf::from(&arg))
    };

    let has_bluez = root.join("var/lib/bluetooth").is_dir();
    let has_windows = root.join("Windows/System32/config/SYSTEM").is_file();

    let kind = match (has_bluez, has_windows) {
        (true, true) => {
            eprintln!(
                "warning: {} looks like both a BlueZ and a Windows mount; using BlueZ",
                root.display()
            );
            SourceKind::Bluez
        }
        (true, false) => SourceKind::Bluez,
        (false, true) => SourceKind::Windows,
        (false, false) => {
            return Err(format!(
                "{}: no recognised OS store found (looked for var/lib/bluetooth and Windows/System32/config/SYSTEM)",
                root.display()
            ));
        }
    };

    let label = label_override.unwrap_or_else(|| {
        root.file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string_lossy().into_owned())
    });

    Ok(match kind {
        SourceKind::Bluez => Box::new(BluezSource { label, root }),
        SourceKind::Windows => Box::new(WindowsSource { label, root }),
    })
}

enum SourceKind {
    Bluez,
    Windows,
}

fn print_table(report: &DivergenceReport) {
    let mut table = Table::new();
    table.load_preset(UTF8_FULL);
    table.set_header(vec![
        "Adapter", "Device", "Name", "Status", "Keys", "Sources",
    ]);
    for dc in &report.devices {
        table.add_row(row_for(dc));
    }
    println!("{table}");
}

fn print_json(report: &DivergenceReport) {
    let json = JsonReport {
        devices: report.devices.iter().map(json_device).collect(),
    };
    println!("{}", serde_json::to_string_pretty(&json).unwrap());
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
        .map(|k| k.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Serialize)]
struct JsonReport<'a> {
    devices: Vec<JsonDevice<'a>>,
}

#[derive(Serialize)]
struct JsonDevice<'a> {
    adapter: String,
    device: String,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    newest: Option<&'a str>,
    snapshots: Vec<JsonSnapshot<'a>>,
}

#[derive(Serialize)]
struct JsonSnapshot<'a> {
    source: &'a str,
    name: Option<&'a str>,
    mtime_epoch_secs: u64,
    keys: Vec<JsonKey>,
}

#[derive(Serialize)]
struct JsonKey {
    kind: String,
    value: String,
    extras: JsonExtras,
}

#[derive(Serialize)]
struct JsonExtras {
    #[serde(skip_serializing_if = "Option::is_none")]
    authenticated: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enc_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ediv: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rand: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pin_length: Option<u32>,
}

fn json_device(dc: &DeviceComparison) -> JsonDevice<'_> {
    let (status, newest, snapshots): (&'static str, Option<&str>, &[DeviceSnapshot]) = match &dc
        .status
    {
        ComparisonStatus::InSync { snapshots } => ("in_sync", None, snapshots.as_slice()),
        ComparisonStatus::Diverged { snapshots, newest } => {
            ("diverged", Some(newest.as_str()), snapshots.as_slice())
        }
        ComparisonStatus::Orphan { snapshot } => ("orphan", None, std::slice::from_ref(snapshot)),
    };

    JsonDevice {
        adapter: dc.adapter.to_string(),
        device: dc.device.to_string(),
        status,
        newest,
        snapshots: snapshots.iter().map(json_snapshot).collect(),
    }
}

fn json_snapshot(s: &DeviceSnapshot) -> JsonSnapshot<'_> {
    JsonSnapshot {
        source: &s.source,
        name: s.name.as_deref(),
        mtime_epoch_secs: epoch_secs(s.mtime),
        keys: s.keys.iter().map(json_key).collect(),
    }
}

fn json_key(k: &PairingKey) -> JsonKey {
    JsonKey {
        kind: k.kind.to_string(),
        value: hex_upper(&k.value),
        extras: json_extras(&k.extras),
    }
}

fn json_extras(e: &KeyExtras) -> JsonExtras {
    JsonExtras {
        authenticated: e.authenticated,
        enc_size: e.enc_size,
        ediv: e.ediv,
        rand: e.rand,
        pin_length: e.pin_length,
    }
}

fn hex_upper(bytes: &[u8; 16]) -> String {
    let mut s = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write;
        write!(&mut s, "{b:02X}").expect("write to String");
    }
    s
}

fn epoch_secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
