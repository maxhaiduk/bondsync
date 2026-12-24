# TUI design

A terminal UI as the stable alternative to `bondsync-gui`. The Tauri/webkit
stack is fragile on this tool's natural turf (root via pkexec, Wayland/NVIDIA,
NixOS library paths); a TUI removes the entire graphics stack, runs as
`sudo bondsync tui`, and builds with the system toolchain.

## Decisions

- Lives as a `bondsync tui` subcommand in `bondsync-cli` (shared crate, one
  binary) — not a fourth crate.
- Same flow as the GUI: scan → pick source → select devices → preview → apply.
- Live-root awareness: a persistent `(live /)` tag next to the source label in
  the status bar and picker, instead of a one-time warning.
- Same semantic palette as the GUI (yellow = diverged/warn, green = ok,
  red = absent/fail); must degrade acceptably on 16-color terminals.

## Main screen

```
┌ bondsync ──────────────────────────────────────────────────────────────┐
│ ⚠ 2 devices need syncing          source: NixOS → Ubuntu, Win 10 Home  │
├─────────────────────────────────────────────────────────────────────────┤
│  NEEDS SYNC (2)                                                        │
│▸[x] MX Master 3     A0:5A:5E:54:AE:9F   diverged   N● U○ W●            │
│ [x] Soundcore Q35   E8:EE:CC:5C:42:C7   diverged   N● U● W●            │
│                                                                         │
│  NO ACTION NEEDED (1)                                                  │
│ ──  AirPods         D4:90:9C:11:22:33   in sync    N● U● W●            │
│                                                                         │
├─────────────────────────────────────────────────────────────────────────┤
│ j/k move  space select  enter details  s source  r rescan  S sync  q   │
└─────────────────────────────────────────────────────────────────────────┘
```

Devices are grouped by status (needs sync first), with per-source presence
dots abbreviated by OS initial. Checkboxes appear only on diverged devices.

## Details (enter on a row — inline drawer)

```
│▸[x] MX Master 3     A0:5A:5E:54:AE:9F   diverged   N● U○ W●            │
│      NixOS          LinkKey 8C3C38D3…   modified Dec 23, 21:14         │
│      Ubuntu         not paired                                         │
│      Win 10 Home    LinkKey D1D6C718…   modified Dec 23, 21:21         │
│      newest copy: Win 10 Home                                          │
```

## Source picker (`s` — popup)

```
            ┌ Sync from ──────────────┐
            │ ▸ NixOS        (live /) │
            │   Ubuntu                │
            │   Win 10 Home           │
            └─────────────────────────┘
```

## Sync preview (`S` — modal over dimmed list)

```
      ┌ Sync preview — nothing written yet ────────────────────┐
      │ A0:5A:5E:54:AE:9F  MX Master 3    NixOS → Ubuntu       │
      │   LinkKey            backup: info.bak.20261224-131402  │
      │ A0:5A:5E:54:AE:9F  MX Master 3    NixOS → Win 10 Home  │
      │   LinkKey            backup: SYSTEM.bak.20261224-…     │
      │                                                        │
      │ Each target is backed up before being overwritten.     │
      │                       [ y apply ]  [ esc cancel ]      │
      └────────────────────────────────────────────────────────┘
```

`y` applies, `esc` cancels. Results reuse the same modal with a ✓/=/✕ icon
per entry (written / unchanged / failed); any key dismisses and triggers a
rescan.

## Keybindings

| Key     | Action                                   |
| ------- | ---------------------------------------- |
| j/k, ↓/↑ | move selection                          |
| space   | toggle device checkbox (diverged only)   |
| enter   | expand/collapse detail drawer            |
| s       | open source picker                       |
| r       | rescan                                   |
| S       | open sync preview                        |
| y / esc | confirm / dismiss modal                  |
| q       | quit                                     |
