use std::path::PathBuf;

use crate::model::Adapter;

pub trait KeyStoreSource {
    fn label(&self) -> &str;
    fn load(&self) -> crate::Result<Vec<Adapter>>;
}

pub struct BluezSource {
    pub label: String,
    pub root: PathBuf,
}

impl KeyStoreSource for BluezSource {
    fn label(&self) -> &str {
        &self.label
    }

    fn load(&self) -> crate::Result<Vec<Adapter>> {
        crate::bluez::scan(&self.root)
    }
}

pub struct WindowsSource {
    pub label: String,
    pub root: PathBuf,
}

impl KeyStoreSource for WindowsSource {
    fn label(&self) -> &str {
        &self.label
    }

    fn load(&self) -> crate::Result<Vec<Adapter>> {
        crate::windows::scan(&self.root)
    }
}
