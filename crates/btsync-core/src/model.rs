use std::fmt;
use std::str::FromStr;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacAddr(pub [u8; 6]);

impl fmt::Display for MacAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = &self.0;
        write!(
            f,
            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            b[0], b[1], b[2], b[3], b[4], b[5]
        )
    }
}

impl FromStr for MacAddr {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut bytes = [0u8; 6];
        let mut parts = s.split(':');
        for byte in &mut bytes {
            let part = parts.next().ok_or(())?;
            if part.len() != 2 {
                return Err(());
            }
            *byte = u8::from_str_radix(part, 16).map_err(|_| ())?;
        }
        if parts.next().is_some() {
            return Err(());
        }
        Ok(MacAddr(bytes))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    LinkKey,
    LongTermKey,
    PeripheralLongTermKey,
    IdentityResolvingKey,
}

impl fmt::Display for KeyKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            KeyKind::LinkKey => "LinkKey",
            KeyKind::LongTermKey => "LongTermKey",
            KeyKind::PeripheralLongTermKey => "PeripheralLongTermKey",
            KeyKind::IdentityResolvingKey => "IdentityResolvingKey",
        };
        f.write_str(name)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyExtras {
    pub authenticated: Option<u32>,
    pub enc_size: Option<u32>,
    pub ediv: Option<u32>,
    pub rand: Option<u64>,
    pub pin_length: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingKey {
    pub kind: KeyKind,
    pub value: [u8; 16],
    pub extras: KeyExtras,
}

#[derive(Debug, Clone)]
pub struct Device {
    pub mac: MacAddr,
    pub name: Option<String>,
    pub keys: Vec<PairingKey>,
    pub mtime: SystemTime,
}

#[derive(Debug, Clone)]
pub struct Adapter {
    pub mac: MacAddr,
    pub devices: Vec<Device>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_display_is_uppercase_colon_separated() {
        let mac = MacAddr([0xaa, 0xbb, 0xcc, 0x01, 0x23, 0xef]);
        assert_eq!(mac.to_string(), "AA:BB:CC:01:23:EF");
    }

    #[test]
    fn key_kind_display_matches_variant_name() {
        assert_eq!(KeyKind::LinkKey.to_string(), "LinkKey");
        assert_eq!(KeyKind::LongTermKey.to_string(), "LongTermKey");
        assert_eq!(
            KeyKind::PeripheralLongTermKey.to_string(),
            "PeripheralLongTermKey"
        );
        assert_eq!(
            KeyKind::IdentityResolvingKey.to_string(),
            "IdentityResolvingKey"
        );
    }
}
