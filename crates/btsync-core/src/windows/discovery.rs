use std::fs;
use std::path::Path;

use regf_rs::Hive;

use crate::error::{Error, Result};
use crate::model::{Adapter, Device};
use crate::windows::hive_parser::parse_bthport;
use crate::windows::{check_clean_hive, dirty_hive_error};

pub fn scan(root: &Path) -> Result<Vec<Adapter>> {
    let hive_path = root.join("Windows/System32/config/SYSTEM");
    let bytes = fs::read(&hive_path).map_err(|source| Error::Io {
        path: hive_path.clone(),
        source,
    })?;

    // Sequence-number check on the raw base block: refuses any hive left with
    // an unmerged transaction (Fast Startup, hibernation, hard power-off).
    // Done before `Hive::from_bytes` so the user sees the actionable message
    // instead of a checksum-ish parse error — a dirty hive from the wild may
    // still have a valid checksum, but could have invalid checksum too.
    check_clean_hive(&bytes, &hive_path)?;

    let hive = Hive::from_bytes(bytes).map_err(|e| Error::Parse {
        path: hive_path.clone(),
        message: e.to_string(),
    })?;

    // Belt and braces: if the parsed header still looks dirty, bail.
    if hive.is_dirty() {
        return Err(dirty_hive_error(&hive_path));
    }

    let parsed = parse_bthport(&hive).map_err(|e| Error::Parse {
        path: hive_path.clone(),
        message: e.to_string(),
    })?;

    // regf-rs does not surface the nk last-written FILETIME, so every device
    // read from the same hive shares the hive file's mtime. This mirrors the
    // BlueZ reader using the info file's mtime for lack of in-file timestamp.
    let mtime = fs::metadata(&hive_path)
        .and_then(|m| m.modified())
        .map_err(|source| Error::Io {
            path: hive_path.clone(),
            source,
        })?;

    let adapters = parsed
        .into_iter()
        .map(|a| Adapter {
            mac: a.mac,
            devices: a
                .devices
                .into_iter()
                .map(|d| Device {
                    mac: d.mac,
                    name: None,
                    keys: d.keys,
                    mtime,
                })
                .collect(),
        })
        .collect();

    Ok(adapters)
}
