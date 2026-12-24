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

The modal spans ~90% of the terminal width so the full backup path is
visible (and copyable from the results modal); each entry takes three lines:
device/route, key kind, backup path. The timestamp placeholder renders as
`<ts>`.

```
┌ Sync preview — nothing written yet ──────────────────────────────────────┐
│ A0:5A:5E:54:AE:9F  MX Master 3   NixOS → Ubuntu                          │
│   LinkKey                                                                │
│   backup: /mnt/ubuntu/var/lib/bluetooth/…/A0:5A:5E:54:AE:9F/info.bak.<ts>│
│ A0:5A:5E:54:AE:9F  MX Master 3   NixOS → Win 10 Home                     │
│   LinkKey                                                                │
│   backup: /mnt/win/Windows/System32/config/SYSTEM.bondsync-bak.<ts>      │
│                                                                          │
│ Each target is backed up before being overwritten.                       │
│                       [ enter apply ]  [ esc cancel ]                    │
└──────────────────────────────────────────────────────────────────────────┘
```

`enter` applies, `esc` cancels. Results reuse the same modal with a ✓/=/✕ icon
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
| enter / esc | confirm / dismiss modal              |
| q       | quit                                     |

## Design addendum (UX review)

### Empty and degenerate states

**Zero sources found.** Replace the list area with a centered message; only
`r` and `q` in the hint bar.

```
┌ bondsync ─────────────────────────────────┐
│                                           │
│   No OS installs found.                   │
│   Mount your partitions and press r.      │
│                                           │
├───────────────────────────────────────────┤
│ r rescan  q quit                          │
└───────────────────────────────────────────┘
```

**Only one source.** List renders normally; the source picker still opens on
`s` with a note `(need ≥ 2 sources to sync)`; `S` is disabled.

**Zero devices.** Empty list area, status bar reads `all sources empty`,
`S` disabled.

**All in sync / nothing selected.** Pressing `S` does not open the modal;
the status bar briefly shows `nothing to sync` / `no devices selected` in
yellow.

### Error states

**Scan failure for a source** (most commonly permission denied when not
root): the failing source's error string is shown in red in the status bar
(`✕ NixOS: permission denied`); successfully scanned sources still render;
the failed source's presence dot renders as yellow `?`.

**Apply failure per-entry:** the `ApplyOutcome::Failed` error string is shown
as a full-width red line beneath the entry, aligned with the backup-path
line. If any entry failed, a red summary precedes the dismiss hint:
`1 failure — targets unchanged, backups kept`.

### Results modal

Title `Sync results` (vs `Sync preview — nothing written yet`). Icon column
2 chars: `✓ ` written (green), `= ` unchanged (default color), `✕ ` failed
(red). Written entries show the actual backup path. Footer:
`[ any key to dismiss ]`; dismissing triggers a rescan. Apply is synchronous;
input is ignored until the results render.

### Small terminals

Minimum usable size 80×20. Below that, render a centered
`terminal too small — need 80×20 (got WxH)` screen until resized (do not
exit). Truncation priority as width shrinks: device name first (ellipsis at
20 cols), then backup paths (truncate from the left); MAC addresses and
presence dots are never truncated.

### Detail drawer

One drawer open at a time; `enter` on another row moves the drawer there.
The cursor stays on device rows — `j`/`k` skip drawer lines. `enter` on the
expanded row collapses it.

### Scrolling

Vertical scrollbar on the list pane's right inner edge; cursor always kept
visible. No horizontal scrolling — truncate instead.

### Orphans

`ComparisonStatus::Orphan` (device seen on exactly one source) gets a third
group `ONLY ON ONE SOURCE (N)` below the other two: single `●`, other
sources shown as `–` (never paired, vs `○` missing key), no checkbox. Status
bar counts them separately: `⚠ 2 diverged, 1 only on one source`.
