//! RawVibes engine: UI-agnostic photo loading, GPU grading, LUT baking and
//! scopes. Front-ends talk to it through [`gpu::spawn`] jobs/results.

#[cfg(feature = "ai")]
pub mod ai;
#[cfg(test)]
mod audit;
pub mod ca;
pub mod chart;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod coreml;
pub mod crop;
pub mod deblur;
pub mod develop;
pub mod export;
pub mod gpu;
pub mod grade;
pub mod grain;
pub mod histmatch;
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
