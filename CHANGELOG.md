# Changelog

All notable changes to this project will be documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **TUI subcommand (M13).** `bondsync tui [MOUNTS...]` opens a terminal UI
  for the full scan → pick source → select devices → preview → apply flow.
  Accepts the same `label=path` / bare-path mount args as `scan`, with
  auto-discovery when none are given. Devices are grouped into NEEDS SYNC /
  NO ACTION NEEDED / ONLY ON ONE SOURCE; all diverged devices are pre-checked.
  Inline detail drawer (enter), source picker (s), sync preview (S), results
  modal (enter to apply, any key to dismiss), rescan (r), 80×20 minimum-size
  guard. Per-source scan failures are non-fatal and shown in the status bar.

- **GUI sync flow (M12).** `bondsync-gui` can now close divergence, not just
  report it: a source picker (when more than one OS install is detected),
  per-device checkboxes in the details drawer, and a Sync button that shows a
  dry-run preview (device → target, key kinds, planned backup path) before
  anything is written. Confirming applies the plan via the same core logic as
  the CLI and reports per-entry results (written + backup path / unchanged /
  failed).

### Changed

- **GUI: device-first layout.** The device list is now the main body of the
  window instead of a collapsed "Details" drawer: diverged devices are grouped
  on top with pre-checked sync boxes, in-sync and single-OS devices sit dimmed
  below, and the Sync button shows a live selection count. Clicking a row
  expands per-OS detail (key kinds with a truncated hex prefix, modified time,
  newest copy). This also fixes the Sync button staying disabled until the
  drawer was opened.

- **Live-root writes allowed while bluetoothd is stopped.** Syncing into the
  running system's BlueZ store is refused only if a `bluetoothd` process is
  detected; with the Bluetooth service stopped (`systemctl stop bluetooth`)
  the write proceeds, since the daemon re-reads the store on its next start.
  The refusal message now says how to proceed.
- **Sync apply logic moved into `bondsync-core`.** The write orchestration
  (live-root refusal, per-device BlueZ writes, grouped Windows hive writes,
  backups) moved from the CLI into `bondsync_core::sync::apply`, so the CLI and
  GUI share one implementation. CLI behavior is unchanged.

- **`sync` output on empty plan.** When nothing needs syncing (e.g. all
  targets already in sync, or `--only` named an in-sync device), `bondsync sync`
  now prints a single `nothing to sync` line instead of rendering an empty
  table. Applies to both dry-run and live-run paths.

## [0.1.0] — 2026-12-23

First tagged release. Covers cross-OS read and write for Linux (BlueZ) and
Windows (registry hive), with automatic detection of mounted OS installs on
Linux. Replaces the previous `0.0.0` pre-release crate versions.

### Added

- **Linux BlueZ write (M7).** `bondsync sync --from <label> <mounts>...` copies
  pairing keys from a chosen source mount into other BlueZ mounts. Every target
  `info` file is backed up to a timestamped sibling before being replaced.
  `--dry-run` prints the plan without writing; `--only <mac>` restricts the
  operation to specific devices; idempotent on in-sync devices.
- **Windows SYSTEM hive read (M8).** `bondsync scan` now reads
  `ControlSet001\Services\BTHPORT\Parameters\Keys\<adapter>\<device>` from an
  offline Windows SYSTEM hive via `regf-rs`. Divergence detection works
  Linux ↔ Windows. Dirty hives (hibernation / fast startup) are detected via
  base-block sequence-number mismatch and refused with an actionable error —
  patching transaction logs is out of scope.
- **Windows registry write (M9).** `bondsync sync` writes into the Windows SYSTEM
  hive. Backup-before-write copies the entire hive to a timestamped sibling.
- **OS autodetection, Layers 1 + 2 (M11).**
  - Layer 1: when a mount is supplied explicitly, bondsync probes it to produce a
    friendly label (Linux `PRETTY_NAME` from `/etc/os-release`, Windows via
    presence of the SYSTEM hive) instead of the raw path.
  - Layer 2: with no positional arguments, `bondsync scan` reads `/proc/mounts`,
    filters to OS-capable filesystem types, probes each, and scans the ones
    that identify.
- **`label=path` CLI syntax.** Each positional argument to `scan` / `sync`
  accepts `label=path` to override the auto-derived label.
- **`--show-keys` on scan.** Adds a hex Key column grouped by equivalence class
  so users can see which sources actually hold the same key material.
- **Sources column grouping.** Agreeing sources are collapsed with `=` in the
  output; disagreeing ones are listed separately.
- **Docs.** Added a Bluetooth audio primer (`docs/bluetooth-audio-primer.md`)
  with a worked Win 10 gaming + VoIP example, plus a glossary.

### Deferred

- **macOS plist read + write (M10).** No maintainer-accessible macOS install to
  validate against, and the APFS-from-Linux mount story adds friction not worth
  paying without a user who needs it. Design sketched in the roadmap.
- **M11 Layer 2.5 (udisks2 mount-on-demand).** Direct mounting (Layer 3) is
  explicitly rejected; udisks2-based mounting is left for a later release.

### Non-goals (restated)

Live/online sync, pairing new devices, non-pairing state (audio profiles,
codec choices), non-BlueZ Linux stacks, cloud sync / telemetry / auto-update.
