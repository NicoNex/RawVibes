// Capture and output sharpening on the linear Rec.2020 develop buffer.
// Sharpening: Richardson–Lucy deconvolution of luminance with a Gaussian
// PSF, kept within each pixel's 3×3 range (no halos) and blended in only
// where a detail mask finds edges above the noise.
// Output sharpening: unsharp mask of perceptual lightness L = Y^(1/3) (as
// darktable's sharpen works on Lab L), with a soft threshold for fine noise.

struct DetailParams {
    w: u32,
    h: u32,
    // Gaussian PSF sigma and its kernel radius, in this buffer's pixels.
    sigma: f32,
    radius: i32,
    // Noise model of Y: σ² = a·Y + b.
    a: f32,
    b: f32,
    // Output sharpening: gain on L − blur(L); threshold on |L − blur(L)|.
    // Capture sharpening: `usm` is the amount, 0..1, the deconvolution is blended in by.
    usm: f32,
    usm_threshold: f32,
}

@group(0) @binding(0) var<storage, read> p: DetailParams;
@group(0) @binding(1) var<storage, read_write> lin: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> sa: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> sb: array<vec4<f32>>;
// `sb` for the deconvolution, as planes of one f32 a pixel: its 40 blurs read a quarter of the memory.
@group(0) @binding(3) var<storage, read_write> planes: array<f32>;

fn at(x: i32, y: i32) -> u32 {
    return u32(clamp(y, 0, i32(p.h) - 1)) * p.w + u32(clamp(x, 0, i32(p.w) - 1));
}

fn luma_at(x: i32, y: i32) -> f32 {
    return dot(lin[at(x, y)].xyz, LUMA);
}

/// Sobel gradient magnitude of Y, normalised to a per-pixel step.
fn gradient(x: i32, y: i32) -> f32 {
    let gx = (luma_at(x + 1, y - 1) + 2.0 * luma_at(x + 1, y) + luma_at(x + 1, y + 1))
        - (luma_at(x - 1, y - 1) + 2.0 * luma_at(x - 1, y) + luma_at(x - 1, y + 1));
    let gy = (luma_at(x - 1, y + 1) + 2.0 * luma_at(x, y + 1) + luma_at(x + 1, y + 1))
        - (luma_at(x - 1, y - 1) + 2.0 * luma_at(x, y - 1) + luma_at(x + 1, y - 1));
    return length(vec2<f32>(gx, gy)) * 0.25;
}

// ---------------------------------------------------------------- sharpen

const OBSERVED: u32 = 0u;
const ESTIMATE: u32 = 1u;
const RATIO: u32 = 2u;
// One of the two along x.
const ALONG_X: u32 = 3u;

fn in_plane(plane: u32, i: u32) -> u32 {
    return plane * p.w * p.h + i;
}

// sa = (detail mask, 0, 0, 0); the estimate starts as the observed.
@compute @workgroup_size(256)
fn sh_init(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
           @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    let x = i32(i % p.w);
    let y = i32(i / p.w);
    let l = dot(lin[i].xyz, LUMA);
    // A floor keeps smoothstep's edges apart (equal edges are undefined: NaN).
    let sigma = max(sqrt(max(p.a * l + p.b, 0.0)), 1e-6);
    let mask = smoothstep(2.0 * sigma, 4.0 * sigma, gradient(x, y));
    sa[i] = vec4<f32>(mask, 0.0, 0.0, 0.0);
    planes[in_plane(OBSERVED, i)] = l;
    planes[in_plane(ESTIMATE, i)] = l;
}

fn gauss(d: f32) -> f32 {
    return exp(-d * d / (2.0 * p.sigma * p.sigma));
}

// The PSF along one axis: a Gaussian is one along x, then one along y.
fn psf(plane: u32, i: u32, axis: vec2<i32>) -> f32 {
    let x = i32(i % p.w);
    let y = i32(i / p.w);
    var sum = 0.0;
    var total = 0.0;
    for (var d = -p.radius; d <= p.radius; d++) {
        let k = gauss(f32(d));
        sum += k * planes[in_plane(plane, at(x + d * axis.x, y + d * axis.y))];
        total += k;
    }
    return sum / total;
}

@compute @workgroup_size(256)
fn sh_estimate_x(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
                 @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    planes[in_plane(ALONG_X, i)] = psf(ESTIMATE, i, vec2(1, 0));
}

// Ratio = observed / (PSF ⊗ estimate).
@compute @workgroup_size(256)
fn sh_ratio(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
            @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    planes[in_plane(RATIO, i)] = planes[in_plane(OBSERVED, i)] / max(psf(ALONG_X, i, vec2(0, 1)), 1e-6);
}

@compute @workgroup_size(256)
fn sh_ratio_x(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
              @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    planes[in_plane(ALONG_X, i)] = psf(RATIO, i, vec2(1, 0));
}

// estimate ×= PSF ⊗ ratio (the PSF is symmetric, so it is its own adjoint).
@compute @workgroup_size(256)
fn sh_update(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
             @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    planes[in_plane(ESTIMATE, i)] *= psf(ALONG_X, i, vec2(0, 1));
}

@compute @workgroup_size(256)
fn sh_apply(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
            @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    let x = i32(i % p.w);
    let y = i32(i / p.w);
    let l = planes[in_plane(OBSERVED, i)];
    var lo = l;
    var hi = l;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let v = planes[in_plane(OBSERVED, at(x + dx, y + dy))];
            lo = min(lo, v);
            hi = max(hi, v);
        }
    }
    let sharp = mix(l, clamp(planes[in_plane(ESTIMATE, i)], lo, hi), sa[i].x * p.usm);
    if l > 1e-6 {
        lin[i] = vec4<f32>(lin[i].xyz * (sharp / l), lin[i].w);
    }
}

// ----------------------------------------------------- output sharpening

// sa.x = L; sb.x = L blurred along x; sa.y = blurred along both.
@compute @workgroup_size(256)
fn us_init(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
           @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    sa[i].x = pow(max(dot(lin[i].xyz, LUMA), 0.0), 1.0 / 3.0);
}

@compute @workgroup_size(256)
fn us_blur_h(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
             @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    let x = i32(i % p.w);
    let y = i32(i / p.w);
    var sum = 0.0;
    var total = 0.0;
    for (var d = -p.radius; d <= p.radius; d++) {
        let k = gauss(f32(d));
        sum += k * sa[at(x + d, y)].x;
        total += k;
    }
    sb[i].x = sum / total;
}

@compute @workgroup_size(256)
fn us_blur_v(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
             @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    let x = i32(i % p.w);
    let y = i32(i / p.w);
    var sum = 0.0;
    var total = 0.0;
    for (var d = -p.radius; d <= p.radius; d++) {
        let k = gauss(f32(d));
        sum += k * sb[at(x, y + d)].x;
        total += k;
    }
    sa[i].y = sum / total;
}

@compute @workgroup_size(256)
fn us_apply(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
            @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.w * p.h { return; }
    let l = sa[i].x;
    let d = l - sa[i].y;
    // Below the threshold the detail is taken for noise and left alone.
    let keep = select(1.0, smoothstep(p.usm_threshold, 2.0 * p.usm_threshold, abs(d)), p.usm_threshold > 0.0);
    let sharp = max(l + p.usm * d * keep, 0.0);
    if l > 1e-6 {
        let r = sharp / l;
        lin[i] = vec4<f32>(lin[i].xyz * (r * r * r), lin[i].w);
    }
}
