# Glossary

Terms used by this tool. Entries marked **(this tool)** are our own naming; the rest are standard Bluetooth / BlueZ vocabulary.

## Adapter

The Bluetooth radio in the host. Identified by a 6-byte MAC address (e.g. `3C:58:C2:4B:EB:C2`). Each adapter has its own directory under `/var/lib/bluetooth/` and its own set of paired devices.

## BlueZ

The official Bluetooth stack on Linux — kernel modules plus the `bluetoothd` daemon. Used by every mainstream distro. Stores pairing data at `/var/lib/bluetooth/<adapter>/<device>/info`.

## BR/EDR

Classic Bluetooth (Basic Rate / Enhanced Data Rate). Legacy radio mode used by headphones, speakers, keyboards, mice. Pairing produces a **LinkKey**.

## Device

The Bluetooth peripheral — headphones, mouse, phone, etc. Identified by its own MAC address, scoped under a specific adapter's directory.

## Diverged **(this tool)**

A device whose pairing keys exist in two or more sources but do not agree — the user re-paired on one OS and the other OSes still hold the old key. Surfaced with a `newest` field pointing to the source with the most recent `mtime`.

## IdentityResolvingKey (IRK)

A 128-bit key that lets a host resolve a peripheral's rotating ("resolvable private") Bluetooth address back to a stable identity. Used for privacy-preserving LE connections, e.g. phones and wearables.

## `info` file

The per-device state file BlueZ writes at `/var/lib/bluetooth/<adapter>/<device>/info`. INI-style. Contains device name, pairing keys, and metadata. This is the tool's primary read target on Linux.

## In sync **(this tool)**

A device whose pairing keys exist in two or more sources and agree exactly. No action needed.

## KeyStoreSource **(this tool)**

The trait abstraction for "a place keys live" — one implementation per OS. Currently only `BluezSource` (Linux). Future implementations will cover Windows registry hive and macOS plist.

## LE

Bluetooth Low Energy. Modern radio mode used by LE-only peripherals (BLE sensors, some mice/keyboards, wearables). Pairing produces a **LongTermKey** and optionally an IRK.

## LinkKey

The 128-bit key for BR/EDR pairings. Stored in BlueZ as the `[LinkKey]` section of the `info` file.

## LongTermKey (LTK)

The 128-bit key for LE pairings, used by the central (typically the host). Stored in BlueZ as `[LongTermKey]`. Companion fields: `EDiv`, `Rand`, `Authenticated`, `EncSize`.

## Orphan **(this tool)**

A device that exists in only one source. Not necessarily an error — the user may simply not have paired that device on the other OSes yet. Surfaced so the user can decide whether to copy it over.

## PeripheralLongTermKey

The LE LTK stored on the peripheral side of the pairing (when the host is the peripheral). Older BlueZ versions named this `[SlaveLongTermKey]`; we normalize both to `PeripheralLongTermKey`.

## Source **(this tool)**

A single OS's pairing-key store, exposed through a `KeyStoreSource` implementation. Each scan involves one or more sources, each with a short human-readable label (e.g. `nixos`, `ubuntu`).
