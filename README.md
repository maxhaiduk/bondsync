# bondsync

Cross-OS Bluetooth pairing-key sync for multi-boot laptops.

Bluetooth peripherals store a single pairing key per host MAC. If you pair a
device under Linux and then re-pair it under Windows (or Windows's Swift Pair
does it for you), the other OS silently diverges and the peripheral stops
connecting there until you re-pair again. `bondsync` reads the pairing stores
from mounted-but-offline OS installs, surfaces where they diverge, and copies
keys between them — with a backup before every write.

See [`docs/problem-statement.md`](docs/problem-statement.md) for the full
motivation and [`docs/roadmap.md`](docs/roadmap.md) for scope.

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

### Scan mounted OS installs

With no arguments, `bondsync scan` auto-discovers mounted OS installs from
`/proc/mounts` and reports per-device divergence:

```sh
bondsync scan
```

Explicit mounts, with optional labels:

```sh
bondsync scan /mnt/arch /mnt/win=Windows
```

Options:

- `--format=json` — flat JSON output for scripting.
- `--show-keys` — add a hex Key column grouped by equivalence class.

### Sync keys from a chosen source

Pick one mount as source of truth and push its keys into the others:

```sh
bondsync sync --from Windows /mnt/arch /mnt/win=Windows
```

Options:

- `--dry-run` — print the plan, write nothing.
- `--only <mac>` — restrict to specific device MACs (repeatable).

Every target has its pairing store backed up to a timestamped sibling before
being overwritten.

## Safety

- Writes refuse to touch a dirty Windows hive (hibernation / fast startup).
  Shut Windows down fully before syncing.
- `/var/lib/bluetooth/` is `0700 root:root`; run as root when the target is a
  BlueZ store.
- Writing to a BlueZ store belonging to a *running* system is not supported —
  `bondsync` targets cold/offline stores.

## License

MIT OR Apache-2.0.
