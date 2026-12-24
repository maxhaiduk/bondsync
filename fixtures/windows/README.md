# Synthetic Windows SYSTEM hive fixtures

`Windows/System32/config/SYSTEM` here is a minimal hive crafted with
`regf-rs`, not a dump from a real install. It contains only
`ControlSet001\Services\BTHPORT\Parameters\Keys` with one classic-BT device
(value) and one BLE device (subkey with LTK, KeyLength, ERand, EDIV).

To regenerate both this fixture and `../windows-diverged/`:

    cargo run -p bondsync-core --example gen_windows_fixtures

The generator lives at
`crates/bondsync-core/examples/gen_windows_fixtures.rs`.

Device/adapter MACs and key material mirror `fixtures/sample/` so divergence
tests compare like with like. The classic link key in `windows-diverged/`
differs from the one in `windows/` (and from the BlueZ sample) to exercise
the diverged path.
