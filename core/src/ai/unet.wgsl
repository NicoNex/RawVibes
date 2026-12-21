// UtNet2 layers on planar CHW f32 tensors (channel c of a w×h tensor starts
// at c·w·h). Concat is free: a producer writes at its channel offset of the
// consumer's buffer. Weights: one flat buffer, in blocks of 8 output × 8 input
// channels (`UNet::new`), read by fours.

struct LayerParams {
    // Output size (conv, convT, pool, shuffle).
    w: u32,
    h: u32,
    cin: u32,
    cout: u32,
    // First channel read from `src` / written to `dst`.
    src_c0: u32,
    dst_c0: u32,
    // Kernel size: 3 or 1 (conv), 2 (convT), 0 (no weights: pool, shuffle).
    k: u32,
    // 1: LeakyReLU 0.2 after the bias.
    relu: u32,
    // Offsets of the weights and of the biases in `wt`.
    w_off: u32,
    b_off: u32,
    _pad: vec2<u32>,
}

@group(0) @binding(0) var<storage, read> p: LayerParams;
@group(0) @binding(1) var<storage, read> src: array<f32>;
@group(0) @binding(2) var<storage, read_write> dst: array<f32>;
@group(0) @binding(3) var<storage, read> wt: array<vec4<f32>>;

// Output channels per invocation.
const OC: u32 = 8u;
// Input channels per shared-memory chunk, and the 16 × 16 tile with a 1-px apron.
const IC: u32 = 8u;
const SPAN: u32 = 18u;
// Not zeroed at the start (`UNet::new`): written before it is read.
var<workgroup> tile: array<vec4<f32>, 648>;

fn activate(v: f32) -> f32 {
    return select(v, max(v, 0.2 * v), p.relu == 1u);
}

/// Channel `c` of the input at `i`, 0 past the last channel.
fn src_at(c: u32, i: u32) -> f32 {
    if c >= p.cin { return 0.0; }
    return src[(p.src_c0 + c) * p.w * p.h + i];
}

/// Writes the output channels from `oc0` at `i`.
fn put(oc0: u32, i: u32, a: vec4<f32>, b: vec4<f32>) {
    for (var o = 0u; o < OC; o++) {
        if oc0 + o < p.cout {
            dst[(p.dst_c0 + oc0 + o) * p.w * p.h + i] = activate(select(b[o & 3u], a[o & 3u], o < 4u));
        }
    }
}

// 3×3 (pad 1) or 1×1 convolution; workgroup z = block of OC output channels.
@compute @workgroup_size(16, 16)
fn conv(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_id) l: vec3<u32>,
        @builtin(local_invocation_index) li: u32) {
    let x = wg.x * 16u + l.x;
    let y = wg.y * 16u + l.y;
    let inside = x < p.w && y < p.h;
    let oc0 = wg.z * OC;
    let kk = p.k * p.k;
    let r = p.k / 2u;
    var a = wt[p.b_off + wg.z * 2u];
    var b = wt[p.b_off + wg.z * 2u + 1u];
    var at = p.w_off + wg.z * ((p.cin + 7u) / 8u) * kk * 16u;
    for (var ic0 = 0u; ic0 < p.cin; ic0 += IC) {
        for (var t = li; t < 2u * SPAN * SPAN; t += 256u) {
            let c = ic0 + 4u * (t / (SPAN * SPAN));
            let gx = i32(wg.x * 16u + t % SPAN) - 1;
            let gy = i32(wg.y * 16u + (t / SPAN) % SPAN) - 1;
            var v = vec4<f32>(0.0);
            if gx >= 0 && gy >= 0 && gx < i32(p.w) && gy < i32(p.h) {
                let i = u32(gy) * p.w + u32(gx);
                v = vec4<f32>(src_at(c, i), src_at(c + 1u, i), src_at(c + 2u, i), src_at(c + 3u, i));
            }
            tile[t] = v;
        }
        workgroupBarrier();
        if inside {
            for (var ky = 0u; ky < p.k; ky++) {
                for (var kx = 0u; kx < p.k; kx++) {
                    let t = (l.y + ky + 1u - r) * SPAN + l.x + kx + 1u - r;
                    let v = tile[t];
                    let u = tile[t + SPAN * SPAN];
                    a += wt[at] * v.x + wt[at + 1u] * v.y + wt[at + 2u] * v.z + wt[at + 3u] * v.w
                       + wt[at + 4u] * u.x + wt[at + 5u] * u.y + wt[at + 6u] * u.z + wt[at + 7u] * u.w;
                    b += wt[at + 8u] * v.x + wt[at + 9u] * v.y + wt[at + 10u] * v.z + wt[at + 11u] * v.w
                       + wt[at + 12u] * u.x + wt[at + 13u] * u.y + wt[at + 14u] * u.z + wt[at + 15u] * u.w;
                    at += 16u;
                }
            }
        }
        workgroupBarrier();
    }
    if inside { put(oc0, y * p.w + x, a, b); }
}

// 2×2 stride-2 transposed convolution.
@compute @workgroup_size(16, 16)
fn convt(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_id) l: vec3<u32>) {
    let x = wg.x * 16u + l.x;
    let y = wg.y * 16u + l.y;
    if x >= p.w || y >= p.h { return; }
    let iw = p.w / 2u;
    let n = iw * (p.h / 2u);
    let i = (y / 2u) * iw + x / 2u;
    var a = wt[p.b_off + wg.z * 2u];
    var b = wt[p.b_off + wg.z * 2u + 1u];
    let at = p.w_off + wg.z * ((p.cin + 7u) / 8u) * 64u + ((y % 2u) * 2u + x % 2u) * 16u;
    for (var c = 0u; c < p.cin; c++) {
        let v = src[(p.src_c0 + c) * n + i];
        let w = at + c / 8u * 64u + c % 8u;
        a += wt[w] * v;
        b += wt[w + 8u] * v;
    }
    put(wg.z * OC, y * p.w + x, a, b);
}

// 2×2 stride-2 max pooling; workgroup z = channel.
@compute @workgroup_size(16, 16)
fn pool(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_id) l: vec3<u32>) {
    let x = wg.x * 16u + l.x;
    let y = wg.y * 16u + l.y;
    if x >= p.w || y >= p.h { return; }
    let iw = p.w * 2u;
    let base = (p.src_c0 + wg.z) * iw * p.h * 2u + 2u * y * iw + 2u * x;
    let m = max(max(src[base], src[base + 1u]), max(src[base + iw], src[base + iw + 1u]));
    dst[(p.dst_c0 + wg.z) * p.w * p.h + y * p.w + x] = m;
}

// DepthToSpace, block 2, CRD: out[c, 2y+i, 2x+j] = in[4c + 2i + j, y, x]; z = channel.
@compute @workgroup_size(16, 16)
fn shuffle(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_id) l: vec3<u32>) {
    let x = wg.x * 16u + l.x;
    let y = wg.y * 16u + l.y;
    if x >= p.w || y >= p.h { return; }
    let iw = p.w / 2u;
    let ih = p.h / 2u;
    let ic = wg.z * 4u + (y % 2u) * 2u + x % 2u;
    dst[wg.z * p.w * p.h + y * p.w + x] = src[ic * iw * ih + (y / 2u) * iw + x / 2u];
}
