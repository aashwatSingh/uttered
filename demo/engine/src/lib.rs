//! `uttered_text::clean` behind a plain C ABI: JSON in, JSON out. See `demo/web/engine/wasm.ts`.

use uttered_text::{clean as clean_text, CleanOptions};

#[derive(serde::Deserialize)]
struct Request {
    raw: String,
    options: CleanOptions,
}

/// A buffer for the caller to fill and hand to [`clean`].
#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// # Safety
/// `ptr` and `len` must come from [`alloc`] or from [`clean`]'s result, and be freed once.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
}

/// Takes over the request buffer. Returns the result buffer as `ptr << 32 | len`, or 0 for a
/// request that is not the expected JSON.
///
/// # Safety
/// `ptr` and `len` must be a buffer from [`alloc`].
#[no_mangle]
pub unsafe extern "C" fn clean(ptr: *mut u8, len: usize) -> u64 {
    let input = Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len));
    let Ok(request) = serde_json::from_slice::<Request>(&input) else { return 0 };
    let Ok(out) = serde_json::to_vec(&clean_text(&request.raw, &request.options)) else { return 0 };
    let out = out.into_boxed_slice();
    let len = out.len() as u64;
    let ptr = Box::into_raw(out).cast::<u8>() as usize as u64;
    ptr << 32 | len
}
