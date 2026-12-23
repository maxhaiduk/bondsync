# Changelog

All notable changes to this project will be documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- **`sync` output on empty plan.** When nothing needs syncing (e.g. all
  targets already in sync, or `--only` named an in-sync device), `btsync sync`
  now prints a single `nothing to sync` line instead of rendering an empty
  table. Applies to both dry-run and live-run paths.

## [0.1.0] — 2026-12-23

First tagged release. Covers cross-OS read and write for Linux (BlueZ) and
Windows (registry hive), with automatic detection of mounted OS installs on
Linux. Replaces the previous `0.0.0` pre-release crate versions.

### Added

- **Linux BlueZ write (M7).** `btsync sync --from <label> <mounts>...` copies
  pairing keys from a chosen source mount into other BlueZ mounts. Every target
  `info` file is backed up to a timestamped sibling before being replaced.
  `--dry-run` prints the plan without writing; `--only <mac>` restricts the
  operation to specific devices; idempotent on in-sync devices.
- **Windows SYSTEM hive read (M8).** `btsync scan` now reads
  `ControlSet001\Services\BTHPORT\Parameters\Keys\<adapter>\<device>` from an
  offline Windows SYSTEM hive via `regf-rs`. Divergence detection works
  Linux ↔ Windows. Dirty hives (hibernation / fast startup) are detected via
  base-block sequence-number mismatch and refused with an actionable error —
  patching transaction logs is out of scope.
- **Windows registry write (M9).** `btsync sync` writes into the Windows SYSTEM
  hive. Backup-before-write copies the entire hive to a timestamped sibling.
- **OS autodetection, Layers 1 + 2 (M11).**
  - Layer 1: when a mount is supplied explicitly, btsync probes it to produce a
    friendly label (Linux `PRETTY_NAME` from `/etc/os-release`, Windows via
    presence of the SYSTEM hive) instead of the raw path.
  - Layer 2: with no positional arguments, `btsync scan` reads `/proc/mounts`,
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
