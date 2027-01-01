//! Small questions to the operating system.

use serde::Serialize;

/// Whether the system lets apps use the microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MicrophoneAccess {
    Granted,
    Denied,
    /// The system does not say. Opening the microphone will tell.
    Unknown,
}

/// Reads the microphone privacy switch without opening the microphone.
///
/// Windows has three switches that matter to a desktop app: the one for the
/// whole computer, the one for the user, and the one for desktop apps.
pub fn microphone_access() -> MicrophoneAccess {
    imp::microphone_access()
}

/// True when the endpoint is a Bluetooth headset. `id` is the system's own id.
pub(crate) fn is_bluetooth_endpoint(id: &str) -> bool {
    imp::is_bluetooth_endpoint(id)
}

/// True for the phone side of a Bluetooth headset. Using it takes the headset
/// out of music quality.
#[cfg(windows)]
pub(crate) fn is_hands_free(id: &str) -> bool {
    imp::bus_of(id).is_some_and(|bus| bus.starts_with("BTHHFENUM"))
}

/// Real processor cores this app may use.
pub(crate) fn cores() -> usize {
    let logical = std::thread::available_parallelism().map_or(2, |n| n.get());
    num_cpus::get_physical().clamp(1, logical)
}

/// Processor threads that help with recognition.
pub(crate) fn decode_threads() -> i32 {
    // More than this hardly helps, and the rest of the computer stays responsive.
    cores().min(MAX_THREADS) as i32
}

const MAX_THREADS: usize = 4;

/// What the speech library needs from the processor.
pub(crate) fn missing_cpu_feature() -> Option<&'static str> {
    #[cfg(target_arch = "x86_64")]
    {
        if !std::arch::is_x86_feature_detected!("sse4.1") {
            return Some("SSE4.1");
        }
    }
    None
}

/// Free space for this user on the disk that holds `path`.
pub(crate) fn free_bytes(path: &std::path::Path) -> std::io::Result<u64> {
    fs4::available_space(path)
}

#[cfg(windows)]
mod imp {
    use super::MicrophoneAccess;
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Devices::Properties::DEVPKEY_Device_EnumeratorName;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
    };

    const CONSENT: PCWSTR = w!(
        r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone"
    );
    const CONSENT_DESKTOP: PCWSTR = w!(
        r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged"
    );

    pub fn microphone_access() -> MicrophoneAccess {
        let switches = [
            (HKEY_LOCAL_MACHINE, CONSENT),
            (HKEY_CURRENT_USER, CONSENT),
            (HKEY_CURRENT_USER, CONSENT_DESKTOP),
        ]
        .map(|(root, key)| consent(root, key));
        if switches.contains(&Some(false)) {
            MicrophoneAccess::Denied
        } else if switches.contains(&Some(true)) {
            MicrophoneAccess::Granted
        } else {
            MicrophoneAccess::Unknown
        }
    }

    /// `None` when the value is missing or says something new.
    fn consent(root: HKEY, key: PCWSTR) -> Option<bool> {
        let mut text = [0u16; 16];
        let mut bytes = std::mem::size_of_val(&text) as u32;
        // SAFETY: the buffer and its size belong together; the call ends the
        // text with a zero.
        let result = unsafe {
            RegGetValueW(
                root,
                key,
                w!("Value"),
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        if result.is_err() {
            return None;
        }
        let length = text.iter().position(|c| *c == 0).unwrap_or(text.len());
        match String::from_utf16_lossy(&text[..length]).as_str() {
            "Allow" => Some(true),
            "Deny" => Some(false),
            _ => None,
        }
    }

    /// BTHENUM is the music profile, BTHHFENUM the headset profile.
    pub fn is_bluetooth_endpoint(id: &str) -> bool {
        bus_of(id).is_some_and(|bus| bus.starts_with("BTH"))
    }

    /// What connects a sound device to the computer, such as `USB`.
    pub fn bus_of(id: &str) -> Option<String> {
        // SAFETY: plain COM calls. Initialising twice is allowed, and the
        // objects are released before the function returns.
        let name = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            (|| -> windows::core::Result<String> {
                let all: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let device = all.GetDevice(&HSTRING::from(id))?;
                let store = device.OpenPropertyStore(STGM_READ)?;
                let key = PROPERTYKEY {
                    fmtid: DEVPKEY_Device_EnumeratorName.fmtid,
                    pid: DEVPKEY_Device_EnumeratorName.pid,
                };
                Ok(store.GetValue(&key)?.to_string())
            })()
        };
        name.ok().map(|n| n.to_uppercase())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::MicrophoneAccess;

    pub fn microphone_access() -> MicrophoneAccess {
        MicrophoneAccess::Unknown
    }

    pub fn is_bluetooth_endpoint(_id: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_sensible_on_this_computer() {
        let threads = decode_threads();
        assert!((1..=MAX_THREADS as i32).contains(&threads));
        assert_eq!(missing_cpu_feature(), None);
        assert!(free_bytes(std::path::Path::new(".")).unwrap() > 0);
        // Must not panic, whatever the system says.
        let _ = microphone_access();
        assert!(!is_bluetooth_endpoint("no such device"));
    }
}
