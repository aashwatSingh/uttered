//! What the computer plays, recorded from the output devices themselves.
//!
//! Windows can also record single programs, or all but one. That gives silence
//! for calls in the Teams app, so it is not used here:
//! <https://github.com/microsoft/Windows-classic-samples/issues/414>

use super::inputs::{Found, Input, Inputs};
use crate::devices::{build_stream, guarded, translate, SendStream};
use crate::source::{AudioSource, Opened, SourceReporter, SourceSink};
use crate::{EngineError, ErrorKind, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::str::FromStr;
use windows::core::Interface;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eRender, AudioSessionStateActive, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::GetCurrentProcessId;

/// The default output, the default for calls, and every other one that another
/// program plays on.
pub(super) struct Outputs;

impl Inputs for Outputs {
    fn find(&mut self) -> Option<Found> {
        // SAFETY: plain COM calls. Initialising twice is allowed, and every
        // object is released before the function returns.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            look().ok()
        }
    }

    fn open(&mut self, name: &str) -> Result<Input> {
        Input::open(Box::new(OutputSource { id: name.to_string(), open: None }))
    }

    fn never_silent(&self) -> bool {
        false
    }

    fn nothing(&self) -> EngineError {
        no_output()
    }
}

pub(super) fn no_output() -> EngineError {
    EngineError::new(
        ErrorKind::NoOutput,
        "No loudspeaker or headphones found, so the other side cannot be recorded. Plug some in and try again.",
    )
}

unsafe fn look() -> windows::core::Result<Found> {
    let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let mut found = Found::default();
    let devices = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
    for i in 0..devices.GetCount()? {
        // One odd device must not hide the others.
        let Ok(device) = devices.Item(i) else { continue };
        let Ok(id) = id_of(&device) else { continue };
        if plays_something(&device).unwrap_or(false) {
            found.playing.push(id.clone());
        }
        found.there.push(id);
    }
    found.wanted = found.playing.clone();
    for role in [eConsole, eCommunications] {
        let Ok(id) = all.GetDefaultAudioEndpoint(eRender, role).and_then(|d| id_of(&d)) else { continue };
        // Opening a hands-free output puts a headset into phone quality. Once a
        // call plays on it, it is in phone quality anyway.
        if !found.wanted.contains(&id) && !crate::system::is_hands_free(&id) {
            found.wanted.push(id);
        }
    }
    Ok(found)
}

/// Whether a program other than this one has a stream running on it.
unsafe fn plays_something(device: &IMMDevice) -> windows::core::Result<bool> {
    let ours = GetCurrentProcessId();
    let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
    let sessions = manager.GetSessionEnumerator()?;
    for s in 0..sessions.GetCount()? {
        let session: IAudioSessionControl2 = sessions.GetSession(s)?.cast()?;
        if session.GetState()? == AudioSessionStateActive && session.GetProcessId().unwrap_or(0) != ours {
            return Ok(true);
        }
    }
    Ok(false)
}

unsafe fn id_of(device: &IMMDevice) -> windows::core::Result<String> {
    let text = device.GetId()?;
    let id = text.to_string().unwrap_or_default();
    CoTaskMemFree(Some(text.0.cast()));
    Ok(id)
}

/// One output, by its Windows id.
struct OutputSource {
    id: String,
    open: Option<SendStream>,
}

impl AudioSource for OutputSource {
    fn open(&mut self, sink: SourceSink, reporter: SourceReporter) -> Result<Opened> {
        self.close();
        guarded(|| {
            // By its own id, not as "the default": cpal ends a default stream
            // when another device becomes the default.
            let device = cpal::DeviceId::from_str(&format!("wasapi:{}", self.id))
                .ok()
                .and_then(|id| cpal::default_host().device_by_id(&id))
                .ok_or_else(no_output)?;
            let name = device.description().map_or_else(|_| "The output".into(), |d| d.name().trim().to_string());
            // Opening an output for input is how cpal records what it plays. It
            // takes the format that the device plays in.
            let config = device.default_output_config().map_err(|e| translate(&e, Some(&name)))?;
            let stream = build_stream(&device, &config, sink, reporter, &name)?;
            stream.play().map_err(|e| translate(&e, Some(&name)))?;
            self.open = Some(SendStream(stream));
            Ok(Opened { sample_rate: config.sample_rate(), name, bluetooth: false, fallback: false })
        })
    }

    fn close(&mut self) {
        if let Some(stream) = self.open.take() {
            // Stopping a device that is already gone may panic in a driver.
            let _ = catch_unwind(AssertUnwindSafe(move || drop(stream)));
        }
    }
}
