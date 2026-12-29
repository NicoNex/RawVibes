//! Translations from the GTK UI's `rawvibes` gettext catalogues (`.mo`), read here: one translation for
//! every interface, and no libintl to link (iOS has none).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// `gettext!("… {} …", a, b)`: the translation with `{}` filled in order.
#[macro_export]
macro_rules! gettext {
    ($msgid:literal, $($arg:expr),+ $(,)?) => {{
        let args = [$($arg.to_string()),+];
        $crate::i18n::fill(&$crate::i18n::gettext($msgid), &args)
    }};
}

static CATALOGUE: OnceLock<HashMap<String, String>> = OnceLock::new();

/// The interface's translation of `msgid`, or `msgid` itself.
pub fn gettext(msgid: &str) -> String {
    CATALOGUE.get().and_then(|c| c.get(msgid)).cloned().unwrap_or_else(|| msgid.to_owned())
}

pub fn fill(template: &str, args: &[String]) -> String {
    let mut parts = template.split("{}");
    let mut out = parts.next().unwrap_or_default().to_string();
    for (part, arg) in parts.zip(args.iter().map(String::as_str).chain(std::iter::repeat(""))) {
        out += arg;
        out += part;
    }
    out
}

/// The languages to look for, as gettext picks them: `LANGUAGE` (a list), else `LC_ALL`, `LC_MESSAGES`, `LANG`.
fn languages() -> Vec<String> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let locale = var("LC_ALL").or_else(|| var("LC_MESSAGES")).or_else(|| var("LANG"));
    // gettext ignores LANGUAGE in the C locale; so does this, unless LANGUAGE is all there is.
    let base = |l: &str| l.split(['.', '@']).next().unwrap_or_default().to_owned();
    let list = match (var("LANGUAGE"), &locale) {
        (Some(l), Some(loc)) if !matches!(base(loc).as_str(), "C" | "POSIX") => l,
        (Some(l), None) => l,
        (None, None) => system_languages(),
        _ => locale.unwrap_or_default(),
    };
    let mut out = Vec::new();
    for l in list.split(':') {
        // "it_IT.UTF-8@euro" → "it_IT", then "it".
        let l = l.split(['.', '@']).next().unwrap_or_default();
        if l.is_empty() || l == "C" || l == "POSIX" {
            continue;
        }
        out.push(l.to_owned());
        if let Some((lang, _)) = l.split_once('_') {
            out.push(lang.to_owned());
        }
    }
    out
}

/// The languages chosen in System Settings, as a LANGUAGE list ("it_IT:en"): an app opened from the Finder
/// or on iPadOS has no locale variables, and libintl read these too.
#[cfg(target_vendor = "apple")]
fn system_languages() -> String {
    let langs = objc2_foundation::NSLocale::preferredLanguages();
    langs.iter().map(|l| l.to_string().replace('-', "_")).collect::<Vec<_>>().join(":")
}

#[cfg(not(target_vendor = "apple"))]
fn system_languages() -> String {
    String::new()
}

/// Those of `languages` preferred to English, which has no catalogue: it is the source strings, not a language to skip.
fn before_english(languages: Vec<String>) -> impl Iterator<Item = String> {
    languages.into_iter().take_while(|l| l != "en" && !l.starts_with("en_"))
}

/// Loads the first catalogue in `dir` for the environment's languages; none leaves the English source strings.
pub fn bind(dir: &Path) {
    let found =
        before_english(languages()).find_map(|l| std::fs::read(dir.join(l).join("LC_MESSAGES/rawvibes.mo")).ok());
    if let Some(map) = found.as_deref().and_then(parse_mo) {
        let _ = CATALOGUE.set(map);
    }
}

/// A `.mo` file's singular messages (plural forms keep their first); `None` if it is not one.
fn parse_mo(b: &[u8]) -> Option<HashMap<String, String>> {
    let magic = u32::from_le_bytes(b.get(0..4)?.try_into().ok()?);
    let word: fn([u8; 4]) -> u32 = match magic {
        0x9504_12de => u32::from_le_bytes,
        0xde12_0495 => u32::from_be_bytes,
        _ => return None,
    };
    let at = |o: usize| Some(word(b.get(o..o + 4)?.try_into().ok()?) as usize);
    let (n, originals, translations) = (at(8)?, at(12)?, at(16)?);
    let text = |table: usize, i: usize| -> Option<&str> {
        let (len, off) = (at(table + 8 * i)?, at(table + 8 * i + 4)?);
        std::str::from_utf8(b.get(off..off + len)?).ok()
    };
    let mut map = HashMap::with_capacity(n);
    for i in 0..n {
        let id = text(originals, i)?.split('\0').next().unwrap_or_default();
        let tr = text(translations, i)?.split('\0').next().unwrap_or_default();
        // "": the header; an empty translation: untranslated.
        if !id.is_empty() && !tr.is_empty() {
            map.insert(id.to_owned(), tr.to_owned());
        }
    }
    Some(map)
}

/// Installed: `<share>/locale`; dev: `make` puts catalogues in `target/locale`.
pub fn locale_dir() -> PathBuf {
    rawvibes_core::share_dir()
        .map(|d| d.join("locale"))
        .filter(|d| d.join("it/LC_MESSAGES/rawvibes.mo").exists())
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/locale")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-message catalogue, as msgfmt lays it out (little-endian).
    fn mo(pairs: &[(&str, &str)]) -> Vec<u8> {
        let n = pairs.len();
        let (orig, trans) = (28, 28 + 8 * n);
        let mut strings = Vec::new();
        let mut tables = (Vec::new(), Vec::new());
        let base = 28 + 16 * n;
        for (id, tr) in pairs {
            for (s, t) in [(id, &mut tables.0), (tr, &mut tables.1)] {
                t.extend((s.len() as u32).to_le_bytes());
                t.extend(((base + strings.len()) as u32).to_le_bytes());
                strings.extend(s.as_bytes());
                strings.push(0);
            }
        }
        let mut b = Vec::new();
        for w in [0x9504_12de, 0, n as u32, orig as u32, trans as u32, 0, 0] {
            b.extend(w.to_le_bytes());
        }
        b.extend(tables.0);
        b.extend(tables.1);
        b.extend(strings);
        b
    }

    #[test]
    fn reads_a_catalogue() {
        let m = parse_mo(&mo(&[("", "Content-Type: text/plain\n"), ("Open", "Apri"), ("Skip", "")])).unwrap();
        assert_eq!(m.get("Open").map(String::as_str), Some("Apri"));
        assert!(!m.contains_key(""), "header");
        assert!(!m.contains_key("Skip"), "untranslated");
        assert!(parse_mo(b"not a catalogue").is_none());
    }

    #[test]
    fn english_first_is_english() {
        let kept = |l: &[&str]| before_english(l.iter().map(|s| s.to_string()).collect()).collect::<Vec<_>>();
        assert!(kept(&["en_US", "en", "it_IT", "it"]).is_empty());
        assert_eq!(kept(&["de_DE", "de", "it_IT", "it", "en"]), ["de_DE", "de", "it_IT", "it"]);
    }

    #[test]
    fn the_real_catalogue_has_italian() {
        let Ok(b) = std::fs::read(locale_dir().join("it/LC_MESSAGES/rawvibes.mo")) else {
            return eprintln!("no catalogue built, skipped");
        };
        assert!(parse_mo(&b).unwrap().len() > 100);
    }
}
