use std::str::FromStr;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacAddr(pub [u8; 6]);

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
