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

/// Inside [`guarded`]: the GPU is not for the network in `source`, this time as its last run did not come back, for good
/// (this build of the app) the second time that happens: once may be the system taking the memory back. Kept in a file of
/// its own, as the run on the processor that follows takes the mark away.
#[cfg(any(target_os = "android", test))]
pub(crate) fn off_gpu(source: &Path) -> bool {
    let build = build();
    let off = source.with_extension("nogpu");
    let ended = times(source, &build) >= 2;
    let mut seen = fs::read_to_string(&off).unwrap_or_default().lines().filter(|b| *b == build).count();
    if ended {
        seen += 1;
        let _ = fs::write(&off, format!("{build}\n").repeat(seen));
    }
    ended || seen >= 2
}

/// The runs that began after `since` and did not come back are not held against their networks: the user closed the app,
/// or the system did while it was out of sight. Not those that ended it before. To call before the editor starts.
#[cfg(target_os = "android")]
pub fn forgive(since: std::time::SystemTime) {
    if let Some(dir) = crate::segment::models_dir() {
        forgive_in(&dir, since);
    }
}

#[cfg(any(target_os = "android", test))]
fn forgive_in(dir: &Path, since: std::time::SystemTime) {
    for mark in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
        let written = fs::metadata(&mark).and_then(|m| m.modified());
        let (Ok(written), Some("running")) = (written, mark.extension().and_then(|e| e.to_str())) else { continue };
        if written <= since {
            continue;
        }
        let text = fs::read_to_string(&mark).unwrap_or_default();
        let runs: Vec<&str> = text.lines().collect();
        if runs.len() < 2 {
            let _ = fs::remove_file(&mark);
        } else {
            let _ = fs::write(&mark, format!("{}\n", runs[..runs.len() - 1].join("\n")));
            // Still as old as the runs left in it.
            let _ = fs::File::options().write(true).open(&mark).and_then(|f| f.set_modified(written));
        }
    }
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
        let ends = || fs::write(source.with_extension("running"), format!("{}\n", build())).unwrap();
        ends();
        assert!(off(), "this time");
        assert!(!source.with_extension("running").exists());
        assert!(!off(), "once may not be the GPU's doing");
        ends();
        assert!(off());
        assert!(off(), "after a run that came back too");
        fs::write(source.with_extension("nogpu"), "another build").unwrap();
        assert!(!off());
        fs::remove_file(source.with_extension("nogpu")).unwrap();
    }

    #[test]
    fn only_the_last_run_is_forgiven() {
        use std::time::{Duration, SystemTime};
        let dir = std::env::temp_dir().join(format!("rawvibes-guard-forgive-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (once, twice, other) = (dir.join("a.running"), dir.join("b.running"), dir.join("c.onnx"));
        for (f, t) in [(&once, "x\n"), (&twice, "x\nx\n"), (&other, "x\n")] {
            fs::write(f, t).unwrap();
        }
        let hour = Duration::from_secs(3600);
        forgive_in(&dir, SystemTime::now() + hour);
        assert_eq!(fs::read_to_string(&twice).unwrap(), "x\nx\n", "ended the app before");
        let written = fs::metadata(&twice).unwrap().modified().unwrap();
        forgive_in(&dir, SystemTime::now() - hour);
        assert!(!once.exists() && other.exists());
        assert_eq!(fs::read_to_string(&twice).unwrap(), "x\n");
        assert_eq!(fs::metadata(&twice).unwrap().modified().unwrap(), written);
        fs::remove_dir_all(dir).unwrap();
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
