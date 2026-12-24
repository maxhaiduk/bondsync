# bondsync

Cross-OS Bluetooth pairing-key sync for multi-boot laptops.

Bluetooth peripherals store a single pairing key per host MAC. If you pair a
device under Linux and then re-pair it under Windows (or Windows's Swift Pair
does it for you), the other OS silently diverges and the peripheral stops
connecting there until you re-pair again. `bondsync` reads the pairing stores
from mounted-but-offline OS installs, surfaces where they diverge, and copies
keys between them — with a backup before every write.

## Status

**v0.1 — Linux + Windows, read + write.**

| OS      | Read | Write |
| ------- | :--: | :---: |
| Linux (BlueZ)   | ✅ | ✅ |
| Windows (SYSTEM hive) | ✅ | ✅ |
| macOS (plist)   | — | — |

macOS support is deferred post-v1 pending a maintainer with hardware.

## Install

Requires Rust 1.91+.

```sh
cargo build --release
# binary ends up at target/release/bondsync
```

## Usage

`bondsync` needs root to read and write BlueZ stores (`/var/lib/bluetooth/`
is `0700 root:root`) and to read offline Windows SYSTEM hives on their
original mounts — run every subcommand under `sudo`.

### Scan mounted OS installs

With no arguments, `bondsync scan` auto-discovers mounted OS installs from
`/proc/mounts` and reports per-device divergence:

```sh
bondsync scan
```

Explicit mounts, with optional labels:

```sh
bondsync scan /mnt/arch Windows=/mnt/win
```

Options:

- `--format=json` — flat JSON output for scripting.
- `--show-keys` — add a hex Key column grouped by equivalence class.

### Sync keys from a chosen source

Pick one mount as source of truth and push its keys into the others:

```sh
bondsync sync --from Windows /mnt/arch Windows=/mnt/win
```

Options:

- `--dry-run` — print the plan, write nothing.
- `--only <mac>` — restrict to specific device MACs (repeatable).

Every target has its pairing store backed up to a timestamped sibling before
being overwritten.

### Interactive TUI

`bondsync tui [MOUNTS...]` wraps the full scan → pick source → select
devices → preview → apply flow in a terminal UI. It accepts the same
`label=path` / bare-path mount args as `scan`, with auto-discovery when
none are given. Diverged devices are pre-checked; every write is preceded
by a dry-run preview and a timestamped backup.

From a checkout, `make tui` builds unprivileged and runs the binary under
`sudo`.

## Safety

- Writes refuse to touch a dirty Windows hive (hibernation / fast startup).
  Shut Windows down fully before syncing.
- Writing to a BlueZ store belonging to a *running* system is not supported —
  `bondsync` targets cold/offline stores.

## License

MIT OR Apache-2.0.
