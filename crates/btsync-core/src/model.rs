use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacAddr(pub [u8; 6]);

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
