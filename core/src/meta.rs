//! Photo metadata: read from the source (RAW, JPEG, TIFF), completed with the
//! author's defaults, filtered by the export policy, written as EXIF and XMP.

use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;

pub use rawler::decoders::RawMetadata;
pub use rawler::exif::Exif;
use rawler::formats::tiff::reader::TiffReader;
use rawler::formats::tiff::{DirectoryWriter, GenericTiffReader, IFD, TiffWriter};
pub use rawler::formats::tiff::{Rational, SRational};
use rawler::tags::{ExifTag, TiffCommonTag};

use crate::sidecar::Meta;

/// The camera's metadata of `path`; `None` when it has none or cannot be read.
pub fn read(path: &Path) -> Option<RawMetadata> {
    // rawler may index past the end of a damaged file.
    crate::photo::caught(|| Ok(read_any(path))).ok()?
}

fn read_any(path: &Path) -> Option<RawMetadata> {
    if crate::photo::is_raw(path) {
        let src = rawler::rawsource::RawSource::new(path).ok()?;
        return rawler::get_decoder(&src).ok()?.raw_metadata(&src, &Default::default()).ok();
    }
    // Only the headers are read: the decode reads the pixels.
    let mut file = BufReader::new(std::fs::File::open(path).ok()?);
    let mut magic = [0; 4];
    file.read_exact(&mut magic).ok()?;
    file.rewind().ok()?;
    let (exif, make, model) = match magic {
        [0xff, 0xd8, ..] => {
            // Not rawler's `Jfif`: it never ends on a file cut in its EXIF or XMP, and leaves out the GPS.
            let mut head = Vec::new();
            file.take(1 << 18).read_to_end(&mut head).ok()?;
            read_tiff_exif(crate::makernote::exif_block(&head)?)?
        }
        [b'I', b'I', b'*', 0] | [b'M', b'M', 0, b'*'] => read_tiff(&mut file)?,
        _ => return None,
    };
    Some(RawMetadata { exif, make, model, ..Default::default() })
}

/// EXIF, make and model of a TIFF stream (a TIFF file, or a JPEG's EXIF block).
pub fn read_tiff_exif(tiff: &[u8]) -> Option<(Exif, String, String)> {
    read_tiff(&mut Cursor::new(tiff))
}

fn read_tiff<R: Read + Seek>(tiff: &mut R) -> Option<(Exif, String, String)> {
    let subs = [TiffCommonTag::ExifIFDPointer.into(), ExifTag::GPSInfo.into()];
    let reader = GenericTiffReader::new(tiff, 0, 0, Some(0), &subs).ok()?;
    from_ifd(reader.file().chain.first()?)
}

fn from_ifd(root: &IFD) -> Option<(Exif, String, String)> {
    Some((Exif::new(root).ok()?, ascii(root, TiffCommonTag::Make), ascii(root, TiffCommonTag::Model)))
}

fn ascii(ifd: &IFD, tag: TiffCommonTag) -> String {
    ifd.get_entry(tag).and_then(|e| e.value.as_string()).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// `m` with every empty field taken from `d`; `{year}` and `{creator}` expanded in the copyright.
pub fn with_defaults(m: &Meta, d: &Meta, year: Option<i32>) -> Meta {
    let pick = |a: &String, b: &String| if a.trim().is_empty() { b.clone() } else { a.clone() };
    let creator = pick(&m.creator, &d.creator);
    let year = year.unwrap_or_else(current_year).to_string();
    let template = pick(&m.copyright, &d.copyright);
    // "© 2024 " would be stamped on every photo of an unnamed author.
    let copyright = if template.contains("{creator}") && creator.trim().is_empty() {
        String::new()
    } else {
        template.replace("{year}", &year).replace("{creator}", &creator)
    };
    Meta {
        title: pick(&m.title, &d.title),
        caption: pick(&m.caption, &d.caption),
        keywords: if m.keywords.is_empty() { d.keywords.clone() } else { m.keywords.clone() },
        creator,
        copyright,
        email: pick(&m.email, &d.email),
        website: pick(&m.website, &d.website),
        city: pick(&m.city, &d.city),
        country: pick(&m.country, &d.country),
    }
}

/// This year (UTC), from the system clock.
fn current_year() -> i32 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // Howard Hinnant's civil_from_days, year only.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    (yoe + era * 400 + i64::from(mp >= 10)) as i32
}

fn escape(s: &str) -> String {
    // XML 1.0 allows no control characters but tab, newline and carriage return.
    let s: String = s.chars().filter(|&c| !c.is_control() || matches!(c, '\t' | '\n' | '\r')).collect();
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The XMP packet of `m`; `None` when every field is empty.
pub fn xmp(m: &Meta) -> Option<String> {
    let mut body = String::new();
    let mut put = |tag: &str, inner: String| body.push_str(&format!("<{tag}>{inner}</{tag}>\n"));
    let alt = |v: &str| format!("<rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt>", escape(v));
    let list = |kind: &str, vs: &[String]| {
        let items: String = vs.iter().map(|v| format!("<rdf:li>{}</rdf:li>", escape(v))).collect();
        format!("<rdf:{kind}>{items}</rdf:{kind}>")
    };
    for (tag, v) in [("dc:title", &m.title), ("dc:description", &m.caption), ("dc:rights", &m.copyright)] {
        if !v.trim().is_empty() {
            put(tag, alt(v));
        }
    }
    if !m.creator.trim().is_empty() {
        put("dc:creator", list("Seq", std::slice::from_ref(&m.creator)));
    }
    if !m.keywords.is_empty() {
        put("dc:subject", list("Bag", &m.keywords));
    }
    for (tag, v) in [("photoshop:City", &m.city), ("photoshop:Country", &m.country)] {
        if !v.trim().is_empty() {
            put(tag, escape(v));
        }
    }
    let contact: String = [("CiEmailWork", &m.email), ("CiUrlWork", &m.website)]
        .iter()
        .filter(|(_, v)| !v.trim().is_empty())
        .map(|(t, v)| format!("<Iptc4xmpCore:{t}>{}</Iptc4xmpCore:{t}>", escape(v)))
        .collect();
    if !contact.is_empty() {
        body.push_str(&format!(
            "<Iptc4xmpCore:CreatorContactInfo rdf:parseType=\"Resource\">{contact}</Iptc4xmpCore:CreatorContactInfo>\n"
        ));
    }
    if body.is_empty() {
        return None;
    }
    Some(format!(
        concat!(
            "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n",
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n",
            "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" ",
            "xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\" ",
            "xmlns:Iptc4xmpCore=\"http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/\" xmp:CreatorTool=\"RawVibes\">\n",
            "{}</rdf:Description></rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>"
        ),
        body
    ))
}

/// How a photo was shot, in words; empty where the camera recorded nothing.
#[derive(Default)]
pub struct Shot {
    /// Camera and lens.
    pub gear: String,
    pub exposure: String,
    pub focal: String,
    pub taken: String,
}

impl Shot {
    pub fn of(src: &RawMetadata) -> Self {
        let e = &src.exif;
        let focal = e.focal_length.filter(|r| r.n != 0 && r.d != 0).map(|r| format!("{} mm", trim(r.as_f32())));
        Self {
            gear: dotted([camera_name(src), lens_name(src).unwrap_or_default()]),
            exposure: exposure_line(e),
            focal: focal.unwrap_or_default(),
            taken: e.date_time_original.as_deref().map(taken_line).unwrap_or_default(),
        }
    }

    /// All of it, what matters most first.
    pub fn line(self) -> String {
        dotted([self.exposure, self.focal, self.taken, self.gear])
    }
}

fn dotted<const N: usize>(parts: [String; N]) -> String {
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// `2.80` as `2.8`, `8.0` as `8`.
fn trim(v: f32) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").unwrap_or(&s).to_string()
}

/// `2023:07:14 18:02:11` as `2023-07-14 18:02`.
fn taken_line(d: &str) -> String {
    let (date, time) = d.split_once(' ').unwrap_or((d, ""));
    format!("{} {}", date.replace(':', "-"), time.get(..5).unwrap_or(time)).trim().to_string()
}

/// `1/250 s · f/2.8 · ISO 400 · +0.3 EV`, whatever of it the camera recorded.
fn exposure_line(e: &Exif) -> String {
    let mut parts = Vec::new();
    if let Some(t) = e.exposure_time.filter(|t| t.n != 0 && t.d != 0) {
        let secs = t.as_f32();
        // As cameras do: 0.8 s is no 1/1.
        parts.push(if secs < 0.3 { format!("1/{} s", (1.0 / secs).round()) } else { format!("{} s", trim(secs)) });
    }
    // A manual lens reports f/0: no aperture is better than a wrong one.
    if let Some(f) = e.fnumber.filter(|f| f.n != 0 && f.d != 0) {
        parts.push(format!("f/{}", trim(f.as_f32())));
    }
    if let Some(iso) = e.iso_speed_ratings.map(u32::from).or(e.iso_speed) {
        parts.push(format!("ISO {iso}"));
    }
    if let Some(b) = e.exposure_bias.filter(|b| b.d != 0 && b.n != 0) {
        parts.push(format!("{:+.1} EV", b.n as f64 / b.d as f64));
    }
    parts.join(" · ")
}

/// The year the photo was taken, from its `DateTimeOriginal` (`YYYY:MM:DD hh:mm:ss`).
/// The camera as `make model`, the make once.
pub fn camera_name(src: &RawMetadata) -> String {
    if src.model.starts_with(&src.make) {
        src.model.clone()
    } else {
        format!("{} {}", src.make, src.model).trim().to_string()
    }
}

/// The lens model the photo names: the EXIF's, else the maker notes'.
pub fn lens_name(src: &RawMetadata) -> Option<String> {
    src.exif.lens_model.clone().or_else(|| src.lens.as_ref().map(|l| l.lens_model.clone()))
}

pub fn capture_year(src: &RawMetadata) -> Option<i32> {
    src.exif.date_time_original.as_deref()?.get(..4)?.parse().ok()
}

/// How much metadata an exported photo carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Policy {
    /// Everything, location and serial numbers included.
    All,
    /// Camera, exposure, date, rights and description; no location, no serial numbers.
    #[default]
    Essential,
    /// Creator, copyright and contact only.
    Copyright,
    None,
}

impl Policy {
    pub const ALL: [Policy; 4] = [Policy::All, Policy::Essential, Policy::Copyright, Policy::None];

    pub fn tag(self) -> &'static str {
        match self {
            Policy::All => "all",
            Policy::Essential => "essential",
            Policy::Copyright => "copyright",
            Policy::None => "none",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.tag() == tag)
    }
}

/// What an export embeds: an EXIF block (a TIFF stream, without the `Exif\0\0` header) and an XMP packet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tags {
    pub exif: Vec<u8>,
    pub xmp: Option<String>,
}

/// The tags of an export `size` pixels big: `src`'s camera metadata and `m` (already
/// completed with the defaults), filtered by `policy`.
pub fn tags(src: Option<&RawMetadata>, m: &Meta, policy: Policy, size: (u32, u32)) -> Tags {
    if policy == Policy::None {
        return Tags::default();
    }
    let mut md = src.cloned().unwrap_or_default();
    // Copyright only: the author's own fields, nothing about the photo.
    let narrowed;
    let m = if policy == Policy::Copyright {
        let (creator, copyright, email, website) =
            (m.creator.clone(), m.copyright.clone(), m.email.clone(), m.website.clone());
        narrowed = Meta { creator, copyright, email, website, ..Default::default() };
        &narrowed
    } else {
        m
    };
    let e = &mut md.exif;
    match policy {
        Policy::Essential => {
            (e.gps, e.serial_number, e.lens_serial_number) = (None, None, None);
            (e.owner_name, e.user_comment) = (None, None);
        }
        Policy::Copyright => {
            let (artist, copyright) = (e.artist.take(), e.copyright.take());
            *e = Exif { artist, copyright, ..Default::default() };
            (md.make, md.model) = (String::new(), String::new());
        }
        Policy::All | Policy::None => {}
    }
    // The exported pixels are already upright.
    e.orientation = Some(1);
    // EXIF ASCII fields carry the text as UTF-8 bytes; XMP is the authoritative copy.
    for (field, v) in [(&mut e.artist, &m.creator), (&mut e.copyright, &m.copyright)] {
        if !v.trim().is_empty() {
            *field = Some(v.clone());
        }
    }
    // A write failure only loses the EXIF block, never the export.
    let exif = write_exif(&md, m.title.trim(), (policy != Policy::Copyright).then_some(size)).unwrap_or_default();
    Tags { exif, xmp: xmp(m) }
}

/// `md` as a TIFF stream: IFD0, the Exif IFD (with `size` and sRGB when given) and the GPS IFD.
fn write_exif(md: &RawMetadata, title: &str, size: Option<(u32, u32)>) -> rawler::formats::tiff::Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    let mut tiff = TiffWriter::new(&mut buf)?;
    let (mut root, mut ex) = (DirectoryWriter::new(), DirectoryWriter::new());
    md.write_exif_tags(&mut tiff, &mut root, &mut ex)?;
    for (tag, v) in [(TiffCommonTag::Make, &md.make), (TiffCommonTag::Model, &md.model)] {
        if !v.is_empty() {
            root.add_tag(tag, v.as_str());
        }
    }
    root.add_tag(TiffCommonTag::Software, concat!("RawVibes ", env!("CARGO_PKG_VERSION")));
    if !title.is_empty() {
        root.add_tag(ExifTag::ImageDescription, title);
    }
    if let Some((w, h)) = size {
        // Required by the EXIF spec for JPEG: centred chroma, Y Cb Cr order.
        root.add_tag(ExifTag::YCbCrPositioning, 1u16);
        ex.add_tag_undefined(ExifTag::ComponentsConfiguration, vec![1, 2, 3, 0]);
        ex.add_tag_undefined(ExifTag::ExifVersion, b"0232".to_vec());
        ex.add_tag(ExifTag::ExifImageWidth, w);
        ex.add_tag(ExifTag::ExifImageHeight, h);
        ex.add_tag(ExifTag::ColorSpace, 1u16);
    }
    if !ex.is_empty() {
        let offset = ex.build(&mut tiff)?;
        root.add_tag(TiffCommonTag::ExifIFDPointer, offset);
    }
    tiff.build(root)?;
    Ok(buf.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposure_reads_like_a_camera() {
        let e = Exif {
            exposure_time: Some(Rational::new(1, 250)),
            fnumber: Some(Rational::new(28, 10)),
            iso_speed_ratings: Some(400),
            exposure_bias: Some(SRational::new(3, 10)),
            ..Default::default()
        };
        assert_eq!(exposure_line(&e), "1/250 s · f/2.8 · ISO 400 · +0.3 EV");
        let long =
            Exif { exposure_time: Some(Rational::new(2, 1)), fnumber: Some(Rational::new(8, 1)), ..Default::default() };
        assert_eq!(exposure_line(&long), "2 s · f/8");
        let half = Exif { exposure_time: Some(Rational::new(8, 10)), ..Default::default() };
        assert_eq!(exposure_line(&half), "0.8 s");
        assert_eq!(exposure_line(&Exif::default()), "");
        let manual = Exif {
            exposure_time: Some(Rational::new(1, 30)),
            fnumber: Some(Rational::new(0, 1)),
            ..Default::default()
        };
        let src = RawMetadata {
            make: "Panasonic".into(),
            model: "DC-S9".into(),
            exif: Exif {
                focal_length: Some(Rational::new(58, 1)),
                date_time_original: Some("2026:06:07 18:02:11".into()),
                ..e
            },
            ..Default::default()
        };
        assert_eq!(
            Shot::of(&src).line(),
            "1/250 s · f/2.8 · ISO 400 · +0.3 EV · 58 mm · 2026-06-07 18:02 · Panasonic DC-S9"
        );
        assert_eq!(Shot::default().line(), "");
        assert_eq!(exposure_line(&manual), "1/30 s");
    }

    pub(super) fn fixture() -> RawMetadata {
        let gps = rawler::exif::ExifGPS {
            gps_latitude_ref: Some("N".into()),
            gps_latitude: Some([Rational::new(45, 1), Rational::new(27, 1), Rational::new(0, 1)]),
            ..Default::default()
        };
        let exif = Exif {
            date_time_original: Some("2023:07:14 18:02:11".into()),
            iso_speed_ratings: Some(400),
            serial_number: Some("1234".into()),
            orientation: Some(6),
            gps: Some(gps),
            ..Default::default()
        };
        RawMetadata { exif, make: "Fujifilm".into(), model: "X-T5".into(), ..Default::default() }
    }

    #[test]
    fn defaults_fill_only_empty_fields() {
        let m = Meta { creator: "Ada".into(), ..Default::default() };
        let d = Meta {
            creator: "Bob".into(),
            copyright: "© {year} {creator}".into(),
            email: "b@x.it".into(),
            ..Default::default()
        };
        let out = with_defaults(&m, &d, Some(2024));
        assert_eq!((out.creator.as_str(), out.copyright.as_str(), out.email.as_str()), ("Ada", "© 2024 Ada", "b@x.it"));
    }

    /// A template naming `{creator}` with no creator anywhere stamps nothing; one without stays.
    #[test]
    fn copyright_without_creator() {
        let d = Meta { copyright: "© {year} {creator}".into(), ..Default::default() };
        assert_eq!(with_defaults(&Meta::default(), &d, Some(2024)).copyright, "");
        let studio = Meta { copyright: "© {year} Studio X".into(), ..Default::default() };
        assert_eq!(with_defaults(&Meta::default(), &studio, Some(2024)).copyright, "© 2024 Studio X");
    }

    /// Characters XML 1.0 forbids would make readers drop the whole packet.
    #[test]
    fn xmp_drops_control_characters() {
        let x = xmp(&Meta { caption: "a\u{b}b\u{1f}c\td".into(), ..Default::default() }).unwrap();
        assert!(x.contains("abc\td") && !x.contains('\u{b}') && !x.contains('\u{1f}'), "{x}");
    }

    #[test]
    fn xmp_escapes_markup() {
        let x = xmp(&Meta { title: r#"a<b & "c""#.into(), ..Default::default() }).unwrap();
        assert!(x.contains("a&lt;b &amp; &quot;c&quot;"), "{x}");
        assert!(!x.contains("a<b"));
    }

    #[test]
    fn utf8_survives_in_xmp() {
        let x = xmp(&Meta {
            creator: "Nicolò ©".into(),
            keywords: vec!["mare".into(), "luce".into()],
            ..Default::default()
        })
        .unwrap();
        assert!(x.contains("Nicolò ©") && x.contains("<rdf:li>mare</rdf:li>") && x.contains("RawVibes"), "{x}");
    }

    #[test]
    fn empty_meta_has_no_xmp() {
        assert_eq!(xmp(&Meta::default()), None);
    }

    #[test]
    fn capture_year_parses() {
        assert_eq!(capture_year(&fixture()), Some(2023));
        let mut no_date = fixture();
        no_date.exif.date_time_original = None;
        assert_eq!(capture_year(&no_date), None);
    }

    #[test]
    fn unreadable_file_has_no_metadata() {
        assert!(read(Path::new("/nonexistent/P1.RW2")).is_none());
        assert!(read_tiff_exif(b"not a tiff").is_none());
    }

    /// A JPEG's location is read, and one cut anywhere is an answer, not a hang.
    #[test]
    fn jpeg_metadata_is_read_whole_or_cut() {
        let t = tags(Some(&fixture()), &Meta { title: "Alba".into(), ..Default::default() }, Policy::All, (10, 10));
        let segment = |id: &[u8], body: &[u8]| {
            [&[0xff, 0xe1][..], &((2 + id.len() + body.len()) as u16).to_be_bytes(), id, body].concat()
        };
        let xmp = segment(b"http://ns.adobe.com/xap/1.0/\0", t.xmp.unwrap().as_bytes());
        let jpeg = [&[0xff, 0xd8][..], &segment(b"Exif\0\0", &t.exif), &xmp].concat();
        let path = std::env::temp_dir().join(format!("rawvibes-cut-{}.jpg", std::process::id()));
        let read_cut = |len: usize| {
            std::fs::write(&path, &jpeg[..len]).unwrap();
            read(&path)
        };
        let src = read_cut(jpeg.len()).expect("EXIF");
        assert!(src.exif.gps.is_some_and(|g| g.gps_latitude.is_some()));
        assert!(read_cut(jpeg.len() - xmp.len() / 2).is_some(), "cut in its XMP");
        assert!([2, 5, 12, 40].into_iter().all(|len| read_cut(len).is_none()), "cut in its EXIF");
        std::fs::remove_file(&path).unwrap();
    }

    fn written(policy: Policy) -> (Tags, Option<(Exif, String, String)>) {
        let m = Meta { creator: "Ada".into(), copyright: "© Ada".into(), title: "Alba".into(), ..Default::default() };
        let t = tags(Some(&fixture()), &m, policy, (6000, 4000));
        let back = read_tiff_exif(&t.exif);
        (t, back)
    }

    #[test]
    fn all_round_trips() {
        let (_, back) = written(Policy::All);
        let (exif, make, model) = back.expect("readable EXIF");
        assert_eq!((make.as_str(), model.as_str()), ("Fujifilm", "X-T5"));
        assert_eq!((exif.iso_speed_ratings, exif.orientation), (Some(400), Some(1)));
        assert_eq!(exif.artist.as_deref(), Some("Ada"));
        assert!(exif.gps.is_some_and(|g| g.gps_latitude.is_some()));
        assert_eq!(exif.serial_number.as_deref(), Some("1234"));
    }

    #[test]
    fn essential_drops_gps() {
        let (t, back) = written(Policy::Essential);
        let (exif, make, _) = back.expect("readable EXIF");
        assert!(exif.gps.is_none() && exif.serial_number.is_none());
        assert_eq!((make.as_str(), exif.iso_speed_ratings), ("Fujifilm", Some(400)));
        assert!(t.xmp.unwrap().contains("Alba"));
    }

    #[test]
    fn copyright_keeps_only_rights() {
        let (t, back) = written(Policy::Copyright);
        let (exif, make, _) = back.expect("readable EXIF");
        assert_eq!((exif.artist.as_deref(), exif.copyright.as_deref()), (Some("Ada"), Some("© Ada")));
        assert!(make.is_empty() && exif.iso_speed_ratings.is_none() && exif.gps.is_none());
        let x = t.xmp.unwrap();
        assert!(x.contains("Ada") && !x.contains("Alba"));
    }

    #[test]
    fn none_policy_writes_no_exif() {
        let (t, _) = written(Policy::None);
        assert_eq!(t, Tags::default());
    }

    /// What exiftool's validation requires of a JPEG's EXIF.
    #[test]
    fn exif_has_the_required_tags() {
        let t = tags(None, &Meta::default(), Policy::Essential, (10, 10));
        let reader =
            GenericTiffReader::new(&mut Cursor::new(&t.exif), 0, 0, Some(0), &[TiffCommonTag::ExifIFDPointer.into()])
                .unwrap();
        let root = &reader.file().chain[0];
        assert!(root.get_entry(ExifTag::YCbCrPositioning).is_some());
        let ex = root.get_sub_ifd(TiffCommonTag::ExifIFDPointer).unwrap();
        assert!(ex.get_entry(ExifTag::ComponentsConfiguration).is_some());
    }

    #[test]
    fn tags_without_source() {
        let t = tags(None, &Meta { creator: "Ada".into(), ..Default::default() }, Policy::Essential, (10, 10));
        let (exif, make, _) = read_tiff_exif(&t.exif).expect("readable EXIF");
        assert_eq!((exif.artist.as_deref(), make.as_str()), (Some("Ada"), ""));
    }

    #[test]
    fn policy_tags_round_trip() {
        for p in Policy::ALL {
            assert_eq!(Policy::from_tag(p.tag()), Some(p));
        }
        assert_eq!(Policy::from_tag("bogus"), None);
    }
}
