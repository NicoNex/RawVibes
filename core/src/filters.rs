//! Filters: adjustments limited to a part of the photo (gradients, brush strokes, tonal and colour
//! ranges), and the pointer tools that place them, shared by the front-ends.
//!
//! Points are in image units: pixels of the oriented, uncropped photo over its long side. A crop,
//! a straighten or another resolution leaves a filter on its subject. A filter adds its adjustments
//! to the grade's own controls, weighted by its mask, so overlapping filters add up without
//! clipping in between. `grade.wgsl` evaluates the masks per pixel; brush strokes are rasterised here.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::photo::Photo;
use crate::profiles::Profile;
use crate::view::{Region, Zoom};

type Point = [f32; 2];

/// What a filter changes, in the units of the grade's controls (`hue` in degrees).
/// The order is that of `struct Local` in `grade.wgsl`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adjust {
    pub temperature: f32,
    pub tint: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub hue: f32,
}

/// The controls of [`Adjust`] with their range either side of 0, in its field order.
pub const ADJUST_RANGE: [f32; 11] = [100.0, 100.0, 5.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 180.0];

impl Adjust {
    pub fn values(&self) -> [f32; 11] {
        let a = self;
        [
            a.temperature,
            a.tint,
            a.exposure,
            a.contrast,
            a.highlights,
            a.shadows,
            a.whites,
            a.blacks,
            a.saturation,
            a.vibrance,
            a.hue,
        ]
    }

    /// Control `i`, in field order.
    pub fn value_mut(&mut self, i: usize) -> &mut f32 {
        match i {
            0 => &mut self.temperature,
            1 => &mut self.tint,
            2 => &mut self.exposure,
            3 => &mut self.contrast,
            4 => &mut self.highlights,
            5 => &mut self.shadows,
            6 => &mut self.whites,
            7 => &mut self.blacks,
            8 => &mut self.saturation,
            9 => &mut self.vibrance,
            _ => &mut self.hue,
        }
    }

    pub fn is_neutral(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    /// Empty: named after its first shape.
    #[serde(default)]
    pub name: String,
    pub on: bool,
    /// Strength of the adjustments, 0–100.
    pub amount: f32,
    /// What its mask is made of, combined in order.
    pub parts: Vec<Part>,
    #[serde(default)]
    pub adjust: Adjust,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Linear,
    Radial,
    Brush,
    Luminance,
    Color,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Linear, Kind::Radial, Kind::Brush, Kind::Luminance, Kind::Color];

    /// Its icon, of those RawVibes bundles.
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Linear => "rawvibes-linear",
            Kind::Radial => "rawvibes-radial",
            Kind::Brush => "rawvibes-brush",
            Kind::Luminance => "rawvibes-tones",
            Kind::Color => "rawvibes-color",
        }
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
}

impl Shape {
    pub fn kind(&self) -> Kind {
        match self {
            Shape::Linear { .. } => Kind::Linear,
            Shape::Radial { .. } => Kind::Radial,
            Shape::Brush { .. } => Kind::Brush,
            Shape::Luminance { .. } => Kind::Luminance,
            Shape::Color { .. } => Kind::Color,
        }
    }

    fn part(self, mode: Mode) -> Part {
        Part { shape: self, mode, invert: false, opacity: 100.0 }
    }

    /// Where the shape is on the photo, if anywhere: its pin.
    fn anchor(&self) -> Option<Point> {
        match self {
            Shape::Linear { from, to } => Some(mid(*from, *to)),
            Shape::Radial { center, .. } => Some(*center),
            Shape::Brush { strokes } => strokes.first().and_then(|s| s.points.first().copied()),
            Shape::Luminance { .. } | Shape::Color { .. } => None,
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
                        let (feather, flow) = (percent(s.feather)?, percent(s.flow)?);
                        Some(Stroke { radius: radius(s.radius)?.min(1.0), feather, flow, ..s })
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
        })
    }
}

impl Filter {
    fn new(shape: Shape) -> Self {
        let parts = vec![shape.part(Mode::Add)];
        Self { name: String::new(), on: true, amount: 100.0, parts, adjust: Adjust::default() }
    }

    /// Takes part `i` out; what is then first starts the mask. The last one stays.
    fn remove_part(&mut self, i: usize) {
        if self.parts.len() > 1 && i < self.parts.len() {
            self.parts.remove(i);
            self.parts[0].mode = Mode::Add;
        }
    }

    /// Where the filter is on the photo: its pin.
    pub fn anchor(&self) -> Option<Point> {
        self.parts.iter().find_map(|p| p.shape.anchor())
    }

    /// A filter read from a file, its values brought into range; `None` if it is broken.
    pub(crate) fn clamped(mut self) -> Option<Self> {
        self.amount = percent(self.amount)?;
        for (i, r) in ADJUST_RANGE.into_iter().enumerate() {
            let v = self.adjust.value_mut(i);
            *v = v.is_finite().then(|| v.clamp(-r, r))?;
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

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// OKLab of a source pixel encoded in `profile`, as `grade.wgsl` sees it before the grade.
pub fn source_lab(rgb: [f32; 3], profile: Profile) -> [f32; 3] {
    crate::lab::to_oklab(crate::lab::convert(profile, Profile::Standard, rgb))
}

// --------------------------------------------------------------------- GPU

/// `filters` as `grade.wgsl` reads them: a header (count, 0…), four vectors a filter (first part,
/// parts, strength; the adjustments), then three a part (kind, mode, invert, opacity; its shape).
/// `layer` gives the raster a brush's strokes are in.
pub(crate) fn pack(filters: &[Filter], mut layer: impl FnMut(&[Stroke]) -> usize) -> Vec<[f32; 4]> {
    let mut out = vec![[filters.len() as f32, 0.0, 0.0, 0.0]];
    let mut first = 1 + 4 * filters.len();
    for f in filters {
        let strength = if f.on { f.amount / 100.0 } else { 0.0 };
        out.push([first as f32, f.parts.len() as f32, strength, 0.0]);
        let mut v = [0.0; 12];
        v[..11].copy_from_slice(&f.adjust.values());
        out.extend(v.as_chunks::<4>().0);
        first += 3 * f.parts.len();
    }
    for p in filters.iter().flat_map(|f| &f.parts) {
        let mode = Mode::ALL.iter().position(|m| *m == p.mode).unwrap_or(0);
        let kind = Kind::ALL.iter().position(|k| *k == p.shape.kind()).unwrap_or(0);
        out.push([kind as f32, mode as f32, p.invert as u32 as f32, p.opacity / 100.0]);
        out.extend(match &p.shape {
            Shape::Linear { from, to } => [[from[0], from[1], to[0], to[1]], [0.0; 4]],
            Shape::Radial { center, radii, angle, feather } => {
                let (s, c) = angle.to_radians().sin_cos();
                [[center[0], center[1], radii[0], radii[1]], [c, s, feather / 100.0, 0.0]]
            }
            Shape::Brush { strokes } => [[layer(strokes) as f32, 0.0, 0.0, 0.0], [0.0; 4]],
            Shape::Luminance { low, high, feather } => [[low / 100.0, high / 100.0, feather / 100.0, 0.0], [0.0; 4]],
            Shape::Color { lab, range, feather } => {
                [[lab[0], lab[1], lab[2], range / 100.0], [feather / 100.0, 0.0, 0.0, 0.0]]
            }
        });
    }
    out
}

/// Side of a brush raster, a byte a pixel over one image unit square. Mirrors `BRUSH_RES` in `grade.wgsl`.
// shortcut: 2048 px over the long side softens a hard brush edge to ~4 px of a 48 MP photo; raise it if that shows.
pub(crate) const BRUSH_RES: usize = 2048;

/// A brush's strokes rasterised, kept so that a stroke being painted only adds its new segments.
#[derive(Default)]
pub(crate) struct Raster {
    strokes: Vec<Stroke>,
    /// The first `done` strokes, and the one after them if there is one (being painted).
    base: Vec<u8>,
    top: Vec<u8>,
    done: usize,
    /// When it was last rendered with.
    pub used: u64,
}

impl Raster {
    pub fn holds(&self, strokes: &[Stroke]) -> bool {
        !self.base.is_empty() && self.strokes == strokes
    }

    /// `strokes` can be made from what is here: more of the last stroke, strokes after it, or the last one undone.
    pub fn continues(&self, strokes: &[Stroke]) -> bool {
        !self.base.is_empty() && strokes.get(..self.done) == Some(&self.strokes[..self.done]) && {
            let more = |s: &Stroke, last: &Stroke| {
                s.points.starts_with(&last.points)
                    && (s.radius, s.feather, s.flow, s.erase) == (last.radius, last.feather, last.flow, last.erase)
            };
            let (now, last) = (strokes.get(self.done), self.strokes.get(self.done));
            now.zip(last).is_none_or(|(s, last)| more(s, last))
        }
    }

    /// The raster of `strokes`, 0–255.
    pub fn paint(&mut self, strokes: &[Stroke]) -> Vec<u8> {
        let mut from = 0;
        if !self.continues(strokes) {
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
            stamp(&mut self.top, &strokes[i], from);
        }
        self.strokes = strokes.to_vec();
        let erase = strokes.last().is_some_and(|s| s.erase);
        self.base.par_iter().zip(&self.top).map(|(&b, &t)| over(b, t, erase)).collect()
    }
}

/// Stroke coverage `t` over `b`: built up, or erased.
fn over(b: u8, t: u8, erase: bool) -> u8 {
    let keep = 255 - t as u32;
    let k = if erase { b as u32 * keep } else { 255 * 255 - (255 - b as u32) * keep };
    ((k + 127) / 255) as u8
}

/// The segments of `s` from point `from` on, into `out`: the strongest coverage where they overlap.
fn stamp(out: &mut [u8], s: &Stroke, from: usize) {
    let points = &s.points[from.min(s.points.len())..];
    let ends: Vec<(Point, Point)> =
        if let [p] = points { vec![(*p, *p)] } else { points.windows(2).map(|w| (w[0], w[1])).collect() };
    let res = BRUSH_RES as f32;
    let (r, flow) = (s.radius * res, s.flow * 2.55);
    // A hard edge still spans a pixel.
    let inner = (r * (1.0 - s.feather / 100.0)).min(r - 1.0);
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

/// A control of the Filters tab, set.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum Edit {
    /// Take the tool for a shape, or put it down.
    Arm(Kind, Target),
    Select(usize),
    On(usize, bool),
    Rename(String),
    Duplicate(usize),
    Delete(usize),
    /// The selected filter, with the Delete key.
    DeleteSelected,
    /// The pointer over a filter in the list.
    Peek(Option<usize>),
    Show(bool),
    Tint(usize),
    Amount(f32),
    Adjust(usize, f32),
    ResetAdjust,
    Part(usize),
    PartMode(usize, Mode),
    PartInvert(usize, bool),
    PartRemove(usize),
    /// A control of the selected part.
    Field(PartField, f32),
    Brush(BrushField, f32),
    Erase(bool),
    ClearBrush,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum PartField {
    Opacity,
    Feather,
    Low,
    High,
    Range,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum BrushField {
    Size,
    Feather,
    Flow,
}

impl Part {
    /// Control `f` of the part, if it has it.
    pub fn field(&self, f: PartField) -> Option<f32> {
        match (f, &self.shape) {
            (PartField::Opacity, _) => Some(self.opacity),
            (PartField::Feather, Shape::Radial { feather, .. })
            | (PartField::Feather, Shape::Luminance { feather, .. })
            | (PartField::Feather, Shape::Color { feather, .. }) => Some(*feather),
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
            | (PartField::Feather, Shape::Color { feather, .. }) => *feather = v,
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
    /// A filter of its own.
    New,
    /// Another part of the selected filter.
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

/// The filter being edited and the tool in hand. The filters themselves live in the grade.
pub struct Editor {
    /// Selected filter and part of it.
    pub filter: Option<usize>,
    pub part: usize,
    /// The shape the next press on the photo makes.
    pub armed: Option<(Kind, Target)>,
    pub brush: Brush,
    /// The mask may be shown at all, and its colour (an index in [`TINTS`]).
    pub show: bool,
    pub tint: usize,
    /// A filter pointed at in the list: its mask shows.
    pub peek: Option<usize>,
    /// An adjustment was changed since the mask was last worked on: it gets out of the way.
    quiet: bool,
    grab: Option<Grab>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            filter: None,
            part: 0,
            armed: None,
            brush: Brush { radius: 0.04, feather: 60.0, flow: 100.0, erase: false },
            show: true,
            tint: 0,
            peek: None,
            quiet: false,
            grab: None,
        }
    }
}

impl Editor {
    /// Another photo, or other filters: nothing selected, the tool settings kept.
    fn reset(&mut self) {
        (self.filter, self.part, self.armed, self.peek, self.grab) = (None, 0, None, None, None);
    }

    /// After the filters changed elsewhere (undo): a selection that is gone is dropped.
    pub fn validate(&mut self, filters: &[Filter]) {
        match self.filter.and_then(|i| filters.get(i)) {
            Some(f) => self.part = self.part.min(f.parts.len() - 1),
            None => self.reset(),
        }
        (self.grab, self.peek) = (None, None);
    }

    pub fn select(&mut self, filters: &[Filter], i: Option<usize>) {
        self.filter = i.filter(|i| *i < filters.len());
        (self.part, self.armed, self.grab) = (0, None, None);
        self.settle(filters);
    }

    /// The mask was just worked on: it stays up until there is an adjustment to look at.
    fn settle(&mut self, filters: &[Filter]) {
        self.quiet = self.filter.and_then(|i| filters.get(i)).is_some_and(|f| !f.adjust.is_neutral());
    }

    /// The filter whose mask to show.
    pub fn overlay(&self) -> Option<usize> {
        if !self.show {
            return None;
        }
        self.peek.or(self.filter.filter(|_| self.grab.is_some() || !self.quiet))
    }

    /// The pointer's press is the editor's: it must not pan the view.
    pub fn is_dragging(&self) -> bool {
        self.grab.is_some()
    }

    /// The selected part.
    pub fn current<'a>(&self, filters: &'a [Filter]) -> Option<&'a Part> {
        filters.get(self.filter?)?.parts.get(self.part)
    }

    /// A press paints.
    pub fn painting(&self, filters: &[Filter]) -> bool {
        self.armed.is_none() && self.current(filters).is_some_and(|p| p.shape.kind() == Kind::Brush)
    }

    /// Takes the tool for a `kind` of shape; one that needs no place on the photo is made at once (true).
    pub(crate) fn begin(&mut self, filters: &mut Vec<Filter>, kind: Kind, target: Target) -> bool {
        self.armed = None;
        if kind.is_placed() {
            self.armed = Some((kind, target));
            return false;
        }
        let shape = match kind {
            Kind::Brush => Shape::Brush { strokes: Vec::new() },
            _ => Shape::Luminance { low: 60.0, high: 100.0, feather: 20.0 },
        };
        self.brush.erase = false;
        self.put(filters, shape, target);
        self.quiet = false;
        true
    }

    /// `shape` where `target` says, selected.
    fn put(&mut self, filters: &mut Vec<Filter>, shape: Shape, target: Target) {
        self.armed = None;
        match (target, self.filter.and_then(|i| filters.get_mut(i))) {
            (Target::Part(mode), Some(f)) => {
                f.parts.push(shape.part(mode));
                self.part = f.parts.len() - 1;
            }
            (Target::Replace, Some(f)) if self.part < f.parts.len() => f.parts[self.part].shape = shape,
            _ => {
                filters.push(Filter::new(shape));
                (self.filter, self.part) = (Some(filters.len() - 1), 0);
            }
        }
    }

    /// The pointer pressed at `p`; handles are `tol` around. `lab` reads the source's colour there.
    /// True if the press is the editor's (else it pans the view).
    pub fn press(
        &mut self,
        filters: &mut Vec<Filter>,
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
                    let (range, feather) = match self.current(filters).map(|p| &p.shape) {
                        Some(Shape::Color { range, feather, .. }) if target == Target::Replace => (*range, *feather),
                        _ => (25.0, 50.0),
                    };
                    self.put(filters, Shape::Color { lab, range, feather }, target);
                    self.quiet = false;
                }
                return true;
            }
            self.put(filters, drawn(kind, p, p, false), target);
            self.grab = Some(Grab::Draw { kind, from: p });
            self.quiet = false;
            return true;
        }
        if self.painting(filters) {
            let b = self.brush;
            let stroke =
                Stroke { points: vec![p], radius: b.radius, feather: b.feather, flow: b.flow, erase: b.erase != erase };
            if let Some(Shape::Brush { strokes }) = self.shape_mut(filters) {
                strokes.push(stroke);
            }
            self.grab = Some(Grab::Stroke);
            return true;
        }
        if let Some((grip, start)) = self.current(filters).and_then(|c| Some((c.shape.hit(p, tol)?, c.shape.clone()))) {
            self.grab = Some(Grab::Shape { grip, start, from: p });
            return true;
        }
        if let Some(i) = self.pin_at(filters, p, tol) {
            self.select(filters, Some(i));
            self.grab = Some(Grab::Held);
            return true;
        }
        false
    }

    /// The pin of a filter other than the selected one at `p`.
    fn pin_at(&self, filters: &[Filter], p: Point, tol: f32) -> Option<usize> {
        (0..filters.len())
            .filter(|&i| Some(i) != self.filter)
            .find(|&i| filters[i].anchor().is_some_and(|a| len(sub(a, p)) <= tol))
    }

    fn shape_mut<'a>(&self, filters: &'a mut [Filter]) -> Option<&'a mut Shape> {
        Some(&mut self.part_mut(filters, self.part)?.shape)
    }

    /// The pointer moved to `p` while pressed; true if a filter changed.
    pub fn motion(&mut self, filters: &mut [Filter], p: Point, snap: bool) -> bool {
        let Some(shape) = self.shape_mut(filters) else { return false };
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
    pub fn release(&mut self, filters: &mut [Filter], p: Point, tol: f32) -> bool {
        // A click, not a drag: the gradient gets a size to start from.
        if let Some(Grab::Draw { kind, from }) = self.grab
            && len(sub(p, from)) < tol
            && let Some(shape) = self.shape_mut(filters)
        {
            let to = if kind == Kind::Radial { [0.15, 0.15] } else { [0.0, 0.2] };
            *shape = drawn(kind, from, add(from, to), false);
        }
        let was = self.grab.take().is_some();
        if was {
            self.settle(filters);
        }
        was
    }

    /// The filters after `m`.
    pub fn apply(&mut self, filters: &mut Vec<Filter>, m: Edit) {
        let e = self;
        let i = e.filter.unwrap_or(usize::MAX);
        match m {
            Edit::Arm(kind, target) => {
                // The tool in hand again: put down.
                if e.armed == Some((kind, target)) {
                    e.armed = None;
                } else {
                    e.begin(filters, kind, target);
                }
            }
            Edit::Select(n) => e.select(filters, Some(n)),
            Edit::On(n, on) => {
                if let Some(f) = filters.get_mut(n) {
                    f.on = on;
                }
            }
            Edit::Rename(text) => {
                if i < filters.len() {
                    filters[i].name = text;
                }
            }
            Edit::Duplicate(n) => {
                let Some(copy) = filters.get(n).cloned() else { return };
                filters.insert(n + 1, copy);
                e.select(filters, Some(n + 1));
            }
            Edit::Delete(n) => {
                if n >= filters.len() {
                    return;
                }
                filters.remove(n);
                e.peek = None;
                match e.filter {
                    Some(i) if i == n => e.select(filters, None),
                    Some(i) if i > n => e.filter = Some(i - 1),
                    _ => {}
                }
            }
            Edit::DeleteSelected => e.apply(filters, Edit::Delete(i)),
            Edit::Peek(n) => e.peek = n,
            Edit::Show(on) => {
                e.show = on;
                e.quiet = false;
            }
            Edit::Tint(t) => e.tint = t,
            Edit::Part(n) => (e.part, e.armed) = (n.min(filters.get(i).map_or(0, |f| f.parts.len() - 1)), None),
            Edit::Brush(f, v) => match f {
                BrushField::Size => e.brush.set_size(v),
                BrushField::Feather => e.brush.feather = v,
                BrushField::Flow => e.brush.flow = v,
            },
            Edit::Erase(on) => e.brush.erase = on,
            // An adjustment: the mask must not cover what it does.
            Edit::Amount(v) => {
                e.quiet = true;
                filters.get_mut(i).into_iter().for_each(|f| f.amount = v);
            }
            Edit::Adjust(k, v) => {
                e.quiet = true;
                filters.get_mut(i).into_iter().for_each(|f| *f.adjust.value_mut(k) = v);
            }
            Edit::ResetAdjust => {
                e.quiet = true;
                filters.get_mut(i).into_iter().for_each(|f| f.adjust = Adjust::default());
            }
            // A mask control: the mask shows what it does.
            Edit::PartMode(n, mode) => {
                e.quiet = false;
                e.part_mut(filters, n).into_iter().for_each(|p| p.mode = mode);
            }
            Edit::PartInvert(n, on) => {
                e.quiet = false;
                e.part_mut(filters, n).into_iter().for_each(|p| p.invert = on);
            }
            Edit::PartRemove(n) => {
                (e.part, e.armed, e.quiet) = (0, None, false);
                filters.get_mut(i).into_iter().for_each(|f| f.remove_part(n));
            }
            Edit::Field(field, v) => {
                e.quiet = false;
                e.part_mut(filters, e.part).into_iter().for_each(|p| p.set_field(field, v));
            }
            Edit::ClearBrush => {
                e.quiet = false;
                if let Some(Shape::Brush { strokes }) = e.shape_mut(filters) {
                    strokes.clear();
                }
            }
        }
    }

    /// Part `n` of the selected filter.
    fn part_mut<'a>(&self, filters: &'a mut [Filter], n: usize) -> Option<&'a mut Part> {
        filters.get_mut(self.filter?)?.parts.get_mut(n)
    }

    /// What the pointer does at `p`, as a CSS cursor (None: pans the view).
    pub fn cursor(&self, filters: &[Filter], p: Point, tol: f32) -> Option<&'static str> {
        if self.armed.is_some() {
            return Some("crosshair");
        }
        if self.painting(filters) {
            return Some("none");
        }
        let grip = self.current(filters).and_then(|c| c.shape.hit(p, tol));
        grip.map(Grip::cursor).or_else(|| self.pin_at(filters, p, tol).map(|_| "pointer"))
    }

    /// The preview shows the mask, if it is to be seen.
    pub fn show_mask(&self, params: &mut crate::grade::Params) {
        params.mask_show = self.overlay().map_or(0, |i| i as u32 + 1);
        params.mask_tint = TINTS[self.tint % TINTS.len()];
    }

    /// Off the photo (another tab): the tool is put down, a drag ends where it is.
    pub fn leave(&mut self) {
        (self.armed, self.peek, self.grab) = (None, None, None);
    }

    /// Escape: puts the tool down, then the selection. False with nothing to put down.
    pub fn escape(&mut self) -> bool {
        if self.armed.take().is_some() {
            return true;
        }
        self.filter.take().is_some()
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
        assert_eq!(e.filter, None);
    }

    /// The overlay shows the mask being made and gets out of the way of the adjustments.
    #[test]
    fn overlay_yields_to_adjustments() {
        let (mut e, mut f) = (Editor::default(), Vec::new());
        e.begin(&mut f, Kind::Brush, Target::New);
        assert_eq!(e.overlay(), Some(0));
        e.apply(&mut f, Edit::Adjust(2, 1.0));
        assert_eq!(e.overlay(), None);
        e.press(&mut f, [0.5, 0.5], 0.01, false, || None);
        assert_eq!(e.overlay(), Some(0));
        e.release(&mut f, [0.5, 0.5], 0.01);
        assert_eq!(e.overlay(), None);
        e.peek = Some(0);
        assert_eq!(e.overlay(), Some(0));
        e.show = false;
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
            assert_eq!(r.continues(s), i > 0);
            assert!(r.paint(s) == Raster::default().paint(s), "step {i}");
        }
        let at = |img: &[u8], p: Point| {
            img[(p[1] * BRUSH_RES as f32) as usize * BRUSH_RES + (p[0] * BRUSH_RES as f32) as usize]
        };
        let img = r.paint(&steps[4]);
        assert_eq!(at(&img, a), 153); // 60%
        assert_eq!(at(&img, b), 214); // twice
        assert_eq!(at(&img, c), 86); // twice, then 60% erased
        assert_eq!(at(&img, [0.8, 0.8]), 0);
        // The last stroke undone, then another painted.
        for s in [&steps[4][..2], &steps[4]] {
            assert!(r.continues(s) && r.paint(s) == Raster::default().paint(s));
        }
        // Further back it starts over.
        assert!(!r.continues(&steps[1]));
        assert!(r.paint(&steps[1]) == Raster::default().paint(&steps[1]));
        assert!(r.paint(&[]).iter().all(|v| *v == 0));
    }

    #[test]
    fn view_maps_back_and_forth() {
        let region = Region { center: [900.0, 500.0], size: [600.0, 400.0], angle: 12.0 };
        let v = View { region, scale: 0.5, canvas: [1200.0, 900.0], long: 2000.0 };
        assert!(near(v.image([600.0, 450.0]), [0.45, 0.25]));
        assert!(len(sub(v.canvas(v.image([200.0, 700.0])), [200.0, 700.0])) < 0.01);
    }

    #[test]
    fn broken_filters_are_refused() {
        let f = Filter::new(Shape::Linear { from: [0.0, 0.0], to: [0.0, f32::NAN] });
        assert!(f.clamped().is_none());
        // One end dragged onto the other.
        let f = Filter::new(drawn(Kind::Linear, [0.7, 0.3], [0.7, 0.3], false));
        assert!(f.clamped().is_some());
        let mut f = Filter::new(Shape::Radial { center: [0.5, 0.5], radii: [0.0, 1.0], angle: 0.0, feather: 300.0 });
        f.adjust.exposure = 90.0;
        let f = f.clamped().expect("brought into range");
        assert_eq!(f.adjust.exposure, 5.0);
        assert!(Filter { parts: Vec::new(), ..f }.clamped().is_none());
    }
}
