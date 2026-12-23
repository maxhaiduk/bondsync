use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ini::Ini;

use crate::error::{Error, Result};
use crate::model::{KeyKind, MacAddr, PairingKey};

const ALL_KEY_SECTIONS: &[(&str, KeyKind)] = &[
    ("LinkKey", KeyKind::LinkKey),
    ("LongTermKey", KeyKind::LongTermKey),
    ("PeripheralLongTermKey", KeyKind::PeripheralLongTermKey),
    ("IdentityResolvingKey", KeyKind::IdentityResolvingKey),
];

const LEGACY_SLAVE_SECTION: &str = "SlaveLongTermKey";

pub fn device_info_path(root: &Path, adapter: MacAddr, device: MacAddr) -> PathBuf {
    root.join("var/lib/bluetooth")
        .join(adapter.to_string())
        .join(device.to_string())
        .join("info")
}

// Canonicalize both paths before comparing: /proc/mounts, bind-mounts, and symlinks
// can make the live root look like something else otherwise.
pub fn is_live_root(target_root: &Path) -> Result<bool> {
    let target = fs::canonicalize(target_root).map_err(|source| Error::Io {
        path: target_root.to_path_buf(),
        source,
    })?;
    let live = fs::canonicalize("/").map_err(|source| Error::Io {
        path: PathBuf::from("/"),
        source,
    })?;
    Ok(target == live)
}

/// True if a bluetoothd process is currently running (procfs scan).
///
/// Writing the live root's key store is safe only while the daemon is
/// stopped: bluetoothd caches keys in memory and rewrites `info` files on
/// its own schedule, clobbering concurrent edits.
pub fn bluetoothd_running() -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(comm) = fs::read_to_string(entry.path().join("comm")) {
            if comm.trim() == "bluetoothd" {
                return true;
            }
        }
    }
    false
}

pub fn backup_suffix(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (year, month, day, hour, minute, second) = civil_from_epoch(secs);
    format!("info.bak.{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

/// Overwrite `info` at `info_path` with `keys` from the source, preserving
/// non-key sections. Returns the backup path that was created.
pub fn write_device_info(
    info_path: &Path,
    keys: &[PairingKey],
    now: SystemTime,
) -> Result<PathBuf> {
    let existing = fs::read_to_string(info_path).map_err(|source| Error::Io {
        path: info_path.to_path_buf(),
        source,
    })?;

    let mut ini = Ini::load_from_str(&existing).map_err(|e| Error::Parse {
        path: info_path.to_path_buf(),
        message: format!("ini: {e}"),
    })?;

    // Backup BEFORE mutating on disk.
    let backup_path = info_path.with_file_name(backup_suffix(now));
    fs::copy(info_path, &backup_path).map_err(|source| map_write_err(&backup_path, source))?;

    apply_keys(&mut ini, keys);

    // Write to a temp sibling then rename for atomicity.
    let tmp_path = info_path.with_file_name("info.tmp");
    ini.write_to_file(&tmp_path)
        .map_err(|source| map_write_err(&tmp_path, source))?;
    fs::rename(&tmp_path, info_path).map_err(|source| map_write_err(info_path, source))?;

    Ok(backup_path)
}

// Fields the model owns. Anything else in a key section (notably `Type` under
// [LinkKey], which BlueZ requires for BR/EDR classification) is preserved
// across the write.
const MANAGED_FIELDS: &[&str] = &[
    "Key",
    "Authenticated",
    "EncSize",
    "EDiv",
    "Rand",
    "PINLength",
];

fn apply_keys(ini: &mut Ini, keys: &[PairingKey]) {
    // Stale removal: if the source doesn't have this kind, drop the entire
    // section (unknown fields and all — the whole key is gone).
    for (section_name, kind) in ALL_KEY_SECTIONS {
        if !keys.iter().any(|k| k.kind == *kind) {
            let _ = ini.delete(Some(*section_name));
        }
    }
    let _ = ini.delete(Some(LEGACY_SLAVE_SECTION));

    for key in keys {
        let section = section_name_for(key.kind);
        // Clear only our managed fields so unknowns (e.g. `Type`) survive.
        for field in MANAGED_FIELDS {
            ini.delete_from(Some(section), field);
        }
        let mut setter = ini.with_section(Some(section));
        let mut setter = setter.set("Key", hex_upper(&key.value));
        if let Some(v) = key.extras.authenticated {
            setter = setter.set("Authenticated", v.to_string());
        }
        if let Some(v) = key.extras.enc_size {
            setter = setter.set("EncSize", v.to_string());
        }
        if let Some(v) = key.extras.ediv {
            setter = setter.set("EDiv", v.to_string());
        }
        if let Some(v) = key.extras.rand {
            setter = setter.set("Rand", v.to_string());
        }
        if let Some(v) = key.extras.pin_length {
            setter = setter.set("PINLength", v.to_string());
        }
        let _ = setter;
    }
}

fn section_name_for(kind: KeyKind) -> &'static str {
    match kind {
        KeyKind::LinkKey => "LinkKey",
        KeyKind::LongTermKey => "LongTermKey",
        KeyKind::PeripheralLongTermKey => "PeripheralLongTermKey",
        KeyKind::IdentityResolvingKey => "IdentityResolvingKey",
    }
}

fn hex_upper(bytes: &[u8; 16]) -> String {
    let mut s = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write;
        write!(&mut s, "{b:02X}").expect("write to String");
    }
    s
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

    // Howard Hinnant's algorithm.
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
    use crate::model::{KeyExtras, KeyKind, PairingKey};
    use std::time::Duration;
    use tempfile::TempDir;

    fn key(kind: KeyKind, value: u8) -> PairingKey {
        PairingKey {
            kind,
            value: [value; 16],
            extras: KeyExtras {
                authenticated: Some(0),
                enc_size: Some(16),
                ediv: None,
                rand: None,
                pin_length: Some(0),
            },
        }
    }

    const SAMPLE: &str = "\
[General]
Name=Thing
Class=0x240404
Alias=Thing Renamed

[DeviceID]
Source=2
Vendor=1234

[ConnectionParameters]
MinInterval=24

[LinkKey]
Key=0000000000000000000000000000AAAA
Type=4
PINLength=0
";

    fn write_sample(dir: &Path) -> PathBuf {
        let p = dir.join("info");
        fs::write(&p, SAMPLE).unwrap();
        p
    }

    #[test]
    fn backup_suffix_is_sortable_utc() {
        let t = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        // 2023-11-14T22:13:20Z
        let s = backup_suffix(t);
        assert_eq!(s, "info.bak.20231114T221320Z");
    }

    #[test]
    fn backup_suffix_epoch_zero() {
        let s = backup_suffix(UNIX_EPOCH);
        assert_eq!(s, "info.bak.19700101T000000Z");
    }

    #[test]
    fn write_replaces_key_and_creates_backup() {
        let tmp = TempDir::new().unwrap();
        let info_path = write_sample(tmp.path());
        let new_keys = vec![key(KeyKind::LinkKey, 0xAB)];
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        let backup = write_device_info(&info_path, &new_keys, now).unwrap();

        assert!(backup.exists());
        assert_eq!(
            backup.file_name().unwrap().to_str().unwrap(),
            "info.bak.20231114T221320Z"
        );
        // Backup contains the pre-write contents.
        assert_eq!(fs::read_to_string(&backup).unwrap(), SAMPLE);

        let written = fs::read_to_string(&info_path).unwrap();
        // The new key value is present.
        assert!(written.contains(&"AB".repeat(16)), "wrote:\n{written}");
        // Preserved sections survive.
        assert!(written.contains("[General]"));
        assert!(written.contains("Alias=Thing Renamed"));
        assert!(written.contains("[ConnectionParameters]"));
        assert!(written.contains("[DeviceID]"));

        // Parses back cleanly to our model.
        let parsed = crate::bluez::parse_info(&written).unwrap();
        assert_eq!(parsed.keys.len(), 1);
        assert_eq!(parsed.keys[0].kind, KeyKind::LinkKey);
        assert_eq!(parsed.keys[0].value, [0xAB; 16]);
    }

    #[test]
    fn write_preserves_unknown_fields_in_key_section() {
        let tmp = TempDir::new().unwrap();
        let info_path = write_sample(tmp.path());
        // Sample has [LinkKey] Type=4 — not in our model. Must survive the write.
        let new_keys = vec![key(KeyKind::LinkKey, 0xAB)];
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        write_device_info(&info_path, &new_keys, now).unwrap();

        let written = fs::read_to_string(&info_path).unwrap();
        assert!(
            written.contains("Type=4"),
            "Type=4 lost after write:\n{written}"
        );
    }

    #[test]
    fn write_removes_stale_key_sections() {
        let tmp = TempDir::new().unwrap();
        let input = format!(
            "{SAMPLE}\n[LongTermKey]\nKey=FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF\nAuthenticated=0\nEncSize=16\nEDiv=0\nRand=0\n"
        );
        let info_path = tmp.path().join("info");
        fs::write(&info_path, &input).unwrap();

        // Source only has a LinkKey. The stale LongTermKey must be removed.
        let new_keys = vec![key(KeyKind::LinkKey, 0xCD)];
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_001);
        write_device_info(&info_path, &new_keys, now).unwrap();

        let written = fs::read_to_string(&info_path).unwrap();
        assert!(!written.contains("[LongTermKey]"), "wrote:\n{written}");
        assert!(written.contains("[LinkKey]"));
        assert!(written.contains("[ConnectionParameters]"));
    }

    #[test]
    fn is_live_root_true_for_slash() {
        assert!(is_live_root(Path::new("/")).unwrap());
    }

    #[test]
    fn is_live_root_false_for_tempdir() {
        let tmp = TempDir::new().unwrap();
        assert!(!is_live_root(tmp.path()).unwrap());
    }
}
