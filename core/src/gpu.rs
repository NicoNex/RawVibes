//! GPU engine (wgpu → Vulkan / Metal / DX12, native only) and its worker thread.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use wgpu::util::DeviceExt;

use crate::deblur;
use crate::develop::Develop;
use crate::export::{self, Exported, PhotoFormat};
use crate::grade::{CURVE_RES, CURVES, Grade, Params, Stage};
use crate::lab::{self, Blend, Layer, Source, Stack};
use crate::lut::{Format, Lut3d};
use crate::masks::{
    BRUSH_RES, Concept, Guide, LocalDetail, MAX, Mask, Raster, Shape, concepts, details, need_guide, pack,
};
use crate::matching::{self, Match};
use crate::photo::{Decoded, Photo, RAW_SMALL, THUMB_MAX};
use crate::profiles::Profile;
use crate::raw::{GpuRaw, RawData, Sharp};
use crate::scopes::Scopes;
use crate::segment::{self, Model, Segment};
use crate::view::{Pyramid, Region};

pub struct Gpu {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    /// The grade as previewed, with its HDR rendition and as exported: for photos without masks, and
    /// with (made for the first one).
    renders: Renders,
    masked: std::cell::OnceCell<Renders>,
    apply: wgpu::ComputePipeline,
    bake: wgpu::ComputePipeline,
    bake_skin: wgpu::ComputePipeline,
    /// Persistent uniforms, rewritten per frame with `queue.write_buffer`.
    params: wgpu::Buffer,
    curves: wgpu::Buffer,
    /// Bound in place of a look LUT when there is none.
    no_lut: wgpu::Buffer,
    /// The masks' brush strokes, rasterised.
    brushes: std::cell::RefCell<Brushes>,
    /// Film grain, by roughness; the first, of none, for photos without.
    grain: std::cell::RefCell<Vec<(Option<i32>, wgpu::TextureView)>>,
    repeating: wgpu::Sampler,
    /// RAW load and develop passes (`raw.wgsl`).
    pub(crate) raw: crate::raw::Pipelines,
    /// Exports start in small tiles, slower: the GPU shares a small RAM, or an export lost the device.
    low_memory: std::cell::Cell<bool>,
    /// Larger buffers fail as if out of memory.
    #[cfg(test)]
    pub(crate) max_test_buffer: std::cell::Cell<u64>,
    pub name: String,
}

struct Renders {
    preview: wgpu::ComputePipeline,
    preview_hdr: wgpu::ComputePipeline,
    export16: wgpu::ComputePipeline,
}

const GRADE: &str = include_str!("grade.wgsl");

impl Renders {
    fn new(pipeline: impl Fn(&str) -> wgpu::ComputePipeline) -> Self {
        let [preview, preview_hdr, export16] = ["preview", "preview_hdr", "export16"].map(pipeline);
        Self { preview, preview_hdr, export16 }
    }
}

/// `grade.wgsl` for photos without masks: what costs time only for them is left out.
fn without_masks(source: &str) -> String {
    let mut out = String::new();
    for (i, part) in source.split("//{").enumerate() {
        out += if i == 0 { part } else { part.split_once("//}").expect("closed").1 };
    }
    out.replace("q.", "p.")
}

/// A photo resident on the GPU together with its output/readback buffers,
/// so interactive frames allocate nothing.
pub struct GpuPhoto {
    pub(crate) src: wgpu::Buffer,
    pub(crate) out: wgpu::Buffer,
    pub(crate) staging: wgpu::Buffer,
    /// A developed RAW's linear working buffers (detail stages and their caches).
    pub(crate) work: std::cell::RefCell<Option<crate::raw::Work>>,
    /// The HDR preview's RGBA16F output and its staging, made on first use.
    hdr: std::cell::OnceCell<(wgpu::Buffer, wgpu::Buffer)>,
    /// A developed RAW: its alpha holds the exposed scene (Standard profile) for the HDR gain.
    pub(crate) scene: std::cell::Cell<bool>,
    /// The same RAW developed with the details its masks ask for, one after the other, and which those are.
    alts: std::cell::RefCell<Option<(wgpu::Buffer, Vec<LocalDetail>)>>,
    /// What its masks need of the photo.
    seen: std::cell::RefCell<Seen>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// What masks need of a photo: what brushes follow the edges of, and where the concepts they ask for are.
#[derive(Clone, Default)]
struct Seen {
    guide: Option<Arc<Guide>>,
    segments: Vec<(Concept, Arc<Segment>)>,
}

/// Brush rasters, one after the other in `buf`; the one unused longest gives its place to the next.
#[derive(Default)]
struct Brushes {
    layers: Vec<Raster>,
    buf: Option<wgpu::Buffer>,
    renders: u64,
}

/// Brush rasters kept (8 MB each on the CPU, 4 on the GPU) for the photos that use them in turn.
const BRUSH_LAYERS: usize = 4;

pub struct GpuLut {
    buf: wgpu::Buffer,
    size: u32,
}

pub(crate) const WORKGROUP: u32 = 256;

/// A WGSL module, as a function from entry point to its compute pipeline
/// (bind group layouts inferred from what each entry point uses).
pub(crate) fn shader<'a>(
    device: &'a wgpu::Device,
    label: &str,
    source: &str,
) -> impl Fn(&str) -> wgpu::ComputePipeline + 'a {
    shader_with(device, label, source, Default::default())
}

/// [`shader`], compiled with `options`.
pub(crate) fn shader_with<'a>(
    device: &'a wgpu::Device,
    label: &str,
    source: &str,
    options: wgpu::PipelineCompilationOptions<'a>,
) -> impl Fn(&str) -> wgpu::ComputePipeline + 'a {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    move |entry| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: None,
            module: &module,
            entry_point: Some(entry),
            compilation_options: options.clone(),
            cache: None,
        })
    }
}

/// A square 8-bit texture of `count` layers, with its mipmaps.
fn layers(device: &wgpu::Device, side: u32, count: u32, mips: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: count },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = t.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    (t, view)
}

/// The system's RAM in KB, which an integrated GPU shares; `None` on macOS, where it is never short.
#[cfg(windows)]
fn ram_kb() -> Option<u64> {
    unsafe extern "system" {
        fn GetPhysicallyInstalledSystemMemory(kb: *mut u64) -> i32;
    }
    let mut kb = 0;
    // SAFETY: the call only writes a u64 to the valid pointer it gets.
    (unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) } != 0).then_some(kb)
}

#[cfg(not(windows))]
fn ram_kb() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    info.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.trim().strip_suffix(" kB")?.parse().ok()
}

/// Pixels sampled per image for the reference match.
const MATCH_SAMPLES: usize = 200_000;

impl Gpu {
    pub fn new() -> Result<Self, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::PRIMARY; // Vulkan, Metal, DX12
        let instance = wgpu::Instance::new(desc);
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("no Vulkan/Metal GPU: {e}"))?;
        let info = adapter.get_info();
        let low_memory =
            info.device_type == wgpu::DeviceType::IntegratedGpu && ram_kb().is_some_and(|kb| kb < 12 << 20);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rawvibes"),
            required_limits: adapter.limits(),
            memory_hints: if low_memory { wgpu::MemoryHints::MemoryUsage } else { wgpu::MemoryHints::Performance },
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let pipeline = shader(&device, "grade.wgsl", &without_masks(GRADE));
        let renders = Renders::new(&pipeline);
        let [apply, bake, bake_skin] = ["apply_lut", "bake", "bake_skin"].map(&pipeline);
        drop(pipeline); // it borrows `device`, which moves into Self below
        let uniform = |size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: size as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Ok(Self {
            renders,
            masked: Default::default(),
            apply,
            bake,
            bake_skin,
            params: uniform(std::mem::size_of::<Params>()),
            curves: uniform(CURVES * CURVE_RES * 4),
            no_lut: uniform(16),
            brushes: Default::default(),
            grain: vec![(None, layers(&device, 1, 1, 1).1)].into(),
            repeating: device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            raw: crate::raw::Pipelines::new(&device),
            low_memory: low_memory.into(),
            #[cfg(test)]
            max_test_buffer: u64::MAX.into(),
            name: format!("{} ({:?})", info.name, info.backend),
            device,
            queue,
        })
    }

    pub(crate) fn storage(&self, bytes: &[u8]) -> wgpu::Buffer {
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytes,
            usage: wgpu::BufferUsages::STORAGE,
        })
    }

    pub(crate) fn output(&self, bytes: u64) -> (wgpu::Buffer, wgpu::Buffer) {
        let buffer = |usage| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: bytes,
                usage,
                mapped_at_creation: false,
            })
        };
        (
            buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC),
            buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST),
        )
    }

    pub(crate) fn bind(&self, pipeline: &wgpu::ComputePipeline, entries: &[(u32, &wgpu::Buffer)]) -> wgpu::BindGroup {
        let entries: Vec<_> = entries.iter().map(|(b, buf)| (*b, buf.as_entire_binding())).collect();
        self.bind_all(pipeline, entries)
    }

    fn bind_all(
        &self,
        pipeline: &wgpu::ComputePipeline,
        entries: Vec<(u32, wgpu::BindingResource)>,
    ) -> wgpu::BindGroup {
        let entries: Vec<_> =
            entries.into_iter().map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource }).collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        })
    }

    pub fn upload(&self, photo: &Photo) -> GpuPhoto {
        let mut slot = None;
        self.upload_into(&mut slot, photo);
        slot.expect("just uploaded")
    }

    /// `photo` into `slot`, reusing its buffers when the size matches, so zoom
    /// and drag frames allocate nothing.
    pub(crate) fn upload_into(&self, slot: &mut Option<GpuPhoto>, photo: &Photo) {
        let p = self.photo_slot(slot, photo.width, photo.height);
        p.scene.set(false);
        p.alts.take();
        self.queue.write_buffer(&p.src, 0, bytemuck::cast_slice(&photo.pixels));
    }

    /// The photo buffers in `slot` for `w` × `h`: kept when the size matches, new otherwise.
    pub(crate) fn photo_slot<'a>(&self, slot: &'a mut Option<GpuPhoto>, w: u32, h: u32) -> &'a GpuPhoto {
        if slot.as_ref().is_none_or(|p| (p.width, p.height) != (w, h)) {
            let n = w as u64 * h as u64;
            let src = self.buffer(n * 16, wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC);
            let (out, staging) = self.output(n * 4);
            *slot = Some(GpuPhoto {
                src,
                out,
                staging,
                work: Default::default(),
                hdr: Default::default(),
                scene: Default::default(),
                alts: Default::default(),
                seen: Default::default(),
                width: w,
                height: h,
            });
        }
        slot.as_ref().expect("set above")
    }

    /// Develops `photo`'s RAW once more with each of `details`, its masks' own; `slots` keep their working buffers.
    #[allow(clippy::too_many_arguments)]
    fn develop_alts(
        &self,
        photo: &GpuPhoto,
        slots: &mut Vec<Option<GpuPhoto>>,
        raw: &GpuRaw,
        r: &Region,
        dev: &Develop,
        details: &[LocalDetail],
        profile: Profile,
        cache: bool,
    ) -> Result<(), String> {
        // Each keeps its working buffers for the next frame (~250 MB), or all share one's.
        let own = cache && details.len() <= 2 && !self.low_memory.get();
        slots.resize_with(if own { details.len() } else { details.len().min(1) }, || None);
        if details.is_empty() {
            photo.alts.take();
            return Ok(());
        }
        let size = photo.src.size();
        self.fits(size * details.len() as u64)?;
        let mut alts = photo.alts.borrow_mut();
        let n = details.len();
        let old = alts.take().filter(|a| a.1.len() == n);
        let buf = old.map_or_else(|| self.buffer(size * n as u64, wgpu::BufferUsages::COPY_DST), |a| a.0);
        for (i, detail) in details.iter().enumerate() {
            let slot = &mut slots[if own { i } else { 0 }];
            let dev = Develop { detail: detail.over(&dev.detail), ..*dev };
            self.develop_stages(slot, raw, r, photo.width, photo.height, &dev, profile, own)?;
            let mut enc = self.device.create_command_encoder(&Default::default());
            let src = &slot.as_ref().expect("developed above").src;
            enc.copy_buffer_to_buffer(src, 0, &buf, i as u64 * size, size);
            self.queue.submit([enc.finish()]);
        }
        *alts = Some((buf, details.to_vec()));
        Ok(())
    }

    pub fn upload_lut(&self, lut: &Lut3d) -> GpuLut {
        let data: Vec<[f32; 4]> = lut.data.iter().map(|&[r, g, b]| [r, g, b, 1.0]).collect();
        GpuLut { buf: self.storage(bytemuck::cast_slice(&data)), size: lut.size as u32 }
    }

    /// The film grain `grade` asks for.
    fn grain_film(&self, grade: &Grade) -> wgpu::TextureView {
        use crate::grain::{MIPS, SIDE, TONES, tile};
        let tiles = &mut *self.grain.borrow_mut();
        // In steps too small to see: a drag makes few.
        let roughness = (grade.params.grain_roughness / 5.0).round() as i32;
        let on = grade.params.grain != 0.0 || grade.masks.iter().any(|m| m.adjust.grain != 0.0);
        let wanted = on.then_some(roughness);
        if !tiles.iter().any(|t| t.0 == wanted) {
            let (texture, new) = layers(&self.device, SIDE as u32, TONES as u32, MIPS as u32);
            for (z, mips) in tile(roughness as f32 * 5.0).iter().enumerate() {
                for (m, px) in mips.iter().enumerate() {
                    let side = (SIDE >> m) as u32;
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &texture,
                            mip_level: m as u32,
                            origin: wgpu::Origin3d { x: 0, y: 0, z: z as u32 },
                            aspect: wgpu::TextureAspect::All,
                        },
                        px,
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side), rows_per_image: None },
                        wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                    );
                }
            }
            // The oldest goes.
            if tiles.len() > 4 {
                tiles.remove(1);
            }
            tiles.push((wanted, new));
        }
        tiles.iter().find(|t| t.0 == wanted).expect("made above").1.clone()
    }

    /// Memory ran short: less is kept between frames.
    pub(crate) fn low_memory(&self) -> bool {
        self.low_memory.get()
    }

    /// The masks for `grade.wgsl`, and their brush rasters.
    fn mask_buffers(&self, masks: &[Mask], developed: &[LocalDetail], seen: &Seen) -> (wgpu::Buffer, wgpu::Buffer) {
        const LAYER: u64 = (BRUSH_RES * BRUSH_RES) as u64;
        let b = &mut *self.brushes.borrow_mut();
        let guide = seen.guide.as_deref();
        let segment = |c: Concept| seen.segments.iter().find(|s| s.0 == c).map(|s| &*s.1);
        let shapes = || masks.iter().take(MAX).flat_map(|f| &f.parts).map(|p| &p.shape).filter(|s| s.is_raster());
        let holds = |l: &Raster, s: &Shape| match s {
            Shape::Brush { strokes } => l.holds(strokes, guide),
            Shape::Ai { what, grow, feather } => segment(*what).is_some_and(|s| l.holds_segment(s.id, *grow, *feather)),
            _ => false,
        };
        // Where each raster goes: where it is, where it was being painted, a place no other needs, a new one.
        // Nowhere for a concept still being looked for.
        let mut places: Vec<Option<usize>> = shapes().map(|s| b.layers.iter().position(|l| holds(l, s))).collect();
        for (i, s) in shapes().enumerate() {
            if places[i].is_some() || matches!(s, Shape::Ai { what, .. } if segment(*what).is_none()) {
                continue;
            }
            let free = |n: &usize| !places.contains(&Some(*n));
            let oldest = (0..b.layers.len()).filter(free).min_by_key(|&n| b.layers[n].used);
            let spare = oldest.filter(|_| b.layers.len() >= BRUSH_LAYERS);
            let continues = |l: &Raster| matches!(s, Shape::Brush { strokes } if l.continues(strokes, guide));
            let place = (0..b.layers.len()).filter(free).find(|&n| continues(&b.layers[n])).or(spare);
            let place = place.unwrap_or_else(|| {
                let mut enc = self.device.create_command_encoder(&Default::default());
                let usage = wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC;
                let buf = self.buffer(LAYER * (b.layers.len() + 1) as u64, usage);
                if let Some(old) = &b.buf {
                    enc.copy_buffer_to_buffer(old, 0, &buf, 0, old.size());
                }
                self.queue.submit([enc.finish()]);
                b.buf = Some(buf);
                b.layers.push(Default::default());
                b.layers.len() - 1
            });
            let pixels = match s {
                Shape::Ai { what, grow, feather } => {
                    let s = segment(*what).expect("checked above");
                    b.layers[place].outline(s, *grow, *feather)
                }
                Shape::Brush { strokes } => b.layers[place].paint(strokes, guide),
                _ => unreachable!("not a raster"),
            };
            self.queue.write_buffer(b.buf.as_ref().expect("made with its layer"), LAYER * place as u64, &pixels);
            places[i] = Some(place);
        }
        b.renders += 1;
        places.iter().flatten().for_each(|&n| b.layers[n].used = b.renders);
        let packed = pack(masks, developed, &places);
        (self.storage(bytemuck::cast_slice(&packed)), b.buf.clone().unwrap_or_else(|| self.no_lut.clone()))
    }

    fn write_params(&self, mut p: Params, w: u32, h: u32, lut_size: u32, split: f32) {
        (p.width, p.height, p.lut_size, p.split) = (w, h, lut_size, split);
        self.queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&p));
    }

    /// `grade` (its curves too) for rendering `photo`, which knows whether its alpha holds the scene.
    fn write_photo_params(&self, grade: &Grade, photo: &GpuPhoto, look: Option<&GpuLut>, split: f32) {
        let mut params = grade.params;
        params.scene = photo.scene.get() as u32;
        self.write_params(params, photo.width, photo.height, look.map_or(0, |l| l.size), split);
        self.queue.write_buffer(&self.curves, 0, bytemuck::cast_slice(&grade.curve_samples()));
    }

    /// Dispatches over `count` items, then copies `out` back through `staging`.
    fn run(
        &self,
        pipeline: &wgpu::ComputePipeline,
        bind: &wgpu::BindGroup,
        count: u32,
        out: &wgpu::Buffer,
        staging: &wgpu::Buffer,
    ) -> Vec<u8> {
        self.run_all(pipeline, bind, count, &[(out, staging)]).swap_remove(0)
    }

    /// Dispatches over `count` items, then copies each output back through its staging buffer.
    fn run_all(
        &self,
        pipeline: &wgpu::ComputePipeline,
        bind: &wgpu::BindGroup,
        count: u32,
        outputs: &[(&wgpu::Buffer, &wgpu::Buffer)],
    ) -> Vec<Vec<u8>> {
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            let (x, y) = crate::raw::grid(count);
            pass.dispatch_workgroups(x, y, 1);
        }
        for (out, staging) in outputs {
            enc.copy_buffer_to_buffer(out, 0, staging, 0, out.size());
        }
        self.queue.submit([enc.finish()]);
        for (_, staging) in outputs {
            staging.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("GPU readback failed"));
        }
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("GPU device lost");
        outputs
            .iter()
            .map(|(_, staging)| {
                let bytes = staging.slice(..).get_mapped_range().expect("map GPU readback").to_vec();
                staging.unmap();
                bytes
            })
            .collect()
    }

    /// Graded preview as RGBA8, optionally seen through a look LUT.
    pub fn render(&self, photo: &GpuPhoto, grade: &Grade, look: Option<&GpuLut>, split: f32) -> Vec<u8> {
        self.grade_pass(|r| &r.preview, photo, grade, look, split, &[(&photo.out, &photo.staging)]).swap_remove(0)
    }

    /// The graded preview with its HDR rendition (`grade.params.hdr_stops` > 0):
    /// RGBA8 sRGB as [`Gpu::render`], and RGBA16F in GTK's rec2100-linear.
    pub fn render_hdr(&self, photo: &GpuPhoto, grade: &Grade, look: Option<&GpuLut>, split: f32) -> (Vec<u8>, Vec<u8>) {
        let n = photo.width as u64 * photo.height as u64;
        let (hdr, hdr_staging) = photo.hdr.get_or_init(|| self.output(n * 8));
        let outputs = [(&photo.out, &photo.staging), (hdr, hdr_staging)];
        let [sdr, hdr] = <[_; 2]>::try_from(self.grade_pass(|r| &r.preview_hdr, photo, grade, look, split, &outputs))
            .expect("two outputs");
        (sdr, hdr)
    }

    /// The graded photo for export, appended to `into` as 16-bit RGB: as
    /// [`Gpu::render`] without overlay or split. With `grade.params.hdr_stops`
    /// set, each pixel's HDR gain (log2 over the stops, 16-bit) goes to `gains`.
    pub fn render16(
        &self,
        photo: &GpuPhoto,
        grade: &Grade,
        look: Option<&GpuLut>,
        into: &mut Vec<u16>,
        gains: &mut Vec<u16>,
    ) {
        // shortcut: new output buffers per tile; keep them per export if allocation shows in profiles.
        let (out, staging) = self.output(photo.width as u64 * photo.height as u64 * 8);
        let rgba = self.grade_pass(|r| &r.export16, photo, grade, look, 0.0, &[(&out, &staging)]).swap_remove(0);
        // A Vec<u8> may be unaligned for a u16 cast: read the little-endian pairs.
        let px = rgba.as_chunks::<8>().0;
        into.extend(px.iter().flat_map(|p| [0, 2, 4].map(|i| u16::from_le_bytes([p[i], p[i + 1]]))));
        if grade.params.hdr_stops > 0.0 {
            gains.extend(px.iter().map(|p| u16::from_le_bytes([p[6], p[7]])));
        }
    }

    /// `photo` through the grade and `look` with `pipeline`, read back from `outputs`
    /// (bound at 3, then 6: the SDR result, then the HDR preview's).
    #[allow(clippy::too_many_arguments)]
    fn grade_pass(
        &self,
        pipeline: impl Fn(&Renders) -> &wgpu::ComputePipeline,
        photo: &GpuPhoto,
        grade: &Grade,
        look: Option<&GpuLut>,
        split: f32,
        outputs: &[(&wgpu::Buffer, &wgpu::Buffer)],
    ) -> Vec<Vec<u8>> {
        self.write_photo_params(grade, photo, look, split);
        let lut = look.map_or(&self.no_lut, |l| &l.buf);
        // Masks all off cost nothing.
        let masked = grade.params.mask_show > 0 || grade.masks.iter().any(|m| m.on && m.amount > 0.0);
        let pipeline = pipeline(if masked {
            self.masked.get_or_init(|| Renders::new(shader(&self.device, "grade.wgsl", GRADE)))
        } else {
            &self.renders
        });
        let mut entries = vec![(0, &self.params), (1, &self.curves), (2, &photo.src), (5, lut)];
        let alts = photo.alts.borrow();
        let buffers = masked.then(|| {
            let developed = alts.as_ref().map_or(&[][..], |a| &a.1);
            self.mask_buffers(&grade.masks, developed, &photo.seen.borrow())
        });
        if let Some((masks, brushes)) = &buffers {
            entries.extend([(7, masks), (8, brushes), (9, alts.as_ref().map_or(&self.no_lut, |a| &a.0))]);
        }
        entries.extend([3, 6].into_iter().zip(outputs.iter().map(|o| o.0)));
        let film = self.grain_film(grade);
        let mut entries: Vec<_> = entries.into_iter().map(|(b, buf)| (b, buf.as_entire_binding())).collect();
        entries.push((10, wgpu::BindingResource::TextureView(&film)));
        entries.push((11, wgpu::BindingResource::Sampler(&self.repeating)));
        let bind = self.bind_all(pipeline, entries);
        self.run_all(pipeline, &bind, photo.width * photo.height, outputs)
    }

    /// Photo seen through an external LUT (tetrahedral), as RGBA8, its skin protected as `params` ask.
    pub fn apply_lut(&self, photo: &GpuPhoto, params: Params, lut: &GpuLut, split: f32) -> Vec<u8> {
        self.write_params(params, photo.width, photo.height, lut.size, split);
        let bind = self.bind(&self.apply, &[(0, &self.params), (2, &photo.src), (3, &photo.out), (5, &lut.buf)]);
        self.run(&self.apply, &bind, photo.width * photo.height, &photo.out, &photo.staging)
    }

    /// Evaluates the grade exactly on every lattice point of an N³ cube.
    pub fn bake(&self, grade: &Grade, size: usize, title: String) -> Lut3d {
        let n = (size * size * size) as u32;
        self.write_params(grade.params, 0, 0, size as u32, 0.0);
        self.queue.write_buffer(&self.curves, 0, bytemuck::cast_slice(&grade.curve_samples()));
        let (out, staging) = self.output(n as u64 * 16);
        let bind = self.bind(&self.bake, &[(0, &self.params), (1, &self.curves), (4, &out)]);
        let data = lattice(&self.run(&self.bake, &bind, n, &out, &staging));
        Lut3d { title, size, data, format: Default::default() }
    }

    /// `looked`, a grade and the looks after it, with the skin protected as `params` ask.
    fn bake_skin(&self, params: Params, looked: Lut3d) -> Lut3d {
        if params.skin == 0.0 && params.skin_even == 0.0 {
            return looked;
        }
        let n = looked.data.len() as u32;
        self.write_params(params, 0, 0, looked.size as u32, 0.0);
        let (out, staging) = self.output(n as u64 * 16);
        let lut = self.upload_lut(&looked);
        let bind = self.bind(&self.bake_skin, &[(0, &self.params), (4, &out), (5, &lut.buf)]);
        Lut3d { data: lattice(&self.run(&self.bake_skin, &bind, n, &out, &staging)), ..looked }
    }
}

/// A baked lattice as read back.
fn lattice(bytes: &[u8]) -> Vec<[f32; 3]> {
    bytemuck::cast_slice::<u8, [f32; 4]>(bytes).iter().map(|&[r, g, b, _]| [r, g, b]).collect()
}

impl Gpu {
    /// The grade followed by `look` (as on the Grade page) on an N³ lattice.
    pub fn bake_with_look(&self, grade: Grade, look: Stack, size: usize, title: String) -> Lut3d {
        if look.layers.is_empty() {
            return self.bake(&grade, size, title);
        }
        let params = grade.params;
        let base = ThumbBase { grade, looks: look, input: Profile::Standard };
        // Grade baked on the export lattice itself, so its nodes are exact.
        let looked = base.compose(size, &|g| Arc::new(self.bake(g, size, String::new())));
        self.bake_skin(params, Lut3d { title, ..looked })
    }
}

// ------------------------------------------------------------------ worker

/// What the LUT browser renders its thumbnails on: the Grade page's result,
/// handed back to each LUT in the source's own signal.
#[derive(Clone, Debug)]
pub struct ThumbBase {
    pub grade: Grade,
    /// The look LUTs, fed with the grade's output (Standard).
    pub looks: Stack,
    /// Profile of the source signal, which the browsed LUTs expect.
    pub input: Profile,
}

impl ThumbBase {
    /// grade → looks → back to `input`, on an N³ lattice. The skin is left to protect: from the looks too, so after them.
    fn compose(&self, size: usize, bake: &dyn Fn(&Grade) -> Arc<Lut3d>) -> Lut3d {
        let mut grade = self.grade.clone();
        grade.bypass(Stage::Skin);
        // Nor the hues it looks for, so that moving them bakes nothing again.
        (grade.params.skin_hue, grade.params.skin_range) = (0.0, 0.0);
        let grade = Layer { source: Source::Grade(Box::new(grade)), intensity: 1.0, input: self.input };
        let back = Layer { source: Source::Convert(self.input), intensity: 1.0, input: self.input };
        let looks = match self.looks.blend {
            // Mixed looks all take the grade's output: pre-mix them into one step.
            Blend::Mix if !self.looks.layers.is_empty() => vec![Layer {
                source: Source::Lut(Arc::new(lab::compose(&self.looks, size, bake))),
                intensity: 1.0,
                input: self.looks.input,
            }],
            _ => self.looks.layers.clone(),
        };
        let layers = std::iter::once(grade).chain(looks).chain([back]).collect();
        lab::compose(&Stack { input: self.input, layers, blend: Blend::Chain }, size, bake)
    }
}

/// `lut` applied after `base`: lut(base(c)) on base's lattice.
fn after(base: &Lut3d, lut: &Lut3d) -> Lut3d {
    let data = base.data.iter().map(|&c| lut.sample(c)).collect();
    Lut3d { title: lut.title.clone(), size: base.size, data, format: lut.format }
}

pub enum Job {
    /// The photo opened and its file: what brushes that follow edges and AI masks look at.
    SetDecoded(Decoded, PathBuf),
    /// Downloads a network, or stops doing it; answered by `Done::AiMasks` or, one that deblurs, `Done::Deblur`.
    GetModel(Model),
    StopModel(Model),
    SetPhoto(Arc<Photo>),
    /// A RAW to develop on the GPU from now on (replaces the previous one);
    /// answered by `Done::RawLoaded` with the same generation.
    LoadRaw(u64, PathBuf, Arc<RawData>),
    /// The loaded RAW developed into what the grade renders: the fitted
    /// photo (`view: false`, also feeds the thumbnails) or a zoomed view.
    DevelopRaw {
        generation: u64,
        region: Region,
        width: u32,
        height: u32,
        develop: Develop,
        /// Each mask's own detail (`masks::details`).
        details: Vec<LocalDetail>,
        profile: Profile,
        view: bool,
        /// The span of the crop a view shows (`Zoom::view_past`).
        span: [f32; 4],
    },
    /// Mean camera RGB around a point of the loaded RAW (white-balance picker).
    SampleRaw {
        at: [f32; 2],
        radius: u32,
        /// Its lens correction moves what is shown at `at`.
        detail: Box<crate::develop::Detail>,
    },
    /// LUTs applied after the grade on the Grade page (empty = none).
    SetLook(Stack),
    /// Base of the LUT browser thumbnails; None = neutral grade and no looks.
    SetThumbBase(Option<ThumbBase>),
    Render(Grade, f32),
    /// The whole photo graded while a zoomed view is shown (`Done::Base`): under the view, it fills
    /// what a pinch or a drag uncovers before the view made for it arrives.
    RenderBase(Grade, f32),
    /// The filmstrip photos on screen (already preview-sized), by id.
    SetRoll(Vec<(u64, Arc<Photo>)>),
    /// Each frame's grade; the look LUT only on the frame of the open photo.
    RenderRoll(Vec<(u64, Grade)>, Option<u64>),
    /// Colour transfer from `source` (decoded by `input`, otherwise ungraded)
    /// to a display-referred reference; `generation` lets the UI drop
    /// results it no longer wants. A small copy of the photo is plenty.
    Match {
        generation: u64,
        source: Arc<Photo>,
        reference: Arc<Photo>,
        input: Grade,
    },
    /// A zoomed view to render instead of the photo, and the span of the crop it shows
    /// (`Zoom::view_past`); the thumbnails keep the photo.
    SetView(Arc<Photo>, [f32; 4]),
    /// Thumbnails of the LUT files, read one at a time; `generation` lets
    /// the UI drop stale results.
    Gallery(u64, Arc<Vec<PathBuf>>),
    /// Preview of a LUT Lab stack on the current photo.
    Lab {
        stack: Stack,
        split: f32,
    },
    ExportLab {
        stack: Stack,
        size: usize,
        format: Format,
        title: String,
        path: PathBuf,
    },
    /// The open photo, developed and graded at full resolution, to a file.
    ExportPhoto(Box<PhotoExport>),
    /// The whole photo graded as exported (no zoom, overlay or split), at
    /// preview size: what the export dialog estimates the JPEG size from.
    ExportFrame(Grade),
    /// The grade followed by its look LUTs.
    Export {
        grade: Grade,
        look: Stack,
        size: usize,
        format: Format,
        title: String,
        path: PathBuf,
    },
}

/// What `Job::ExportPhoto` writes, and from what.
#[derive(Clone)]
pub struct PhotoExport {
    /// The open photo: a RAW is the one loaded on the GPU.
    pub decoded: Decoded,
    /// Its file: read again if the GPU no longer holds the RAW.
    pub source: PathBuf,
    /// The crop, in full-resolution pixels.
    pub crop: Region,
    pub develop: Develop,
    pub profile: Profile,
    /// The grade as previewed (input set to `profile`), and its look LUTs. For the HDR formats,
    /// `grade.params.hdr_stops` is the headroom in stops over SDR white (as for `Job::ExportFrame`).
    pub grade: Grade,
    pub look: Stack,
    pub format: PhotoFormat,
    pub quality: u8,
    pub path: PathBuf,
    /// Set by the UI to stop between tiles.
    pub cancel: Arc<AtomicBool>,
    /// The metadata the file embeds.
    pub tags: crate::meta::Tags,
}

#[derive(Clone, Copy, PartialEq)]
enum Slot {
    Grade,
    Gallery,
    Lab,
    Look,
    Roll,
    DevelopFit,
    DevelopView,
}

impl Slot {
    const COUNT: usize = Slot::DevelopView as usize + 1;
}

impl Job {
    /// Jobs whose newer instance makes older ones pointless.
    fn slot(&self) -> Option<Slot> {
        match self {
            Job::Render(..) => Some(Slot::Grade),
            Job::Gallery(..) => Some(Slot::Gallery),
            Job::Lab { .. } => Some(Slot::Lab),
            Job::SetLook(..) => Some(Slot::Look),
            Job::RenderRoll(..) => Some(Slot::Roll),
            Job::DevelopRaw { view: false, .. } => Some(Slot::DevelopFit),
            Job::DevelopRaw { view: true, .. } => Some(Slot::DevelopView),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum Done {
    Failed(String),
    Graded {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        /// The HDR rendition (RGBA16F, GTK's rec2100-linear) when the preview asked for it.
        hdr: Option<Vec<u8>>,
        /// None while a mask covers the photo.
        scopes: Option<Scopes>,
        /// The span of the crop it shows (a zoomed view's, `Zoom::view_past`; else `WHOLE`).
        span: [f32; 4],
    },
    /// The whole photo, graded under a zoomed view (`Job::RenderBase`).
    Base {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Lab {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Thumb {
        generation: u64,
        index: usize,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Exported(Result<PathBuf, String>),
    /// Photo export: fraction done, then the file written (`None`: cancelled).
    ExportProgress(f32),
    PhotoExported(Result<Option<PathBuf>, String>),
    /// `Job::ExportFrame`: the frame as exported (HDR gains with `hdr_stops` set).
    ExportFrame(Exported),
    RollFrame {
        id: u64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Matched(u64, Match),
    /// A RAW is on the GPU: its small CPU copy, camera and full size.
    RawLoaded(u64, PathBuf, Result<Decoded, String>),
    /// What `Job::DevelopRaw` produced, now also what the grade renders.
    Developed {
        generation: u64,
        view: bool,
        profile: Profile,
        /// A small CPU copy of the fitted photo, which `SetPhoto` takes back to show it
        /// (`None` for views: nobody reads them back; and for a fitted photo that could not be developed).
        photo: Option<Arc<Photo>>,
        /// GPU seconds per output pixel of a fitted develop, measured to its
        /// readback (0 for views): what an adaptive preview sizes drafts by.
        cost: f32,
    },
    /// What `Job::SampleRaw` read: as-shot-balanced camera RGB.
    Sampled([f32; 3]),
    /// AI noise reduction of the RAW of this load generation: fraction done,
    /// then ready (develop again to see it), or why it cannot run.
    AiProgress(u64, f32),
    AiReady(u64),
    AiFailed(u64, String),
    AiMasks(AiMasks),
    Deblur(Deblur),
}

/// What the AI masks are up to.
#[derive(Debug)]
pub enum AiMasks {
    /// The photo's masks need a network that is not here.
    Missing(Model),
    Downloading(Model, f32),
    /// Looking for these.
    Looking(Vec<Concept>),
    /// Done, or stopped: render again.
    Ready,
    /// As `Ready`; but these are not in the photo.
    NotFound(Vec<Concept>),
    Failed(String),
}

/// What the deblurring is up to.
#[derive(Debug, Default)]
pub enum Deblur {
    /// Nothing to say.
    #[default]
    Idle,
    /// It needs a network that is not here; and why its download failed, if it did.
    Missing(Model, String),
    Downloading(Model, f32),
    /// The fraction done.
    Running(f32),
    /// Done: develop again to see it.
    Ready,
    Failed(String),
}

type Sharpened = Result<Vec<[f32; 3]>, String>;

/// The loaded RAW being deblurred by `deblur::MODELS[which]`: the fraction done, then its pixels.
struct Deblurring {
    which: usize,
    /// Of this `GpuRaw`, as the AI denoised it or not.
    raw: u64,
    denoised: bool,
    said: mpsc::Receiver<Result<f32, Sharpened>>,
    cancel: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

impl Deblurring {
    /// `level`: what it sees (`Gpu::read_whole`).
    fn start(raw: &GpuRaw, level: Vec<f32>, which: usize, denoised: bool) -> Self {
        let (tx, said) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (stop, size) = (cancel.clone(), raw.size());
        let thread = std::thread::spawn(move || {
            let (model, size) = (deblur::MODELS[which], (size.0 as usize, size.1 as usize));
            let px = crate::raw::unpack_level(&level);
            drop(level);
            let run = || deblur::run(model, px, size, &stop, &|f| drop(tx.send(Ok(f))));
            let end = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err("the network failed".into()));
            // Stopped: nobody listens.
            if let Some(end) = end.transpose() {
                let _ = tx.send(Err(end));
            }
        });
        Self { which, raw: raw.id, denoised, said, cancel, thread }
    }
}

/// The deblurring of the loaded RAW.
#[derive(Default)]
struct Deblurs {
    /// What to deblur, the network at it, and why those that failed did (tried again when asked for again).
    blurs: Blurs,
    run: Option<Deblurring>,
    failed: [Option<String>; 2],
    /// A network told to stop, which first ends the tile it is at: one at a time is in the GPU's memory.
    stopping: Option<std::thread::JoinHandle<()>>,
    /// The network the front-end was told is missing.
    told: Option<Model>,
}

impl Deblurs {
    /// Stops the network at work.
    fn stop(&mut self) {
        if let Some(run) = self.run.take() {
            run.cancel.store(true, Ordering::Relaxed);
            self.stopping = Some(run.thread);
        }
    }

    /// The same, and waits for it.
    fn end(&mut self) {
        self.stop();
        let _ = self.stopping.take().map(|t| t.join());
    }

    /// Another photo.
    fn reset(&mut self) {
        self.stop();
        (self.blurs, self.failed, self.told) = Default::default();
    }

    /// Why a network that is asked for failed.
    fn failure(&self) -> Option<&String> {
        (0..2).filter(|&i| self.blurs.wanted[i]).find_map(|i| self.failed[i].as_ref())
    }
}

impl Drop for Deblurs {
    fn drop(&mut self) {
        // Waited for: the app may be quitting, and NVIDIA's libraries do not survive that at work.
        self.end();
    }
}

/// What the shown photo's development and its masks ask of the networks that deblur.
#[derive(Clone, Copy, Default, PartialEq)]
struct Blurs {
    wanted: [bool; 2],
    /// Of the RAW as the AI denoised it.
    denoised: bool,
}

impl Blurs {
    fn of(develop: &Develop, details: &[LocalDetail]) -> Self {
        let all = details.iter().map(|d| d.over(&develop.detail)).chain([develop.detail]);
        let wanted = all.map(|d| deblur::amounts(&d)).fold([false; 2], |w, a| [w[0] || a[0] > 0.0, w[1] || a[1] > 0.0]);
        Self { wanted, denoised: develop.detail.nr_ai }
    }
}

/// What moves things in `d` shown with `detail`: nothing in a raster, which no lens correction touches.
fn geometry(d: &Decoded, detail: &crate::develop::Detail) -> crate::develop::Detail {
    if d.is_raw() { detail.geometry() } else { Default::default() }
}

/// The concepts looked for in a photo.
#[derive(Clone)]
struct Look {
    decoded: Decoded,
    path: PathBuf,
    geometry: crate::develop::Detail,
    concepts: Vec<Concept>,
}

impl Look {
    /// What it finds in `photo`; a network that panics has failed.
    fn run(&self, photo: &Photo) -> segment::Found {
        let look = || segment::look(photo, &self.path, &self.geometry, &self.concepts);
        catch_unwind(AssertUnwindSafe(look)).unwrap_or_else(|_| Err("the network failed".into()))
    }
}

/// A network being downloaded: the fraction done, then how it ended. Dropped, it stops.
struct Download {
    model: Model,
    said: mpsc::Receiver<Result<f32, Result<(), String>>>,
    cancel: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Download {
    fn start(model: Model) -> Self {
        let (tx, said) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let thread = std::thread::spawn(move || {
            let end = segment::download(model, &stop, |f| drop(tx.send(Ok(f))));
            let _ = tx.send(Err(end));
        });
        Self { model, said, cancel, thread: Some(thread) }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        // Waited for: the app may be quitting, and `curl` would go on without it.
        self.cancel.store(true, Ordering::Relaxed);
        let _ = self.thread.take().map(|t| t.join());
    }
}

/// A filmstrip photo on the GPU and the grade its frame was last rendered with.
struct RollFrame {
    id: u64,
    photo: Arc<Photo>,
    gpu: GpuPhoto,
    /// With the look LUT or not.
    last: Option<(Grade, bool)>,
}

#[derive(Default)]
struct Worker {
    /// The RAW being edited, at full resolution.
    raw: Option<GpuRaw>,
    /// Its CPU data, kept to reload it when `Detail::ca_correct` flips and
    /// for the AI, and whether `raw` was loaded CA-corrected (the last flag asked for).
    raw_data: Option<Arc<RawData>>,
    /// The camera of the `Decoded` this RAW was handed out as: an export proves it is that photo.
    raw_camera: Option<Arc<crate::develop::Camera>>,
    raw_ca: bool,
    /// The CA-corrected data, computed once per photo (`None` inside: not a Bayer RAW).
    ca_data: Option<Option<Arc<RawData>>>,
    /// The photo open, the detail it is shown with, and what brushes follow of it.
    decoded: Option<(Decoded, PathBuf)>,
    detail: crate::develop::Detail,
    guide: Option<(Decoded, crate::develop::Detail, Arc<Guide>)>,
    /// The concepts found in the photo open, and with which geometry; `None`: it failed.
    segments: Vec<(Concept, crate::develop::Detail, Option<Arc<Segment>>)>,
    /// The networks the front-end was told it needs.
    told: Vec<Model>,
    /// The concepts being looked for, and the networks being downloaded.
    looking: Option<(Look, mpsc::Receiver<segment::Found>)>,
    downloads: Vec<Download>,
    deblurs: Deblurs,
    /// The whole (cropped) uploaded photo — a raster or the test chart — and its pixels.
    fit: Option<GpuPhoto>,
    source: Option<Arc<Photo>>,
    /// The whole (cropped) RAW developed on the GPU, and its small CPU copy
    /// (`Done::Developed`), which `SetPhoto` hands back to show it again.
    raw_fit: Option<GpuPhoto>,
    raw_small: Option<Arc<Photo>>,
    /// `raw_fit` is the photo shown, not `fit`.
    show_raw: bool,
    /// A zoomed view, rendered instead of the whole photo while there is one, and the span of the crop it shows.
    view: Option<GpuPhoto>,
    view_span: [f32; 4],
    /// The masks' own develops of the whole RAW, and of the view.
    alt_slots: [Vec<Option<GpuPhoto>>; 2],
    /// Scratch slot of the small CPU copy of the developed RAW.
    small_slot: Option<GpuPhoto>,
    thumb: Option<GpuPhoto>,
    /// The photo `thumb` was downscaled from: the RAW's small copy, a raster or the test chart.
    thumb_src: Option<Arc<Photo>>,
    /// Composite of the Grade page's look LUTs.
    look: Option<GpuLut>,
    /// What thumbnails are rendered on (grade + looks), composed at 33³, and the skin to protect after them.
    base: Option<(Lut3d, Params)>,
    /// Thumbnail pass in progress: generation, LUT files, next index.
    // ponytail: each pass re-reads the files (no lattice cache, keeps memory flat
    // for big libraries); cache by path + mtime if passes get slow.
    gallery: Option<(u64, Arc<Vec<PathBuf>>, usize)>,
    /// Filmstrip photos on the GPU, by id: a new strip only uploads the
    /// photos it did not have. Each keeps
    /// the grade it was last rendered with, so only stale frames re-render.
    roll: Vec<RollFrame>,
    /// Last grade baked for the Lab, reused until the grade changes.
    grade_lut: std::cell::RefCell<Option<(Grade, Arc<Lut3d>)>>,
    #[cfg(feature = "ai")]
    ai: Ai,
}

/// AI noise reduction of the loaded RAW, run a tile per worker turn.
#[cfg(feature = "ai")]
#[derive(Default)]
struct Ai {
    /// The Bayer and linear networks, each loaded on first use (or why it could not be).
    nets: [Option<Result<crate::ai::UNet, String>>; 2],
    /// The loaded RAW's load generation.
    generation: u64,
    run: Option<crate::ai::AiRun>,
    /// Why this RAW cannot be denoised: not retried until another loads,
    /// only said again each time AI is picked again.
    failed: Option<String>,
    /// AI was asked for by the last develop.
    on: bool,
}

/// Longest side of the CPU copy of each developed RAW frame.
const SMALL_COPY: u32 = 512;

/// What an export tile costs besides its pixels (buffers, a submission, a wait), in pixels developed: about.
const EXPORT_TILE_COST: u64 = 1 << 20;
/// Linear working buffer per export tile, margin included: with its two
/// scratch buffers about 600 MB of VRAM.
const EXPORT_TILE_BYTES: u64 = 192 << 20;
/// The same when GPU memory is short.
const EXPORT_TILE_BYTES_LOW: u64 = 48 << 20;
/// Tiles start at multiples of this many pixels, for the detail tools' pyramids (six levels) and reduced
/// grids to fall where they do in the whole photo: no seams.
const EXPORT_ALIGN: u32 = 64;

/// The tile budget for `e`: EXPORT_TILE_BYTES, raised until a strip as wide as the photo keeps at least
/// twice the detail tools' margin as rows of its own; with `low` memory, less: slower. `export_photo`
/// still caps it at the GPU's buffer limits.
fn export_budget(e: &PhotoExport, low: bool) -> u64 {
    let margin = export_margin(e);
    let normal = EXPORT_TILE_BYTES.max(strip_bytes(e, 2 * margin + EXPORT_ALIGN as u64));
    if low { EXPORT_TILE_BYTES_LOW.max(strip_bytes(e, (margin / 2).max(256))).min(normal) } else { normal }
}

/// What each tile of `e` develops all round for the detail tools (at full resolution, 1 px per px).
fn export_margin(e: &PhotoExport) -> u64 {
    let own = &e.develop.detail;
    let all = details(&e.grade.masks);
    let support = all.iter().map(|d| d.over(own)).chain([*own]).map(|d| d.support()).fold(0.0, f32::max);
    if e.decoded.is_raw() { support.ceil() as u64 } else { 0 }
}

/// The linear working buffer of a strip of `rows` rows of `e`, its margin included.
fn strip_bytes(e: &PhotoExport, rows: u64) -> u64 {
    let (w, margin) = (Decoded::fit_size(&e.crop, u32::MAX).0 as u64, export_margin(e));
    (w + 2 * margin) * 16 * (rows + 2 * margin)
}

/// The size of the tiles a `w` × `h` photo is developed in: of those whose linear buffer, `margin` included
/// all round, takes at most `bytes`, the ones that develop the fewest pixels in all, as neighbours develop
/// each other's margins again (strips as wide as the photo would be mostly margin). `shares` developed copies
/// of a tile, without the margin, share as many bytes; `around` is what masks read past its edges.
/// `None`: too little memory.
fn tile_size([w, h]: [u32; 2], margin: u64, around: u64, bytes: u64, shares: u64) -> Option<[u32; 2]> {
    // Smaller tiles would take minutes for the margins alone.
    let align = EXPORT_ALIGN as u64;
    let least = (margin / 4).max(align);
    let (w, h) = (w as u64, h as u64);
    let of = |columns: u64| {
        let tw = if columns > 1 { w.div_ceil(columns).next_multiple_of(align) } else { w };
        let wide = (tw + 2 * around).min(w);
        let rows = (bytes / 16 / (wide + 2 * margin)).saturating_sub(2 * margin).min(bytes / shares / 16 / wide);
        let rows = if rows < h { rows.saturating_sub(2 * around) / align * align } else { h };
        if rows < least.min(h) || tw < least.min(w) {
            return None;
        }
        let th = h.div_ceil(h.div_ceil(rows)).next_multiple_of(align).min(rows);
        let (columns, rows) = (w.div_ceil(tw), h.div_ceil(th));
        let developed = |n: u64, tiles: u64| n + 2 * margin * tiles + 2 * around * (tiles - 1);
        let work = developed(w, columns) * developed(h, rows) + columns * rows * EXPORT_TILE_COST;
        Some((work, [tw as u32, th as u32]))
    };
    (1..=w.div_ceil(least)).filter_map(of).min_by_key(|t| t.0).map(|t| t.1)
}

const NO_ROOM: &str = "not enough graphics memory: close other applications and try again";

/// A caught panic is wgpu's for a failed allocation.
fn out_of_memory(e: &(dyn std::any::Any + Send)) -> bool {
    panic_text(e).is_some_and(|t| t.contains("Out of Memory"))
}

/// What a caught panic says.
fn panic_text(e: &(dyn std::any::Any + Send)) -> Option<&str> {
    e.downcast_ref::<&str>().copied().or_else(|| e.downcast_ref::<String>().map(String::as_str))
}

/// Lattice the look LUTs are composed on for export (the preview uses 33³).
const EXPORT_LOOK: usize = 65;
/// The lattice the preview, the LUT Lab and the thumbnails compose looks at.
const PREVIEW_LOOK: usize = 33;

impl Worker {
    /// The thumbnails' source: downscaled and uploaded only when it is another photo.
    fn set_thumb(&mut self, gpu: &Gpu, p: &Arc<Photo>) {
        if !self.thumb_src.as_ref().is_some_and(|t| Arc::ptr_eq(t, p)) {
            gpu.upload_into(&mut self.thumb, &p.downscaled(THUMB_MAX));
            self.thumb_src = Some(p.clone());
        }
    }

    /// What renders: the zoomed view, else the whole photo (RAW or uploaded).
    fn shown(&self) -> Option<&GpuPhoto> {
        self.view.as_ref().or(self.whole())
    }

    /// The whole photo shown: the developed RAW or the uploaded one.
    fn whole(&self) -> Option<&GpuPhoto> {
        if self.show_raw { self.raw_fit.as_ref() } else { self.fit.as_ref() }
    }

    /// Renders the next gallery thumbnail; false once the pass is done.
    fn gallery_step(&mut self, gpu: &Gpu, notify: &impl Fn(Done)) -> bool {
        let (Some((generation, paths, index)), Some(th)) = (&mut self.gallery, &self.thumb) else {
            return false;
        };
        let (generation, i) = (*generation, *index);
        *index += 1;
        if let Some(Ok(lut)) = paths.get(i).map(|p| Lut3d::load(p)) {
            let (lut, params) = match &self.base {
                Some((base, params)) => (after(base, &lut), *params),
                None => (lut, Params::default()),
            };
            let rgba = gpu.apply_lut(th, params, &gpu.upload_lut(&lut), 0.0);
            notify(Done::Thumb { generation, index: i, width: th.width, height: th.height, rgba });
        }
        if i + 1 >= paths.len() {
            self.gallery = None;
        }
        self.gallery.is_some()
    }

    fn bake_cached(&self, gpu: &Gpu, g: &Grade) -> Arc<Lut3d> {
        if let Some((cached, lut)) = &*self.grade_lut.borrow()
            && (&cached.params, &cached.curves) == (&g.params, &g.curves)
        {
            return lut.clone();
        }
        let lut = Arc::new(gpu.bake(g, lab::SOURCE_SIZE, String::new()));
        *self.grade_lut.borrow_mut() = Some((g.clone(), lut.clone()));
        lut
    }

    /// The CPU data `raw` was loaded from: CA-corrected or not.
    #[cfg(feature = "ai")]
    fn loaded(&self) -> Option<Arc<RawData>> {
        self.ca_data.clone().flatten().filter(|_| self.raw_ca).or_else(|| self.raw_data.clone())
    }

    /// Starts denoising the loaded RAW when `on` and it was not yet; stops when not `on`.
    #[cfg(feature = "ai")]
    fn ai_begin(&mut self, gpu: &Gpu, on: bool, notify: &impl Fn(Done)) {
        let data = self.loaded();
        let ai = &mut self.ai;
        let was_on = std::mem::replace(&mut ai.on, on);
        let picked = on && !was_on;
        if !on {
            ai.run = None;
            return;
        }
        if let Some(e) = ai.failed.clone().filter(|_| picked) {
            notify(Done::AiFailed(ai.generation, e));
        }
        let (Some(raw), Some(data)) = (&self.raw, &data) else { return };
        if raw.ai.is_some() || ai.run.is_some() || ai.failed.is_some() {
            return;
        }
        let variant = crate::ai::variant(data);
        let net = ai.nets[variant as usize].get_or_insert_with(|| {
            let dir = crate::ai::models_dir().ok_or("AI models not installed")?;
            Ok(crate::ai::UNet::new(gpu, &crate::ai::Weights::load(&dir, variant)?))
        });
        let started = net.as_ref().map_err(Clone::clone).and_then(|_| gpu.ai_start(data, gpu.ai_tile_edge()?));
        match started {
            Ok(run) => {
                ai.run = Some(run);
                notify(Done::AiProgress(ai.generation, 0.0));
            }
            Err(e) => {
                ai.failed = Some(e.clone());
                notify(Done::AiFailed(ai.generation, e));
            }
        }
    }

    /// Runs the next AI tile; false once no run is left.
    fn ai_step(&mut self, gpu: &Gpu, notify: &impl Fn(Done)) -> bool {
        #[cfg(feature = "ai")]
        {
            let data = self.loaded();
            let ai = &mut self.ai;
            let (Some(run), Some(raw), Some(data)) = (&mut ai.run, &mut self.raw, &data) else { return false };
            let Some(Ok(net)) = &ai.nets[run.variant as usize] else { return false };
            if let Err(e) = gpu.ai_step(run, net) {
                (ai.run, ai.failed) = (None, Some(e.clone()));
                notify(Done::AiFailed(ai.generation, e));
                return false;
            }
            notify(Done::AiProgress(ai.generation, run.progress()));
            if !run.done() {
                return true;
            }
            let level0 = ai.run.take().expect("stepped above").level0;
            raw.ai = Some(gpu.mips(data, level0));
            notify(Done::AiReady(ai.generation));
            false
        }
        #[cfg(not(feature = "ai"))]
        {
            let _ = (gpu, notify);
            false
        }
    }

    /// The RAW loaded is to be deblurred as `blurs` says from now on.
    fn deblur(&mut self, blurs: Blurs, notify: &impl Fn(Done)) {
        let d = &mut self.deblurs;
        for i in 0..2 {
            if d.blurs.wanted[i] && !blurs.wanted[i] {
                // What was said of it is no more.
                (d.failed[i], d.told) = (None, None);
                notify(Done::Deblur(Deblur::Idle));
            }
        }
        d.blurs = blurs;
    }

    /// The networks the RAW still waits for, and whether they are to see it denoised.
    fn blurred(&self) -> (Vec<usize>, bool) {
        let (Some(raw), d) = (&self.raw, &self.deblurs) else { return (Vec::new(), false) };
        let denoised = d.blurs.denoised && raw.ai.is_some();
        let done = |i: usize| d.failed[i].is_some() || raw.sharp[i].as_ref().is_some_and(|s| s.denoised == denoised);
        ((0..2).filter(|&i| d.blurs.wanted[i] && !done(i)).collect(), denoised)
    }

    /// Goes on deblurring the loaded RAW; true while there is something to wait for.
    fn deblur_step(&mut self, gpu: &Gpu, notify: &impl Fn(Done)) -> bool {
        let (left, denoised) = self.blurred();
        // The AI's noise reduction first: the networks would sharpen the noise too. And the masks': SAM 3 takes 10 GB of
        // the GPU's memory for a few seconds, too much for another beside it.
        #[cfg(feature = "ai")]
        let wait = self.ai.run.is_some() || self.looking.is_some();
        #[cfg(not(feature = "ai"))]
        let wait = self.looking.is_some();
        // Nothing to do yet.
        let left = if wait { Vec::new() } else { left };
        let id = self.raw.as_ref().map(|r| r.id);
        let d = &mut self.deblurs;
        // Of another RAW, or in the way of the other network. One no longer asked for ends: a slider often passes 0.
        let same = |r: &Deblurring| {
            !wait && Some(r.raw) == id && r.denoised == denoised && (left.is_empty() || left.contains(&r.which))
        };
        if d.run.as_ref().is_some_and(|r| !same(r)) {
            d.stop();
            notify(Done::Deblur(Deblur::Idle));
        }
        let Some(run) = &d.run else {
            // Where one is missing the other goes on.
            let Some(which) = left.iter().copied().find(|&i| deblur::MODELS[i].ready()) else {
                let missing = left.first().map(|&i| deblur::MODELS[i]);
                let fetched = self.downloads.iter().any(|d| d.model.deblurs());
                if let Some(model) = missing.filter(|m| !fetched && d.told != Some(*m)) {
                    d.told = Some(model);
                    notify(Done::Deblur(Deblur::Missing(model, String::new())));
                }
                return false;
            };
            if d.stopping.as_ref().is_some_and(|t| !t.is_finished()) {
                return true;
            }
            d.told = None;
            notify(Done::Deblur(Deblur::Running(0.0)));
            let level = self.with_room(gpu, notify, |w| w.raw.as_ref().map(|r| gpu.read_whole(r, denoised)));
            match (level, &self.raw) {
                (Ok(Some(level)), Some(raw)) => {
                    self.deblurs.run = Some(Deblurring::start(raw, level, which, denoised));
                }
                (Err(e), _) => {
                    self.deblurs.failed[which] = Some(e.clone());
                    notify(Done::Deblur(Deblur::Failed(e)));
                }
                _ => {}
            }
            return true;
        };
        let wanted = left.contains(&run.which);
        let end = match run.said.try_iter().last() {
            None => return true,
            Some(Ok(f)) => {
                if wanted {
                    notify(Done::Deblur(Deblur::Running(f)));
                }
                return true;
            }
            Some(Err(end)) => end,
        };
        let which = run.which;
        d.stop();
        let chain =
            |w: &mut Self, px: &[[f32; 3]]| gpu.chain(w.raw_data.as_ref().ok_or("the photo is not loaded")?, px);
        match end.and_then(|px| self.with_room(gpu, notify, |w| chain(w, &px))?) {
            Ok(levels) => {
                if let Some(raw) = &mut self.raw {
                    raw.sharp[which] = Some(Sharp { levels, denoised });
                }
                if wanted {
                    notify(Done::Deblur(Deblur::Ready));
                }
            }
            Err(e) if wanted => self.deblurs.failed[which] = Some(e),
            Err(_) => {}
        }
        if let Some(e) = self.deblurs.failure() {
            notify(Done::Deblur(Deblur::Failed(e.clone())));
        }
        // The other one, if asked for too.
        true
    }

    /// `f`, again if the GPU has no memory for it: with what the previews and the deblurring hold freed, then with the
    /// masks' network done.
    fn with_room<T>(
        &mut self,
        gpu: &Gpu,
        notify: &impl Fn(Done),
        mut f: impl FnMut(&mut Self) -> T,
    ) -> Result<T, String> {
        for tried in 0..3 {
            match catch_unwind(AssertUnwindSafe(|| f(self))) {
                Ok(v) => return Ok(v),
                Err(p) if out_of_memory(&*p) => {
                    gpu.low_memory.set(true);
                    self.trim();
                    self.deblurs.end();
                    gpu.recover(); // what was let go is free from here on
                    if tried == 1
                        && let Some(found) = self.looking.as_ref().and_then(|l| l.1.recv().ok())
                    {
                        self.looked(found, notify);
                    }
                }
                Err(p) => resume_unwind(p),
            }
        }
        Err(NO_ROOM.into())
    }

    /// Deblurs the RAW as `blurs` says, for as long as it takes; false once cancelled. `progress` hears how many networks
    /// are done.
    fn export_deblurred(
        &mut self,
        gpu: &Gpu,
        cancel: &AtomicBool,
        notify: &impl Fn(Done),
        progress: &dyn Fn(f32),
    ) -> Result<bool, String> {
        let all = self.blurred().0.len();
        loop {
            let left = self.blurred().0;
            let Some(&which) = left.first() else { return Ok(true) };
            if let Some(m) = left.iter().map(|&i| deblur::MODELS[i]).find(|m| !m.ready()) {
                return Err(format!("its deblurring needs {}: download it in the Photo tab", m.name()));
            }
            if cancel.load(Ordering::Relaxed) {
                self.deblurs.stop();
                notify(Done::Deblur(Deblur::Idle));
                return Ok(false);
            }
            self.deblur_step(gpu, &|d: Done| {
                if let Done::Deblur(Deblur::Running(f)) = &d {
                    progress((all - left.len()) as f32 + f);
                }
                notify(d)
            });
            // A failure would export the photo blurred.
            if let Some(why) = self.deblurs.failed[which].take() {
                return Err(format!("{} could not deblur it: {why}", deblur::MODELS[which].name()));
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// `data` becomes the RAW being edited.
    /// Loaded uncorrected (fast); the first develop asking for CA correction reloads.
    /// X-Trans becomes RGB here, once, so the AI and the reloads start from it too.
    fn load_raw(&mut self, gpu: &Gpu, generation: u64, data: Arc<RawData>) -> Result<Decoded, String> {
        let data = gpu.demosaiced(data)?;
        let raw = gpu.load_raw(&data)?;
        let size = raw.oriented_size();
        let small = gpu.small(&raw, RAW_SMALL);
        let decoded = Decoded::raw(small, raw.camera.clone(), size);
        if let Decoded::Raw { camera, .. } = &decoded {
            self.raw_camera = Some(camera.clone());
        }
        self.raw = Some(raw);
        #[cfg(feature = "ai")]
        {
            self.ai = Ai { nets: std::mem::take(&mut self.ai.nets), generation, ..Ai::default() };
        }
        #[cfg(not(feature = "ai"))]
        let _ = generation;
        (self.raw_data, self.raw_ca, self.ca_data) = (Some(data), false, None);
        self.deblurs.reset();
        Ok(decoded)
    }

    /// Reloads the RAW if it is not CA-corrected as `ca` asks.
    fn sync_ca(&mut self, gpu: &Gpu, ca: bool) {
        if (ca != self.raw_ca || self.raw.is_none())
            && let Some(data) = self.raw_data.clone().filter(|d| crate::ca::applies(d))
        {
            let src = match ca {
                true => self.ca_data.get_or_insert_with(|| crate::ca::corrected(&data).map(Arc::new)).clone(),
                false => None,
            };
            let data = src.unwrap_or(data);
            if gpu.low_memory.get() {
                // No room for two: the one it replaces goes first.
                self.raw = None;
                gpu.recover();
            }
            let loaded = gpu.load_raw(&data);
            // Set even if the reload fails: a slider drag must not retry it every frame, with a RAW to show. But not before it: out of
            // memory it panics, and `with_room` tries again.
            self.raw_ca = ca;
            if let Ok(raw) = loaded {
                self.raw = Some(raw);
                // The AI result was made from the other mosaic: denoise this one.
                #[cfg(feature = "ai")]
                {
                    (self.ai.run, self.ai.failed) = (None, None);
                }
            }
        }
    }

    /// The whole of `d` as `size`, before any edit but `geometry`.
    fn reference(
        &self,
        gpu: &Gpu,
        d: &Decoded,
        geometry: &crate::develop::Detail,
        (w, h): (u32, u32),
    ) -> Option<Arc<Photo>> {
        let (full_w, full_h) = d.size();
        let region = Region::whole(full_w, full_h);
        let dev = Develop { detail: *geometry, ..Default::default() };
        let Decoded::Raw { camera, .. } = d else {
            return Some(d.encode_region(&region, w, h, Profile::Standard, &dev));
        };
        let raw = self.raw.as_ref().filter(|_| self.raw_camera.as_ref().is_some_and(|c| Arc::ptr_eq(c, camera)))?;
        let mut slot = None;
        gpu.develop_stages(&mut slot, raw, &region, w, h, &dev, Profile::Standard, false).ok()?;
        Some(Arc::new(gpu.read_photo(&slot?)))
    }

    /// What `masks`' brushes follow the edges of in `d`, shown with `detail`; `None` if they follow none.
    fn guide(&mut self, gpu: &Gpu, masks: &[Mask], d: &Decoded, detail: &crate::develop::Detail) -> Option<Arc<Guide>> {
        if !need_guide(masks) {
            return None;
        }
        let geometry = geometry(d, detail);
        if let Some((of, with, guide)) = &self.guide
            && of.is(d)
            && *with == geometry
        {
            return Some(guide.clone());
        }
        let photo = self.reference(gpu, d, &geometry, Guide::size(d.size()))?;
        // shortcut: a log raster is followed as the log signal it is, flatter; pass its profile if edges get lost.
        let guide = Arc::new(Guide::new(&photo, Profile::Standard));
        self.guide = Some((d.clone(), geometry, guide.clone()));
        Some(guide)
    }

    /// What `masks` need of the photo open. Concepts not looked for yet are from now on.
    fn seen(&mut self, gpu: &Gpu, masks: &[Mask], notify: &impl Fn(Done)) -> Seen {
        let Some((decoded, path)) = self.decoded.clone() else { return Seen::default() };
        let detail = self.detail;
        let guide = self.guide(gpu, masks, &decoded, &detail);
        let geometry = geometry(&decoded, &detail);
        let mut concepts = concepts(masks, false);
        let wanted = concepts.clone();
        concepts.retain(|c| !self.segments.iter().any(|s| (s.0, s.1) == (*c, geometry)));
        concepts.retain(|&c| match segment::read_cache(&path, decoded.size(), &geometry, c) {
            Some(found) => {
                self.set_segment(c, geometry, Some(Arc::new(found)));
                false
            }
            None => true,
        });
        concepts.retain(|c| {
            let model = Model::of(*c);
            if !model.ready() && !self.told.contains(&model) {
                self.told.push(model);
                notify(Done::AiMasks(AiMasks::Missing(model)));
            }
            model.ready()
        });
        if !concepts.is_empty()
            && self.looking.is_none()
            && let Some(photo) = self.reference(gpu, &decoded, &geometry, segment::look_size(decoded.size()))
        {
            notify(Done::AiMasks(AiMasks::Looking(concepts.clone())));
            let look = Look { decoded, path, geometry, concepts };
            let (tx, rx) = mpsc::channel();
            let thread = look.clone();
            std::thread::spawn(move || tx.send(thread.run(&photo)));
            self.looking = Some((look, rx));
        }
        // While one is looked for again as the lens correction moved it: where it was.
        let all = self.segments.iter().filter(|s| wanted.contains(&s.0));
        let segments = all.filter_map(|(c, _, s)| Some((*c, s.clone()?))).collect();
        Seen { guide, segments }
    }

    fn set_segment(&mut self, c: Concept, geometry: crate::develop::Detail, s: Option<Arc<Segment>>) {
        self.segments.retain(|s| s.0 != c);
        self.segments.push((c, geometry, s));
    }

    /// What the threads of the AI masks have to say; true while there are any.
    fn hear(&mut self, notify: &impl Fn(Done)) -> bool {
        if let Some(found) = self.looking.as_ref().and_then(|l| l.1.try_recv().ok()) {
            self.looked(found, notify);
        }
        let said = self.downloads.iter().filter_map(|d| Some((d.model, d.said.try_iter().last()?)));
        for (model, said) in said.collect::<Vec<_>>() {
            let end = match said {
                Ok(f) => {
                    notify(Self::downloading(model, f));
                    continue;
                }
                Err(end) => end,
            };
            self.downloads.retain(|d| d.model != model);
            if model.deblurs() {
                // Not wanted any more: said when it is again.
                let wanted = self.blurred().0.iter().any(|&i| deblur::MODELS[i] == model);
                let say = match end {
                    Err(why) if wanted => Deblur::Missing(model, why),
                    _ => Deblur::Idle,
                };
                self.deblurs.told = matches!(say, Deblur::Missing(..)).then_some(model);
                notify(Done::Deblur(say));
            } else {
                self.told.clear();
                notify(Done::AiMasks(match end {
                    // Empty: stopped by the user. The render asked for says what is still missing.
                    Err(e) if !e.is_empty() => AiMasks::Failed(e),
                    _ => AiMasks::Ready,
                }));
            }
        }
        self.looking.is_some() || !self.downloads.is_empty()
    }

    /// How far a download is, to who needs it.
    fn downloading(model: Model, f: f32) -> Done {
        if model.deblurs() {
            Done::Deblur(Deblur::Downloading(model, f))
        } else {
            Done::AiMasks(AiMasks::Downloading(model, f))
        }
    }

    /// The concepts being looked for were `found`, or not.
    fn looked(&mut self, found: segment::Found, notify: &impl Fn(Done)) {
        let Some((look, _)) = self.looking.take() else { return };
        // The filmstrip shows them too, and a network still missing is said again.
        let stale = |f: &mut RollFrame| f.last.take_if(|l| !concepts(&l.0.masks, true).is_empty());
        self.roll.iter_mut().for_each(|f| drop(stale(f)));
        self.told.clear();
        // Of a photo closed since: in the cache, for when it is opened again.
        if !self.decoded.as_ref().is_some_and(|d| d.0.is(&look.decoded)) {
            return notify(Done::AiMasks(AiMasks::Ready));
        }
        let say = match found {
            Ok(found) => {
                let none: Vec<_> = found.iter().filter(|f| !f.1.found()).map(|f| f.0).collect();
                found.into_iter().for_each(|(c, s)| self.set_segment(c, look.geometry, Some(Arc::new(s))));
                if none.is_empty() { AiMasks::Ready } else { AiMasks::NotFound(none) }
            }
            Err(e) => {
                look.concepts.iter().for_each(|c| self.set_segment(*c, look.geometry, None));
                AiMasks::Failed(e)
            }
        };
        notify(Done::AiMasks(say));
    }

    /// The concepts `e`'s masks need, looked for now if they were not yet.
    fn export_segments(
        &mut self,
        gpu: &Gpu,
        e: &PhotoExport,
        notify: &impl Fn(Done),
    ) -> Result<Vec<(Concept, Arc<Segment>)>, String> {
        let wanted = concepts(&e.grade.masks, true);
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        // Being looked for already.
        if let Some((look, rx)) = &self.looking
            && look.decoded.is(&e.decoded)
            && let Ok(found) = rx.recv()
        {
            self.looked(found, notify);
        }
        let (geometry, size) = (geometry(&e.decoded, &e.develop.detail), e.decoded.size());
        let shown = self.decoded.as_ref().is_some_and(|d| d.0.is(&e.decoded));
        let (mut out, mut missing) = (Vec::new(), Vec::new());
        for c in wanted {
            let had = self.segments.iter().find(|s| shown && (s.0, s.1) == (c, geometry)).and_then(|s| s.2.clone());
            match had.or_else(|| segment::read_cache(&e.source, size, &geometry, c).map(Arc::new)) {
                Some(s) => out.push((c, s)),
                None if !Model::of(c).ready() => {
                    return Err(format!("its AI masks need {}: download it in the Masks tab", Model::of(c).name()));
                }
                None => missing.push(c),
            }
        }
        if !missing.is_empty() {
            let look_size = segment::look_size(size);
            let photo = self.reference(gpu, &e.decoded, &geometry, look_size).ok_or("the photo is not loaded")?;
            let found = segment::look(&photo, &e.source, &geometry, &missing)?;
            out.extend(found.into_iter().map(|(c, s)| (c, Arc::new(s))));
        }
        Ok(out)
    }

    /// What `e`'s masks need of its photo.
    fn export_seen(&mut self, gpu: &Gpu, e: &PhotoExport, notify: &impl Fn(Done)) -> Result<Seen, String> {
        let guide = self.guide(gpu, &e.grade.masks, &e.decoded, &e.develop.detail);
        Ok(Seen { guide, segments: self.export_segments(gpu, e, notify)? })
    }

    /// Frees the previews' working buffers: the next develop makes them again.
    fn trim(&self) {
        let alts = self.alt_slots.iter().flatten().flatten();
        for p in [&self.raw_fit, &self.view, &self.small_slot].into_iter().flatten().chain(alts) {
            p.work.take();
        }
    }

    /// `e`'s crop developed and graded at full resolution, in tiles of at
    /// most `budget` bytes of linear working buffer, smaller ones each time the
    /// GPU runs out of memory; `None` once cancelled.
    fn export_photo(
        &mut self,
        gpu: &Gpu,
        e: &PhotoExport,
        budget: u64,
        notify: &impl Fn(Done),
    ) -> Result<Option<Exported>, String> {
        let cancelled = || e.cancel.load(Ordering::Relaxed);
        let raw = e.decoded.is_raw();
        if gpu.low_memory.get() {
            self.trim();
        }
        // A RAW exports from the GPU's copy. If that is gone (a GPU job failed) or is another photo
        // (one opened since), the file is read again, apart from what is being edited.
        if let Decoded::Raw { camera, .. } = &e.decoded {
            if !self.raw_camera.as_ref().is_some_and(|l| Arc::ptr_eq(l, camera)) {
                self.trim(); // two RAWs on the GPU meanwhile
                if Blurs::of(&e.develop, &details(&e.grade.masks)).wanted.contains(&true) {
                    self.deblurs.end(); // but one network: the open photo's starts again after
                }
                let mut other = Worker::default();
                let data = Arc::new(crate::raw::read_raw(&e.source)?);
                self.with_room(gpu, notify, |_| other.load_raw(gpu, 0, data.clone()))??;
                other.raw_camera = Some(camera.clone());
                // What it says of its networks is not of the photo open.
                let quiet = |d: Done| {
                    if !matches!(d, Done::Deblur(_) | Done::AiMasks(_)) {
                        notify(d)
                    }
                };
                return other.export_photo(gpu, e, budget, &(&quiet as &dyn Fn(Done)));
            }
            self.with_room(gpu, notify, |w| w.sync_ca(gpu, e.develop.detail.ca_correct))?;
        }
        // The AI results the preview shows, finished first if still running: the first half of the bar.
        let mut start = 0.0;
        if raw {
            // One the preview asked for and this does not stops.
            #[cfg(feature = "ai")]
            self.ai_begin(gpu, e.develop.detail.nr_ai, notify);
            #[cfg(feature = "ai")]
            let denoising = self.ai.run.is_some();
            #[cfg(not(feature = "ai"))]
            let denoising = false;
            let blurs = Blurs::of(&e.develop, &details(&e.grade.masks));
            self.deblur(blurs, notify);
            // What failed before may not now.
            self.deblurs.failed = Default::default();
            // The networks see the RAW denoised, once it is.
            let blurred = if denoising { blurs.wanted.map(usize::from).iter().sum() } else { self.blurred().0.len() };
            let first = usize::from(denoising);
            let stages = first + blurred;
            let done = |stage: f32| notify(Done::ExportProgress(0.5 * stage / stages as f32));
            let denoised = |d: Done| {
                if let Done::AiProgress(_, f) = &d {
                    done(*f);
                }
                notify(d)
            };
            while self.ai_step(gpu, &denoised) {
                if cancelled() {
                    return Ok(None);
                }
            }
            if !self.export_deblurred(gpu, &e.cancel, notify, &|n| done(first as f32 + n))? {
                return Ok(None);
            }
            if stages > 0 {
                start = 0.5;
            }
        }
        let (w, h) = Decoded::fit_size(&e.crop, u32::MAX);
        let seen = self.with_room(gpu, notify, |w| w.export_seen(gpu, e, notify))??;
        // Developed past a tile's own pixels: rasters refined along the photo's edges read around each pixel.
        let refined = seen.guide.is_some() || !seen.segments.is_empty();
        let around = if refined {
            (e.decoded.size().0.max(e.decoded.size().1) * 2 / BRUSH_RES as u32 + 2).next_multiple_of(EXPORT_ALIGN)
        } else {
            0
        };
        let look = (!e.look.layers.is_empty())
            .then(|| gpu.upload_lut(&lab::compose(&e.look, EXPORT_LOOK, &|g| self.bake_cached(gpu, g))));
        let limits = gpu.device.limits();
        let cap = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
        let size_in = |budget: u64| {
            tile_size([w, h], export_margin(e), around as u64, budget, details(&e.grade.masks).len().max(1) as u64)
        };
        let tiles = |[tw, th]: [u32; 2]| {
            let px = w as usize * h as usize;
            let mut out = vec![0; px * 3];
            let mut gains = vec![0; if e.format.hdr() { px } else { 0 }];
            let (mut slot, mut alts) = (None, Vec::new());
            let part = |at: u32, side: u32, n: u32| {
                let to = (at + side).min(n);
                ([at, to], [at.saturating_sub(around), (to + around).min(n)])
            };
            let parts = |side: u32, n: u32| (0..n).step_by(side as usize).map(move |at| part(at, side, n));
            let mut all: Vec<_> = parts(th, h).flat_map(|y| parts(tw, w).map(move |x| (x, y))).collect();
            // Those of a size together, for their buffers to be made once; the largest first, which finds out
            // at once whether there is memory.
            all.sort_by_key(|((_, x), (_, y))| std::cmp::Reverse((x[1] - x[0], y[1] - y[0])));
            let count = all.len() as f32;
            for (i, (([x0, x1], [left, right]), ([y0, y1], [top, bottom]))) in all.into_iter().enumerate() {
                if cancelled() {
                    return Ok(None);
                }
                let (cols, rows) = (right - left, bottom - top);
                let tile = export::tile(&e.crop, [w, h], [left, right], [top, bottom]);
                if raw {
                    let gpu_raw = self.raw.as_ref().ok_or("the photo is not loaded")?;
                    gpu.develop_stages(&mut slot, gpu_raw, &tile, cols, rows, &e.develop, e.profile, false)?;
                    let photo = slot.as_ref().expect("developed above");
                    gpu.develop_alts(
                        photo,
                        &mut alts,
                        gpu_raw,
                        &tile,
                        &e.develop,
                        &details(&e.grade.masks),
                        e.profile,
                        false,
                    )?;
                } else {
                    gpu.fits(cols as u64 * rows as u64 * 16)?;
                    gpu.upload_into(
                        &mut slot,
                        &e.decoded.encode_region(&tile, cols, rows, e.profile, &Develop::default()),
                    );
                }
                let mut grade = e.grade.clone();
                grade.params.frame(&tile, &e.crop, e.decoded.size());
                if !e.format.hdr() {
                    grade.params.hdr_stops = 0.0;
                }
                let photo = slot.as_ref().expect("developed above");
                photo.seen.replace(seen.clone());
                let (mut rgb, mut gain) = (Vec::new(), Vec::new());
                gpu.render16(photo, &grade, look.as_ref(), &mut rgb, &mut gain);
                let n = (x1 - x0) as usize;
                for y in y0..y1 {
                    let from = ((y - top) * cols + x0 - left) as usize;
                    let to = y as usize * w as usize + x0 as usize;
                    out[3 * to..3 * (to + n)].copy_from_slice(&rgb[3 * from..3 * (from + n)]);
                    if !gain.is_empty() {
                        gains[to..to + n].copy_from_slice(&gain[from..from + n]);
                    }
                }
                notify(Done::ExportProgress(start + (1.0 - start) * (i + 1) as f32 / count));
            }
            let headroom = if e.format.hdr() { e.grade.params.hdr_stops } else { 0.0 };
            Ok(Some(Exported { w, h, rgb: out, gains, headroom }))
        };
        let mut budget = budget.min(cap);
        // The next export starts as this one did: memory may be free again by then.
        let low = gpu.low_memory.get();
        loop {
            let Some(size) = size_in(budget) else {
                gpu.low_memory.set(low);
                return Err(NO_ROOM.into());
            };
            // wgpu panics when an allocation fails; the device survives it.
            match catch_unwind(AssertUnwindSafe(|| tiles(size))) {
                Ok(done) => {
                    gpu.low_memory.set(low);
                    return done;
                }
                Err(p) if out_of_memory(&*p) => gpu.recover(),
                Err(p) => resume_unwind(p),
            }
            if !gpu.low_memory.replace(true) {
                self.trim();
                budget = budget.min(export_budget(e, true));
            }
            // Smaller tiles, in small steps: half could skip the last size there is room for.
            while size_in(budget) == Some(size) {
                budget = budget / 16 * 15;
            }
        }
    }

    /// `r` of the RAW at `w` × `h`, with its masks' own develops, into what the grade renders: its small CPU copy and
    /// what it cost (`Done::Developed`). `None`: no RAW, or too much for this GPU.
    #[allow(clippy::too_many_arguments)]
    fn develop_raw(
        &mut self,
        gpu: &Gpu,
        r: &Region,
        (w, h): (u32, u32),
        develop: &Develop,
        details: &[LocalDetail],
        profile: Profile,
        view: bool,
    ) -> Option<(Option<Arc<Photo>>, f32)> {
        let raw = self.raw.as_ref()?;
        let alts = &mut self.alt_slots[view as usize];
        // shortcut: a develop too large for the GPU is skipped (the preview stays); only a huge HiDPI canvas gets there.
        let slot = if view { &mut self.view } else { &mut self.raw_fit };
        let start = std::time::Instant::now();
        gpu.develop_into(slot, raw, r, w, h, develop, profile).ok()?;
        let shown = slot.as_ref().expect("developed");
        // Too much for this GPU: the masks go without their detail.
        if gpu.develop_alts(shown, alts, raw, r, develop, details, profile, true).is_err() {
            shown.alts.take();
            alts.clear();
        }
        if view {
            return Some((None, 0.0));
        }
        // The full frame stays on the GPU: reading it back costs ~30 ms per 2048 px
        // frame. A small copy serves the CPU (match source, thumbnails).
        let (sw, sh) = Decoded::fit_size(r, SMALL_COPY);
        gpu.develop_into(&mut self.small_slot, raw, r, sw, sh, develop, profile).ok()?;
        let photo = Arc::new(gpu.read_photo(self.small_slot.as_ref().expect("developed")));
        self.set_thumb(gpu, &photo);
        self.raw_small = Some(photo.clone());
        // The readback above waited for the GPU: this is the whole frame's time.
        let cost = start.elapsed().as_secs_f32() / (w * h) as f32;
        Some((Some(photo), cost))
    }

    fn handle(&mut self, gpu: &Gpu, job: Job, notify: &impl Fn(Done)) {
        match job {
            Job::SetDecoded(d, path) => {
                // A RAW was reset as it loaded.
                if !d.is_raw() {
                    self.deblurs.reset();
                }
                (self.decoded, self.guide) = (Some((d, path)), None);
                self.segments.clear();
                self.told.clear();
            }
            Job::GetModel(model) => {
                notify(Self::downloading(model, 0.0));
                if !self.downloads.iter().any(|d| d.model == model) {
                    self.downloads.push(Download::start(model));
                }
            }
            Job::StopModel(model) => {
                if let Some(d) = self.downloads.iter().find(|d| d.model == model) {
                    d.cancel.store(true, Ordering::Relaxed);
                }
            }
            Job::SetPhoto(p) => {
                // Always back to the whole photo; same pixels (e.g. only the input
                // profile changed, or a zoom-out): keep the upload.
                self.view = None;
                self.view_span = crate::view::WHOLE;
                self.alt_slots[1].clear();
                let same = |s: &Option<Arc<Photo>>| s.as_ref().is_some_and(|s| Arc::ptr_eq(s, &p));
                // The thumbnails follow what is shown, the test chart included.
                self.set_thumb(gpu, &p);
                self.show_raw = same(&self.raw_small);
                if self.show_raw || same(&self.source) {
                    return;
                }
                gpu.upload_into(&mut self.fit, &p);
                self.source = Some(p);
            }
            Job::LoadRaw(generation, path, data) => {
                // The previous RAW stays until this one loads: a failed open keeps editing it.
                let loaded = self.with_room(gpu, notify, |w| w.load_raw(gpu, generation, data.clone())).flatten();
                notify(Done::RawLoaded(generation, path, loaded));
            }
            Job::DevelopRaw { generation, region, width, height, develop, details, profile, view, span } => {
                self.detail = develop.detail;
                let blurs = Blurs::of(&develop, &details);
                let run = |w: &mut Self| {
                    w.sync_ca(gpu, develop.detail.ca_correct);
                    #[cfg(feature = "ai")]
                    w.ai_begin(gpu, develop.detail.nr_ai, notify);
                    w.deblur(blurs, notify);
                    w.develop_raw(gpu, &region, (width, height), &develop, &details, profile, view)
                };
                match self.with_room(gpu, notify, run) {
                    Ok(Some((photo, cost))) => {
                        if view {
                            self.view_span = span;
                        }
                        notify(Done::Developed { generation, view, profile, photo, cost })
                    }
                    // Said even so: the front-end asks for no other until this one is answered.
                    Ok(None) if !view => notify(Done::Developed { generation, view, profile, photo: None, cost: 0.0 }),
                    Ok(None) => {}
                    // As any GPU job that fails.
                    Err(e) => panic!("{e}"),
                }
            }
            Job::SampleRaw { at, radius, detail } => {
                if let Some(raw) = &self.raw {
                    notify(Done::Sampled(gpu.sample(raw, at, radius, &detail)));
                }
            }
            Job::RenderBase(grade, split) => {
                let seen = self.seen(gpu, &grade.masks, notify);
                let Some(ph) = self.whole() else { return };
                ph.seen.replace(seen);
                let rgba = gpu.render(ph, &grade, self.look.as_ref(), split);
                notify(Done::Base { width: ph.width, height: ph.height, rgba });
            }
            Job::SetView(p, span) => {
                self.alt_slots = Default::default(); // not a RAW
                gpu.upload_into(&mut self.view, &p);
                self.view_span = span;
            }
            Job::SetLook(stack) => {
                // ponytail: preview composite, like the Lab; exports compose at EXPORT_LOOK.
                self.look = (!stack.layers.is_empty())
                    .then(|| gpu.upload_lut(&lab::compose(&stack, PREVIEW_LOOK, &|g| self.bake_cached(gpu, g))));
                // The filmstrip shows the looks too: every frame is stale.
                self.roll.iter_mut().for_each(|f| f.last = None);
            }
            Job::SetThumbBase(base) => {
                self.base = base.map(|b| {
                    let bake = |g: &Grade| self.bake_cached(gpu, g);
                    (b.compose(PREVIEW_LOOK, &bake), b.grade.params)
                });
            }
            Job::Render(grade, split) => {
                let seen = self.seen(gpu, &grade.masks, notify);
                let Some(ph) = self.shown() else { return };
                ph.seen.replace(seen);
                // shortcut: the scopes read the SDR rendition; give them a stops scale above SDR white for HDR.
                let (rgba, hdr) = if grade.params.hdr_stops > 0.0 {
                    let (rgba, hdr) = gpu.render_hdr(ph, &grade, self.look.as_ref(), split);
                    (rgba, Some(hdr))
                } else {
                    (gpu.render(ph, &grade, self.look.as_ref(), split), None)
                };
                let scopes = (grade.params.mask_show == 0 && grade.params.overlay != 2)
                    .then(|| Scopes::compute(&rgba, ph.width, ph.height, split));
                // The span is the view's while one is shown, else the whole crop.
                let span = if self.view.is_some() { self.view_span } else { crate::view::WHOLE };
                notify(Done::Graded { width: ph.width, height: ph.height, rgba, hdr, scopes, span });
            }
            Job::SetRoll(photos) => {
                let mut old = std::mem::take(&mut self.roll);
                let roll = photos.into_iter().map(|(id, photo)| {
                    match old.iter().position(|f| f.id == id && Arc::ptr_eq(&f.photo, &photo)) {
                        Some(i) => old.swap_remove(i),
                        None => RollFrame { id, gpu: gpu.upload(&photo), photo, last: None },
                    }
                });
                self.roll = roll.collect();
            }
            Job::RenderRoll(grades, active) => {
                let of = |id| grades.iter().find(|g| g.0 == id).map(|g| &g.1);
                let shown = active.and_then(of).map(|g| self.seen(gpu, &g.masks, notify));
                for f in &mut self.roll {
                    let Some(grade) = of(f.id).cloned() else { continue };
                    // shortcut: other photos' looks are not loaded, so their frames show the grade only.
                    let look = self.look.as_ref().filter(|_| active == Some(f.id));
                    let key = (grade, look.is_some());
                    if f.last.as_ref() != Some(&key) {
                        let ph = &f.gpu;
                        // The open photo's own, its rasters already made; the others' from what the strip has of them.
                        let seen = shown.clone().filter(|_| active == Some(f.id));
                        ph.seen.replace(seen.unwrap_or_else(|| {
                            // shortcut: concepts are not looked for in them, so their masks wait until they are opened.
                            let guide = need_guide(&key.0.masks).then(|| {
                                let (w, h) = Guide::size((ph.width, ph.height));
                                let large = Pyramid::new((*f.photo).clone());
                                let region = Region::whole(ph.width, ph.height);
                                Arc::new(Guide::new(&large.resample(&region, w, h), Profile::Standard))
                            });
                            Seen { guide, segments: Vec::new() }
                        }));
                        let rgba = gpu.render(ph, &key.0, look, 0.0);
                        ph.seen.take();
                        notify(Done::RollFrame { id: f.id, width: ph.width, height: ph.height, rgba });
                        f.last = Some(key);
                    }
                }
            }
            Job::Match { generation, source, reference, input } => {
                // ponytail: 8-bit display render as the source sample, plenty for statistics.
                let source =
                    matching::samples_rgba8(&gpu.render(&gpu.upload(&source), &input, None, 0.0), MATCH_SAMPLES);
                let reference = matching::samples_rgba_f32(&reference.pixels, MATCH_SAMPLES);
                notify(Done::Matched(generation, matching::transfer(&source, &reference)));
            }
            // Rendered one thumbnail at a time by `gallery_step`, so previews never wait for a pass.
            Job::Gallery(generation, paths) => self.gallery = Some((generation, paths, 0)),
            Job::Lab { stack, split } => {
                let Some(ph) = self.shown() else { return };
                // ponytail: preview lattice; exports compose at EXPORT_LOOK.
                let lut = lab::compose(&stack, PREVIEW_LOOK, &|g| self.bake_cached(gpu, g));
                let rgba = gpu.apply_lut(ph, Params::default(), &gpu.upload_lut(&lut), split);
                notify(Done::Lab { width: ph.width, height: ph.height, rgba });
            }
            Job::ExportLab { stack, size, format, title, path } => {
                let size = format.fixed_size().unwrap_or(size);
                let lut = lab::compose(&stack, size, &|g| self.bake_cached(gpu, g));
                notify(Done::Exported(Lut3d { title, format, ..lut }.save(&path).map(|_| path)));
            }
            Job::ExportPhoto(e) => {
                let cancelled = || e.cancel.load(Ordering::Relaxed);
                let r = self.export_photo(gpu, &e, export_budget(&e, gpu.low_memory.get()), notify).and_then(|done| {
                    match done {
                        Some(img) => export::save(&e.path, img, e.format, e.quality, &e.tags, cancelled)
                            .map(|saved| saved.then_some(e.path.clone())),
                        None => Ok(None),
                    }
                });
                notify(Done::PhotoExported(r));
            }
            Job::ExportFrame(grade) => {
                let seen = self.seen(gpu, &grade.masks, notify);
                let Some(ph) = self.whole() else { return };
                ph.seen.replace(seen);
                let (mut rgb, mut gains) = (Vec::new(), Vec::new());
                gpu.render16(ph, &grade, self.look.as_ref(), &mut rgb, &mut gains);
                let headroom = grade.params.hdr_stops;
                notify(Done::ExportFrame(Exported { w: ph.width, h: ph.height, rgb, gains, headroom }));
            }
            Job::Export { grade, look, size, format, title, path } => {
                let size = format.fixed_size().unwrap_or(size);
                let lut = Lut3d { format, ..gpu.bake_with_look(grade, look, size, title) };
                notify(Done::Exported(lut.save(&path).map(|_| path)));
            }
        }
    }
}

/// Has glibc return large buffers to the system once freed: by default it comes to keep them, and photos'
/// and networks' added up to gigabytes.
fn give_memory_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn mallopt(param: i32, value: i32) -> i32;
        }
        const M_MMAP_THRESHOLD: i32 = -3;
        // SAFETY: only sets allocator parameters, which glibc locks.
        unsafe { mallopt(M_MMAP_THRESHOLD, 1 << 20) };
    }
}

/// Spawns the render thread. Previews and gallery passes are coalesced to
/// the latest request so slider drags never queue up stale frames.
/// The worker ends when the sender is dropped; join it before the process
/// exits, so the Vulkan device is torn down before the driver unloads.
pub fn spawn(notify: impl Fn(Done) + Send + 'static) -> (mpsc::Sender<Job>, std::thread::JoinHandle<()>) {
    give_memory_back();
    let (tx, rx) = mpsc::channel::<Job>();
    let handle = std::thread::Builder::new()
        .name("gpu".into())
        .spawn(move || {
            let mut gpu = match Gpu::new() {
                Ok(g) => g,
                Err(e) => return notify(Done::Failed(e)),
            };
            let mut worker = Worker::default();
            let (mut thumbs_left, mut ai_left, mut listening, mut failures) = (false, false, false, 0);
            loop {
                // Block for work only when no thumbnail pass or AI run is pending.
                let first = if thumbs_left || ai_left {
                    match rx.try_recv() {
                        Ok(job) => Some(job),
                        Err(mpsc::TryRecvError::Empty) => None,
                        Err(mpsc::TryRecvError::Disconnected) => return,
                    }
                } else if listening {
                    match rx.recv_timeout(std::time::Duration::from_millis(100)) {
                        Ok(job) => Some(job),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                } else {
                    match rx.recv() {
                        Ok(job) => Some(job),
                        Err(_) => return,
                    }
                };
                // Keep only the newest job per slot, preserving order otherwise.
                let mut batch: Vec<Job> = first.into_iter().chain(rx.try_iter()).collect();
                let mut seen = [false; Slot::COUNT];
                batch.reverse();
                batch.retain(|j| j.slot().is_none_or(|s| !std::mem::replace(&mut seen[s as usize], true)));
                batch.reverse();
                // A bad input or a validation error panics inside wgpu: that job is dropped and reported, the
                // worker starts afresh (its state may be half-updated) on a new device and serves the next
                // ones. Only a run of failures stops it.
                let ok = catch_unwind(AssertUnwindSafe(|| {
                    batch.into_iter().for_each(|job| worker.handle(&gpu, job, &notify));
                    thumbs_left = worker.gallery_step(&gpu, &notify);
                    ai_left = worker.ai_step(&gpu, &notify);
                    listening = worker.hear(&notify) | worker.deblur_step(&gpu, &notify);
                }));
                match ok {
                    Ok(()) => failures = 0,
                    Err(e) => {
                        failures += 1;
                        if failures >= 3 {
                            return notify(Done::Failed("GPU error, restart the application".into()));
                        }
                        notify(Done::Deblur(Deblur::Idle)); // it stops too
                        if worker.downloads.iter().any(|d| !d.model.deblurs()) {
                            notify(Done::AiMasks(AiMasks::Ready)); // it stops
                        }
                        worker = Worker::default();
                        // The device itself may be lost (Windows resets one that hangs): a new one.
                        // Not there yet (the driver is still resetting): tried again at the next failure.
                        let low = gpu.low_memory.get() || out_of_memory(&*e);
                        if let Ok(Ok(g)) = catch_unwind(Gpu::new) {
                            g.low_memory.set(low || g.low_memory.get());
                            gpu = g;
                        }
                        (thumbs_left, ai_left, listening) = (false, false, false);
                        notify(Done::Failed(format!(
                            "GPU job failed ({}): open the photo again",
                            panic_text(&*e).unwrap_or("unknown error")
                        )));
                    }
                }
            }
        })
        .expect("spawn gpu thread");
    (tx, handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What to deblur is what the photo's or any mask's slider asks for, and where a mask's does too.
    #[test]
    fn masks_ask_for_deblurring() {
        let mut develop = Develop::default();
        assert!(Blurs::of(&develop, &[LocalDetail::default()]) == Blurs::default());
        let mask = LocalDetail { deblur_focus: 30.0, ..Default::default() };
        assert_eq!(Blurs::of(&develop, &[mask]).wanted, [false, true]);
        develop.detail.deblur_motion = 10.0;
        assert_eq!(Blurs::of(&develop, &[mask]).wanted, [true, true]);
    }

    /// A missing network is said once for each time it is asked for, and setting its slider to 0 takes that back.
    #[test]
    fn says_what_deblurring_misses() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        if deblur::MODELS[0].ready() {
            return eprintln!("the network is here, skipped");
        }
        let said = std::cell::RefCell::new(Vec::new());
        let notify = |d: Done| {
            if let Done::Deblur(d) = d {
                said.borrow_mut().push(matches!(d, Deblur::Missing(..)))
            }
        };
        let data = RawData {
            pixels: crate::raw::Pixels::Rgb(vec![[0.2; 3]; 64 * 48]),
            width: 64,
            height: 48,
            pattern: [0; 36],
            pattern_size: [1, 1],
            crop: [0, 0, 64, 48],
            orientation: 1,
            camera: crate::develop::Camera::neutral(),
        };
        let mut worker = Worker::default();
        worker.load_raw(&gpu, 1, Arc::new(data)).unwrap();
        let asked = |motion: bool| Blurs { wanted: [motion, false], denoised: false };
        for motion in [true, true, false, true] {
            worker.deblur(asked(motion), &notify);
            assert!(!worker.deblur_step(&gpu, &notify));
        }
        assert_eq!(*said.borrow(), [true, false, true]);
    }

    /// A RAW (RAWVIBES_RAW) denoised and deblurred for the first time by an export, the network downloaded before: the
    /// bar never goes back, and the file is not the blurred photo.
    #[test]
    #[ignore]
    fn exports_deblurred() {
        let Ok(file) = std::env::var("RAWVIBES_RAW") else { return eprintln!("no sample, skipped") };
        let gpu = Gpu::new().unwrap();
        let mut worker = Worker::default();
        let data = Arc::new(crate::raw::read_raw(std::path::Path::new(&file)).unwrap());
        let decoded = worker.load_raw(&gpu, 1, data).unwrap();
        let (w, h) = decoded.size();
        let export = |deblur_motion: f32| PhotoExport {
            decoded: decoded.clone(),
            source: file.clone().into(),
            crop: Region { center: [w as f32 / 2.0, h as f32 / 2.0], size: [800.0, 600.0], angle: 0.0 },
            develop: Develop {
                detail: crate::develop::Detail { deblur_motion, nr_ai: true, ..Default::default() },
                ..Default::default()
            },
            profile: Profile::Standard,
            grade: Grade::default(),
            look: Stack { input: Profile::Standard, layers: Vec::new(), blend: Blend::Chain },
            format: PhotoFormat::Tiff16,
            quality: 90,
            path: PathBuf::new(),
            cancel: Arc::default(),
            tags: Default::default(),
        };
        let bar = std::cell::RefCell::new(Vec::new());
        let notify = |d: Done| {
            if let Done::ExportProgress(f) = d {
                bar.borrow_mut().push(f)
            }
        };
        let sharp = worker.export_photo(&gpu, &export(100.0), u64::MAX, &notify).unwrap().unwrap().rgb;
        assert!(bar.borrow().is_sorted() && bar.borrow().last() == Some(&1.0), "{:?}", bar.borrow());
        let blurred = worker.export_photo(&gpu, &export(0.0), u64::MAX, &|_| {}).unwrap().unwrap().rgb;
        assert_ne!(sharp, blurred);
    }

    /// Toggling CA correction reloads the RAW: on changes a fringed mosaic,
    /// off again is bit-exact with the photo as first loaded.
    #[test]
    fn ca_toggle_reloads_and_off_is_exact() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let (w, h) = (512u32, 384u32);
        let scene = |x: f32, y: f32| 0.4 + 0.3 * ((x / 5.0).sin() * (y / 4.0).sin()).tanh();
        let px = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                // RGGB; R magnified 0.5% about the centre.
                let k = if (i / w) % 2 == 0 && (i % w) % 2 == 0 { 1.005 } else { 1.0 };
                scene(256.0 + (x - 256.0) * k, 192.0 + (y - 192.0) * k)
            })
            .collect();
        let mut pattern = [0; 36];
        pattern[..4].copy_from_slice(&[0, 1, 1, 2]);
        let data = Arc::new(RawData {
            pixels: crate::raw::Pixels::Bayer(px),
            width: w,
            height: h,
            pattern,
            pattern_size: [2, 2],
            crop: [0, 0, w, h],
            orientation: 1,
            camera: crate::develop::Camera::neutral(),
        });
        let done = std::cell::RefCell::new(Vec::new());
        let notify = |d: Done| done.borrow_mut().push(d);
        let mut worker = Worker::default();
        worker.handle(&gpu, Job::LoadRaw(1, PathBuf::new(), data), &notify);
        let mut develop_with = |ca: bool| {
            let mut develop = Develop::default();
            develop.detail.ca_correct = ca;
            let region = Region { center: [256.0, 192.0], size: [512.0, 384.0], angle: 0.0 };
            let job = Job::DevelopRaw {
                generation: 1,
                region,
                width: 512,
                height: 384,
                develop,
                details: Vec::new(),
                profile: Profile::Standard,
                view: false,
                span: crate::view::WHOLE,
            };
            worker.handle(&gpu, job, &notify);
            match done.borrow_mut().pop() {
                Some(Done::Developed { photo: Some(p), .. }) => p.pixels.clone(),
                _ => panic!("not developed"),
            }
        };
        let off = develop_with(false);
        let on = develop_with(true);
        assert_ne!(off, on, "CA correction changed nothing");
        assert_eq!(off, develop_with(false));
    }

    /// A fitted develop is always answered: the front-end asks for no other until then.
    #[test]
    fn a_develop_without_a_raw_is_answered() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        for view in [false, true] {
            let done = std::cell::RefCell::new(Vec::new());
            let job = Job::DevelopRaw {
                generation: 7,
                region: Region::whole(64, 48),
                width: 64,
                height: 48,
                develop: Develop::default(),
                details: Vec::new(),
                profile: Profile::Standard,
                view,
                span: crate::view::WHOLE,
            };
            Worker::default().handle(&gpu, job, &|d| done.borrow_mut().push(d));
            let answered =
                matches!(done.borrow()[..], [Done::Developed { generation: 7, view: false, photo: None, .. }]);
            assert_eq!(answered, !view, "{done:?}");
        }
    }

    /// A RAW the GPU has no memory for is said not to open, and the worker goes on; a CA correction that ran out of
    /// memory is not taken for done.
    #[test]
    fn loads_run_out_of_memory() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let (w, h) = (512u32, 384u32);
        let mut pattern = [0; 36];
        pattern[..4].copy_from_slice(&[0, 1, 1, 2]);
        let data = Arc::new(RawData {
            pixels: crate::raw::Pixels::Bayer(vec![0.2; (w * h) as usize]),
            width: w,
            height: h,
            pattern,
            pattern_size: [2, 2],
            crop: [0, 0, w, h],
            orientation: 1,
            camera: crate::develop::Camera::neutral(),
        });
        let done = std::cell::RefCell::new(Vec::new());
        let notify = |d: Done| done.borrow_mut().push(d);
        let mut worker = Worker::default();
        for (room, opens) in [(1024, false), (u64::MAX, true)] {
            gpu.max_test_buffer.set(room);
            worker.handle(&gpu, Job::LoadRaw(1, PathBuf::new(), data.clone()), &notify);
            let said = done.borrow_mut().pop();
            assert!(matches!(said, Some(Done::RawLoaded(1, _, r)) if r.is_ok() == opens));
        }
        let first = worker.raw.as_ref().unwrap().id;
        gpu.max_test_buffer.set(1024);
        gpu.low_memory.set(false);
        assert!(catch_unwind(AssertUnwindSafe(|| worker.sync_ca(&gpu, true))).is_err());
        assert!(worker.raw.is_some());
        gpu.max_test_buffer.set(u64::MAX);
        gpu.low_memory.set(true);
        worker.sync_ca(&gpu, true);
        assert!(worker.raw_ca && worker.raw.as_ref().unwrap().id != first, "not tried again");
    }

    /// What is found in a raster does not depend on the lens correction of the RAW open before it.
    #[test]
    fn only_a_raw_has_a_lens_geometry() {
        let photo = || Photo { width: 2, height: 1, pixels: vec![[0.5; 4]; 2] };
        let detail = crate::develop::Detail { lens_distortion: 20.0, ..Default::default() };
        let raster = Decoded::Raster(Arc::new(Pyramid::new(photo())));
        let raw = Decoded::raw(photo(), crate::develop::Camera::neutral(), (2, 1));
        assert_eq!(geometry(&raster, &detail), geometry(&raster, &Default::default()));
        assert_eq!(geometry(&raw, &detail), detail.geometry());
    }

    /// Opening another RAW mid-run drops the AI run: no result reaches the
    /// new photo; asked again, the new photo gets its own.
    #[cfg(feature = "ai")]
    #[test]
    fn stale_ai_result_is_dropped() {
        if crate::ai::models_dir().is_none() {
            return eprintln!("no models, skipped");
        }
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let photo = |v: f32| {
            let mut pattern = [0; 36];
            pattern[..4].copy_from_slice(&[0, 1, 1, 2]);
            let (w, h) = (2400, 1800);
            Arc::new(RawData {
                pixels: crate::raw::Pixels::Bayer(vec![v; w * h]),
                width: w as u32,
                height: h as u32,
                pattern,
                pattern_size: [2, 2],
                crop: [0, 0, w as u32, h as u32],
                orientation: 1,
                camera: crate::develop::Camera::neutral(),
            })
        };
        let done = std::cell::RefCell::new(Vec::new());
        let notify = |d: Done| done.borrow_mut().push(d);
        let mut worker = Worker::default();
        let mut develop = Develop::default();
        develop.detail.nr_ai = true;
        let job = |generation| Job::DevelopRaw {
            details: Vec::new(),
            generation,
            region: Region { center: [1200.0, 900.0], size: [2400.0, 1800.0], angle: 0.0 },
            width: 300,
            height: 225,
            develop,
            profile: Profile::Standard,
            view: false,
            span: crate::view::WHOLE,
        };
        worker.handle(&gpu, Job::LoadRaw(1, PathBuf::new(), photo(0.2)), &notify);
        worker.handle(&gpu, job(1), &notify);
        assert!(worker.ai_step(&gpu, &notify), "one tile of several");
        worker.handle(&gpu, Job::LoadRaw(2, PathBuf::new(), photo(0.5)), &notify);
        assert!(!worker.ai_step(&gpu, &notify), "the old run is gone");
        assert!(worker.raw.as_ref().unwrap().ai.is_none());
        worker.handle(&gpu, job(2), &notify);
        while worker.ai_step(&gpu, &notify) {}
        assert!(worker.raw.as_ref().unwrap().ai.is_some());
        let ready: Vec<u64> =
            done.borrow().iter().filter_map(|d| if let Done::AiReady(g) = d { Some(*g) } else { None }).collect();
        assert_eq!(ready, [2]);
    }

    /// A RAW the AI cannot denoise says why each time AI is picked again,
    /// not only the first time.
    #[cfg(feature = "ai")]
    #[test]
    fn ai_failure_is_reported_again() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        // A 2×2 pattern without R and B in RGGB order: no net takes it (nor do missing models).
        let mut pattern = [1; 36];
        pattern[0] = 0;
        let data = Arc::new(RawData {
            pixels: crate::raw::Pixels::Bayer(vec![0.2; 64 * 64]),
            width: 64,
            height: 64,
            pattern,
            pattern_size: [2, 2],
            crop: [0, 0, 64, 64],
            orientation: 1,
            camera: crate::develop::Camera::neutral(),
        });
        let done = std::cell::RefCell::new(Vec::new());
        let notify = |d: Done| done.borrow_mut().push(d);
        let mut worker = Worker::default();
        worker.handle(&gpu, Job::LoadRaw(1, PathBuf::new(), data), &notify);
        let mut develop = |ai: bool| {
            let mut develop = Develop::default();
            develop.detail.nr_ai = ai;
            let region = Region { center: [32.0, 32.0], size: [64.0, 64.0], angle: 0.0 };
            let job = Job::DevelopRaw {
                generation: 1,
                region,
                width: 64,
                height: 64,
                develop,
                details: Vec::new(),
                profile: Profile::Standard,
                view: false,
                span: crate::view::WHOLE,
            };
            worker.handle(&gpu, job, &notify);
        };
        let failures = || done.borrow().iter().filter(|d| matches!(d, Done::AiFailed(1, _))).count();
        develop(true);
        assert_eq!(failures(), 1);
        develop(true);
        assert_eq!(failures(), 1, "not repeated on every develop");
        develop(false);
        develop(true);
        assert_eq!(failures(), 2);
    }

    #[test]
    fn tiles_are_the_cheapest_that_fit() {
        let photo = [6000, 4000];
        let bytes = |[w, h]: [u32; 2], m: u64| (w as u64 + 2 * m) * (h as u64 + 2 * m) * 16;
        assert_eq!(tile_size(photo, 0, 0, u64::MAX, 1), Some(photo), "all at once where it fits");
        for (margin, mb) in [(865, 128), (865, 192), (982, 256), (71, 48)] {
            let t = tile_size(photo, margin, 0, mb << 20, 1).unwrap();
            assert!(bytes(t, margin) <= mb << 20, "{t:?}");
            let work = photo[0].div_ceil(t[0]) as u64 * photo[1].div_ceil(t[1]) as u64 * bytes(t, margin) / 16;
            assert!(
                work < 10 * 24_000_000,
                "margin {margin}, {mb} MB: {t:?} develops {} times the photo",
                work / 24_000_000
            );
        }
        // With no margin, as few as fit: strips.
        let count = |[w, h]: [u32; 2], mb: u64| {
            let t = tile_size([w, h], 0, 0, mb << 20, 1).unwrap();
            w.div_ceil(t[0]) * h.div_ceil(t[1])
        };
        assert_eq!((count([9504, 6336], 192), count(photo, 128), count(photo, 48)), (5, 3, 8));
        assert_eq!(tile_size(photo, 865, 0, 32 << 20, 1), None, "all margin");
        assert_eq!(tile_size([5, 3], 865, 0, 128 << 20, 1), Some([5, 3]), "a tiny crop");
        // What masks read past the edges, and what their develops share.
        let [w, h] = tile_size(photo, 100, 50, 64 << 20, 4).unwrap();
        assert!((w as u64 + 100) * (h as u64 + 100) * 16 <= 16 << 20);
    }

    /// Exporting in many tiles gives the same pixels as in one: detail
    /// tools, rotation and the creative vignette see no seams.
    #[test]
    fn export_tiles_match_one_pass() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let (w, h) = (640, 480);
        let pixels = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let t = ((x * 0.37).sin() * (y * 0.23).cos() * 0.5 + 0.5) * 0.4;
                [0.05 + t, 0.1 + x / w as f32 * 0.3, 0.05 + y / h as f32 * 0.3]
            })
            .collect();
        let data = Arc::new(RawData {
            pixels: crate::raw::Pixels::Rgb(pixels),
            width: w,
            height: h,
            pattern: [0; 36],
            pattern_size: [1, 1],
            crop: [0, 0, w, h],
            orientation: 1,
            camera: crate::develop::Camera::neutral(),
        });
        let notify = |_: Done| {};
        let mut worker = Worker::default();
        let decoded = load_raw(&mut worker, &gpu, PathBuf::new(), data);
        let detail = crate::develop::Detail {
            nr_luma: 30.0,
            sharpen: 40.0,
            local_contrast: 40.0,
            dehaze: 30.0,
            ..Default::default()
        };
        let mut grade = Grade::default();
        grade.params.vignette = -60.0;
        (grade.params.grain, grade.params.grain_color) = (40.0, 50.0);
        let mut editor = crate::masks::Editor::default();
        editor.brush.follow = true;
        for (kind, at) in [(crate::masks::Kind::Radial, [0.5, 0.35]), (crate::masks::Kind::Brush, [0.4, 0.4])] {
            editor.begin(&mut grade.masks, kind, crate::masks::Target::New);
            editor.press(&mut grade.masks, at, 0.01, false, || None);
            editor.release(&mut grade.masks, at, 0.01);
        }
        grade.masks.iter_mut().for_each(|f| (f.adjust.exposure, f.detail.sharpness) = (1.0, 40.0));
        // Another photo's Decoded (same camera, same size) never exports this one's pixels: its own file is read, missing here.
        let other = Decoded::raw(
            Photo { width: 4, height: 3, pixels: vec![[0.2; 4]; 12] },
            crate::develop::Camera::neutral(),
            (w, h),
        );
        let e = PhotoExport {
            decoded,
            source: PathBuf::new(),
            crop: Region { center: [320.0, 240.0], size: [480.0, 320.0], angle: 5.0 },
            develop: Develop { detail, ..Develop::default() },
            profile: Profile::Standard,
            grade,
            look: Stack { input: Profile::Standard, layers: Vec::new(), blend: Blend::Chain },
            format: PhotoFormat::Tiff16,
            quality: 90,
            path: PathBuf::new(),
            cancel: Arc::default(),
            tags: Default::default(),
        };
        assert!(worker.export_photo(&gpu, &PhotoExport { decoded: other, ..e.clone() }, u64::MAX, &notify).is_err());
        let one = worker.export_photo(&gpu, &e, u64::MAX, &notify).unwrap().unwrap().rgb;
        // Four columns of three (plus the margin all round).
        let m = export_margin(&e);
        let budget = (256 + 2 * m) * 16 * (256 + 2 * m);
        let size = tile_size([480, 320], m, EXPORT_ALIGN as u64, budget, 1).unwrap();
        assert!(size[0] < 480 && size[1] < 320, "{size:?}");
        let Exported { w: ew, h: eh, rgb: many, .. } = worker.export_photo(&gpu, &e, budget, &notify).unwrap().unwrap();
        assert_eq!((ew, eh, one.len()), (480, 320, many.len()));
        let worst = one.iter().zip(&many).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst <= 64, "tile seams differ by {worst}/65535");
        // Out of memory until the tiles are small enough: smaller ones, the same pixels.
        gpu.low_memory.set(false);
        gpu.max_test_buffer.set((480 + 2 * m) * (320 + 2 * m) * 15);
        let fitted = worker.export_photo(&gpu, &e, u64::MAX, &notify).unwrap().unwrap().rgb;
        assert!(!gpu.low_memory.get(), "the next export starts fast again");
        assert!(one.iter().zip(&fitted).all(|(a, b)| a.abs_diff(*b) <= 64));
        // Never small enough: an error, and the worker still exports once there is memory again.
        gpu.max_test_buffer.set(4 * m * m * 16);
        assert!(worker.export_photo(&gpu, &e, u64::MAX, &notify).is_err());
        gpu.max_test_buffer.set(u64::MAX);
        assert!(worker.export_photo(&gpu, &e, u64::MAX, &notify).unwrap().is_some());
        // HDR: the developed RAW hands its scene to the gain, one per pixel, above 1 (log2 > 0).
        let mut hdr = PhotoExport { format: PhotoFormat::UltraHdr, ..e };
        hdr.grade.params.hdr_stops = 2.0;
        let img = worker.export_photo(&gpu, &hdr, budget, &notify).unwrap().unwrap();
        assert_eq!(img.gains.len(), 480 * 320);
        assert!(img.gains.iter().all(|&g| g > 0 && g < 65535), "{:?}", &img.gains[..8]);
        hdr.cancel.store(true, Ordering::Relaxed);
        assert!(worker.export_photo(&gpu, &hdr, u64::MAX, &notify).unwrap().is_none());
    }

    #[test]
    fn renders_past_the_one_axis_dispatch_limit() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        // 17.2 MP: more than 65535 workgroups of 256 on one axis.
        let (w, h) = (4200u32, 4100u32);
        if gpu.device.limits().max_storage_buffer_binding_size < w as u64 * h as u64 * 16 {
            return eprintln!("buffers too small on this GPU, skipped");
        }
        let ph = gpu.upload(&Photo { width: w, height: h, pixels: vec![[0.5, 0.5, 0.5, 1.0]; (w * h) as usize] });
        let rgba = gpu.render(&ph, &Grade::default(), None, 0.0);
        assert_eq!(&rgba[rgba.len() - 4..], &rgba[..4], "the last pixel is graded like the first");
    }

    /// A full-size export with the detail tools' widest margin, at several tile budgets, timed:
    /// `RAWVIBES_RAW=x.RW2 cargo test --release -p rawvibes-core heavy_export_time -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn heavy_export_time() {
        let Ok(raw) = std::env::var("RAWVIBES_RAW") else { return };
        let gpu = Gpu::new().unwrap();
        let path = PathBuf::from(raw);
        let mut worker = Worker::default();
        let notify = |_: Done| {};
        let decoded = load_raw(&mut worker, &gpu, path.clone(), Arc::new(crate::raw::read_raw(&path).unwrap()));
        let size = [decoded.size().0 as f32, decoded.size().1 as f32];
        let detail = crate::develop::Detail {
            local_contrast: 40.0,
            shadows: 35.0,
            highlights: -30.0,
            sharpen: 30.0,
            usm: 70.0,
            ..Default::default()
        };
        let e = PhotoExport {
            decoded,
            source: PathBuf::new(),
            crop: Region { center: size.map(|v| v / 2.0), size, angle: 0.0 },
            develop: Develop { detail, ..Develop::default() },
            profile: Profile::Standard,
            grade: Grade::default(),
            look: Stack { input: Profile::Standard, layers: Vec::new(), blend: Blend::Chain },
            format: PhotoFormat::Tiff16,
            quality: 90,
            path: PathBuf::new(),
            cancel: Arc::default(),
            tags: Default::default(),
        };
        eprintln!("margin {}", e.develop.detail.support().ceil());
        let mut first = None;
        for budget in [u64::MAX, 4 * EXPORT_TILE_BYTES, export_budget(&e, false), EXPORT_TILE_BYTES, 128 << 20] {
            let t = std::time::Instant::now();
            let img = worker.export_photo(&gpu, &e, budget, &notify).unwrap().unwrap();
            let took = t.elapsed();
            let first = first.get_or_insert_with(|| img.rgb.clone());
            let off = first.iter().zip(&img.rgb).map(|(a, b)| a.abs_diff(*b));
            let (worst, many) = (off.clone().max().unwrap(), off.filter(|d| *d > 64).count());
            eprintln!("budget {} MB: {took:?}, at most {worst}/65535 off the first, {many} over 64", budget >> 20);
        }
    }

    /// Loads `data` as the worker does and returns the `Decoded` it hands the UI.
    fn load_raw(worker: &mut Worker, gpu: &Gpu, path: PathBuf, data: Arc<RawData>) -> Decoded {
        let out = std::cell::RefCell::new(None);
        let notify = |d: Done| {
            if let Done::RawLoaded(_, _, Ok(d)) = d {
                *out.borrow_mut() = Some(d);
            }
        };
        worker.handle(gpu, Job::LoadRaw(1, path, data), &notify);
        out.into_inner().expect("RAW loaded")
    }

    /// Full export of a real RAW with AI on, timed:
    /// `RAWVIBES_RAW=x.RW2 RAWVIBES_OUT=dir cargo test --release -p rawvibes-core export_sample -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn export_sample() {
        let (Ok(raw), Ok(out)) = (std::env::var("RAWVIBES_RAW"), std::env::var("RAWVIBES_OUT")) else { return };
        let gpu = Gpu::new().unwrap();
        let path = PathBuf::from(raw);
        let mut worker = Worker::default();
        let notify = |_: Done| {};
        let decoded = load_raw(&mut worker, &gpu, path.clone(), Arc::new(crate::raw::read_raw(&path).unwrap()));
        let size = [decoded.size().0 as f32, decoded.size().1 as f32];
        let crop = Region { center: size.map(|v| v / 2.0), size, angle: 0.0 };
        for format in PhotoFormat::ALL {
            let detail =
                crate::develop::Detail { nr_ai: true, nr_ai_strength: 100.0, sharpen: 30.0, ..Default::default() };
            let e = PhotoExport {
                decoded: decoded.clone(),
                source: path.clone(),
                crop,
                develop: Develop { detail, ..Develop::default() },
                profile: Profile::Standard,
                grade: {
                    let mut g = Grade::default();
                    g.params.hdr_stops = export::HDR_HEADROOM;
                    g
                },
                look: Stack { input: Profile::Standard, layers: Vec::new(), blend: Blend::Chain },
                format,
                quality: 90,
                path: PathBuf::from(&out).join(format!("export-{}.{}", format.tag(), format.ext())),
                cancel: Arc::default(),
                tags: crate::meta::tags(
                    crate::meta::read(&path).as_ref(),
                    &crate::sidecar::Meta {
                        creator: "RawVibes test".into(),
                        title: "Sample".into(),
                        ..Default::default()
                    },
                    crate::meta::Policy::Essential,
                    Decoded::fit_size(&crop, u32::MAX),
                ),
            };
            let t = std::time::Instant::now();
            let img = worker.export_photo(&gpu, &e, EXPORT_TILE_BYTES, &notify).unwrap().unwrap();
            let (w, h, dev) = (img.w, img.h, t.elapsed());
            if format == PhotoFormat::Tiff16 {
                // A worker that lost the RAW (a GPU job failed) exports the same from the file.
                let again = Worker::default().export_photo(&gpu, &e, EXPORT_TILE_BYTES, &notify).unwrap().unwrap();
                assert!(img.rgb == again.rgb);
            }
            export::save(&e.path, img, format, 90, &e.tags, || false).unwrap();
            let size = std::fs::metadata(&e.path).unwrap().len();
            eprintln!("{format:?} {w}x{h}: develop {dev:.2?}, total {:.2?}, {} MB", t.elapsed(), size / 1_000_000);
        }
    }

    /// The RAW renders at the size it was developed at, from the GPU; the
    /// small CPU copy it hands back only brings it back (e.g. after the chart).
    #[test]
    fn raw_renders_full_size_and_comes_back_after_the_chart() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let (w, h) = (1200, 800);
        let data = Arc::new(RawData {
            pixels: crate::raw::Pixels::Rgb(vec![[0.2, 0.3, 0.25]; (w * h) as usize]),
            width: w,
            height: h,
            pattern: [0; 36],
            pattern_size: [1, 1],
            crop: [0, 0, w, h],
            orientation: 1,
            camera: crate::develop::Camera::neutral(),
        });
        let done = std::cell::RefCell::new(Vec::new());
        let notify = |d: Done| done.borrow_mut().push(d);
        let mut worker = Worker::default();
        worker.handle(&gpu, Job::LoadRaw(1, PathBuf::new(), data), &notify);
        let region = Region { center: [600.0, 400.0], size: [1200.0, 800.0], angle: 0.0 };
        let develop = Develop::default();
        let job = |view| Job::DevelopRaw {
            generation: 1,
            region,
            width: 1000,
            height: 667,
            develop,
            details: Vec::new(),
            profile: Profile::Standard,
            view,
            span: crate::view::WHOLE,
        };
        worker.handle(&gpu, job(false), &notify);
        let small = done.borrow().iter().find_map(|d| match d {
            Done::Developed { photo: Some(p), .. } => Some(p.clone()),
            _ => None,
        });
        let small = small.expect("developed");
        assert!(small.width.max(small.height) <= SMALL_COPY);
        let rendered = |worker: &mut Worker| {
            done.borrow_mut().clear();
            worker.handle(&gpu, Job::Render(Grade::default(), 0.0), &notify);
            match done.borrow().last() {
                Some(Done::Graded { width, height, .. }) => (*width, *height),
                other => panic!("{other:?}"),
            }
        };
        worker.handle(&gpu, Job::SetPhoto(small.clone()), &notify);
        assert_eq!(rendered(&mut worker), (1000, 667));
        let chart = Arc::new(Photo { width: 8, height: 4, pixels: vec![[0.5, 0.5, 0.5, 1.0]; 32] });
        // The LUT browser's thumbnails follow it: the chart, the RAW again, the same chart again.
        let thumb_w = |w: &Worker| w.thumb.as_ref().map(|t| t.width);
        for _ in 0..2 {
            worker.handle(&gpu, Job::SetPhoto(chart.clone()), &notify);
            assert_eq!(rendered(&mut worker), (8, 4));
            assert_eq!(thumb_w(&worker), Some(8));
            worker.handle(&gpu, Job::SetPhoto(small.clone()), &notify);
            assert_eq!(rendered(&mut worker), (1000, 667));
            assert_ne!(thumb_w(&worker), Some(8));
        }
    }

    /// The neutral grade must bake to an identity LUT, and the baked LUT
    /// must reproduce the direct per-pixel grade (preview == export).
    #[test]
    fn identity_and_preview_matches_lut() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let lut = gpu.bake(&Grade::default(), 17, "id".into());
        for (i, v) in lut.data.iter().enumerate() {
            let e = [(i % 17) as f32 / 16.0, (i / 17 % 17) as f32 / 16.0, (i / 289) as f32 / 16.0];
            for c in 0..3 {
                assert!((v[c] - e[c]).abs() < 2e-4, "lattice {i}: {v:?} vs {e:?}");
            }
        }

        let mut grade = Grade::default();
        grade.params.exposure = 0.4;
        grade.params.temperature = 30.0;
        grade.params.saturation = 20.0;
        grade.params.hue_shift[5] = 40.0;
        (grade.params.film_sat, grade.params.film_density, grade.params.mixer[1]) = (40.0, 50.0, 15.0);
        (grade.params.match_amount, grade.params.match_ab) = (60.0, [0.1, 0.02, -0.03, 0.05, 0.01, -0.005]);
        grade.curves[0] = vec![(0.0, 0.05), (0.5, 0.55), (1.0, 0.95)];
        grade.curves[crate::grade::HUE_SAT] = vec![(0.0, 0.5), (0.6, 0.7), (1.0, 0.5)];
        grade.curves[crate::grade::MATCH_L] = vec![(0.0, 0.03), (0.5, 0.47), (1.0, 0.97)];
        let photo = Photo {
            width: 64,
            height: 1,
            pixels: (0..64)
                .map(|i| {
                    let t = i as f32 / 63.0;
                    [t, (t * 7.0) % 1.0, 1.0 - t, 1.0]
                })
                .collect(),
        };
        let gp = gpu.upload(&photo);
        let direct = gpu.render(&gp, &grade, None, 0.0);
        let via_lut = gpu.apply_lut(&gp, Params::default(), &gpu.upload_lut(&gpu.bake(&grade, 65, "t".into())), 0.0);
        let diff: Vec<u8> = direct.iter().zip(&via_lut).map(|(a, b)| a.abs_diff(*b)).collect();
        let worst = *diff.iter().max().unwrap();
        let mean = diff.iter().map(|&d| d as f32).sum::<f32>() / diff.len() as f32;
        // ponytail: peak error comes from out-of-gamut clamping of strongly saturated darks.
        assert!(worst <= 8 && mean < 0.5, "65³ LUT vs direct grade: worst {worst}/255, mean {mean}");
    }

    /// Masks change what they cover and nothing else; combined parts, the crop's map and
    /// the shown mask.
    #[test]
    fn masks_change_only_what_they_cover() {
        use crate::masks::{Mask, Mode, Part, Shape, Stroke};
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let photo = gpu.upload(&grey(64, 32));
        let part = |shape, mode| Part { shape, mode, invert: false, opacity: 100.0 };
        let mask = |parts: Vec<Part>| {
            let mut f = Mask { parts, ..Mask::new(Shape::Brush { strokes: Vec::new() }) };
            f.adjust.exposure = 1.0;
            f
        };
        let linear = Shape::Linear { from: [0.4, 0.0], to: [0.6, 0.0] };
        let radial = Shape::Radial { center: [0.25, 0.25], radii: [0.1, 0.1], angle: 0.0, feather: 0.0 };
        let stroke =
            Stroke { points: vec![[0.75, 0.25]], radius: 0.1, feather: 0.0, flow: 100.0, erase: false, edges: 0.0 };
        let brush = Shape::Brush { strokes: vec![stroke] };
        let grade = |masks| Grade { masks, ..Default::default() };
        let at = |g: &Grade, x: usize, y: usize| gpu.render(&photo, g, None, 0.0)[(y * 64 + x) * 4];
        let mut g = grade(vec![mask(vec![part(linear.clone(), Mode::Add)])]);
        let [l, m, r] = [2, 32, 62].map(|x| at(&g, x, 16));
        assert!(l > m && m > r && r == 128, "{l} {m} {r}");
        // As the whole grade with that exposure, where the mask is full.
        let mut whole = Grade::default();
        whole.params.exposure = 1.0;
        assert_eq!(l, at(&whole, 2, 16));
        // Switched off, and mapped onto the photo's right half.
        g.masks[0].on = false;
        assert_eq!(at(&g, 2, 16), 128);
        g.masks[0].on = true;
        g.params.image_map = [0.6, 0.0, 0.4, 0.0, 0.0, 0.2];
        assert_eq!(at(&g, 2, 16), 128);
        // Minus a circle; intersected with it; inverted.
        let mut g = grade(vec![mask(vec![part(linear, Mode::Add), part(radial, Mode::Subtract)])]);
        assert_eq!((at(&g, 16, 16), at(&g, 2, 16)), (128, l));
        g.masks[0].parts[1].mode = Mode::Intersect;
        assert_eq!((at(&g, 16, 16), at(&g, 2, 16)), (l, 128));
        g.masks[0].parts[1].invert = true;
        assert_eq!((at(&g, 16, 16), at(&g, 2, 16)), (128, l));
        // A brush, a tonal and a colour range (grey is OKLab 60%).
        let g = grade(vec![mask(vec![part(brush, Mode::Add)])]);
        assert_eq!((at(&g, 48, 16), at(&g, 16, 16)), (l, 128));
        let range = |low, high| grade(vec![mask(vec![part(Shape::Luminance { low, high, feather: 5.0 }, Mode::Add)])]);
        assert_eq!((at(&range(50.0, 70.0), 0, 0), at(&range(80.0, 100.0), 0, 0)), (l, 128));
        let lab = crate::masks::source_lab([0.5; 3], Profile::Standard);
        let color = |lab| grade(vec![mask(vec![part(Shape::Color { lab, range: 20.0, feather: 0.0 }, Mode::Add)])]);
        assert_eq!((at(&color(lab), 0, 0), at(&color([lab[0], 0.2, 0.0]), 0, 0)), (l, 128));
        // The mask shown: red where it is.
        let mut g = g;
        (g.params.mask_show, g.params.mask_tint) = (1, [1.0, 0.0, 0.0]);
        let px = gpu.render(&photo, &g, None, 0.0);
        let rgb = |x: usize| &px[(16 * 64 + x) * 4..][..3];
        assert!(rgb(48)[0] > rgb(48)[1] + 80 && rgb(16) == [128; 3]);
    }

    /// A mask of a concept does nothing until it is found, not even inverted, and leaves the others alone.
    #[test]
    fn concepts_wait_to_be_found() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let photo = gpu.upload(&grey(64, 32));
        let sky = Shape::Ai { what: Concept::Sky, grow: 0.0, feather: 0.0 };
        let stroke = crate::masks::Stroke {
            points: vec![[0.75, 0.25]],
            radius: 0.1,
            feather: 0.0,
            flow: 100.0,
            erase: false,
            edges: 0.0,
        };
        let mut masks = vec![Mask::new(sky), Mask::new(Shape::Brush { strokes: vec![stroke] })];
        masks.iter_mut().for_each(|m| m.adjust.exposure = 1.0);
        masks[0].parts[0].invert = true;
        let g = Grade { masks, ..Default::default() };
        let at = |x: usize| gpu.render(&photo, &g, None, 0.0)[(16 * 64 + x) * 4];
        assert_eq!(at(16), 128);
        assert!(at(48) > 160);
        // Found nowhere: all of the photo is not it.
        photo.seen.borrow_mut().segments = vec![(Concept::Sky, Arc::new(Segment::filled(0, (64, 32))))];
        assert!(at(16) > 160);
    }

    /// Every control and curve of a mask over the whole photo does what the grade's own does.
    #[test]
    fn mask_controls_match_the_grade() {
        use crate::masks::{Mask, Shape};
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let photo = gpu.upload(&Photo {
            width: 64,
            height: 1,
            pixels: (0..64).map(|i| i as f32 / 63.0).map(|t| [t, (t * 7.0) % 1.0, 1.0 - t, 1.0]).collect(),
        });
        let check = |name: &str, want: &Grade| {
            let all = Shape::Luminance { low: 0.0, high: 100.0, feather: 100.0 };
            let mask = Mask { adjust: want.params, curves: want.curves.clone(), ..Mask::new(all) };
            let got = gpu.render(&photo, &Grade { masks: vec![mask], ..Default::default() }, None, 0.0);
            let want = gpu.render(&photo, want, None, 0.0);
            assert_ne!(want, gpu.render(&photo, &Grade::default(), None, 0.0), "{name} does nothing");
            let worst = got.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(worst <= Some(1), "{name}: {worst:?}");
        };
        // Every float a mask adds, by its place in Params: not the black & white mixer (61–65), the
        // match (68–74), nor what comes after the hue (the skin's have a test of their own).
        for i in (0..61).chain([66, 67, 75, 76]) {
            // The wheels' fourth value is unused.
            if (12..28).contains(&i) && i % 4 == 3 {
                continue;
            }
            for v in if (66..76).contains(&i) { [40.0, 90.0] } else { [-60.0, 35.0] } {
                let mut want = Grade::default();
                let k = match i {
                    2 | 12..28 => 0.02,
                    _ => 1.0,
                };
                bytemuck::cast_slice_mut::<Params, f32>(std::slice::from_mut(&mut want.params))[i] = v * k;
                check(&format!("control {i} at {}", v * k), &want);
            }
        }
        for ch in 0..crate::grade::MATCH_L {
            let mut want = Grade::default();
            want.curves[ch] = vec![(0.0, 0.45), (0.4, 0.7), (1.0, 0.45)];
            check(&format!("curve {ch}"), &want);
        }
    }

    /// A mask's detail acts under its mask only, and the same exported as previewed.
    #[test]
    fn mask_detail_stays_under_its_mask() {
        use crate::masks::{LocalDetail, Mask, Shape};
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let (w, h) = (128, 64);
        let pixels = (0..w * h).map(|i| [0.15 + 0.1 * ((i % w) as f32 * 0.8).sin() * ((i / w) as f32 * 0.7).cos(); 3]);
        let data = RawData {
            pixels: crate::raw::Pixels::Rgb(pixels.collect()),
            width: w,
            height: h,
            pattern: [0; 36],
            pattern_size: [1, 1],
            crop: [0, 0, w, h],
            orientation: 1,
            camera: crate::develop::Camera::neutral(),
        };
        let raw = gpu.load_raw(&data).unwrap();
        let (r, dev) = (Region::whole(w, h), Develop::default());
        let mut slot = None;
        gpu.develop_into(&mut slot, &raw, &r, w, h, &dev, Profile::Standard).unwrap();
        let photo = slot.as_ref().unwrap();
        let before = gpu.render(photo, &Grade::default(), None, 0.0);
        let left = Shape::Linear { from: [0.45, 0.0], to: [0.55, 0.0] };
        for (clarity, more) in [(80.0, true), (-80.0, false)] {
            let detail = LocalDetail { clarity, ..Default::default() };
            let grade = Grade { masks: vec![Mask { detail, ..Mask::new(left.clone()) }], ..Default::default() };
            let details = details(&grade.masks);
            gpu.develop_alts(photo, &mut Vec::new(), &raw, &r, &dev, &details, Profile::Standard, false).unwrap();
            let after = gpu.render(photo, &grade, None, 0.0);
            let std = |px: &[u8], x0: u32| {
                let v: Vec<f32> = (0..w * h)
                    .filter(|i| (x0..x0 + 48).contains(&(i % w)))
                    .map(|i| px[i as usize * 4] as f32)
                    .collect();
                let m = v.iter().sum::<f32>() / v.len() as f32;
                (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
            };
            assert_eq!(std(&after, 80), std(&before, 80));
            let k = std(&after, 4) / std(&before, 4);
            assert!(if more { k > 1.1 } else { k < 0.9 }, "clarity {clarity}: contrast × {k}");
        }
    }

    fn grey(w: u32, h: u32) -> Photo {
        Photo { width: w, height: h, pixels: vec![[0.5, 0.5, 0.5, 1.0]; (w * h) as usize] }
    }

    fn ramp() -> Photo {
        Photo {
            width: 64,
            height: 1,
            pixels: (0..64).map(|i| [i as f32 / 63.0; 3]).map(|[r, g, b]| [r, g, b, 1.0]).collect(),
        }
    }

    #[test]
    fn soft_light_zero_is_identity() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let mut grade = Grade::default();
        grade.params.soft_light = 0.0;
        let p = gpu.upload(&ramp());
        assert_eq!(gpu.render(&p, &grade, None, 0.0), gpu.render(&p, &Grade::default(), None, 0.0));
    }

    /// RawTherapee's soft light: darker shadows, brighter highlights, mid grey kept.
    #[test]
    fn soft_light_raises_midtone_contrast() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let mut grade = Grade::default();
        grade.params.soft_light = 100.0;
        let p = gpu.upload(&ramp());
        let (plain, soft) = (gpu.render(&p, &Grade::default(), None, 0.0), gpu.render(&p, &grade, None, 0.0));
        let at = |v: &[u8], i: usize| v[i * 4] as i32;
        assert!(at(&soft, 16) < at(&plain, 16) - 3 && at(&soft, 48) > at(&plain, 48) + 3);
        assert!((at(&soft, 63) - at(&plain, 63)).abs() <= 1 && (at(&soft, 0) - at(&plain, 0)).abs() <= 1);
    }

    /// Positive tint is magenta (the slider's right end), negative green.
    #[test]
    fn grade_positive_tint_is_magenta() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let p = gpu.upload(&grey(1, 1));
        for (tint, magenta) in [(50.0, true), (-50.0, false)] {
            let mut grade = Grade::default();
            grade.params.tint = tint;
            let out = gpu.render(&p, &grade, None, 0.0);
            let (r, g, b) = (out[0] as i32, out[1] as i32, out[2] as i32);
            assert_eq!(r > g + 2 && b > g + 2, magenta, "tint {tint}: {:?}", &out[..3]);
            assert_eq!(g > r + 2 && g > b + 2, !magenta, "tint {tint}: {:?}", &out[..3]);
        }
    }

    /// The creative vignette darkens the corners of the photo, not its centre.
    #[test]
    fn creative_vignette_darkens_corners() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let (w, h) = (40, 30);
        let mut grade = Grade::default();
        grade.params.vignette = -60.0;
        let out = gpu.render(&gpu.upload(&grey(w, h)), &grade, None, 0.0);
        let at = |x: u32, y: u32| out[((y * w + x) * 4) as usize];
        assert!(at(0, 0) + 20 < at(w / 2, h / 2), "corner {} centre {}", at(0, 0), at(w / 2, h / 2));
        assert!(at(w / 2, h / 2).abs_diff(128) <= 1);
    }

    /// Film grain keeps the tones, leaves black and white alone, is the same film zoomed in, finer from afar,
    /// and never reaches a LUT.
    #[test]
    fn film_grain() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let photo = gpu.upload(&grey(400, 400));
        let mut g = Grade::default();
        (g.params.grain, g.params.grain_color) = (50.0, 50.0);
        let mut view = |size: f32, p: &GpuPhoto| {
            g.params.image_map = [0.2, 0.2, size, 0.0, 0.0, size];
            gpu.render(p, &g, None, 0.0)
        };
        let stats = |px: &[u8]| {
            let v: Vec<f32> = px.iter().step_by(4).map(|v| *v as f32).collect();
            let mean = v.iter().sum::<f32>() / v.len() as f32;
            (mean, (v.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt())
        };
        let (near, far) = (view(0.05, &photo), view(0.8, &photo));
        let (a, b) = (stats(&near), stats(&far));
        assert!((a.0 - 128.0).abs() < 1.5 && (b.0 - 128.0).abs() < 1.5, "{a:?} {b:?}");
        assert!(a.1 > 4.0 && b.1 < a.1 / 3.0 && b.1 > 0.2, "{a:?} {b:?}");
        assert!(near.as_chunks::<4>().0.iter().any(|c| c[0] != c[1]));
        // Twice as close: every other pixel's neighbourhood is the same film.
        let close = view(0.025, &photo);
        let at = |px: &[u8], x: usize, y: usize| px[(y * 400 + x) * 4] as f32;
        let same = (0..400 * 400).filter(|i| i % 2 == 0).map(|i| (i % 400, i / 400));
        let worst = same.map(|(x, y)| (at(&close, x, y) - at(&near, x / 2, y / 2)).abs()).sum::<f32>() / 80_000.0;
        assert!(worst < 0.6 * a.1, "{worst}");
        for v in [0.0, 1.0] {
            let flat = gpu.upload(&Photo { width: 4, height: 4, pixels: vec![[v, v, v, 1.0]; 16] });
            assert!(view(0.1, &flat).as_chunks::<4>().0.iter().all(|c| c[0] as f32 == v * 255.0));
        }
        assert_eq!(gpu.bake(&g, 9, String::new()).data, gpu.bake(&Grade::default(), 9, String::new()).data);
        // Under a mask only, with none on the photo.
        g.params.grain = 0.0;
        g.params.image_map = [0.0; 6];
        let mut mask = Mask::new(Shape::Linear { from: [0.4, 0.0], to: [0.6, 0.0] });
        mask.adjust.grain = 80.0;
        g.masks = vec![mask];
        let px = gpu.render(&photo, &g, None, 0.0);
        let row = |x0: usize| px[..1600].as_chunks::<4>().0[x0..x0 + 100].iter().any(|c| c[0] != 128);
        assert!(row(0) && !row(300));
    }

    /// The creative vignette and the grain are finishes (the Photo tab's): they never reach a LUT.
    #[test]
    fn finishes_not_in_baked_lut() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let mut grade = Grade::default();
        grade.params.exposure = 0.3;
        let plain = gpu.bake(&grade, 9, String::new());
        (grade.params.vignette, grade.params.vignette_mid, grade.params.grain) = (50.0, 20.0, 60.0);
        assert_eq!(gpu.bake(&grade, 9, String::new()).data, plain.data);
    }

    /// Film colour leaves neutrals alone and makes colours denser, never
    /// lighter; the monochrome mixer outputs grey; the clipping overlay marks
    /// only pixels that clip.
    #[test]
    fn film_mixer_and_overlay() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let px = [[0.5, 0.5, 0.5], [0.8, 0.3, 0.2], [0.2, 0.5, 0.8], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0]];
        let photo = Photo { width: 5, height: 1, pixels: px.iter().map(|&[r, g, b]| [r, g, b, 1.0]).collect() };
        let gp = gpu.upload(&photo);
        let render = |g: &Grade| gpu.render(&gp, g, None, 0.0);
        let luma =
            |o: &[u8], i: usize| 0.2126 * o[i * 4] as f32 + 0.7152 * o[i * 4 + 1] as f32 + 0.0722 * o[i * 4 + 2] as f32;
        let plain = render(&Grade::default());
        for (k, v) in [("film_sat", 60.0), ("film_density", 80.0)] {
            let mut g = Grade::default();
            if k == "film_sat" {
                g.params.film_sat = v
            } else {
                g.params.film_density = v
            }
            let out = render(&g);
            assert!((0..3).all(|c| out[c].abs_diff(plain[c]) <= 1), "{k} moved grey: {:?}", &out[..4]);
            for i in [1, 2] {
                assert!(luma(&out, i) < luma(&plain, i) - 2.0, "{k} did not darken colour {i}");
            }
        }
        // Mixer: every coefficient acts (including a row's own channel),
        // luminance is kept by default, and no setting blows up.
        // Luminance is kept in linear light, where the mixer works.
        let lum = |o: &[u8], i: usize| {
            let lin = |k: usize| crate::photo::srgb_invert_gamma(o[i * 4 + k] as f32 / 255.0);
            (0.2126 * lin(0) + 0.7152 * lin(1) + 0.0722 * lin(2)) * 255.0
        };
        for (i, v) in [(0, 50.0), (0, -50.0), (1, 50.0), (1, -95.0), (1, -100.0), (1, -105.0)] {
            let mut g = Grade::default();
            g.params.mixer[i] = v;
            let out = render(&g);
            assert_ne!(&out[4..7], &plain[4..7], "mixer[{i}] = {v} did nothing");
            assert!((lum(&out, 1) - lum(&plain, 1)).abs() < 4.0, "mixer[{i}] = {v} changed luminance");
            assert!(out[4..7].iter().all(|&c| c < 255), "mixer[{i}] = {v} blew up: {:?}", &out[4..7]);
        }
        let mut g = Grade::default();
        g.params.mixer_mono = 1.0;
        let out = render(&g);
        for i in 0..5 {
            assert!(
                out[i * 4].abs_diff(out[i * 4 + 1]) <= 1 && out[i * 4].abs_diff(out[i * 4 + 2]) <= 1,
                "mono pixel {i} not grey"
            );
        }
        let mut g = Grade::default();
        g.params.exposure = 1.5;
        let bright = render(&g);
        g.params.overlay = 1;
        // 5×1 image: stripes cover x + y in 4..8, i.e. pixel 4 only.
        let marked = render(&g);
        assert_eq!(&marked[..16], &bright[..16]);
        let mut g = Grade::default();
        g.params.overlay = 1;
        assert_eq!(&render(&g)[16..19], &[46, 107, 255], "crushed black not marked");
    }

    /// Skin of any tone keeps the photo's hue and saturation through a strong grade and a LUT, all else takes
    /// them in full; the exported LUT and a mask do as the preview.
    #[test]
    fn skin_is_protected() {
        use crate::masks::{Mask, Shape};
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        // Tones of the Monk and Fitzpatrick scales and the ColorChecker, very fair and flushed ones, then what is
        // not skin.
        let skin = [
            0xeadaba, 0xd7bd96, 0xa07e56, 0x825c43, 0x604134, 0xf4d0b1, 0xe7b48f, 0xd29f7c, 0xba7750, 0x735244,
            0xc29682, 0xf5e1d7, 0xf5d7d2, 0xf0beb9, 0xc98a80,
        ];
        let other = [0x627a9d, 0x576c43, 0x808080, 0xf5f5f5, 0xaf363c, 0xe7c71f, 0xbb5695, 0x0885a1, 0x101010];
        let colour = |c: u32| [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0);
        let source: Vec<_> = skin.into_iter().chain(other).map(colour).collect();
        let pixels = source.iter().map(|c| [c[0], c[1], c[2], 1.0]).collect();
        let photo = gpu.upload(&Photo { width: source.len() as u32, height: 1, pixels });
        let mut swapped = Lut3d::identity(33, Format::Cube);
        swapped.data.iter_mut().for_each(|c| *c = [c[0] * 0.8 + 0.1, c[2] * 0.5 + c[1] * 0.5, c[2] * 0.7 + 0.2]);
        let look = gpu.upload_lut(&swapped);
        let mut grade = Grade::default();
        (grade.params.saturation, grade.params.hue, grade.params.gain) = (30.0, 25.0, [-0.2, -0.1, 0.0, 0.0]);
        let render = |g: &Grade| -> Vec<[f32; 3]> {
            let px = gpu.render(&photo, g, Some(&look), 0.0);
            px.as_chunks::<4>().0.iter().map(|p| [0, 1, 2].map(|k| p[k] as f32 / 255.0)).collect()
        };
        let plain = render(&grade);
        grade.params.skin = 100.0;
        let kept = render(&grade);
        let polar = |c: [f32; 3]| {
            let [l, a, b] = lab::to_oklab(c);
            (b.atan2(a).to_degrees(), a.hypot(b) / l)
        };
        for i in 0..skin.len() {
            let ((h0, s0), (h, s), (hp, _)) = (polar(source[i]), polar(kept[i]), polar(plain[i]));
            // The palest and yellowest are at the edge of the hues: most of the way.
            let allowed = if h0 > 77.0 { 0.6 * (hp - h0).abs() } else { 4.0 };
            assert!((h - h0).abs() <= allowed, "{:06x}: hue {h0} → {h}, unprotected {hp}", skin[i]);
            assert!(h0 > 77.0 || (s / s0 - 1.0).abs() < 0.12, "{:06x}: saturation {s0} → {s}", skin[i]);
        }
        assert_eq!(kept[skin.len()..], plain[skin.len()..], "not skin");

        // A LUT holds it as finely as its lattice.
        let layer = Layer { source: Source::Lut(Arc::new(swapped)), intensity: 1.0, input: Profile::Standard };
        let stack = Stack { input: Profile::Standard, layers: vec![layer], blend: Blend::Chain };
        let baked = gpu.bake_with_look(grade.clone(), stack, 65, String::new());
        for (c, k) in source.iter().zip(&kept) {
            let b = baked.sample(*c);
            assert!((0..3).all(|i| (b[i] - k[i]).abs() < 0.02), "{c:?}: {k:?} previewed, {b:?} in the LUT");
        }

        // A mask adds to it, or takes it away.
        let all = Shape::Luminance { low: 0.0, high: 100.0, feather: 100.0 };
        let of = |shape: &Shape, skin, skin_even| Mask {
            adjust: Params { skin, skin_even, ..Default::default() },
            ..Mask::new(shape.clone())
        };
        let mask = |skin, even| of(&all, skin, even);
        assert_eq!(render(&Grade { masks: vec![mask(-100.0, 0.0)], ..grade.clone() }), plain);
        grade.params.skin = 0.0;
        assert_eq!(render(&Grade { masks: vec![mask(100.0, 0.0)], ..grade.clone() }), kept);
        let evened = render(&Grade { masks: vec![mask(0.0, 100.0)], ..Default::default() });
        grade = Grade::default();
        grade.params.skin_even = 100.0;
        assert_eq!(render(&grade), evened);

        // Its colour, not the clipped grade's: what went out of range does not come back over it.
        let mut hot = Grade::default();
        (hot.params.skin, hot.params.gain) = (100.0, [0.6, 0.0, 30.0, 0.0]);
        let shown = gpu.render(&photo, &hot, None, 0.0);
        let light = skin.iter().position(|c| *c == 0xc29682).expect("listed");
        let got = polar([0, 1, 2].map(|k| shown[4 * light + k] as f32 / 255.0));
        assert!((got.0 - polar(source[light]).0).abs() < 4.0, "hue {} → {}", polar(source[light]).0, got.0);

        // What a network found to be skin is, whatever its colour, in the masks that protect it.
        let ai = Shape::Ai { what: Concept::Skin, grow: 0.0, feather: 0.0 };
        photo.seen.borrow_mut().segments =
            vec![(Concept::Skin, Arc::new(Segment::filled(255, (source.len() as u32, 1))))];
        let mut shifted = Grade::default();
        (shifted.params.saturation, shifted.params.hue, shifted.params.skin) = (30.0, 60.0, 100.0);
        let blue = skin.len();
        let turned = |mask: Mask| {
            let shown = render(&Grade { masks: vec![mask], ..shifted.clone() })[blue];
            (polar(shown).0 - polar(source[blue]).0).abs()
        };
        assert!(turned(of(&ai, 100.0, 0.0)) < 2.0);
        assert!(turned(of(&ai, 100.0, 100.0)) < 2.0, "light of another colour is no blotch");
        let mut parts = of(&ai, 100.0, 0.0);
        parts.parts.push(all.clone().part(crate::masks::Mode::Add));
        assert!(turned(parts.clone()) < 2.0, "still skin with more added");
        parts.parts.swap(0, 1);
        (parts.parts[0].mode, parts.parts[1].mode) = (crate::masks::Mode::Add, crate::masks::Mode::Intersect);
        assert!(turned(parts.clone()) < 2.0, "skin of what was there");
        parts.parts[1].invert = true;
        assert!(turned(parts) > 10.0, "all but skin");
        assert!(turned(of(&all, 100.0, 0.0)) > 10.0, "no network says so");
        assert!(turned(of(&ai, 0.0, 0.0)) > 10.0, "a mask that corrects the skin's colour");
        photo.seen.borrow_mut().segments.clear();

        // Black & white stays so.
        (grade.params.skin, grade.params.mixer_mono) = (100.0, 1.0);
        let grey = gpu.render(&photo, &grade, None, 0.0);
        assert!(grey.as_chunks::<4>().0.iter().all(|p| p[0].abs_diff(p[1]) < 2 && p[1].abs_diff(p[2]) < 2));
    }

    /// A look made of an identity LUT leaves the exported grade unchanged;
    /// a full-strength look LUT replaces the grade's output with lut(grade).
    #[test]
    fn look_luts_follow_the_grade() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let mut grade = Grade::default();
        grade.params.exposure = 0.3;
        grade.params.saturation = 15.0;
        let plain = gpu.bake(&grade, 17, "g".into());
        let layer = |lut: Lut3d| Layer { source: Source::Lut(Arc::new(lut)), intensity: 1.0, input: Profile::Standard };
        let look = |layers, blend| Stack { input: Profile::Standard, layers, blend };
        let same = gpu.bake_with_look(
            grade.clone(),
            look(vec![layer(Lut3d::identity(33, Format::Cube))], Blend::Chain),
            17,
            "g".into(),
        );
        let mut inverted = Lut3d::identity(17, Format::Cube);
        inverted.data.iter_mut().for_each(|c| *c = c.map(|v| 1.0 - v));
        // Mixing a LUT with itself is that LUT; chaining it twice would undo it.
        let twice = vec![layer(inverted.clone()), layer(inverted.clone())];
        let mixed = gpu.bake_with_look(grade.clone(), look(twice, Blend::Mix), 17, "g".into());
        let looked = gpu.bake_with_look(grade, look(vec![layer(inverted)], Blend::Chain), 17, "g".into());
        for (m, l) in mixed.data.iter().zip(&looked.data) {
            assert!((0..3).all(|k| (m[k] - l[k]).abs() < 2e-3), "mixed {m:?} vs chained {l:?}");
        }
        for ((a, b), c) in plain.data.iter().zip(&same.data).zip(&looked.data) {
            for k in 0..3 {
                assert!((a[k] - b[k]).abs() < 1e-4, "identity look changed {a:?} → {b:?}");
                assert!((1.0 - a[k].clamp(0.0, 1.0) - c[k]).abs() < 1e-3, "look not applied: {a:?} → {c:?}");
            }
        }
    }

    /// With a neutral grade the thumbnail base is the identity, so a browsed
    /// LUT looks as it does on the ungraded photo; a graded base feeds it lut(grade).
    #[test]
    fn compare_base_puts_the_grade_before_the_lut() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let bake = |g: &Grade| Arc::new(gpu.bake(g, lab::SOURCE_SIZE, String::new()));
        let neutral = ThumbBase { grade: Grade::default(), looks: Stack::default(), input: Profile::Standard };
        for (v, e) in neutral.compose(17, &bake).data.iter().zip(&Lut3d::identity(17, Format::Cube).data) {
            assert!((0..3).all(|k| (v[k] - e[k]).abs() < 1e-3), "{v:?} vs {e:?}");
        }
        let mut grade = Grade::default();
        grade.params.exposure = 0.4;
        let base = ThumbBase { grade: grade.clone(), looks: Stack::default(), input: Profile::Standard };
        let mut inverted = Lut3d::identity(17, Format::Cube);
        inverted.data.iter_mut().for_each(|c| *c = c.map(|v| 1.0 - v));
        let shown = after(&base.compose(17, &bake), &inverted);
        for (s, g) in shown.data.iter().zip(&gpu.bake(&grade, 17, String::new()).data) {
            assert!((0..3).all(|k| (s[k] - (1.0 - g[k].clamp(0.0, 1.0))).abs() < 2e-3), "{s:?} vs inverted {g:?}");
        }
    }

    /// Every log profile: CPU encode (gamut + OETF) followed by the GPU
    /// decode + view transform must reproduce the CPU view transform, so all
    /// profiles start from the same look and the decoders match the encoders.
    #[test]
    fn log_inputs_match_cpu_view_transform() {
        use crate::photo::{multiply_row1, view_transform};
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let scene: Vec<[f32; 3]> = [0.0f32, 0.02, 0.09, 0.18, 0.36, 0.9, 2.0]
            .iter()
            .map(|&g| [g; 3])
            .chain([[0.30, 0.12, 0.05], [0.05, 0.20, 0.40], [0.10, 0.25, 0.08]])
            .collect();
        for profile in Profile::ALL.into_iter().filter(|p| p.is_log()) {
            let pixels = scene
                .iter()
                .map(|&c| {
                    let [r, g, b] = multiply_row1(&profile.from_rec709(), &c).map(|v| profile.encode(v));
                    [r, g, b, 1.0]
                })
                .collect();
            let photo = Photo { width: scene.len() as u32, height: 1, pixels };
            let mut grade = Grade::default();
            grade.params.set_input(profile);
            let out = gpu.render(&gpu.upload(&photo), &grade, None, 0.0);
            for (i, c) in scene.iter().enumerate() {
                let want = view_transform(*c).map(|v| (v * 255.0).round() as i32);
                let got = [0, 1, 2].map(|k| out[i * 4 + k] as i32);
                let ok = (0..3).all(|k| (got[k] - want[k]).abs() <= 2);
                assert!(ok, "{profile:?} {c:?}: gpu {got:?} cpu {want:?}");
            }
        }
    }

    /// The HDR rendition's gain (grade.wgsl `hdr_gain`): 1 at black and at 0 stops,
    /// the peak where SDR reaches white, monotone in the scene and in the headroom;
    /// the same from a log signal as from a developed RAW's scene channel.
    #[test]
    fn hdr_gain_extends_only_the_highlights() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        // Exposed scene max channel (×1.25 of linear), up to past VIEW_WHITE = 6.
        let ms = [0.0f32, 0.01, 0.225, 1.0, 3.0, 6.0, 20.0];
        let gain = |stops: f32, input: Option<Profile>| -> Vec<f32> {
            let pixels = ms
                .iter()
                .map(|&m| match input {
                    Some(p) => {
                        let [r, g, b] = [m / 1.25; 3].map(|v| p.encode(v));
                        [r, g, b, 1.0]
                    }
                    None => [0.5, 0.5, 0.5, m],
                })
                .collect();
            let photo = Photo { width: ms.len() as u32, height: 1, pixels };
            let mut grade = Grade::default();
            if let Some(p) = input {
                grade.params.set_input(p);
            }
            grade.params.hdr_stops = stops;
            let photo = gpu.upload(&photo);
            photo.scene.set(input.is_none());
            let (mut rgb, mut gains) = (Vec::new(), Vec::new());
            gpu.render16(&photo, &grade, None, &mut rgb, &mut gains);
            if stops == 0.0 {
                assert!(gains.is_empty());
                return vec![1.0; ms.len()];
            }
            gains.iter().map(|&g| (g as f32 / 65535.0 * stops).exp2()).collect()
        };
        let reference = |m: f32, peak: f32| (m * (1.0 + m * peak / 36.0) / (1.0 + m / peak)).min(peak);
        let mut last = vec![1.0; ms.len()];
        for stops in [0.0, 1.0, 2.0, 3.0] {
            let g = gain(stops, None);
            let peak = 2f32.powf(stops);
            for (i, &m) in ms.iter().enumerate() {
                let want = if m == 0.0 { 1.0 } else { reference(m, peak) / reference(m, 1.0) };
                assert!((g[i] - want).abs() < 2e-3 * want, "{stops} stops, m {m}: {} want {want}", g[i]);
                assert!(g[i] >= last[i] - 1e-4, "not monotone in the headroom at m {m}");
            }
            assert!(g.windows(2).all(|w| w[1] >= w[0] - 1e-4), "not monotone in the scene: {g:?}");
            assert!((g[0] - 1.0).abs() < 1e-4 && (g[5] - peak).abs() < 2e-3 * peak, "{g:?}");
            last = g;
        }
        // A V-Log photo carries the same scene: the same gain.
        let (raw, vlog) = (gain(2.0, None), gain(2.0, Some(Profile::VLog)));
        for (a, b) in raw.iter().zip(&vlog).take(6) {
            assert!((a - b).abs() < 0.01 * a, "{raw:?} vs {vlog:?}");
        }
    }

    /// The HDR preview: its SDR half is the plain preview; its HDR half, read as
    /// f16, is the SDR in linear Rec.2020 times the gain (export's), 1 = SDR white;
    /// the split's untouched side and divider get no gain.
    #[test]
    fn hdr_preview_is_the_sdr_times_the_gain() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("no GPU, skipped") };
        let f16 = |b: &[u8]| {
            let h = u16::from_le_bytes([b[0], b[1]]) as u32;
            let (e, m) = ((h >> 10) & 31, (h & 1023) as f32);
            let v = if e == 0 { m / 1024.0 * 2f32.powi(-14) } else { (1.0 + m / 1024.0) * 2f32.powi(e as i32 - 15) };
            if h >> 15 == 1 { -v } else { v }
        };
        let ms = [0.0f32, 0.3, 1.0, 3.0, 6.0, 9.0, 0.6, 2.0];
        let pixels = ms.iter().map(|&m| [0.9, 0.6, 0.3, m]).collect();
        let photo = gpu.upload(&Photo { width: ms.len() as u32, height: 1, pixels });
        photo.scene.set(true);
        let mut grade = Grade::default();
        grade.params.hdr_stops = 2.0;
        let (sdr, hdr) = gpu.render_hdr(&photo, &grade, None, 0.0);
        assert_eq!(sdr, gpu.render(&photo, &grade, None, 0.0));
        let (mut rgb, mut gains) = (Vec::new(), Vec::new());
        gpu.render16(&photo, &grade, None, &mut rgb, &mut gains);
        let to2020 = crate::profiles::rec709_to_rec2020();
        for (i, &m) in ms.iter().enumerate() {
            let gain = (gains[i] as f32 / 65535.0 * 2.0).exp2();
            let lin = [0, 1, 2].map(|c| crate::photo::srgb_invert_gamma(rgb[3 * i + c] as f32 / 65535.0));
            let want = crate::photo::multiply_row1(&to2020, &lin).map(|v| v * gain);
            let got = [0, 1, 2].map(|c| f16(&hdr[8 * i + 2 * c..]));
            for c in 0..3 {
                assert!((got[c] - want[c]).abs() < 4e-3 * want[c].max(1.0), "m {m}: {got:?} want {want:?}");
            }
            assert_eq!(f16(&hdr[8 * i + 6..]), 1.0);
        }
        // Split at the middle: the left half is untouched, SDR.
        let (_, hdr) = gpu.render_hdr(&photo, &grade, None, 0.5);
        let srgb = |v: f32| crate::photo::srgb_invert_gamma(v);
        let want = crate::photo::multiply_row1(&to2020, &[srgb(0.9), srgb(0.6), srgb(0.3)]);
        assert!((f16(&hdr[8..]) - want[0]).abs() < 4e-3, "{} vs {}", f16(&hdr[8..]), want[0]);
    }
}
