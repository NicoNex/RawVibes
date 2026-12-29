//! Masks: adjustments limited to a part of the photo (gradients, brush strokes, tonal and colour
//! ranges), and the pointer tools that place them, shared by the front-ends.
//!
//! Points are in image units: pixels of the oriented, uncropped photo over its long side. A crop,
//! a straighten or another resolution leaves a mask on its subject. A mask adds its adjustments
//! to the grade's own controls, weighted by what it covers, so overlapping masks add up without
//! clipping in between. `grade.wgsl` evaluates the masks per pixel; brush strokes are rasterised here.

use std::sync::atomic::{AtomicU64, Ordering};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::develop::Detail;
use crate::grade::{CURVES, Curve, Grade, MATCH_L, Params, Stage, is_periodic, sample_curve, sample_periodic};
use crate::photo::Photo;
use crate::profiles::Profile;
use crate::segment::Segment;
use crate::view::{Region, Zoom};

type Point = [f32; 2];

/// The spatial tools of a mask (RAWs only), added to the photo's own (`develop::Detail`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalDetail {
    /// −100…100, as `sharpness` and `dehaze`.
    pub clarity: f32,
    pub sharpness: f32,
    pub dehaze: f32,
    /// 0…100, as the ones after it.
    pub noise: f32,
    pub color_noise: f32,
    pub defringe: f32,
    /// AI deblurring.
    pub deblur_motion: f32,
    pub deblur_focus: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum DetailField {
    Clarity,
    Sharpness,
    Dehaze,
    Noise,
    ColorNoise,
    Defringe,
    DeblurMotion,
    DeblurFocus,
}

impl DetailField {
    pub const ALL: [DetailField; 8] = [
        Self::Clarity,
        Self::Sharpness,
        Self::Dehaze,
        Self::Noise,
        Self::ColorNoise,
        Self::Defringe,
        Self::DeblurMotion,
        Self::DeblurFocus,
    ];

    /// Its lowest value: what it adds can also take away from the photo's own, or not.
    pub fn min(self) -> f32 {
        if matches!(self, Self::Clarity | Self::Sharpness | Self::Dehaze) { -100.0 } else { 0.0 }
    }
}

impl LocalDetail {
    pub fn value(&self, f: DetailField) -> f32 {
        *self.clone().value_mut(f)
    }

    fn value_mut(&mut self, f: DetailField) -> &mut f32 {
        match f {
            DetailField::Clarity => &mut self.clarity,
            DetailField::Sharpness => &mut self.sharpness,
            DetailField::Dehaze => &mut self.dehaze,
            DetailField::Noise => &mut self.noise,
            DetailField::ColorNoise => &mut self.color_noise,
            DetailField::Defringe => &mut self.defringe,
            DetailField::DeblurMotion => &mut self.deblur_motion,
            DetailField::DeblurFocus => &mut self.deblur_focus,
        }
    }

    /// On top of `d`.
    pub(crate) fn over(&self, d: &Detail) -> Detail {
        let amount = |v: f32| v.clamp(0.0, 100.0);
        Detail {
            local_contrast: (d.local_contrast + self.clarity).clamp(-100.0, 100.0),
            usm: (d.usm + self.sharpness).clamp(-100.0, 100.0),
            // Softening takes the photo's own sharpening away first.
            sharpen: amount(d.sharpen + self.sharpness.min(0.0)),
            dehaze: (d.dehaze + self.dehaze).clamp(-100.0, 100.0),
            nr_luma: amount(d.nr_luma + self.noise),
            nr_chroma: amount(d.nr_chroma + self.color_noise),
            defringe: amount(d.defringe + self.defringe),
            defringe_green: amount(d.defringe_green + self.defringe),
            deblur_motion: amount(d.deblur_motion + self.deblur_motion),
            deblur_focus: amount(d.deblur_focus + self.deblur_focus),
            ..*d
        }
    }
}

/// What masks with spatial tools ask of the RAW's development (`Job::DevelopRaw`), each once.
pub fn details(masks: &[Mask]) -> Vec<LocalDetail> {
    let mut out: Vec<LocalDetail> = Vec::new();
    for f in masks.iter().take(MAX).filter(|f| f.has_detail()) {
        if !out.contains(&f.detail) {
            out.push(f.detail);
        }
    }
    out
}

/// Most masks a photo takes. Mirrors `MAX_MASKS` in `grade.wgsl`.
pub const MAX: usize = 32;

/// Samples of a mask's curve on the GPU.
const MASK_CURVE: usize = 256;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    /// Empty: named after its first shape.
    #[serde(default)]
    pub name: String,
    pub on: bool,
    /// Strength of the adjustments, 0–100.
    pub amount: f32,
    /// The shapes it is made of, combined in order.
    pub parts: Vec<Part>,
    /// The grade's controls, added to the photo's own: all but the channel mixer's black & white,
    /// the reference match, the vignette, the grain's character and which hues are skin.
    #[serde(default)]
    pub adjust: Params,
    /// Curves after the photo's own.
    #[serde(default = "neutral_curves")]
    pub curves: [Curve; CURVES],
    #[serde(default)]
    pub detail: LocalDetail,
}

fn neutral_curves() -> [Curve; CURVES] {
    Grade::default().curves
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Add,
    Subtract,
    Intersect,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Add, Mode::Subtract, Mode::Intersect];

    pub fn icon(self) -> &'static str {
        match self {
            Mode::Add => "list-add",
            Mode::Subtract => "rawvibes-subtract",
            Mode::Intersect => "rawvibes-intersect",
        }
    }

    pub fn next(self) -> Mode {
        match self {
            Mode::Add => Mode::Subtract,
            Mode::Subtract => Mode::Intersect,
            Mode::Intersect => Mode::Add,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub shape: Shape,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub invert: bool,
    /// 0–100.
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    /// Full at `from`, fading to nothing at `to`.
    Linear {
        from: Point,
        to: Point,
    },
    /// An ellipse turned by `angle` degrees; the outer `feather` percent of its radius fades.
    Radial {
        center: Point,
        radii: Point,
        angle: f32,
        feather: f32,
    },
    Brush {
        strokes: Vec<Stroke>,
    },
    /// OKLab lightness from `low` to `high` (0–100), fading over `feather` beyond both.
    Luminance {
        low: f32,
        high: f32,
        feather: f32,
    },
    /// Colours near `lab` (OKLab): `range` 0–100, and how softly it ends.
    Color {
        lab: [f32; 3],
        range: f32,
        feather: f32,
    },
    /// What a network sees `what` in (`ai::segment`), found again on each photo: `grow` −100…100 moves its
    /// outline in or out, `feather` softens it.
    Ai {
        what: Concept,
        grow: f32,
        feather: f32,
    },
}

/// What a network can find in a photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Concept {
    Sky,
    Subject,
    Background,
    People,
    Face,
    Skin,
    Hair,
    Eyes,
    Lips,
    Clothes,
    Vegetation,
    Water,
    Buildings,
    Mountains,
    Ground,
    Animals,
    Vehicles,
    Snow,
}

impl Concept {
    /// Those asked for most first, as the front-ends show them.
    pub const ALL: [Concept; 18] = [
        Concept::Sky,
        Concept::Subject,
        Concept::Background,
        Concept::People,
        Concept::Face,
        Concept::Skin,
        Concept::Hair,
        Concept::Eyes,
        Concept::Lips,
        Concept::Clothes,
        Concept::Vegetation,
        Concept::Water,
        Concept::Buildings,
        Concept::Mountains,
        Concept::Ground,
        Concept::Animals,
        Concept::Vehicles,
        Concept::Snow,
    ];
    /// How many of them have a button of their own.
    pub const MAIN: usize = 4;
}

/// The concepts `masks` are made of, each once; with `on`, only those of masks that do something.
pub fn concepts(masks: &[Mask], on: bool) -> Vec<Concept> {
    let mut out = Vec::new();
    for m in masks.iter().take(MAX).filter(|m| !on || (m.on && m.amount > 0.0)) {
        for p in &m.parts {
            if let Shape::Ai { what, .. } = p.shape
                && !out.contains(&what)
            {
                out.push(what);
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Linear,
    Radial,
    Brush,
    Luminance,
    Color,
    Ai(Concept),
}

impl Kind {
    /// Those drawn or picked; the concepts are `Concept::ALL`.
    pub const ALL: [Kind; 5] = [Kind::Linear, Kind::Radial, Kind::Brush, Kind::Luminance, Kind::Color];

    /// Its icon, of those RawVibes bundles.
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Linear => "rawvibes-linear",
            Kind::Radial => "rawvibes-radial",
            Kind::Brush => "rawvibes-brush",
            Kind::Luminance => "rawvibes-tones",
            Kind::Color => "rawvibes-color",
            Kind::Ai(Concept::Sky) => "rawvibes-sky",
            Kind::Ai(Concept::Background) => "rawvibes-background",
            Kind::Ai(Concept::People) => "rawvibes-people",
            Kind::Ai(Concept::Subject) => "rawvibes-subject",
            Kind::Ai(_) => "rawvibes-ai",
        }
    }

    pub fn is_ai(self) -> bool {
        matches!(self, Kind::Ai(_))
    }

    /// Placed by pressing on the photo, not at once.
    fn is_placed(self) -> bool {
        matches!(self, Kind::Linear | Kind::Radial | Kind::Color)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub points: Vec<Point>,
    /// Image units.
    pub radius: f32,
    /// 0 (hard edge) – 100.
    pub feather: f32,
    /// Strength, 0–100: strokes build up on each other.
    pub flow: f32,
    #[serde(default)]
    pub erase: bool,
    /// How closely it keeps to the colours under its centre, 1–100; 0 does not follow edges.
    #[serde(default)]
    pub edges: f32,
}

impl Shape {
    pub fn kind(&self) -> Kind {
        match self {
            Shape::Linear { .. } => Kind::Linear,
            Shape::Radial { .. } => Kind::Radial,
            Shape::Brush { .. } => Kind::Brush,
            Shape::Luminance { .. } => Kind::Luminance,
            Shape::Color { .. } => Kind::Color,
            Shape::Ai { what, .. } => Kind::Ai(*what),
        }
    }

    /// The shader reads it from a raster.
    pub(crate) fn is_raster(&self) -> bool {
        matches!(self, Shape::Brush { .. } | Shape::Ai { .. })
    }

    pub(crate) fn part(self, mode: Mode) -> Part {
        Part { shape: self, mode, invert: false, opacity: 100.0 }
    }

    /// Where the shape is on the photo, if anywhere: its pin.
    fn anchor(&self) -> Option<Point> {
        match self {
            Shape::Linear { from, to } => Some(mid(*from, *to)),
            Shape::Radial { center, .. } => Some(*center),
            Shape::Brush { strokes } => strokes.first().and_then(|s| s.points.first().copied()),
            Shape::Luminance { .. } | Shape::Color { .. } | Shape::Ai { .. } => None,
        }
    }

    /// The shape brought into the range the editor makes; `None` for non-numbers or a broken shape.
    fn clamped(self) -> Option<Self> {
        let point = |p: Point| p.iter().all(|v| v.is_finite() && v.abs() <= 100.0).then_some(p);
        let radius = |r: f32| r.is_finite().then(|| r.clamp(MIN_SIZE, 10.0));
        Some(match self {
            Shape::Linear { from, to } => Shape::Linear { from: point(from)?, to: end(from, point(to)?, false) },
            Shape::Radial { center, radii: [a, b], angle, feather } => Shape::Radial {
                center: point(center)?,
                radii: [radius(a)?, radius(b)?],
                angle: angle.is_finite().then_some(angle)?,
                feather: percent(feather)?,
            },
            Shape::Brush { strokes } => Shape::Brush {
                strokes: strokes
                    .into_iter()
                    .map(|s| {
                        s.points.iter().try_for_each(|p| point(*p).map(|_| ()))?;
                        let (feather, flow, edges) = (percent(s.feather)?, percent(s.flow)?, percent(s.edges)?);
                        Some(Stroke { radius: radius(s.radius)?.min(1.0), feather, flow, edges, ..s })
                    })
                    .collect::<Option<_>>()?,
            },
            Shape::Luminance { low, high, feather } => {
                Shape::Luminance { low: percent(low)?, high: percent(high)?, feather: percent(feather)? }
            }
            Shape::Color { lab, range, feather } => {
                lab.iter().all(|v| v.is_finite()).then_some(())?;
                Shape::Color { lab, range: percent(range)?, feather: percent(feather)? }
            }
            Shape::Ai { what, grow, feather } => {
                let grow = grow.is_finite().then(|| grow.clamp(-100.0, 100.0))?;
                Shape::Ai { what, grow, feather: percent(feather)? }
            }
        })
    }
}

impl Mask {
    pub(crate) fn new(shape: Shape) -> Self {
        let parts = vec![shape.part(Mode::Add)];
        Self {
            name: String::new(),
            on: true,
            amount: 100.0,
            parts,
            adjust: Params::default(),
            curves: neutral_curves(),
            detail: LocalDetail::default(),
        }
    }

    /// It changes nothing yet.
    fn is_neutral(&self) -> bool {
        self.adjust == Params::default() && self.curves == neutral_curves() && self.detail == LocalDetail::default()
    }

    /// The photo is developed once more for it.
    fn has_detail(&self) -> bool {
        self.on && self.amount > 0.0 && self.detail != LocalDetail::default()
    }

    /// Takes part `i` out; what is then first starts the mask. The last one stays.
    fn remove_part(&mut self, i: usize) {
        if self.parts.len() > 1 && i < self.parts.len() {
            self.parts.remove(i);
            self.parts[0].mode = Mode::Add;
        }
    }

    /// Where the mask is on the photo: its pin.
    pub fn anchor(&self) -> Option<Point> {
        self.parts.iter().find_map(|p| p.shape.anchor())
    }

    /// A mask read from a file, its values brought into range; `None` if it is broken.
    pub(crate) fn clamped(mut self) -> Option<Self> {
        self.amount = percent(self.amount)?;
        let look = crate::preset::grade_from(self.adjust, self.curves.into()).ok()?;
        (self.adjust, self.curves) = (look.params, look.curves);
        // The widest range a slider has; an exposure that far is no picture.
        let all: &mut [f32] = bytemuck::cast_slice_mut(std::slice::from_mut(&mut self.adjust));
        all.iter_mut().for_each(|v| *v = v.clamp(-200.0, 200.0));
        self.adjust.exposure = self.adjust.exposure.clamp(-5.0, 5.0);
        for f in DetailField::ALL {
            let v = self.detail.value_mut(f);
            *v = v.is_finite().then(|| v.clamp(f.min(), 100.0))?;
        }
        self.parts = self
            .parts
            .into_iter()
            .map(|p| Some(Part { opacity: percent(p.opacity)?, shape: p.shape.clamped()?, ..p }))
            .collect::<Option<_>>()?;
        self.parts.first_mut()?.mode = Mode::Add;
        Some(self)
    }
}

/// Smallest length of a shape, in image units.
const MIN_SIZE: f32 = 0.002;

fn percent(v: f32) -> Option<f32> {
    v.is_finite().then(|| v.clamp(0.0, 100.0))
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}

fn mid(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

fn len(a: Point) -> f32 {
    a[0].hypot(a[1])
}

/// `v` turned by `degrees`, y down.
fn turn(v: Point, degrees: f32) -> Point {
    let (s, c) = degrees.to_radians().sin_cos();
    [c * v[0] - s * v[1], s * v[0] + c * v[1]]
}

pub(crate) fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// OKLab of a source pixel encoded in `profile`, as `grade.wgsl` sees it before the grade.
pub fn source_lab(rgb: [f32; 3], profile: Profile) -> [f32; 3] {
    crate::lab::to_oklab(crate::lab::convert(profile, Profile::Standard, rgb))
}

// --------------------------------------------------------------------- GPU

/// `masks` as `grade.wgsl` reads them: a header (count, 0…), `HEAD` vectors a mask (first part, parts,
/// strength, which groups of controls it changes; where its curves are, which detailed copy of the photo is
/// its own, or −1; the grade's controls), three a part (kind, mode, invert, opacity; its shape, the last number
/// whether it is skin AI found), then curves. `developed` are the detailed copies there are; `layers`, for each
/// brush and concept, the raster it is in: a mask with one still to come does nothing.
pub(crate) fn pack(masks: &[Mask], developed: &[LocalDetail], layers: &[Option<usize>]) -> Vec<[f32; 4]> {
    const HEAD: usize = 25;
    let masks = &masks[..masks.len().min(MAX)];
    let mut out = vec![[masks.len() as f32, 0.0, 0.0, 0.0]];
    let mut first = 1 + HEAD * masks.len();
    let mut curves = first + 3 * masks.iter().map(|f| f.parts.len()).sum::<usize>();
    let wanted = details(masks);
    let mut rasters = layers.iter();
    for f in masks {
        // All taken, so that the next mask's are.
        let missing = rasters.by_ref().take(f.parts.iter().filter(|p| p.shape.is_raster()).count());
        let ready = missing.filter(|l| l.is_none()).count() == 0;
        let strength = if f.on && ready { f.amount / 100.0 } else { 0.0 };
        let groups = groups(f);
        // Its copy of the photo; while a new one is developed, the old one in its place. None yet: no detail.
        let at = |all: &[LocalDetail]| all.iter().position(|d| f.has_detail() && *d == f.detail);
        let alt = at(developed).or_else(|| at(&wanted).filter(|_| wanted.len() == developed.len()));
        let alt = alt.map_or(-1.0, |i| i as f32);
        out.push([first as f32, if ready { f.parts.len() as f32 } else { 0.0 }, strength, groups as f32]);
        out.push([curves as f32, alt, 0.0, 0.0]);
        let controls: &[f32] = bytemuck::cast_slice(std::slice::from_ref(&f.adjust));
        out.extend(controls[..4 * (HEAD - 2)].as_chunks::<4>().0);
        first += 3 * f.parts.len();
        if groups & (TONE_CURVES | HUE_CURVES) != 0 {
            curves += MATCH_L * MASK_CURVE / 4;
        }
    }
    let mut rasters = layers.iter().map(|l| l.unwrap_or(0) as f32);
    for p in masks.iter().flat_map(|f| &f.parts) {
        let mode = Mode::ALL.iter().position(|m| *m == p.mode).unwrap_or(0);
        // A concept is a raster, as a brush.
        let kind = if p.shape.is_raster() { Kind::Brush } else { p.shape.kind() };
        let kind = Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0);
        out.push([kind as f32, mode as f32, p.invert as u32 as f32, p.opacity / 100.0]);
        out.extend(match &p.shape {
            Shape::Linear { from, to } => [[from[0], from[1], to[0], to[1]], [0.0; 4]],
            Shape::Radial { center, radii, angle, feather } => {
                let (s, c) = angle.to_radians().sin_cos();
                [[center[0], center[1], radii[0], radii[1]], [c, s, feather / 100.0, 0.0]]
            }
            Shape::Brush { strokes } => {
                [[rasters.next().unwrap_or(0.0), follows_edges(strokes) as u32 as f32, 0.0, 0.0], [0.0; 4]]
            }
            Shape::Ai { what, .. } => {
                let is_skin = *what == Concept::Skin && !p.invert;
                [[rasters.next().unwrap_or(0.0), 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, is_skin as u32 as f32]]
            }
            Shape::Luminance { low, high, feather } => [[low / 100.0, high / 100.0, feather / 100.0, 0.0], [0.0; 4]],
            Shape::Color { lab, range, feather } => {
                [[lab[0], lab[1], lab[2], range / 100.0], [feather / 100.0, 0.0, 0.0, 0.0]]
            }
        });
    }
    for f in masks.iter().filter(|f| groups(f) & (TONE_CURVES | HUE_CURVES) != 0) {
        for (ch, c) in f.curves[..MATCH_L].iter().enumerate() {
            let mut samples = [0.0; MASK_CURVE];
            if is_periodic(ch) {
                sample_periodic(c, &mut samples)
            } else {
                sample_curve(c, &mut samples)
            }
            out.extend(samples.as_chunks::<4>().0);
        }
    }
    out
}

const TONE_CURVES: u32 = 16;
const HUE_CURVES: u32 = 32;

/// The groups of controls `f` changes, as bits (`grade.wgsl` skips the others): sliders, wheels, hue bands,
/// channel mixer, tone curves, hue curves.
fn groups(f: &Mask) -> u32 {
    let look = Grade { params: f.adjust, curves: f.curves.clone(), masks: Vec::new() };
    let on = [
        &[Stage::WhiteBalance, Stage::Tone, Stage::Color, Stage::Film, Stage::Grain, Stage::Skin][..],
        &[Stage::Wheels],
        &[Stage::Selective],
        &[Stage::Mixer],
        &[Stage::Curves],
        &[Stage::HueCurves],
    ]
    .map(|stages| {
        let mut without = look.clone();
        stages.iter().for_each(|s| without.bypass(*s));
        without != look
    });
    on.iter().enumerate().map(|(i, on)| (*on as u32) << i).sum()
}

/// Side of a brush raster, a byte a pixel over one image unit square. Mirrors `BRUSH_RES` in `grade.wgsl`.
// shortcut: 2048 px over the long side softens a hard brush edge to ~4 px of a 48 MP photo; raise it if that shows.
pub(crate) const BRUSH_RES: usize = 2048;

fn follows_edges(strokes: &[Stroke]) -> bool {
    strokes.iter().any(|s| s.edges > 0.0)
}

/// `masks` need the photo's [`Guide`].
pub(crate) fn need_guide(masks: &[Mask]) -> bool {
    let shapes = masks.iter().take(MAX).flat_map(|m| &m.parts).map(|p| &p.shape);
    shapes.into_iter().any(|s| matches!(s, Shape::Brush { strokes } if follows_edges(strokes)))
}

/// The photo a brush follows the edges of: whole, before any edit but the lens corrections (they move the
/// edges), in OKLab, over the brush raster's pixels.
pub(crate) struct Guide {
    /// Told apart by it, never 0.
    id: u64,
    w: usize,
    pub lab: Vec<[f32; 3]>,
}

impl Guide {
    /// Its size for a photo of this size.
    pub fn size(photo: (u32, u32)) -> (u32, u32) {
        with_long_side(photo, BRUSH_RES as u32)
    }

    pub fn new(photo: &Photo, profile: Profile) -> Self {
        let mut lab: Vec<_> = photo.pixels.par_iter().map(|c| source_lab([c[0], c[1], c[2]], profile)).collect();
        // As exposed for its highlights: in the dark frame of a night the edges are as far apart.
        let mut l: Vec<f32> = lab.iter().step_by(17).map(|c| c[0]).collect();
        let at = l.len() * 99 / 100;
        let k = (0.9 / l.select_nth_unstable_by(at, f32::total_cmp).1.max(0.3)).max(1.0);
        lab.par_iter_mut().for_each(|c| *c = c.map(|v| v * k));
        static IDS: AtomicU64 = AtomicU64::new(1);
        Self { id: IDS.fetch_add(1, Ordering::Relaxed), w: photo.width as usize, lab }
    }

    fn at(&self, x: usize, y: usize) -> Option<&[f32; 3]> {
        (x < self.w).then(|| self.lab.get(y * self.w + x)).flatten()
    }

    /// The colour a brush of radius `r` pixels picks up at `at`, and how far from it still belongs: further
    /// where the colours there already differ (texture, noise).
    fn pick(&self, at: Point, r: f32, edges: f32) -> Option<([f32; 3], f32)> {
        let n = (r * 0.05).clamp(1.0, 6.0) as i32;
        let near = || {
            (-n..=n).flat_map(move |y| (-n..=n).map(move |x| [x, y])).filter_map(move |d| {
                let [x, y] = [0, 1].map(|i| at[i] as i32 + d[i]);
                (x >= 0 && y >= 0).then(|| self.at(x as usize, y as usize)).flatten()
            })
        };
        let count = near().count() as f32;
        if count == 0.0 {
            return None;
        }
        let mean: [f32; 3] = std::array::from_fn(|i| near().map(|c| c[i]).sum::<f32>() / count);
        let spread = (near().map(|c| unlike(c, &mean)).sum::<f32>() / count).sqrt();
        // From a third of the way to white at 1 to a hardly visible difference at 100.
        Some((mean, 0.3 * (0.1f32).powf(edges / 100.0) + (1.5 * spread).min(0.1)))
    }
}

/// The size of a `w` × `h` photo scaled to `long` along its long side.
pub(crate) fn with_long_side((w, h): (u32, u32), long: u32) -> (u32, u32) {
    let k = long as f32 / w.max(h) as f32;
    let side = |v: u32| ((v as f32 * k).round() as u32).max(1);
    (side(w), side(h))
}

/// How unlike two colours are, squared; hue and saturation count more than lightness.
pub(crate) fn unlike(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + 4.0 * (d[1] * d[1] + d[2] * d[2])
}

/// A brush's strokes rasterised, kept so that a stroke being painted only adds its new segments.
#[derive(Default)]
pub(crate) struct Raster {
    strokes: Vec<Stroke>,
    /// The first `done` strokes, and the one after them if there is one (being painted).
    base: Vec<u8>,
    top: Vec<u8>,
    done: usize,
    /// The guide they followed (its id), or 0.
    guide: u64,
    /// Or the segment it is, and how its outline was changed.
    segment: Option<(u64, f32, f32)>,
    /// When it was last rendered with.
    pub used: u64,
}

impl Raster {
    pub fn holds(&self, strokes: &[Stroke], guide: Option<&Guide>) -> bool {
        !self.base.is_empty() && self.strokes == strokes && self.followed(strokes, guide)
    }

    pub fn holds_segment(&self, id: u64, grow: f32, feather: f32) -> bool {
        self.segment == Some((id, grow, feather))
    }

    /// The raster of `segment`, its outline moved and softened.
    pub fn outline(&mut self, segment: &Segment, grow: f32, feather: f32) -> Vec<u8> {
        *self = Self { segment: Some((segment.id, grow, feather)), ..Default::default() };
        // At most 1.5% of the photo's long side.
        let reach = |v: f32| (v.abs() / 100.0 * 0.015 * BRUSH_RES as f32).round() as usize;
        if reach(grow) == 0 && reach(feather) == 0 {
            return segment.px.clone();
        }
        // Only the photo: what is past its edges is not "not it".
        let (w, h) = segment.size;
        let mut px: Vec<u8> = segment.px.chunks(BRUSH_RES).take(h).flat_map(|row| &row[..w]).copied().collect();
        if reach(grow) > 0 {
            px = along_both(&px, w, |row, out| extreme(row, out, reach(grow), grow > 0.0));
        }
        for _ in 0..if reach(feather) > 0 { 3 } else { 0 } {
            px = along_both(&px, w, |row, out| average(row, out, reach(feather)));
        }
        let mut out = vec![0; BRUSH_RES * BRUSH_RES];
        out.chunks_mut(BRUSH_RES).zip(px.chunks(w)).for_each(|(out, row)| out[..w].copy_from_slice(row));
        out
    }

    fn followed(&self, strokes: &[Stroke], guide: Option<&Guide>) -> bool {
        self.guide == guide.map_or(0, |g| g.id) || !(follows_edges(strokes) || follows_edges(&self.strokes))
    }

    /// `strokes` can be made from what is here: more of the last stroke, strokes after it, or the last one undone.
    pub fn continues(&self, strokes: &[Stroke], guide: Option<&Guide>) -> bool {
        !self.base.is_empty()
            && self.followed(strokes, guide)
            && strokes.get(..self.done) == Some(&self.strokes[..self.done])
            && {
                let more = |s: &Stroke, last: &Stroke| {
                    s.points.starts_with(&last.points)
                        && Stroke { points: Vec::new(), ..*s } == Stroke { points: Vec::new(), ..*last }
                };
                let (now, last) = (strokes.get(self.done), self.strokes.get(self.done));
                now.zip(last).is_none_or(|(s, last)| more(s, last))
            }
    }

    /// The raster of `strokes`, 0–255.
    pub fn paint(&mut self, strokes: &[Stroke], guide: Option<&Guide>) -> Vec<u8> {
        let mut from = 0;
        if !self.continues(strokes, guide) {
            self.base = vec![0; BRUSH_RES * BRUSH_RES];
            self.top = vec![0; BRUSH_RES * BRUSH_RES];
            self.done = 0;
        } else if strokes.len() == self.done {
            self.top.fill(0);
        } else if let Some(last) = self.strokes.get(self.done) {
            from = last.points.len().saturating_sub(1);
        }
        for i in self.done..strokes.len() {
            if i > self.done {
                let erase = strokes[i - 1].erase;
                self.base.par_iter_mut().zip(&mut self.top).for_each(|(b, t)| {
                    *b = over(*b, *t, erase);
                    *t = 0;
                });
                (self.done, from) = (i, 0);
            }
            stamp(&mut self.top, &strokes[i], from, guide);
        }
        self.segment = None;
        self.strokes = strokes.to_vec();
        self.guide = guide.map_or(0, |g| g.id);
        let erase = strokes.last().is_some_and(|s| s.erase);
        self.base.par_iter().zip(&self.top).map(|(&b, &t)| over(b, t, erase)).collect()
    }
}

/// An image `w` wide with each row, then each column, through `f`.
fn along_both(px: &[u8], w: usize, f: impl Fn(&[u8], &mut [u8]) + Sync) -> Vec<u8> {
    let once = |px: &[u8], w: usize| -> Vec<u8> {
        let mut out = vec![0; px.len()];
        out.par_chunks_mut(w).zip(px.par_chunks(w)).for_each(|(out, row)| f(row, out));
        let out = &out;
        // Turned, so the next time is the columns.
        (0..w).into_par_iter().flat_map_iter(|x| out.iter().skip(x).step_by(w).copied()).collect()
    };
    once(&once(px, w), px.len() / w)
}

/// The most (or least) of each pixel's neighbours, `r` to each side.
fn extreme(row: &[u8], out: &mut [u8], r: usize, most: bool) {
    out.copy_from_slice(row);
    let mut done = 0;
    // Doubling how far it reaches.
    while done < r {
        let step = (done + 1).min(r - done);
        let from = out.to_vec();
        for (i, o) in out.iter_mut().enumerate() {
            // Past the raster's edge: as at it.
            for v in [from[i.saturating_sub(step)], from[(i + step).min(from.len() - 1)]] {
                *o = if most { (*o).max(v) } else { (*o).min(v) };
            }
        }
        done += step;
    }
}

/// Each pixel's neighbours, `r` to each side, averaged.
fn average(row: &[u8], out: &mut [u8], r: usize) {
    let at = |i: isize| row[i.clamp(0, row.len() as isize - 1) as usize] as u32;
    let (r, n) = (r as isize, 2 * r as u32 + 1);
    let mut sum: u32 = (-r..=r).map(at).sum();
    for (i, o) in out.iter_mut().enumerate() {
        *o = ((sum + n / 2) / n) as u8;
        sum = sum + at(i as isize + r + 1) - at(i as isize - r);
    }
}

/// Stroke coverage `t` over `b`: built up, or erased.
fn over(b: u8, t: u8, erase: bool) -> u8 {
    let keep = 255 - t as u32;
    let k = if erase { b as u32 * keep } else { 255 * 255 - (255 - b as u32) * keep };
    ((k + 127) / 255) as u8
}

/// The segments of `s` from point `from` on, into `out`: the strongest coverage where they overlap.
fn stamp(out: &mut [u8], s: &Stroke, from: usize, guide: Option<&Guide>) {
    let points = &s.points[from.min(s.points.len())..];
    let ends: Vec<(Point, Point)> =
        if let [p] = points { vec![(*p, *p)] } else { points.windows(2).map(|w| (w[0], w[1])).collect() };
    let res = BRUSH_RES as f32;
    let (r, flow) = (s.radius * res, s.flow * 2.55);
    // A hard edge still spans a pixel.
    let inner = (r * (1.0 - s.feather / 100.0)).min(r - 1.0);
    if s.edges > 0.0
        && let Some(g) = guide
    {
        let dabs: Vec<_> = ends
            .iter()
            .flat_map(|&(a, b)| {
                let n = (len(sub(b, a)) / (s.radius * 0.15)).ceil().max(1.0);
                (1..=n as usize).map(move |i| [0, 1].map(|k| (a[k] + (b[k] - a[k]) * i as f32 / n) * res))
            })
            .chain(points.first().map(|p| p.map(|v| v * res)))
            .filter_map(|at| Some((at, g.pick(at, r, s.edges)?)))
            .collect();
        out.par_chunks_mut(BRUSH_RES).enumerate().for_each(|(y, row)| {
            let py = y as f32 + 0.5;
            for (at, (color, reach)) in dabs.iter().filter(|d| (py - d.0[1]).abs() < r) {
                let half = (r * r - (py - at[1]).powi(2)).sqrt();
                let x0 = (at[0] - half).clamp(0.0, res) as usize;
                let x1 = ((at[0] + half).ceil().clamp(0.0, res) as usize).min(g.w);
                let Some(labs) = g.lab.get(y * g.w + x0..y * g.w + x1) else { continue };
                for (x, (o, lab)) in row[x0..x1].iter_mut().zip(labs).enumerate() {
                    let v = [(x0 + x) as f32 + 0.5 - at[0], py - at[1]];
                    let dist = (v[0] * v[0] + v[1] * v[1]).sqrt();
                    let most = flow * (1.0 - smoothstep(inner, r, dist));
                    if (most + 0.5) as u8 <= *o {
                        continue;
                    }
                    let like = 1.0 - smoothstep(0.5 * reach, 1.2 * reach, unlike(lab, color).sqrt());
                    *o = (*o).max((most * like + 0.5) as u8);
                }
            }
        });
        return;
    }
    out.par_chunks_mut(BRUSH_RES).enumerate().for_each(|(y, row)| {
        let py = y as f32 + 0.5;
        for (a, b) in &ends {
            let ([ax, ay], [bx, by]) = (a.map(|v| v * res), b.map(|v| v * res));
            if py < ay.min(by) - r || py > ay.max(by) + r {
                continue;
            }
            let x0 = (ax.min(bx) - r).clamp(0.0, res) as usize;
            let x1 = (ax.max(bx) + r).ceil().clamp(0.0, res) as usize;
            let (d, l2) = ([bx - ax, by - ay], (bx - ax).powi(2) + (by - ay).powi(2));
            for (x, o) in row[x0..x1].iter_mut().enumerate() {
                let q = [(x0 + x) as f32 + 0.5 - ax, py - ay];
                let t = if l2 > 0.0 { ((q[0] * d[0] + q[1] * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let v = [q[0] - t * d[0], q[1] - t * d[1]];
                // Not `hypot` and `round`: library calls, which keep the loop from vectorising.
                let dist = (v[0] * v[0] + v[1] * v[1]).sqrt();
                *o = (*o).max((flow * (1.0 - smoothstep(inner, r, dist)) + 0.5) as u8);
            }
        }
    });
}

// ------------------------------------------------------------------ editor

/// What of a shape the pointer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Move,
    /// Linear: its two ends, and turning about the middle.
    From,
    To,
    Turn,
    /// Radial: a radius (0 or 1), where the fade begins, and turning.
    Radius(usize),
    Feather,
}

impl Grip {
    /// The pointer over it, by CSS name.
    pub fn cursor(self) -> &'static str {
        match self {
            Grip::Move => "move",
            Grip::Turn => "grab",
            _ => "pointer",
        }
    }
}

/// How far out of an ellipse its turning handle is, relative to its radius.
const TURN_OUT: f32 = 1.25;

impl Shape {
    /// The shape's handles on the photo.
    pub fn grips(&self) -> Vec<(Grip, Point)> {
        match self {
            Shape::Linear { from, to } => vec![(Grip::From, *from), (Grip::To, *to), (Grip::Move, mid(*from, *to))],
            Shape::Radial { center, radii: [a, b], angle, feather } => {
                let at = |v: Point| add(*center, turn(v, *angle));
                vec![
                    (Grip::Radius(0), at([*a, 0.0])),
                    (Grip::Radius(0), at([-a, 0.0])),
                    (Grip::Radius(1), at([0.0, *b])),
                    (Grip::Radius(1), at([0.0, -b])),
                    (Grip::Turn, at([0.0, -b * TURN_OUT])),
                    (Grip::Feather, at([a * (1.0 - feather / 100.0) * 0.707, b * (1.0 - feather / 100.0) * 0.707])),
                    (Grip::Move, *center),
                ]
            }
            _ => Vec::new(),
        }
    }

    /// The shape's lines on the photo, and which are dashed.
    pub fn outline(&self) -> Vec<(Vec<Point>, bool)> {
        match self {
            Shape::Linear { from, to } => {
                let d = sub(*to, *from);
                let l = len(d).max(1e-6);
                // Long enough to cross any photo.
                let n = [-d[1] / l * 2.0, d[0] / l * 2.0];
                let across = |p: Point| vec![sub(p, n), add(p, n)];
                vec![
                    (across(*from), false),
                    (across(mid(*from, *to)), true),
                    (across(*to), false),
                    (vec![*from, *to], true),
                ]
            }
            Shape::Radial { center, radii: [a, b], angle, feather } => {
                let ring = |k: f32| {
                    (0..=72)
                        .map(|i| {
                            let (s, c) = (i as f32 * 5.0).to_radians().sin_cos();
                            add(*center, turn([a * k * c, b * k * s], *angle))
                        })
                        .collect()
                };
                let at = |k: f32| add(*center, turn([0.0, -b * k], *angle));
                vec![(ring(1.0), false), (ring(1.0 - feather / 100.0), true), (vec![at(1.0), at(TURN_OUT)], false)]
            }
            _ => Vec::new(),
        }
    }

    /// The handle at `p`, `tol` image units around.
    pub fn hit(&self, p: Point, tol: f32) -> Option<Grip> {
        let near = |q: Point| len(sub(p, q));
        let grip = self
            .grips()
            .into_iter()
            .filter(|g| near(g.1) <= tol)
            .min_by(|a, b| near(a.1).total_cmp(&near(b.1)))
            .map(|g| g.0);
        grip.or_else(|| match self {
            Shape::Linear { from, to } => {
                let (d, q) = (sub(*to, *from), sub(p, *from));
                let l = len(d).max(1e-6);
                let along = (q[0] * d[0] + q[1] * d[1]) / l;
                // Along the middle line: turns. On the axis or an end line: moves.
                if (along - l / 2.0).abs() <= tol / 2.0 {
                    return Some(Grip::Turn);
                }
                let across = (q[1] * d[0] - q[0] * d[1]).abs() / l;
                let on_axis = across <= tol / 2.0 && (0.0..=l).contains(&along);
                (on_axis || along.abs() <= tol / 2.0 || (along - l).abs() <= tol / 2.0).then_some(Grip::Move)
            }
            Shape::Radial { center, radii, angle, .. } => {
                let q = turn(sub(p, *center), -angle);
                (len([q[0] / radii[0], q[1] / radii[1]]) <= 1.0).then_some(Grip::Move)
            }
            _ => None,
        })
    }

    /// The shape with `grip` dragged from `a` to `b`; `snap`: straight lines, 15° turns, circles.
    pub fn drag(&self, grip: Grip, a: Point, b: Point, snap: bool) -> Shape {
        let d = sub(b, a);
        let mut s = self.clone();
        match &mut s {
            Shape::Linear { from, to } => match grip {
                Grip::From => *from = end(*to, add(*from, d), snap),
                Grip::To => *to = end(*from, add(*to, d), snap),
                Grip::Turn => {
                    let (m, half) = (mid(*from, *to), len(sub(*to, *from)) / 2.0);
                    let axis = sub(*to, *from);
                    let was = axis[1].atan2(axis[0]).to_degrees();
                    let to_angle = snapped(was + angle_between(m, a, b), snap);
                    let v = turn([half, 0.0], to_angle);
                    (*from, *to) = (sub(m, v), add(m, v));
                }
                _ => (*from, *to) = (add(*from, d), add(*to, d)),
            },
            Shape::Radial { center, radii, angle, feather } => {
                let local = turn(sub(b, *center), -*angle);
                match grip {
                    Grip::Radius(i) => {
                        let r = local[i].abs().max(MIN_SIZE);
                        // Held to a circle, or only this radius.
                        if snap { *radii = [r; 2] } else { radii[i] = r }
                    }
                    Grip::Feather => {
                        let k = len([local[0] / radii[0], local[1] / radii[1]]);
                        *feather = (100.0 * (1.0 - k)).clamp(0.0, 100.0);
                    }
                    Grip::Turn => *angle = snapped(*angle + angle_between(*center, a, b), snap),
                    _ => *center = add(*center, d),
                }
            }
            _ => {}
        }
        s
    }
}

/// The other end of a line from `fixed` to `p`: never on it, along a multiple of 15° if `snap`.
fn end(fixed: Point, p: Point, snap: bool) -> Point {
    let d = sub(p, fixed);
    let l = len(d).max(MIN_SIZE);
    let angle = snapped(d[1].atan2(d[0]).to_degrees(), snap);
    if snap || len(d) < MIN_SIZE { add(fixed, turn([l, 0.0], angle)) } else { p }
}

fn snapped(angle: f32, snap: bool) -> f32 {
    if snap { (angle / 15.0).round() * 15.0 } else { angle }
}

/// Degrees from `a` to `b` seen from `c`.
fn angle_between(c: Point, a: Point, b: Point) -> f32 {
    let (a, b) = (sub(a, c), sub(b, c));
    (b[1].atan2(b[0]) - a[1].atan2(a[0])).to_degrees()
}

/// The photo on its canvas: between canvas points (device pixels) and image units.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// What the canvas shows, centred, at `scale` image pixels a device pixel.
    pub region: Region,
    pub scale: f32,
    pub canvas: [f32; 2],
    /// The photo's long side in pixels.
    pub long: f32,
}

impl View {
    /// `crop` of a `w` × `h` photo, zoomed or fitted into `canvas`.
    pub fn new(crop: Region, zoom: Option<Zoom>, canvas: [f32; 2], (w, h): (u32, u32)) -> Self {
        let (region, scale) = match zoom {
            Some(z) => (z.view(&crop, canvas).0, z.scale),
            None => (crop, Zoom::fit_scale(&crop, canvas)),
        };
        View { region, scale, canvas, long: w.max(h) as f32 }
    }

    /// The image point under canvas point `p`.
    pub fn image(&self, p: Point) -> Point {
        let d = [0, 1].map(|i| (p[i] - self.canvas[i] / 2.0) * self.scale);
        self.region.point(d).map(|v| v / self.long)
    }

    /// Where image point `p` is on the canvas.
    pub fn canvas(&self, p: Point) -> Point {
        let d = self.region.offset(p.map(|v| v * self.long));
        [0, 1].map(|i| self.canvas[i] / 2.0 + d[i] / self.scale)
    }

    /// Device pixels an image unit takes.
    pub fn unit(&self) -> f32 {
        self.long / self.scale
    }
}

/// The colour (OKLab, before the grade) at image point `p` of `photo`, which shows `region` encoded in `profile`.
pub fn color_at(photo: &Photo, region: &Region, profile: Profile, long: f32, p: Point) -> Option<[f32; 3]> {
    let d = region.offset(p.map(|v| v * long));
    let size = [photo.width as f32, photo.height as f32];
    let at = [0, 1].map(|i| (d[i] / region.size[i] + 0.5) * size[i]);
    if (0..2).any(|i| at[i] < 0.0 || at[i] >= size[i]) {
        return None;
    }
    // A small patch: one pixel may be noise.
    let mut sum = [0.0; 4];
    for y in (at[1] as u32).saturating_sub(1)..(at[1] as u32 + 2).min(photo.height) {
        for x in (at[0] as u32).saturating_sub(1)..(at[0] as u32 + 2).min(photo.width) {
            let c = photo.pixels[(y * photo.width + x) as usize];
            sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2], sum[3] + 1.0];
        }
    }
    Some(source_lab([0, 1, 2].map(|i| sum[i] / sum[3]), profile))
}

/// Brush settings; `radius` in image units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brush {
    pub radius: f32,
    pub feather: f32,
    pub flow: f32,
    pub erase: bool,
    /// It keeps to what is like the colour under its centre, and how closely (1–100).
    pub follow: bool,
    pub edges: f32,
}

impl Brush {
    /// The radius as a slider shows it, 1–100: finer steps for small brushes.
    pub fn size(&self) -> f32 {
        (self.radius / 0.3).sqrt() * 100.0
    }

    pub fn set_size(&mut self, size: f32) {
        self.radius = (size.clamp(5.0, 100.0) / 100.0).powi(2) * 0.3;
    }
}

/// A control of the Masks tab, set.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum Edit {
    /// Take the tool for a shape, or put it down.
    Arm(Kind, Target),
    Select(usize),
    On(usize, bool),
    Rename(String),
    Duplicate(usize),
    Delete(usize),
    /// The selected mask, with the Delete key.
    DeleteSelected,
    /// The pointer over a mask in the list.
    Peek(Option<usize>),
    Show(bool),
    Tint(usize),
    Amount(f32),
    Grain(f32),
    Detail(DetailField, f32),
    ResetAdjust,
    Part(usize),
    PartMode(usize, Mode),
    PartInvert(usize, bool),
    PartRemove(usize),
    /// A control of the selected part.
    Field(PartField, f32),
    Brush(BrushField, f32),
    Erase(bool),
    Follow(bool),
    ClearBrush,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum PartField {
    Opacity,
    Feather,
    Low,
    High,
    Range,
    /// A concept's outline: how far out, how soft.
    Grow,
    Soft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum BrushField {
    Size,
    Feather,
    Flow,
    Edges,
}

impl Part {
    /// Control `f` of the part, if it has it.
    pub fn field(&self, f: PartField) -> Option<f32> {
        match (f, &self.shape) {
            (PartField::Opacity, _) => Some(self.opacity),
            (PartField::Feather, Shape::Radial { feather, .. })
            | (PartField::Feather, Shape::Luminance { feather, .. })
            | (PartField::Feather, Shape::Color { feather, .. })
            | (PartField::Soft, Shape::Ai { feather, .. }) => Some(*feather),
            (PartField::Grow, Shape::Ai { grow, .. }) => Some(*grow),
            (PartField::Low, Shape::Luminance { low, .. }) => Some(*low),
            (PartField::High, Shape::Luminance { high, .. }) => Some(*high),
            (PartField::Range, Shape::Color { range, .. }) => Some(*range),
            _ => None,
        }
    }

    fn set_field(&mut self, f: PartField, v: f32) {
        match (f, &mut self.shape) {
            (PartField::Opacity, _) => self.opacity = v,
            (PartField::Feather, Shape::Radial { feather, .. })
            | (PartField::Feather, Shape::Luminance { feather, .. })
            | (PartField::Feather, Shape::Color { feather, .. })
            | (PartField::Soft, Shape::Ai { feather, .. }) => *feather = v,
            (PartField::Grow, Shape::Ai { grow, .. }) => *grow = v,
            // The ends of the range push each other.
            (PartField::Low, Shape::Luminance { low, high, .. }) => (*low, *high) = (v, high.max(v)),
            (PartField::High, Shape::Luminance { low, high, .. }) => (*low, *high) = (low.min(v), v),
            (PartField::Range, Shape::Color { range, .. }) => *range = v,
            _ => {}
        }
    }
}

/// What the next shape made is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Target {
    /// A mask of its own.
    New,
    /// Another part of the selected mask.
    Part(Mode),
    /// In place of the selected part's shape (picking another colour).
    Replace,
}

enum Grab {
    Shape {
        grip: Grip,
        start: Shape,
        from: Point,
    },
    /// A gradient being drawn.
    Draw {
        kind: Kind,
        from: Point,
    },
    Stroke,
    /// A press that only picked something.
    Held,
}

/// The colours the mask overlay can be shown in.
pub const TINTS: [[f32; 3]; 4] = [[1.0, 0.15, 0.2], [0.1, 0.85, 0.35], [0.15, 0.5, 1.0], [1.0, 1.0, 1.0]];

/// The mask being edited and the tool in hand. The masks themselves live in the grade.
pub struct Editor {
    /// Selected mask and part of it.
    pub mask: Option<usize>,
    pub part: usize,
    /// The shape the next press on the photo makes.
    pub armed: Option<(Kind, Target)>,
    pub brush: Brush,
    /// The overlay is on, and its colour (an index in [`TINTS`]). Off, it shows only while a mask is drawn: before and
    /// after are to be seen without it.
    pub show: bool,
    pub tint: usize,
    /// A mask pointed at in the list: its overlay shows.
    pub peek: Option<usize>,
    /// An adjustment was changed since the mask was last worked on: it gets out of the way.
    quiet: bool,
    grab: Option<Grab>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            mask: None,
            part: 0,
            armed: None,
            brush: Brush { radius: 0.04, feather: 60.0, flow: 100.0, erase: false, follow: false, edges: 50.0 },
            show: true,
            tint: 0,
            peek: None,
            quiet: false,
            grab: None,
        }
    }
}

impl Editor {
    /// Another photo, or other masks: nothing selected, the tool settings kept.
    fn reset(&mut self) {
        (self.mask, self.part, self.armed, self.peek, self.grab) = (None, 0, None, None, None);
    }

    /// After the masks changed elsewhere (undo): a selection that is gone is dropped.
    pub fn validate(&mut self, masks: &[Mask]) {
        match self.mask.and_then(|i| masks.get(i)) {
            Some(f) => self.part = self.part.min(f.parts.len() - 1),
            None => self.reset(),
        }
        (self.grab, self.peek) = (None, None);
    }

    /// A mask picked by touch, which cannot peek, shows what it covers until an adjustment is changed or it is picked
    /// again; the pointer that picks one in the list has seen it.
    pub fn select(&mut self, masks: &[Mask], i: Option<usize>) {
        let again = i.is_some() && i == self.mask;
        self.mask = i.filter(|i| *i < masks.len());
        (self.part, self.armed, self.grab) = (0, None, None);
        if i.is_some() && i == self.peek {
            self.settle(masks);
        } else {
            self.quiet = again && !self.quiet;
        }
    }

    /// The mask was just worked on: it stays up until there is an adjustment to look at.
    fn settle(&mut self, masks: &[Mask]) {
        self.quiet = self.mask.and_then(|i| masks.get(i)).is_some_and(|f| !f.is_neutral());
    }

    /// The mask to show over the photo.
    pub fn overlay(&self) -> Option<usize> {
        if !self.show {
            return self.mask.filter(|_| self.grab.is_some());
        }
        self.peek.or(self.mask.filter(|_| self.grab.is_some() || !self.quiet))
    }

    /// The pointer's press is the editor's: it must not pan the view.
    pub fn is_dragging(&self) -> bool {
        self.grab.is_some()
    }

    /// The selected part.
    pub fn current<'a>(&self, masks: &'a [Mask]) -> Option<&'a Part> {
        masks.get(self.mask?)?.parts.get(self.part)
    }

    /// A press paints.
    pub fn painting(&self, masks: &[Mask]) -> bool {
        self.armed.is_none() && self.current(masks).is_some_and(|p| p.shape.kind() == Kind::Brush)
    }

    /// Takes the tool for a `kind` of shape; one that needs no place on the photo is made at once (true).
    pub(crate) fn begin(&mut self, masks: &mut Vec<Mask>, kind: Kind, target: Target) -> bool {
        self.armed = None;
        if target == Target::New && masks.len() >= MAX {
            return false;
        }
        if kind.is_placed() {
            self.armed = Some((kind, target));
            return false;
        }
        let shape = match kind {
            Kind::Brush => Shape::Brush { strokes: Vec::new() },
            Kind::Ai(what) => Shape::Ai { what, grow: 0.0, feather: 0.0 },
            _ => Shape::Luminance { low: 60.0, high: 100.0, feather: 20.0 },
        };
        self.brush.erase = false;
        self.put(masks, shape, target);
        self.quiet = false;
        true
    }

    /// `shape` where `target` says, selected.
    fn put(&mut self, masks: &mut Vec<Mask>, shape: Shape, target: Target) {
        self.armed = None;
        match (target, self.mask.and_then(|i| masks.get_mut(i))) {
            (Target::Part(mode), Some(f)) => {
                f.parts.push(shape.part(mode));
                self.part = f.parts.len() - 1;
            }
            (Target::Replace, Some(f)) if self.part < f.parts.len() => f.parts[self.part].shape = shape,
            _ => {
                masks.push(Mask::new(shape));
                (self.mask, self.part) = (Some(masks.len() - 1), 0);
            }
        }
    }

    /// The pointer pressed at `p`; handles are `tol` around. `lab` reads the source's colour there.
    /// True if the press is the editor's (else it pans the view).
    pub fn press(
        &mut self,
        masks: &mut Vec<Mask>,
        p: Point,
        tol: f32,
        erase: bool,
        lab: impl FnOnce() -> Option<[f32; 3]>,
    ) -> bool {
        self.grab = None; // one whose release never came
        if let Some((kind, target)) = self.armed {
            if kind == Kind::Color {
                self.grab = Some(Grab::Held);
                if let Some(lab) = lab() {
                    let (range, feather) = match self.current(masks).map(|p| &p.shape) {
                        Some(Shape::Color { range, feather, .. }) if target == Target::Replace => (*range, *feather),
                        _ => (25.0, 50.0),
                    };
                    self.put(masks, Shape::Color { lab, range, feather }, target);
                    self.quiet = false;
                }
                return true;
            }
            self.put(masks, drawn(kind, p, p, false), target);
            self.grab = Some(Grab::Draw { kind, from: p });
            self.quiet = false;
            return true;
        }
        if self.painting(masks) {
            let b = self.brush;
            let stroke = Stroke {
                points: vec![p],
                radius: b.radius,
                feather: b.feather,
                flow: b.flow,
                erase: b.erase != erase,
                edges: if b.follow { b.edges } else { 0.0 },
            };
            if let Some(Shape::Brush { strokes }) = self.shape_mut(masks) {
                strokes.push(stroke);
            }
            self.grab = Some(Grab::Stroke);
            return true;
        }
        if let Some((grip, start)) = self.current(masks).and_then(|c| Some((c.shape.hit(p, tol)?, c.shape.clone()))) {
            self.grab = Some(Grab::Shape { grip, start, from: p });
            return true;
        }
        if let Some(i) = self.pin_at(masks, p, tol) {
            self.select(masks, Some(i));
            self.grab = Some(Grab::Held);
            return true;
        }
        false
    }

    /// The pin of a mask other than the selected one at `p`.
    fn pin_at(&self, masks: &[Mask], p: Point, tol: f32) -> Option<usize> {
        (0..masks.len())
            .filter(|&i| Some(i) != self.mask)
            .find(|&i| masks[i].anchor().is_some_and(|a| len(sub(a, p)) <= tol))
    }

    fn shape_mut<'a>(&self, masks: &'a mut [Mask]) -> Option<&'a mut Shape> {
        Some(&mut self.part_mut(masks, self.part)?.shape)
    }

    /// The pointer moved to `p` while pressed; true if a mask changed.
    pub fn motion(&mut self, masks: &mut [Mask], p: Point, snap: bool) -> bool {
        let Some(shape) = self.shape_mut(masks) else { return false };
        match &self.grab {
            Some(Grab::Shape { grip, start, from }) => *shape = start.drag(*grip, *from, p, snap),
            Some(Grab::Draw { kind, from }) => *shape = drawn(*kind, *from, p, snap),
            Some(Grab::Stroke) => {
                let Shape::Brush { strokes } = shape else { return false };
                let Some(s) = strokes.last_mut() else { return false };
                // Points closer than the brush can show are only weight.
                if s.points.last().is_some_and(|l| len(sub(p, *l)) < s.radius * 0.08) {
                    return false;
                }
                s.points.push(p);
            }
            Some(Grab::Held) | None => return false,
        }
        true
    }

    /// The pointer released at `p`; true if it ended a drag.
    pub fn release(&mut self, masks: &mut [Mask], p: Point, tol: f32) -> bool {
        // A click, not a drag: the gradient gets a size to start from.
        if let Some(Grab::Draw { kind, from }) = self.grab
            && len(sub(p, from)) < tol
            && let Some(shape) = self.shape_mut(masks)
        {
            let to = if kind == Kind::Radial { [0.15, 0.15] } else { [0.0, 0.2] };
            *shape = drawn(kind, from, add(from, to), false);
        }
        let was = self.grab.take();
        // One only picked stays shown.
        if !matches!(was, None | Some(Grab::Held)) {
            self.settle(masks);
        }
        was.is_some()
    }

    /// The masks after `m`.
    pub fn apply(&mut self, masks: &mut Vec<Mask>, m: Edit) {
        let e = self;
        let i = e.mask.unwrap_or(usize::MAX);
        match m {
            Edit::Arm(kind, target) => {
                // The tool in hand again: put down.
                if e.armed == Some((kind, target)) {
                    e.armed = None;
                } else {
                    e.begin(masks, kind, target);
                }
            }
            Edit::Select(n) => e.select(masks, Some(n)),
            Edit::On(n, on) => {
                if let Some(f) = masks.get_mut(n) {
                    f.on = on;
                }
            }
            Edit::Rename(text) => {
                if i < masks.len() {
                    masks[i].name = text;
                }
            }
            Edit::Duplicate(n) => {
                let Some(copy) = masks.get(n).filter(|_| masks.len() < MAX).cloned() else { return };
                masks.insert(n + 1, copy);
                e.select(masks, Some(n + 1));
            }
            Edit::Delete(n) => {
                if n >= masks.len() {
                    return;
                }
                masks.remove(n);
                e.peek = None;
                match e.mask {
                    Some(i) if i == n => e.select(masks, None),
                    Some(i) if i > n => e.mask = Some(i - 1),
                    _ => {}
                }
            }
            Edit::DeleteSelected => e.apply(masks, Edit::Delete(i)),
            Edit::Peek(n) => e.peek = n,
            Edit::Show(on) => {
                e.show = on;
                e.quiet = false;
            }
            Edit::Tint(t) => e.tint = t,
            Edit::Part(n) => (e.part, e.armed) = (n.min(masks.get(i).map_or(0, |f| f.parts.len() - 1)), None),
            Edit::Brush(f, v) => match f {
                BrushField::Size => e.brush.set_size(v),
                BrushField::Feather => e.brush.feather = v,
                BrushField::Flow => e.brush.flow = v,
                BrushField::Edges => e.brush.edges = v.clamp(1.0, 100.0),
            },
            Edit::Erase(on) => e.brush.erase = on,
            Edit::Follow(on) => e.brush.follow = on,
            Edit::Amount(v) => e.adjust(masks).into_iter().for_each(|f| f.amount = v),
            Edit::Grain(v) => e.adjust(masks).into_iter().for_each(|f| f.adjust.grain = v.clamp(-100.0, 100.0)),
            Edit::Detail(d, v) => {
                e.adjust(masks).into_iter().for_each(|f| *f.detail.value_mut(d) = v.clamp(d.min(), 100.0))
            }
            Edit::ResetAdjust => {
                e.quiet = true;
                if let Some(f) = masks.get_mut(i) {
                    (f.adjust, f.curves, f.detail) = (Params::default(), neutral_curves(), LocalDetail::default());
                }
            }
            // A shape's control: the overlay shows what it does.
            Edit::PartMode(n, mode) => {
                e.quiet = false;
                e.part_mut(masks, n).into_iter().for_each(|p| p.mode = mode);
            }
            Edit::PartInvert(n, on) => {
                e.quiet = false;
                e.part_mut(masks, n).into_iter().for_each(|p| p.invert = on);
            }
            Edit::PartRemove(n) => {
                (e.part, e.armed, e.quiet) = (0, None, false);
                masks.get_mut(i).into_iter().for_each(|f| f.remove_part(n));
            }
            Edit::Field(field, v) => {
                e.quiet = false;
                e.part_mut(masks, e.part).into_iter().for_each(|p| p.set_field(field, v));
            }
            Edit::ClearBrush => {
                e.quiet = false;
                if let Some(Shape::Brush { strokes }) = e.shape_mut(masks) {
                    strokes.clear();
                }
            }
        }
    }

    /// The selected mask, to adjust: it must not cover what that does, and one switched off would do nothing.
    fn adjust<'a>(&mut self, masks: &'a mut [Mask]) -> Option<&'a mut Mask> {
        let f = masks.get_mut(self.mask?)?;
        (self.quiet, f.on) = (true, true);
        Some(f)
    }

    /// The selected mask's controls and curves, to change.
    pub fn look<'a>(&mut self, masks: &'a mut [Mask]) -> Option<(&'a mut Params, &'a mut [Curve; CURVES])> {
        self.adjust(masks).map(|f| (&mut f.adjust, &mut f.curves))
    }

    /// Part `n` of the selected mask.
    fn part_mut<'a>(&self, masks: &'a mut [Mask], n: usize) -> Option<&'a mut Part> {
        masks.get_mut(self.mask?)?.parts.get_mut(n)
    }

    /// What the pointer does at `p`, as a CSS cursor (None: pans the view).
    pub fn cursor(&self, masks: &[Mask], p: Point, tol: f32) -> Option<&'static str> {
        if self.armed.is_some() {
            return Some("crosshair");
        }
        if self.painting(masks) {
            return Some("none");
        }
        let grip = self.current(masks).and_then(|c| c.shape.hit(p, tol));
        grip.map(Grip::cursor).or_else(|| self.pin_at(masks, p, tol).map(|_| "pointer"))
    }

    /// The preview shows the mask, if it is to be seen.
    pub fn show_mask(&self, params: &mut crate::grade::Params) {
        params.mask_show = self.overlay().map_or(0, |i| i as u32 + 1);
        params.mask_tint = TINTS[self.tint % TINTS.len()];
    }

    /// Off the photo (another tab, before and after): the tool is put down, a drag ends where it is, and an adjusted
    /// mask's overlay goes.
    pub fn leave(&mut self, masks: &[Mask]) {
        (self.armed, self.peek, self.grab) = (None, None, None);
        self.settle(masks);
    }

    /// Escape: puts the tool down, then the selection. False with nothing to put down.
    pub fn escape(&mut self) -> bool {
        if self.armed.take().is_some() {
            return true;
        }
        self.mask.take().is_some()
    }
}

/// The gradient drawn from `from` to `to`: a line, or an ellipse about `from`.
fn drawn(kind: Kind, from: Point, to: Point, snap: bool) -> Shape {
    if kind == Kind::Radial {
        let [a, b] = sub(to, from).map(|v| v.abs().max(MIN_SIZE));
        let radii = if snap { [a.max(b); 2] } else { [a, b] };
        return Shape::Radial { center: from, radii, angle: 0.0, feather: 50.0 };
    }
    Shape::Linear { from, to: end(from, to, snap) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Point, b: Point) -> bool {
        len(sub(a, b)) < 1e-4
    }

    /// Placing, dragging and combining shapes with the pointer, as the front-ends do.
    #[test]
    fn editor_draws_moves_and_paints() {
        let (mut e, mut f) = (Editor::default(), Vec::new());
        assert!(!e.begin(&mut f, Kind::Linear, Target::New) && f.is_empty());
        assert!(e.press(&mut f, [0.2, 0.2], 0.01, false, || None));
        e.motion(&mut f, [0.2, 0.6], false);
        assert_eq!(e.overlay(), Some(0));
        e.release(&mut f, [0.2, 0.6], 0.01);
        assert_eq!(f[0].parts[0].shape, Shape::Linear { from: [0.2, 0.2], to: [0.2, 0.6] });
        // The end, then the whole.
        assert!(e.press(&mut f, [0.2, 0.6], 0.01, false, || None));
        e.motion(&mut f, [0.21, 0.7], true);
        e.release(&mut f, [0.21, 0.7], 0.01);
        let Shape::Linear { from, to } = f[0].parts[0].shape else { panic!() };
        assert!(near(from, [0.2, 0.2]) && (to[0] - 0.2).abs() < 1e-4, "{to:?}");
        // Elsewhere: not ours.
        assert!(!e.press(&mut f, [0.8, 0.9], 0.01, false, || None));
        // A brush subtracted from it, painted at once.
        assert!(e.begin(&mut f, Kind::Brush, Target::Part(Mode::Subtract)));
        assert!(e.press(&mut f, [0.5, 0.5], 0.01, false, || None));
        assert!(e.motion(&mut f, [0.6, 0.5], false) && !e.motion(&mut f, [0.6001, 0.5], false));
        e.release(&mut f, [0.6, 0.5], 0.01);
        assert_eq!((f.len(), f[0].parts.len(), f[0].parts[1].mode), (1, 2, Mode::Subtract));
        f[0].remove_part(0);
        assert_eq!((f[0].parts.len(), f[0].parts[0].mode), (1, Mode::Add));
        e.validate(&f);
        assert_eq!(e.part, 0);
        e.validate(&[]);
        assert_eq!(e.mask, None);
    }

    /// Adjusting a mask that is switched off switches it on: its sliders would seem broken.
    #[test]
    fn adjusting_switches_a_mask_on() {
        let (mut e, mut masks) = (Editor::default(), Vec::new());
        e.apply(&mut masks, Edit::Arm(Kind::Luminance, Target::New));
        for edit in [Edit::Detail(DetailField::DeblurFocus, 50.0), Edit::Grain(10.0), Edit::Amount(80.0)] {
            e.apply(&mut masks, Edit::On(0, false));
            e.apply(&mut masks, edit);
            assert!(masks[0].on);
        }
        assert_eq!(details(&masks).len(), 1);
        e.apply(&mut masks, Edit::On(0, false));
        assert!(e.look(&mut masks).is_some() && masks[0].on);
    }

    /// The overlay shows the mask being made and gets out of the way of the adjustments.
    #[test]
    fn overlay_yields_to_adjustments() {
        let (mut e, mut f) = (Editor::default(), Vec::new());
        e.begin(&mut f, Kind::Brush, Target::New);
        assert_eq!(e.overlay(), Some(0));
        e.look(&mut f).expect("selected").0.exposure = 1.0;
        assert_eq!(e.overlay(), None);
        e.press(&mut f, [0.5, 0.5], 0.01, false, || None);
        assert_eq!(e.overlay(), Some(0));
        e.release(&mut f, [0.5, 0.5], 0.01);
        assert_eq!(e.overlay(), None);
        e.select(&f, Some(0));
        assert_eq!(e.overlay(), Some(0));
        e.look(&mut f).expect("selected").0.exposure = 0.5;
        assert_eq!(e.overlay(), None);
        e.peek = Some(0);
        assert_eq!(e.overlay(), Some(0));
        e.show = false;
        assert_eq!(e.overlay(), None);
        e.press(&mut f, [0.5, 0.5], 0.01, false, || None);
        assert_eq!(e.overlay(), Some(0));
    }

    /// A mask picked shows by touch, from the list or its pin, and is easily put away.
    #[test]
    fn a_picked_mask_shows_without_getting_in_the_way() {
        let adjusted = |x| {
            let shape = Shape::Radial { center: [x, 0.5], radii: [0.1, 0.1], angle: 0.0, feather: 50.0 };
            Mask { adjust: Params { exposure: 1.0, ..Default::default() }, ..Mask::new(shape) }
        };
        let (mut e, mut f) = (Editor::default(), vec![adjusted(0.2), adjusted(0.8)]);
        // Its pin, touched and let go.
        assert!(e.press(&mut f, [0.8, 0.5], 0.01, false, || None));
        assert!(e.release(&mut f, [0.8, 0.5], 0.01));
        assert_eq!(e.overlay(), Some(1));
        // Picked again: away, and back.
        e.apply(&mut f, Edit::Select(1));
        assert_eq!(e.overlay(), None);
        e.apply(&mut f, Edit::Select(1));
        assert_eq!(e.overlay(), Some(1));
        // Another tab, or before and after.
        e.leave(&f);
        assert_eq!(e.overlay(), None);
        // The pointer shows it on its way, and takes it along.
        e.apply(&mut f, Edit::Peek(Some(0)));
        e.apply(&mut f, Edit::Select(0));
        assert_eq!(e.overlay(), Some(0));
        e.apply(&mut f, Edit::Peek(None));
        assert_eq!(e.overlay(), None);
    }

    #[test]
    fn every_grip_of_an_ellipse_follows_the_pointer() {
        let s = Shape::Radial { center: [0.5, 0.4], radii: [0.2, 0.1], angle: 30.0, feather: 50.0 };
        for (grip, at) in s.grips() {
            assert_eq!(s.hit(at, 0.005), Some(grip));
            // Dragged onto itself: unchanged.
            let Shape::Radial { center, radii, angle, feather } = s.drag(grip, at, at, false) else { panic!() };
            assert!(near(center, [0.5, 0.4]) && near(radii, [0.2, 0.1]), "{grip:?}");
            assert!((angle - 30.0).abs() < 1e-3 && (feather - 50.0).abs() < 0.1, "{grip:?} {feather}");
        }
        assert_eq!(s.hit([0.5, 0.75], 0.005), None);
    }

    /// Painting bit by bit is painting at once; erasing takes it back.
    #[test]
    fn strokes_rasterise_incrementally() {
        let stroke = |points: &[Point], erase| Stroke {
            points: points.to_vec(),
            radius: 0.05,
            feather: 50.0,
            flow: 60.0,
            erase,
            edges: 0.0,
        };
        let (a, b, c) = ([0.2, 0.2], [0.4, 0.3], [0.5, 0.6]);
        let steps = [
            vec![stroke(&[a], false)],
            vec![stroke(&[a, b], false)],
            vec![stroke(&[a, b, c], false)],
            vec![stroke(&[a, b, c], false), stroke(&[b], false)],
            vec![stroke(&[a, b, c], false), stroke(&[b, c], false), stroke(&[c], true)],
        ];
        let mut r = Raster::default();
        for (i, s) in steps.iter().enumerate() {
            assert_eq!(r.continues(s, None), i > 0);
            assert!(r.paint(s, None) == Raster::default().paint(s, None), "step {i}");
        }
        let at = |img: &[u8], p: Point| {
            img[(p[1] * BRUSH_RES as f32) as usize * BRUSH_RES + (p[0] * BRUSH_RES as f32) as usize]
        };
        let img = r.paint(&steps[4], None);
        assert_eq!(at(&img, a), 153); // 60%
        assert_eq!(at(&img, b), 214); // twice
        assert_eq!(at(&img, c), 86); // twice, then 60% erased
        assert_eq!(at(&img, [0.8, 0.8]), 0);
        // The last stroke undone, then another painted.
        for s in [&steps[4][..2], &steps[4]] {
            assert!(r.continues(s, None) && r.paint(s, None) == Raster::default().paint(s, None));
        }
        // Further back it starts over.
        assert!(!r.continues(&steps[1], None));
        assert!(r.paint(&steps[1], None) == Raster::default().paint(&steps[1], None));
        assert!(r.paint(&[], None).iter().all(|v| *v == 0));
    }

    /// A brush that follows edges keeps to the side its centre is on, painted bit by bit or at once.
    #[test]
    fn strokes_follow_edges() {
        // A flat sky over a darker, noisy ground.
        let (w, h) = Guide::size((3000, 2000));
        let pixels = (0..w * h)
            .map(|i| {
                let noise = (i % 13 * 7919 % 13) as f32 * 0.004;
                if i / w < h / 2 { [0.5 + noise, 0.7, 0.9, 1.0] } else { [0.3, 0.3 + noise, 0.2, 1.0] }
            })
            .collect();
        let guide = Some(Guide::new(&Photo { width: w, height: h, pixels }, Profile::Standard));
        let edge = h as f32 / 2.0 / w as f32;
        let mut s = Stroke { points: vec![], radius: 0.05, feather: 0.0, flow: 100.0, erase: false, edges: 50.0 };
        let mut r = Raster::default();
        for x in [0.3, 0.4, 0.5] {
            s.points.push([x, edge - 0.02]);
            r.paint(&[s.clone()], guide.as_ref());
        }
        let img = r.paint(&[s.clone()], guide.as_ref());
        assert!(img == Raster::default().paint(&[s.clone()], guide.as_ref()));
        let at =
            |img: &[u8], y: f32| img[(y * BRUSH_RES as f32) as usize * BRUSH_RES + (0.4 * BRUSH_RES as f32) as usize];
        assert_eq!((at(&img, edge - 0.004), at(&img, edge + 0.004)), (255, 0));
        // Not following them, or without the photo, it crosses; another photo starts over.
        assert_eq!(at(&Raster::default().paint(&[s.clone()], None), edge + 0.004), 255);
        assert!(r.holds(&[s.clone()], guide.as_ref()) && !r.holds(&[s], None));
    }

    /// A segment's outline moves out, in, and softens about where it was.
    #[test]
    fn segment_outlines_move() {
        let mut px = vec![0; BRUSH_RES * BRUSH_RES];
        px.as_chunks_mut::<BRUSH_RES>().0[500..900].iter_mut().for_each(|row| row[300..900].fill(255));
        let s = Segment { id: 7, size: (BRUSH_RES, 900), px };
        let mut r = Raster::default();
        let mut at = |grow, feather, x: usize, y: usize| r.outline(&s, grow, feather)[y * BRUSH_RES + x];
        // 100 is 31 pixels.
        assert_eq!([269, 268].map(|x| at(100.0, 0.0, x, 700)), [255, 0]);
        assert_eq!([331, 330].map(|x| at(-100.0, 0.0, x, 700)), [255, 0]);
        assert_eq!([468, 469].map(|y| at(100.0, 0.0, 600, y)), [0, 255]);
        // The photo ends with it: nothing to pull it back from there.
        assert_eq!([899, 900].map(|y| at(-100.0, 80.0, 600, y)), [255, 0]);
        let soft = [250, 290, 299, 310, 450].map(|x| at(0.0, 50.0, x, 700));
        assert!(soft.is_sorted() && soft[0] == 0 && soft[4] == 255 && soft[2].abs_diff(127) < 8, "{soft:?}");
        assert!(r.holds_segment(7, 0.0, 50.0) && !r.holds_segment(7, 0.0, 49.0) && !r.holds(&[], None));
        r.paint(&[], None);
        assert!(!r.holds_segment(7, 0.0, 50.0));
    }

    #[test]
    fn view_maps_back_and_forth() {
        let region = Region { center: [900.0, 500.0], size: [600.0, 400.0], angle: 12.0 };
        let v = View { region, scale: 0.5, canvas: [1200.0, 900.0], long: 2000.0 };
        assert!(near(v.image([600.0, 450.0]), [0.45, 0.25]));
        assert!(len(sub(v.canvas(v.image([200.0, 700.0])), [200.0, 700.0])) < 0.01);
    }

    #[test]
    fn broken_masks_are_refused() {
        let f = Mask::new(Shape::Linear { from: [0.0, 0.0], to: [0.0, f32::NAN] });
        assert!(f.clamped().is_none());
        // One end dragged onto the other.
        let f = Mask::new(drawn(Kind::Linear, [0.7, 0.3], [0.7, 0.3], false));
        assert!(f.clamped().is_some());
        let mut f = Mask::new(Shape::Radial { center: [0.5, 0.5], radii: [0.0, 1.0], angle: 0.0, feather: 300.0 });
        (f.detail.clarity, f.adjust.exposure, f.adjust.saturation) = (900.0, 90.0, 1e6);
        let f = f.clamped().expect("brought into range");
        assert_eq!((f.detail.clarity, f.adjust.exposure, f.adjust.saturation), (100.0, 5.0, 200.0));
        assert!(Mask { parts: Vec::new(), ..f }.clamped().is_none());
    }
}
