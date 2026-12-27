//! RawVibes engine: UI-agnostic photo loading, GPU grading, LUT baking and
//! scopes. Front-ends talk to it through [`gpu::spawn`] jobs/results.

#[cfg(feature = "ai")]
pub mod ai;
#[cfg(test)]
mod audit;
pub mod ca;
pub mod chart;
#[cfg(any(all(target_os = "macos", target_arch = "aarch64"), target_os = "ios"))]
mod coreml;
pub mod crop;
pub mod deblur;
pub mod develop;
pub mod export;
pub mod gpu;
pub mod grade;
pub mod grain;
mod guard;
#[cfg(target_os = "android")]
pub use guard::forgive;
pub mod histmatch;
#[cfg(target_os = "ios")]
mod ios;
pub mod lab;
pub mod lens;
pub mod lensdb;
pub mod library;
pub mod lut;
pub mod makernote;
pub mod masks;
pub mod matching;
pub mod merge;
pub mod meta;
pub mod noise;
pub mod photo;
pub mod preset;
pub mod profiles;
pub mod raw;
pub mod scopes;
pub mod segment;
pub mod sidecar;
mod tones;
pub mod view;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Writes `path` whole or not at all: through a `.part` file beside it, renamed at the end, so a full disk or a crash
/// never costs the file it replaces. `sync` first brings the bytes to the disk itself, for a power cut too.
pub fn write_whole(path: &Path, bytes: &[u8], sync: bool) -> Result<(), String> {
    use std::io::Write;
    // The file a link points to, not the link.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let write = || {
        let mut f = std::fs::File::create(&part)?;
        f.write_all(bytes)?;
        if sync {
            f.sync_all()?;
        }
        std::fs::rename(&part, path)
    };
    write().map_err(|e: std::io::Error| {
        let _ = std::fs::remove_file(&part);
        e.to_string()
    })
}

static SHARE: OnceLock<PathBuf> = OnceLock::new();

/// Where the installed data is (`share/`: rawvibes/lensfun.json, rawvibes/models, locale), when the
/// front-end knows better (an app bundle); once, before anything reads it.
pub fn set_share_dir(dir: PathBuf) {
    let _ = SHARE.set(dir);
}

/// The installed data: as set, else `<prefix>/share` beside `<prefix>/bin`.
pub fn share_dir() -> Option<PathBuf> {
    SHARE
        .get()
        .cloned()
        .or_else(|| std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.parent()?.join("share"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A write that fails leaves the file it would replace, and nothing of its own.
    #[test]
    fn writes_whole_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("rawvibes-whole-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("full")).unwrap();
        std::fs::write(dir.join("full/old"), "old").unwrap();
        write_whole(&dir.join("a"), b"one", true).unwrap();
        write_whole(&dir.join("a"), b"two", false).unwrap();
        assert_eq!(std::fs::read(dir.join("a")).unwrap(), b"two");
        // Written, then not renamed: a folder is in its place.
        assert!(write_whole(&dir.join("full"), b"new", true).is_err());
        assert_eq!(std::fs::read(dir.join("full/old")).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
