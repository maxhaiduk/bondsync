pub mod discovery;
pub mod hive_parser;
pub mod software_hive;
pub mod writer;

pub use discovery::scan;
pub use hive_parser::{parse_bthport, ParseError, ParsedAdapter, ParsedDevice};
pub use writer::{system_hive_path, write_devices};

use std::path::Path;

use crate::error::Error;

/// Sequence-number dirty check on the raw base block.
///
/// Rejects any hive left with an unmerged transaction (Fast Startup,
/// hibernation, hard power-off). Shared by the reader and writer so both
/// surface the same actionable message.
pub(crate) fn check_clean_hive(bytes: &[u8], path: &Path) -> crate::Result<()> {
    if bytes.len() < 12 || &bytes[0..4] != b"regf" {
        // Let Hive::from_bytes produce the specific parse error.
        return Ok(());
    }
    let primary = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let secondary = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    if primary != secondary {
        return Err(dirty_hive_error(path));
    }
    Ok(())
}

pub(crate) fn dirty_hive_error(path: &Path) -> Error {
    Error::Parse {
        path: path.to_path_buf(),
        message: "hive is dirty (unmerged transaction log) — Windows was not cleanly \
                  shut down. Disable Fast Startup or run `shutdown /s /f /t 0` from \
                  within Windows, then retry."
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regf_rs::Hive;

    #[test]
    fn check_clean_hive_accepts_matching_sequences() {
        let bytes = Hive::new_empty("ROOT").to_bytes();
        check_clean_hive(&bytes, Path::new("x")).unwrap();
    }

    #[test]
    fn check_clean_hive_rejects_mismatched_sequences() {
        let mut bytes = Hive::new_empty("ROOT").to_bytes();
        let primary = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        bytes[8..12].copy_from_slice(&primary.wrapping_add(1).to_le_bytes());
        let err = check_clean_hive(&bytes, Path::new("x")).unwrap_err();
        match err {
            Error::Parse { message, .. } => assert!(message.contains("dirty")),
            other => panic!("expected Parse, got {other:?}"),
        }
    }

    #[test]
    fn check_clean_hive_ignores_non_regf() {
        check_clean_hive(b"", Path::new("x")).unwrap();
        check_clean_hive(b"notregf...", Path::new("x")).unwrap();
    }
}
