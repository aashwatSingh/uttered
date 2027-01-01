//! The sound of a meeting on disk: one file for each side, written while it is
//! recorded, and read again in pieces.

use crate::spool::{create_private_dir, header, private_file, to_i16, HEADER};
use crate::{EngineError, ErrorKind, Result, SAMPLE_RATE};
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Sound reaches the system at least this often.
const FLUSH: u64 = SAMPLE_RATE as u64 / 4;
/// And the disk itself, with a header that says how long the file is.
const SYNC: u64 = SAMPLE_RATE as u64 * 10;

/// Writes 16 kHz mono 16-bit WAV. The file can be read at any moment.
pub(super) struct TrackWriter {
    file: BufWriter<File>,
    samples: u64,
    unflushed: u64,
    unsynced: u64,
}

impl TrackWriter {
    pub fn create(path: &Path) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            create_private_dir(dir)?;
        }
        let mut file = private_file(path)?;
        file.write_all(&header(0))?;
        Ok(Self { file: BufWriter::with_capacity(32 * 1024, file), samples: 0, unflushed: 0, unsynced: 0 })
    }

    pub fn write(&mut self, pcm: &[f32]) -> io::Result<()> {
        for sample in pcm {
            self.file.write_all(&to_i16(*sample).to_le_bytes())?;
        }
        let count = pcm.len() as u64;
        self.samples += count;
        self.unflushed += count;
        self.unsynced += count;
        if self.unflushed >= FLUSH {
            self.flush()?;
        }
        if self.unsynced >= SYNC {
            self.sync()?;
        }
        Ok(())
    }

    /// From here on, [`WavFile`] finds everything that was written.
    pub fn flush(&mut self) -> io::Result<()> {
        self.unflushed = 0;
        self.file.flush()
    }

    /// Leaves a good file, whatever happens next.
    pub fn sync(&mut self) -> io::Result<()> {
        self.flush()?;
        self.unsynced = 0;
        let file = self.file.get_mut();
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&header(self.samples))?;
        file.seek(SeekFrom::End(0))?;
        file.sync_data()
    }

    /// Lets go of the file without writing what is left to write. Somebody else
    /// has repaired it, and may have shortened it since.
    pub fn leave(self) {
        drop(self.file.into_parts());
    }
}

fn failed(path: &Path, error: impl std::fmt::Display) -> EngineError {
    EngineError::new(ErrorKind::Io, "The recording of the meeting could not be read.")
        .with_detail(format!("{}: {error}", path.display()))
}

fn samples_in(file: &File) -> io::Result<u64> {
    Ok(file.metadata()?.len().saturating_sub(HEADER as u64) / 2)
}

fn place(sample: u64) -> SeekFrom {
    SeekFrom::Start(HEADER as u64 + sample * 2)
}

pub(super) fn to_samples(ms: u64) -> u64 {
    ms.saturating_mul(u64::from(SAMPLE_RATE)) / 1_000
}

pub(super) fn to_ms(samples: u64) -> u64 {
    samples * 1_000 / u64::from(SAMPLE_RATE)
}

/// A recording of a meeting, open for reading, also while it is being written.
#[derive(Debug)]
pub struct WavFile {
    file: File,
    path: PathBuf,
}

impl WavFile {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path).map_err(|e| failed(&path, e))?;
        Ok(Self { file, path })
    }

    /// Length so far.
    pub fn duration_ms(&self) -> u64 {
        to_ms(samples_in(&self.file).unwrap_or(0))
    }

    /// The sound between two moments. Less, or none, where the recording ends
    /// before.
    pub fn read(&mut self, from_ms: u64, to_ms: u64) -> Result<Vec<f32>> {
        self.samples(to_samples(from_ms)..to_samples(to_ms))
    }

    pub(super) fn samples(&mut self, range: Range<u64>) -> Result<Vec<f32>> {
        self.try_samples(range).map_err(|e| failed(&self.path, e))
    }

    fn try_samples(&mut self, range: Range<u64>) -> io::Result<Vec<f32>> {
        let end = range.end.min(samples_in(&self.file)?);
        let mut bytes = vec![0; end.saturating_sub(range.start) as usize * 2];
        self.file.seek(place(range.start))?;
        self.file.read_exact(&mut bytes)?;
        Ok(bytes.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0).collect())
    }
}

/// Makes the recording that a crash left behind a good file again, and returns
/// its length. Does no harm to one that is good.
pub fn repair_recording(path: impl AsRef<Path>) -> Result<Duration> {
    shorten(path.as_ref(), u64::MAX)
}

/// Removes the sound from this moment on. Not while it is being recorded: for
/// that there is [`silence_recording`].
pub fn cut_off_recording(path: impl AsRef<Path>, at_ms: u64) -> Result<()> {
    shorten(path.as_ref(), to_samples(at_ms)).map(|_| ())
}

fn shorten(path: &Path, longest: u64) -> Result<Duration> {
    let work = || -> io::Result<Duration> {
        let mut file = OpenOptions::new().write(true).open(path)?;
        let samples = samples_in(&file)?.min(longest);
        // Also takes off half a sample at the end.
        file.set_len(HEADER as u64 + samples * 2)?;
        file.write_all(&header(samples))?;
        file.sync_data()?;
        Ok(Duration::from_millis(to_ms(samples)))
    };
    work().map_err(|e| failed(path, e))
}

/// Puts silence over a part of a recording, also while it is being written.
pub fn silence_recording(path: impl AsRef<Path>, from_ms: u64, to_ms: u64) -> Result<()> {
    let path = path.as_ref();
    let work = || -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).open(path)?;
        let from = to_samples(from_ms);
        let mut left = to_samples(to_ms).min(samples_in(&file)?).saturating_sub(from);
        file.seek(place(from))?;
        while left > 0 {
            let count = left.min(u64::from(SAMPLE_RATE));
            file.write_all(&vec![0; count as usize * 2])?;
            left -= count;
        }
        file.sync_data()
    };
    work().map_err(|e| failed(path, e))
}

/// Free space for this user on the disk that holds `path`, in bytes.
pub fn free_space(path: impl AsRef<Path>) -> Result<u64> {
    let path = path.as_ref();
    crate::system::free_bytes(path).map_err(|e| failed(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(from: usize, count: usize) -> Vec<f32> {
        (from..from + count).map(|i| (i % 20_000) as f32 / 32_768.0).collect()
    }

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn any_part_can_be_read_while_it_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a meeting").join("you.wav");
        let mut writer = TrackWriter::create(&path).unwrap();
        writer.write(&ramp(0, 24_000)).unwrap();
        writer.flush().unwrap();
        let mut file = WavFile::open(&path).unwrap();
        assert_eq!(file.duration_ms(), 1_500);
        assert!(close(&file.read(500, 1_000).unwrap(), &ramp(8_000, 8_000)));
        // Written later, read through the same handle; and no further than it goes.
        writer.write(&ramp(24_000, 8_000)).unwrap();
        writer.flush().unwrap();
        assert!(close(&file.read(1_750, 9_000).unwrap(), &ramp(28_000, 4_000)));
        assert!(file.read(5_000, 6_000).unwrap().is_empty());
        writer.sync().unwrap();
        assert_eq!(crate::read_wav(&path).unwrap().len(), 32_000);
    }

    #[test]
    fn a_long_recording_has_a_good_header_before_it_ends() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("them.wav");
        let mut writer = TrackWriter::create(&path).unwrap();
        for i in 0..11 {
            writer.write(&ramp(i * 16_000, 16_000)).unwrap();
        }
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes[40..44], (10 * 32_000u32).to_le_bytes());
        // What came after the header is at the end, and not on top of the start.
        let mut file = WavFile::open(&path).unwrap();
        assert!(close(&file.read(0, 250).unwrap(), &ramp(0, 4_000)));
        assert!(close(&file.read(10_000, 11_000).unwrap(), &ramp(160_000, 16_000)));
    }

    #[test]
    fn what_a_crash_left_is_repaired_and_can_be_cut_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("you.wav");
        let mut bytes = header(0).to_vec();
        bytes.extend([7u8; 32_001]);
        std::fs::write(&path, &bytes).unwrap();
        for _ in 0..2 {
            assert_eq!(repair_recording(&path).unwrap(), Duration::from_secs(1));
        }
        let fixed = std::fs::read(&path).unwrap();
        assert_eq!((fixed.len(), &fixed[40..44]), (44 + 32_000, &32_000u32.to_le_bytes()[..]));
        cut_off_recording(&path, 250).unwrap();
        cut_off_recording(&path, 900).unwrap();
        assert_eq!(WavFile::open(&path).unwrap().duration_ms(), 250);
        assert_eq!(repair_recording(dir.path().join("none.wav")).unwrap_err().kind(), ErrorKind::Io);
    }

    #[test]
    fn a_part_is_silenced_while_the_rest_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("you.wav");
        let mut writer = TrackWriter::create(&path).unwrap();
        writer.write(&[0.5; 32_000]).unwrap();
        writer.flush().unwrap();
        silence_recording(&path, 500, 1_500).unwrap();
        // No further than what is there, and nothing at all after it.
        silence_recording(&path, 1_900, 60_000).unwrap();
        silence_recording(&path, 70_000, 80_000).unwrap();
        writer.write(&[0.5; 16_000]).unwrap();
        writer.sync().unwrap();
        let pcm = crate::read_wav(&path).unwrap();
        let loud = |from: usize, to: usize| pcm[from * 16..to * 16].iter().filter(|s| **s > 0.4).count();
        assert_eq!(pcm.len(), 48_000);
        assert_eq!((loud(0, 500), loud(500, 1_500), loud(1_500, 1_900)), (8_000, 0, 6_400));
        assert_eq!((loud(1_900, 2_000), loud(2_000, 3_000)), (0, 16_000));
    }
}
