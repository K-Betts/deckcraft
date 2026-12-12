//! API keys in the system credential store (the macOS Keychain), one entry per cloud provider.
//! Keys are never written to settings files and never logged.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::provider::Provider;

const SERVICE: &str = "DeckCraft Ask AI";

pub trait KeyStore: Send + Sync {
    fn get(&self, provider: Provider) -> Result<Option<String>, String>;
    fn set(&self, provider: Provider, key: &str) -> Result<(), String>;
    fn delete(&self, provider: Provider) -> Result<(), String>;
}

/// The system keychain.
pub struct Keychain;

fn entry(provider: Provider) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, provider.id()).map_err(|e| format!("keychain: {e}"))
}

impl KeyStore for Keychain {
    fn get(&self, provider: Provider) -> Result<Option<String>, String> {
        match entry(provider)?.get_password() {
            Ok(k) => Ok(Some(k).filter(|k| !k.is_empty())),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("keychain: {e}")),
        }
    }

    fn set(&self, provider: Provider, key: &str) -> Result<(), String> {
        entry(provider)?.set_password(key).map_err(|e| format!("keychain: {e}"))
    }

    fn delete(&self, provider: Provider) -> Result<(), String> {
        match entry(provider)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("keychain: {e}")),
        }
    }
}

/// Keys in memory, for tests.
#[derive(Default)]
pub struct Memory(pub Mutex<HashMap<Provider, String>>);

impl KeyStore for Memory {
    fn get(&self, provider: Provider) -> Result<Option<String>, String> {
        Ok(self.0.lock().map_err(|e| e.to_string())?.get(&provider).cloned())
    }

    fn set(&self, provider: Provider, key: &str) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.insert(provider, key.to_string());
        Ok(())
    }

    fn delete(&self, provider: Provider) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.remove(&provider);
        Ok(())
    }
}
