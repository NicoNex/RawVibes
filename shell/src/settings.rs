//! Tiny persisted preferences under `$XDG_CONFIG_HOME/rawvibes/`.
// shortcut: one file per value, as the GTK UI (same files on Linux); a real store once there are many.

use std::path::{Path, PathBuf};

fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_default()
}

/// The LUT library folder.
pub const LUT_FOLDER: &str = "lut-folder";
/// Folder of the last opened photo, where "Open Photo" starts.
pub const PHOTO_FOLDER: &str = "photo-folder";

fn file(name: &str) -> PathBuf {
    config_dir().join("rawvibes").join(name)
}

/// The filmstrip when RawVibes closed, one path per line, and the photo open then.
pub const ROLL: &str = "roll";
pub const LAST_PHOTO: &str = "last-photo";

/// The library's folder, and its filter and order (`rawvibes_core::library::Order`).
pub const LIBRARY_FOLDER: &str = "library-folder";
pub const LIBRARY_ORDER: &str = "library-order";

/// "1": RawVibes closed in the library, not in the editor.
pub const IN_LIBRARY: &str = "in-library";

/// "1": RAWs without edits open as in camera.
pub const AS_IN_CAMERA: &str = "as-in-camera";

/// Preview quality while editing: "auto", "fast", "balanced" or "best".
pub const PREVIEW_QUALITY: &str = "preview-quality";

/// "0": no full-quality frame after development controls rest.
pub const REFINE_IDLE: &str = "refine-idle";

/// The canvas background: "default", "black" or "white".
pub const BACKGROUND: &str = "background";

/// The stored value; until RawVibes stores its own, VibingLUT's (same keys).
pub fn value(key: &str) -> Option<String> {
    let vibinglut = config_dir().join("vibinglut").join(key);
    let text = std::fs::read_to_string(file(key)).or_else(|_| std::fs::read_to_string(vibinglut)).ok()?;
    let text = text.trim();
    #[cfg(target_os = "ios")]
    return Some(text.lines().map(here).collect::<Vec<_>>().join("\n"));
    #[cfg(not(target_os = "ios"))]
    Some(text.to_owned())
}

/// A stored `path` as it is now. iPadOS moves the app's container at an update: the paths in it follow. Another app's
/// folder, reached where it is, exists and stays.
#[cfg(target_os = "ios")]
pub fn here(path: &str) -> String {
    match dirs::home_dir() {
        Some(home) if !Path::new(path).exists() => rebase(path, &home.to_string_lossy()),
        _ => path.to_owned(),
    }
}

/// `path` in an app's container (`…/Data/Application/<UUID>/…`) as it is in the one at `home`; any other unchanged.
#[cfg(any(target_os = "ios", test))]
fn rebase(path: &str, home: &str) -> String {
    let inside = path.split_once("/Data/Application/").and_then(|(_, rest)| rest.split_once('/'));
    inside.map_or_else(|| path.to_owned(), |(_, rest)| format!("{home}/{rest}"))
}

pub fn set_value(key: &str, value: &str) -> std::io::Result<()> {
    let f = file(key);
    std::fs::create_dir_all(f.parent().expect("config file has a parent"))?;
    rawvibes_core::write_whole(&f, value.as_bytes(), false).map_err(std::io::Error::other)
}

pub fn folder(key: &str) -> Option<PathBuf> {
    Some(PathBuf::from(value(key)?)).filter(|p| p.is_dir())
}

pub fn set_folder(key: &str, dir: &Path) -> std::io::Result<()> {
    set_value(key, &dir.to_string_lossy())
}

/// Where presets are saved (`rawvibes_core::preset` JSON files).
pub fn presets_dir() -> PathBuf {
    file("presets")
}

/// Last photo export format (`PhotoFormat::tag`).
pub const EXPORT_FORMAT: &str = "export-format";

/// Last JPEG export quality, 1–100.
pub const JPEG_QUALITY: &str = "jpeg-quality";

/// HDR headroom, in stops above SDR white (the Photo tab's HDR section).
pub const HDR_HEADROOM: &str = "hdr-headroom";

/// "1": the preview shows the HDR rendition.
pub const HDR_PREVIEW: &str = "hdr-preview";

/// What exported photos carry (`rawvibes_core::meta::Policy::tag`).
pub const METADATA_POLICY: &str = "metadata-policy";

/// Appended to an exported photo's name (`_edit` when empty).
pub const EXPORT_SUFFIX: &str = "export-suffix";

/// The author defaults stamped on exports whose photo leaves them empty.
pub const AUTHOR: &str = "author";
pub const COPYRIGHT: &str = "copyright";
pub const AUTHOR_EMAIL: &str = "author-email";
pub const AUTHOR_WEBSITE: &str = "author-website";

/// A stored on/off setting ("1"/"0"); `default` when never set.
pub fn flag(key: &str, default: bool) -> bool {
    value(key).map_or(default, |v| v == "1")
}

pub fn set_flag(key: &str, on: bool) -> std::io::Result<()> {
    set_value(key, if on { "1" } else { "0" })
}

#[cfg(test)]
mod tests {
    use super::rebase;

    #[test]
    fn container_paths_follow_the_app() {
        let home = "/var/mobile/Containers/Data/Application/NEW";
        let old = "/private/var/mobile/Containers/Data/Application/OLD/Documents/LUTs";
        assert_eq!(rebase(old, home), format!("{home}/Documents/LUTs"));
        for other in ["/private/var/mobile/Containers/Shared/AppGroup/X/a.RW2", "auto", ""] {
            assert_eq!(rebase(other, home), other);
        }
    }
}
