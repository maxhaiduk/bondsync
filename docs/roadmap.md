# Roadmap — post-v0

v0 (milestones 1-6) covered Linux-only read + divergence detection with a CLI. This document sketches what comes after. Milestones are numbered continuing from v0.

## v1 — write support, cross-OS read

The goal of v1 is to deliver on the problem statement's primary promise: close divergence automatically, across all three OSes, without opening a terminal.

### M7. Linux write (BlueZ → BlueZ)

The first real sync path. Reuses the existing [[source]] abstraction. Requirements lifted from the problem statement's "Goal" and "Success criteria":

- **Backup before write.** Every target device's `info` file is copied to a timestamped sibling before being replaced.
- **Dry-run flag.** `btsync sync --dry-run` prints the diff that would be applied, writes nothing.
- **Explicit source-of-truth.** `--from <label>` to pick a source, or `--newest` to use `mtime`.
- **Service ceremony.** BlueZ caches state in `bluetoothd`; writing while it runs is unsafe. On an offline mount this is moot, but if sync ever targets the live OS, stop/start `bluetooth.service` around the write.
- **Permission handling.** `/var/lib/bluetooth/` is `0700 root:root`. Tool must either run as root or surface a clear error.
- **Idempotent.** Re-running sync on in-sync devices does nothing.

Design question to resolve: UI for "I want to sync device X but not device Y". Candidates: `--only <device-mac>...`, interactive prompt, or sync-all-with-confirmation.

### M8. Windows registry read

Expand coverage to the second OS. Divergence detection then works Linux ↔ Windows.

- Offline NT hive parsing via `nt-hive` (or equivalent).
- Target path: `<mount>/Windows/System32/config/SYSTEM` → `ControlSet001\Services\BTHPORT\Parameters\Keys\<adapter>\<device>`.
- Open question (restated from problem statement): hibernation / fast-startup leaves the hive locked. Decide: detect and refuse, patch the hibernate file, or document the "disable fast startup" requirement.

### M9. Windows write

Close the Linux ↔ Windows loop. Mirror of M7 but writing into the registry hive. Backup-before-write becomes "copy the SYSTEM hive to a timestamped backup" — expensive but safe.

### M10. macOS plist read + write

Third OS. `com.apple.Bluetooth.plist` via the `plist` crate. Technically simpler than Windows:

- Read: a `plist::Value::Dictionary` parse.
- Write: re-serialize and replace.
- Backup: copy the plist file.

Open question: APFS access on a cold mount from Linux. May require `apfs-fuse` — flagging as a non-code prerequisite.

## v2 — surface + delivery

### M11. GUI

Satisfies the problem statement's "without opening a terminal" criterion. Reuses `btsync-core` unchanged.

- Candidate: Tauri (web frontend, Rust backend) or egui (pure Rust, native).
- Minimum surface: scan button, divergence table, per-device "sync" action with source picker, dry-run preview.
- Should ship as a single binary per OS.

### M12. Live-USB image

Resolves one of the problem statement's open questions: the "source" OS may be the one currently booted, locking its own filesystem. A live-USB image bundling `btsync-cli` (or `btsync-gui`) sidesteps this entirely.

- Base: minimal Arch / Alpine with GUI + Bluetooth stack.
- Includes `apfs-fuse` for M10.
- Autologin, launch GUI on boot.

## Ergonomic improvements (slot in opportunistically)

Small items worth picking up between major milestones. None block progress.

- **Friendly source labels.** Current fallback for `/` and UUID automount paths is ugly. Detect `/etc/os-release` `PRETTY_NAME`, or accept `--label name=/path` syntax.
- **Per-key diff on divergence.** Current output says "diverged" but not *which* key / which bytes differ. A verbose-mode addition.
- **Flat JSON option.** Current `--format=json` is tree-shaped. A `jq`-friendlier flat variant (`one row per (device, source)`) would ease scripting.
- **Adapter MAC migration.** Open question from problem statement — hardware replacement. Low priority until someone hits it.

## Known non-goals (restated)

From the problem statement, still out of scope:

- Live/online sync (requires a running OS).
- Pairing new devices.
- Non-pairing state (audio profiles, codec choices).
- Non-BlueZ Linux stacks.
- Cloud sync, telemetry, auto-update.
