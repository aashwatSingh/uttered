//! Writes the notes of a meeting with a language model on this computer.
//!
//! The model runs in `uttered-writer`, a small program next to ours, never in this one
//! (crates/writer/Cargo.toml says why). It gets the transcript, says how far it is, answers
//! once and ends. If it is not there, no writing model is offered at all.
use crate::model::{AppError, Result};
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use uttered_engine::{CancelToken, DownloadProgress, ModelState, ModelStore, WRITER_FILE};
pub use uttered_notes::{Item, Line, Side, Written};

/// A writing model as the settings show it. Mirrors `Writer` in the contract.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Writer {
    pub id: String,
    pub name: String,
    pub description: String,
    pub download_bytes: u64,
    pub disk_bytes: u64,
    pub state: ModelState,
    pub recommended: bool,
}

/// A writing model that is there and can be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    pub file: PathBuf,
}

/// With less than this in the whole computer, a model would push out everything else. It is a
/// little under what a computer sold with 8 GB says it has.
const ENOUGH_MEMORY: u64 = 7_000_000_000;

struct Inner {
    store: ModelStore,
    downloads: Mutex<HashMap<String, CancelToken>>,
}

#[derive(Clone)]
pub struct Writers(Arc<Inner>);

impl Writers {
    /// `dir` must not be the folder of the speech models.
    pub fn open(dir: &Path) -> Result<Self> {
        Ok(Self(Arc::new(Inner { store: ModelStore::open_writers(dir)?, downloads: Mutex::default() })))
    }

    /// The best first. Empty when this computer cannot run any of them.
    pub fn list(&self) -> Vec<Writer> {
        if program().is_none() || !processor_will_do() || system::memory().is_some_and(|all| all < ENOUGH_MEMORY) {
            return vec![];
        }
        let first = |i: usize| i == 0;
        self.0
            .store
            .list(None, None)
            .into_iter()
            .enumerate()
            .map(|(i, m)| Writer {
                id: m.id,
                name: m.name,
                description: m.description,
                download_bytes: m.download_bytes,
                disk_bytes: m.disk_bytes,
                state: m.state,
                recommended: first(i),
            })
            .collect()
    }

    /// The model to write with: the one in the settings, or with "auto" the best that is there.
    pub fn ready(&self, chosen: &str) -> Option<Installed> {
        let all = self.list();
        let there = |w: &&Writer| w.state == ModelState::Ready;
        let w = all.iter().filter(there).find(|w| w.id == chosen).or_else(|| all.iter().find(there))?;
        let file = self.0.store.installed(&w.id).ok()?.dir.join(WRITER_FILE);
        Some(Installed { name: w.name.clone(), file })
    }

    /// Starts a download. `progress` runs on its thread, `done` at the very end.
    pub fn download(
        &self,
        id: &str,
        progress: impl Fn(DownloadProgress) + Send + Sync + 'static,
        done: impl FnOnce(bool) + Send + 'static,
    ) -> Result<()> {
        let cancel = CancelToken::new();
        {
            let mut d = self.0.downloads.lock();
            if d.contains_key(id) {
                return Ok(());
            }
            d.insert(id.into(), cancel.clone());
        }
        let (me, name) = (self.0.clone(), id.to_string());
        std::thread::Builder::new()
            .name("download".into())
            .spawn(move || {
                let result = me.store.download(&name, &cancel, &progress);
                me.downloads.lock().remove(&name);
                if let Err(e) = &result {
                    log::warn!("writer: download of {name} ended: {:?}", e.kind());
                }
                done(result.is_ok());
            })
            .map(drop)
            .map_err(|_| {
                self.0.downloads.lock().remove(id);
                AppError::new("internal", "The download could not start. Restart Uttered.")
            })
    }

    pub fn cancel(&self, id: &str) {
        if let Some(c) = self.0.downloads.lock().get(id) {
            c.cancel();
        }
    }

    pub fn downloading(&self) -> bool {
        !self.0.downloads.lock().is_empty()
    }

    /// Stop what is being written with it first.
    pub fn delete(&self, id: &str) -> Result<()> {
        Ok(self.0.store.delete(id)?)
    }
}

/// Where the program is: beside ours, or where `scripts/build-writer.mjs` leaves it.
fn program() -> Option<PathBuf> {
    let name = format!("uttered-writer{}", std::env::consts::EXE_SUFFIX);
    let beside = std::env::current_exe().ok()?.with_file_name(&name);
    if beside.is_file() {
        return Some(beside);
    }
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/writer/release").join(name);
    (cfg!(debug_assertions) && built.is_file()).then_some(built)
}

fn processor_will_do() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c") && is_x86_feature_detected!("bmi2");
    #[cfg(not(target_arch = "x86_64"))]
    true
}

/// Why there are no notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteError {
    /// The person or the app wanted it to stop. Nothing to show.
    pub cancelled: bool,
    /// A sentence for the person.
    pub message: String,
}

fn failed(message: &str) -> WriteError {
    WriteError { cancelled: false, message: message.into() }
}

const STOPPED: &str = "Writing the notes stopped unexpectedly. Try again. If it happens again, close some other programs first.";

fn sentence(code: &str) -> &'static str {
    match code {
        "memory" => "There is not enough free memory to write the notes. Close some other programs, then try again.",
        "model" => "The writing model could not be opened. Download it again in settings.",
        "processor" => "The processor of this computer cannot run the writing model. The transcript is complete.",
        "unreadable" => "No notes could be written from this transcript. Try again.",
        _ => STOPPED,
    }
}

#[derive(Serialize)]
struct Request<'a> {
    model: &'a Path,
    lines: &'a [Line],
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Said {
    Reading,
    Progress { done: f32 },
    Written { written: Written },
    Failed { code: String },
}

#[derive(Default)]
struct State {
    child: Option<system::Process>,
    /// The program ends when this closes.
    input: Option<ChildStdin>,
    paused: bool,
    cancelled: bool,
    result: Option<std::result::Result<Written, WriteError>>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

/// Notes that are being written. The real one is [`Writing`], tests have others.
#[doc(hidden)]
pub trait Pen: Send + Sync {
    /// Halts the work where it is. It uses no processor until [`Pen::resume`].
    fn pause(&self);
    fn resume(&self);
    /// Ends the work. [`Pen::wait`] returns soon after.
    fn cancel(&self);
    /// The notes. Empty ones mean that too little was said.
    fn wait(&self) -> std::result::Result<Written, WriteError>;
}

/// Notes that the program is writing. Dropping it stops the work.
pub struct Writing(Arc<Shared>);

impl Pen for Writing {
    fn pause(&self) {
        let mut s = self.0.state.lock();
        if !std::mem::replace(&mut s.paused, true) {
            if let Some(p) = &s.child {
                p.halt(true);
            }
        }
    }

    fn resume(&self) {
        let mut s = self.0.state.lock();
        if std::mem::replace(&mut s.paused, false) {
            if let Some(p) = &s.child {
                p.halt(false);
            }
        }
    }

    fn cancel(&self) {
        let mut s = self.0.state.lock();
        s.cancelled = true;
        s.input = None;
        if let Some(p) = &s.child {
            p.end();
        }
    }

    fn wait(&self) -> std::result::Result<Written, WriteError> {
        let mut s = self.0.state.lock();
        loop {
            if let Some(r) = &s.result {
                return r.clone();
            }
            self.0.changed.wait(&mut s);
        }
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Starts to write and returns at once. Whatever goes wrong comes from [`Pen::wait`].
/// `progress` hears 0 to 1, on another thread. `lines` are without marks and echoes.
pub fn write(model: &Installed, lines: &[Line], progress: impl Fn(f32) + Send + 'static) -> Writing {
    start(program(), model, lines, progress)
}

fn start(program: Option<PathBuf>, model: &Installed, lines: &[Line], progress: impl Fn(f32) + Send + 'static) -> Writing {
    let shared = Arc::new(Shared::default());
    let request = serde_json::to_string(&Request { model: &model.file, lines }).unwrap_or_default();
    let mine = shared.clone();
    let run = move || {
        let started = std::time::Instant::now();
        let result = match program {
            Some(p) => converse(&p, request, &mine, &progress),
            None => Err(failed("The part of Uttered that writes notes is missing. Install Uttered again.")),
        };
        let mut s = mine.state.lock();
        let result = if s.cancelled { Err(WriteError { cancelled: true, message: "Cancelled.".into() }) } else { result };
        // Never what was said, only how it went.
        log::info!("writer: {} after {} s", if result.is_ok() { "done" } else { "no notes" }, started.elapsed().as_secs());
        (s.child, s.input) = (None, None);
        s.result = Some(result);
        mine.changed.notify_all();
    };
    if std::thread::Builder::new().name("writing".into()).spawn(run).is_err() {
        shared.state.lock().result = Some(Err(failed(STOPPED)));
    }
    Writing(shared)
}

fn converse(program: &Path, mut request: String, shared: &Shared, progress: &dyn Fn(f32)) -> std::result::Result<Written, WriteError> {
    let mut child = system::start(program).map_err(|e| {
        log::error!("writer: did not start: {e}");
        failed(STOPPED)
    })?;
    let (input, output) = (child.stdin.take(), child.stdout.take());
    {
        let mut s = shared.state.lock();
        let process = system::Process::of(&child);
        if s.cancelled {
            process.end();
        }
        if s.paused {
            process.halt(true);
        }
        s.child = Some(process);
    }
    let mut answer = None;
    if let (Some(mut input), Some(output)) = (input, output) {
        request.push('\n');
        // It reads all of it before it says anything.
        if input.write_all(request.as_bytes()).and_then(|()| input.flush()).is_ok() {
            drop(request);
            let mut s = shared.state.lock();
            if !s.cancelled {
                s.input = Some(input);
            }
            drop(s);
            for line in BufReader::new(output).lines().map_while(std::io::Result::ok) {
                match serde_json::from_str::<Said>(&line) {
                    Ok(Said::Reading) => progress(0.0),
                    Ok(Said::Progress { done }) => progress(done.clamp(0.0, 1.0)),
                    Ok(Said::Written { written }) => answer = Some(Ok(written)),
                    Ok(Said::Failed { code }) => {
                        log::warn!("writer: failed: {code}");
                        answer = Some(Err(failed(sentence(&code))));
                    }
                    Err(_) => log::warn!("writer: said something unknown"),
                }
                if answer.is_some() {
                    break;
                }
            }
        }
    }
    shared.state.lock().input = None;
    if answer.is_none() {
        let _ = child.kill();
    }
    let status = child.wait();
    answer.unwrap_or_else(|| {
        log::warn!("writer: ended without an answer: {status:?}");
        Err(failed(STOPPED))
    })
}

fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    c
}

#[cfg(windows)]
mod system {
    //! A job object ends the program together with ours, whatever happens to us, even while
    //! it is halted.
    use super::{Child, Command, Path};
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows::Win32::System::Threading::{
        OpenThread, ResumeThread, SuspendThread, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, THREAD_SUSPEND_RESUME,
    };

    /// Of the whole computer, in bytes.
    pub fn memory() -> Option<u64> {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut s = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe { GlobalMemoryStatusEx(&mut s) }.ok().map(|()| s.ullTotalPhys)
    }

    pub fn start(program: &Path) -> std::io::Result<Child> {
        let mut c: Command = super::command(program);
        c.creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0).spawn()
    }

    pub struct Process {
        pid: u32,
        job: Option<HANDLE>,
    }
    // A handle is a number that any thread may use.
    unsafe impl Send for Process {}

    impl Process {
        pub fn of(child: &Child) -> Self {
            let job = unsafe {
                CreateJobObjectW(None, None).ok().and_then(|job| {
                    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                    let size = std::mem::size_of_val(&info) as u32;
                    let ready = SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size)
                        .and_then(|()| AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())));
                    if let Err(e) = ready {
                        log::warn!("writer: no job object: {e}");
                        let _ = CloseHandle(job);
                        return None;
                    }
                    Some(job)
                })
            };
            Self { pid: child.id(), job }
        }

        /// Windows has no call for a whole process, so every thread of it is halted.
        pub fn halt(&self, yes: bool) {
            unsafe {
                let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return };
                let mut t = THREADENTRY32 { dwSize: std::mem::size_of::<THREADENTRY32>() as u32, ..Default::default() };
                let mut more = Thread32First(all, &mut t).is_ok();
                while more {
                    if t.th32OwnerProcessID == self.pid {
                        if let Ok(thread) = OpenThread(THREAD_SUSPEND_RESUME, false, t.th32ThreadID) {
                            if yes { SuspendThread(thread) } else { ResumeThread(thread) };
                            let _ = CloseHandle(thread);
                        }
                    }
                    more = Thread32Next(all, &mut t).is_ok();
                }
                let _ = CloseHandle(all);
            }
        }

        pub fn end(&self) {
            if let Some(job) = self.job {
                let _ = unsafe { TerminateJobObject(job, 1) };
            }
        }
    }

    impl Drop for Process {
        fn drop(&mut self) {
            if let Some(job) = self.job {
                let _ = unsafe { CloseHandle(job) };
            }
        }
    }
}

#[cfg(not(windows))]
mod system {
    //! Here the program ends when its input closes, which it does when we are gone.
    use super::{Child, Command, Path};

    pub fn memory() -> Option<u64> {
        None
    }

    pub fn start(program: &Path) -> std::io::Result<Child> {
        super::command(program).spawn()
    }

    pub struct Process(u32);

    impl Process {
        pub fn of(child: &Child) -> Self {
            Self(child.id())
        }
        fn signal(&self, name: &str) {
            let _ = Command::new("kill").args([name, &self.0.to_string()]).status();
        }
        pub fn halt(&self, yes: bool) {
            self.signal(if yes { "-STOP" } else { "-CONT" });
        }
        pub fn end(&self) {
            self.signal("-KILL");
        }
    }
}

#[cfg(test)]
#[path = "writing_tests.rs"]
mod tests;
