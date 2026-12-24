# Implementation plan — v0

Companion to [problem-statement.md](problem-statement.md). Captures the v0 scope, architecture, and milestone order agreed before implementation starts.

## v0 scope

- **Read-only**, Linux BlueZ only.
- **CLI frontend**, with `bondsync-core` kept as a pure library so alternate renderers (e.g. the TUI subcommand) sit on top unchanged.
- Target: given two or more mounted Linux partitions, detect and surface Bluetooth pairing-key divergence per adapter/device.
- Explicitly out of v0: any write path, Windows registry, macOS plist, live/online sync.

## Language and toolchain

- **Rust**, stable channel, pinned via `rust-toolchain.toml`.
- Single-binary distribution across Linux/Windows/macOS is a stated end-goal; Rust's offline parsing crates for Windows hive (`nt-hive`) and macOS plist (`plist`) are first-class, so the v0 Linux work compounds instead of being thrown away.

## Repository layout

Cargo workspace at repo root:

```
Cargo.toml                    ← workspace
crates/
  bondsync-core/                ← pure library, no stdout I/O
    src/
      lib.rs
      model.rs                ← MacAddr, Adapter, Device, PairingKey, KeyKind
      source.rs               ← trait KeyStoreSource (BlueZ / Windows / macOS impls)
      bluez/
        mod.rs                ← pub fn scan(root: &Path) -> Result<Vec<Adapter>>
        discovery.rs          ← walk <root>/var/lib/bluetooth/<adapter>/<device>/
        info_parser.rs        ← parse the INI `info` file
      divergence.rs           ← compare N stores → DivergenceReport
      error.rs                ← thiserror
  bondsync-cli/                 ← thin bin
    src/main.rs               ← clap + comfy-table
fixtures/
  nixos/var/lib/bluetooth/... ← anonymized real captures
  ubuntu/...
tests/                        ← integration tests against fixtures
```

Separation rule: `bondsync-core` returns plain data structures. All formatting lives in `bondsync-cli`. Alternate renderers reuse `bondsync-core` unchanged.

## Core types

```rust
pub struct MacAddr([u8; 6]);

pub enum KeyKind {
    LinkKey,                  // [LinkKey]                BR/EDR legacy
    LongTermKey,              // [LongTermKey]            LE central
    PeripheralLongTermKey,    // [PeripheralLongTermKey] / legacy [SlaveLongTermKey]
    IdentityResolvingKey,     // [IdentityResolvingKey]
}

pub struct PairingKey {
    pub kind: KeyKind,
    pub value: [u8; 16],
    pub extras: KeyExtras,    // EDiv/Rand/Authenticated/EncSize/PINLength as applicable
}

pub struct Device {
    pub mac: MacAddr,
    pub name: Option<String>,
    pub keys: Vec<PairingKey>,
    pub mtime: SystemTime,    // from info file mtime; v0 timestamp source
}

pub struct Adapter {
    pub mac: MacAddr,
    pub devices: Vec<Device>,
}

pub trait KeyStoreSource {
    fn label(&self) -> &str;              // "nixos", "ubuntu"
    fn load(&self) -> Result<Vec<Adapter>>;
}
```

## Divergence logic

Given N labeled sources, build a map `(adapter_mac, device_mac) → Vec<(source_label, Device)>`. For each device present in ≥2 sources, compare the set of `PairingKey`s by `(kind, value, extras)`:

- `InSync` — all sources agree on all keys.
- `Diverged { per_source_keys, newest_source }` — same `KeyKind`, different values, or key missing in some sources.
- `Orphan { source, device }` — device only present in one source.

`newest_source` is derived from `Device.mtime`; used later by the write path's "last-write-wins" mode.

## BlueZ `info` file notes

- INI format. Hex keys are uppercase, no separators.
- Section name changed across BlueZ versions: `[SlaveLongTermKey]` → `[PeripheralLongTermKey]`. Normalize at parse time to `KeyKind::PeripheralLongTermKey`.
- Timestamp lives in file mtime, not inside the file. Assumed preserved across ext4/NTFS/exFAT mounts; document this assumption at the `mtime` field.
- Ignore non-key sections (`[General]` apart from `Name`, `[ConnectionParameters]`, `[DeviceID]`) in v0.

## CLI shape (v0)

```
bondsync scan <mount1> [<mount2> ...] [--format=table|json]
```

`<mountN>` is the root of a mounted partition (e.g. `/mnt/nixos`, `/mnt/ubuntu`); the tool appends `/var/lib/bluetooth/` internally.

## Dependencies

- `rust-ini` — INI parser
- `clap` — CLI
- `comfy-table` — table rendering
- `thiserror` — error types
- `serde` + `serde_json` — JSON output format

## Milestone order

1. Workspace skeleton + `bondsync-core` with `model.rs` and `error.rs`. Compiles, no logic.
2. `info_parser.rs` + unit tests against hand-written fixture strings.
3. `discovery.rs` + `bluez::scan` + integration test against one anonymized fixture tree.
4. `divergence.rs` + tests with two fixture trees that diverge.
5. `bondsync-cli` with `scan` subcommand and table output.
6. Workflow for validating the parser against real data — see below. (Original plan — committing anonymized real captures — was dropped: the committed value over synthetic fixtures is small, and anonymization mistakes are permanent on a public repo.)

## Validating against real data

- Dump real BlueZ trees into `fixtures/local/`, which is gitignored. This is the only place real MACs or key material belongs.
- Example: `sudo cp -a /var/lib/bluetooth fixtures/local/nixos/var/lib/`.
- Run `make run ARGS="scan ./fixtures/local/nixos ./fixtures/local/ubuntu"` to exercise the full pipeline on real data.
- If a real file exposes a parse bug or unfamiliar structure, distill the *shape* (not the real values) into a new synthetic unit test under `info_parser.rs` and commit that test. The real file stays local.

## Open questions (deferred past v0)

From the problem statement, still open:

- Windows store access requires a cleanly shut-down Windows partition (no hibernation / fast startup). Detect and refuse, or offer to patch the hibernate file?
- Should the tool run from a live USB environment?
- Adapter MAC changes (replaced wifi/BT card) — migration flow, or out of scope?

Not blocking v0.
