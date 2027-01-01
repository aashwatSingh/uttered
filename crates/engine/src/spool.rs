//! Recordings on disk: written while the person speaks, readable after a crash.

use crate::{resample, EngineError, ErrorKind, Result, SAMPLE_RATE};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Files being written end in this. It goes when the recording is finished.
const PARTIAL: &str = "part";
pub(crate) const HEADER: usize = 44;
/// Audio reaches the disk at least this often.
const FLUSH_SAMPLES: u64 = SAMPLE_RATE as u64 / 4;
/// Largest file `read_wav` accepts: over two hours of 48 kHz stereo.
const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;

/// A recording found on disk that nobody finished, for example after a crash.
#[derive(Debug, Clone)]
pub struct RecoveredRecording {
    pub path: PathBuf,
    pub duration: Duration,
    pub created: SystemTime,
    /// True when the app went away in the middle of recording. False when the
    /// recording was complete but its file was never deleted or moved.
    pub cut_short: bool,
}

/// Writes 16 kHz mono 16-bit WAV.
pub(crate) struct SpoolWriter {
    file: BufWriter<File>,
    partial: PathBuf,
    finished: PathBuf,
    samples: u64,
    unflushed: u64,
}

impl SpoolWriter {
    pub fn create(dir: &Path) -> io::Result<Self> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        create_private_dir(dir)?;
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        loop {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let finished = dir.join(format!("rec-{millis}-{n}.wav"));
            let partial = finished.with_extension(format!("wav.{PARTIAL}"));
            if finished.exists() {
                continue;
            }
            match private_file(&partial) {
                Ok(mut file) => {
                    file.write_all(&header(0))?;
                    return Ok(Self {
                        file: BufWriter::with_capacity(16 * 1024, file),
                        partial,
                        finished,
                        samples: 0,
                        unflushed: 0,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Where the recording will be when it is finished.
    pub fn path(&self) -> &Path {
        &self.finished
    }

    pub fn write(&mut self, pcm: &[f32]) -> io::Result<()> {
        for sample in pcm {
            self.file.write_all(&to_i16(*sample).to_le_bytes())?;
        }
        self.samples += pcm.len() as u64;
        self.unflushed += pcm.len() as u64;
        if self.unflushed >= FLUSH_SAMPLES {
            self.unflushed = 0;
            self.file.flush()?;
        }
        Ok(())
    }

    /// Fixes the header and gives the file its final name.
    pub fn finish(mut self) -> io::Result<PathBuf> {
        self.file.flush()?;
        let file = self.file.get_mut();
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&header(self.samples))?;
        drop(self.file);
        crate::files::rename_patiently(&self.partial, &self.finished)?;
        Ok(self.finished)
    }

    pub fn discard(self) {
        let partial = self.partial;
        drop(self.file);
        let _ = fs::remove_file(partial);
    }
}

pub(crate) fn to_i16(sample: f32) -> i16 {
    // `as` saturates and turns NaN into 0.
    (sample * 32_767.0).round() as i16
}

pub(crate) fn header(samples: u64) -> [u8; HEADER] {
    let data = (samples * 2).min(u64::from(u32::MAX) - 36) as u32;
    let mut h = [0u8; HEADER];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(data + 36).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&1u16.to_le_bytes());
    h[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

/// Only the user may read recordings. Windows profile folders already are private.
pub(crate) fn create_private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    fs::create_dir_all(dir)
}

pub(crate) fn private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Repairs and lists the recordings left in `dir`, oldest first. Files with no
/// audio in them are removed. Call it at start-up, before any recording, and
/// only from one running copy of the app.
///
/// Recordings you decide to keep, for instance for the history, should be moved
/// out of `dir`, or they show up here again with `cut_short: false`.
pub fn recover_recordings(dir: impl AsRef<Path>) -> Result<Vec<RecoveredRecording>> {
    let dir = dir.as_ref();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(read_error(dir, &e)),
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let cut_short = name.ends_with(".wav.part");
        if !name.starts_with("rec-") || !(cut_short || name.ends_with(".wav")) {
            continue;
        }
        // One bad file must not hide the others.
        if let Some(recording) = recover_one(&path, cut_short) {
            found.push(recording);
        }
    }
    found.sort_by_key(|r| r.created);
    Ok(found)
}

fn recover_one(path: &Path, cut_short: bool) -> Option<RecoveredRecording> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let created = created_from_name(path).or_else(|| meta.modified().ok()).unwrap_or(UNIX_EPOCH);
    let audio_bytes = meta.len().saturating_sub(HEADER as u64);
    if audio_bytes < 2 {
        let _ = fs::remove_file(path);
        return None;
    }
    let mut path = path.to_path_buf();
    if cut_short {
        let mut file = OpenOptions::new().write(true).open(&path).ok()?;
        file.write_all(&header(audio_bytes / 2)).ok()?;
        drop(file);
        let finished = path.with_extension("");
        if !finished.exists() && crate::files::rename_patiently(&path, &finished).is_ok() {
            path = finished;
        }
    }
    let duration = Duration::from_secs_f64(audio_bytes as f64 / 2.0 / f64::from(SAMPLE_RATE));
    Some(RecoveredRecording { path, duration, created, cut_short })
}

/// `rec-<millis>-<n>.wav` holds the start time, which file dates do not keep.
fn created_from_name(path: &Path) -> Option<SystemTime> {
    let millis = path.file_name()?.to_str()?.split('-').nth(1)?.parse::<u64>().ok()?;
    UNIX_EPOCH.checked_add(Duration::from_millis(millis))
}

fn read_error(path: &Path, detail: &dyn std::fmt::Display) -> EngineError {
    EngineError::new(ErrorKind::Io, "The recording could not be read.")
        .with_detail(format!("{}: {detail}", path.display()))
}

/// Sample data of a WAV file before any conversion.
pub(crate) struct WavData {
    pub sample_rate: u32,
    pub channels: u16,
    pub interleaved: Vec<f32>,
}

/// Reads any WAV file as 16 kHz mono, even when its header was cut short.
pub fn read_wav(path: impl AsRef<Path>) -> Result<Vec<f32>> {
    let wav = read_wav_data(path.as_ref())?;
    Ok(resample::to_16k(downmix(wav.interleaved, wav.channels), wav.sample_rate))
}

pub(crate) fn downmix(interleaved: Vec<f32>, channels: u16) -> Vec<f32> {
    if channels <= 1 {
        return interleaved;
    }
    let scale = 1.0 / f32::from(channels);
    interleaved
        .chunks_exact(usize::from(channels))
        .map(|frame| frame.iter().sum::<f32>() * scale)
        .collect()
}

pub(crate) fn read_wav_data(path: &Path) -> Result<WavData> {
    let file = File::open(path).map_err(|e| read_error(path, &e))?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE).read_to_end(&mut bytes).map_err(|e| read_error(path, &e))?;
    parse_wav(&bytes).ok_or_else(|| read_error(path, &"not a WAV file this app can read"))
}

/// `None` when this is not PCM or float WAV. Sizes in the header are hints:
/// a crash leaves them at zero, and some programs write nonsense.
fn parse_wav(bytes: &[u8]) -> Option<WavData> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let u16_at = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));

    let mut at = 12;
    let mut format = None;
    loop {
        let id = bytes.get(at..at + 4)?;
        let size = u32_at(at + 4)? as usize;
        let body = at + 8;
        if id == b"fmt " {
            let mut tag = u16_at(body)?;
            if tag == 0xFFFE {
                tag = u16_at(body + 24)?; // WAVE_FORMAT_EXTENSIBLE
            }
            format = Some((tag, u16_at(body + 2)?, u32_at(body + 4)?, u16_at(body + 14)?));
        } else if id == b"data" {
            let (tag, channels, sample_rate, bits) = format?;
            if channels == 0 || !(1_000..=768_000).contains(&sample_rate) {
                return None;
            }
            let rest = &bytes[body.min(bytes.len())..];
            // Zero or too large means the writer never came back to fix it.
            let data = if size == 0 || size > rest.len() { rest } else { &rest[..size] };
            let interleaved = decode_samples(data, tag, bits)?;
            return Some(WavData { sample_rate, channels, interleaved });
        }
        at = body.checked_add(size)?.checked_add(size & 1)?;
    }
}

fn decode_samples(data: &[u8], tag: u16, bits: u16) -> Option<Vec<f32>> {
    // Broken floats would poison every later step.
    let clean = |s: f32| if s.is_finite() { s.clamp(-8.0, 8.0) } else { 0.0 };
    Some(match (tag, bits) {
        (1, 8) => data.iter().map(|b| (f32::from(*b) - 128.0) / 128.0).collect(),
        (1, 16) => data
            .chunks_exact(2)
            .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0)
            .collect(),
        (1, 24) => data
            .chunks_exact(3)
            .map(|b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0)
            .collect(),
        (1, 32) => data
            .chunks_exact(4)
            .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0)
            .collect(),
        (3, 32) => data
            .chunks_exact(4)
            .map(|b| clean(f32::from_le_bytes([b[0], b[1], b[2], b[3]])))
            .collect(),
        (3, 64) => data
            .chunks_exact(8)
            .map(|b| clean(f64::from_le_bytes(b.try_into().unwrap_or_default()) as f32))
            .collect(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(n: usize) -> Vec<f32> {
        (0..n).map(|i| ((i as f32) * 0.05).sin() * 0.8).collect()
    }

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-4)
    }

    /// Any WAV, for the reader tests.
    fn wav(tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut out = header(0).to_vec();
        out[20..22].copy_from_slice(&tag.to_le_bytes());
        out[22..24].copy_from_slice(&channels.to_le_bytes());
        out[24..28].copy_from_slice(&rate.to_le_bytes());
        out[34..36].copy_from_slice(&bits.to_le_bytes());
        out[40..44].copy_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn what_goes_in_comes_out() {
        let dir = tempfile::tempdir().unwrap();
        let pcm = ramp(20_000);
        let mut spool = SpoolWriter::create(dir.path()).unwrap();
        for part in pcm.chunks(333) {
            spool.write(part).unwrap();
        }
        let path = spool.finish().unwrap();
        assert!(close(&read_wav(&path).unwrap(), &pcm));
        let bytes = fs::read(&path).unwrap();
        assert_eq!(bytes[40..44], (40_000u32).to_le_bytes());
    }

    #[test]
    fn a_killed_recording_is_recovered() {
        let dir = tempfile::tempdir().unwrap();
        let pcm = ramp(16_000);
        let mut spool = SpoolWriter::create(dir.path()).unwrap();
        spool.write(&pcm).unwrap();
        // The process dies: nobody fixes the header or renames the file.
        std::mem::forget(spool);

        let found = recover_recordings(dir.path()).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].cut_short);
        assert_eq!(found[0].duration, Duration::from_secs(1));
        assert!(found[0].path.extension().unwrap() == "wav");
        assert!(found[0].created.elapsed().unwrap() < Duration::from_secs(60));
        assert!(close(&read_wav(&found[0].path).unwrap(), &pcm));

        // A second start finds the repaired file, no longer marked as cut short.
        let again = recover_recordings(dir.path()).unwrap();
        assert_eq!((again.len(), again[0].cut_short), (1, false));
    }

    #[test]
    fn recovery_ignores_strangers_and_removes_empty_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("holiday.wav"), b"mine").unwrap();
        fs::write(dir.path().join("rec-1-0.wav.part"), header(0)).unwrap();
        fs::write(dir.path().join("rec-2-0.wav.part"), b"RI").unwrap();
        assert!(recover_recordings(dir.path()).unwrap().is_empty());
        let left: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["holiday.wav"]);
        assert!(recover_recordings(dir.path().join("missing")).unwrap().is_empty());
    }

    #[test]
    fn recovery_sorts_by_start_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut audio = header(0).to_vec();
        audio.extend([1u8; 3_201]); // odd length: the last sample is half written
        for millis in [3_000u64, 1_000, 2_000] {
            fs::write(dir.path().join(format!("rec-{millis}-0.wav.part")), &audio).unwrap();
        }
        let found = recover_recordings(dir.path()).unwrap();
        let order: Vec<_> = found
            .iter()
            .map(|r| r.created.duration_since(UNIX_EPOCH).unwrap().as_millis())
            .collect();
        assert_eq!(order, [1_000, 2_000, 3_000]);
        assert_eq!(read_wav(&found[0].path).unwrap().len(), 1_600);
    }

    #[test]
    fn reads_every_common_sample_type() {
        let value = 0.5f32;
        let cases: [(u16, u16, Vec<u8>); 6] = [
            (1, 8, vec![192]),
            (1, 16, 16_384i16.to_le_bytes().to_vec()),
            (1, 24, vec![0, 0, 0x40]),
            (1, 32, (1i32 << 30).to_le_bytes().to_vec()),
            (3, 32, value.to_le_bytes().to_vec()),
            (3, 64, 0.5f64.to_le_bytes().to_vec()),
        ];
        for (tag, bits, sample) in cases {
            let parsed = parse_wav(&wav(tag, 1, 16_000, bits, &sample.repeat(10))).unwrap();
            assert_eq!(parsed.interleaved, vec![value; 10], "{tag}/{bits}");
        }
    }

    #[test]
    fn mixes_stereo_and_changes_rate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        // Left +0.5, right 0: the average is 0.25.
        let frame = [16_384i16.to_le_bytes(), 0i16.to_le_bytes()].concat();
        fs::write(&path, wav(1, 2, 48_000, 16, &frame.repeat(48_000))).unwrap();
        let pcm = read_wav(&path).unwrap();
        assert_eq!(pcm.len(), 16_000);
        assert!((pcm[8_000] - 0.25).abs() < 1e-3);
    }

    #[test]
    fn junk_is_refused_without_panic() {
        assert!(parse_wav(b"").is_none());
        assert!(parse_wav(b"RIFF\0\0\0\0WAVE").is_none());
        assert!(parse_wav(&wav(1, 0, 16_000, 16, &[0; 8])).is_none());
        assert!(parse_wav(&wav(1, 1, 0, 16, &[0; 8])).is_none());
        assert!(parse_wav(&wav(7, 1, 8_000, 8, &[0; 8])).is_none());
        // Every possible truncation of a good file.
        let good = wav(1, 1, 16_000, 16, &[7; 64]);
        for cut in 0..good.len() {
            let _ = parse_wav(&good[..cut]);
        }
        let mut nan = wav(3, 1, 16_000, 32, &f32::NAN.to_le_bytes());
        assert_eq!(parse_wav(&nan).unwrap().interleaved, [0.0]);
        // A chunk size that would overflow the position.
        nan[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_wav(&nan).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn recordings_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("recordings");
        let path = SpoolWriter::create(&inner).unwrap().finish().unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&inner).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn works_below_a_name_with_accents_and_in_a_long_path() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("Zoë Müller 日本").join("x".repeat(120)).join("y".repeat(120));
        let mut spool = SpoolWriter::create(&deep).unwrap();
        spool.write(&ramp(1_600)).unwrap();
        let path = spool.finish().unwrap();
        assert_eq!(read_wav(&path).unwrap().len(), 1_600);
        assert_eq!(recover_recordings(&deep).unwrap().len(), 1);
    }
}
