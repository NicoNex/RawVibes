//! Film grain: the Boolean model of Newson, Delon & Galerne, "A Stochastic Film Grain Model for
//! Resolution-Independent Rendering" (Computer Graphics Forum, 2017). Grains are opaque disks dropped at
//! random; a tone `u` is the film where they cover a fraction `u` of the surface, so how much a tone varies,
//! and at what scale, follows from the grains alone.
//!
//! Rather than by Monte Carlo at each pixel, the model is drawn once, on a tile that repeats, for a ladder of
//! tones: a grain has the exposure it appears at, so each tone's film is the one before plus some grains, and
//! `grade.wgsl` can go from one to the next. Its mipmaps are the film seen from further away.

use rayon::prelude::*;

use crate::grade::Params;

/// Side of the tile in texels, a mean grain's radius each, and the tones it is drawn for.
pub(crate) const SIDE: usize = 512;
/// Mirrors `GRAIN_TONES` in `grade.wgsl`, minus one.
pub(crate) const TONES: usize = 17;
pub(crate) const MIPS: usize = 7;

/// Points a texel is sampled at, along each side.
const FINE: usize = 4;
/// The densest film drawn, −ln(1 − u): above it only white is left.
const DENSEST: f32 = 4.2;

/// Deterministic uniforms in [0, 1): the same film at every render.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// At each point of the tile, the exposure the first grain covering it appears at; grains of log-normal radius,
/// spread `sigma` about the mean.
fn first_grains(sigma: f32) -> Vec<f32> {
    let n = SIDE * FINE;
    // The mean radius in points, and the mean area: E[r²] = μ² e^σ².
    let mean = FINE as f32;
    let area = std::f32::consts::PI * mean * mean * (sigma * sigma).exp();
    let count = (DENSEST * (n * n) as f32 / area) as usize;
    let mut random = Random(0x67_7261_696e);
    let grains: Vec<[f32; 4]> = (0..count)
        .map(|_| {
            let [x, y, appears, a, b] = std::array::from_fn(|_| random.next());
            let normal = (-2.0 * (1.0 - a).ln()).sqrt() * (std::f32::consts::TAU * b).cos();
            let r = mean * (sigma * normal - sigma * sigma / 2.0).exp();
            [x * n as f32, y * n as f32, r.min(mean * 4.0), appears * DENSEST]
        })
        .collect();
    let mut out = vec![f32::INFINITY; n * n];
    const BAND: usize = 64;
    out.par_chunks_mut(BAND * n).enumerate().for_each(|(band, rows)| {
        let y0 = (band * BAND) as i32;
        for &[x, cy, r, t] in &grains {
            // The tile repeats: a grain over its edge goes on at the other.
            for cy in [cy - n as f32, cy, cy + n as f32] {
                let (top, bottom) = ((cy - r).ceil() as i32, (cy + r).floor() as i32);
                for y in top.max(y0)..=bottom.min(y0 + BAND as i32 - 1) {
                    let half = (r * r - (y as f32 - cy).powi(2)).max(0.0).sqrt();
                    let row = &mut rows[(y - y0) as usize * n..][..n];
                    for x in (x - half).ceil() as i32..=(x + half).floor() as i32 {
                        let o = &mut row[x.rem_euclid(n as i32) as usize];
                        *o = o.min(t);
                    }
                }
            }
        }
    });
    out
}

/// The film's deviation from each tone (0 at 128, 135 a unit): per tone, its mipmaps, one after the other.
/// `roughness` −100…100: grains all alike … of every size.
pub(crate) fn tile(roughness: f32) -> Vec<Vec<Vec<u8>>> {
    let sigma = 0.35 + 0.0035 * roughness.clamp(-100.0, 100.0);
    let first = first_grains(sigma);
    let n = SIDE * FINE;
    (0..TONES)
        .into_par_iter()
        .map(|k| {
            let mut film = vec![0.0f32; SIDE * SIDE];
            // Clear and opaque film have no grain.
            if k > 0 && k < TONES - 1 {
                let exposure = -(1.0 - k as f32 / (TONES - 1) as f32).ln();
                for (i, row) in first.chunks_exact(n).enumerate() {
                    for (o, points) in film[i / FINE * SIDE..][..SIDE].iter_mut().zip(row.as_chunks::<FINE>().0) {
                        *o += points.iter().filter(|t| **t <= exposure).count() as f32;
                    }
                }
                film.iter_mut().for_each(|v| *v /= (FINE * FINE) as f32);
                film = soften(&soften(&film));
                let mean = film.iter().sum::<f32>() / film.len() as f32;
                film.iter_mut().for_each(|v| *v -= mean);
            }
            (0..MIPS)
                .map(|m| {
                    if m > 0 {
                        film = halved(&film, SIDE >> (m - 1));
                    }
                    film.iter().map(|v| (v * 135.0 + 128.0).round().clamp(0.0, 255.0) as u8).collect()
                })
                .collect()
        })
        .collect()
}

/// Blurred ¼ ½ ¼ along the rows, and transposed: twice is both ways (the scanner's optics).
fn soften(film: &[f32]) -> Vec<f32> {
    let at = |x: usize, y: usize| film[y * SIDE + x % SIDE];
    (0..SIDE * SIDE)
        .map(|i| {
            let (x, y) = (i / SIDE, i % SIDE);
            0.5 * at(x, y) + 0.25 * (at(x + 1, y) + at(x + SIDE - 1, y))
        })
        .collect()
}

fn halved(film: &[f32], side: usize) -> Vec<f32> {
    let half = side / 2;
    (0..half * half)
        .map(|i| {
            let j = (i / half) * 2 * side + (i % half) * 2;
            (film[j] + film[j + 1] + film[j + side] + film[j + side + 1]) / 4.0
        })
        .collect()
}

/// Kinds of film to start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Film {
    Fine,
    Standard,
    Fast,
    Pushed,
    Tabular,
    Classic,
    MediumFormat,
    Super16,
}

impl Film {
    pub const ALL: [Film; 8] = [
        Film::Fine,
        Film::Standard,
        Film::Fast,
        Film::Pushed,
        Film::Tabular,
        Film::Classic,
        Film::MediumFormat,
        Film::Super16,
    ];

    /// Amount, size, roughness, colour, shadows, highlights.
    fn values(self) -> [f32; 6] {
        match self {
            Film::Fine => [20.0, -45.0, -20.0, 35.0, 0.0, -20.0],
            Film::Standard => [35.0, -10.0, 0.0, 40.0, 0.0, -10.0],
            Film::Fast => [50.0, 15.0, 15.0, 45.0, 15.0, -10.0],
            Film::Pushed => [75.0, 35.0, 45.0, 50.0, 30.0, 0.0],
            Film::Tabular => [25.0, -30.0, -60.0, 0.0, 0.0, 0.0],
            Film::Classic => [50.0, 10.0, 30.0, 0.0, 10.0, 0.0],
            Film::MediumFormat => [25.0, -70.0, 0.0, 30.0, 0.0, -20.0],
            Film::Super16 => [60.0, 60.0, 10.0, 40.0, 10.0, -20.0],
        }
    }

    /// The grain of `p` in the front-ends' list: none, the films, then any other.
    pub fn index(p: &Params) -> usize {
        let film = || Self::ALL.iter().position(|f| f.values() == p.grain_values());
        if p.grain == 0.0 { 0 } else { film().unwrap_or(Self::ALL.len()) + 1 }
    }

    /// Entry `i` of that list picked; the last one leaves the grain as it is.
    pub fn pick(i: usize, p: &mut Params) {
        match i.checked_sub(1) {
            None => p.set_grain([0.0; 6]),
            Some(i) => Self::ALL.get(i).into_iter().for_each(|f| p.set_grain(f.values())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model's own statistics: each tone keeps its mean at every mip, middle ones vary most, and
    /// grains of more sizes are coarser.
    #[test]
    fn film_follows_the_boolean_model() {
        let t = tile(0.0);
        let spread = |px: &[u8]| {
            let mean = px.iter().map(|v| *v as f32).sum::<f32>() / px.len() as f32;
            let var = px.iter().map(|v| (*v as f32 - mean).powi(2)).sum::<f32>() / px.len() as f32;
            ((mean - 128.0) / 135.0, var.sqrt() / 135.0)
        };
        for tone in t.iter().chain(&tile(100.0)) {
            for mip in &tone[..4] {
                assert!(spread(mip).0.abs() < 0.004, "{:?}", spread(mip));
            }
        }
        let std: Vec<f32> = t.iter().map(|m| spread(&m[0]).1).collect();
        assert!(std[0] == 0.0 && std[TONES - 1] == 0.0);
        assert!(std[8] > std[2] && std[8] > std[15] && (0.1..0.4).contains(&std[8]));
        let far = |t: &[Vec<Vec<u8>>]| spread(&t[8][3]).1;
        assert!(far(&t) < std[8] / 2.0);
        assert!(far(&tile(100.0)) > far(&t) && far(&t) > far(&tile(-100.0)));
    }

    #[test]
    fn films_are_told_apart() {
        let mut p = Params::default();
        for i in (0..=Film::ALL.len()).rev() {
            Film::pick(i, &mut p);
            assert_eq!(Film::index(&p), i);
        }
        assert_eq!(p, Params::default());
        p.grain = 12.0;
        Film::pick(Film::ALL.len() + 1, &mut p);
        assert_eq!((Film::index(&p), p.grain), (Film::ALL.len() + 1, 12.0));
    }
}
