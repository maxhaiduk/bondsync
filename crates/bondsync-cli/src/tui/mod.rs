mod app;
mod ui;

use std::io;
use std::process::ExitCode;
use std::time::SystemTime;

use bondsync_core::divergence::{compare, ComparisonStatus, SourceView};
use bondsync_core::model::MacAddr;
use bondsync_core::source::KeyStoreSource;
use bondsync_core::sync::{apply, build_plan, ApplyOutcome, Mount, PlanInputs};
use ratatui::crossterm::event::{self, Event, KeyCode};
use ratatui::crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::crossterm::ExecutableCommand;
use ratatui::prelude::CrosstermBackend;
use ratatui::Terminal;

pub use app::{App, ApplyResult, DeviceRow, Group, ResultEntry, ScanError, ScanResult};

use crate::{ParsedMount, parsed_to_source, planned_backup_path};
use app::{Modal, SnapView};

pub fn run_tui(mounts: Vec<ParsedMount>) -> ExitCode {
    if !is_tty() {
        eprintln!("bondsync tui: stdout is not a TTY");
        return ExitCode::from(1);
    }

    let mut stdout = io::stdout();
    if let Err(e) = enable_raw_mode() {
        eprintln!("bondsync tui: failed to enable raw mode: {e}");
        return ExitCode::from(1);
    }
    if let Err(e) = stdout.execute(EnterAlternateScreen) {
        let _ = disable_raw_mode();
        eprintln!("bondsync tui: failed to enter alternate screen: {e}");
        return ExitCode::from(1);
    }

    // Panic hook that restores the terminal.
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = io::stdout().execute(LeaveAlternateScreen);
        original_hook(info);
    }));

    let backend = CrosstermBackend::new(io::stdout());
    let terminal = match Terminal::new(backend) {
        Ok(t) => t,
        Err(e) => {
            let _ = disable_raw_mode();
            let _ = stdout.execute(LeaveAlternateScreen);
            eprintln!("bondsync tui: {e}");
            return ExitCode::from(1);
        }
    };

    let result = event_loop(terminal, mounts);

    let _ = disable_raw_mode();
    let _ = io::stdout().execute(LeaveAlternateScreen);

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bondsync tui: {e}");
            ExitCode::from(1)
        }
    }
}

fn event_loop(
    mut terminal: Terminal<CrosstermBackend<io::Stdout>>,
    mounts: Vec<ParsedMount>,
) -> io::Result<()> {
    let mut app = App::new();
    let scan_result = do_scan(&mounts);
    app.load_scan(scan_result);

    loop {
        terminal.draw(|f| ui::draw(f, &app))?;
        app.flash = None;

        let Event::Key(key) = event::read()? else {
            continue;
        };

        // Results modal: any key dismisses and rescans.
        if app.modal == Modal::Results {
            app.modal = Modal::None;
            let scan_result = do_scan(&mounts);
            app.load_scan(scan_result);
            continue;
        }

        // Picker modal.
        if app.modal == Modal::Picker {
            match key.code {
                KeyCode::Char('j') | KeyCode::Down => app.picker_move_down(),
                KeyCode::Char('k') | KeyCode::Up => app.picker_move_up(),
                KeyCode::Enter => app.picker_confirm(),
                KeyCode::Esc | KeyCode::Char('q') => app.modal = Modal::None,
                _ => {}
            }
            continue;
        }

        // Preview modal.
        if app.modal == Modal::Preview {
            match key.code {
                KeyCode::Enter => do_apply(&mut app, &mounts),
                KeyCode::Esc | KeyCode::Char('q') => app.modal = Modal::None,
                _ => {}
            }
            continue;
        }

        // Main screen.
        let term_height = terminal.size().map(|s| s.height as usize).unwrap_or(20);
        // 6 rows consumed by chrome (title, status, sep, sep, hints + 1 margin).
        let list_height = term_height.saturating_sub(6);

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                if app.dismiss_or_quit() {
                    break;
                }
            }
            KeyCode::Char('j') | KeyCode::Down => app.move_down(list_height),
            KeyCode::Char('k') | KeyCode::Up => app.move_up(list_height),
            KeyCode::Char(' ') => app.toggle_check(),
            KeyCode::Enter => app.toggle_drawer(list_height),
            KeyCode::Char('s') => app.open_picker(),
            KeyCode::Char('r') => {
                let scan_result = do_scan(&mounts);
                app.load_scan(scan_result);
            }
            // crossterm delivers uppercase 'S' as Char('S'); lowercase is Char('s').
            KeyCode::Char('S') => try_open_preview(&mut app, &mounts),
            _ => {}
        }
    }

    Ok(())
}

fn do_scan(mounts: &[ParsedMount]) -> ScanResult {
    let sources: Vec<Box<dyn KeyStoreSource>> = mounts.iter().map(parsed_to_source).collect();

    let mut loaded: Vec<(String, Vec<bondsync_core::model::Adapter>)> =
        Vec::with_capacity(sources.len());
    let mut scan_errors: Vec<ScanError> = Vec::new();

    for (source, mount) in sources.iter().zip(mounts.iter()) {
        match source.load() {
            Ok(adapters) => {
                // Use the display label (with live tag if applicable).
                let display_label = live_label(mount);
                loaded.push((display_label, adapters));
            }
            Err(err) => scan_errors.push(ScanError {
                label: mount.label.clone(),
                error: err.to_string(),
            }),
        }
    }

    // Source labels include both successful and failed ones, in mount order.
    let source_labels: Vec<String> = mounts.iter().map(live_label).collect();

    let views: Vec<SourceView<'_>> = loaded
        .iter()
        .map(|(label, adapters)| SourceView { label, adapters })
        .collect();
    let report = compare(&views);

    let mut devices: Vec<DeviceRow> = Vec::new();
    for dc in &report.devices {
        match &dc.status {
            ComparisonStatus::Diverged { snapshots, newest } => {
                let name = snapshots.iter().find_map(|s| s.name.clone());
                let snap_views: Vec<SnapView> = snapshots
                    .iter()
                    .map(|s| SnapView {
                        source: s.source.clone(),
                        keys: s.keys.clone(),
                        mtime: s.mtime,
                    })
                    .collect();
                devices.push(DeviceRow {
                    mac: dc.device,
                    adapter: dc.adapter,
                    name,
                    status_label: "diverged",
                    group: Group::NeedsSync,
                    checked: true,
                    snapshots: snap_views,
                    newest: Some(newest.clone()),
                });
            }
            ComparisonStatus::InSync { snapshots } => {
                let name = snapshots.iter().find_map(|s| s.name.clone());
                let snap_views: Vec<SnapView> = snapshots
                    .iter()
                    .map(|s| SnapView {
                        source: s.source.clone(),
                        keys: s.keys.clone(),
                        mtime: s.mtime,
                    })
                    .collect();
                devices.push(DeviceRow {
                    mac: dc.device,
                    adapter: dc.adapter,
                    name,
                    status_label: "in sync",
                    group: Group::NoActionNeeded,
                    checked: false,
                    snapshots: snap_views,
                    newest: None,
                });
            }
            ComparisonStatus::Orphan { snapshot } => {
                let name = snapshot.name.clone();
                let snap_view = SnapView {
                    source: snapshot.source.clone(),
                    keys: snapshot.keys.clone(),
                    mtime: snapshot.mtime,
                };
                devices.push(DeviceRow {
                    mac: dc.device,
                    adapter: dc.adapter,
                    name,
                    status_label: "orphan",
                    group: Group::OnlyOneSource,
                    checked: false,
                    snapshots: vec![snap_view],
                    newest: None,
                });
            }
        }
    }

    ScanResult {
        source_labels,
        devices,
        scan_errors,
    }
}

fn live_label(mount: &ParsedMount) -> String {
    if mount.root == std::path::Path::new("/") {
        if mount.label.contains("(live /)") {
            mount.label.clone()
        } else {
            format!("{} (live /)", mount.label)
        }
    } else {
        mount.label.clone()
    }
}

fn try_open_preview(app: &mut App, mounts: &[ParsedMount]) {
    if app.source_count() < 2 {
        app.flash = Some("need ≥ 2 sources to sync".to_string());
        return;
    }
    let selected = app.selected_devices();
    if selected.is_empty() {
        app.flash = Some("no devices selected".to_string());
        return;
    }
    let Some(source_label) = app.source_label() else {
        return;
    };
    // Strip "(live /)" suffix for the core plan API, which uses plain labels.
    let source_for_plan = strip_live_tag(source_label).to_string();

    let only_macs: Vec<MacAddr> = selected.iter().map(|d| d.mac).collect();
    let all_labels: Vec<String> = mounts.iter().map(|m| m.label.clone()).collect();

    let sources: Vec<Box<dyn KeyStoreSource>> = mounts.iter().map(parsed_to_source).collect();
    let mut loaded: Vec<(String, Vec<bondsync_core::model::Adapter>)> = Vec::new();
    for source in &sources {
        if let Ok(adapters) = source.load() {
            loaded.push((source.label().to_string(), adapters));
        }
    }
    let views: Vec<SourceView<'_>> = loaded
        .iter()
        .map(|(label, adapters)| SourceView { label, adapters })
        .collect();
    let report = compare(&views);

    let inputs = PlanInputs {
        report: &report,
        source: &source_for_plan,
        only: Some(&only_macs),
        all_labels: &all_labels,
    };
    let (plan, _warnings) = match build_plan(inputs) {
        Ok(p) => p,
        Err(e) => {
            app.flash = Some(format!("plan error: {e}"));
            return;
        }
    };

    if plan.entries.is_empty() {
        app.flash = Some("nothing to sync".to_string());
        return;
    }

    let mount_by_label: std::collections::BTreeMap<&str, &ParsedMount> =
        mounts.iter().map(|p| (p.label.as_str(), p)).collect();
    let backups: Vec<String> = plan
        .entries
        .iter()
        .map(|e| planned_backup_path(&mount_by_label, e))
        .collect();

    app.open_preview(plan, backups);
}

fn do_apply(app: &mut App, mounts: &[ParsedMount]) {
    let Some(plan) = app.plan.take() else {
        return;
    };
    let core_mounts: Vec<Mount> = mounts
        .iter()
        .map(|p| Mount {
            label: p.label.clone(),
            root: p.root.clone(),
            kind: p.kind,
        })
        .collect();

    let outcomes = match apply(&plan, &core_mounts, SystemTime::now()) {
        Ok(o) => o,
        Err(e) => {
            app.flash = Some(format!("apply error: {e}"));
            app.modal = Modal::None;
            return;
        }
    };

    let entries: Vec<ResultEntry> = plan
        .entries
        .into_iter()
        .zip(outcomes)
        .map(|(entry, outcome)| {
            let result = match outcome {
                ApplyOutcome::Written { backup } => ApplyResult::Written { backup },
                ApplyOutcome::Unchanged => ApplyResult::Unchanged,
                ApplyOutcome::Failed { error } => ApplyResult::Failed { error },
            };
            ResultEntry {
                device: entry.device,
                name: entry.name,
                source: entry.source,
                target: entry.target,
                outcome: result,
            }
        })
        .collect();

    app.open_results(entries);
}

fn strip_live_tag(label: &str) -> &str {
    label.trim_end_matches(" (live /)").trim_end()
}

fn is_tty() -> bool {
    use std::os::unix::io::AsRawFd;
    isatty_check(io::stdout().as_raw_fd())
}

fn isatty_check(fd: i32) -> bool {
    extern "C" {
        fn isatty(fd: i32) -> i32;
    }
    // Safety: isatty is a pure C function with a valid fd argument.
    unsafe { isatty(fd) != 0 }
}

#[cfg(test)]
mod fixture {
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Build a minimal BlueZ directory tree under `base_dir/subdir`.
    pub fn make_bluez_root(
        base_dir: &Path,
        subdir: &str,
        adapter_mac: &str,
        devices: &[(&str, &str, &str)], // (device_mac, name, link_key_hex)
    ) -> PathBuf {
        let root = base_dir.join(subdir);
        let adapter_dir = root.join("var/lib/bluetooth").join(adapter_mac);
        fs::create_dir_all(&adapter_dir).unwrap();
        for (device_mac, name, key_hex) in devices {
            let dev_dir = adapter_dir.join(device_mac);
            fs::create_dir_all(&dev_dir).unwrap();
            let info = format!(
                "[General]\nName={name}\n\n[LinkKey]\nKey={key_hex}\nType=4\nPINLength=0\n"
            );
            fs::write(dev_dir.join("info"), info).unwrap();
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::fixture::make_bluez_root;
    use bondsync_core::discovery::SourceKind;

    const ADAPTER_MAC: &str = "AA:BB:CC:DD:EE:FF";
    const DEVICE_MAC: &str = "11:22:33:44:55:66";
    const KEY_A: &str = "0123456789ABCDEF0123456789ABCDEF";
    const KEY_B: &str = "FEDCBA9876543210FEDCBA9876543210";

    fn make_mounts(roots: &[(std::path::PathBuf, &str)]) -> Vec<ParsedMount> {
        roots
            .iter()
            .map(|(root, label)| ParsedMount {
                label: label.to_string(),
                root: root.clone(),
                kind: SourceKind::Bluez,
            })
            .collect()
    }

    #[test]
    fn diverged_device_shows_up_in_needs_sync() {
        let tmp = tempfile::tempdir().unwrap();
        let root_a = make_bluez_root(
            tmp.path(), "a", ADAPTER_MAC,
            &[(DEVICE_MAC, "My Mouse", KEY_A)],
        );
        let root_b = make_bluez_root(
            tmp.path(), "b", ADAPTER_MAC,
            &[(DEVICE_MAC, "My Mouse", KEY_B)],
        );
        let mounts = make_mounts(&[(root_a, "NixOS"), (root_b, "Win")]);
        let result = do_scan(&mounts);

        let diverged: Vec<_> = result
            .devices
            .iter()
            .filter(|d| d.group == Group::NeedsSync)
            .collect();
        assert_eq!(diverged.len(), 1, "expected one diverged device");
        assert!(diverged[0].checked, "diverged device should be checked by default");
    }

    #[test]
    fn in_sync_device_in_no_action_group() {
        let tmp = tempfile::tempdir().unwrap();
        let root_a = make_bluez_root(
            tmp.path(), "a", ADAPTER_MAC,
            &[(DEVICE_MAC, "Mouse", KEY_A)],
        );
        let root_b = make_bluez_root(
            tmp.path(), "b", ADAPTER_MAC,
            &[(DEVICE_MAC, "Mouse", KEY_A)],
        );
        let mounts = make_mounts(&[(root_a, "A"), (root_b, "B")]);
        let result = do_scan(&mounts);

        let ok: Vec<_> = result
            .devices
            .iter()
            .filter(|d| d.group == Group::NoActionNeeded)
            .collect();
        assert_eq!(ok.len(), 1);
    }

    #[test]
    fn orphan_device_in_only_one_source_group() {
        let tmp = tempfile::tempdir().unwrap();
        let root_a = make_bluez_root(
            tmp.path(), "a", ADAPTER_MAC,
            &[(DEVICE_MAC, "Mouse", KEY_A)],
        );
        let root_b = make_bluez_root(tmp.path(), "b", ADAPTER_MAC, &[]);
        let mounts = make_mounts(&[(root_a, "A"), (root_b, "B")]);
        let result = do_scan(&mounts);

        let orphans: Vec<_> = result
            .devices
            .iter()
            .filter(|d| d.group == Group::OnlyOneSource)
            .collect();
        assert_eq!(orphans.len(), 1);
    }

    #[test]
    fn failed_source_does_not_abort_other_sources() {
        let tmp = tempfile::tempdir().unwrap();
        let root_a = make_bluez_root(
            tmp.path(), "a", ADAPTER_MAC,
            &[(DEVICE_MAC, "Mouse", KEY_A)],
        );
        let root_b = tmp.path().join("does_not_exist");

        let mounts = vec![
            ParsedMount {
                label: "A".to_string(),
                root: root_a,
                kind: SourceKind::Bluez,
            },
            ParsedMount {
                label: "B".to_string(),
                root: root_b,
                kind: SourceKind::Bluez,
            },
        ];
        let result = do_scan(&mounts);
        assert_eq!(result.scan_errors.len(), 1, "B should have a scan error");
        // A's device appears as orphan (only one source scanned successfully).
        assert_eq!(result.devices.len(), 1, "A's device should still appear");
    }
}
