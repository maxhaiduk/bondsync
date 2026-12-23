use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use btsync_core::bluez;
use btsync_core::discovery::{self, ProbedSource, SourceKind};
use btsync_core::divergence::{
    compare, ComparisonStatus, DeviceComparison, DeviceSnapshot, DivergenceReport, SourceView,
};
use btsync_core::model::{keys_compatible, Adapter, KeyExtras, KeyKind, MacAddr, PairingKey};
use btsync_core::source::{BluezSource, KeyStoreSource, WindowsSource};
use btsync_core::sync::{build_plan, DevicePlan, PlanInputs, SyncPlan};
use btsync_core::windows;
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
        /// If omitted, btsync auto-discovers OS installs from /proc/mounts.
        mounts: Vec<String>,
        #[arg(long, value_enum, default_value_t = Format::Table)]
        format: Format,
        /// Add a Key column with the 32-char hex key material, one per equivalence group.
        #[arg(long)]
        show_keys: bool,
    },
    /// Sync pairing keys from a chosen source into other BlueZ mounts
    Sync {
        /// Mount points. Each arg is a path, or `label=path` to override the auto-derived label.
        #[arg(required = true)]
        mounts: Vec<String>,
        /// Use the mount with this label as source of truth.
        #[arg(long, required = true)]
        from: String,
        /// Only sync these device MACs (repeatable). Defaults to all diverged devices.
        #[arg(long)]
        only: Vec<String>,
        /// Print the plan without writing anything.
        #[arg(long)]
        dry_run: bool,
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
        Command::Scan {
            mounts,
            format,
            show_keys,
        } => run_scan(mounts, format, show_keys),
        Command::Sync {
            mounts,
            from,
            only,
            dry_run,
        } => run_sync(mounts, from, only, dry_run),
    }
}

fn run_scan(mounts: Vec<String>, format: Format, show_keys: bool) -> ExitCode {
    let parsed: Vec<ParsedMount> = if mounts.is_empty() {
        match auto_discover() {
            Ok(v) => v,
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::from(2);
            }
        }
    } else {
        match mounts.into_iter().map(parse_mount).collect() {
            Ok(s) => s,
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::from(2);
            }
        }
    };

    let sources: Vec<Box<dyn KeyStoreSource>> = parsed.iter().map(parsed_to_source).collect();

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
        Format::Table => print_table(&report, show_keys),
        Format::Json => print_json(&report),
    }

    ExitCode::SUCCESS
}

struct ParsedMount {
    label: String,
    root: PathBuf,
    kind: SourceKind,
}

fn parse_mount(arg: String) -> Result<ParsedMount, String> {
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

    let Some(probed) = discovery::probe(&root) else {
        return Err(format!(
            "{}: no recognised OS store found (looked for var/lib/bluetooth and Windows/System32/config/SYSTEM)",
            root.display()
        ));
    };

    let label = label_override.unwrap_or(probed.label);
    Ok(ParsedMount {
        label,
        root,
        kind: probed.kind,
    })
}

// Zero-arg scan: read /proc/mounts, probe each candidate, keep OS installs,
// disambiguate colliding labels, warn about live-root inclusion.
fn auto_discover() -> Result<Vec<ParsedMount>, String> {
    let mounts = discovery::discover_mounts();
    let mut probed: Vec<(ProbedSource, PathBuf)> = Vec::new();
    for m in mounts {
        if let Some(p) = discovery::probe(&m.path) {
            probed.push((p, m.path));
        }
    }
    if probed.is_empty() {
        return Err(
            "no OS installs found in /proc/mounts; pass mounts explicitly \
                    (e.g. btsync scan /path/to/linux /path/to/windows)"
                .to_string(),
        );
    }
    // Live-root is included by design; warn so the user knows its keys may
    // move under us while we read.
    for (_, root) in &probed {
        if root == &PathBuf::from("/") {
            eprintln!(
                "note: scanning the live system at /; its keys may be modified while btsync runs"
            );
            break;
        }
    }
    discovery::disambiguate_labels(&mut probed);
    Ok(probed
        .into_iter()
        .map(|(p, root)| ParsedMount {
            label: p.label,
            root,
            kind: p.kind,
        })
        .collect())
}

fn parsed_to_source(p: &ParsedMount) -> Box<dyn KeyStoreSource> {
    match p.kind {
        SourceKind::Bluez => Box::new(BluezSource {
            label: p.label.clone(),
            root: p.root.clone(),
        }),
        SourceKind::Windows => Box::new(WindowsSource {
            label: p.label.clone(),
            root: p.root.clone(),
        }),
    }
}

fn print_table(report: &DivergenceReport, show_keys: bool) {
    let mut table = Table::new();
    table.load_preset(UTF8_FULL);
    let mut header = vec!["Adapter", "Device", "Name", "Status", "Keys", "Sources"];
    if show_keys {
        header.push("Key");
    }
    table.set_header(header);
    for dc in &report.devices {
        table.add_row(row_for(dc, show_keys));
    }
    println!("{table}");
}

fn print_json(report: &DivergenceReport) {
    let json = JsonReport {
        devices: report.devices.iter().map(json_device).collect(),
    };
    println!("{}", serde_json::to_string_pretty(&json).unwrap());
}

fn row_for(dc: &DeviceComparison, show_keys: bool) -> Vec<String> {
    let adapter = dc.adapter.to_string();
    let device = dc.device.to_string();
    let (snapshots, status): (&[DeviceSnapshot], String) = match &dc.status {
        ComparisonStatus::InSync { snapshots } => (snapshots.as_slice(), "in-sync".to_string()),
        ComparisonStatus::Diverged { snapshots, .. } => (
            snapshots.as_slice(),
            format!("DIVERGED ({})", render_key_groups(snapshots)),
        ),
        ComparisonStatus::Orphan { snapshot } => (
            std::slice::from_ref(snapshot),
            format!("orphan ({})", snapshot.source),
        ),
    };

    let name = render_name(snapshots);
    let keys = render_keys(snapshots);
    let sources = snapshots
        .iter()
        .map(|s| s.source.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    let mut row = vec![adapter, device, name, status, keys, sources];
    if show_keys {
        row.push(render_key_hex(snapshots));
    }
    row
}

// Group snapshots by key-compatibility. A snapshot joins a group only if it's
// compatible with every member, since `keys_compatible` is not transitive
// across None extras.
fn group_by_compat(snapshots: &[DeviceSnapshot]) -> Vec<Vec<&DeviceSnapshot>> {
    let mut groups: Vec<Vec<&DeviceSnapshot>> = Vec::new();
    for snap in snapshots {
        let slot = groups
            .iter_mut()
            .find(|g| g.iter().all(|m| keys_compatible(&m.keys, &snap.keys)));
        match slot {
            Some(g) => g.push(snap),
            None => groups.push(vec![snap]),
        }
    }
    groups
}

// For each key kind present in any snapshot, show one 32-char hex per
// equivalence group, groups separated by " | ". Lines ordered by kind.
fn render_key_hex(snapshots: &[DeviceSnapshot]) -> String {
    let groups = group_by_compat(snapshots);
    const ORDER: [KeyKind; 4] = [
        KeyKind::LinkKey,
        KeyKind::LongTermKey,
        KeyKind::PeripheralLongTermKey,
        KeyKind::IdentityResolvingKey,
    ];
    let mut present: BTreeSet<u8> = BTreeSet::new();
    for s in snapshots {
        for k in &s.keys {
            present.insert(k.kind as u8);
        }
    }
    let mut lines = Vec::new();
    for kind in ORDER.iter().filter(|k| present.contains(&(**k as u8))) {
        let values: Vec<String> = groups
            .iter()
            .filter_map(|g| g[0].keys.iter().find(|k| k.kind == *kind))
            .map(|k| hex_upper(&k.value))
            .collect();
        if !values.is_empty() {
            lines.push(format!("{kind}: {}", values.join(" | ")));
        }
    }
    lines.join("\n")
}

// For a diverged device, group source labels by key equality and join groups
// with " | ": "nixos=ubuntu | windows" reads as "nixos and ubuntu hold the
// same key; windows differs." Within a group, labels are kept in snapshot order.
fn render_key_groups(snapshots: &[DeviceSnapshot]) -> String {
    group_by_compat(snapshots)
        .into_iter()
        .map(|g| {
            g.iter()
                .map(|s| s.source.as_str())
                .collect::<Vec<_>>()
                .join("=")
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn render_name(snapshots: &[DeviceSnapshot]) -> String {
    let mut distinct: Vec<&str> = Vec::new();
    for s in snapshots {
        if let Some(n) = s.name.as_deref() {
            if !n.is_empty() && !distinct.contains(&n) {
                distinct.push(n);
            }
        }
    }
    distinct.join(" / ")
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

fn run_sync(mounts: Vec<String>, from: String, only: Vec<String>, dry_run: bool) -> ExitCode {
    let parsed: Vec<ParsedMount> = match mounts.into_iter().map(parse_mount).collect() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };

    let only_macs: Vec<MacAddr> = match only
        .iter()
        .map(|s| MacAddr::from_str(s).map_err(|_| s.clone()))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(v) => v,
        Err(bad) => {
            eprintln!("--only: {bad:?} is not a valid MAC address");
            return ExitCode::from(2);
        }
    };

    let sources: Vec<Box<dyn KeyStoreSource>> = parsed.iter().map(parsed_to_source).collect();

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

    let labels: Vec<String> = parsed.iter().map(|p| p.label.clone()).collect();
    let inputs = PlanInputs {
        report: &report,
        source: &from,
        only: if only_macs.is_empty() {
            None
        } else {
            Some(&only_macs)
        },
        all_labels: &labels,
    };
    let (plan, warnings) = match build_plan(inputs) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(2);
        }
    };
    for w in &warnings {
        eprintln!("warning: {}", w.message);
    }

    // Index mounts by label for target lookup.
    let mount_by_label: std::collections::BTreeMap<&str, &ParsedMount> =
        parsed.iter().map(|p| (p.label.as_str(), p)).collect();

    if dry_run {
        if plan.entries.is_empty() {
            println!("nothing to sync");
        } else {
            println!("DRY RUN - no changes written");
            print_plan_table(&plan, &mount_by_label, None);
        }
        return ExitCode::SUCCESS;
    }

    // Live-root refusal is BlueZ-only: the Windows partition is always offline
    // from this process (dirty-hive check catches the equivalent case there).
    let mut target_labels: BTreeSet<&str> = BTreeSet::new();
    for entry in &plan.entries {
        target_labels.insert(entry.target.as_str());
    }
    for label in &target_labels {
        let Some(mount) = mount_by_label.get(label) else {
            eprintln!("internal: target {label} not found among mounts");
            return ExitCode::from(2);
        };
        if matches!(mount.kind, SourceKind::Bluez) {
            match bluez::is_live_root(&mount.root) {
                Ok(true) => {
                    eprintln!(
                        "refusing to write to the running system at {}; \
mount the target partition read-write at another path, \
or use the live-USB image (M13) once it ships",
                        mount.root.display()
                    );
                    return ExitCode::from(2);
                }
                Ok(false) => {}
                Err(err) => {
                    eprintln!("{label}: {err}");
                    return ExitCode::from(2);
                }
            }
        }
    }

    let now = SystemTime::now();
    // Per-entry backup path (BlueZ writes one file per device; Windows writes
    // the whole hive once per target, so all entries for that target share
    // the same backup path).
    let mut backups: Vec<(usize, PathBuf)> = Vec::new();
    let mut failures: Vec<String> = Vec::new();

    // BlueZ targets: write per-entry.
    for (i, entry) in plan.entries.iter().enumerate() {
        let mount = mount_by_label.get(entry.target.as_str()).unwrap();
        if !matches!(mount.kind, SourceKind::Bluez) {
            continue;
        }
        let info_path = bluez::device_info_path(&mount.root, entry.adapter, entry.device);
        match bluez::write_device_info(&info_path, &entry.keys, now) {
            Ok(backup) => backups.push((i, backup)),
            Err(err) => {
                failures.push(format!("{} -> {}: {}", entry.device, entry.target, err));
            }
        }
    }

    // Windows targets: group entries by target label, one hive write per group.
    let mut by_windows_target: std::collections::BTreeMap<&str, Vec<(usize, &DevicePlan)>> =
        std::collections::BTreeMap::new();
    for (i, entry) in plan.entries.iter().enumerate() {
        let mount = mount_by_label.get(entry.target.as_str()).unwrap();
        if matches!(mount.kind, SourceKind::Windows) {
            by_windows_target
                .entry(entry.target.as_str())
                .or_default()
                .push((i, entry));
        }
    }
    for (label, group) in by_windows_target {
        let mount = mount_by_label.get(label).unwrap();
        let entries: Vec<&DevicePlan> = group.iter().map(|(_, e)| *e).collect();
        match windows::write_devices(&mount.root, &entries, now) {
            Ok(Some(backup)) => {
                for (i, _) in &group {
                    backups.push((*i, backup.clone()));
                }
            }
            Ok(None) => {
                // Idempotent: nothing to backup, rows show "unchanged".
                for (i, _) in &group {
                    backups.push((*i, PathBuf::from("<unchanged>")));
                }
            }
            Err(err) => {
                for (_, entry) in &group {
                    failures.push(format!("{} -> {}: {}", entry.device, entry.target, err));
                }
            }
        }
    }

    if plan.entries.is_empty() {
        println!("nothing to sync");
    } else {
        println!("SYNCED");
        let backup_lookup: std::collections::BTreeMap<usize, &PathBuf> =
            backups.iter().map(|(i, p)| (*i, p)).collect();
        print_plan_table(&plan, &mount_by_label, Some(&backup_lookup));
    }

    if !failures.is_empty() {
        eprintln!("\n{} failure(s):", failures.len());
        for f in &failures {
            eprintln!("  {f}");
        }
        return ExitCode::from(1);
    }

    ExitCode::SUCCESS
}

fn print_plan_table(
    plan: &SyncPlan,
    mount_by_label: &std::collections::BTreeMap<&str, &ParsedMount>,
    backups: Option<&std::collections::BTreeMap<usize, &PathBuf>>,
) {
    let mut table = Table::new();
    table.load_preset(UTF8_FULL);
    table.set_header(vec!["Device", "From", "-> Target", "Keys", "Backup path"]);
    for (i, entry) in plan.entries.iter().enumerate() {
        let device = if let Some(name) = &entry.name {
            format!("{} ({})", entry.device, name)
        } else {
            entry.device.to_string()
        };
        let keys = render_plan_keys(entry);
        let backup = match backups {
            Some(b) => b
                .get(&i)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "FAILED".to_string()),
            None => planned_backup_path(mount_by_label, entry),
        };
        table.add_row(vec![
            device,
            entry.source.clone(),
            entry.target.clone(),
            keys,
            backup,
        ]);
    }
    println!("{table}");
}

fn render_plan_keys(entry: &DevicePlan) -> String {
    let mut seen: BTreeSet<u8> = BTreeSet::new();
    let mut names: Vec<String> = Vec::new();
    for k in &entry.keys {
        if seen.insert(k.kind as u8) {
            names.push(k.kind.to_string());
        }
    }
    names.join(", ")
}

fn planned_backup_path(
    mount_by_label: &std::collections::BTreeMap<&str, &ParsedMount>,
    entry: &DevicePlan,
) -> String {
    let Some(mount) = mount_by_label.get(entry.target.as_str()) else {
        return String::new();
    };
    match mount.kind {
        SourceKind::Bluez => {
            let info = bluez::device_info_path(&mount.root, entry.adapter, entry.device);
            info.with_file_name("info.bak.<timestamp>Z")
                .display()
                .to_string()
        }
        SourceKind::Windows => {
            let hive = windows::system_hive_path(&mount.root);
            hive.with_file_name("SYSTEM.btsync-bak.<timestamp>Z")
                .display()
                .to_string()
        }
    }
}
