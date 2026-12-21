//! Networks as Core ML programs, their weights those of the files the app downloads, in another order:
//!
//! - SAM 3's image encoder on Apple's Neural Engine: the four programs of `models/sam3/coreml`, which
//!   `tools/convert_sam3_coreml.py` makes, run one after the other;
//! - the networks that deblur, in 16 bits for the Neural Engine, and on iPadOS, which has no ONNX Runtime, the others: a
//!   program each, `tools/convert_coreml.py`'s (`deblur::run`, `segment::Net`).

use std::fs;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Mutex;

use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_core_ml::{
    MLComputeUnits, MLDictionaryFeatureProvider, MLFeatureProvider, MLFeatureValue, MLModel, MLModelConfiguration,
    MLModelDescription, MLMultiArray, MLMultiArrayDataType,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, NSURL};
use rayon::prelude::*;

/// Changes with the programs: those made from others are made again.
const VERSION: &str = "1";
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
    /// What its header says it is: 1 for 16-bit floats, 2 for 32-bit ones…
    #[serde(default = "half")]
    kind: u8,
    /// 32-bit floats in the file, 16-bit ones in the program: the Neural Engine's.
    #[serde(default)]
    narrow: bool,
}

fn half() -> u8 {
    1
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
    /// Its bytes, read from `source` (only those it spans).
    fn data(&self, source: &fs::File) -> Option<Vec<u8>> {
        if let Some(hex) = &self.hex {
            return hex.as_bytes().chunks(2).map(|b| u8::from_str_radix(str::from_utf8(b).ok()?, 16).ok()).collect();
        }
        let mut span = vec![0; self.dims.iter().map(|(n, step)| n.saturating_sub(1) * step).sum::<usize>() + 2];
        source.read_exact_at(&mut span, self.src as u64).ok()?;
        let mut out = Vec::with_capacity(self.dims.iter().map(|d| d.0).product::<usize>() * 2);
        gather(&span, 0, &self.dims, &mut out)?;
        if self.narrow {
            let wide: Vec<f32> = bytemuck::pod_collect_to_vec(&out);
            out = wide.into_iter().flat_map(|v| half::f16::from_f32(v).to_le_bytes()).collect();
        }
        Some(out)
    }
}

/// The weights' file `to`: a header of 64 bytes, then each weight after one of its own. A weight at a time: an iPad has
/// no room for all of SAM 3's at once.
fn weights(recipe: &Recipe, source: &fs::File, to: &fs::File) -> Option<()> {
    to.set_len(recipe.size as u64).ok()?;
    let mut head = [0; 64];
    head[..4].copy_from_slice(&(recipe.blobs.len() as u32).to_le_bytes());
    head[4] = 2;
    to.write_all_at(&head, 0).ok()?;
    recipe.blobs.par_iter().try_for_each(|b| {
        let data = b.data(source)?;
        (b.at + 64 + data.len() <= recipe.size).then_some(())?;
        let mut head = [0; 64];
        head[..4].copy_from_slice(&0xdead_beef_u32.to_le_bytes());
        head[4] = b.kind;
        head[8..16].copy_from_slice(&(data.len() as u64).to_le_bytes());
        head[16..24].copy_from_slice(&(b.at as u64 + 64).to_le_bytes());
        to.write_all_at(&head, b.at as u64).ok()?;
        to.write_all_at(&data, b.at as u64 + 64).ok()
    })
}

/// How many programs come with the app in `models/<name>`.
fn shipped_programs(name: &str) -> usize {
    (0..).take_while(|i| crate::segment::shipped(&format!("{name}/{i}.mil")).is_some()).count()
}

/// How many programs of `name` are in `dir`; `None` unless all are, as they come with the app.
fn made(name: &str, dir: &Path) -> Option<usize> {
    let count = shipped_programs(name);
    // Made, and of these programs: one that changed is of another length (else raise VERSION).
    let len = |f: Option<std::path::PathBuf>| f.and_then(|f| fs::metadata(f).ok()).map(|m| m.len());
    let same = |i| {
        len(Some(dir.join(format!("{i}.mlmodelc/model.mil"))))
            == len(crate::segment::shipped(&format!("{name}/{i}.mil")))
    };
    let version = fs::read_to_string(dir.join("version")).is_ok_and(|v| v == VERSION);
    (count > 0 && version && (0..count).all(same)).then_some(count)
}

/// The programs that come with the app in `models/<name>`, with the weights of `source`, in a folder beside it; made if
/// it is not there.
fn programs(source: &Path, name: &str, dir: &Path) -> Result<usize, String> {
    if let Some(count) = made(name, dir) {
        return Ok(count);
    }
    let count = shipped_programs(name);
    if count == 0 {
        return Err(format!("models/{name} is missing"));
    }
    let err = |e: std::io::Error| e.to_string();
    let part = dir.with_extension("part");
    // What a RawVibes that was closed meanwhile left.
    let _ = fs::remove_dir_all(&part);
    let make = || -> Result<(), String> {
        let data = fs::File::open(source).map_err(err)?;
        for i in 0..count {
            let file = |ext: &str| {
                let f = crate::segment::shipped(&format!("{name}/{i}.{ext}"));
                f.ok_or_else(|| format!("models/{name}/{i}.{ext} is missing"))
            };
            let recipe = fs::read(file("json")?).map_err(err)?;
            let recipe: Recipe = serde_json::from_slice(&recipe).map_err(|e| e.to_string())?;
            let to = part.join(format!("{i}.mlmodelc"));
            fs::create_dir_all(to.join("weights")).map_err(err)?;
            let w = fs::File::create(to.join("weights/weight.bin")).map_err(err)?;
            weights(&recipe, &data, &w).ok_or("the programs are not of this model")?;
            fs::copy(file("mil")?, to.join("model.mil")).map_err(err)?;
            fs::copy(file("bin")?, to.join("coremldata.bin")).map_err(err)?;
        }
        fs::write(part.join("version"), VERSION).map_err(err)?;
        let _ = fs::remove_dir_all(dir);
        fs::rename(&part, dir).map_err(err)
    };
    make().inspect_err(|_| drop(fs::remove_dir_all(&part)))?;
    Ok(count)
}

pub(crate) fn text(e: Retained<NSError>) -> String {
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
    let work = || Programs::open(onnx, "sam3/coreml", MLComputeUnits::CPUAndNeuralEngine)?.encode(image);
    // Not what `guarded` refuses: deleting the network, as it says, lets it run again.
    let seen = guarded(onnx, || work().inspect_err(|e| *failed = Some(e.clone())))?;
    let [a, b, c] = seen;
    Ok([a, b, c, positions()])
}

/// `work` with the network of `source`, unless it ended RawVibes the last two times: iPadOS kills an app that asks too
/// much memory, with no error to catch, and the photo left open would run it again at every start. Then it says so
/// instead. Twice, as an app closed from the switcher, or in the background, leaves the same mark. Another build of the
/// app tries again, as does the network downloaded again. One run at a time, so that the mark is the one that did not
/// come back.
pub(crate) fn guarded<T>(source: &Path, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if !cfg!(any(target_os = "ios", test)) {
        return work();
    }
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    struct Mark(std::path::PathBuf);
    impl Drop for Mark {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let mark = Mark(source.with_extension("running"));
    let build = build();
    let before = fs::read_to_string(&mark.0).unwrap_or_default();
    let times = before.lines().filter(|b| *b == build).count();
    if times >= 2 {
        // Kept: not this run's to take away.
        std::mem::forget(mark);
        return Err("it closed RawVibes the last times: delete it in the settings to try again".into());
    }
    let _ = fs::write(&mark.0, format!("{build}\n").repeat(times + 1));
    work()
}

/// This build of the app: when its executable was written.
fn build() -> String {
    let made = std::env::current_exe().and_then(fs::metadata).and_then(|m| m.modified());
    made.map(|t| format!("{t:?}")).unwrap_or_default()
}

/// Programs of a network, loaded.
pub(crate) struct Programs(Vec<Retained<MLModel>>);

impl Programs {
    /// The program the app comes with for the network in `source` (`models/coreml/<its name>`), on `units`.
    pub(crate) fn of(source: &Path, units: MLComputeUnits) -> Result<Self, String> {
        let name = format!("coreml/{}", source.file_stem().and_then(|s| s.to_str()).ok_or("not a model")?);
        Self::open(source, &name, units)
    }

    /// `name`'s programs with the weights of `source` (see [`programs`]); the first time takes a while.
    pub(crate) fn open(source: &Path, name: &str, units: MLComputeUnits) -> Result<Self, String> {
        let dir = source.with_file_name(name.replace('/', "-"));
        // Several may load them at once, on the Neural Engine and on the GPU; one at a time makes them.
        let lock = fs::File::create(dir.with_extension("lock")).map_err(|e| e.to_string())?;
        let count = loop {
            lock.lock_shared().map_err(|e| e.to_string())?;
            if let Some(count) = made(name, &dir) {
                break count;
            }
            lock.unlock().map_err(|e| e.to_string())?;
            // Else another makes them: waited for above, not here, where its load too would be waited for.
            if lock.try_lock().is_ok() {
                programs(source, name, &dir)?;
                lock.unlock().map_err(|e| e.to_string())?;
            }
        };
        let open = || {
            autoreleasepool(|_| {
                // SAFETY: Core ML's, as documented.
                let config = unsafe { MLModelConfiguration::new() };
                unsafe { config.setComputeUnits(units) };
                let open = |i| {
                    let path = dir.join(format!("{i}.mlmodelc"));
                    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().ok_or("not a UTF-8 path")?));
                    unsafe { MLModel::modelWithContentsOfURL_configuration_error(&url, &config) }.map_err(text)
                };
                (0..count).map(open).collect::<Result<_, String>>().map(Self)
            })
        };
        open().inspect_err(|_| {
            // Made again next time, unless another is loading them.
            if lock.unlock().is_ok() && lock.try_lock().is_ok() {
                let _ = fs::remove_dir_all(&dir);
            }
        })
    }

    /// `outputs` of the first program, from those of `inputs` it takes: (name, shape, values).
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pub(crate) fn run(&self, inputs: &[(&str, &[usize], &[f32])], outputs: &[&str]) -> Result<Vec<Vec<f32>>, String> {
        autoreleasepool(|_| {
            // SAFETY: Core ML's, as documented.
            let takes: Retained<MLModelDescription> = unsafe { self.0[0].modelDescription() };
            let takes = unsafe { takes.inputDescriptionsByName() };
            let mut arrays = Vec::new();
            // What the programs compute rather than keep (`tools/convert_coreml.py`, `anchored`).
            let zero: (&str, &[usize], &[f32]) = ("zero", &[1], &[0.0]);
            for (name, shape, values) in inputs.iter().chain([&zero]) {
                if takes.objectForKey(&NSString::from_str(name)).is_some() {
                    arrays.push((*name, array(shape, |to| to.copy_from_slice(values))?));
                }
            }
            let out = predict(&self.0[0], &arrays)?;
            outputs.iter().map(|n| floats(&*get(&out, n)?)).collect()
        })
    }

    fn encode(&self, image: &[f32]) -> Result<[Vec<f32>; 3], String> {
        const SIDE: usize = PATCHES * PATCH;
        const CHANNELS: usize = 3 * PATCH * PATCH;
        assert_eq!(image.len(), 3 * SIDE * SIDE);
        autoreleasepool(|_| {
            let mut x = array(&[1, CHANNELS, PATCHES, PATCHES], |to| {
                for (i, o) in to.iter_mut().enumerate() {
                    let (c, p) = (i / (PATCHES * PATCHES), i % (PATCHES * PATCHES));
                    let (plane, dy, dx) = (c / (PATCH * PATCH), c / PATCH % PATCH, c % PATCH);
                    let (y, x) = (p / PATCHES * PATCH + dy, p % PATCHES * PATCH + dx);
                    *o = image[(plane * SIDE + y) * SIDE + x];
                }
            })?;
            let (last, first) = self.0.split_last().expect("four programs");
            for m in first {
                x = get(&*predict(m, &[("x", x)])?, "out")?;
            }
            let out = predict(last, &[("x", x)])?;
            let level = |name| floats(&*get(&out, name)?);
            let seen = [level("fpn_0")?, level("fpn_1")?, level("fpn_2")?];
            // It can overflow its 16 bits.
            if seen.iter().flatten().all(|v| v.is_finite()) { Ok(seen) } else { Err("it gave no numbers".into()) }
        })
    }
}

/// A new array of 32-bit floats of `shape`, its values written by `fill`.
fn array(shape: &[usize], fill: impl FnOnce(&mut [f32])) -> Result<Retained<MLMultiArray>, String> {
    let dims: Vec<_> = shape.iter().map(|n| NSNumber::new_usize(*n)).collect();
    let dims = NSArray::from_retained_slice(&dims);
    // SAFETY: a new array of f32, contiguous, that nothing else has yet.
    #[allow(deprecated)]
    unsafe {
        let x = MLMultiArray::initWithShape_dataType_error(MLMultiArray::alloc(), &dims, MLMultiArrayDataType::Float32)
            .map_err(text)?;
        fill(std::slice::from_raw_parts_mut(x.dataPointer().as_ptr().cast::<f32>(), shape.iter().product()));
        Ok(x)
    }
}

fn predict(
    m: &MLModel,
    inputs: &[(&str, Retained<MLMultiArray>)],
) -> Result<Retained<ProtocolObject<dyn MLFeatureProvider>>, String> {
    // SAFETY: Core ML's, as documented.
    unsafe {
        let names: Vec<_> = inputs.iter().map(|(n, _)| NSString::from_str(n)).collect();
        let values: Vec<_> = inputs.iter().map(|(_, x)| MLFeatureValue::featureValueWithMultiArray(x)).collect();
        let names: Vec<&NSString> = names.iter().map(|n| &**n).collect();
        let values: Vec<&AnyObject> = values.iter().map(|v| -> &AnyObject { v }).collect();
        let inputs = NSDictionary::from_slices(&names, &values);
        let new = MLDictionaryFeatureProvider::alloc();
        let inputs = MLDictionaryFeatureProvider::initWithDictionary_error(new, &inputs).map_err(text)?;
        m.predictionFromFeatures_error(ProtocolObject::from_ref(&*inputs)).map_err(text)
    }
}

fn get(out: &ProtocolObject<dyn MLFeatureProvider>, name: &str) -> Result<Retained<MLMultiArray>, String> {
    // SAFETY: plain getters.
    let v = unsafe { out.featureValueForName(&NSString::from_str(name)).and_then(|v| v.multiArrayValue()) };
    v.ok_or_else(|| format!("Core ML gave no {name}"))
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
    fn what_ended_the_app_is_not_run_again() {
        let source = std::env::temp_dir().join(format!("rawvibes-guard-{}.onnx", std::process::id()));
        assert_eq!(guarded(&source, || Ok(1)), Ok(1));
        // As runs that never came back leave it: once may be the user closing the app.
        let left = |times| fs::write(source.with_extension("running"), format!("{}\n", build()).repeat(times)).unwrap();
        left(1);
        assert_eq!(guarded(&source, || Ok(1)), Ok(1));
        left(1);
        guarded(&source, || {
            assert_eq!(fs::read_to_string(source.with_extension("running")).unwrap().lines().count(), 2);
            Ok(())
        })
        .unwrap();
        left(2);
        assert!(guarded(&source, || Ok(1)).is_err());
        fs::write(source.with_extension("running"), "another build").unwrap();
        assert_eq!(guarded(&source, || Ok(2)), Ok(2));
        assert!(!source.with_extension("running").exists());
    }

    #[test]
    fn weights_are_gathered_by_strides() {
        let dir = std::env::temp_dir().join(format!("rawvibes-coreml-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("onnx"), (0..12).collect::<Vec<u8>>()).unwrap();
        let onnx = fs::File::open(dir.join("onnx")).unwrap();
        // Two rows of three, transposed, then a literal.
        let transposed = Blob { at: 64, src: 0, dims: vec![(3, 2), (2, 6)], hex: None, kind: 1, narrow: false };
        assert_eq!(transposed.data(&onnx).unwrap(), [0, 1, 6, 7, 2, 3, 8, 9, 4, 5, 10, 11]);
        let literal = Blob { at: 192, src: 0, dims: vec![], hex: Some("0aff".into()), kind: 2, narrow: false };
        assert_eq!(literal.data(&onnx).unwrap(), [10, 255]);
        let out = fs::File::options().read(true).write(true).create(true).truncate(true).open(dir.join("w")).unwrap();
        weights(&Recipe { size: 320, blobs: vec![transposed, literal] }, &onnx, &out).unwrap();
        let w = fs::read(dir.join("w")).unwrap();
        assert_eq!((w[0], w[4], w[64], w[68], w[72], w[80]), (2, 2, 0xef, 1, 12, 128));
        assert_eq!((w[128..131].to_vec(), w[196], w[256..258].to_vec()), (vec![0, 1, 6], 2, vec![10, 255]));
        let one = 1f32.to_le_bytes().iter().chain(&(-2f32).to_le_bytes()).copied().collect::<Vec<u8>>();
        fs::write(dir.join("f32"), &one).unwrap();
        let narrowed = Blob { at: 0, src: 0, dims: vec![(4, 2)], hex: None, kind: 1, narrow: true };
        assert_eq!(narrowed.data(&fs::File::open(dir.join("f32")).unwrap()).unwrap(), [0x00, 0x3c, 0x00, 0xc0]);
        assert!(Blob { at: 0, src: 10, dims: vec![(2, 2)], hex: None, kind: 1, narrow: false }.data(&onnx).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
