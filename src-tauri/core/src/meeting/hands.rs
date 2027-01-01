//! The one thread that does the heavy work of meetings: cutting a recording
//! into pieces and recognising them, with the lowest priority there is (N15).
//!
//! It takes no lock that anyone else needs, neither the database nor the log:
//! on a busy computer a thread like this can stand still for seconds, and
//! whoever waits for its lock stands still with it. So it only gets a question
//! and gives an answer, and a thread of normal priority does the rest.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use uttered_engine::{
    cut_recording, lowest_priority, EngineError, ErrorKind, Hints, LineMaker, Piece, Side, SpokenLine, WavFile,
};

type Result<T> = std::result::Result<T, EngineError>;
type Work = Box<dyn FnOnce(&mut Option<LineMaker>) + Send>;

pub(super) struct Hands(Sender<Work>);

const LONGEST_PIECE: f32 = 20.0;

pub(super) fn file_of(folder: &Path, side: Side) -> PathBuf {
    folder.join(match side {
        Side::You => "you.wav",
        Side::Them => "them.wav",
    })
}

impl Hands {
    pub fn new() -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Work>();
        std::thread::Builder::new().name("meeting model".into()).spawn(move || {
            lowest_priority();
            let mut maker = None;
            for work in rx {
                work(&mut maker);
            }
        })?;
        Ok(Self(tx))
    }

    /// Hands out work and waits for it. A panic in it is an error like any other.
    fn ask<T: Send + 'static>(&self, work: impl FnOnce(&mut Option<LineMaker>) -> Result<T> + Send + 'static) -> Result<T> {
        let (reply, answer) = mpsc::channel();
        let _ = self.0.send(Box::new(move |maker| {
            let result = catch_unwind(AssertUnwindSafe(|| work(maker))).unwrap_or_else(|_| {
                *maker = None;
                Err(model_stopped().with_detail("panic"))
            });
            let _ = reply.send(result);
        }));
        answer.recv().unwrap_or_else(|_| Err(model_stopped().with_detail("the thread is gone")))
    }

    pub fn load(&self, load: impl FnOnce() -> Result<LineMaker> + Send + 'static) -> Result<()> {
        self.ask(move |maker| {
            // Two copies at once would be one too many.
            *maker = None;
            *maker = Some(load()?);
            Ok(())
        })
    }

    pub fn unload(&self) {
        let _ = self.ask(|maker| {
            *maker = None;
            Ok(())
        });
    }

    /// Another meeting comes next.
    pub fn start_over(&self) {
        let _ = self.ask(|maker| {
            if let Some(maker) = maker {
                maker.start_over();
            }
            Ok(())
        });
    }

    /// The sentences in one piece of a recording.
    pub fn lines(&self, folder: &Path, side: Side, piece: &Piece, hints: Hints) -> Result<Vec<SpokenLine>> {
        let (file, piece) = (file_of(folder, side), piece.clone());
        self.ask(move |maker| {
            let maker = maker.as_mut().ok_or_else(model_stopped)?;
            maker.lines(side, &mut WavFile::open(file)?, &piece, &hints)
        })
    }

    /// The pieces of a recording on disk, of both sides, each from its moment
    /// on. A side without a file has none.
    pub fn cut(&self, folder: &Path, from: [u64; 2]) -> Result<Vec<(Side, Piece)>> {
        let folder = folder.to_path_buf();
        self.ask(move |_| {
            let mut all = Vec::new();
            for (side, from) in [Side::You, Side::Them].into_iter().zip(from) {
                let file = file_of(&folder, side);
                if file.exists() {
                    cut_recording(file, from, LONGEST_PIECE, &mut |piece| all.push((side, piece)))?;
                }
            }
            Ok(all)
        })
    }
}

pub(super) fn model_stopped() -> EngineError {
    EngineError::new(
        ErrorKind::ModelFailed,
        "The speech model stopped while it wrote down the meeting. The recording is kept, so you can try again.",
    )
}
