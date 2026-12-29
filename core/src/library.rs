//! The photos of a folder, to pick the ones to edit: what is in it, filter and order, selection, thumbnails.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::UNIX_EPOCH;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use rawler::rawsource::RawSource;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::develop::Develop;
use crate::meta::{self, RawMetadata, Shot};
use crate::photo::{Decoded, Photo, box_downscale, is_photo, is_raw};
use crate::profiles::Profile;
use crate::sidecar;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    All,
    Raw,
    /// JPEG and every other format that is not RAW; once JPEG alone, as settings still say.
    #[serde(alias = "Jpeg")]
    Other,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::All, Kind::Raw, Kind::Other];

    fn shows(self, e: &Entry) -> bool {
        match self {
            Kind::All => true,
            Kind::Raw => e.raw(),
            Kind::Other => !e.raw(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Name,
    Taken,
    Modified,
    Rating,
    Type,
    Size,
}

impl Sort {
    pub const ALL: [Sort; 6] = [Sort::Name, Sort::Taken, Sort::Modified, Sort::Rating, Sort::Type, Sort::Size];
}

/// Which photos of the folder show, and in what order: kept from one start to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    pub kind: Kind,
    pub sort: Sort,
    pub descending: bool,
}

impl Order {
    pub fn from_json(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_json(self) -> String {
        serde_json::to_string(&self).expect("plain enums")
    }

    fn compare(&self, a: &Entry, b: &Entry) -> Ordering {
        let by = match self.sort {
            Sort::Name => a.sort_name().cmp(&b.sort_name()),
            Sort::Taken => a.when().cmp(&b.when()),
            Sort::Modified => a.modified.cmp(&b.modified),
            Sort::Rating => a.rating.cmp(&b.rating),
            Sort::Type => a.ext().cmp(&b.ext()),
            Sort::Size => a.size.cmp(&b.size),
        };
        let by = if self.descending { by.reverse() } else { by };
        by.then_with(|| a.sort_name().cmp(&b.sort_name()))
    }
}

/// A photo of the folder.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Of this file as it is now: changes when it does.
    pub id: String,
    pub path: PathBuf,
    /// Seconds since 1970, and bytes.
    pub modified: u64,
    pub size: u64,
    /// Seconds since 1970 by the camera's clock, once read.
    taken: Option<u64>,
    /// Stars, from its sidecar.
    pub rating: u8,
}

impl Entry {
    pub fn name(&self) -> String {
        name(&self.path)
    }

    pub fn raw(&self) -> bool {
        is_raw(&self.path)
    }

    /// What its tile says it is: "RAW", or the format.
    pub fn format(&self) -> String {
        match self.ext().as_str() {
            _ if self.raw() => "RAW".into(),
            "jpg" => "JPEG".into(),
            "tif" => "TIFF".into(),
            e => e.to_uppercase(),
        }
    }

    fn sort_name(&self) -> (String, PathBuf) {
        (self.name().to_lowercase(), self.path.clone())
    }

    fn ext(&self) -> String {
        self.path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
    }

    fn when(&self) -> u64 {
        self.taken.unwrap_or(self.modified)
    }
}

/// A file's or folder's name (a root's is its path).
pub fn name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// What a folder holds.
#[derive(Debug)]
pub struct Listing {
    dir: PathBuf,
    found: Result<(Vec<PathBuf>, Vec<Entry>), String>,
}

/// A folder to read, off the main thread.
#[derive(Debug)]
pub struct Task {
    dir: PathBuf,
    dates: bool,
    /// When its photos were taken, by id, where that was read before.
    known: HashMap<String, u64>,
}

impl Task {
    /// Hands over what the folder holds; once more with the dates the photos were taken, if the order needs them.
    pub fn run(self, done: impl Fn(Listing)) {
        let mut found = list(&self.dir);
        if let Ok((_, photos)) = &mut found {
            photos.iter_mut().for_each(|e| e.taken = self.known.get(&e.id).copied());
        }
        let mut dated = found.clone();
        done(Listing { dir: self.dir.clone(), found });
        if let (true, Ok((_, photos))) = (self.dates, &mut dated) {
            photos.iter_mut().filter(|e| e.taken.is_none()).for_each(|e| e.taken = taken(&e.path));
            done(Listing { dir: self.dir, found: dated });
        }
    }
}

fn list(dir: &Path) -> Result<(Vec<PathBuf>, Vec<Entry>), String> {
    let (mut folders, mut photos, mut sidecars) = (Vec::new(), Vec::new(), HashSet::new());
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        // One that cannot be read (a broken link, no permission) is no reason to hide the others.
        let Ok(path) = e.map(|e| e.path()) else { continue };
        let file = name(&path);
        if file.starts_with('.') {
            continue;
        }
        if file.ends_with(".rawvibes.json") {
            sidecars.insert(path);
            continue;
        }
        let Ok(m) = path.metadata() else { continue };
        if m.is_dir() {
            folders.push(path);
        } else if is_photo(&path) {
            let since = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            let modified = since.map_or(0, |d| d.as_secs());
            photos.push(Entry {
                id: id(&path, modified, m.len()),
                path,
                modified,
                size: m.len(),
                taken: None,
                rating: 0,
            });
        }
    }
    folders.sort_by_key(|f| name(f).to_lowercase());
    for e in &mut photos {
        let file = sidecar::path_for(&e.path);
        if sidecars.contains(&file) {
            e.rating = rating(&file);
        }
    }
    Ok((folders, photos))
}

/// The stars in a sidecar, without reading the rest of it.
fn rating(sidecar: &Path) -> u8 {
    #[derive(Deserialize)]
    struct Stars {
        #[serde(default)]
        rating: u8,
    }
    let text = std::fs::read_to_string(sidecar).unwrap_or_default();
    serde_json::from_str::<Stars>(&text).map_or(0, |s| s.rating.min(5))
}

fn id(path: &Path, modified: u64, size: u64) -> String {
    let hash = Sha256::new()
        .chain_update(path.as_os_str().as_encoded_bytes())
        .chain_update(modified.to_le_bytes())
        .chain_update(size.to_le_bytes())
        .finalize();
    hash[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// When a photo was taken. EXIF is near the start of a file and dates in it are all written alike: the
/// earliest one there, for every format alike and without reading megabytes of each photo of a slow disk.
fn taken(path: &Path) -> Option<u64> {
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(256 << 10).read_to_end(&mut head).ok()?;
    head.windows(19).filter(|w| w[4] == b':' && w[10] == b' ').filter_map(date).min()
}

/// "2025:08:31 21:04:59" as seconds since 1970.
fn date(text: &[u8]) -> Option<u64> {
    let shape = b"dddd:dd:dd dd:dd:dd";
    let fits = text.iter().zip(shape).all(|(c, s)| if *s == b'd' { c.is_ascii_digit() } else { c == s });
    if !fits {
        return None;
    }
    let n = |at: std::ops::Range<usize>| text[at].iter().fold(0, |n, c| n * 10 + (c - b'0') as u64);
    let (y, m, d) = (n(0..4), n(5..7), n(8..10));
    if !(1970..2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from the civil calendar, its years starting in March.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1;
    Some((days.checked_sub(719_468)?) * 86_400 + n(11..13) * 3600 + n(14..16) * 60 + n(17..19))
}

/// What the pages ask of the library; photos by their place among those shown.
#[derive(Clone, Debug, Deserialize)]
pub enum Act {
    Open(PathBuf),
    Up,
    Reload,
    Kind(Kind),
    Sort(Sort),
    Descending(bool),
    /// Picks a photo, or no longer does.
    Toggle(usize),
    /// The same for the one shown large.
    ToggleShown,
    /// Picks all from the one last picked to this.
    Range(usize),
    /// Picks those a rectangle is dragged over, besides what was picked before; `None` once let go.
    Band(Option<Vec<usize>>),
    /// The pointer rests on a photo: it may be shown large next.
    Hover(usize),
    All,
    Clear,
    /// Shows a photo large, or the grid again.
    Preview(Option<usize>),
    /// The photos after, or before, the one shown large.
    Step(isize),
}

#[derive(Default)]
pub struct Library {
    pub dir: Option<PathBuf>,
    pub folders: Vec<PathBuf>,
    pub order: Order,
    /// The photos picked, of this folder and others, as picked.
    pub selected: Vec<PathBuf>,
    /// The photo shown large.
    pub preview: Option<usize>,
    /// The folder is being read, or could not be.
    pub loading: bool,
    pub error: Option<String>,
    /// A photo the grid is to bring in sight.
    pub reveal: Option<PathBuf>,
    photos: Vec<Entry>,
    shown: Vec<usize>,
    anchor: usize,
    /// Those picked before the rectangle being dragged.
    before: Option<Vec<PathBuf>>,
    hovered: Option<usize>,
    /// How the photos seen large were shot, by id.
    shots: HashMap<String, String>,
}

impl Library {
    pub fn new(order: Order) -> Self {
        Self { order, ..Default::default() }
    }

    /// Does `act`; a folder to read comes back as a [`Task`].
    #[must_use]
    pub fn act(&mut self, act: Act) -> Option<Task> {
        match act {
            Act::Open(dir) => return self.open(dir),
            Act::Up => {
                let up = self.dir.as_ref()?.parent()?.to_owned();
                return self.open(up);
            }
            Act::Reload => return self.read(),
            Act::Kind(k) => self.order.kind = k,
            Act::Sort(s) => {
                self.order.sort = s;
                self.arrange();
                return (s == Sort::Taken).then(|| self.read()).flatten();
            }
            Act::Descending(d) => self.order.descending = d,
            Act::Toggle(i) => {
                let path = self.photo(i)?.path.clone();
                self.anchor = i;
                match self.selected.iter().position(|p| *p == path) {
                    Some(at) => drop(self.selected.remove(at)),
                    None => self.selected.push(path),
                }
                return None;
            }
            Act::ToggleShown => return self.act(Act::Toggle(self.preview?)),
            Act::Range(i) => {
                let (from, to) = (self.anchor.min(i), self.anchor.max(i));
                self.select(from..=to);
                return None;
            }
            Act::Band(None) => {
                self.before = None;
                return None;
            }
            Act::Band(Some(over)) => {
                self.selected = self.before.get_or_insert_with(|| self.selected.clone()).clone();
                self.select(over);
                return None;
            }
            Act::Hover(i) => {
                self.hovered = Some(i);
                return None;
            }
            Act::All => {
                self.select(0..self.len());
                return None;
            }
            Act::Clear => {
                self.selected.clear();
                return None;
            }
            Act::Preview(i) => {
                if i.is_none() {
                    self.reveal = self.preview.and_then(|i| self.photo(i)).map(|e| e.path.clone());
                }
                self.preview = i.filter(|&i| i < self.len());
                return None;
            }
            Act::Step(n) => {
                let last = self.len().checked_sub(1)?;
                self.preview = self.preview.map(|i| i.saturating_add_signed(n).min(last));
                return None;
            }
        }
        self.arrange();
        None
    }

    fn open(&mut self, dir: PathBuf) -> Option<Task> {
        // Absolute, for the folders above it to be had.
        self.dir = Some(std::path::absolute(&dir).unwrap_or(dir));
        (self.folders, self.photos, self.preview, self.anchor) = Default::default();
        self.arrange();
        self.read()
    }

    fn read(&mut self) -> Option<Task> {
        let dir = self.dir.clone()?;
        (self.loading, self.error) = (true, None);
        let known = self.photos.iter().filter_map(|e| Some((e.id.clone(), e.taken?))).collect();
        Some(Task { dir, dates: self.order.sort == Sort::Taken, known })
    }

    /// The folder was read.
    pub fn listed(&mut self, l: Listing) {
        if self.dir.as_ref() != Some(&l.dir) {
            return;
        }
        self.loading = false;
        match l.found {
            Ok((folders, photos)) => {
                (self.folders, self.photos) = (folders, photos);
                // Those picked here and gone since.
                let there: HashSet<&PathBuf> = self.photos.iter().map(|e| &e.path).collect();
                self.selected.retain(|p| p.parent() != Some(&l.dir) || there.contains(p));
            }
            Err(e) => self.error = Some(e),
        }
        self.arrange();
    }

    fn arrange(&mut self) {
        let at = self.preview.and_then(|i| Some(self.photo(i)?.path.clone()));
        let mut shown: Vec<usize> =
            (0..self.photos.len()).filter(|&i| self.order.kind.shows(&self.photos[i])).collect();
        shown.sort_by(|&a, &b| self.order.compare(&self.photos[a], &self.photos[b]));
        self.shown = shown;
        self.hovered = None;
        self.preview = at.and_then(|p| self.shown().position(|e| e.path == p));
        self.anchor = self.anchor.min(self.len().saturating_sub(1));
    }

    fn select(&mut self, photos: impl IntoIterator<Item = usize>) {
        let have: HashSet<&PathBuf> = self.selected.iter().collect();
        let photos = photos.into_iter().filter_map(|i| self.photo(i));
        let more: Vec<PathBuf> = photos.map(|e| &e.path).filter(|p| !have.contains(p)).cloned().collect();
        self.selected.extend(more);
    }

    /// The photos the filter lets through, in order.
    pub fn shown(&self) -> impl Iterator<Item = &Entry> {
        self.shown.iter().map(|&i| &self.photos[i])
    }

    pub fn len(&self) -> usize {
        self.shown.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    pub fn photo(&self, i: usize) -> Option<&Entry> {
        Some(&self.photos[*self.shown.get(i)?])
    }

    /// Photo `i` has this many stars now; it keeps its place even in their order, until the next change of it.
    pub fn rated(&mut self, i: usize, rating: u8) {
        if let Some(&at) = self.shown.get(i) {
            self.photos[at].rating = rating;
        }
    }

    /// A thumbnail arrived: a large one says how its photo was shot.
    pub fn seen(&mut self, ask: &Ask, thumb: &Thumb) {
        if ask.big {
            self.shots.insert(ask.id.clone(), thumb.shot.clone());
        }
    }

    /// How a photo was shot, once seen large.
    pub fn shot(&self, e: &Entry) -> &str {
        self.shots.get(&e.id).map_or("", String::as_str)
    }

    /// Where the photo to bring in sight is, once it is there.
    pub fn reveal(&mut self) -> Option<usize> {
        let i = self.shown().position(|e| Some(&e.path) == self.reveal.as_ref())?;
        self.reveal = None;
        Some(i)
    }

    /// For each photo shown, whether it is picked.
    pub fn picked(&self) -> Vec<bool> {
        let set: HashSet<&PathBuf> = self.selected.iter().collect();
        self.shown().map(|e| set.contains(&e.path)).collect()
    }

    /// The photos to edit: those picked, this folder's in its order; with none, the one shown large.
    pub fn chosen(&self) -> Vec<PathBuf> {
        if self.selected.is_empty() {
            return self.preview.and_then(|i| self.photo(i)).map(|e| e.path.clone()).into_iter().collect();
        }
        let set: HashSet<&PathBuf> = self.selected.iter().collect();
        let here: Vec<&PathBuf> = self.shown().map(|e| &e.path).filter(|p| set.contains(p)).collect();
        let in_order: HashSet<&PathBuf> = here.iter().copied().collect();
        let others = self.selected.iter().filter(|p| !in_order.contains(p));
        others.chain(here).cloned().collect()
    }

    /// The folders down to this one, the topmost first.
    pub fn crumbs(&self) -> Vec<PathBuf> {
        let mut up: Vec<PathBuf> = self.dir.iter().flat_map(|d| d.ancestors()).map(Path::to_owned).collect();
        up.reverse();
        up
    }

    /// The thumbnails the page needs: of the photos `from..to`, or the one shown large and those next to it.
    pub fn needs(&self, from: usize, to: usize) -> Vec<Ask> {
        let ask = |i: usize, big| self.photo(i).map(|e| Ask { id: e.id.clone(), path: e.path.clone(), big });
        match self.preview {
            Some(i) => [(i, false), (i, true), (i + 1, true), (i.wrapping_sub(1), true)]
                .into_iter()
                .filter_map(|(i, big)| ask(i, big))
                .collect(),
            None => {
                // Then the next page or two, for scrolling to find them there.
                let ahead = to.saturating_sub(from).min(60);
                let grid = (from..(to + 2 * ahead).min(self.len())).filter_map(|i| ask(i, false));
                self.hovered.and_then(|i| ask(i, true)).into_iter().chain(grid).collect()
            }
        }
    }
}

// ------------------------------------------------------------ thumbnails

/// Longest side of a grid's thumbnail, and of a photo shown large.
const SMALL: u32 = 480;
const LARGE: u32 = 2048;
/// How many of each are kept in memory.
const KEEP: usize = 240;
const KEEP_LARGE: usize = 5;
/// Bytes of thumbnails kept on disk.
const DISK: u64 = 1 << 30;
/// Most RAWs have their preview in the first of these bytes of their start, or the next: a slow disk reads a few
/// times as many photos a second as it would whole.
const HEADS: [u64; 2] = [1 << 20, 4 << 20];

#[derive(Debug)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// How the photo was shot ([`Shot::line`]), with a large one.
    pub shot: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub id: String,
    pub path: PathBuf,
    pub big: bool,
}

#[derive(Default)]
struct Queue {
    wanted: VecDeque<Ask>,
    busy: Vec<Ask>,
    over: bool,
}

/// Reads thumbnails on threads of its own: only those wanted last, the first of them first.
pub struct Thumbs {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    /// What the page holds, the longest unseen first.
    kept: Vec<(String, bool)>,
}

impl Thumbs {
    /// `done` hears each, from its threads: `None` for a photo with none.
    pub fn new(done: impl Fn(Ask, Option<Thumb>) + Send + Sync + 'static) -> Self {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let done = Arc::new(done);
        // Not all the cores: the window stays responsive.
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 8);
        for _ in 0..threads {
            let (queue, done) = (queue.clone(), done.clone());
            std::thread::spawn(move || {
                while let Some(ask) = next(&queue) {
                    let thumb = thumb(&ask.path, &ask.id, ask.big).ok();
                    lock(&queue.0).busy.retain(|b| *b != ask);
                    done(ask, thumb);
                }
            });
        }
        std::thread::spawn(sweep);
        Self { queue, kept: Vec::new() }
    }

    /// What is in sight: nothing else is read any more.
    pub fn want(&mut self, asks: Vec<Ask>) {
        let mut missing = VecDeque::new();
        for a in asks {
            match self.kept.iter().position(|k| k.0 == a.id && k.1 == a.big) {
                Some(i) => {
                    let k = self.kept.remove(i);
                    self.kept.push(k);
                }
                None => missing.push_back(a),
            }
        }
        lock(&self.queue.0).wanted = missing;
        self.queue.1.notify_all();
    }

    /// The page holds `ask`'s now; the one it has to let go of.
    #[must_use]
    pub fn keep(&mut self, ask: &Ask) -> Option<(String, bool)> {
        self.kept.retain(|k| !(k.0 == ask.id && k.1 == ask.big));
        self.kept.push((ask.id.clone(), ask.big));
        let most = if ask.big { KEEP_LARGE } else { KEEP };
        if self.kept.iter().filter(|k| k.1 == ask.big).count() <= most {
            return None;
        }
        let i = self.kept.iter().position(|k| k.1 == ask.big)?;
        Some(self.kept.remove(i))
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        lock(&self.queue.0).over = true;
        self.queue.1.notify_all();
    }
}

fn lock(m: &Mutex<Queue>) -> MutexGuard<'_, Queue> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn next(queue: &(Mutex<Queue>, Condvar)) -> Option<Ask> {
    let mut q = lock(&queue.0);
    loop {
        if q.over {
            return None;
        }
        while let Some(a) = q.wanted.pop_front() {
            if !q.busy.contains(&a) {
                q.busy.push(a.clone());
                return Some(a);
            }
        }
        q = queue.1.wait(q).unwrap_or_else(|e| e.into_inner());
    }
}

fn cache() -> Option<PathBuf> {
    Some(crate::segment::data_dir("XDG_CACHE_HOME", ".cache")?.join("thumbs"))
}

/// The photo fitted to a thumbnail, upright.
fn thumb(path: &Path, id: &str, big: bool) -> Result<Thumb, String> {
    let file = cache().filter(|_| !big).map(|c| c.join(format!("{id}.jpg")));
    if let Some(img) = file.as_ref().and_then(|f| image::open(f).ok()) {
        return Ok(rgba(img));
    }
    let max = if big { LARGE } else { SMALL };
    let (img, meta) = picture(path)?;
    let img = DynamicImage::ImageRgb8(shrunk(img.into_rgb8(), max));
    if let Some(f) = file {
        // A thumbnail not kept is only read again.
        let _ = keep(&img, &f);
    }
    // A JPEG's is another read of the file: only for the one that shows it.
    let meta = if big { meta.or_else(|| meta::read(path)) } else { None };
    Ok(Thumb { shot: meta.map(|m| Shot::of(&m).line()).unwrap_or_default(), ..rgba(img) })
}

/// `img` fitting `max`, at once: `image`'s own takes as long as decoding the JPEG.
fn shrunk(img: RgbImage, max: u32) -> RgbImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max {
        return img;
    }
    let px: &[[u8; 3]] = bytemuck::cast_slice(img.as_raw());
    bytes(&box_downscale(px, w, h, max, |p| [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, 1.0]))
}

fn bytes(p: &Photo) -> RgbImage {
    let px = p.pixels.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
    RgbImage::from_raw(p.width, p.height, px.collect()).expect("three bytes a pixel")
}

fn rgba(img: DynamicImage) -> Thumb {
    let img = img.into_rgba8();
    Thumb { width: img.width(), height: img.height(), rgba: img.into_raw(), shot: String::new() }
}

fn keep(img: &DynamicImage, file: &Path) -> Result<(), String> {
    std::fs::create_dir_all(file.parent().expect("in the cache")).map_err(|e| e.to_string())?;
    let mut jpeg = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85);
    img.write_with_encoder(encoder).map_err(|e| e.to_string())?;
    // Whole or not at all: the app may be closed meanwhile.
    crate::write_whole(file, &jpeg, false)
}

/// The photo as its camera shows it, with a RAW's metadata.
fn picture(path: &Path) -> Result<(DynamicImage, Option<RawMetadata>), String> {
    if !is_raw(path) {
        let reader = ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?;
        let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
        let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
        img.apply_orientation(turn);
        return Ok((img, None));
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let head = |n: u64| {
        let mut head = Vec::new();
        (&file).rewind().ok()?;
        (&file).take(n).read_to_end(&mut head).ok()?;
        preview(&RawSource::new_from_shared_vec(Arc::new(head)).with_path(path))
    };
    if let Some(img) = HEADS.into_iter().find_map(head).or_else(|| preview(&RawSource::new(path).ok()?)) {
        return Ok(img);
    }
    // No JPEG in it: developed.
    let photo = Decoded::load_max(path, Some(SMALL))?.encode(Profile::Standard, &Develop::default());
    Ok((DynamicImage::ImageRgb8(bytes(&photo)), None))
}

/// The JPEG in a RAW, upright, and its metadata; `None` also when `src` ends before it.
fn preview(src: &RawSource) -> Option<(DynamicImage, Option<RawMetadata>)> {
    // rawler may index past the end of half a file.
    let read = || {
        let params = Default::default();
        let decoder = rawler::get_decoder(src).ok()?;
        let img = decoder.preview_image(src, &params).ok()??;
        Some((img, decoder.raw_metadata(src, &params).ok()))
    };
    let (mut img, meta) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok()??;
    let turn = meta.as_ref().and_then(|m| m.exif.orientation).unwrap_or(1);
    img.apply_orientation(Orientation::from_exif(turn as u8).unwrap_or(Orientation::NoTransforms));
    Some((img, meta))
}

/// Deletes the oldest thumbnails of a cache grown too large.
fn sweep() {
    let files = cache().and_then(|c| std::fs::read_dir(c).ok()).into_iter().flatten().flatten();
    let mut files: Vec<_> = files
        .filter_map(|f| f.metadata().ok().map(|m| (m.modified().unwrap_or(UNIX_EPOCH), m.len(), f.path())))
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= DISK {
            break;
        }
        total -= size;
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, modified: u64, size: u64, rating: u8) -> Entry {
        Entry { id: name.into(), path: PathBuf::from("/p").join(name), modified, size, taken: None, rating }
    }

    fn library() -> Library {
        let mut l = Library::default();
        assert!(l.act(Act::Open("/p".into())).is_some() && l.loading);
        let photos = vec![
            entry("b.RW2", 3, 30, 5),
            entry("a.jpg", 2, 20, 0),
            entry("c.jpeg", 1, 10, 5),
            entry("D.png", 4, 5, 1),
        ];
        l.listed(Listing { dir: "/p".into(), found: Ok((vec![], photos)) });
        l
    }

    fn names(l: &Library) -> String {
        l.shown().map(|e| e.name()[..1].to_string()).collect()
    }

    #[test]
    fn filters_and_orders() {
        let mut l = library();
        assert_eq!(names(&l), "abcD");
        for (act, want) in [
            (Act::Descending(true), "Dcba"),
            (Act::Sort(Sort::Rating), "bcDa"),
            (Act::Descending(false), "aDbc"),
            (Act::Sort(Sort::Modified), "cabD"),
            (Act::Sort(Sort::Size), "Dcab"),
            (Act::Sort(Sort::Type), "caDb"),
            (Act::Kind(Kind::Other), "caD"),
            (Act::Kind(Kind::Raw), "b"),
        ] {
            let _ = l.act(act.clone());
            assert_eq!(names(&l), want, "{act:?}");
        }
        assert_eq!(Order::from_json(&l.order.to_json()), l.order);
        assert_eq!(Order::from_json("rubbish"), Order::default());
        assert_eq!(Order::from_json(r#"{"kind":"Jpeg"}"#).kind, Kind::Other, "settings of before");
        let formats: Vec<String> = library().photos.iter().map(Entry::format).collect();
        assert_eq!(formats, ["RAW", "JPEG", "JPEG", "PNG"]);
    }

    #[test]
    fn picks_photos() {
        let mut l = library();
        let act = |l: &mut Library, a| assert!(l.act(a).is_none());
        act(&mut l, Act::Toggle(3));
        act(&mut l, Act::Range(1));
        assert_eq!(l.picked(), [false, true, true, true]);
        // In the folder's order, after those of other folders.
        l.selected.insert(0, "/q/z.jpg".into());
        assert_eq!(l.chosen(), ["/q/z.jpg", "/p/b.RW2", "/p/c.jpeg", "/p/D.png"].map(PathBuf::from));
        act(&mut l, Act::Toggle(1));
        assert_eq!(l.picked(), [false, false, true, true]);
        // One deleted since is no longer picked; other folders' stay.
        l.listed(Listing { dir: "/p".into(), found: Ok((vec![], vec![entry("c.jpeg", 1, 10, 5)])) });
        assert_eq!(l.chosen(), ["/q/z.jpg", "/p/c.jpeg"].map(PathBuf::from));
        act(&mut l, Act::Clear);
        assert!(l.chosen().is_empty());
        act(&mut l, Act::Preview(Some(0)));
        assert_eq!(l.chosen(), [PathBuf::from("/p/c.jpeg")]);
    }

    #[test]
    fn preview_follows_its_photo() {
        let mut l = library();
        let act = |l: &mut Library, a| assert!(l.act(a).is_none());
        act(&mut l, Act::Preview(Some(1)));
        act(&mut l, Act::Descending(true));
        assert_eq!(l.photo(l.preview.unwrap()).unwrap().name(), "b.RW2");
        act(&mut l, Act::Step(9));
        assert_eq!(l.preview, Some(3));
        act(&mut l, Act::Step(-9));
        assert_eq!(l.preview, Some(0));
        assert_eq!(
            l.needs(0, 0).iter().map(|a| (a.id.as_str(), a.big)).collect::<Vec<_>>(),
            [("D.png", false), ("D.png", true), ("c.jpeg", true)]
        );
        // Filtered out: back to the grid.
        act(&mut l, Act::Kind(Kind::Raw));
        assert_eq!(l.preview, None);
        // Of a folder left since.
        l.listed(Listing { dir: "/other".into(), found: Ok((vec![], vec![])) });
        assert_eq!(names(&l), "b");
    }

    #[test]
    fn dates() {
        assert_eq!(date(b"1970:01:01 00:00:00"), Some(0));
        assert_eq!(date(b"2024:02:29 12:34:56"), Some(1_709_210_096));
        assert_eq!(date(b"0000:00:00 00:00:00"), None);
        assert_eq!(date(b"2024-02-29 12:34:56"), None);
    }

    #[test]
    fn a_rectangle_adds_to_what_was_picked() {
        let photos = ["a.jpg", "b.jpg", "c.jpg", "d.jpg"].map(|n| entry(n, 0, 0, 0)).to_vec();
        let mut l = Library { photos, ..Default::default() };
        l.arrange();
        for (act, want) in [
            (Act::Toggle(3), vec!["d.jpg"]),
            (Act::Band(Some(vec![0, 1])), vec!["d.jpg", "a.jpg", "b.jpg"]),
            // Smaller again: what it left is no longer picked, what was before still is.
            (Act::Band(Some(vec![0])), vec!["d.jpg", "a.jpg"]),
            (Act::Band(None), vec!["d.jpg", "a.jpg"]),
            (Act::Band(Some(vec![2])), vec!["d.jpg", "a.jpg", "c.jpg"]),
        ] {
            assert!(l.act(act).is_none());
            assert_eq!(l.selected.iter().map(|p| name(p)).collect::<Vec<_>>(), want);
        }
    }

    #[test]
    fn reads_a_folder() {
        let dir = std::env::temp_dir().join(format!("rawvibes-library-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(1000, 500, image::Rgb([200, 100, 50])));
        img.save(dir.join("a.jpg")).unwrap();
        std::fs::write(dir.join("a.jpg.rawvibes.json"), r#"{"rating": 4, "new": []}"#).unwrap();
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        std::fs::write(dir.join("b.jpg"), "Exif 2025:08:31 21:04:59 2024:01:02 03:04:05").unwrap();
        let mut l = Library::default();
        let task = l.act(Act::Open(dir.clone())).unwrap();
        let out = std::cell::RefCell::new(Vec::new());
        Task { dates: true, ..task }.run(|x| out.borrow_mut().push(x));
        for x in out.into_inner() {
            l.listed(x);
        }
        assert_eq!(l.folders, [dir.join("sub")]);
        assert_eq!(
            l.shown().map(|e| (e.name(), e.rating)).collect::<Vec<_>>(),
            [("a.jpg".into(), 4), ("b.jpg".into(), 0)]
        );
        assert_eq!(l.photo(1).unwrap().taken, date(b"2024:01:02 03:04:05"));
        // Read again, the dates known are there at once: the photos do not change places twice.
        let first = std::cell::RefCell::new(None);
        l.act(Act::Reload).unwrap().run(|x| {
            first.borrow_mut().get_or_insert(x);
        });
        l.listed(first.into_inner().unwrap());
        assert_eq!(l.photo(1).unwrap().taken, date(b"2024:01:02 03:04:05"));
        let t = thumb(&dir.join("a.jpg"), "x", true).unwrap();
        assert_eq!((t.width, t.height, t.rgba.len()), (1000, 500, 2_000_000));
        assert!(thumb(&dir.join("b.jpg"), "x", true).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_what_was_seen_last() {
        let mut t = Thumbs::new(|_, _| {});
        let ask = |i: usize| Ask { id: i.to_string(), path: "/nowhere".into(), big: true };
        assert!((0..KEEP_LARGE).all(|i| t.keep(&ask(i)).is_none()));
        t.want(vec![ask(0)]);
        assert_eq!(t.keep(&ask(9)), Some(("1".into(), true)));
    }

    /// `RAWVIBES_RAW=x.RW2 cargo test --release -p rawvibes-core library -- --nocapture`
    #[test]
    fn thumbnail_of_sample_raw() {
        let Ok(path) = std::env::var("RAWVIBES_RAW") else { return eprintln!("no sample, skipped") };
        let start = std::time::Instant::now();
        let (img, _) = picture(Path::new(&path)).unwrap();
        eprintln!("{}×{} in {:?}, taken {:?}", img.width(), img.height(), start.elapsed(), taken(Path::new(&path)));
        assert!(img.width().max(img.height()) >= SMALL);
    }
}
