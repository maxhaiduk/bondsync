# Problem statement — Bluetooth multi-OS key sync tool

## Context

Modern laptops routinely run multiple OSes (Linux distros, Windows, macOS) on the same hardware, sharing one Bluetooth adapter. Bluetooth pairing keys are stored per-host in each OS's own private store (Linux: `/var/lib/bluetooth/`; Windows: `HKLM\...\BTHPORT\Parameters\Keys`; macOS: `com.apple.Bluetooth.plist`). The paired peripheral stores a single key per host MAC — so whichever OS most recently paired owns the current key, and the other OSes silently diverge.

## User pain

Each time a device is re-paired or Windows's Swift Pair intervenes, the user must:

1. Manually figure out which OS has the fresh key.
2. Shut down the "source" OS cleanly.
3. Boot a second OS, mount the source OS's partition, locate the right adapter/device paths, hand-copy keys in the right format, fix ownership/perms, restart the Bluetooth service.
4. Repeat for every remaining OS.
5. Hope nothing clobbers it before the next reboot cycle.

Existing tools are partial:

- **`bt-dualboot`** — Linux `/var/lib/bluetooth` → Windows registry, one direction only, one Linux at a time, CLI only.
- **Weywot-style guides** — fully manual, error-prone, no safety net.
- **No tool** covers Linux ↔ Linux, Windows → Linux, or anything involving macOS.

## Goal

A single tool that:

1. **Reads** Bluetooth pairing keys from any supported OS's offline store (Linux BlueZ, Windows registry hive, macOS plist).
2. **Writes** them to any other supported OS's offline store, with platform-correct format, ownership, perms, and service ceremony.
3. **Presents** the user with a clear per-device, per-OS view of which keys exist, their timestamps, and where they diverge.
4. **Syncs** with explicit source-of-truth selection or last-write-wins by timestamp, always behind a dry-run + auto-backup gate.

## Success criteria

- A user with ≥2 OSes installed can bring all of them into sync for a paired device in under 60 seconds and without opening a terminal.
- Zero manual knowledge of key file paths, registry hives, chown, or service management is required.
- Divergence is detected and surfaced automatically on launch, not hunted for.
- No sync operation can brick an OS: every write is preceded by a backup of the target store, and dry-run output is available.

## Non-goals

- Live/online sync (requires a running OS; tool operates on cold stores only).
- Pairing new devices (BlueZ/Windows/macOS already handle that).
- Syncing non-pairing state (audio profiles, connection preferences, codec choices).
- Supporting every exotic Linux Bluetooth stack — target BlueZ 5.x on standard distros first.
- Cloud sync, telemetry, auto-update.

## Open questions

- Windows store access requires the Windows partition to be cleanly shut down (no hibernation / fast startup). Should the tool detect and refuse, or offer to patch the hibernate file?
- Should the tool run from a live USB environment (useful when the "source" OS is the one currently booted but its filesystem is in use)?
- How to handle adapter MAC changes (replaced wifi/BT card) — treat as a migration flow or out of scope?
