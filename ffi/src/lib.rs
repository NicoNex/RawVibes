//! The editor behind a C ABI (`include/rawvibes.h`), for the Swift interface: what `qt/src/bridge.rs` is to QML.
//! Every `rv_*` function but `rv_cmd` and `rv_tr` runs on the UI thread; callbacks other than `wake` come on it too.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rawvibes_shell::{App, Host, Msg, Published};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RvCallbacks {
    pub ctx: *mut c_void,
    /// Any thread: messages wait; call `rv_pump` on the UI thread soon.
    pub wake: extern "C" fn(*mut c_void),
    /// What changed: `kind` is state, constants, gallery, libraryPhotos, library, roll, or written
    /// (the path of a file an export wrote, as a JSON string); `json` its document.
    pub publish: extern "C" fn(*mut c_void, *const c_char, *const c_char),
    /// A frame to keep under `key`: RGBA8, or RGBA16F when `half`; the pixels are copied before returning.
    pub image: extern "C" fn(*mut c_void, *const c_char, *const u8, usize, u32, u32, bool),
    pub drop_image: extern "C" fn(*mut c_void, *const c_char),
    pub shrink_image: extern "C" fn(*mut c_void, *const c_char),
    /// A message, and the label of a button that answers with `toastAction {id}` (empty: none).
    pub toast: extern "C" fn(*mut c_void, *const c_char, *const c_char, i32),
    /// A dialog to show (open, openMany, save, folder, confirm, presetName), its options as JSON with an `id`.
    pub dialog: extern "C" fn(*mut c_void, *const c_char, *const c_char),
}

// SAFETY: the front-end promises `ctx` may be used from any thread (Swift: an unretained main-actor-free box).
unsafe impl Send for RvCallbacks {}
unsafe impl Sync for RvCallbacks {}

static CALLBACKS: OnceLock<RvCallbacks> = OnceLock::new();
static INBOX: Mutex<Vec<Msg>> = Mutex::new(Vec::new());
static WOKEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// `s` as a C string, NULs dropped. Also for the Android bridge (android/rust).
pub fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// # Safety
/// `p` is null or a NUL-terminated string.
pub unsafe fn text(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

fn post(msg: Msg) {
    INBOX.lock().unwrap_or_else(|e| e.into_inner()).push(msg);
    if !WOKEN.swap(true, Ordering::AcqRel)
        && let Some(cb) = CALLBACKS.get()
    {
        (cb.wake)(cb.ctx);
    }
}

struct SwiftHost;

impl Host for SwiftHost {
    fn send(&self, msg: Msg) {
        post(msg);
    }
    fn set_image(&self, key: &str, pixels: Vec<u8>, width: u32, height: u32, half: bool) {
        if let Some(cb) = CALLBACKS.get() {
            (cb.image)(cb.ctx, c(key).as_ptr(), pixels.as_ptr(), pixels.len(), width, height, half);
        }
    }
    fn drop_image(&self, key: &str) {
        if let Some(cb) = CALLBACKS.get() {
            (cb.drop_image)(cb.ctx, c(key).as_ptr());
        }
    }
    fn shrink_image(&self, key: &str) {
        if let Some(cb) = CALLBACKS.get() {
            (cb.shrink_image)(cb.ctx, c(key).as_ptr());
        }
    }
}

/// `f` on the editor; a panic is reported, not carried across the C ABI (which would abort and lose edits).
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| {
        let mut app = a.borrow_mut().take()?;
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut app)));
        *a.borrow_mut() = Some(app);
        r.map_err(|_| eprintln!("rawvibes: the editor panicked")).ok()
    })
}

fn publish(cb: &RvCallbacks, mut p: Published) {
    for (kind, doc) in p.documents() {
        // The frames came through `image`: their generations are for QML's URLs.
        if matches!(kind, "frames" | "live") {
            continue;
        }
        (cb.publish)(cb.ctx, c(kind).as_ptr(), c(&doc).as_ptr());
    }
    for (t, action, id) in p.toasts {
        (cb.toast)(cb.ctx, c(&t).as_ptr(), c(&action).as_ptr(), id);
    }
    for (kind, options) in p.dialogs {
        (cb.dialog)(cb.ctx, c(&kind).as_ptr(), c(&options).as_ptr());
    }
}

/// Starts the editor and publishes its first state. Once, on the UI thread; `false` if already started.
/// `share` is the installed data (the bundle's `share/`), or null for `<prefix>/share`.
///
/// # Safety
/// `share` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rv_start(callbacks: RvCallbacks, share: *const c_char) -> bool {
    if CALLBACKS.set(callbacks).is_err() {
        return false;
    }
    if !share.is_null() {
        rawvibes_core::set_share_dir(unsafe { text(share) }.into());
    }
    rawvibes_shell::i18n::bind(&rawvibes_shell::i18n::locale_dir());
    let constants = rawvibes_shell::view::constants().to_string();
    (callbacks.publish)(callbacks.ctx, c"constants".as_ptr(), c(&constants).as_ptr());
    let app = App::new(Arc::new(SwiftHost));
    APP.with(|a| *a.borrow_mut() = Some(app));
    rv_pump();
    true
}

/// Runs the messages that arrived, then publishes what they changed. On the UI thread, after `wake`.
#[unsafe(no_mangle)]
pub extern "C" fn rv_pump() {
    WOKEN.store(false, Ordering::Release);
    let Some(cb) = CALLBACKS.get() else { return };
    // Taken inside: with the editor away (a nested pump), the messages wait for the next.
    let published = with_app(|app| {
        for m in std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner())) {
            // One message at a time: a panic loses that one, not those queued after it.
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.update(m)));
            if run.is_err() {
                eprintln!("rawvibes: the editor panicked on a message");
            }
        }
        app.publish()
    });
    if let Some(p) = published {
        publish(cb, p);
    }
}

/// A command (`shell/src/app/command.rs`): its name and JSON arguments. Any thread; it runs at the next pump.
/// `false` for an unknown command or malformed arguments.
///
/// # Safety
/// `name` and `args` are null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rv_cmd(name: *const c_char, args: *const c_char) -> bool {
    let (name, args) = unsafe { (text(name), text(args)) };
    let args = serde_json::from_str(&args).unwrap_or(serde_json::Value::Null);
    match rawvibes_shell::command(&name, &args) {
        Some(msg) => {
            post(msg);
            true
        }
        None => {
            eprintln!("rawvibes: unknown command {name} {args}");
            false
        }
    }
}

/// `text` translated; free it with `rv_free`.
///
/// # Safety
/// `text` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rv_tr(text_: *const c_char) -> *mut c_char {
    c(&rawvibes_shell::i18n::gettext(&unsafe { text(text_) })).into_raw()
}

/// # Safety
/// `s` came from `rv_tr`, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rv_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

/// Writes pending edits and stops the GPU worker: the app is going (or, on iPadOS, may be killed in the background).
#[unsafe(no_mangle)]
pub extern "C" fn rv_shutdown() {
    // The commands still waiting first: on quit, the pump they woke never runs.
    rv_pump();
    with_app(|app| app.update(Msg::Close));
}
