//! The editor for the Android interface: `rawvibes-ffi`'s C ABI behind JNI, its callbacks calls on a Kotlin object
//! (`io.github.rawvibes.Native.Sink`). What `swift/RawVibes/Core/Engine.swift`'s callbacks are to the Swift interface.
//! `start`, `pump` and `shutdown` run on the main thread, and so do the callbacks but `wake`.

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{JNI_FALSE, JNI_TRUE, jboolean, jstring};
use jni::{JNIEnv, JavaVM};
use rawvibes_ffi::RvCallbacks;

static VM: OnceLock<JavaVM> = OnceLock::new();
static SINK: OnceLock<GlobalRef> = OnceLock::new();

/// `f` with the calling thread's JNI environment (a thread of Rust's own is attached once, for good) and the sink, in a
/// local frame: callbacks come many at a time inside one `pump`. A Kotlin exception is logged and cleared, not carried
/// back into Rust.
fn call(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<()>) {
    let (Some(vm), Some(sink)) = (VM.get(), SINK.get()) else { return };
    let Ok(mut env) = vm.attach_current_thread_as_daemon() else { return };
    let run = env.with_local_frame(8, |env| f(env, sink.as_obj()));
    if run.is_err() && env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
}

/// # Safety
/// `p` is a NUL-terminated string the callback was given.
unsafe fn text(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

/// A callback's strings as Java strings, then the sink's method `name` with them and `rest` after.
fn strings(name: &str, sig: &str, texts: &[*const c_char], rest: &[JValue]) {
    call(|env, sink| {
        let mut args = Vec::with_capacity(texts.len() + rest.len());
        for &t in texts {
            args.push(JObject::from(env.new_string(unsafe { text(t) })?));
        }
        let mut values: Vec<JValue> = args.iter().map(JValue::Object).collect();
        values.extend_from_slice(rest);
        env.call_method(sink, name, sig, &values).map(drop)
    });
}

extern "C" fn wake(_: *mut c_void) {
    call(|env, sink| env.call_method(sink, "wake", "()V", &[]).map(drop));
}

extern "C" fn publish(_: *mut c_void, kind: *const c_char, json: *const c_char) {
    strings("publish", "(Ljava/lang/String;Ljava/lang/String;)V", &[kind, json], &[]);
}

extern "C" fn image(_: *mut c_void, key: *const c_char, pixels: *const u8, len: usize, w: u32, h: u32, half: bool) {
    call(|env, sink| {
        let key = env.new_string(unsafe { text(key) })?;
        // Over the editor's own pixels, read before this returns: the sink copies them into a bitmap.
        let buf = unsafe { env.new_direct_byte_buffer(pixels.cast_mut(), len) }?;
        let args = [JValue::Object(&key), JValue::Object(&buf), JValue::Int(w as i32), JValue::Int(h as i32), JValue::Bool(half.into())];
        env.call_method(sink, "image", "(Ljava/lang/String;Ljava/nio/ByteBuffer;IIZ)V", &args).map(drop)
    });
}

extern "C" fn drop_image(_: *mut c_void, key: *const c_char) {
    strings("dropImage", "(Ljava/lang/String;)V", &[key], &[]);
}

extern "C" fn shrink_image(_: *mut c_void, key: *const c_char) {
    strings("shrinkImage", "(Ljava/lang/String;)V", &[key], &[]);
}

extern "C" fn toast(_: *mut c_void, text: *const c_char, action: *const c_char, id: i32) {
    strings("toast", "(Ljava/lang/String;Ljava/lang/String;I)V", &[text, action], &[JValue::Int(id)]);
}

extern "C" fn dialog(_: *mut c_void, kind: *const c_char, options: *const c_char) {
    strings("dialog", "(Ljava/lang/String;Ljava/lang/String;)V", &[kind, options], &[]);
}

unsafe extern "C" {
    fn pipe(fds: *mut i32) -> i32;
    fn dup2(old: i32, new: i32) -> i32;
    fn __android_log_write(prio: i32, tag: *const c_char, text: *const c_char) -> i32;
}

/// The editor's messages (`eprintln!`) into logcat, line by line: Android throws stderr away.
fn stderr_to_logcat() {
    use std::io::{BufRead, BufReader};
    use std::os::fd::FromRawFd;
    let mut fds = [0i32; 2];
    // SAFETY: `fds` holds the two descriptors `pipe` writes; the read end is owned by the File from here on.
    unsafe {
        if pipe(fds.as_mut_ptr()) != 0 || dup2(fds[1], 2) < 0 {
            return;
        }
        let read = std::fs::File::from_raw_fd(fds[0]);
        std::thread::spawn(move || {
            for line in BufReader::new(read).lines().map_while(Result::ok) {
                let line = CString::new(line.replace('\0', "")).unwrap_or_default();
                __android_log_write(5, c"rawvibes".as_ptr(), line.as_ptr());
            }
        });
    }
}

fn cstring(env: &mut JNIEnv, s: &JString) -> CString {
    let s: String = env.get_string(s).map(Into::into).unwrap_or_default();
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

fn jbool(b: bool) -> jboolean {
    if b { JNI_TRUE } else { JNI_FALSE }
}

/// Starts the editor, its callbacks on `sink`, its data in `share`. Once; `false` if already started.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_rawvibes_Native_start(mut env: JNIEnv, _: JClass, sink: JObject, share: JString) -> jboolean {
    let (Ok(vm), Ok(sink)) = (env.get_java_vm(), env.new_global_ref(sink)) else { return JNI_FALSE };
    if VM.set(vm).is_err() || SINK.set(sink).is_err() {
        return JNI_FALSE;
    }
    stderr_to_logcat();
    let share = cstring(&mut env, &share);
    let callbacks = RvCallbacks { ctx: std::ptr::null_mut(), wake, publish, image, drop_image, shrink_image, toast, dialog };
    // SAFETY: `share` is a NUL-terminated string.
    jbool(unsafe { rawvibes_ffi::rv_start(callbacks, share.as_ptr()) })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_rawvibes_Native_pump(_: JNIEnv, _: JClass) {
    rawvibes_ffi::rv_pump();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_rawvibes_Native_cmd(mut env: JNIEnv, _: JClass, name: JString, args: JString) -> jboolean {
    let (name, args) = (cstring(&mut env, &name), cstring(&mut env, &args));
    // SAFETY: both are NUL-terminated strings.
    jbool(unsafe { rawvibes_ffi::rv_cmd(name.as_ptr(), args.as_ptr()) })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_rawvibes_Native_tr(mut env: JNIEnv, _: JClass, text_: JString) -> jstring {
    let t = cstring(&mut env, &text_);
    // SAFETY: a NUL-terminated string in; what comes out is freed once, by `rv_free`.
    let out = unsafe {
        let p = rawvibes_ffi::rv_tr(t.as_ptr());
        let s = text(p);
        rawvibes_ffi::rv_free(p);
        s
    };
    env.new_string(out).map(JString::into_raw).unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_rawvibes_Native_shutdown(_: JNIEnv, _: JClass) {
    rawvibes_ffi::rv_shutdown();
}
