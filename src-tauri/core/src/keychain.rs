//! The API key for polish, in the system's own keychain. If there is no
//! keychain, the key is kept in memory until Uttered quits.
use crate::model::{AppError, Result};
use parking_lot::Mutex;

const SERVICE: &str = "app.uttered.desktop";
const USER: &str = "polish-key";

static MEMORY: Mutex<Option<String>> = Mutex::new(None);

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn entry() -> Result<keyring_core::Entry, String> {
    use std::sync::OnceLock;
    static READY: OnceLock<Result<(), String>> = OnceLock::new();
    READY
        .get_or_init(|| {
            #[cfg(target_os = "windows")]
            let store = windows_native_keyring_store::Store::new();
            #[cfg(target_os = "linux")]
            let store = zbus_secret_service_keyring_store::Store::new();
            store.map(|s| keyring_core::set_default_store(s)).map_err(|e| e.to_string())
        })
        .clone()?;
    keyring_core::Entry::new(SERVICE, USER).map_err(|e| e.to_string())
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
pub fn get() -> Option<String> {
    if let Some(key) = MEMORY.lock().clone() {
        return Some(key);
    }
    entry().ok()?.get_password().ok().filter(|k| !k.is_empty())
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
pub fn set(key: Option<&str>) -> Result<()> {
    *MEMORY.lock() = None;
    let key = key.map(str::trim).filter(|k| !k.is_empty());
    match (entry(), key) {
        (Ok(e), Some(k)) => match e.set_password(k) {
            Ok(()) => return Ok(()),
            // Error texts can quote the value, so they are not logged.
            Err(_) => log::warn!("keychain: saving was refused"),
        },
        (Ok(e), None) => {
            return match e.delete_credential() {
                Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
                Err(_) => Err(AppError::new("keychain", "The key could not be removed. Remove it in the system's password manager.")),
            }
        }
        (Err(e), _) => log::warn!("keychain: not available: {e}"),
    }
    if let Some(k) = key {
        *MEMORY.lock() = Some(k.to_string());
        log::warn!("keychain: the key is kept until Uttered quits");
    }
    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn get() -> Option<String> {
    let _ = (SERVICE, USER);
    MEMORY.lock().clone()
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn set(key: Option<&str>) -> Result<()> {
    *MEMORY.lock() = key.map(str::to_string);
    let _: Option<AppError> = None;
    Ok(())
}
