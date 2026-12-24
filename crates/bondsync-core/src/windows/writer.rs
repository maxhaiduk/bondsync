use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use regf_rs::{Hive, RegValue};

use crate::error::{Error, Result};
use crate::model::{keys_compatible, KeyKind, MacAddr, PairingKey};
use crate::sync::DevicePlan;
use crate::windows::{check_clean_hive, dirty_hive_error, parse_bthport};

const BTHPORT: &str = "ControlSet001\\Services\\BTHPORT\\Parameters\\Keys";

pub fn system_hive_path(root: &Path) -> PathBuf {
    root.join("Windows/System32/config/SYSTEM")
}

pub fn backup_suffix(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (year, month, day, hour, minute, second) = civil_from_epoch(secs);
    format!("SYSTEM.bondsync-bak.{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

pub fn backup_path_for(root: &Path, now: SystemTime) -> PathBuf {
    system_hive_path(root).with_file_name(backup_suffix(now))
}

/// Writes all `entries` for a single Windows mount in one hive load/save.
///
/// Returns `Some(backup_path)` if the hive was mutated, `None` if every
/// entry was already in sync (idempotent: no backup, no write).
pub fn write_devices(
    root: &Path,
    entries: &[&DevicePlan],
    now: SystemTime,
) -> Result<Option<PathBuf>> {
    let hive_path = system_hive_path(root);
    let bytes = fs::read(&hive_path).map_err(|source| Error::Io {
        path: hive_path.clone(),
        source,
    })?;

    // Dirty-hive check is the "live Windows" refusal for this platform:
    // if Windows is hibernated or ran fast-startup we must not touch it.
    check_clean_hive(&bytes, &hive_path)?;

    let mut hive = Hive::from_bytes(bytes).map_err(|e| Error::Parse {
        path: hive_path.clone(),
        message: e.to_string(),
    })?;
    if hive.is_dirty() {
        return Err(dirty_hive_error(&hive_path));
    }

    // Idempotence: if every entry's keys already match the on-disk state,
    // skip backup and skip rewriting the hive.
    let current = current_key_index(&hive, &hive_path)?;
    if entries.iter().all(|e| already_in_sync(&current, e)) {
        return Ok(None);
    }

    // Backup BEFORE mutating on disk. If the copy fails, abort without touching
    // the primary hive.
    let backup_path = hive_path.with_file_name(backup_suffix(now));
    fs::copy(&hive_path, &backup_path).map_err(|source| map_write_err(&backup_path, source))?;

    for entry in entries {
        apply_entry(&mut hive, entry)?;
    }

    let new_bytes = hive.to_bytes();
    let tmp_path = hive_path.with_file_name("SYSTEM.bondsync-tmp");
    fs::write(&tmp_path, &new_bytes).map_err(|source| map_write_err(&tmp_path, source))?;
    fs::rename(&tmp_path, &hive_path).map_err(|source| map_write_err(&hive_path, source))?;

    Ok(Some(backup_path))
}

type KeyIndex = BTreeMap<([u8; 6], [u8; 6]), Vec<PairingKey>>;

/// Model-level index of `(adapter, device) -> keys` for the loaded hive.
fn current_key_index(hive: &Hive, hive_path: &Path) -> Result<KeyIndex> {
    let adapters = parse_bthport(hive).map_err(|e| Error::Parse {
        path: hive_path.to_path_buf(),
        message: e.to_string(),
    })?;
    let mut out = BTreeMap::new();
    for a in adapters {
        for d in a.devices {
            out.insert((a.mac.0, d.mac.0), d.keys);
        }
    }
    Ok(out)
}

fn already_in_sync(current: &KeyIndex, entry: &DevicePlan) -> bool {
    match current.get(&(entry.adapter.0, entry.device.0)) {
        Some(existing) => keys_compatible(existing, &entry.keys),
        None => false,
    }
}

fn apply_entry(hive: &mut Hive, entry: &DevicePlan) -> Result<()> {
    // Ensure BTHPORT and the adapter key exist. `create_key` is a no-op on
    // an already-present path.
    hive.create_key(BTHPORT).map_err(reg_to_parse)?;
    let adapter_path = format!("{BTHPORT}\\{}", mac_to_12hex(entry.adapter));
    hive.create_key(&adapter_path).map_err(reg_to_parse)?;

    let device_name = mac_to_12hex(entry.device);
    let device_path = format!("{adapter_path}\\{device_name}");

    let has_link_key = entry.keys.iter().any(|k| k.kind == KeyKind::LinkKey);
    let has_ltk = entry.keys.iter().any(|k| k.kind == KeyKind::LongTermKey);
    let has_irk = entry
        .keys
        .iter()
        .any(|k| k.kind == KeyKind::IdentityResolvingKey);

    if has_link_key {
        // Classic device: REG_BINARY value on the adapter key.
        // Byte-order invariant: the device-MAC value name is produced by the
        // same lowercase-12-hex encoding that `parse_mac_12hex` consumes on
        // read; the 16-byte link key is stored verbatim. Round-trip is
        // covered by the unit tests in this module.
        let link = entry
            .keys
            .iter()
            .find(|k| k.kind == KeyKind::LinkKey)
            .expect("checked");
        // Stale removal: if a BLE subkey for this device exists, strip its
        // key material so the device reflects only what the source has.
        clear_ble_subkey(hive, &device_path)?;
        hive.set_value(
            &adapter_path,
            &device_name,
            RegValue::Binary(link.value.to_vec()),
        )
        .map_err(reg_to_parse)?;
    } else {
        // BLE device: subkey + values. Stale removal: drop any existing
        // classic REG_BINARY on the adapter for this MAC.
        let _ = hive.delete_value(&adapter_path, &device_name);
        hive.create_key(&device_path).map_err(reg_to_parse)?;
        apply_ble_values(hive, &device_path, entry.keys.as_slice(), has_ltk, has_irk)?;
    }
    Ok(())
}

fn apply_ble_values(
    hive: &mut Hive,
    device_path: &str,
    keys: &[PairingKey],
    has_ltk: bool,
    has_irk: bool,
) -> Result<()> {
    if has_ltk {
        let ltk = keys
            .iter()
            .find(|k| k.kind == KeyKind::LongTermKey)
            .expect("checked");
        hive.set_value(device_path, "LTK", RegValue::Binary(ltk.value.to_vec()))
            .map_err(reg_to_parse)?;
        if let Some(enc) = ltk.extras.enc_size {
            hive.set_value(device_path, "KeyLength", RegValue::Dword(enc))
                .map_err(reg_to_parse)?;
        } else {
            let _ = hive.delete_value(device_path, "KeyLength");
        }
        if let Some(rand) = ltk.extras.rand {
            hive.set_value(device_path, "ERand", RegValue::Qword(rand))
                .map_err(reg_to_parse)?;
        } else {
            let _ = hive.delete_value(device_path, "ERand");
        }
        if let Some(ediv) = ltk.extras.ediv {
            hive.set_value(device_path, "EDIV", RegValue::Dword(ediv))
                .map_err(reg_to_parse)?;
        } else {
            let _ = hive.delete_value(device_path, "EDIV");
        }
    } else {
        for name in ["LTK", "KeyLength", "ERand", "EDIV"] {
            let _ = hive.delete_value(device_path, name);
        }
    }

    if has_irk {
        let irk = keys
            .iter()
            .find(|k| k.kind == KeyKind::IdentityResolvingKey)
            .expect("checked");
        hive.set_value(device_path, "IRK", RegValue::Binary(irk.value.to_vec()))
            .map_err(reg_to_parse)?;
    } else {
        let _ = hive.delete_value(device_path, "IRK");
    }
    Ok(())
}

// regf-rs 0.1 has no `delete_key`, so stale BLE removal strips the subkey's
// key material instead. The parser skips subkeys whose values round-trip to
// empty, so the device no longer appears as BLE.
fn clear_ble_subkey(hive: &mut Hive, device_path: &str) -> Result<()> {
    for name in ["LTK", "KeyLength", "ERand", "EDIV", "IRK"] {
        let _ = hive.delete_value(device_path, name);
    }
    Ok(())
}

fn mac_to_12hex(mac: MacAddr) -> String {
    let mut s = String::with_capacity(12);
    for b in mac.0 {
        use std::fmt::Write;
        write!(&mut s, "{b:02x}").expect("write to String");
    }
    s
}

fn reg_to_parse(e: regf_rs::RegError) -> Error {
    Error::Parse {
        path: PathBuf::new(),
        message: format!("regf: {e}"),
    }
}

fn map_write_err(path: &Path, source: io::Error) -> Error {
    match source.kind() {
        io::ErrorKind::PermissionDenied => Error::Permission {
            path: path.to_path_buf(),
            source,
        },
        _ => Error::Io {
            path: path.to_path_buf(),
            source,
        },
    }
}

// Convert unix epoch seconds to civil date (UTC). Good for years 1970..9999.
fn civil_from_epoch(secs: u64) -> (u32, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let secs_of_day = secs % 86_400;
    let hour = (secs_of_day / 3600) as u32;
    let minute = ((secs_of_day % 3600) / 60) as u32;
    let second = (secs_of_day % 60) as u32;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (y + if m <= 2 { 1 } else { 0 }) as u32;
    (year, m, d, hour, minute, second)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{KeyExtras, KeyKind, MacAddr, PairingKey};
    use crate::sync::DevicePlan;
    use crate::windows::hive_parser::parse_bthport;
    use std::time::Duration;
    use tempfile::TempDir;

    const ADAPTER: [u8; 6] = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
    const CLASSIC_DEV: [u8; 6] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
    const BLE_DEV: [u8; 6] = [0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC];
    const LINK_KEY_OLD: [u8; 16] = [0x11; 16];
    const LINK_KEY_NEW: [u8; 16] = [0xAB; 16];
    const LTK: [u8; 16] = [0xFE; 16];
    const IRK: [u8; 16] = [0xA5; 16];

    fn mac_hex(mac: [u8; 6]) -> String {
        mac.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Mirrors `windows::hive_parser::tests::build_test_hive` without reaching
    /// into another module's private `#[cfg(test)]` namespace.
    fn build_fixture_hive(link_key: [u8; 16]) -> Hive {
        let mut hive = Hive::new_empty("ROOT");
        hive.create_key(BTHPORT).unwrap();
        let adapter_path = format!("{BTHPORT}\\{}", mac_hex(ADAPTER));
        hive.create_key(&adapter_path).unwrap();
        hive.set_value(
            &adapter_path,
            &mac_hex(CLASSIC_DEV),
            RegValue::Binary(link_key.to_vec()),
        )
        .unwrap();
        let ble_path = format!("{adapter_path}\\{}", mac_hex(BLE_DEV));
        hive.create_key(&ble_path).unwrap();
        hive.set_value(&ble_path, "LTK", RegValue::Binary(LTK.to_vec()))
            .unwrap();
        hive.set_value(&ble_path, "KeyLength", RegValue::Dword(16))
            .unwrap();
        hive.set_value(&ble_path, "ERand", RegValue::Qword(0x0123_4567_89AB_CDEF))
            .unwrap();
        hive.set_value(&ble_path, "EDIV", RegValue::Dword(0x3039))
            .unwrap();
        hive.set_value(&ble_path, "IRK", RegValue::Binary(IRK.to_vec()))
            .unwrap();
        hive
    }

    fn write_fixture(root: &Path, link_key: [u8; 16]) -> PathBuf {
        let dir = root.join("Windows/System32/config");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("SYSTEM");
        let mut hive = build_fixture_hive(link_key);
        fs::write(&path, hive.to_bytes()).unwrap();
        path
    }

    fn classic_plan(target: &str) -> DevicePlan {
        DevicePlan {
            adapter: MacAddr(ADAPTER),
            device: MacAddr(CLASSIC_DEV),
            name: None,
            source: "src".to_string(),
            target: target.to_string(),
            keys: vec![PairingKey {
                kind: KeyKind::LinkKey,
                value: LINK_KEY_NEW,
                extras: KeyExtras::default(),
            }],
        }
    }

    #[test]
    fn roundtrip_classic_write_is_parseable() {
        let tmp = TempDir::new().unwrap();
        write_fixture(tmp.path(), LINK_KEY_OLD);
        let entry = classic_plan("win");
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        let backup = write_devices(tmp.path(), &[&entry], now).unwrap().unwrap();
        assert!(backup.exists());

        let adapters = crate::windows::scan(tmp.path()).unwrap();
        let classic = adapters[0]
            .devices
            .iter()
            .find(|d| d.mac.0 == CLASSIC_DEV)
            .unwrap();
        assert_eq!(classic.keys[0].kind, KeyKind::LinkKey);
        assert_eq!(classic.keys[0].value, LINK_KEY_NEW);
    }

    #[test]
    fn roundtrip_ble_write_is_parseable() {
        let tmp = TempDir::new().unwrap();
        write_fixture(tmp.path(), LINK_KEY_OLD);

        // Replace the BLE device's LTK/IRK with new values.
        let entry = DevicePlan {
            adapter: MacAddr(ADAPTER),
            device: MacAddr(BLE_DEV),
            name: None,
            source: "src".to_string(),
            target: "win".to_string(),
            keys: vec![
                PairingKey {
                    kind: KeyKind::LongTermKey,
                    value: [0xCC; 16],
                    extras: KeyExtras {
                        authenticated: None,
                        enc_size: Some(16),
                        ediv: Some(0x1234),
                        rand: Some(0xDEAD_BEEF_CAFE_BABE),
                        pin_length: None,
                    },
                },
                PairingKey {
                    kind: KeyKind::IdentityResolvingKey,
                    value: IRK,
                    extras: KeyExtras::default(),
                },
            ],
        };

        write_devices(
            tmp.path(),
            &[&entry],
            UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        )
        .unwrap()
        .unwrap();

        let adapters = crate::windows::scan(tmp.path()).unwrap();
        let ble = adapters[0]
            .devices
            .iter()
            .find(|d| d.mac.0 == BLE_DEV)
            .unwrap();
        let ltk = ble
            .keys
            .iter()
            .find(|k| k.kind == KeyKind::LongTermKey)
            .unwrap();
        assert_eq!(ltk.value, [0xCC; 16]);
        assert_eq!(ltk.extras.enc_size, Some(16));
        assert_eq!(ltk.extras.ediv, Some(0x1234));
        assert_eq!(ltk.extras.rand, Some(0xDEAD_BEEF_CAFE_BABE));
        let irk = ble
            .keys
            .iter()
            .find(|k| k.kind == KeyKind::IdentityResolvingKey)
            .unwrap();
        assert_eq!(irk.value, IRK);
    }

    #[test]
    fn dirty_hive_is_refused_before_backup() {
        let tmp = TempDir::new().unwrap();
        let hive_path = write_fixture(tmp.path(), LINK_KEY_OLD);

        // Desync sequences on the base block.
        let mut bytes = fs::read(&hive_path).unwrap();
        let primary = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        bytes[8..12].copy_from_slice(&primary.wrapping_add(1).to_le_bytes());
        fs::write(&hive_path, &bytes).unwrap();

        let entry = classic_plan("win");
        let err = write_devices(
            tmp.path(),
            &[&entry],
            UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        )
        .unwrap_err();
        match err {
            Error::Parse { message, .. } => assert!(message.contains("dirty"), "got: {message}"),
            other => panic!("expected Parse, got {other:?}"),
        }

        // No backup created (dirty refusal happens before copy).
        let config_dir = tmp.path().join("Windows/System32/config");
        for f in fs::read_dir(&config_dir).unwrap() {
            let name = f.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.starts_with("SYSTEM.bondsync-bak."),
                "backup leaked: {name}"
            );
        }
    }

    #[test]
    fn idempotent_second_run_makes_no_changes() {
        let tmp = TempDir::new().unwrap();
        let hive_path = write_fixture(tmp.path(), LINK_KEY_OLD);
        let entry = classic_plan("win");
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        let first = write_devices(tmp.path(), &[&entry], now).unwrap();
        assert!(first.is_some(), "first run should have written");
        let after_first = fs::read(&hive_path).unwrap();

        // Second run: plan already satisfied. Must not write or backup.
        let later = UNIX_EPOCH + Duration::from_secs(1_700_000_060);
        let second = write_devices(tmp.path(), &[&entry], later).unwrap();
        assert!(second.is_none(), "second run should be a no-op");
        let after_second = fs::read(&hive_path).unwrap();
        assert_eq!(after_first, after_second, "hive bytes drifted on no-op run");

        // Only the first backup exists.
        let config_dir = tmp.path().join("Windows/System32/config");
        let mut backups = 0;
        for f in fs::read_dir(&config_dir).unwrap() {
            let name = f.unwrap().file_name().to_string_lossy().into_owned();
            if name.starts_with("SYSTEM.bondsync-bak.") {
                backups += 1;
            }
        }
        assert_eq!(backups, 1, "expected exactly one backup across both runs");
    }

    #[test]
    fn classic_write_removes_stale_ble_subkey() {
        // Start with the standard fixture (has a BLE subkey for BLE_DEV).
        // Then write a classic LinkKey for the same MAC: the BLE subkey's
        // key material must be gone from the parsed output.
        let tmp = TempDir::new().unwrap();
        write_fixture(tmp.path(), LINK_KEY_OLD);

        let entry = DevicePlan {
            adapter: MacAddr(ADAPTER),
            device: MacAddr(BLE_DEV),
            name: None,
            source: "src".to_string(),
            target: "win".to_string(),
            keys: vec![PairingKey {
                kind: KeyKind::LinkKey,
                value: LINK_KEY_NEW,
                extras: KeyExtras::default(),
            }],
        };
        write_devices(
            tmp.path(),
            &[&entry],
            UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        )
        .unwrap()
        .unwrap();

        let adapters = crate::windows::scan(tmp.path()).unwrap();
        let devs: Vec<_> = adapters[0]
            .devices
            .iter()
            .filter(|d| d.mac.0 == BLE_DEV)
            .collect();
        assert_eq!(devs.len(), 1, "expected a single device for the MAC");
        assert_eq!(devs[0].keys.len(), 1);
        assert_eq!(devs[0].keys[0].kind, KeyKind::LinkKey);
        assert_eq!(devs[0].keys[0].value, LINK_KEY_NEW);
    }

    #[test]
    fn backup_fails_when_dir_unwritable() {
        // Point at a hive whose parent dir we revoke write access to. The
        // backup copy fails, and the primary hive must be untouched.
        let tmp = TempDir::new().unwrap();
        let hive_path = write_fixture(tmp.path(), LINK_KEY_OLD);
        let config_dir = hive_path.parent().unwrap();
        let before = fs::read(&hive_path).unwrap();

        // Strip write bit from the config dir.
        let mut perms = fs::metadata(config_dir).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            perms.set_mode(0o555);
        }
        fs::set_permissions(config_dir, perms.clone()).unwrap();

        let entry = classic_plan("win");
        let result = write_devices(
            tmp.path(),
            &[&entry],
            UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        );

        // Restore perms so TempDir can clean up regardless of outcome.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = perms;
            p.set_mode(0o755);
            fs::set_permissions(config_dir, p).unwrap();
        }

        let err = result.expect_err("expected backup/write to fail on read-only dir");
        match err {
            Error::Io { .. } | Error::Permission { .. } => {}
            other => panic!("expected Io/Permission, got {other:?}"),
        }
        let after = fs::read(&hive_path).unwrap();
        assert_eq!(before, after, "primary hive mutated despite backup failure");
    }

    #[test]
    fn backup_suffix_is_sortable_utc() {
        let t = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        assert_eq!(backup_suffix(t), "SYSTEM.bondsync-bak.20231114T221320Z");
    }

    // Reference check: parse_bthport is the inverse of our write path.
    #[test]
    fn write_then_parse_returns_what_we_wrote() {
        let tmp = TempDir::new().unwrap();
        write_fixture(tmp.path(), LINK_KEY_OLD);
        let entry = classic_plan("win");
        write_devices(
            tmp.path(),
            &[&entry],
            UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        )
        .unwrap()
        .unwrap();

        let bytes = fs::read(tmp.path().join("Windows/System32/config/SYSTEM")).unwrap();
        let hive = Hive::from_bytes(bytes).unwrap();
        let adapters = parse_bthport(&hive).unwrap();
        let classic = adapters[0]
            .devices
            .iter()
            .find(|d| d.mac.0 == CLASSIC_DEV)
            .unwrap();
        assert_eq!(classic.keys[0].value, LINK_KEY_NEW);
    }
}
