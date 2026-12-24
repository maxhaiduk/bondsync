use std::fs;
use std::path::Path;

use regf_rs::{Hive, RegValue};

use crate::windows::check_clean_hive;

const PRODUCT_NAME_PATH: &str = "Microsoft\\Windows NT\\CurrentVersion";

/// Read `ProductName` from the SOFTWARE hive at
/// `<mount>/Windows/System32/config/SOFTWARE`. Returns `None` on any failure
/// (missing hive, dirty, parse error, key/value absent, unexpected type).
pub fn read_product_name(mount: &Path) -> Option<String> {
    let hive_path = mount.join("Windows/System32/config/SOFTWARE");
    let bytes = fs::read(&hive_path).ok()?;
    check_clean_hive(&bytes, &hive_path).ok()?;
    let hive = Hive::from_bytes(bytes).ok()?;
    if hive.is_dirty() {
        return None;
    }
    let values = hive.list_values(PRODUCT_NAME_PATH).ok()?;
    for (name, value) in values {
        if name == "ProductName" {
            if let RegValue::Sz(s) = value {
                let trimmed = s.trim_end_matches('\0').trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_software_hive(mount: &Path, product_name: Option<&str>) {
        let dir = mount.join("Windows/System32/config");
        fs::create_dir_all(&dir).unwrap();
        let mut hive = Hive::new_empty("ROOT");
        hive.create_key(PRODUCT_NAME_PATH).unwrap();
        if let Some(name) = product_name {
            hive.set_value(
                PRODUCT_NAME_PATH,
                "ProductName",
                RegValue::Sz(name.to_string()),
            )
            .unwrap();
        }
        fs::write(dir.join("SOFTWARE"), hive.to_bytes()).unwrap();
    }

    #[test]
    fn reads_product_name_from_synthetic_hive() {
        let tmp = TempDir::new().unwrap();
        write_software_hive(tmp.path(), Some("Windows 11 Pro"));
        assert_eq!(
            read_product_name(tmp.path()).as_deref(),
            Some("Windows 11 Pro")
        );
    }

    #[test]
    fn returns_none_when_hive_missing() {
        let tmp = TempDir::new().unwrap();
        assert!(read_product_name(tmp.path()).is_none());
    }

    #[test]
    fn returns_none_when_value_missing() {
        let tmp = TempDir::new().unwrap();
        write_software_hive(tmp.path(), None);
        assert!(read_product_name(tmp.path()).is_none());
    }

    #[test]
    fn returns_none_on_dirty_hive() {
        let tmp = TempDir::new().unwrap();
        write_software_hive(tmp.path(), Some("Windows 10 Home"));
        let path = tmp.path().join("Windows/System32/config/SOFTWARE");
        let mut bytes = fs::read(&path).unwrap();
        let primary = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        bytes[8..12].copy_from_slice(&primary.wrapping_add(1).to_le_bytes());
        fs::write(&path, &bytes).unwrap();
        assert!(read_product_name(tmp.path()).is_none());
    }
}
