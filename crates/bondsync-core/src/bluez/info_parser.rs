use ini::Ini;

use crate::model::{KeyExtras, KeyKind, PairingKey};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ParseError(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedInfo {
    pub name: Option<String>,
    pub keys: Vec<PairingKey>,
}

const KEY_SECTIONS: &[(&str, KeyKind)] = &[
    ("LinkKey", KeyKind::LinkKey),
    ("LongTermKey", KeyKind::LongTermKey),
    ("PeripheralLongTermKey", KeyKind::PeripheralLongTermKey),
    ("SlaveLongTermKey", KeyKind::PeripheralLongTermKey),
    ("IdentityResolvingKey", KeyKind::IdentityResolvingKey),
];

pub fn parse_info(contents: &str) -> Result<ParsedInfo, ParseError> {
    let ini = Ini::load_from_str(contents).map_err(|e| ParseError(format!("ini: {e}")))?;

    let name = ini
        .section(Some("General"))
        .and_then(|s| s.get("Name"))
        .map(|s| s.to_string());

    let mut keys = Vec::new();
    for (section_name, kind) in KEY_SECTIONS {
        let Some(section) = ini.section(Some(*section_name)) else {
            continue;
        };
        let raw_key = section
            .get("Key")
            .ok_or_else(|| ParseError(format!("[{section_name}] missing Key")))?;
        let value =
            parse_hex_key(raw_key).map_err(|e| ParseError(format!("[{section_name}] Key: {e}")))?;
        let extras = KeyExtras {
            authenticated: field(section, section_name, "Authenticated")?,
            enc_size: field(section, section_name, "EncSize")?,
            ediv: field(section, section_name, "EDiv")?,
            rand: field(section, section_name, "Rand")?,
            pin_length: field(section, section_name, "PINLength")?,
        };
        keys.push(PairingKey {
            kind: *kind,
            value,
            extras,
        });
    }

    Ok(ParsedInfo { name, keys })
}

fn field<T: std::str::FromStr>(
    section: &ini::Properties,
    section_name: &str,
    field_name: &str,
) -> Result<Option<T>, ParseError>
where
    T::Err: std::fmt::Display,
{
    section
        .get(field_name)
        .map(|v| {
            v.parse::<T>()
                .map_err(|e| ParseError(format!("[{section_name}] {field_name}: {e}")))
        })
        .transpose()
}

fn parse_hex_key(s: &str) -> Result<[u8; 16], String> {
    if s.len() != 32 {
        return Err(format!("expected 32 hex chars, got {}", s.len()));
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        out[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)
            .map_err(|_| format!("invalid hex at byte {i}"))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX_KEY: &str = "0123456789ABCDEF0123456789ABCDEF";
    const HEX_KEY_BYTES: [u8; 16] = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD,
        0xEF,
    ];

    #[test]
    fn parses_br_edr_device_with_link_key() {
        let input = "\
[General]
Name=My Headphones
Class=0x240404

[LinkKey]
Key=0123456789ABCDEF0123456789ABCDEF
Type=4
PINLength=0
";
        let parsed = parse_info(input).unwrap();
        assert_eq!(parsed.name.as_deref(), Some("My Headphones"));
        assert_eq!(parsed.keys.len(), 1);
        let k = &parsed.keys[0];
        assert_eq!(k.kind, KeyKind::LinkKey);
        assert_eq!(k.value, HEX_KEY_BYTES);
        assert_eq!(k.extras.pin_length, Some(0));
    }

    #[test]
    fn parses_le_device_with_long_term_key() {
        let input = "\
[General]
Name=Mouse

[LongTermKey]
Key=0123456789ABCDEF0123456789ABCDEF
Authenticated=0
EncSize=16
EDiv=12345
Rand=1234567890123456
";
        let parsed = parse_info(input).unwrap();
        assert_eq!(parsed.keys.len(), 1);
        let k = &parsed.keys[0];
        assert_eq!(k.kind, KeyKind::LongTermKey);
        assert_eq!(k.extras.authenticated, Some(0));
        assert_eq!(k.extras.enc_size, Some(16));
        assert_eq!(k.extras.ediv, Some(12345));
        assert_eq!(k.extras.rand, Some(1234567890123456));
    }

    #[test]
    fn parses_dual_mode_device() {
        let input = "\
[General]
Name=Dual

[LinkKey]
Key=0123456789ABCDEF0123456789ABCDEF
Type=4
PINLength=0

[LongTermKey]
Key=0123456789ABCDEF0123456789ABCDEF
Authenticated=0
EncSize=16
EDiv=0
Rand=0

[IdentityResolvingKey]
Key=0123456789ABCDEF0123456789ABCDEF
";
        let parsed = parse_info(input).unwrap();
        let kinds: Vec<_> = parsed.keys.iter().map(|k| k.kind).collect();
        assert_eq!(
            kinds,
            vec![
                KeyKind::LinkKey,
                KeyKind::LongTermKey,
                KeyKind::IdentityResolvingKey,
            ]
        );
    }

    #[test]
    fn legacy_slave_long_term_key_normalizes_to_peripheral() {
        let input = format!(
            "\
[SlaveLongTermKey]
Key={HEX_KEY}
Authenticated=0
EncSize=16
EDiv=0
Rand=0
"
        );
        let parsed = parse_info(&input).unwrap();
        assert_eq!(parsed.keys.len(), 1);
        assert_eq!(parsed.keys[0].kind, KeyKind::PeripheralLongTermKey);
    }

    #[test]
    fn unknown_sections_are_ignored() {
        let input = "\
[General]
Name=Thing

[DeviceID]
Source=2
Vendor=1234

[ConnectionParameters]
MinInterval=24
";
        let parsed = parse_info(input).unwrap();
        assert_eq!(parsed.name.as_deref(), Some("Thing"));
        assert!(parsed.keys.is_empty());
    }

    #[test]
    fn missing_name_is_none() {
        let input = format!("[LinkKey]\nKey={HEX_KEY}\nType=4\nPINLength=0\n");
        let parsed = parse_info(&input).unwrap();
        assert!(parsed.name.is_none());
        assert_eq!(parsed.keys.len(), 1);
    }

    #[test]
    fn missing_key_field_errors() {
        let input = "\
[LinkKey]
Type=4
PINLength=0
";
        let err = parse_info(input).unwrap_err();
        assert!(err.to_string().contains("[LinkKey] missing Key"));
    }

    #[test]
    fn invalid_hex_errors() {
        let input = "\
[LinkKey]
Key=XYZ456789ABCDEF0123456789ABCDEF00
Type=4
PINLength=0
";
        let err = parse_info(input).unwrap_err();
        assert!(err.to_string().contains("[LinkKey] Key"));
    }

    #[test]
    fn wrong_key_length_errors() {
        let input = "\
[LinkKey]
Key=DEADBEEF
Type=4
PINLength=0
";
        let err = parse_info(input).unwrap_err();
        assert!(err.to_string().contains("expected 32 hex chars"));
    }

    #[test]
    fn lowercase_hex_accepted() {
        let input = "\
[LinkKey]
Key=0123456789abcdef0123456789abcdef
Type=4
PINLength=0
";
        let parsed = parse_info(input).unwrap();
        assert_eq!(parsed.keys[0].value, HEX_KEY_BYTES);
    }
}
