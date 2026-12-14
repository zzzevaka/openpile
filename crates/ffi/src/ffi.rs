//! The C interface, declared in include/putonstack.h.

use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::json;

use crate::Core;

/// # Safety
/// `path` is a C string.
#[no_mangle]
pub unsafe extern "C" fn pos_open(path: *const c_char) -> *mut Core {
    let Ok(path) = CStr::from_ptr(path).to_str() else { return std::ptr::null_mut() };
    match catch_unwind(|| Core::open(path.as_ref())) {
        Ok(Ok(core)) => Box::into_raw(Box::new(core)),
        _ => std::ptr::null_mut(),
    }
}

/// # Safety
/// `core` comes from `pos_open`, `request` is a C string.
#[no_mangle]
pub unsafe extern "C" fn pos_call(core: *const Core, request: *const c_char) -> *mut c_char {
    let (core, request) = (&*core, CStr::from_ptr(request).to_string_lossy());
    let answer = match catch_unwind(AssertUnwindSafe(|| core.call(&request))) {
        Ok(Ok(value)) => json!({ "ok": value }),
        Ok(Err(error)) => json!({ "error": error }),
        Err(_) => json!({ "error": "internal error" }),
    };
    // JSON escapes NUL, so this cannot fail.
    CString::new(answer.to_string()).unwrap_or_default().into_raw()
}

/// # Safety
/// `answer` comes from `pos_call` and is not used again.
#[no_mangle]
pub unsafe extern "C" fn pos_free(answer: *mut c_char) {
    if !answer.is_null() {
        drop(CString::from_raw(answer));
    }
}

/// # Safety
/// `path` is a C string, `args` are `count` C strings.
#[cfg(target_os = "macos")]
#[no_mangle]
pub unsafe extern "C" fn pos_cli(path: *const c_char, count: i32, args: *const *const c_char) -> i32 {
    let text = |s: *const c_char| CStr::from_ptr(s).to_string_lossy().into_owned();
    let args: Vec<String> = (0..count.max(0) as usize).map(|i| text(*args.add(i))).collect();
    putonstack_cli::run(text(path).as_ref(), &args)
}
