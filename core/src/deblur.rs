//! AI deblurring: what a photo would be sharp, by two networks that the ONNX Runtime runs (`segment`), downloaded when
//! first asked for:
//!
//! - motion, the camera's or of what is in the photo: NAFNet (Chen et al. 2022) trained on seven sets of blurred
//!   photos at once, UniMotionDeblur (Mao et al. 2026);
//! - out of focus: LaKDNet (Ruan et al. 2023) trained on light fields and on photos taken at two apertures.
//!
//! They see the photo at full size, in overlapping tiles: at half or a quarter first, where a blur spans as few pixels
//! as in the small photos they learned from, they restored 2–10 dB less (`deblurs_what_it_is_for`).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::develop::Detail;
use crate::photo::{srgb_apply_gamma as encode, srgb_invert_gamma as decode};
use crate::segment::Model;
#[cfg(not(target_os = "ios"))]
use crate::segment::{Net, floats, shipped, tensor};

/// What undoes `Detail::deblur_motion` and `Detail::deblur_focus`.
pub(crate) const MODELS: [Model; 2] = [Model::NafNet, Model::LakdNet];

/// How much of what each of [`MODELS`] restores `d` blends in, 0–1.
pub(crate) fn amounts(d: &Detail) -> [f32; 2] {
    [d.deblur_motion, d.deblur_focus].map(|v| v / 100.0)
}

/// The side of the tile the graphs take (`tools/convert_deblur.py`), and how much of it the next one sees too.
const TILE: usize = 512;
const OVERLAP: usize = 64;
/// The side of an area whose mean colour deblurring keeps: wider than the blurs it undoes.
const AREA: usize = 64;

type Px = [f32; 3];

/// The network, its graph put next to the weights it points into: by the ONNX Runtime, where there is no Neural Engine.
#[cfg(not(target_os = "ios"))]
fn load(model: Model) -> Result<Net, String> {
    let graph = model.path()?.with_extension("onnx");
    let name = graph.file_name().expect("a file").to_string_lossy();
    let ours = shipped(&format!("deblur/{name}")).ok_or(format!("models/deblur/{name} is missing"))?;
    let ours = std::fs::read(ours).map_err(|e| e.to_string())?;
    if std::fs::read(&graph).ok().as_ref() != Some(&ours) {
        std::fs::write(&graph, ours).map_err(|e| e.to_string())?;
    }
    Net::load(graph, true)
}

/// A network: a tile's planes in, the same sharp.
type Tiles = Box<dyn FnMut(Vec<f32>) -> Result<Vec<f32>, String>>;
/// What loads one, on the thread that runs it.
type Load = Box<dyn FnOnce() -> Result<Tiles, String> + Send>;

/// The network, once for each processor to run it on. On Apple silicon its Core ML program, in 16 bits on the Neural
/// Engine, five times as fast as the ONNX Runtime (which an older macOS, before 15, runs instead); on a Mac on the GPU
/// too, which takes what tiles it can meanwhile. An iPad has no memory for both.
fn tiles(model: Model) -> Vec<Load> {
    #[cfg(any(all(target_os = "macos", target_arch = "aarch64"), target_os = "ios"))]
    if objc2::available!(ios = 18.0, macos = 15.0) {
        use objc2_core_ml::MLComputeUnits as Units;
        let on: &[Units] =
            if cfg!(target_os = "ios") { &[Units::All] } else { &[Units::CPUAndNeuralEngine, Units::CPUAndGPU] };
        let load = |units: Units| -> Load {
            Box::new(move || {
                let net = crate::coreml::Programs::of(&model.path()?, units)?;
                Ok(Box::new(move |tile: Vec<f32>| {
                    net.run(&[("image", &[1, 3, TILE, TILE], &tile)], &["sharp"])?
                        .pop()
                        .ok_or("the network gave no photo".into())
                }))
            })
        };
        return on.iter().map(|units| load(*units)).collect();
    }
    vec![Box::new(move || onnx(model))]
}

#[cfg(not(target_os = "ios"))]
fn onnx(model: Model) -> Result<Tiles, String> {
    let mut net = load(model)?;
    Ok(Box::new(move |tile: Vec<f32>| {
        let image = tensor([1, 3, TILE, TILE], tile)?;
        let out = net.run(&[("image", &image)], &["sharp"])?;
        Ok(floats(out.first().ok_or("the network gave no photo")?)?.to_vec())
    }))
}

#[cfg(target_os = "ios")]
fn onnx(_: Model) -> Result<Tiles, String> {
    Err("Core ML is too old here".into())
}

/// `px`, linear balanced camera RGB of `size`, as `model` restores it; `None` once cancelled. `progress` hears the
/// fraction done.
pub(crate) fn run(
    model: Model,
    px: Vec<Px>,
    size: (usize, usize),
    cancel: &AtomicBool,
    progress: &dyn Fn(f32),
) -> Result<Option<Vec<Px>>, String> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let work = || restore(tiles(model), px, size, cancel, progress);
    #[cfg(any(all(target_os = "macos", target_arch = "aarch64"), target_os = "ios"))]
    return crate::coreml::guarded(&model.path()?, work);
    #[cfg(not(any(all(target_os = "macos", target_arch = "aarch64"), target_os = "ios")))]
    work()
}

fn restore(
    nets: Vec<Load>,
    mut px: Vec<Px>,
    (w, h): (usize, usize),
    cancel: &AtomicBool,
    progress: &dyn Fn(f32),
) -> Result<Option<Vec<Px>>, String> {
    let gain = exposure(&px);
    let (xs, ys) = (starts(w), starts(h));
    let (wx, wy) = (weights(&xs, w), weights(&ys, h));
    let seen = |p: &Px| p.map(|v| encode((v * gain).clamp(0.0, 1.0)));
    let tile = |k: usize| -> Vec<Px> {
        let (x0, y0) = (xs[k % xs.len()], ys[k / xs.len()]);
        let at = |i: usize| mirror(y0 + i / TILE, h) * w + mirror(x0 + i % TILE, w);
        (0..TILE * TILE).into_par_iter().map(|i| seen(&px[at(i)])).collect()
    };
    let count = xs.len() * ys.len();
    // What the network adds to what it sees.
    let mut added = vec![[0.0; 3]; px.len()];
    let mut done = 0;
    // The tiles left to take, and how many are not done: a network that fails gives its tile back, and ends.
    let (left, undone) = (Mutex::new((0..count).rev().collect::<Vec<_>>()), AtomicUsize::new(count));
    let tiles = || left.lock().unwrap_or_else(|e| e.into_inner());
    // Each network takes the next tile when it is free; one at a time waits to be added.
    let run = |load: Load, send: std::sync::mpsc::SyncSender<(usize, Vec<Px>, Vec<f32>)>| -> Result<(), String> {
        let mut net = load()?;
        while !cancel.load(Ordering::Relaxed) {
            let next = tiles().pop();
            let Some(k) = next else {
                if undone.load(Ordering::Relaxed) == 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5)); // the other's may come back
                continue;
            };
            let work = || -> Result<_, String> {
                let tile = tile(k);
                let sharp = net((0..3).flat_map(|c| tile.iter().map(move |p| p[c])).collect())?;
                Ok((tile, sharp))
            };
            let result = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("the network failed".into()));
            let (tile, sharp) = result.inspect_err(|_| tiles().push(k))?;
            undone.fetch_sub(1, Ordering::Relaxed);
            if send.send((k, tile, sharp)).is_err() {
                break;
            }
        }
        Ok(())
    };
    let run = &run;
    let failed = std::thread::scope(|scope| {
        let (send, sharpened) = std::sync::mpsc::sync_channel(1);
        let running: Vec<_> = nets
            .into_iter()
            .map(|load| {
                let send = send.clone();
                scope.spawn(move || run(load, send))
            })
            .collect();
        drop(send);
        for (k, tile, sharp) in sharpened {
            let (x0, wx, wy) = (xs[k % xs.len()], &wx[k % xs.len()], &wy[k / xs.len()]);
            added[ys[k / xs.len()] * w..].par_chunks_mut(w).zip(wy).enumerate().for_each(|(y, (row, wy))| {
                for (x, (a, wx)) in row[x0..].iter_mut().zip(wx).enumerate() {
                    let was = tile[y * TILE + x];
                    for c in 0..3 {
                        let v = sharp[(c * TILE + y) * TILE + x] - was[c];
                        // Not a number: nothing.
                        a[c] += if v.is_finite() { wx * wy * v } else { 0.0 };
                    }
                }
            });
            done += 1;
            progress(done as f32 / count as f32);
        }
        running.into_iter().find_map(|t| t.join().unwrap_or_else(|_| Err("the network failed".into())).err())
    });
    if done < count {
        // No network was left to take them.
        return if cancel.load(Ordering::Relaxed) { Ok(None) } else { Err(failed.unwrap_or_default()) };
    }
    // Blur moves light around, no further than its size: sharp or not, an area is as bright and of the same colour.
    let tint = shrink(&added, (w, h));
    px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, p) in row.iter_mut().enumerate() {
            let (was, a, tint) = (seen(p), added[y * w + x], enlarged(&tint, (w, h), x, y));
            for c in 0..3 {
                // Added to the photo: what the network cannot see, the highlights past white, stays.
                let now = decode((was[c] + a[c] - tint[c]).clamp(0.0, 1.0));
                p[c] = (p[c] + (now - decode(was[c])) / gain).max(0.0);
            }
        }
    });
    Ok(Some(px))
}

/// What brings the photo's highlights near white: the networks know photos, not how a RAW was exposed.
fn exposure(px: &[Px]) -> f32 {
    let mut v: Vec<f32> = px.iter().step_by((px.len() / 100_000).max(1)).map(|p| p[0].max(p[1]).max(p[2])).collect();
    let k = v.len() * 99 / 100;
    let high = v.select_nth_unstable_by(k, f32::total_cmp).1;
    (1.0 / *high).clamp(0.25, 64.0)
}

/// Where the tiles over `n` pixels start: the last one ends with them.
fn starts(n: usize) -> Vec<usize> {
    let last = n.saturating_sub(TILE);
    (0..last.div_ceil(TILE - OVERLAP) + 1).map(|i| (i * (TILE - OVERLAP)).min(last)).collect()
}

/// How much each tile's pixels count among `n`: less towards its sides, all the tiles' together 1.
fn weights(starts: &[usize], n: usize) -> Vec<Vec<f32>> {
    let raw = |i: usize| (i + 1).min(TILE - i).min(OVERLAP) as f32;
    let mut sum = vec![0.0; n];
    let each = |at: &usize| (0..TILE.min(n - at)).map(raw).collect::<Vec<_>>();
    let mut out: Vec<Vec<f32>> = starts.iter().map(each).collect();
    for (at, w) in starts.iter().zip(&out) {
        sum[*at..].iter_mut().zip(w).for_each(|(s, w)| *s += w);
    }
    for (at, w) in starts.iter().zip(&mut out) {
        w.iter_mut().zip(&sum[*at..]).for_each(|(w, s)| *w /= s);
    }
    out
}

/// `i` mirrored into 0..n: a photo smaller than a tile.
fn mirror(i: usize, n: usize) -> usize {
    let i = i % (2 * n);
    i.min(2 * n - 1 - i)
}

/// The mean of each [`AREA`] of `img`.
fn shrink(img: &[Px], (w, h): (usize, usize)) -> Vec<Px> {
    let sw = w.div_ceil(AREA);
    let mut out = vec![[0.0; 3]; sw * h.div_ceil(AREA)];
    out.par_chunks_mut(sw).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let (xs, ys) = (x * AREA..(x * AREA + AREA).min(w), y * AREA..(y * AREA + AREA).min(h));
            let n = (xs.len() * ys.len()) as f32;
            for p in ys.flat_map(|y| &img[y * w + xs.start..y * w + xs.end]) {
                (0..3).for_each(|c| o[c] += p[c] / n);
            }
        }
    });
    out
}

/// What [`shrink`] made of an image of `(w, h)`, at its pixel (x, y): bilinear.
fn enlarged(img: &[Px], (w, h): (usize, usize), x: usize, y: usize) -> Px {
    let at = |v: usize, n: usize| {
        let last = n.div_ceil(AREA) - 1;
        let v = ((v as f32 + 0.5) / AREA as f32 - 0.5).clamp(0.0, last as f32);
        (v as usize, (v as usize + 1).min(last), v.fract())
    };
    let ((x0, x1, fx), (y0, y1, fy), sw) = (at(x, w), at(y, h), w.div_ceil(AREA));
    let mix = |a: Px, b: Px, f: f32| -> Px { std::array::from_fn(|c| a[c] + (b[c] - a[c]) * f) };
    let row = |y: usize| mix(img[y * sw + x0], img[y * sw + x1], fx);
    mix(row(y0), row(y1), fy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(f: impl FnMut(Vec<f32>) -> Result<Vec<f32>, String> + Send + 'static) -> Load {
        Box::new(|| Ok(Box::new(f)))
    }

    /// Soft shapes of many sizes, some past white.
    fn scene(w: usize, h: usize) -> Vec<Px> {
        let wave = |x: f32, y: f32, f: f32| 0.5 + 0.5 * ((x * f).sin() * (y * f * 0.8).cos() * 4.0).tanh();
        (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let v = 0.1 * wave(x, y, 0.011) + 0.2 * wave(x, y, 0.07) + 0.15 * wave(y, x, 0.23);
                let light = if (x - 90.0).hypot(y - 80.0) < 12.0 { 3.0 } else { 1.0 };
                [v * light, v * light * 0.8, v * light * 0.6 + 0.02]
            })
            .collect()
    }

    /// PSNR of `a` against `b` as seen, in dB.
    fn psnr(a: &[Px], b: &[Px], white: f32) -> f32 {
        let e = |v: f32| encode((v * white).clamp(0.0, 1.0));
        let sum: f64 = a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| ((e(*a) - e(*b)) as f64).powi(2)).sum();
        -10.0 * (sum / (3 * a.len()) as f64).log10() as f32
    }

    /// Tiles neither move nor scale anything, highlights included, at any size.
    #[test]
    fn a_network_that_does_nothing_changes_nothing() {
        for (w, h) in [(300, 200), (512, 512), (1031, 777)] {
            let px = scene(w, h);
            let out = restore(vec![net(Ok)], px.clone(), (w, h), &AtomicBool::new(false), &|_| {}).unwrap().unwrap();
            let worst = px.iter().flatten().zip(out.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 1e-4, "{w}×{h}: {worst}");
        }
    }

    #[test]
    fn stops_and_tells_how_far_it_is() {
        let said = std::cell::RefCell::new(Vec::new());
        let tell = |f| said.borrow_mut().push(f);
        let px = scene(700, 600);
        assert!(restore(vec![net(Ok)], px.clone(), (700, 600), &AtomicBool::new(true), &tell).unwrap().is_none());
        assert!(said.borrow().is_empty());
        restore(vec![net(Ok)], px, (700, 600), &AtomicBool::new(false), &tell).unwrap().unwrap();
        assert!(said.borrow().is_sorted() && said.borrow().last() == Some(&1.0));
    }

    /// Two networks share the tiles; one that cannot load or fails leaves them to the other. None left is an error.
    #[test]
    fn networks_share_the_tiles() {
        let px = scene(1031, 777);
        let go = |nets| restore(nets, px.clone(), (1031, 777), &AtomicBool::new(false), &|_| {}).map(Option::unwrap);
        let absent = || -> Load { Box::new(|| Err("absent".into())) };
        let fails = || net(|_| Err("full".into()));
        let crashes = || net(|_| panic!("a crash"));
        for nets in [
            vec![net(Ok), net(Ok)],
            vec![absent(), net(Ok)],
            vec![fails(), net(Ok)],
            vec![net(Ok), fails()],
            vec![crashes(), net(Ok)],
        ] {
            let out = go(nets).unwrap();
            let worst = px.iter().flatten().zip(out.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 1e-4, "{worst}");
        }
        // As much on a photo of one tile.
        let small = restore(vec![fails(), net(Ok)], scene(300, 200), (300, 200), &AtomicBool::new(false), &|_| {});
        assert!(small.unwrap().is_some());
        assert_eq!(go(vec![absent()]), Err("absent".into()));
        assert_eq!(go(vec![fails(), fails()]), Err("full".into()));
    }

    /// A network that tints the photo does not get through; what it sharpens does.
    #[test]
    fn colours_stay() {
        let px = scene(700, 600);
        let green = |t: Vec<f32>| {
            let of = |(i, v): (usize, f32)| v + [-0.02, 0.02, -0.01][i / (TILE * TILE)] + 0.05 * (i % 2) as f32 - 0.025;
            Ok(t.into_iter().enumerate().map(of).collect())
        };
        let out = restore(vec![net(green)], px.clone(), (700, 600), &AtomicBool::new(false), &|_| {}).unwrap().unwrap();
        let mean = |px: &[Px], c: usize| px.iter().map(|p| encode(p[c].min(1.0))).sum::<f32>() / px.len() as f32;
        for c in 0..3 {
            assert!((mean(&out, c) - mean(&px, c)).abs() < 0.003, "channel {c}");
        }
        let row = 300 * 700;
        assert!((1..699).all(|x| out[row + x] != px[row + x]), "sharpened");
    }

    /// With the networks downloaded: the Core ML programs, in 16 bits, restore what the ONNX Runtime does.
    #[test]
    #[ignore]
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    fn core_ml_matches_onnx() {
        let px = scene(TILE, TILE);
        let tile: Vec<f32> = (0..3).flat_map(|c| px.iter().map(move |p| encode(p[c].min(1.0)))).collect();
        for (model, name) in MODELS.into_iter().zip(["coreml/nafnet", "coreml/lakdnet"]) {
            let units = objc2_core_ml::MLComputeUnits::All;
            let ours = crate::coreml::Programs::open(&model.path().unwrap(), name, units).unwrap();
            let ours = ours.run(&[("image", &[1, 3, TILE, TILE], &tile)], &["sharp"]).unwrap().remove(0);
            let image = tensor([1, 3, TILE, TILE], tile.clone()).unwrap();
            let theirs = load(model).unwrap().run(&[("image", &image)], &["sharp"]).unwrap();
            let like = crate::segment::tests::alike(&ours, floats(&theirs[0]).unwrap());
            assert!(like > 0.999, "{}: {like}", model.name());
        }
    }

    /// A network that gives nonsense leaves the photo as it was.
    #[test]
    fn what_is_not_a_number_is_left_out() {
        let px = scene(300, 200);
        let broken = |t: Vec<f32>| Ok(vec![f32::NAN; t.len()]);
        let out =
            restore(vec![net(broken)], px.clone(), (300, 200), &AtomicBool::new(false), &|_| {}).unwrap().unwrap();
        assert_eq!(px, out);
    }

    /// The middle of a sharp RAW, at most `w` × `h`, as the networks see it.
    fn photo(file: &str, (w, h): (usize, usize)) -> Vec<Px> {
        let gpu = crate::gpu::Gpu::new().unwrap();
        let raw = crate::raw::read_raw(std::path::Path::new(file)).unwrap();
        let raw = gpu.load_raw(&gpu.demosaiced(std::sync::Arc::new(raw)).unwrap()).unwrap();
        let (pw, ph) = (raw.size().0 as usize, raw.size().1 as usize);
        let px = crate::raw::unpack_level(&gpu.read_whole(&raw, false));
        let (x0, y0) = ((pw - w) / 2, (ph - h) / 2);
        (y0..y0 + h).flat_map(|y| px[y * pw + x0..][..w].to_vec()).collect()
    }

    fn blur(sharp: &[Px], (w, h): (usize, usize), kernel: &[(isize, isize)]) -> Vec<Px> {
        let at = |v: isize, n: usize| v.clamp(0, n as isize - 1) as usize;
        let one = |i: usize| {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            let mut sum = [0.0; 3];
            for (dx, dy) in kernel {
                let p = sharp[at(y + dy, h) * w + at(x + dx, w)];
                (0..3).for_each(|c| sum[c] += p[c] / kernel.len() as f32);
            }
            sum
        };
        (0..w * h).into_par_iter().map(one).collect()
    }

    /// Each network, once downloaded, brings a photo (RAWVIBES_RAW) blurred its way closer to the sharp one:
    /// `cargo test --release -p rawvibes-core deblurs_ -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn deblurs_what_it_is_for() {
        let Ok(file) = std::env::var("RAWVIBES_RAW") else { return eprintln!("no sample, skipped") };
        let size = (2048, 1536);
        let sharp = photo(&file, size);
        let white = exposure(&sharp);
        for r in [4, 8, 14] {
            let shake: Vec<_> = (-r..=r).map(|i| (i, i / 3)).collect();
            let disc = (-r..=r).flat_map(|y| (-r..=r).map(move |x| (x, y))).filter(|(x, y)| x * x + y * y <= r * r);
            for (model, kernel) in MODELS.into_iter().zip([shake, disc.collect()]) {
                let soft = blur(&sharp, size, &kernel);
                let before = psnr(&soft, &sharp, white);
                let start = std::time::Instant::now();
                let out = run(model, soft, size, &AtomicBool::new(false), &|_| {}).unwrap().unwrap();
                let after = psnr(&out, &sharp, white);
                eprintln!("{} {r} px: {before:.2} → {after:.2} dB, {:.1?}", model.name(), start.elapsed());
            }
        }
    }

    /// `RAWVIBES_RAW=<file> RAWVIBES_OUT=<dir>`: the whole photo, then 1:1 crops (RAWVIBES_AT="x,y …", 0–1) as it is |
    /// motion | focus.
    #[test]
    #[ignore]
    fn deblur_crops() {
        use crate::develop::Develop;
        use crate::raw::Sharp;
        use crate::view::Region;
        let (Ok(file), Ok(dir)) = (std::env::var("RAWVIBES_RAW"), std::env::var("RAWVIBES_OUT")) else { return };
        let gpu = crate::gpu::Gpu::new().unwrap();
        let data = crate::raw::read_raw(std::path::Path::new(&file)).unwrap();
        let data = gpu.demosaiced(std::sync::Arc::new(data)).unwrap();
        let mut raw = gpu.load_raw(&data).unwrap();
        let size = (raw.size().0 as usize, raw.size().1 as usize);
        for (i, model) in MODELS.into_iter().enumerate() {
            let start = std::time::Instant::now();
            let px = run(
                model,
                crate::raw::unpack_level(&gpu.read_whole(&raw, false)),
                size,
                &AtomicBool::new(false),
                &|_| {},
            )
            .unwrap()
            .unwrap();
            eprintln!("{} {size:?}: {:.1?}", model.name(), start.elapsed());
            raw.sharp[i] = Some(Sharp { levels: gpu.chain(&data, &px).unwrap(), denoised: false });
        }
        let (fw, fh) = raw.oriented_size();
        let save = |name: &str, r: Region, (w, h): (u32, u32)| {
            let mut img = image::RgbImage::new(3 * w, h);
            for (j, [m, f]) in [[0.0; 2], [100.0, 0.0], [0.0, 100.0]].into_iter().enumerate() {
                let detail = Detail { deblur_motion: m, deblur_focus: f, ..Default::default() };
                let dev = Develop { detail, exposure: raw.camera.baseline_ev, ..Default::default() };
                let p = gpu.develop(&raw, &r, w, h, &dev, crate::profiles::Profile::Standard).unwrap();
                for (i, px) in gpu.read_photo(&p).pixels.iter().enumerate() {
                    let rgb = image::Rgb([0, 1, 2].map(|c| (px[c].clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
                    img.put_pixel(j as u32 * w + i as u32 % w, i as u32 / w, rgb);
                }
            }
            img.save(format!("{dir}/{name}.png")).unwrap();
        };
        save("whole", Region::whole(fw, fh), (640, 640 * fh / fw));
        let at = std::env::var("RAWVIBES_AT").unwrap_or("0.5,0.5".into());
        for (i, at) in at.split(' ').enumerate() {
            let (x, y) = at.split_once(',').unwrap();
            let center = [x.parse::<f32>().unwrap() * fw as f32, y.parse::<f32>().unwrap() * fh as f32];
            save(&format!("crop{i}"), Region { center, size: [640.0; 2], angle: 0.0 }, (640, 640));
        }
    }
}
