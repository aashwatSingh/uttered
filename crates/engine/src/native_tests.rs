//! Opening one detector or model while the last other one closes.
//!
//! ONNX Runtime, the engine inside the speech library, keeps one environment
//! for the whole process. Its first user makes it and its last one destroys it,
//! and while that goes on, making a new one fails. To get in at that moment
//! without any luck, the test makes the first environment itself, with a worker
//! thread of its own: ONNX Runtime then calls `join` in the middle of
//! destroying it.

use crate::{Result, SpeechGate};
use std::ffi::{c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::thread::JoinHandle;

type Status = *const c_void;
type Work = extern "C" fn(*mut c_void);

#[repr(C)]
struct ApiBase {
    get_api: extern "C" fn(u32) -> *const *const c_void,
}

extern "C" {
    fn OrtGetApiBase() -> *const ApiBase;
}

/// A function of ONNX Runtime by its place in `OrtApi`, which never changes.
macro_rules! ort {
    ($place:literal: fn($($arg:ty),*) $(-> $result:ty)?) => {{
        type F = extern "C" fn($($arg),*) $(-> $result)?;
        // SAFETY: place and type are those in onnxruntime_c_api.h.
        unsafe {
            let api = ((*OrtGetApiBase()).get_api)(1);
            std::mem::transmute::<*const c_void, F>(*api.add($place))
        }
    }};
}

/// What opening a detector gave, for each time an environment was destroyed.
static OPENED_MEANWHILE: Mutex<Vec<Result<()>>> = Mutex::new(Vec::new());

extern "C" fn start(_: *mut c_void, work: Work, argument: *mut c_void) -> *mut c_void {
    let argument = argument as usize;
    let thread = std::thread::spawn(move || work(argument as *mut c_void));
    Box::into_raw(Box::new(thread)).cast()
}

extern "C" fn join(thread: *mut c_void) {
    // SAFETY: made by `start`, and joined once.
    let _ = unsafe { Box::from_raw(thread.cast::<JoinHandle<()>>()) }.join();
    let opened = SpeechGate::new().map(drop);
    OPENED_MEANWHILE.lock().unwrap().push(opened);
}

/// Makes the environment, or takes part in the one that is there.
fn environment() -> *mut c_void {
    let (mut options, mut environment) = (null_mut(), null_mut());
    let fine = |status: Status| assert_eq!(status, null());
    fine(ort!(121: fn(*mut *mut c_void) -> Status)(&mut options)); // CreateThreadingOptions
    fine(ort!(147: fn(*mut c_void, c_int) -> Status)(options, 2)); // SetGlobalIntraOpNumThreads
    fine(ort!(148: fn(*mut c_void, c_int) -> Status)(options, 1)); // SetGlobalInterOpNumThreads
    type Start = extern "C" fn(*mut c_void, Work, *mut c_void) -> *mut c_void;
    fine(ort!(199: fn(*mut c_void, Start) -> Status)(options, start)); // SetGlobalCustomCreateThreadFn
    type Join = extern "C" fn(*mut c_void);
    fine(ort!(201: fn(*mut c_void, Join) -> Status)(options, join)); // SetGlobalCustomJoinThreadFn
    // CreateEnvWithGlobalThreadPools. 3 is the level for errors.
    let create = ort!(119: fn(c_int, *const c_char, *const c_void, *mut *mut c_void) -> Status);
    fine(create(3, c"test".as_ptr(), options, &mut environment));
    ort!(122: fn(*mut c_void))(options); // ReleaseThreadingOptions
    environment
}

fn release(environment: *mut c_void) {
    ort!(92: fn(*mut c_void))(environment); // ReleaseEnv
}

#[test]
fn a_detector_opens_while_the_last_other_one_closes() {
    // The other tests here share the environment, so this one runs in a process
    // of its own.
    const NAME: &str = "native_tests::a_detector_opens_while_the_last_other_one_closes";
    const ALONE: &str = "UTTERED_TEST_ALONE";
    if std::env::var_os(ALONE).is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME])
            .env(ALONE, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success() && said.contains("1 passed"), "{said}");
        return;
    }

    let opened_meanwhile = || std::mem::take(&mut *OPENED_MEANWHILE.lock().unwrap());
    // First without a detector: this one is destroyed, or the test tests nothing.
    release(environment());
    assert_eq!(opened_meanwhile().len(), 1, "ONNX Runtime no longer calls `join` here");

    let first = environment();
    let gate = SpeechGate::new().unwrap();
    release(first);
    drop(gate); // the last one, unless the engine keeps the environment
    let opened = opened_meanwhile();
    assert!(opened.iter().all(Result::is_ok), "{opened:?}");
}
