//! Real microphones, through cpal.

use crate::source::{AudioSource, Opened, SourceReporter, SourceSink};
use crate::{EngineError, ErrorKind, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use serde::Serialize;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::str::FromStr;
use std::time::Duration;

/// A microphone the person can choose. Mirrors `Microphone` in the contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Microphone {
    /// Stable across restarts. Pass it to `RecorderConfig::device_id`.
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// A guess. Bluetooth microphones open slowly and drop to phone quality.
    pub bluetooth: bool,
}

/// Lists microphones, default first. An empty list means none is plugged in.
///
/// Can take a few hundred milliseconds, so keep it off the UI thread.
pub fn list_microphones() -> Result<Vec<Microphone>> {
    guarded(|| {
        let host = cpal::default_host();
        let default = host.default_input_device().and_then(|d| d.id().ok()).map(|id| id.to_string());
        let mut found: Vec<Microphone> = Vec::new();
        for device in host.input_devices().map_err(|e| translate(&e, None))? {
            // One odd device must not hide the others.
            let Ok(Some(mut microphone)) = catch_unwind(AssertUnwindSafe(|| describe(&device))) else {
                continue;
            };
            microphone.is_default = default.as_deref() == Some(&microphone.id);
            if is_clutter(&microphone) || found.iter().any(|m| m.id == microphone.id) {
                continue;
            }
            found.push(microphone);
        }
        found.sort_by_key(|m| !m.is_default);
        Ok(found)
    })
}

fn describe(device: &cpal::Device) -> Option<Microphone> {
    let id = device.id().ok()?;
    let description = device.description().ok()?;
    let name = description.name().trim().to_string();
    let bluetooth = description.interface_type() == cpal::InterfaceType::Bluetooth
        || crate::system::is_bluetooth_endpoint(id.id())
        || sounds_like_bluetooth(&name);
    Some(Microphone { id: id.to_string(), name, is_default: false, bluetooth })
}

fn sounds_like_bluetooth(name: &str) -> bool {
    let name = name.to_lowercase();
    ["bluetooth", "airpods", "hands-free", "handsfree", "bluez"].iter().any(|w| name.contains(w))
}

/// ALSA lists every plug-in of its configuration as a device.
fn is_clutter(microphone: &Microphone) -> bool {
    if !cfg!(target_os = "linux") || microphone.is_default {
        return false;
    }
    let id = microphone.id.trim_start_matches("alsa:");
    ["hw:", "plughw:", "surround", "front:", "rear:", "side:", "center_lfe", "iec958", "spdif", "hdmi", "dmix", "dsnoop", "null", "oss", "lavrate", "samplerate", "speexrate", "jack", "usbstream", "upmix", "vdownmix"]
        .iter()
        .any(|w| id.starts_with(w))
}

/// Runs code that talks to audio drivers. A panic in there is an error here.
pub(crate) fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        Err(EngineError::new(
            ErrorKind::MicMissing,
            "The sound system did not answer. Unplug the microphone, plug it in again and retry.",
        ))
    })
}

/// E_ACCESSDENIED, as the text of a system error carries it.
const ACCESS_DENIED: &str = "-2147024891";

pub(crate) fn translate(error: &cpal::Error, name: Option<&str>) -> EngineError {
    use cpal::ErrorKind as Cpal;
    let name = name.unwrap_or("The microphone");
    let text = error.to_string();
    let denied = error.kind() == Cpal::PermissionDenied || text.contains(ACCESS_DENIED);
    let (kind, message) = match error.kind() {
        _ if denied => (ErrorKind::MicBlocked, blocked_message().to_string()),
        Cpal::DeviceBusy => (
            ErrorKind::MicBlocked,
            format!("{name} is in use by another app. Close that app, or choose another microphone."),
        ),
        Cpal::DeviceNotAvailable => (ErrorKind::MicMissing, no_microphone().message().to_string()),
        Cpal::HostUnavailable => (
            ErrorKind::MicMissing,
            "The sound service is not running. Restart the computer and try again.".to_string(),
        ),
        _ => (
            ErrorKind::MicMissing,
            format!("{name} could not be opened. Choose another microphone in settings."),
        ),
    };
    EngineError::new(kind, message).with_detail(text)
}

fn blocked_message() -> &'static str {
    if cfg!(windows) {
        "Windows blocks the microphone. Open Settings, Privacy and security, Microphone, and let desktop apps use it."
    } else {
        "The system blocks the microphone. Allow Uttered to use it in the privacy settings."
    }
}

pub(crate) fn no_microphone() -> EngineError {
    EngineError::new(ErrorKind::MicMissing, "No microphone found. Plug one in and try again.")
}

/// A microphone from the system, chosen by id or the default.
#[derive(Default)]
pub(crate) struct MicrophoneSource {
    wanted: Option<String>,
    open: Option<OpenDevice>,
}

struct OpenDevice {
    /// Id of the device in use.
    id: String,
    /// Dropping it stops the audio.
    _stream: SendStream,
}

/// cpal marks streams as `!Send` on some systems. The recorder keeps the source
/// on one thread from `open` to `close`, and `MicrophoneSource` crosses threads
/// only while `open` is `None`.
pub(crate) struct SendStream(#[allow(dead_code)] pub(crate) cpal::Stream);

// SAFETY: see above.
unsafe impl Send for SendStream {}

impl MicrophoneSource {
    pub fn new(device_id: Option<String>) -> Self {
        Self { wanted: device_id, open: None }
    }

    /// Id of the device that would be opened now. `None` when there is none.
    pub fn current(&self) -> Option<String> {
        guarded(|| self.resolve().map(|(device, _)| device.id().ok().map(|id| id.to_string()))).ok().flatten()
    }

    /// The device to use now, and whether it stands in for a missing one.
    fn resolve(&self) -> Result<(cpal::Device, bool)> {
        let host = cpal::default_host();
        if let Some(wanted) = &self.wanted {
            let found = cpal::DeviceId::from_str(wanted).ok().and_then(|id| host.device_by_id(&id));
            if let Some(device) = found.filter(|d| d.default_input_config().is_ok() || d.supports_input()) {
                return Ok((device, false));
            }
        }
        let default = host.default_input_device().ok_or_else(|| {
            if crate::system::microphone_access() == crate::MicrophoneAccess::Denied {
                EngineError::new(ErrorKind::MicBlocked, blocked_message())
            } else {
                no_microphone()
            }
        })?;
        // Ask for the device by its own id. A "default" stream reports trouble
        // whenever the default changes, even when it keeps working.
        let device = default.id().ok().and_then(|id| host.device_by_id(&id)).unwrap_or(default);
        Ok((device, self.wanted.is_some()))
    }
}

impl AudioSource for MicrophoneSource {
    fn open(&mut self, sink: SourceSink, reporter: SourceReporter) -> Result<Opened> {
        self.close();
        guarded(|| {
            if crate::system::microphone_access() == crate::MicrophoneAccess::Denied {
                return Err(EngineError::new(ErrorKind::MicBlocked, blocked_message()));
            }
            let (device, fallback) = self.resolve()?;
            let about = describe(&device);
            let name = about.as_ref().map_or("The microphone", |m| m.name.as_str());
            let config = input_config(&device).map_err(|e| translate(&e, Some(name)))?;
            let stream = build_stream(&device, &config, sink, reporter, name)?;
            stream.play().map_err(|e| translate(&e, Some(name)))?;
            let opened = Opened {
                sample_rate: config.sample_rate(),
                name: name.to_string(),
                bluetooth: about.as_ref().is_some_and(|m| m.bluetooth),
                fallback,
            };
            self.open = Some(OpenDevice {
                id: about.map(|m| m.id).unwrap_or_default(),
                _stream: SendStream(stream),
            });
            Ok(opened)
        })
    }

    fn close(&mut self) {
        if let Some(open) = self.open.take() {
            // Stopping a device that is already gone may panic in a driver.
            let _ = catch_unwind(AssertUnwindSafe(move || drop(open)));
        }
    }

    fn select(&mut self, device_id: Option<String>) {
        self.wanted = device_id;
    }

    fn is_stale(&self) -> bool {
        let Some(open) = &self.open else { return false };
        guarded(|| self.resolve().map(|(device, _)| device.id().map(|id| id.to_string())))
            .is_ok_and(|id| id.is_ok_and(|id| id != open.id))
    }

    fn is_bluetooth(&self) -> bool {
        guarded(|| Ok(describe(&self.resolve()?.0).is_some_and(|m| m.bluetooth))).unwrap_or(false)
    }
}

/// The device's own format. Windows only accepts that one for microphones.
fn input_config(device: &cpal::Device) -> Result<cpal::SupportedStreamConfig, cpal::Error> {
    device.default_input_config().or_else(|error| {
        // Some ALSA devices have no default. Take the range closest to 48 kHz.
        let ranges = device.supported_input_configs()?;
        ranges
            .min_by_key(|r| (r.channels() > 2, r.channels()))
            .map(|r| {
                let rate = 48_000u32.clamp(r.min_sample_rate(), r.max_sample_rate());
                r.with_sample_rate(rate)
            })
            .ok_or(error)
    })
}

pub(crate) fn build_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    sink: SourceSink,
    reporter: SourceReporter,
    name: &str,
) -> Result<cpal::Stream> {
    fn typed<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        mut sink: SourceSink,
        reporter: SourceReporter,
        name: String,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let channels = config.channels;
        device.build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let samples = data.iter().map(|s| f32::from_sample_(*s));
                sink.frames(samples, data.len(), channels);
            },
            move |error: cpal::Error| {
                use cpal::ErrorKind as Cpal;
                match error.kind() {
                    // A short gap, or a wish that was not granted. Audio goes on.
                    Cpal::Xrun | Cpal::RealtimeDenied | Cpal::DeviceChanged => {}
                    _ => reporter.shaky(lost(&name).with_detail(error)),
                }
            },
            Some(Duration::from_secs(4)),
        )
    }

    let stream_config = config.config();
    let owned = name.to_string();
    let made = match config.sample_format() {
        SampleFormat::F32 => typed::<f32>(device, stream_config, sink, reporter, owned),
        SampleFormat::F64 => typed::<f64>(device, stream_config, sink, reporter, owned),
        SampleFormat::I8 => typed::<i8>(device, stream_config, sink, reporter, owned),
        SampleFormat::I16 => typed::<i16>(device, stream_config, sink, reporter, owned),
        SampleFormat::I24 => typed::<cpal::I24>(device, stream_config, sink, reporter, owned),
        SampleFormat::I32 => typed::<i32>(device, stream_config, sink, reporter, owned),
        SampleFormat::I64 => typed::<i64>(device, stream_config, sink, reporter, owned),
        SampleFormat::U8 => typed::<u8>(device, stream_config, sink, reporter, owned),
        SampleFormat::U16 => typed::<u16>(device, stream_config, sink, reporter, owned),
        SampleFormat::U32 => typed::<u32>(device, stream_config, sink, reporter, owned),
        SampleFormat::U64 => typed::<u64>(device, stream_config, sink, reporter, owned),
        _ => Err(cpal::Error::new(cpal::ErrorKind::UnsupportedConfig)),
    };
    made.map_err(|e| translate(&e, Some(name)))
}

pub(crate) fn lost(name: &str) -> EngineError {
    EngineError::new(
        ErrorKind::MicLost,
        format!("{name} was disconnected. What you said up to then is kept."),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_never_fails_without_a_sound_card() {
        // On a computer with microphones: at most one default, and it is first.
        let list = list_microphones().unwrap_or_default();
        assert!(list.iter().skip(1).all(|m| !m.is_default));
    }

    #[test]
    fn errors_tell_blocked_from_missing_and_busy() {
        use cpal::{Error, ErrorKind as Cpal};
        let kind = |e: Error| translate(&e, Some("Desk mic")).kind();
        assert_eq!(kind(Error::new(Cpal::PermissionDenied)), ErrorKind::MicBlocked);
        assert_eq!(kind(Error::new(Cpal::DeviceNotAvailable)), ErrorKind::MicMissing);
        // What Windows says when the privacy switch is off, in any language.
        let denied = Error::with_message(
            Cpal::BackendError,
            "Failed to initialize audio client: Zugriff verweigert (os error -2147024891)",
        );
        assert_eq!(kind(denied), ErrorKind::MicBlocked);
        let busy = translate(&Error::new(Cpal::DeviceBusy), Some("Desk mic"));
        assert_eq!(busy.kind(), ErrorKind::MicBlocked);
        assert!(busy.message().starts_with("Desk mic is in use by another app"));
    }

    #[test]
    fn guesses_bluetooth_from_the_name() {
        assert!(sounds_like_bluetooth("Headset (AirPods Pro Hands-Free AG Audio)"));
        assert!(sounds_like_bluetooth("Bluetooth Audio"));
        assert!(!sounds_like_bluetooth("Microphone (Realtek High Definition Audio)"));
    }

    #[test]
    fn a_panicking_driver_is_an_error() {
        let result: Result<()> = guarded(|| panic!("driver bug"));
        assert_eq!(result.unwrap_err().kind(), ErrorKind::MicMissing);
    }

    #[test]
    fn a_missing_microphone_never_panics() {
        let (sink, reporter, _output) = crate::source::pipe();
        let mut source = MicrophoneSource::new(Some("wasapi:{not-there}".into()));
        if let Ok(opened) = source.open(sink, reporter) {
            assert!(opened.fallback, "the default must be reported as a stand-in");
        }
        source.close();
        let _ = source.is_stale();
        let _ = source.is_bluetooth();
    }
}
