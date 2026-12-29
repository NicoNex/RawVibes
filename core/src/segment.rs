//! AI masks: what in a photo is sky, the subject, a person, … Two networks, run by the ONNX Runtime of the
//! system (or next to the app) on whatever it can use, downloaded when first asked for:
//!
//! - the subject: BiRefNet HR matting (Zheng et al. 2024), an alpha matte at 2048 × 2048;
//! - all else: SAM 3 (Meta 2025), by words. It sees 1008 × 1008 pixels and draws 288 × 288, so it looks at the
//!   whole photo, then closer at the tiles the outline crosses.
//!
//! A phone has not the memory for them: there the subject is RMBG-1.4 (BRIA 2024), at 1024 × 1024, and SAM 3's encoder
//! runs by a graph that needs a sixth of it (`tools/convert_sam3_onnx.py`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

// The ONNX Runtime and curl, which iPadOS has not.
use rayon::prelude::*;
use sha2::{Digest, Sha256};
#[cfg(not(any(target_os = "ios", target_os = "android")))]
use std::{
    io::Read,
    process::{Command, Stdio},
};
#[cfg(not(target_os = "ios"))]
use {
    ort::{
        environment::Environment,
        session::{
            Session,
            builder::{AutoDevicePolicy, GraphOptimizationLevel},
        },
        value::{DynValue, Tensor},
    },
    std::sync::OnceLock,
    std::time::Duration,
};

use crate::develop::Detail;
use crate::masks::{BRUSH_RES, Concept, Guide, unlike, with_long_side};
use crate::photo::Photo;
use crate::profiles::Profile;
use crate::view::{Pyramid, Region};

/// What a concept covers of a photo: a byte a pixel of the brush raster.
pub struct Segment {
    /// Told apart by it.
    pub id: u64,
    /// Of the photo, in the raster's top left corner.
    pub size: (usize, usize),
    pub px: Vec<u8>,
}

impl Segment {
    /// Of nothing in a photo of `size`.
    #[cfg(test)]
    pub(crate) fn filled(value: u8, size: (u32, u32)) -> Self {
        Self::new(vec![value; BRUSH_RES * BRUSH_RES], size)
    }

    fn new(px: Vec<u8>, photo: (u32, u32)) -> Self {
        static IDS: AtomicU64 = AtomicU64::new(1);
        let (w, h) = Guide::size(photo);
        Self { id: IDS.fetch_add(1, Ordering::Relaxed), size: (w as usize, h as usize), px }
    }

    /// It covers something to speak of.
    pub(crate) fn found(&self) -> bool {
        self.px.par_iter().filter(|v| **v > 127).count() > 64
    }
}

// ------------------------------------------------------------------ models

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    BiRefNet,
    /// The subject, on a phone.
    Rmbg,
    Sam3,
    /// Deblurring (`deblur`): of motion, and of what is out of focus.
    NafNet,
    LakdNet,
}

struct File {
    name: &'static str,
    url: &'static str,
    size: u64,
    sha256: &'static str,
}

const BIREFNET: [File; 1] = [File {
    name: "birefnet-hr-matting.onnx",
    url: "https://huggingface.co/PinkPixel/birefnet-hr-matting-onnx/resolve/792518b9d4dfe9793891712677de25e554f948c6/model_fp16.onnx",
    size: 471_320_622,
    sha256: "c0216070c15542b7197bcf13eb3ea07af0fc5595c591037b7c9766c3cc6470f0",
}];

const RMBG: [File; 1] = [File {
    name: "rmbg-1.4.onnx",
    url: "https://huggingface.co/briaai/RMBG-1.4/resolve/da1d078376e6691105a5530a374a010627fc60b5/onnx/model_fp16.onnx",
    size: 88_217_533,
    sha256: "9fdfdb41866d872e0acf4a010c35c1a8547bf0eebe0d1544406bbf1c824cb59d",
}];

const SAM3: [File; 2] = [
    File {
        name: "sam3-encoder.onnx",
        url: "https://huggingface.co/xuckless/pixl-sam3-onnx/resolve/cca349774d14ab6913245305e64d2d9c0817126e/sam3_image_encoder_fp16.onnx",
        size: 908_717_454,
        sha256: "709e68c56ba6c1e40c0cfa3381b06b29fc358b1281c706e02c1ff45d71dead8c",
    },
    File {
        name: "sam3-decoder.onnx",
        url: "https://huggingface.co/xuckless/pixl-sam3-onnx/resolve/cca349774d14ab6913245305e64d2d9c0817126e/sam3_decoder.onnx",
        size: 129_868_227,
        sha256: "f6749e7b7a558ab3b16b0ba75075ebe7086003d86d129f8fa831dea727f01a28",
    },
];

/// Both as their authors publish them: the graphs that read them come with the app (`tools/convert_deblur.py`).
const NAFNET: [File; 1] = [File {
    name: "nafnet.safetensors",
    url: "https://huggingface.co/Illaitar/dbis/resolve/a88b327cadec3a3c8554fdd3c05542acc1355804/dbis-NAFNet-UniMotionDeblur/dbis-NAFNet-UniMotionDeblur.safetensors",
    size: 271_196_732,
    sha256: "fe56ca6a6cc8f2bb8b86e59992c77b3e06925d4a88e3902ddf57fa0b2e6b58f0",
}];

const LAKDNET: [File; 1] = [File {
    name: "lakdnet.pth",
    url: "https://lakdnet.mpi-inf.mpg.de/Weights/Defocus/train_on_lfdpdd_s/train_on_lfdpdd_s.pth",
    size: 71_240_575,
    sha256: "0f85ce4f4796e5c669b177fead47fa24fe777c3d855e9025f013a950f94ba26a",
}];

/// There is a phone's memory: Android; on another system, `RAWVIBES_PHONE=1` for the tests.
fn phone() -> bool {
    cfg!(target_os = "android") || (cfg!(test) && std::env::var_os("RAWVIBES_PHONE").is_some())
}

impl Model {
    pub const ALL: [Model; 5] = [Model::BiRefNet, Model::Rmbg, Model::Sam3, Model::NafNet, Model::LakdNet];

    pub fn of(c: Concept) -> Self {
        match c {
            Concept::Subject | Concept::Background if phone() => Model::Rmbg,
            Concept::Subject | Concept::Background => Model::BiRefNet,
            _ => Model::Sam3,
        }
    }

    fn files(self) -> &'static [File] {
        match self {
            // iPadOS has Vision find the subject: BiRefNet is too large for it.
            Model::BiRefNet if cfg!(target_os = "ios") => &[],
            Model::BiRefNet => &BIREFNET,
            Model::Rmbg => &RMBG,
            Model::Sam3 => &SAM3,
            Model::NafNet => &NAFNET,
            Model::LakdNet => &LAKDNET,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Model::BiRefNet => "BiRefNet",
            Model::Rmbg => "RMBG-1.4",
            Model::Sam3 => "SAM 3",
            Model::NafNet => "NAFNet",
            Model::LakdNet => "LaKDNet",
        }
    }

    /// Its licence, and where that is.
    pub fn licence(self) -> (&'static str, &'static str) {
        match self {
            Model::BiRefNet => ("MIT", "https://github.com/ZhengPeng7/BiRefNet/blob/main/LICENSE"),
            Model::Rmbg => {
                ("BRIA License (non-commercial use)", "https://bria.ai/bria-huggingface-model-license-agreement/")
            }
            Model::Sam3 => ("SAM License", "https://github.com/facebookresearch/sam3/blob/main/LICENSE"),
            Model::NafNet => ("Apache License 2.0", "https://huggingface.co/XintianMao1997/UniMotionDeblur"),
            Model::LakdNet => ("AGPL 3.0", "https://github.com/lingyanruan/LaKDNet/blob/main/LICENSE"),
        }
    }

    /// What it downloads, in MB.
    pub fn megabytes(self) -> u64 {
        self.files().iter().map(|f| f.size).sum::<u64>() / 1_000_000
    }

    /// It is here.
    pub fn ready(self) -> bool {
        self.files().iter().all(|f| f.ready())
    }

    /// It deblurs: the others make masks.
    pub fn deblurs(self) -> bool {
        matches!(self, Model::NafNet | Model::LakdNet)
    }

    /// What of it this computer keeps, in bytes: its downloads and what was made of them (`coreml`).
    pub fn stored(self) -> u64 {
        fn size(p: &Path) -> u64 {
            match std::fs::read_dir(p) {
                Ok(dir) => dir.flatten().map(|e| size(&e.path())).sum(),
                Err(_) => p.metadata().map_or(0, |m| m.len()),
            }
        }
        self.kept().iter().map(|p| size(p)).sum()
    }

    /// Deletes all it keeps, to free the space: it is downloaded again when next needed.
    pub fn remove(self) -> Result<(), String> {
        for p in self.kept() {
            let gone = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            gone.map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// What it keeps in the models' folder: its files, half downloaded or not, and their Core ML programs
    /// (`sam3-coreml`, `coreml-nafnet`…), all named after it.
    fn kept(self) -> Vec<PathBuf> {
        models_dir().map(|d| self.kept_in(&d)).unwrap_or_default()
    }

    fn kept_in(self, dir: &Path) -> Vec<PathBuf> {
        let ours = match self {
            Model::BiRefNet => "birefnet",
            Model::Rmbg => "rmbg",
            Model::Sam3 => "sam3",
            Model::NafNet => "nafnet",
            Model::LakdNet => "lakdnet",
        };
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        let named =
            |e: &std::fs::DirEntry| e.file_name().to_string_lossy().trim_start_matches("coreml-").starts_with(ours);
        entries.filter(named).map(|e| e.path()).collect()
    }

    /// Its first file.
    pub(crate) fn path(self) -> Result<PathBuf, String> {
        self.files()[0].local()
    }
}

impl File {
    fn path(&self) -> Option<PathBuf> {
        Some(models_dir()?.join(self.name))
    }

    fn local(&self) -> Result<PathBuf, String> {
        self.path().ok_or_else(|| "no folder for the models".into())
    }

    fn ready(&self) -> bool {
        self.path().and_then(|p| p.metadata().ok()).is_some_and(|m| m.len() == self.size)
    }
}

/// A model file that comes with the app: in `RAWVIBES_MODELS`, then the install's `share/rawvibes/models` (`share_dir`), then
/// this checkout's `models` (development).
pub(crate) fn shipped(file: &str) -> Option<PathBuf> {
    let installed = crate::share_dir().map(|d| d.join("rawvibes/models"));
    let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../models");
    let dirs = std::env::var_os("RAWVIBES_MODELS").map(PathBuf::from).into_iter().chain(installed).chain([dev]);
    dirs.map(|d| d.join(file)).find(|f| f.is_file())
}

/// The shipped graph `ours` put at `at`, next to the download that holds the weights it points into.
#[cfg(not(target_os = "ios"))]
pub(crate) fn graph(ours: &str, at: &Path) -> Result<PathBuf, String> {
    let file = shipped(ours).ok_or_else(|| format!("models/{ours} is missing"))?;
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    if std::fs::read(at).ok().as_ref() != Some(&bytes) {
        crate::write_whole(at, &bytes, false)?;
    }
    Ok(at.to_owned())
}

/// RawVibes' folder in the one `var` names, `home` in the user's without it.
/// Where the downloaded networks are.
pub(crate) fn models_dir() -> Option<PathBuf> {
    Some(data_dir("XDG_DATA_HOME", ".local/share")?.join("models"))
}

pub(crate) fn data_dir(var: &str, home: &str) -> Option<PathBuf> {
    // iPadOS backs up all of an app's folder but its caches: the networks would fill iCloud.
    let home = if cfg!(target_os = "ios") { "Library/Caches" } else { home };
    let set = |v: &str| std::env::var_os(v).filter(|d| !d.is_empty()).map(PathBuf::from);
    let dir = set(var).or_else(|| if cfg!(windows) { set("LOCALAPPDATA") } else { Some(set("HOME")?.join(home)) });
    Some(dir?.join("rawvibes"))
}

/// Downloads `model`, or the rest of it; `progress` hears the fraction done.
pub fn download(model: Model, cancel: &AtomicBool, progress: impl Fn(f32)) -> Result<(), String> {
    let total: u64 = model.files().iter().map(|f| f.size).sum();
    let mut before = 0;
    for f in model.files() {
        if !f.ready() {
            fetch(f, cancel, &|n| progress((before + n) as f32 / total as f32))?;
        }
        before += f.size;
    }
    Ok(())
}

/// Into a `.part` file that becomes `f` once checked.
fn fetch(f: &File, cancel: &AtomicBool, progress: &dyn Fn(u64)) -> Result<(), String> {
    let path = f.local()?;
    let part = path.with_extension("part");
    let dir = path.parent().expect("a file in a folder");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // One RawVibes at a time for each file.
    let lock = std::fs::File::create(dir.join(format!("{}.lock", f.name))).map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|_| "it is being downloaded already")?;
    #[cfg(target_os = "ios")]
    crate::ios::download(f.url, &part, f.size, cancel, progress)?;
    #[cfg(target_os = "android")]
    stream(f, &part, cancel, progress)?;
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    curl(f, &part, cancel, progress)?;
    let mut hash = Sha256::new();
    std::io::copy(&mut std::fs::File::open(&part).map_err(|e| e.to_string())?, &mut hash).map_err(|e| e.to_string())?;
    let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hex != f.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(format!("{}: the download is damaged", f.name));
    }
    std::fs::rename(&part, &path).map_err(|e| e.to_string())
}

/// Reads a URL from a byte on, handing over the bytes as they come, until told to stop with an error.
#[cfg(target_os = "android")]
pub type Fetch = fn(&str, u64, &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<(), String>;
/// Java's, which the app sets (`android/rust`): Android has no curl.
#[cfg(target_os = "android")]
pub static FETCH: OnceLock<Fetch> = OnceLock::new();

/// The rest of `f` into `part`, by [`FETCH`].
#[cfg(target_os = "android")]
fn stream(f: &File, part: &Path, cancel: &AtomicBool, progress: &dyn Fn(u64)) -> Result<(), String> {
    use std::io::Write;
    let fetch = FETCH.get().ok_or("no way to download")?;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(part).map_err(|e| e.to_string())?;
    let size = || part.metadata().map_or(0, |m| m.len());
    let mut failures = 0;
    while size() < f.size {
        let from = size();
        let (mut have, mut told) = (from, 0);
        let end = fetch(f.url, from, &mut |bytes| {
            if cancel.load(Ordering::Relaxed) {
                return Err(String::new());
            }
            file.write_all(bytes).map_err(|e| e.to_string())?;
            have += bytes.len() as u64;
            if have - told > 1 << 20 {
                told = have;
                progress(have);
            }
            Ok(())
        });
        if cancel.load(Ordering::Relaxed) {
            return Err(String::new());
        }
        // The connection, lost a moment (the phone slept, or left the Wi-Fi): again from where it was.
        failures = if size() > from { 0 } else { failures + 1 };
        if failures > 3 {
            return Err(end.err().unwrap_or_else(|| "the download broke off".into()));
        }
        if size() < f.size {
            std::thread::sleep(Duration::from_secs(1 + failures));
        }
    }
    Ok(())
}

/// `curl`, which all the systems RawVibes runs on but iPadOS and Android come with: the rest of `f` into `part`.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn curl(f: &File, part: &Path, cancel: &AtomicBool, progress: &dyn Fn(u64)) -> Result<(), String> {
    let size = || part.metadata().map_or(0, |m| m.len());
    if size() < f.size {
        let mut curl = Command::new("curl");
        curl.args(["-sSfL", "--proto", "=https", "--retry", "3", "-C", "-", "-o"]).arg(part).arg(f.url);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut curl, 0x0800_0000); // no console window
        let mut curl =
            curl.stdin(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("cannot run curl: {e}"))?;
        let status = loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = curl.kill();
                let _ = curl.wait();
                return Err(String::new());
            }
            progress(size());
            match curl.try_wait().map_err(|e| e.to_string())? {
                Some(s) => break s,
                None => std::thread::sleep(Duration::from_millis(200)),
            }
        };
        if !status.success() {
            let mut why = String::new();
            let _ = curl.stderr.take().map(|mut e| e.read_to_string(&mut why));
            return Err(why.trim().to_owned());
        }
    }
    Ok(())
}

// ----------------------------------------------------------------- runtime

/// The ONNX Runtime, opened on first use.
#[cfg(not(target_os = "ios"))]
fn runtime() -> Result<&'static Environment, String> {
    static RUNTIME: OnceLock<Result<Environment, String>> = OnceLock::new();
    let open = || {
        // Arch's ONNX Runtime does not say that its CUDA half needs cuDNN: there for it to find.
        #[cfg(target_os = "linux")]
        {
            use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_LAZY};
            // SAFETY: NVIDIA's library, whose initialisers have no requirements; never closed.
            std::mem::forget(unsafe { Library::open(Some("libcudnn.so.9"), RTLD_LAZY | RTLD_GLOBAL) });
        }
        let file = format!("{}onnxruntime{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
        let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_owned));
        let mut places: Vec<PathBuf> = std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from).into_iter().collect();
        places.extend(beside.iter().flat_map(|d| [d.join(&file), d.join("../Frameworks").join(&file)]));
        places.retain(|p| p.exists());
        places.push(file.clone().into());
        places.push(format!("{file}.1").into());
        places.push(Path::new("/opt/homebrew/lib").join(&file));
        let mut why = String::new();
        for p in places {
            match ort::init_from(&p) {
                Ok(b) => return b.with_telemetry(false).build().map_err(|e| e.to_string()),
                Err(e) => why = e.to_string(),
            }
        }
        Err(format!("ONNX Runtime 1.24 or later is not installed ({why})"))
    };
    RUNTIME.get_or_init(open).as_ref().map_err(Clone::clone)
}

/// What goes in and out of a network.
#[cfg(not(target_os = "ios"))]
pub(crate) type Value = DynValue;
#[cfg(target_os = "ios")]
pub(crate) type Value = (Vec<usize>, Vec<f32>);

/// A network, on the GPU if the runtime can use it.
#[cfg(not(target_os = "ios"))]
pub(crate) struct Net {
    session: Session,
    path: PathBuf,
    gpu: bool,
}

#[cfg(not(target_os = "ios"))]
impl Net {
    pub(crate) fn load(path: PathBuf, gpu: bool) -> Result<Self, String> {
        let runtime = runtime()?;
        // Not once its driver ended the app.
        #[cfg(target_os = "android")]
        let gpu = gpu && !crate::guard::off_gpu(&path);
        // The GPU's, whichever there is; each refuses where it cannot run.
        let cuda = ort::ep::CUDA::default().with_arena_extend_strategy(ort::ep::ArenaExtendStrategy::SameAsRequested);
        let mut gpus = vec![cuda.build(), ort::ep::MIGraphX::default().build(), ort::ep::DirectML::default().build()];
        // Metal, or a phone's Vulkan; elsewhere it may be no GPU but a program that plays one.
        if cfg!(any(target_os = "macos", target_os = "android")) {
            gpus.push(ort::ep::WebGPU::default().build());
        }
        for ep in gpus.into_iter().filter(|_| gpu) {
            let open = || -> ort::Result<Session> {
                Session::builder(runtime)?.with_execution_providers([ep.error_on_failure()])?.commit_from_file(&path)
            };
            if let Ok(session) = open() {
                return Ok(Self { session, path, gpu: true });
            }
        }
        if phone() {
            return Self::light(path, GraphOptimizationLevel::All);
        }
        // Left to itself ort takes CoreML on macOS: minutes to load SAM 3, then it fails.
        let open = || Session::builder(runtime)?.with_auto_device(AutoDevicePolicy::PreferCPU)?.commit_from_file(&path);
        let session = open().map_err(|e: ort::Error| e.to_string())?;
        Ok(Self { session, path, gpu: false })
    }

    /// On a phone's processor: it keeps no memory between one use and the next, and shares the work out in small pieces,
    /// as its cores are not all as fast.
    fn light(path: PathBuf, level: GraphOptimizationLevel) -> Result<Self, String> {
        let runtime = runtime()?;
        let cpu = ort::ep::CPU::default().with_arena_allocator(false).build();
        let open = || {
            Session::builder(runtime)?
                .with_execution_providers([cpu])?
                .with_memory_pattern(false)?
                .with_dynamic_block_base(4)?
                .with_optimization_level(level)?
                .commit_from_file(&path)
        };
        let session = open().map_err(|e: ort::Error| e.to_string())?;
        Ok(Self { session, path, gpu: false })
    }

    /// `outputs` of the network; once more on the CPU if the GPU cannot (too little memory).
    pub(crate) fn run(&mut self, inputs: &[(&str, &DynValue)], outputs: &[&str]) -> Result<Vec<DynValue>, String> {
        let run = |s: &mut Session| -> ort::Result<Vec<DynValue>> {
            let inputs: Vec<_> = inputs.iter().map(|(n, v)| (*n, ort::session::SessionInputValue::from(*v))).collect();
            let mut out = s.run(inputs)?;
            Ok(outputs.iter().filter_map(|n| out.remove(*n)).collect())
        };
        match run(&mut self.session) {
            Err(_) if self.gpu => {
                *self = Self::load(self.path.clone(), false)?;
                run(&mut self.session).map_err(|e| e.to_string())
            }
            r => r.map_err(|e| e.to_string()),
        }
    }
}

#[cfg(not(target_os = "ios"))]
pub(crate) fn tensor<const N: usize>(shape: [usize; N], data: Vec<f32>) -> Result<Value, String> {
    Tensor::from_array((shape, data)).map(|t| t.into_dyn()).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "ios"))]
pub(crate) fn floats(v: &Value) -> Result<&[f32], String> {
    v.try_extract_tensor::<f32>().map(|t| t.1).map_err(|e| e.to_string())
}

/// A network's Core ML program (`coreml`, `tools/convert_coreml.py`), with the weights of the file at `path`.
#[cfg(target_os = "ios")]
pub(crate) struct Net(crate::coreml::Programs);

#[cfg(target_os = "ios")]
impl Net {
    pub(crate) fn load(path: PathBuf, _gpu: bool) -> Result<Self, String> {
        Ok(Self(crate::coreml::Programs::of(&path, objc2_core_ml::MLComputeUnits::All)?))
    }

    pub(crate) fn run(&mut self, inputs: &[(&str, &Value)], outputs: &[&str]) -> Result<Vec<Value>, String> {
        let inputs: Vec<_> = inputs.iter().map(|(n, v)| (*n, &v.0[..], &v.1[..])).collect();
        Ok(self.0.run(&inputs, outputs)?.into_iter().map(|v| (Vec::new(), v)).collect())
    }
}

#[cfg(target_os = "ios")]
pub(crate) fn tensor<const N: usize>(shape: [usize; N], data: Vec<f32>) -> Result<Value, String> {
    Ok((shape.to_vec(), data))
}

#[cfg(target_os = "ios")]
pub(crate) fn floats(v: &Value) -> Result<&[f32], String> {
    Ok(&v.1)
}

/// `region` of the photo stretched over `side` × `side`, a plane a channel, each value through `f`.
fn planes(photo: &Pyramid, region: &Region, side: usize, f: impl Fn(usize, f32) -> f32 + Sync) -> Vec<f32> {
    let p = photo.resample(region, side as u32, side as u32);
    (0..3)
        .into_par_iter()
        .flat_map_iter(|c| p.pixels.iter().map(move |v| (c, v[c].clamp(0.0, 1.0))))
        .map(|(c, v)| f(c, v))
        .collect()
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

// ---------------------------------------------------------------- segments

/// Pixels along the long side of the photo the networks look at.
const LOOK: u32 = 3072;

/// What was found of some concepts, or why they could not be looked for.
pub type Found = Result<Vec<(Concept, Segment)>, String>;

/// The size of a photo to look for concepts in.
pub(crate) fn look_size(photo: (u32, u32)) -> (u32, u32) {
    // On a phone no network looks closer than at the whole photo: what the masks' rasters show, less than half the memory.
    with_long_side(photo, if phone() { BRUSH_RES as u32 } else { LOOK })
}

/// What each of `concepts` covers of `photo` (whole, [`look_size`]); nothing for what is not there.
pub fn segment(photo: &Photo, concepts: &[Concept]) -> Found {
    segment_each(photo, concepts, |_, _| ())
}

/// [`segment`]; `each` has what is found at once, before a network after it can fail.
fn segment_each(photo: &Photo, concepts: &[Concept], each: impl Fn(Concept, &Segment)) -> Found {
    let size = (photo.width, photo.height);
    let pyramid = Pyramid::new(photo.clone());
    let (subject, by_word): (Vec<Concept>, Vec<Concept>) = concepts.iter().partition(|c| Model::of(**c) != Model::Sam3);
    let mut out = Vec::new();
    let mut add = |c, px| {
        let s = Segment::new(px, size);
        each(c, &s);
        out.push((c, s));
    };
    if !subject.is_empty() {
        let model = Model::of(subject[0]);
        let matte = Segment::new(alone(model, || matte(&pyramid, model))?, size);
        for c in subject {
            let mut px = matte.px.clone();
            // With no subject, no background either.
            if c == Concept::Background && matte.found() {
                let (w, h) = matte.size;
                let rows = px.par_chunks_mut(BRUSH_RES).take(h);
                rows.for_each(|row| row[..w].iter_mut().for_each(|v| *v = 255 - *v));
            }
            add(c, px);
        }
    }
    if !by_word.is_empty() {
        alone(Model::Sam3, || {
            let mut sam = Sam::load()?;
            for c in by_word {
                add(c, sam.segment(&pyramid, c)?);
            }
            Ok(())
        })?;
    }
    Ok(out)
}

/// `work` with `model`, on Android `guarded`; on iPadOS what may end the app is, inside it (`coreml::encode`).
fn alone<T>(model: Model, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if cfg!(target_os = "android") { crate::guard::guarded(&model.path()?, work) } else { work() }
}

/// [`segment`], kept for the next time the photo in `file`, shown with `geometry`, is opened.
pub(crate) fn look(photo: &Photo, file: &Path, geometry: &Detail, concepts: &[Concept]) -> Found {
    segment_each(photo, concepts, |c, s| write_cache(file, geometry, c, s))
}

/// A raster from what it is at each point of the photo, (0, 0) to (1, 1).
fn raster(photo: &Pyramid, at: impl Fn(f32, f32) -> f32 + Sync) -> Vec<u8> {
    let (w, h) = Guide::size((photo.full().width, photo.full().height));
    let mut px = vec![0; BRUSH_RES * BRUSH_RES];
    px.par_chunks_mut(BRUSH_RES).take(h as usize).enumerate().for_each(|(y, row)| {
        for (x, o) in row[..w as usize].iter_mut().enumerate() {
            let v = at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            *o = (v * 255.0 + 0.5) as u8;
        }
    });
    px
}

/// A `w` × `h` image at (u, v) from 0 to 1, bilinear.
fn sample(img: &[f32], (w, h): (usize, usize), u: f32, v: f32) -> f32 {
    let x = (u * w as f32 - 0.5).clamp(0.0, w as f32 - 1.0);
    let y = (v * h as f32 - 0.5).clamp(0.0, h as f32 - 1.0);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let row = |y: usize| img[y * w + x0] * (1.0 - fx) + img[y * w + x1] * fx;
    row(y0) * (1.0 - fy) + row(y1) * fy
}

/// The subject's matte, by Vision.
#[cfg(target_os = "ios")]
fn matte(photo: &Pyramid, _: Model) -> Result<Vec<u8>, String> {
    let (w, h) = (photo.full().width, photo.full().height);
    let (sw, sh) = with_long_side((w, h), 2048);
    let small = photo.resample(&Region::whole(w, h), sw, sh);
    let rgb: Vec<u8> =
        small.pixels.iter().flat_map(|p| [0, 1, 2].map(|c| (p[c].clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    let mut png = Vec::new();
    // Vision decodes it at once: fast to write rather than small.
    let fast = (image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::NoFilter);
    let encoder = image::codecs::png::PngEncoder::new_with_quality(&mut png, fast.0, fast.1);
    image::ImageEncoder::write_image(encoder, &rgb, sw, sh, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    let (sw, sh) = (sw as usize, sh as usize);
    let alpha = crate::ios::subject(&png, (sw, sh))?;
    Ok(raster(photo, |u, v| sample(&alpha, (sw, sh), u, v).clamp(0.0, 1.0)))
}

/// The subject's matte, by `model`: RMBG-1.4 or BiRefNet.
#[cfg(not(target_os = "ios"))]
fn matte(photo: &Pyramid, model: Model) -> Result<Vec<u8>, String> {
    let rmbg = model == Model::Rmbg;
    let (side, mean, std, [input, output]) = if rmbg {
        (1024, [0.5; 3], [1.0; 3], ["input", "output"])
    } else {
        (2048, [0.485, 0.456, 0.406], [0.229, 0.224, 0.225], ["image", "alpha"])
    };
    let whole = Region::whole(photo.full().width, photo.full().height);
    let image = tensor([1, 3, side, side], planes(photo, &whole, side, |c, v| (v - mean[c]) / std[c]))?;
    let out = Net::load(model.path()?, !rmbg)?.run(&[(input, &image)], &[output])?;
    let mut alpha = floats(out.first().ok_or("the network gave no matte")?)?.to_vec();
    if rmbg {
        // Stretched, as its authors do; but not what it takes for no subject at all.
        let (low, high) = alpha.iter().fold((1.0f32, 0.0f32), |(l, h), v| (l.min(*v), h.max(*v)));
        if high > low.max(0.5) {
            alpha.iter_mut().for_each(|v| *v = (*v - low) / (high - low));
        }
    }
    Ok(raster(photo, |u, v| sample(&alpha, (side, side), u, v).clamp(0.0, 1.0)))
}

/// What SAM 3's text encoder makes of each word: three tokens of 256 values. A file of its own, under SAM 3's
/// licence, not the app's.
fn prompts() -> Result<Vec<f32>, String> {
    let bytes = shipped("sam3/prompts.bin").and_then(|f| std::fs::read(f).ok());
    let prompts: Vec<f32> = bytemuck::pod_collect_to_vec(&bytes.unwrap_or_default());
    let whole = prompts.len() == WORDS.len() * 3 * 256;
    whole.then_some(prompts).ok_or_else(|| "models/sam3/prompts.bin is missing or damaged".into())
}

const WORDS: [&str; 22] = [
    "sky",
    "vegetation",
    "tree",
    "grass",
    "plant",
    "person",
    "face",
    "skin",
    "hair",
    "eye",
    "lips",
    "clothes",
    "water",
    "sea",
    "river",
    "building",
    "mountain",
    "ground",
    "road",
    "animal",
    "vehicle",
    "snow",
];

/// The words that find `c`.
fn words(c: Concept) -> &'static [&'static str] {
    match c {
        Concept::Subject | Concept::Background => &[],
        Concept::Sky => &["sky"],
        Concept::People => &["person"],
        Concept::Face => &["face"],
        Concept::Skin => &["skin"],
        Concept::Hair => &["hair"],
        Concept::Eyes => &["eye"],
        Concept::Lips => &["lips"],
        Concept::Clothes => &["clothes"],
        Concept::Vegetation => &["vegetation", "tree", "grass", "plant"],
        Concept::Water => &["water", "sea", "river"],
        Concept::Buildings => &["building"],
        Concept::Mountains => &["mountain"],
        Concept::Ground => &["ground", "road"],
        Concept::Animals => &["animal"],
        Concept::Vehicles => &["vehicle"],
        Concept::Snow => &["snow"],
    }
}

/// SAM 3's input and mask sides.
const SEES: usize = 1008;
const DRAWS: usize = 288;
/// The sides of what its encoder sees, as the decoder takes it.
#[cfg(any(all(target_os = "macos", target_arch = "aarch64"), target_os = "ios"))]
const SIDES: [usize; 4] = [DRAWS, DRAWS / 2, DRAWS / 4, DRAWS / 4];

struct Sam {
    /// Loaded where the Neural Engine does not do its work.
    encoder: Option<Net>,
    decoder: Option<Net>,
    /// Its Core ML program, on a Mac's GPU: four times as fast as the ONNX Runtime, on the CPU or on the GPU.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    program: Option<crate::coreml::Programs>,
    prompts: Vec<f32>,
    /// The photo as last looked at whole: one look serves several concepts.
    whole: Option<Vec<Value>>,
}

impl Sam {
    fn load() -> Result<Self, String> {
        Ok(Self {
            encoder: None,
            decoder: None,
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            program: Self::program(),
            prompts: prompts()?,
            whole: None,
        })
    }

    /// None before macOS 15, or if Core ML cannot: the ONNX Runtime decodes then.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    fn program() -> Option<crate::coreml::Programs> {
        if !objc2::available!(macos = 15.0) {
            return None;
        }
        let open = |path: PathBuf| crate::coreml::Programs::of(&path, objc2_core_ml::MLComputeUnits::CPUAndGPU);
        SAM3[1].local().and_then(open).inspect_err(|e| eprintln!("SAM 3's decoder without Core ML: {e}")).ok()
    }

    /// The photo's `region`, as the decoder takes it.
    fn see(&mut self, photo: &Pyramid, region: &Region) -> Result<Vec<Value>, String> {
        let image = planes(photo, region, SEES, |_, v| v * 2.0 - 1.0);
        #[cfg(any(all(target_os = "macos", target_arch = "aarch64"), target_os = "ios"))]
        match crate::coreml::encode(&SAM3[0].local()?, &image) {
            Ok(seen) => {
                return seen.into_iter().zip(SIDES).map(|(v, side)| tensor([1, 256, side, side], v)).collect();
            }
            // iPadOS has nothing else to run it on.
            Err(e) if cfg!(target_os = "ios") => return Err(e),
            Err(e) => eprintln!("SAM 3 without the Neural Engine: {e}"),
        }
        let image = tensor([1, 3, SEES, SEES], image)?;
        let encoder = match &mut self.encoder {
            Some(e) => e,
            #[cfg(not(target_os = "ios"))]
            none if phone() => {
                let graph = graph("sam3/encoder.onnx", &SAM3[0].local()?.with_file_name("sam3-phone.onnx"))?;
                // Optimised, it would turn all its weights into 32 bits at once.
                none.insert(Net::light(graph, GraphOptimizationLevel::Disable)?)
            }
            none => none.insert(Net::load(SAM3[0].local()?, true)?),
        };
        let seen = encoder.run(&[("image", &image)], &["fpn_0", "fpn_1", "fpn_2", "pos_2"])?;
        if phone() {
            // Before the decoder takes its memory: it looks but once.
            self.encoder = None;
        }
        if seen.len() == 4 { Ok(seen) } else { Err("SAM 3 gave no features".into()) }
    }

    /// How sure it is of each thing it found, their masks, and whether there is any: of the prompt `text` in what was
    /// `seen`.
    fn decode(&mut self, seen: &[Value], text: Vec<f32>) -> Result<[Vec<f32>; 3], String> {
        const OUT: [&str; 3] = ["pred_logits", "pred_masks", "presence_logit"];
        let three = |v: Vec<Vec<f32>>| v.try_into().map_err(|_| "SAM 3 gave no masks".to_string());
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        if let Some(program) = &self.program {
            let shapes = SIDES.map(|side| [1, 256, side, side]);
            let mut inputs: Vec<(&str, &[usize], &[f32])> = vec![("language_features", &[32, 1, 256], &text)];
            for ((name, shape), v) in ["fpn_0", "fpn_1", "fpn_2", "pos_2"].iter().zip(&shapes).zip(seen) {
                inputs.push((name, shape, floats(v)?));
            }
            match program.run(&inputs, &OUT) {
                Ok(found) => return three(found),
                Err(e) => eprintln!("SAM 3's decoder without Core ML: {e}"),
            }
            self.program = None;
        }
        let text = tensor([32, 1, 256], text)?;
        let padding = tensor([1, 32], (0..32).map(|t| if t < 3 { 0.0 } else { 1.0 }).collect())?;
        // No example boxes.
        let boxes = tensor([8, 1, 4], vec![0.0; 32])?;
        #[cfg(not(target_os = "ios"))]
        let labels = Tensor::from_array(([8usize, 1], vec![0i64; 8])).map_err(|e| e.to_string())?.into_dyn();
        // Part of the program (`tools/convert_coreml.py`), as the other example inputs.
        #[cfg(target_os = "ios")]
        let labels = tensor([8, 1], vec![0.0; 8])?;
        let none = tensor([1, 8], vec![1.0; 8])?;
        let decoder = match &mut self.decoder {
            Some(d) => d,
            // A Mac's CPU is as fast at it as its GPU, by the ONNX Runtime.
            empty => empty.insert(Net::load(SAM3[1].local()?, !cfg!(target_os = "macos") && !phone())?),
        };
        let found = decoder.run(
            &[
                ("fpn_0", &seen[0]),
                ("fpn_1", &seen[1]),
                ("fpn_2", &seen[2]),
                ("pos_2", &seen[3]),
                ("language_features", &text),
                ("language_padding", &padding),
                ("exemplar_boxes", &boxes),
                ("exemplar_labels", &labels),
                ("exemplar_mask", &none),
            ],
            &OUT,
        )?;
        #[cfg(target_os = "ios")]
        return three(found.into_iter().map(|v| v.1).collect());
        #[cfg(not(target_os = "ios"))]
        three(found.iter().map(|v| floats(v).map(<[f32]>::to_vec)).collect::<Result<_, _>>()?)
    }

    /// Where `words` are in what was `seen`, 0–1: all it is surer of than `sure`.
    fn find(&mut self, seen: &[Value], words: &[&str], sure: f32) -> Result<Vec<f32>, String> {
        let mut out = vec![f32::NEG_INFINITY; DRAWS * DRAWS];
        for word in words {
            let i = WORDS.iter().position(|w| w == word).expect("a word there is a prompt for");
            let mut text = self.prompts[i * 3 * 256..][..3 * 256].to_vec();
            text.resize(32 * 256, 0.0);
            let [scores, masks, presence] = self.decode(seen, text)?;
            let there = sigmoid(presence[0]);
            for (score, mask) in scores.iter().zip(masks.as_chunks::<{ DRAWS * DRAWS }>().0) {
                if sigmoid(*score) * there > sure {
                    out.iter_mut().zip(mask).for_each(|(o, m)| *o = o.max(*m));
                }
            }
        }
        Ok(out.into_iter().map(sigmoid).collect())
    }

    fn segment(&mut self, photo: &Pyramid, c: Concept) -> Result<Vec<u8>, String> {
        let words = words(c);
        let [w, h] = [photo.full().width, photo.full().height];
        let seen = match self.whole.take() {
            Some(seen) => seen,
            None => self.see(photo, &Region::whole(w, h))?,
        };
        let coarse = self.find(&seen, words, 0.4)?;
        let mut trees = Vec::new();
        if c == Concept::Sky {
            trees = self.find(&seen, &["tree", "vegetation"], 0.4)?;
            // And the sky the network took with them.
            // Not the pale walls behind them.
            trees = spread(&spread(&trees, f32::max), f32::max);
            if trees.iter().any(|t| *t > 0.05) {
                let walls = self.find(&seen, &["building"], 0.4)?;
                trees.iter_mut().zip(spread(&walls, f32::max)).for_each(|(t, w)| *t *= 1.0 - w);
            }
        }
        self.whole = Some(seen);
        // On a CPU or a Mac a look takes seconds: only the first.
        #[cfg(not(target_os = "ios"))]
        let fast = !cfg!(target_os = "macos") && self.encoder.as_ref().is_some_and(|e| e.gpu);
        #[cfg(target_os = "ios")]
        let fast = false;
        let closer = if fast { self.closer(photo, &coarse, words)? } else { Vec::new() };
        let px = raster(photo, |u, v| {
            let (mut sum, mut weight) = (0.0, 0.0);
            for t in &closer {
                let [x, y] = [(u - t.at[0]) / t.size[0], (v - t.at[1]) / t.size[1]];
                if (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y) {
                    // Fading over a sixth at its edges, where the next one begins.
                    let k = (x.min(1.0 - x).min(y).min(1.0 - y) * 6.0).clamp(1e-3, 1.0);
                    sum += k * sample(&t.mask, (DRAWS, DRAWS), x, y);
                    weight += k;
                }
            }
            let p = if weight > 0.0 { sum / weight } else { sample(&coarse, (DRAWS, DRAWS), u, v) };
            ((p - 0.2) / 0.5).clamp(0.0, 1.0)
        });
        Ok(if c == Concept::Sky { through_trees(photo, px, &trees) } else { px })
    }

    /// The tiles of the photo `coarse`'s outline crosses, looked at closer; the others as they were.
    fn closer(&mut self, photo: &Pyramid, coarse: &[f32], words: &[&str]) -> Result<Vec<Tile>, String> {
        let full = [photo.full().width as f32, photo.full().height as f32];
        let side = SEES as f32;
        let starts = |n: f32| -> Vec<f32> {
            let k = ((n - side) / (side * 5.0 / 6.0)).ceil().max(0.0);
            (0..=k as usize).map(|i| (n - side).max(0.0) * i as f32 / k.max(1.0)).collect()
        };
        let near = |f: fn(f32, f32) -> f32| spread(&spread(coarse, f), f);
        let (least, most) = (near(f32::min), near(f32::max));
        let mut out = Vec::new();
        for y in starts(full[1]) {
            for x in starts(full[0]) {
                let px = [side.min(full[0]), side.min(full[1])];
                let (at, size) = ([x / full[0], y / full[1]], [px[0] / full[0], px[1] / full[1]]);
                let over = |img: &[f32]| -> Vec<f32> {
                    let c = |i: usize| (i as f32 + 0.5) / DRAWS as f32;
                    (0..DRAWS * DRAWS)
                        .map(|i| {
                            sample(img, (DRAWS, DRAWS), at[0] + c(i % DRAWS) * size[0], at[1] + c(i / DRAWS) * size[1])
                        })
                        .collect()
                };
                let mut mask = over(coarse);
                let crossed = mask.iter().filter(|v| (0.05..0.95).contains(*v)).count();
                if crossed > DRAWS * DRAWS / 2000 {
                    let region = Region { center: [x + px[0] / 2.0, y + px[1] / 2.0], size: px, angle: 0.0 };
                    let seen = self.see(photo, &region)?;
                    let fine = self.find(&seen, words, 0.3)?;
                    // So close it may take one thing for another (a white wall for a sky): only where both agree
                    // on most of it, and near the outline.
                    let both: f32 = fine.iter().zip(&mask).map(|(a, b)| a.min(*b)).sum();
                    let either: f32 = fine.iter().zip(&mask).map(|(a, b)| a.max(*b)).sum();
                    if both + 1.0 > 0.6 * (either + 1.0) {
                        let (least, most) = (over(&least), over(&most));
                        for (i, m) in mask.iter_mut().enumerate() {
                            let lo = if least[i] > 0.9 { 0.9 } else { 0.0 };
                            let hi = if most[i] < 0.1 { 0.1 } else { 1.0 };
                            *m = fine[i].clamp(lo, hi);
                        }
                    }
                }
                out.push(Tile { at, size, mask });
            }
        }
        Ok(out)
    }
}

/// A part of the photo (0–1) and what is found there.
struct Tile {
    at: [f32; 2],
    size: [f32; 2],
    mask: Vec<f32>,
}

/// Each value of a mask, or a neighbour's if `f` prefers it.
fn spread(img: &[f32], f: fn(f32, f32) -> f32) -> Vec<f32> {
    let at = |x: usize, y: usize| img[y.min(DRAWS - 1) * DRAWS + x.min(DRAWS - 1)];
    (0..DRAWS * DRAWS)
        .map(|i| {
            let (x, y) = (i % DRAWS, i / DRAWS);
            (0..9).map(|k| at((x + k % 3).saturating_sub(1), (y + k / 3).saturating_sub(1))).reduce(f).expect("nine")
        })
        .collect()
}

/// The sky `px` with what shows through `trees`, finer than the network draws: what is of the sky's colour nearby.
fn through_trees(photo: &Pyramid, mut px: Vec<u8>, trees: &[f32]) -> Vec<u8> {
    let full = photo.full();
    let (w, h) = Guide::size((full.width, full.height));
    let guide = Guide::new(&photo.resample(&Region::whole(full.width, full.height), w, h), Profile::Standard);
    let (w, h) = (w as usize, h as usize);
    // The sky's colour around each cell, from its cells by distance.
    const CELL: usize = 16;
    let (cw, ch) = (w.div_ceil(CELL), h.div_ceil(CELL));
    let sky: Vec<[f32; 4]> = (0..cw * ch)
        .into_par_iter()
        .map(|i| {
            let (x0, y0) = (i % cw * CELL, i / cw * CELL);
            let mut sum = [0.0; 4];
            for y in y0..(y0 + CELL).min(h) {
                for x in x0..(x0 + CELL).min(w) {
                    if px[y * BRUSH_RES + x] > 250 {
                        let c = guide.lab[y * w + x];
                        sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2], sum[3] + 1.0];
                    }
                }
            }
            sum
        })
        .collect();
    const REACH: i32 = 9;
    let around: Vec<[f32; 4]> = (0..cw * ch)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % cw) as i32, (i / cw) as i32);
            let mut sum = [0.0; 4];
            for dy in -REACH..=REACH {
                for dx in -REACH..=REACH {
                    let (x, y) = (x + dx, y + dy);
                    if x >= 0 && y >= 0 && x < cw as i32 && y < ch as i32 {
                        let k = (-(dx * dx + dy * dy) as f32 / 18.0).exp();
                        let c = sky[y as usize * cw + x as usize];
                        sum = std::array::from_fn(|j| sum[j] + k * c[j]);
                    }
                }
            }
            sum
        })
        .collect();
    px.par_chunks_mut(BRUSH_RES).take(h).enumerate().for_each(|(y, row)| {
        for (x, o) in row[..w].iter_mut().enumerate() {
            let tree = sample(trees, (DRAWS, DRAWS), (x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            if *o == 255 || tree < 0.05 {
                continue;
            }
            // Between the cells around.
            let [cx, cy] = [x, y].map(|v| (v as f32 + 0.5) / CELL as f32 - 0.5);
            let mut s = [0.0; 4];
            for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (gx, gy) = (cx.floor() + i as f32, cy.floor() + j as f32);
                let k = (1.0 - (cx - gx).abs()) * (1.0 - (cy - gy).abs());
                let cell = |v: f32, n: usize| v.clamp(0.0, n as f32 - 1.0) as usize;
                let c = around[cell(gy, ch) * cw + cell(gx, cw)];
                s = std::array::from_fn(|n| s[n] + k * c[n]);
            }
            if s[3] > 1.0 {
                let sky = [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
                let like = 1.0 - crate::masks::smoothstep(0.04, 0.12, unlike(&guide.lab[y * w + x], &sky).sqrt());
                // Less far from any sky.
                let tree = crate::masks::smoothstep(0.05, 0.4, tree);
                *o = (*o).max((255.0 * like * tree * (s[3] / 300.0).min(1.0)) as u8);
            }
        }
    });
    px
}

// ------------------------------------------------------------------- cache

/// Where what `concept` covers of `photo` (its file), shown with `geometry`, is kept.
fn cached(photo: &Path, geometry: &Detail, concept: Concept) -> Option<PathBuf> {
    let m = photo.metadata().ok()?;
    let key = format!("{}\n{:?}\n{}\n{geometry:?}\n{concept:?}", photo.display(), m.modified().ok()?, m.len());
    let name: String = Sha256::digest(key).iter().take(16).map(|b| format!("{b:02x}")).collect();
    Some(data_dir("XDG_CACHE_HOME", ".cache")?.join("masks").join(name + ".png"))
}

/// What is kept of `concept` in the photo of `size` in file `photo`.
pub(crate) fn read_cache(photo: &Path, size: (u32, u32), geometry: &Detail, concept: Concept) -> Option<Segment> {
    let img = image::open(cached(photo, geometry, concept)?).ok()?.into_luma8();
    let side = BRUSH_RES as u32;
    (img.dimensions() == (side, side)).then(|| Segment::new(img.into_raw(), size))
}

/// Kept for next time; the oldest go.
fn write_cache(photo: &Path, geometry: &Detail, concept: Concept, s: &Segment) {
    const KEPT: usize = 400;
    let Some(path) = cached(photo, geometry, concept) else { return };
    let dir = path.parent().expect("a file in a folder");
    let _ = std::fs::create_dir_all(dir);
    let side = BRUSH_RES as u32;
    let _ = image::save_buffer(&path, &s.px, side, side, image::ExtendedColorType::L8);
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<_> = files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    files.sort();
    let extra = files.len().saturating_sub(KEPT);
    files[..extra].iter().for_each(|f| drop(std::fs::remove_file(&f.1)));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn every_word_has_its_prompt() {
        prompts().unwrap();
        for c in Concept::ALL {
            assert!(words(c).iter().all(|w| WORDS.contains(w)));
            assert_eq!(words(c).is_empty(), Model::of(c) != Model::Sam3);
        }
    }

    /// Each network's files and programs are its own, never another's.
    #[test]
    fn models_keep_their_own_files() {
        let dir = std::env::temp_dir().join(format!("rawvibes-kept-{}", std::process::id()));
        let names = [
            "birefnet-hr-matting.onnx",
            "sam3-encoder.onnx",
            "sam3-decoder.onnx",
            "sam3-coreml",
            "sam3-coreml.lock",
            "coreml-sam3-decoder",
            "nafnet.safetensors",
            "nafnet.onnx",
            "coreml-nafnet",
            "lakdnet.pth.part",
            "lock",
        ];
        std::fs::create_dir_all(&dir).unwrap();
        names.iter().for_each(|n| std::fs::write(dir.join(n), "").unwrap());
        let kept = |m: Model| {
            let mut k: Vec<_> =
                m.kept_in(&dir).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
            k.sort();
            k
        };
        assert_eq!(kept(Model::BiRefNet), ["birefnet-hr-matting.onnx"]);
        let sam = ["coreml-sam3-decoder", "sam3-coreml", "sam3-coreml.lock", "sam3-decoder.onnx", "sam3-encoder.onnx"];
        assert_eq!(kept(Model::Sam3), sam);
        assert_eq!(kept(Model::NafNet), ["coreml-nafnet", "nafnet.onnx", "nafnet.safetensors"]);
        assert_eq!(kept(Model::LakdNet), ["lakdnet.pth.part"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// How alike two outputs are: 1 for the same.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub(crate) fn alike(a: &[f32], b: &[f32]) -> f64 {
        assert_eq!(a.len(), b.len());
        let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(x, y)| (*x as f64) * (*y as f64)).sum::<f64>();
        dot(a, b) / (dot(a, a) * dot(b, b)).sqrt()
    }

    /// With the model downloaded: the Core ML program of SAM 3's decoder iPadOS runs finds what the ONNX Runtime does.
    #[test]
    #[ignore]
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    fn core_ml_decoder_matches_onnx() {
        let wave = |n: usize, f: f32| (0..n).map(|i| (i as f32 * f).sin()).collect::<Vec<f32>>();
        let seen = [(288, 0.013), (144, 0.029), (72, 0.071), (72, 0.17)].map(|(side, f)| wave(256 * side * side, f));
        let mut text = prompts().unwrap()[..3 * 256].to_vec();
        text.resize(32 * 256, 0.0);
        let shapes = [[1, 256, 288, 288], [1, 256, 144, 144], [1, 256, 72, 72], [1, 256, 72, 72]];
        let names = ["fpn_0", "fpn_1", "fpn_2", "pos_2"];
        let mut inputs: Vec<(&str, &[usize], &[f32])> =
            names.iter().zip(&shapes).zip(&seen).map(|((n, s), v)| (*n, &s[..], &v[..])).collect();
        inputs.push(("language_features", &[32, 1, 256], &text));
        let outputs = ["pred_logits", "pred_masks", "presence_logit"];
        let path = SAM3[1].local().unwrap();
        let units = objc2_core_ml::MLComputeUnits::All;
        let ours =
            crate::coreml::Programs::open(&path, "coreml/sam3-decoder", units).unwrap().run(&inputs, &outputs).unwrap();
        let mut net = Net::load(path, false).unwrap();
        let values: Vec<_> = inputs[..5]
            .iter()
            .map(|(n, s, v)| (*n, Tensor::from_array((s.to_vec(), v.to_vec())).unwrap().into_dyn()))
            .collect();
        let fixed = [
            ("language_padding", tensor([1, 32], (0..32).map(|t| if t < 3 { 0.0 } else { 1.0 }).collect()).unwrap()),
            ("exemplar_boxes", tensor([8, 1, 4], vec![0.0; 32]).unwrap()),
            ("exemplar_labels", Tensor::from_array(([8usize, 1], vec![0i64; 8])).unwrap().into_dyn()),
            ("exemplar_mask", tensor([1, 8], vec![1.0; 8]).unwrap()),
        ];
        let all: Vec<_> = values.iter().chain(&fixed).map(|(n, v)| (*n, v)).collect();
        let theirs = net.run(&all, &outputs).unwrap();
        for ((name, a), b) in outputs.iter().zip(&ours).zip(&theirs) {
            let like = alike(a, floats(b).unwrap());
            assert!(like > 0.999, "{name}: {like}");
        }
    }

    /// With the model downloaded: the Neural Engine sees what the ONNX Runtime does.
    #[test]
    #[ignore]
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    fn neural_engine_matches_onnx() {
        let at = |i: usize| ((i % SEES) as f32 / 40.0).sin() * ((i / SEES) as f32 / 90.0).cos();
        let image: Vec<f32> = (0..3 * SEES * SEES).map(at).collect();
        let ours = crate::coreml::encode(&SAM3[0].path().unwrap(), &image).unwrap();
        let image = tensor([1, 3, SEES, SEES], image).unwrap();
        let outputs = ["fpn_0", "fpn_1", "fpn_2", "pos_2"];
        let theirs = Net::load(SAM3[0].local().unwrap(), false).unwrap().run(&[("image", &image)], &outputs).unwrap();
        assert_eq!(theirs.len(), ours.len());
        for (a, b) in ours.iter().zip(&theirs) {
            let like = alike(a, floats(b).unwrap());
            assert!(like > 0.999, "{like}");
        }
    }

    /// RAWVIBES_SEGMENT=photo.jpg, RAWVIBES_PHONE=1 as a phone does: every concept found in it, beside it as PNGs.
    #[test]
    #[ignore]
    fn segment_sample() {
        let path = PathBuf::from(std::env::var_os("RAWVIBES_SEGMENT").expect("a photo"));
        let photo = crate::photo::Decoded::load(&path).unwrap();
        let (w, h) = photo.size();
        let size = look_size((w, h));
        let dev = crate::develop::Develop::default();
        let photo = photo.encode_region(&Region::whole(w, h), size.0, size.1, Profile::Standard, &dev);
        for c in [Concept::Sky, Concept::Subject, Concept::People, Concept::Vegetation] {
            let start = std::time::Instant::now();
            let found = segment(&photo, &[c]).unwrap().remove(0).1;
            eprintln!("{c:?}: {} in {:?}", found.found(), start.elapsed());
            if found.found() {
                let s = found;
                let side = BRUSH_RES as u32;
                let to = path.with_extension(format!("{c:?}.png"));
                image::save_buffer(to, &s.px, side, side, image::ExtendedColorType::L8).unwrap();
            }
        }
    }
}
