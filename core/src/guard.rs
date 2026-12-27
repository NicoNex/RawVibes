//! Networks that may end the app: iPadOS and Android kill one that asks too much memory, and a phone's GPU driver may
//! crash, with no error to catch.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The runs of the network in `source` that did not come back: a line each, the build that ran it.
fn mark(source: &Path) -> PathBuf {
    source.with_extension("running")
}

fn times(source: &Path, build: &str) -> usize {
    fs::read_to_string(mark(source)).unwrap_or_default().lines().filter(|b| *b == build).count()
}

/// `work` with the network of `source`, unless it ended RawVibes the last two times: the photo left open would run it
/// again at every start. Then it says so instead. Twice, as an app closed from the switcher, or in the background, leaves
/// the same mark. Another build of the app tries again, as does the network downloaded again. One run at a time, so that
/// the mark is the one that did not come back.
pub(crate) fn guarded<T>(source: &Path, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if !cfg!(any(target_os = "ios", target_os = "android", test)) {
        return work();
    }
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    struct Mark(PathBuf);
    impl Drop for Mark {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let build = build();
    let times = times(source, &build);
    if times >= 2 {
        // The mark is kept: not this run's to take away.
        return Err("it closed RawVibes the last times: delete it in the settings to try again".into());
    }
    let mark = Mark(mark(source));
    let _ = fs::write(&mark.0, format!("{build}\n").repeat(times + 1));
    work()
}

/// Inside [`guarded`]: the GPU is not for the network in `source`, as a run of it did not come back. Remembered for this
/// build of the app: the run on the processor that follows takes the mark away.
#[cfg(any(target_os = "android", test))]
pub(crate) fn off_gpu(source: &Path) -> bool {
    let build = build();
    let off = source.with_extension("nogpu");
    if times(source, &build) >= 2 {
        let _ = fs::write(&off, &build);
        return true;
    }
    fs::read_to_string(off).is_ok_and(|b| b == build)
}

/// This build of the app: when its executable was written; on Android, whose executable is the system's, its data.
fn build() -> String {
    let data = || crate::share_dir().map(|d| d.join(".version")).ok_or(std::io::ErrorKind::NotFound.into());
    let file = if cfg!(target_os = "android") { data() } else { std::env::current_exe() };
    let made = file.and_then(fs::metadata).and_then(|m| m.modified());
    made.map(|t| format!("{t:?}")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gpu_that_ended_the_app_stays_off() {
        let source = std::env::temp_dir().join(format!("rawvibes-guard-gpu-{}.onnx", std::process::id()));
        let off = || guarded(&source, || Ok(off_gpu(&source))).unwrap();
        assert!(!off());
        fs::write(source.with_extension("running"), format!("{}\n", build())).unwrap();
        assert!(off());
        assert!(!source.with_extension("running").exists());
        assert!(off(), "after a run that came back too");
        fs::write(source.with_extension("nogpu"), "another build").unwrap();
        assert!(!off());
        fs::remove_file(source.with_extension("nogpu")).unwrap();
    }

    #[test]
    fn what_ended_the_app_is_not_run_again() {
        let source = std::env::temp_dir().join(format!("rawvibes-guard-{}.onnx", std::process::id()));
        assert_eq!(guarded(&source, || Ok(1)), Ok(1));
        // As runs that never came back leave it: once may be the user closing the app.
        let left = |times| fs::write(source.with_extension("running"), format!("{}\n", build()).repeat(times)).unwrap();
        left(1);
        assert_eq!(guarded(&source, || Ok(1)), Ok(1));
        left(1);
        guarded(&source, || {
            assert_eq!(fs::read_to_string(source.with_extension("running")).unwrap().lines().count(), 2);
            Ok(())
        })
        .unwrap();
        left(2);
        assert!(guarded(&source, || Ok(1)).is_err());
        fs::write(source.with_extension("running"), "another build").unwrap();
        assert_eq!(guarded(&source, || Ok(2)), Ok(2));
        assert!(!source.with_extension("running").exists());
    }
}
