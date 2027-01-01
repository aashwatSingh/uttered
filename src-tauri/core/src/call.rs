//! Whether another program is recording from a microphone, which in practice
//! means a call. Uttered then makes no sounds: the others would hear them.
//!
//! Windows says which programs have a capture stream running. Nothing is listened
//! to, and nothing about those programs is kept. Muting yourself inside a meeting
//! usually leaves its stream running, so that still counts.

/// False where the system cannot tell.
pub fn in_call() -> bool {
    others_recording().unwrap_or_else(|e| {
        log::info!("call: cannot look at the microphones: {e}");
        false
    })
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn others_recording() -> Result<bool, String> {
    Ok(false)
}

#[cfg(target_os = "windows")]
pub(crate) fn others_recording() -> windows::core::Result<bool> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    // SAFETY: paired, and everything that uses COM is dropped before it ends.
    unsafe {
        let started = CoInitializeEx(None, COINIT_MULTITHREADED);
        let found = look();
        if started.is_ok() {
            CoUninitialize();
        }
        found
    }
}

#[cfg(target_os = "windows")]
unsafe fn look() -> windows::core::Result<bool> {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::{
        eCapture, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
        IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows::Win32::System::Threading::GetCurrentProcessId;

    let ours = GetCurrentProcessId();
    let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    // Every microphone: a call may use another one than Uttered does.
    let devices = all.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
    for d in 0..devices.GetCount()? {
        let manager: IAudioSessionManager2 = devices.Item(d)?.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for s in 0..sessions.GetCount()? {
            let session: IAudioSessionControl2 = sessions.GetSession(s)?.cast()?;
            // A process id of 0 stands for several processes, none of them ours.
            if session.GetState()? == AudioSessionStateActive && session.GetProcessId().unwrap_or(0) != ours {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_for_a_call_works_without_one() {
        others_recording().unwrap();
    }

    /// Needs a microphone, so it is run by hand or on a machine set up for it:
    /// `cargo test -p uttered-core -- --ignored another_program`.
    #[test]
    #[ignore]
    #[cfg(target_os = "windows")]
    fn another_program_recording_is_a_call_and_our_own_is_not() {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use std::time::Duration;
        const CHILD: &str = "UTTERED_TEST_HOLD_MICROPHONE";
        const NAME: &str = "call::tests::another_program_recording_is_a_call_and_our_own_is_not";

        let record = || {
            let device = cpal::default_host().default_input_device().expect("a microphone");
            let config: cpal::StreamConfig = device.default_input_config().unwrap().into();
            let stream = device.build_input_stream(config, |_: &[f32], _: &_| {}, |_| {}, None).unwrap();
            stream.play().unwrap();
            stream
        };
        if std::env::var_os(CHILD).is_some() {
            let _stream = record();
            std::thread::sleep(Duration::from_secs(8));
            return;
        }

        assert!(!in_call(), "something holds the microphone already");
        let ours = record();
        std::thread::sleep(Duration::from_secs(1));
        assert!(!in_call(), "our own recording is not a call");
        drop(ours);

        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--ignored"])
            .env(CHILD, "1")
            .spawn()
            .unwrap();
        let seen = (0..60).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            in_call()
        });
        assert!(child.wait().unwrap().success(), "the other program could not record");
        assert!(seen, "another program recording was not noticed");
        std::thread::sleep(Duration::from_secs(1));
        assert!(!in_call(), "it is over");
    }
}
