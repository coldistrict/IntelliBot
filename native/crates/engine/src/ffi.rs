//! The C functions the Swift app calls. `native/app/engine.h` declares them.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;

use ib_core::{Error, Result, Settings, log};
use serde_json::{Value, json};

use crate::Engine;

type Reply = extern "C" fn(*mut c_void, *const c_char);

/// The caller's pointer on its way to the worker thread. Rust never looks behind it.
struct Context(*mut c_void);

// SAFETY: the pointer only goes back to the caller's own function, which accepts a call
// from any thread.
unsafe impl Send for Context {}

fn answer(result: Result<Value>) -> CString {
    let value = result.map(|value| json!({"ok": value})).unwrap_or_else(|error| {
        let (status, detail) = match error {
            Error::Api { status, detail } => (status, detail),
            Error::Unavailable(detail) => (503, detail),
            error => {
                log(format!("A request failed ({}): {error}", error.class()));
                (500, "Something went wrong. Details are in the log.".to_string())
            }
        };
        json!({"error": {"status": status, "detail": detail}})
    });
    // JSON escapes a zero byte, so this cannot fail.
    CString::new(value.to_string()).unwrap_or_default()
}

/// SAFETY: `text` must be a zero-terminated string.
unsafe fn read(text: *const c_char) -> String {
    unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
}

fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(Error::Internal("Unexpected error.".into())))
}

/// Open the database and start the background work. `config` is
/// `{"settings_file": path, "values": {"NAME": "value"}}`, where `values` wins over the file.
/// The answer comes later, on another thread. `engine` is null when opening failed.
///
/// # Safety
/// `config` must be a zero-terminated string. `opened` must accept a call from any thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ib_open(
    config: *const c_char,
    context: *mut c_void,
    opened: extern "C" fn(*mut c_void, *const Engine, *const c_char),
) {
    let config = unsafe { read(config) };
    let context = Context(context);
    std::thread::spawn(move || {
        // Capture the whole wrapper, not the bare pointer inside it.
        let context = context;
        let result = guarded(|| {
            let config: Value = serde_json::from_str(&config).unwrap_or_default();
            let values: HashMap<String, String> = config["values"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_string())))
                .collect();
            let file = config["settings_file"].as_str().map(PathBuf::from);
            let engine = Engine::open(Settings::load(&values, file.as_deref()))?;
            engine.start()?;
            Ok(Arc::new(engine))
        });
        match result {
            Ok(engine) => opened(context.0, Arc::into_raw(engine), c"".as_ptr()),
            Err(error) => {
                log(format!("IntelliBot could not start ({}): {error}", error.class()));
                let text = match error {
                    Error::Unavailable(text) => text,
                    _ => "IntelliBot could not start.".to_string(),
                };
                let text = CString::new(text).unwrap_or_default();
                opened(context.0, std::ptr::null(), text.as_ptr());
            }
        }
    });
}

/// Answer `method` with `params` (JSON). `reply` gets `{"ok": …}` or
/// `{"error": {"status": …, "detail": …}}` once, on another thread.
///
/// # Safety
/// `engine` must come from `ib_open`. The strings must be zero-terminated. `reply` must
/// accept a call from any thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ib_call(
    engine: *const Engine,
    method: *const c_char,
    params: *const c_char,
    context: *mut c_void,
    reply: Reply,
) {
    // Keep one count for the caller and take one for the thread.
    let engine = unsafe {
        Arc::increment_strong_count(engine);
        Arc::from_raw(engine)
    };
    let (method, params) = unsafe { (read(method), read(params)) };
    let context = Context(context);
    std::thread::spawn(move || {
        // Capture the whole wrapper, not the bare pointer inside it.
        let context = context;
        let params = serde_json::from_str(&params).unwrap_or_default();
        let text = answer(guarded(|| engine.call(&method, &params)));
        reply(context.0, text.as_ptr());
    });
}
