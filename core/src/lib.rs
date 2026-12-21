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

use std::path::PathBuf;
use std::sync::OnceLock;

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
