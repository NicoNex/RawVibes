//! The HDR preview for a Qt HDR surface: the core renders it in GTK's rec2100-linear
//! (linear Rec.2020, 1 = SDR white). Qt's HDR swapchain takes HDR10 (Rec.2020 PQ: Linux,
//! Windows) or extended linear sRGB (scRGB: macOS EDR), as hdrwindow.h asked for.
//! Android takes the gains over the SDR frame instead: it applies as much of them as the
//! screen has headroom for at that moment, where a finished rendition would be clipped.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use half::f16;
use half::slice::HalfFloatSliceExt;
use rawvibes_core::export::pq_encode;
use rawvibes_core::photo::srgb_invert_gamma;
use rawvibes_core::profiles::{rec709_to_rec2020, rec2020_to_rec709};
use rayon::prelude::*;

/// SDR white on the HDR swapchain, as it reports it (hdrwindow.h): cd/m² on an HDR10 one,
/// a multiplier on a scRGB one. Whether that swapchain is HDR at all (the rendition is
/// converted only then) and whether it is HDR10.
static WHITE: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0
static SURFACE: AtomicBool = AtomicBool::new(false);
static PQ: AtomicBool = AtomicBool::new(false);

pub fn surface() -> bool {
    SURFACE.load(Ordering::Acquire)
}

fn white() -> f32 {
    f32::from_bits(WHITE.load(Ordering::Relaxed))
}

/// What the HDR window's swapchain turned out to be. The scale is stored first: once the
/// surface reads HDR, its white is already there.
pub fn set_surface(hdr: bool, white: f32, pq: bool) {
    if white.is_finite() && white > 0.0 {
        WHITE.store(white.to_bits(), Ordering::Relaxed);
    }
    PQ.store(pq, Ordering::Relaxed);
    SURFACE.store(hdr, Ordering::Release);
}

/// `rgba16f` (rec2100-linear) converted for the surface: HDR10 or scRGB in place, or on
/// Android its gains over `sdr`, the same frame in sRGB RGBA8.
pub fn convert(rgba16f: &mut Vec<u8>, sdr: &[u8]) {
    if cfg!(target_os = "android") {
        *rgba16f = gains(rgba16f, sdr);
    } else if PQ.load(Ordering::Relaxed) {
        to_pq(rgba16f, white())
    } else {
        to_scrgb(rgba16f, white())
    }
}

/// Stops a gain of 255 stands for: the most the headroom goes to (`Msg::Headroom`), and what `Engine.kt` reads it as.
const GAIN_STOPS: f32 = 3.0;

/// Each pixel's gain of `rgba16f` (rec2100-linear) over `sdr` (sRGB RGBA8), a byte each: log2, 0 to `GAIN_STOPS`.
fn gains(rgba16f: &[u8], sdr: &[u8]) -> Vec<u8> {
    let linear: Vec<f32> = (0..=255u8).map(|v| srgb_invert_gamma(v as f32 / 255.0)).collect();
    let m = rec709_to_rec2020();
    let (hdr, sdr) = (rgba16f.as_chunks::<8>().0, sdr.as_chunks::<4>().0);
    hdr.par_iter()
        .zip(sdr)
        .with_min_len(4096)
        .map(|(h, s)| {
            let s = [s[0], s[1], s[2]].map(|v| linear[v as usize]);
            let max = |v: [f32; 3]| v[0].max(v[1]).max(v[2]);
            let base = max(m.map(|r| r[0] * s[0] + r[1] * s[1] + r[2] * s[2]));
            let lit = max([0, 2, 4].map(|i| f16::from_le_bytes([h[i], h[i + 1]]).to_f32()));
            if base <= 0.0 { 0 } else { ((lit / base).log2() / GAIN_STOPS * 255.0).round() as u8 }
        })
        .collect()
}

/// `rgba16f` (rec2100-linear, half floats) converted in place to Rec.2100 PQ code values,
/// SDR white at `white` cd/m²; the swapchain shows them as they are.
fn to_pq(rgba16f: &mut [u8], white: f32) {
    // Every half float in, its PQ code out: 65536 encodes per white, not three per pixel per frame.
    static TABLE: Mutex<(u32, Vec<u16>)> = Mutex::new((0, Vec::new()));
    let mut table = TABLE.lock().unwrap_or_else(|e| e.into_inner());
    if table.0 != white.to_bits() || table.1.is_empty() {
        let encode = |bits: u16| {
            let v = f16::from_bits(bits).to_f32();
            if v.is_finite() && v > 0.0 { f16::from_f32(pq_encode(v * white)).to_bits() } else { 0 }
        };
        *table = (white.to_bits(), (0..=u16::MAX).map(encode).collect());
    }
    let lut = &table.1;
    rgba16f.par_chunks_mut(8 * 1024).for_each(|chunk| {
        for px in chunk.as_chunks_mut::<8>().0 {
            for c in px.as_chunks_mut::<2>().0.iter_mut().take(3) {
                *c = lut[u16::from_le_bytes(*c) as usize].to_le_bytes();
            }
        }
    });
}

/// `rgba16f` (rec2100-linear, half floats) converted in place to scRGB, SDR white at `white`;
/// out-of-709 colours go negative, as scRGB allows.
fn to_scrgb(rgba16f: &mut [u8], white: f32) {
    let m = rec2020_to_rec709().map(|row| row.map(|v| v * white));
    // 1024 pixels at a time: half's batched conversions (SIMD where the CPU has it) into stack scratch.
    rgba16f.par_chunks_mut(8 * 1024).for_each(|chunk| {
        let mut halves = [f16::ZERO; 4 * 1024];
        let mut f = [0f32; 4 * 1024];
        let n = chunk.len() / 2;
        for (h, b) in halves.iter_mut().zip(chunk.as_chunks::<2>().0) {
            *h = f16::from_le_bytes(*b);
        }
        halves[..n].convert_to_f32_slice(&mut f[..n]);
        for px in f[..n].as_chunks_mut::<4>().0 {
            let rgb = [px[0], px[1], px[2]];
            for (i, row) in m.iter().enumerate() {
                px[i] = row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2];
            }
        }
        halves[..n].convert_from_f32_slice(&f[..n]);
        for (out, h) in chunk.as_chunks_mut::<2>().0.iter_mut().zip(&halves[..n]) {
            *out = h.to_le_bytes();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// grade.wgsl's REC709_TO_2020, which made the rendition: the conversion must undo it.
    const SHADER_709_TO_2020: [[f32; 3]; 3] =
        [[0.627404, 0.329283, 0.043313], [0.069097, 0.919540, 0.011362], [0.016391, 0.088013, 0.895595]];

    #[test]
    fn the_conversion_undoes_the_shaders_matrix() {
        let m = rec2020_to_rec709();
        for (i, row) in m.iter().enumerate() {
            for j in 0..3 {
                let v: f32 = row.iter().zip(&SHADER_709_TO_2020).map(|(a, col)| a * col[j]).sum();
                assert!((v - if i == j { 1.0 } else { 0.0 }).abs() < 1e-3, "{i},{j}: {v}");
            }
        }
    }

    #[test]
    fn the_gains_are_the_rendition_over_the_sdr() {
        let sdr = [[255u8, 255, 255, 255], [255, 128, 0, 255], [40, 40, 40, 255], [0, 0, 0, 255]];
        let want = [4.0f32, 2.0, 1.0, 1.0];
        let m = rec709_to_rec2020();
        let mut hdr = Vec::new();
        for (px, gain) in sdr.iter().zip(want) {
            let s = [px[0], px[1], px[2]].map(|v| srgb_invert_gamma(v as f32 / 255.0));
            for v in m.map(|r| (r[0] * s[0] + r[1] * s[1] + r[2] * s[2]) * gain).into_iter().chain([1.0]) {
                hdr.extend(f16::from_f32(v).to_le_bytes());
            }
        }
        let got = gains(&hdr, sdr.as_flattened());
        for (g, want) in got.iter().zip(want) {
            assert!((*g as f32 / 255.0 * GAIN_STOPS - want.log2()).abs() < 0.01, "{g} for {want}");
        }
    }

    #[test]
    fn hdr10_puts_sdr_white_at_its_nits() {
        let mut px: Vec<u8> = [1.0f32, 0.0, 4.0, 1.0].iter().flat_map(|&v| f16::from_f32(v).to_le_bytes()).collect();
        to_pq(&mut px, 203.0);
        let got = |i: usize| f16::from_le_bytes([px[2 * i], px[2 * i + 1]]).to_f32();
        // ST 2084: 203 cd/m² ≈ 0.5807, 812 ≈ 0.7255; black stays 0, alpha untouched.
        assert!((got(0) - 0.5807).abs() < 2e-3, "{}", got(0));
        assert_eq!(got(1), 0.0);
        assert!((got(2) - pq_encode(812.0)).abs() < 2e-3, "{}", got(2));
        assert_eq!(got(3), 1.0);
    }

    #[test]
    fn sdr_white_lands_on_white_times_the_scale() {
        let mut px: Vec<u8> = [1.0f32, 1.0, 1.0, 1.0].iter().flat_map(|&v| f16::from_f32(v).to_le_bytes()).collect();
        to_scrgb(&mut px, 2.0);
        for i in 0..3 {
            let v = f16::from_le_bytes([px[2 * i], px[2 * i + 1]]).to_f32();
            assert!((v - 2.0).abs() < 0.01, "{v}");
        }
        assert_eq!(f16::from_le_bytes([px[6], px[7]]).to_f32(), 1.0, "alpha untouched");
    }
}
