//! The editor for the Android interface: `rawvibes-ffi`'s C ABI behind JNI, its callbacks calls on a Kotlin object
//! (`com.niconex.rawvibes.Native.Sink`). What `swift/RawVibes/Core/Engine.swift`'s callbacks are to the Swift interface.
//! `start` and `pump` run on the main thread, and so do the callbacks but `wake`.

use std::ffi::{CString, c_char, c_void};
use std::sync::OnceLock;

use jni::errors::{Error, LogErrorAndDefault};
use jni::objects::{Global, JClass, JObject, JString};
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
#[cfg(target_os = "android")]
use jni::sys::jlong;
use jni::sys::{JNI_FALSE, JNI_TRUE, jboolean, jstring};
use jni::{Env, EnvUnowned, JValue, JavaVM, jni_sig, jni_str};
use rawvibes_ffi::{RvCallbacks, c, text};

static VM: OnceLock<JavaVM> = OnceLock::new();
static SINK: OnceLock<Global<JObject<'static>>> = OnceLock::new();

/// `f` with the calling thread's JNI environment (a thread of Rust's own is attached once, for good) and the sink, in a
/// local frame of its own: callbacks come many at a time inside one `pump`. A Kotlin exception comes back as an error,
/// dropped: never carried into Rust.
fn call(f: impl FnOnce(&mut Env, &JObject) -> Result<(), Error>) {
    let (Some(vm), Some(sink)) = (VM.get(), SINK.get()) else { return };
    let _ = vm.attach_current_thread(|env| f(env, sink.as_obj()));
}

/// A callback's strings as Java strings, then the sink's method `name` with them and `rest` after.
fn strings(name: &JNIStr, sig: &MethodSignature, texts: &[*const c_char], rest: &[JValue]) {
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
    call(|env, sink| env.call_method(sink, jni_str!("wake"), jni_sig!("()V"), &[]).map(drop));
}

extern "C" fn publish(_: *mut c_void, kind: *const c_char, json: *const c_char) {
    strings(jni_str!("publish"), &jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"), &[kind, json], &[]);
}

extern "C" fn image(_: *mut c_void, key: *const c_char, pixels: *const u8, len: usize, w: u32, h: u32, half: bool) {
    call(|env, sink| {
        let key = env.new_string(unsafe { text(key) })?;
        // Over the editor's own pixels, read before this returns: the sink copies them into a bitmap.
        let buf = unsafe { env.new_direct_byte_buffer(pixels.cast_mut(), len) }?;
        let args = [
            JValue::Object(&key),
            JValue::Object(&buf),
            JValue::Int(w as i32),
            JValue::Int(h as i32),
            JValue::Bool(half),
        ];
        env.call_method(sink, jni_str!("image"), jni_sig!("(Ljava/lang/String;Ljava/nio/ByteBuffer;IIZ)V"), &args)
            .map(drop)
    });
}

extern "C" fn drop_image(_: *mut c_void, key: *const c_char) {
    strings(jni_str!("dropImage"), &jni_sig!("(Ljava/lang/String;)V"), &[key], &[]);
}

extern "C" fn shrink_image(_: *mut c_void, key: *const c_char) {
    strings(jni_str!("shrinkImage"), &jni_sig!("(Ljava/lang/String;)V"), &[key], &[]);
}

extern "C" fn toast(_: *mut c_void, text: *const c_char, action: *const c_char, id: i32) {
    strings(
        jni_str!("toast"),
        &jni_sig!("(Ljava/lang/String;Ljava/lang/String;I)V"),
        &[text, action],
        &[JValue::Int(id)],
    );
}

extern "C" fn dialog(_: *mut c_void, kind: *const c_char, options: *const c_char) {
    strings(jni_str!("dialog"), &jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"), &[kind, options], &[]);
}

/// `rawvibes_core::segment::FETCH`, by the sink's `download`, a Java stream; on the download's own thread.
#[cfg(target_os = "android")]
fn fetch(url: &str, from: u64, to: &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
    let (Some(vm), Some(sink)) = (VM.get(), SINK.get()) else { return Err("not started".into()) };
    let read = |env: &mut Env| -> Result<Result<(), String>, Error> {
        let url = env.new_string(url)?;
        let args = [JValue::Object(&url), JValue::Long(from as i64)];
        let sig = jni_sig!("(Ljava/lang/String;J)Ljava/io/InputStream;");
        let stream = env.call_method(sink.as_obj(), jni_str!("download"), sig, &args)?.l()?;
        let mut bytes = vec![0i8; 1 << 16];
        let buffer = env.new_byte_array(bytes.len())?;
        let mut copy = || -> Result<Result<(), String>, Error> {
            loop {
                let n =
                    env.call_method(&stream, jni_str!("read"), jni_sig!("([B)I"), &[JValue::Object(&buffer)])?.i()?;
                let Ok(n) = usize::try_from(n) else { return Ok(Ok(())) }; // -1: the end
                buffer.get_region(env, 0, &mut bytes[..n])?;
                // SAFETY: an i8 is a byte.
                if let Err(why) = to(unsafe { std::slice::from_raw_parts(bytes.as_ptr().cast(), n) }) {
                    return Ok(Err(why));
                }
            }
        };
        let end = copy();
        let _ = env.exception_catch();
        let _ = env.call_method(&stream, jni_str!("close"), jni_sig!("()V"), &[]);
        end
    };
    // What Java says is for programmers, and has a stack trace.
    vm.attach_current_thread(read).unwrap_or_else(|e| {
        eprintln!("download: {e}");
        Err("no connection".into())
    })
}

#[cfg(target_os = "android")]
unsafe extern "C" {
    fn pipe(fds: *mut i32) -> i32;
    fn dup2(old: i32, new: i32) -> i32;
    fn __android_log_write(prio: i32, tag: *const c_char, text: *const c_char) -> i32;
}

/// The editor's messages (`eprintln!`) into logcat, line by line: Android throws stderr away.
#[cfg(target_os = "android")]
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
                let line = c(&line);
                __android_log_write(5, c"rawvibes".as_ptr(), line.as_ptr());
            }
        });
    }
}

fn cstring(s: &JString) -> CString {
    c(&s.to_string())
}

fn jbool(b: bool) -> jboolean {
    if b { JNI_TRUE } else { JNI_FALSE }
}

/// Starts the editor, its callbacks on `sink`, its data in `share`. Once; `false` if already started.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_niconex_rawvibes_Native_start<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    sink: JObject<'local>,
    share: JString<'local>,
) -> jboolean {
    env.with_env(|env| -> Result<_, Error> {
        if VM.set(env.get_java_vm()?).is_err() || SINK.set(env.new_global_ref(sink)?).is_err() {
            return Ok(JNI_FALSE);
        }
        #[cfg(target_os = "android")]
        {
            stderr_to_logcat();
            let _ = rawvibes_core::segment::FETCH.set(fetch);
        }
        let share = cstring(&share);
        let callbacks =
            RvCallbacks { ctx: std::ptr::null_mut(), wake, publish, image, drop_image, shrink_image, toast, dialog };
        // SAFETY: `share` is a NUL-terminated string.
        Ok(jbool(unsafe { rawvibes_ffi::rv_start(callbacks, share.as_ptr()) }))
    })
    .resolve::<LogErrorAndDefault>()
}

/// `rawvibes_core::forgive`, `since` in milliseconds of the epoch.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_niconex_rawvibes_Native_forgive<'local>(
    _: EnvUnowned<'local>,
    _: JClass<'local>,
    since: jlong,
) {
    rawvibes_core::forgive(std::time::UNIX_EPOCH + std::time::Duration::from_millis(since.max(0) as u64));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_niconex_rawvibes_Native_pump<'local>(_: EnvUnowned<'local>, _: JClass<'local>) {
    rawvibes_ffi::rv_pump();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_niconex_rawvibes_Native_cmd<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    name: JString<'local>,
    args: JString<'local>,
) -> jboolean {
    env.with_env(|_| -> Result<_, Error> {
        let (name, args) = (cstring(&name), cstring(&args));
        // SAFETY: both are NUL-terminated strings.
        Ok(jbool(unsafe { rawvibes_ffi::rv_cmd(name.as_ptr(), args.as_ptr()) }))
    })
    .resolve::<LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_niconex_rawvibes_Native_tr<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    text_: JString<'local>,
) -> jstring {
    env.with_env(|env| -> Result<_, Error> {
        let t = cstring(&text_);
        // SAFETY: a NUL-terminated string in; what comes out is freed once, by `rv_free`.
        let out = unsafe {
            let p = rawvibes_ffi::rv_tr(t.as_ptr());
            let s = text(p);
            rawvibes_ffi::rv_free(p);
            s
        };
        Ok(env.new_string(out)?.into_raw())
    })
    .resolve::<LogErrorAndDefault>()
}
