# Roadmap — post-v0

v0 (milestones 1-6) covered Linux-only read + divergence detection with a CLI. This document sketches what comes after. Milestones are numbered continuing from v0.

## v1 — write support, cross-OS read

The goal of v1 is to deliver on the problem statement's primary promise: close divergence automatically across Linux and Windows, without opening a terminal. macOS (M10) is deferred post-v1 pending a maintainer with hardware to test against — the problem statement's "all three OSes" ambition carries into v1.x or v2.

### M7. Linux write (BlueZ → BlueZ) — shipped (`7927f5b`)

The first real sync path. Reuses the existing [[source]] abstraction. Requirements lifted from the problem statement's "Goal" and "Success criteria":

- **Backup before write.** Every target device's `info` file is copied to a timestamped sibling before being replaced.
- **Dry-run flag.** `bondsync sync --dry-run` prints the diff that would be applied, writes nothing.
- **Explicit source-of-truth.** `--from <label>` is required. An mtime-based `--newest` was considered and rejected: writing the target updates its info-file mtime, so a post-sync `--newest` would misidentify the just-written target as newest. Revisit once sync preserves source mtime on the written file (or records authorship separately).
- **Service ceremony.** BlueZ caches state in `bluetoothd`; writing while it runs is unsafe. On an offline mount this is moot, but if sync ever targets the live OS, stop/start `bluetooth.service` around the write.
- **Permission handling.** `/var/lib/bluetooth/` is `0700 root:root`. Tool must either run as root or surface a clear error.
- **Idempotent.** Re-running sync on in-sync devices does nothing.

Design question to resolve: UI for "I want to sync device X but not device Y". Candidates: `--only <device-mac>...`, interactive prompt, or sync-all-with-confirmation.

### M8. Windows registry read — shipped (`0465bf0`)

Expand coverage to the second OS. Divergence detection then works Linux ↔ Windows.

- Offline NT hive parsing via `regf-rs` (chosen over `nt-hive`, which is GPL-only — incompatible with this workspace's MIT/Apache license).
- Target path: `<mount>/Windows/System32/config/SYSTEM` → `ControlSet001\Services\BTHPORT\Parameters\Keys\<adapter>\<device>`.
- Hibernation / fast-startup resolved: detect dirty hive via base-block sequence-number mismatch and refuse with an actionable message. Patching the transaction log is explicitly out of scope.

### M9. Windows write — shipped (`d1a5eb1`)

Close the Linux ↔ Windows loop. Mirror of M7 but writing into the registry hive. Backup-before-write becomes "copy the SYSTEM hive to a timestamped backup" — expensive but safe.

### M10. macOS plist read + write — deferred post-v1

No maintainer-accessible macOS install to validate against, and the APFS-from-Linux mount story (likely `apfs-fuse`, a non-code prerequisite) adds friction that isn't worth paying without a user who actually needs it. Shipping v1 without M10 rather than blocking on it. Pick back up when someone with a Mac asks or offers to test.

The design, when it happens: `com.apple.Bluetooth.plist` via the `plist` crate. Technically simpler than Windows — read is a `plist::Value::Dictionary` parse, write re-serializes and replaces, backup copies the plist file.

### M11. OS autodetection — Layers 1+2 shipped (`786e1c9`); Layer 2.5 deferred

`bondsync scan` with no arguments should Just Work: find every mounted OS install on the machine and scan them all. Plugs into the [[source]] trait — each adapter gains a `probe(mount) -> Option<Self>` method, and discovery iterates mounts × probes.

Three layers, in order of risk and value:

- **Layer 1 — auto-label a given mount.** When the user supplies a mount path, the tool inspects it to produce a friendly label instead of the current `file_name()` fallback. Replaces the ugly `"/"` and UUID labels. Probe signals:
  - Linux: `<mount>/etc/os-release` → `PRETTY_NAME`.
  - Windows: `<mount>/Windows/System32/config/SYSTEM` present.
  - macOS: `<mount>/System/Library/CoreServices/SystemVersion.plist` present.
  - Fallback: current `file_name()` logic.
- **Layer 2 — discover mounted candidates.** With no args, read `/proc/mounts` (Linux) or equivalent, filter to filesystem types that could host an OS (ext4, btrfs, xfs, ntfs, hfsplus, apfs), probe each. Scan the ones that identify. Edge cases to handle: bind mounts, btrfs subvolumes, live USB as `/`, LUKS-locked partitions, nested mounts.
- **Layer 2.5 — mount on demand via udisks2 (optional extension).** `bondsync scan --mount-all` calls udisks2 over D-Bus to mount any unmounted, OS-looking partition (polkit prompts the user for auth). Scans, then optionally unmounts on exit. Deps: `zbus` or `dbus`. Safer than Layer 3 because udisks2 handles drivers, LUKS, and permissions.

**Layer 3 (direct mounting by the tool) is explicitly rejected.** Running `lsblk` + `mount` ourselves requires root, risks corrupting partitions with buggy filesystem drivers, and offers no real benefit over Layer 2.5. Users who actually need unmounted access boot the live-USB image (M13) instead.

Open question: should Layer 2 skip the current OS's `/`, or include it? Including it means the user's live system is a source alongside offline partitions — convenient but asymmetric (every other source is cold-store, this one isn't). Likely include-with-warning.

## v2 — surface + delivery

### M12. GUI

Satisfies the problem statement's "without opening a terminal" criterion. Reuses `bondsync-core` unchanged.

- Candidate: Tauri (web frontend, Rust backend) or egui (pure Rust, native).
- Minimum surface: scan button, divergence table, per-device "sync" action with source picker, dry-run preview.
- Should ship as a single binary per OS.

### M13. Live-USB image

Resolves one of the problem statement's open questions: the "source" OS may be the one currently booted, locking its own filesystem. A live-USB image bundling `bondsync-cli` (or `bondsync-gui`) sidesteps this entirely.

- Base: minimal Arch / Alpine with GUI + Bluetooth stack.
- Includes `apfs-fuse` for M10.
- Autologin, launch GUI on boot.

## Ergonomic improvements (slot in opportunistically)

Small items worth picking up between major milestones. None block progress.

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
