//! SAM 3's image encoder on Apple's Neural Engine: the four programs of `models/sam3/coreml`, which
//! `tools/convert_sam3_coreml.py` makes, run one after the other. Their weights are the ONNX file's, in another order.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_core_ml::{
    MLComputeUnits, MLDictionaryFeatureProvider, MLFeatureProvider, MLFeatureValue, MLModel, MLModelConfiguration,
    MLMultiArray, MLMultiArrayDataType,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSURL};
use rayon::prelude::*;

/// Changes with the programs: those made from others are made again.
const VERSION: &str = "1";
const PROGRAMS: usize = 4;
/// Patches of the photo along a side, and pixels along a patch's.
const PATCHES: usize = 72;
const PATCH: usize = 14;

#[derive(serde::Deserialize)]
struct Recipe {
    size: usize,
    blobs: Vec<Blob>,
}

/// A weight at `at` in the weights' file: what is at `src` in the ONNX file, `dims` (count, bytes apart) of it.
#[derive(serde::Deserialize)]
struct Blob {
    at: usize,
    #[serde(default)]
    src: usize,
    #[serde(default)]
    dims: Vec<(usize, usize)>,
    hex: Option<String>,
}

/// The 16-bit values of `dims` from `src` on.
fn gather(onnx: &[u8], src: usize, dims: &[(usize, usize)], out: &mut Vec<u8>) -> Option<()> {
    match dims {
        [] => out.extend_from_slice(onnx.get(src..src + 2)?),
        [(n, 2)] => out.extend_from_slice(onnx.get(src..src + 2 * n)?),
        [(n, step), rest @ ..] => (0..*n).try_for_each(|i| gather(onnx, src + i * step, rest, out))?,
    }
    Some(())
}

impl Blob {
    fn data(&self, onnx: &[u8]) -> Option<Vec<u8>> {
        if let Some(hex) = &self.hex {
            return hex.as_bytes().chunks(2).map(|b| u8::from_str_radix(str::from_utf8(b).ok()?, 16).ok()).collect();
        }
        let mut out = Vec::with_capacity(self.dims.iter().map(|d| d.0).product::<usize>() * 2);
        gather(onnx, self.src, &self.dims, &mut out)?;
        Some(out)
    }
}

/// The weights' file: a header of 64 bytes, then each weight after one of its own.
fn weights(recipe: &Recipe, onnx: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0; recipe.size];
    out[..4].copy_from_slice(&(recipe.blobs.len() as u32).to_le_bytes());
    out[4] = 2;
    let blobs: Vec<_> = recipe.blobs.par_iter().map(|b| b.data(onnx)).collect::<Option<_>>()?;
    for (b, data) in recipe.blobs.iter().zip(blobs) {
        let to = out.get_mut(b.at..b.at + 64 + data.len())?;
        to[..4].copy_from_slice(&0xdead_beef_u32.to_le_bytes());
        to[4] = 1;
        to[8..16].copy_from_slice(&(data.len() as u64).to_le_bytes());
        to[16..24].copy_from_slice(&(b.at as u64 + 64).to_le_bytes());
        to[64..].copy_from_slice(&data);
    }
    Some(out)
}

/// The folder of the programs with their weights, made if it is not there; one caller at a time.
fn programs(onnx: &Path) -> Result<PathBuf, String> {
    let dir = onnx.with_file_name("sam3-coreml");
    if fs::read_to_string(dir.join("version")).is_ok_and(|v| v == VERSION) {
        return Ok(dir);
    }
    let err = |e: std::io::Error| e.to_string();
    let part = onnx.with_file_name("sam3-coreml.part");
    // What a RawVibes that was closed meanwhile left.
    let _ = fs::remove_dir_all(&part);
    let make = || -> Result<(), String> {
        let data = fs::read(onnx).map_err(err)?;
        for i in 0..PROGRAMS {
            let file = |ext: &str| {
                let f = crate::segment::shipped(&format!("sam3/coreml/{i}.{ext}"));
                f.ok_or_else(|| format!("models/sam3/coreml/{i}.{ext} is missing"))
            };
            let recipe = fs::read(file("json")?).map_err(err)?;
            let recipe: Recipe = serde_json::from_slice(&recipe).map_err(|e| e.to_string())?;
            let to = part.join(format!("{i}.mlmodelc"));
            fs::create_dir_all(to.join("weights")).map_err(err)?;
            let w = weights(&recipe, &data).ok_or("the programs are not of this model")?;
            fs::write(to.join("weights/weight.bin"), w).map_err(err)?;
            fs::copy(file("mil")?, to.join("model.mil")).map_err(err)?;
            fs::copy(file("bin")?, to.join("coremldata.bin")).map_err(err)?;
        }
        fs::write(part.join("version"), VERSION).map_err(err)?;
        let _ = fs::remove_dir_all(&dir);
        fs::rename(&part, &dir).map_err(err)
    };
    make().inspect_err(|_| drop(fs::remove_dir_all(&part)))?;
    Ok(dir)
}

fn text(e: Retained<NSError>) -> String {
    e.localizedDescription().to_string()
}

/// The values of `a`, whose rows the Neural Engine pads.
fn floats(a: &MLMultiArray) -> Result<Vec<f32>, String> {
    // SAFETY: plain getters.
    let (kind, shape, strides) = unsafe { (a.dataType(), a.shape(), a.strides()) };
    let dims: Vec<(usize, usize)> =
        shape.iter().zip(strides.iter()).map(|(n, s)| (n.as_usize(), s.as_usize())).collect();
    let Some((&(width, 1), outer)) = dims.split_last().filter(|_| kind == MLMultiArrayDataType::Float32) else {
        return Err("Core ML gave no rows of 32-bit floats".into());
    };
    let rows = outer.iter().fold(vec![0], |at, (n, step)| {
        at.iter().flat_map(|a| (0..*n).map(move |i| a + i * step)).collect::<Vec<usize>>()
    });
    // SAFETY: Core ML's array has `width` f32 in a row at each of `rows`, as long as `a` lives.
    #[allow(deprecated)]
    let row = |at: usize| unsafe { std::slice::from_raw_parts(a.dataPointer().as_ptr().cast::<f32>().add(at), width) };
    let mut out = Vec::with_capacity(rows.len() * width);
    rows.into_iter().for_each(|at| out.extend_from_slice(row(at)));
    Ok(out)
}

/// What SAM 3's decoder takes of `image`, 1008 × 1008, a plane a channel: `fpn_0`, `fpn_1`, `fpn_2` and `pos_2`.
/// The first time takes a minute: the programs are made from the `onnx` file, and macOS compiles them and keeps that.
pub(crate) fn encode(onnx: &Path, image: &[f32]) -> Result<[Vec<f32>; 4], String> {
    // What failed once is not tried again until the next start: it writes 880 MB.
    static FAILED: Mutex<Option<String>> = Mutex::new(None);
    let mut failed = FAILED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(why) = &*failed {
        return Err(why.clone());
    }
    let load = || -> Result<Encoder, String> {
        // One RawVibes at a time.
        let lock = fs::File::create(onnx.with_file_name("sam3-coreml.lock")).map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        let dir = programs(onnx)?;
        // Made again next time.
        Encoder::open(&dir).inspect_err(|_| drop(fs::remove_dir_all(&dir)))
    };
    let seen = load().and_then(|e| e.run(image)).inspect_err(|e| *failed = Some(e.clone()))?;
    let [a, b, c] = seen;
    Ok([a, b, c, positions()])
}

struct Encoder(Vec<Retained<MLModel>>);

impl Encoder {
    fn open(dir: &Path) -> Result<Self, String> {
        autoreleasepool(|_| {
            // SAFETY: Core ML's, as documented.
            let config = unsafe { MLModelConfiguration::new() };
            unsafe { config.setComputeUnits(MLComputeUnits::CPUAndNeuralEngine) };
            let open = |i| {
                let path = dir.join(format!("{i}.mlmodelc"));
                let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().ok_or("not a UTF-8 path")?));
                unsafe { MLModel::modelWithContentsOfURL_configuration_error(&url, &config) }.map_err(text)
            };
            (0..PROGRAMS).map(open).collect::<Result<_, String>>().map(Self)
        })
    }

    fn run(&self, image: &[f32]) -> Result<[Vec<f32>; 3], String> {
        const SIDE: usize = PATCHES * PATCH;
        const CHANNELS: usize = 3 * PATCH * PATCH;
        assert_eq!(image.len(), 3 * SIDE * SIDE);
        autoreleasepool(|_| {
            let shape = [1, CHANNELS, PATCHES, PATCHES].map(NSNumber::new_usize);
            let shape = NSArray::from_retained_slice(&shape);
            // SAFETY: a new array of f32, contiguous, that nothing else has yet.
            #[allow(deprecated)]
            let mut x = unsafe {
                let kind = MLMultiArrayDataType::Float32;
                let x =
                    MLMultiArray::initWithShape_dataType_error(MLMultiArray::alloc(), &shape, kind).map_err(text)?;
                let n = CHANNELS * PATCHES * PATCHES;
                let to = std::slice::from_raw_parts_mut(x.dataPointer().as_ptr().cast::<f32>(), n);
                for (i, o) in to.iter_mut().enumerate() {
                    let (c, p) = (i / (PATCHES * PATCHES), i % (PATCHES * PATCHES));
                    let (plane, dy, dx) = (c / (PATCH * PATCH), c / PATCH % PATCH, c % PATCH);
                    let (y, x) = (p / PATCHES * PATCH + dy, p % PATCHES * PATCH + dx);
                    *o = image[(plane * SIDE + y) * SIDE + x];
                }
                x
            };
            let (last, first) = self.0.split_last().expect("four programs");
            let run = |m: &MLModel, x: &MLMultiArray| -> Result<_, String> {
                // SAFETY: Core ML's, as documented.
                unsafe {
                    let value = MLFeatureValue::featureValueWithMultiArray(x);
                    let value: &AnyObject = &value;
                    let inputs = NSDictionary::from_slices(&[&*NSString::from_str("x")], &[value]);
                    let new = MLDictionaryFeatureProvider::alloc();
                    let inputs = MLDictionaryFeatureProvider::initWithDictionary_error(new, &inputs).map_err(text)?;
                    m.predictionFromFeatures_error(ProtocolObject::from_ref(&*inputs)).map_err(text)
                }
            };
            let get = |out: &ProtocolObject<dyn MLFeatureProvider>, name: &str| {
                // SAFETY: as above.
                let v = unsafe { out.featureValueForName(&NSString::from_str(name)).and_then(|v| v.multiArrayValue()) };
                v.ok_or_else(|| format!("Core ML gave no {name}"))
            };
            for m in first {
                x = get(&*run(m, &x)?, "out")?;
            }
            let out = run(last, &x)?;
            let level = |name| floats(&*get(&out, name)?);
            let seen = [level("fpn_0")?, level("fpn_1")?, level("fpn_2")?];
            // It can overflow its 16 bits.
            if seen.iter().flatten().all(|v| v.is_finite()) { Ok(seen) } else { Err("it gave no numbers".into()) }
        })
    }
}

/// `pos_2`, where each patch is: sines and cosines of y, then of x.
fn positions() -> Vec<f32> {
    let n = PATCHES;
    (0..256 * n * n)
        .map(|i| {
            let (c, y, x) = (i / (n * n), i / n % n, i % n);
            let at = if c < 128 { y } else { x };
            let angle = (at + 1) as f32 / (n as f32 + 1e-6) * std::f32::consts::TAU;
            let angle = angle / 10000f32.powf((c % 128 / 2 * 2) as f32 / 128.0);
            if c % 2 == 0 { angle.sin() } else { angle.cos() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_are_gathered_by_strides() {
        let onnx: Vec<u8> = (0..12).collect();
        // Two rows of three, transposed, then a literal.
        let transposed = Blob { at: 64, src: 0, dims: vec![(3, 2), (2, 6)], hex: None };
        assert_eq!(transposed.data(&onnx).unwrap(), [0, 1, 6, 7, 2, 3, 8, 9, 4, 5, 10, 11]);
        let literal = Blob { at: 192, src: 0, dims: vec![], hex: Some("0aff".into()) };
        assert_eq!(literal.data(&onnx).unwrap(), [10, 255]);
        let w = weights(&Recipe { size: 320, blobs: vec![transposed, literal] }, &onnx).unwrap();
        assert_eq!((w[0], w[4], w[64], w[72], w[80], w[128..131].to_vec()), (2, 2, 0xef, 12, 128, vec![0, 1, 6]));
        assert!(Blob { at: 0, src: 10, dims: vec![(2, 2)], hex: None }.data(&onnx).is_none());
    }
}
