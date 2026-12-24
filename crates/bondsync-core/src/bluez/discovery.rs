use std::fs;
use std::path::Path;
use std::str::FromStr;

use crate::bluez::info_parser::parse_info;
use crate::error::{Error, Result};
use crate::model::{Adapter, Device, MacAddr};

pub fn scan(root: &Path) -> Result<Vec<Adapter>> {
    let bluetooth_root = root.join("var/lib/bluetooth");
    let entries = match fs::read_dir(&bluetooth_root) {
        Ok(e) => e,
        Err(source) => {
            return Err(Error::Io {
                path: bluetooth_root,
                source,
            });
        }
    };

    let mut adapters = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| Error::Io {
            path: bluetooth_root.clone(),
            source,
        })?;
        let path = entry.path();
        // BlueZ also writes non-MAC files like `settings` in the bluetooth root.
        let Some(mac) = entry
            .file_name()
            .to_str()
            .and_then(|s| MacAddr::from_str(s).ok())
        else {
            continue;
        };
        let file_type = entry.file_type().map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        if !file_type.is_dir() {
            continue;
        }
        let devices = scan_adapter(&path)?;
        adapters.push(Adapter { mac, devices });
    }
    Ok(adapters)
}

fn scan_adapter(adapter_dir: &Path) -> Result<Vec<Device>> {
    let entries = fs::read_dir(adapter_dir).map_err(|source| Error::Io {
        path: adapter_dir.to_path_buf(),
        source,
    })?;

    let mut devices = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| Error::Io {
            path: adapter_dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let Some(mac) = entry
            .file_name()
            .to_str()
            .and_then(|s| MacAddr::from_str(s).ok())
        else {
            continue;
        };
        let file_type = entry.file_type().map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        if !file_type.is_dir() {
            continue;
        }
        let info_path = path.join("info");
        // BlueZ sometimes leaves an empty device directory behind.
        let contents = match fs::read_to_string(&info_path) {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(Error::Io {
                    path: info_path,
                    source,
                });
            }
        };
        let parsed = parse_info(&contents).map_err(|e| Error::Parse {
            path: info_path.clone(),
            message: e.to_string(),
        })?;
        // mtime comes from the info file's metadata; BlueZ writes no in-file timestamp.
        let mtime = fs::metadata(&info_path)
            .and_then(|m| m.modified())
            .map_err(|source| Error::Io {
                path: info_path.clone(),
                source,
            })?;
        devices.push(Device {
            mac,
            name: parsed.name,
            keys: parsed.keys,
            mtime,
        });
    }
    Ok(devices)
}
