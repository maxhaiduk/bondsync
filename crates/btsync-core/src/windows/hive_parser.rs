use regf_rs::{Hive, RegValue};

use crate::model::{KeyExtras, KeyKind, MacAddr, PairingKey};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ParseError(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDevice {
    pub mac: MacAddr,
    pub keys: Vec<PairingKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedAdapter {
    pub mac: MacAddr,
    pub devices: Vec<ParsedDevice>,
}

const BTHPORT: &str = "ControlSet001\\Services\\BTHPORT\\Parameters\\Keys";

/// Reads the BTHPORT\Parameters\Keys subtree from a loaded hive.
///
/// Returns an empty vector if the BTHPORT subtree does not exist — a Windows
/// install that has never paired any Bluetooth device will not have it.
pub fn parse_bthport(hive: &Hive) -> Result<Vec<ParsedAdapter>, ParseError> {
    let adapter_names = match hive.list_subkeys(BTHPORT) {
        Ok(v) => v,
        Err(regf_rs::RegError::KeyNotFound(_)) => return Ok(Vec::new()),
        Err(e) => return Err(ParseError(format!("list {BTHPORT}: {e}"))),
    };

    let mut adapters = Vec::new();
    for adapter_name in adapter_names {
        let Some(adapter_mac) = parse_mac_12hex(&adapter_name) else {
            // Non-MAC subkeys under Keys (if any) are ignored.
            continue;
        };
        let adapter_path = format!("{BTHPORT}\\{adapter_name}");
        let devices = parse_adapter(hive, &adapter_path)?;
        adapters.push(ParsedAdapter {
            mac: adapter_mac,
            devices,
        });
    }
    Ok(adapters)
}

fn parse_adapter(hive: &Hive, adapter_path: &str) -> Result<Vec<ParsedDevice>, ParseError> {
    let mut devices = Vec::new();

    // Classic Bluetooth devices appear as REG_BINARY values on the adapter key:
    // value name = device MAC (12 hex chars), value data = 16-byte link key.
    let values = hive
        .list_values(adapter_path)
        .map_err(|e| ParseError(format!("values of {adapter_path}: {e}")))?;
    for (name, value) in values {
        let Some(dev_mac) = parse_mac_12hex(&name) else {
            continue;
        };
        let RegValue::Binary(bytes) = value else {
            return Err(ParseError(format!(
                "{adapter_path} value {name}: expected REG_BINARY link key"
            )));
        };
        let key_bytes: [u8; 16] = bytes.as_slice().try_into().map_err(|_| {
            ParseError(format!(
                "{adapter_path} value {name}: expected 16-byte link key, got {} bytes",
                bytes.len()
            ))
        })?;
        devices.push(ParsedDevice {
            mac: dev_mac,
            keys: vec![PairingKey {
                kind: KeyKind::LinkKey,
                value: key_bytes,
                extras: KeyExtras::default(),
            }],
        });
    }

    // BLE devices appear as subkeys of the adapter, each holding LTK/IRK/extras.
    let subkeys = hive
        .list_subkeys(adapter_path)
        .map_err(|e| ParseError(format!("subkeys of {adapter_path}: {e}")))?;
    for subkey_name in subkeys {
        let Some(dev_mac) = parse_mac_12hex(&subkey_name) else {
            continue;
        };
        let dev_path = format!("{adapter_path}\\{subkey_name}");
        let keys = parse_ble_device(hive, &dev_path)?;
        if keys.is_empty() {
            continue;
        }
        devices.push(ParsedDevice { mac: dev_mac, keys });
    }

    Ok(devices)
}

fn parse_ble_device(hive: &Hive, dev_path: &str) -> Result<Vec<PairingKey>, ParseError> {
    let values = hive
        .list_values(dev_path)
        .map_err(|e| ParseError(format!("values of {dev_path}: {e}")))?;

    let mut ltk: Option<[u8; 16]> = None;
    let mut irk: Option<[u8; 16]> = None;
    let mut key_length: Option<u32> = None;
    let mut erand: Option<u64> = None;
    let mut ediv: Option<u32> = None;

    for (name, value) in values {
        match name.as_str() {
            "LTK" => ltk = Some(require_binary_16(dev_path, &name, value)?),
            "IRK" => irk = Some(require_binary_16(dev_path, &name, value)?),
            "KeyLength" => key_length = Some(require_dword(dev_path, &name, value)?),
            "ERand" => erand = Some(require_qword(dev_path, &name, value)?),
            "EDIV" => ediv = Some(require_dword(dev_path, &name, value)?),
            // CSRK, Address, AddressType and others: not part of the model, ignore.
            _ => {}
        }
    }

    let mut keys = Vec::new();
    if let Some(ltk) = ltk {
        keys.push(PairingKey {
            kind: KeyKind::LongTermKey,
            value: ltk,
            extras: KeyExtras {
                authenticated: None,
                enc_size: key_length,
                ediv,
                rand: erand,
                pin_length: None,
            },
        });
    }
    if let Some(irk) = irk {
        keys.push(PairingKey {
            kind: KeyKind::IdentityResolvingKey,
            value: irk,
            extras: KeyExtras::default(),
        });
    }
    Ok(keys)
}

fn require_binary_16(path: &str, name: &str, value: RegValue) -> Result<[u8; 16], ParseError> {
    let RegValue::Binary(bytes) = value else {
        return Err(ParseError(format!(
            "{path} value {name}: expected REG_BINARY"
        )));
    };
    bytes.as_slice().try_into().map_err(|_| {
        ParseError(format!(
            "{path} value {name}: expected 16 bytes, got {}",
            bytes.len()
        ))
    })
}

fn require_dword(path: &str, name: &str, value: RegValue) -> Result<u32, ParseError> {
    match value {
        RegValue::Dword(v) => Ok(v),
        _ => Err(ParseError(format!(
            "{path} value {name}: expected REG_DWORD"
        ))),
    }
}

fn require_qword(path: &str, name: &str, value: RegValue) -> Result<u64, ParseError> {
    match value {
        RegValue::Qword(v) => Ok(v),
        _ => Err(ParseError(format!(
            "{path} value {name}: expected REG_QWORD"
        ))),
    }
}

// Parses "aabbccddeeff" into a MacAddr. Case-insensitive, must be exactly 12
// hex digits. Returns None for anything else so non-MAC names are skipped.
//
// Open question: BTHPORT stores the adapter MAC in display order (OUI first),
// and the key material is left as-is. Confirming against a real Windows hive
// is a prerequisite for M9 (write); for M8 (read + divergence) we round-trip
// through our own test vectors so an incorrect byte order would still produce
// consistent divergence output.
fn parse_mac_12hex(s: &str) -> Option<MacAddr> {
    if s.len() != 12 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0u8; 6];
    for i in 0..6 {
        bytes[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(MacAddr(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADAPTER_MAC: [u8; 6] = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
    const CLASSIC_DEV: [u8; 6] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
    const BLE_DEV: [u8; 6] = [0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC];
    const LINK_KEY: [u8; 16] = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD,
        0xEF,
    ];
    const LTK: [u8; 16] = [
        0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32, 0x10, 0xFE, 0xDC, 0xBA, 0x98, 0x76, 0x54, 0x32,
        0x10,
    ];
    const IRK: [u8; 16] = [0xA5; 16];

    fn mac_to_12hex(mac: [u8; 6]) -> String {
        mac.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Builds an in-memory SYSTEM hive containing BTHPORT with one classic
    /// device and one BLE device. Shared between unit tests and the fixture
    /// generator (see `examples/gen_windows_fixtures.rs`).
    pub fn build_test_hive(link_key: [u8; 16]) -> Hive {
        let mut hive = Hive::new_empty("ROOT");
        hive.create_key(BTHPORT).unwrap();

        let adapter_path = format!("{BTHPORT}\\{}", mac_to_12hex(ADAPTER_MAC));
        hive.create_key(&adapter_path).unwrap();

        // Classic device: value on the adapter key.
        hive.set_value(
            &adapter_path,
            &mac_to_12hex(CLASSIC_DEV),
            RegValue::Binary(link_key.to_vec()),
        )
        .unwrap();

        // BLE device: subkey + values.
        let ble_path = format!("{adapter_path}\\{}", mac_to_12hex(BLE_DEV));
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

    #[test]
    fn parses_classic_and_ble_devices() {
        let hive = build_test_hive(LINK_KEY);
        let adapters = parse_bthport(&hive).unwrap();
        assert_eq!(adapters.len(), 1);
        assert_eq!(adapters[0].mac, MacAddr(ADAPTER_MAC));

        let mut devices = adapters[0].devices.clone();
        devices.sort_by_key(|d| d.mac.0);

        let classic = &devices[0];
        assert_eq!(classic.mac, MacAddr(CLASSIC_DEV));
        assert_eq!(classic.keys.len(), 1);
        assert_eq!(classic.keys[0].kind, KeyKind::LinkKey);
        assert_eq!(classic.keys[0].value, LINK_KEY);

        let ble = &devices[1];
        assert_eq!(ble.mac, MacAddr(BLE_DEV));
        let ltk_key = ble
            .keys
            .iter()
            .find(|k| k.kind == KeyKind::LongTermKey)
            .unwrap();
        assert_eq!(ltk_key.value, LTK);
        assert_eq!(ltk_key.extras.enc_size, Some(16));
        assert_eq!(ltk_key.extras.rand, Some(0x0123_4567_89AB_CDEF));
        assert_eq!(ltk_key.extras.ediv, Some(0x3039));
        assert_eq!(ltk_key.extras.authenticated, None);
        assert_eq!(ltk_key.extras.pin_length, None);

        let irk_key = ble
            .keys
            .iter()
            .find(|k| k.kind == KeyKind::IdentityResolvingKey)
            .unwrap();
        assert_eq!(irk_key.value, IRK);
    }

    #[test]
    fn missing_bthport_returns_empty() {
        let hive = Hive::new_empty("ROOT");
        let adapters = parse_bthport(&hive).unwrap();
        assert!(adapters.is_empty());
    }

    #[test]
    fn empty_bthport_returns_no_adapters() {
        let mut hive = Hive::new_empty("ROOT");
        hive.create_key(BTHPORT).unwrap();
        let adapters = parse_bthport(&hive).unwrap();
        assert!(adapters.is_empty());
    }

    #[test]
    fn adapter_with_no_devices_is_kept() {
        let mut hive = Hive::new_empty("ROOT");
        hive.create_key(BTHPORT).unwrap();
        let adapter_path = format!("{BTHPORT}\\{}", mac_to_12hex(ADAPTER_MAC));
        hive.create_key(&adapter_path).unwrap();
        let adapters = parse_bthport(&hive).unwrap();
        assert_eq!(adapters.len(), 1);
        assert!(adapters[0].devices.is_empty());
    }

    #[test]
    fn parse_mac_12hex_accepts_lowercase_and_uppercase() {
        assert_eq!(
            parse_mac_12hex("aabbccddeeff"),
            Some(MacAddr([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff])),
        );
        assert_eq!(
            parse_mac_12hex("AABBCCDDEEFF"),
            Some(MacAddr([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff])),
        );
    }

    #[test]
    fn parse_mac_12hex_rejects_junk() {
        assert!(parse_mac_12hex("short").is_none());
        assert!(parse_mac_12hex("aabbccddeefg").is_none());
        assert!(parse_mac_12hex("aa:bb:cc:dd:ee:ff").is_none());
    }
}
