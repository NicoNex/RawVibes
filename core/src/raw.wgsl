// RAW load passes on the CFA mosaic: as-shot white balance and highlight
// reconstruction (inpaint opposed, after darktable 4.x). Work is spread
// over a 2-D grid of 256-thread workgroups, so huge sensors stay under the
// 65535-workgroups-per-dimension limit.

struct RawParams {
    width: u32,
    height: u32,
    // CFA pattern size (2×2 Bayer, 6×6 X-Trans).
    pw: u32,
    ph: u32,
    // Workgroups of the partial-sums pass (read by the reduce pass).
    groups: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    // As-shot WB gains = clip level of each colour after balancing.
    clip: vec4<f32>,
    // Visible area of the sensor: x, y, width, height.
    crop: vec4<u32>,
    // Mip passes: source width, height; destination width, height.
    size: vec4<u32>,
    // Colour (0 R, 1 G, 2 B) of each pattern cell, row-major.
    pattern: array<u32, 36>,
}

@group(0) @binding(0) var<storage, read> p: RawParams;
@group(0) @binding(1) var<storage, read_write> cfa: array<f32>;
@group(0) @binding(2) var<storage, read_write> out: array<f32>;
@group(0) @binding(3) var<storage, read_write> partials: array<f32>;
@group(0) @binding(4) var<storage, read_write> chroma: array<f32>;

/// Values at or above this fraction of a colour's clip level are clipped.
const CLIP_AT: f32 = 0.99;

fn colour(x: u32, y: u32) -> u32 {
    return p.pattern[(y % p.ph) * p.pw + (x % p.pw)];
}

fn clipped(x: u32, y: u32) -> bool {
    let c = colour(x, y);
    return cfa[y * p.width + x] >= CLIP_AT * p.clip[c];
}

/// Mean of the two colours opposed to the one at (x, y), from its 3×3
/// neighbourhood, averaged in cube-root space as darktable does.
fn opposed(x: u32, y: u32) -> f32 {
    var sum = vec3<f32>(0.0);
    var cnt = vec3<f32>(0.0);
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let xx = u32(i32(x) + dx);
            let yy = u32(i32(y) + dy);
            let c = colour(xx, yy);
            sum[c] += max(cfa[yy * p.width + xx], 0.0);
            cnt[c] += 1.0;
        }
    }
    let m = pow(sum / max(cnt, vec3<f32>(1.0)), vec3<f32>(1.0 / 3.0));
    let c = colour(x, y);
    var r = 0.0;
    if c == 0u { r = 0.5 * (m.y + m.z); } else if c == 1u { r = 0.5 * (m.x + m.z); } else { r = 0.5 * (m.x + m.y); }
    return r * r * r;
}

fn interior(x: u32, y: u32) -> bool {
    return x >= 2u && y >= 2u && x + 2u < p.width && y + 2u < p.height;
}

@compute @workgroup_size(256)
fn white_balance(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
                 @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.width * p.height { return; }
    cfa[i] = cfa[i] * p.clip[colour(i % p.width, i / p.width)];
}

var<workgroup> acc: array<vec4<f32>, 256>; // sums (rgb), w unused
var<workgroup> cnt: array<vec4<f32>, 256>; // counts (rgb)

/// Chrominance offset (value − opposed mean) on the unclipped border of
/// clipped areas, summed per workgroup.
@compute @workgroup_size(256)
fn hl_partials(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
               @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    var s = vec4<f32>(0.0);
    var k = vec4<f32>(0.0);
    if i < p.width * p.height {
        let x = i % p.width;
        let y = i / p.width;
        if interior(x, y) && !clipped(x, y) {
            var near = false;
            for (var dy = -1; dy <= 1; dy++) {
                for (var dx = -1; dx <= 1; dx++) {
                    near = near || clipped(u32(i32(x) + dx), u32(i32(y) + dy));
                }
            }
            if near {
                let c = colour(x, y);
                s[c] = cfa[i] - opposed(x, y);
                k[c] = 1.0;
            }
        }
    }
    acc[lid] = s;
    cnt[lid] = k;
    workgroupBarrier();
    for (var step = WG / 2u; step > 0u; step = step / 2u) {
        if lid < step {
            acc[lid] += acc[lid + step];
            cnt[lid] += cnt[lid + step];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        let g = wg.y * n.x + wg.x;
        for (var c = 0u; c < 3u; c++) {
            partials[g * 6u + c] = acc[0][c];
            partials[g * 6u + 3u + c] = cnt[0][c];
        }
    }
}

/// One workgroup: sums the partials into the mean offset per colour.
@compute @workgroup_size(256)
fn hl_reduce(@builtin(local_invocation_index) lid: u32) {
    var s = vec4<f32>(0.0);
    var k = vec4<f32>(0.0);
    for (var g = lid; g < p.groups; g += WG) {
        for (var c = 0u; c < 3u; c++) {
            s[c] += partials[g * 6u + c];
            k[c] += partials[g * 6u + 3u + c];
        }
    }
    acc[lid] = s;
    cnt[lid] = k;
    workgroupBarrier();
    for (var step = WG / 2u; step > 0u; step = step / 2u) {
        if lid < step {
            acc[lid] += acc[lid + step];
            cnt[lid] += cnt[lid + step];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        for (var c = 0u; c < 3u; c++) {
            chroma[c] = select(0.0, acc[0][c] / cnt[0][c], cnt[0][c] > 0.0);
        }
    }
}

/// Clipped photosites rebuilt from their opposed colours plus the offset;
/// never lowered, and unclipped ones copied as they are.
@compute @workgroup_size(256)
fn hl_apply(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
            @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.width * p.height { return; }
    let x = i % p.width;
    let y = i / p.width;
    var v = cfa[i];
    if interior(x, y) && clipped(x, y) {
        v = max(v, opposed(x, y) + chroma[colour(x, y)]);
    }
    out[i] = v;
}

// ------------------------------------------------------------------ RCD
// Ratio Corrected Demosaicing v2.3 (Luis Sanz Rodríguez), after
// RawTherapee's rcd_demosaic.cc, one pass per step. `out` holds the
// reconstructed CFA; R, G and B planes are filled in place.

@group(0) @binding(5) var<storage, read_write> red: array<f32>;
@group(0) @binding(6) var<storage, read_write> green: array<f32>;
@group(0) @binding(7) var<storage, read_write> blue: array<f32>;
@group(0) @binding(8) var<storage, read_write> dir: array<f32>;
@group(0) @binding(9) var<storage, read_write> lpf: array<f32>;
@group(0) @binding(10) var<storage, read_write> level: array<vec2<u32>>;
@group(0) @binding(11) var<storage, read_write> next: array<vec2<u32>>;

const EPS: f32 = 1e-5;
const EPSSQ: f32 = 1e-10;

fn at(x: i32, y: i32) -> f32 {
    return out[u32(y) * p.width + u32(x)];
}

fn plane(c: u32, i: u32) -> f32 {
    if c == 0u { return red[i]; }
    if c == 1u { return green[i]; }
    return blue[i];
}

fn set_plane(c: u32, i: u32, v: f32) {
    if c == 0u { red[i] = v; } else if c == 1u { green[i] = v; } else { blue[i] = v; }
}

fn inside(x: u32, y: u32, margin: u32) -> bool {
    return x >= margin && y >= margin && x + margin < p.width && y + margin < p.height;
}

/// Mean of the photosites of colour `c` in the 3×3 around (x, y), clamped at the edges.
fn bilinear(x: u32, y: u32, c: u32) -> f32 {
    var s = 0.0;
    var k = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let xx = u32(clamp(i32(x) + dx, 0, i32(p.width) - 1));
            let yy = u32(clamp(i32(y) + dy, 0, i32(p.height) - 1));
            if colour(xx, yy) == c {
                s += out[yy * p.width + xx];
                k += 1.0;
            }
        }
    }
    return s / max(k, 1.0);
}

/// Step 0: every channel bilinear (kept on the border), the photosite's own
/// colour exact; and the low-pass filter of step 2.1.
@compute @workgroup_size(256)
fn rcd_init(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
            @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.width * p.height { return; }
    let x = i % p.width;
    let y = i / p.width;
    let own = colour(x, y);
    for (var c = 0u; c < 3u; c++) {
        set_plane(c, i, select(bilinear(x, y, c), out[i], c == own));
    }
    if inside(x, y, 1u) {
        let xi = i32(x);
        let yi = i32(y);
        lpf[i] = at(xi, yi) + 0.5 * (at(xi, yi - 1) + at(xi, yi + 1) + at(xi - 1, yi) + at(xi + 1, yi))
            + 0.25 * (at(xi - 1, yi - 1) + at(xi + 1, yi - 1) + at(xi - 1, yi + 1) + at(xi + 1, yi + 1));
    }
}

fn hpf_v(x: i32, y: i32) -> f32 {
    let v = (at(x, y - 3) - at(x, y - 1) - at(x, y + 1) + at(x, y + 3)) - 3.0 * (at(x, y - 2) + at(x, y + 2)) + 6.0 * at(x, y);
    return v * v;
}

fn hpf_h(x: i32, y: i32) -> f32 {
    let v = (at(x - 3, y) - at(x - 1, y) - at(x + 1, y) + at(x + 3, y)) - 3.0 * (at(x - 2, y) + at(x + 2, y)) + 6.0 * at(x, y);
    return v * v;
}

/// Step 1: vertical/horizontal discrimination.
@compute @workgroup_size(256)
fn rcd_vh(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
          @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.width * p.height { return; }
    let x = i % p.width;
    let y = i / p.width;
    if !inside(x, y, 4u) { dir[i] = 0.5; return; }
    let xi = i32(x);
    let yi = i32(y);
    let v = max(EPSSQ, hpf_v(xi, yi - 1) + hpf_v(xi, yi) + hpf_v(xi, yi + 1));
    let h = max(EPSSQ, hpf_h(xi - 1, yi) + hpf_h(xi, yi) + hpf_h(xi + 1, yi));
    dir[i] = v / (v + h);
}

fn lp(x: i32, y: i32) -> f32 {
    return lpf[u32(y) * p.width + u32(x)];
}

fn dir_at(x: i32, y: i32) -> f32 {
    return dir[u32(y) * p.width + u32(x)];
}

/// The central discrimination, or its diagonal neighbours' mean when that is more decided.
fn refined(x: i32, y: i32) -> f32 {
    let c = dir_at(x, y);
    let nb = 0.25 * (dir_at(x - 1, y - 1) + dir_at(x + 1, y - 1) + dir_at(x - 1, y + 1) + dir_at(x + 1, y + 1));
    return select(c, nb, abs(0.5 - c) < abs(0.5 - nb));
}

/// Step 3: green at red and blue photosites.
@compute @workgroup_size(256)
fn rcd_green(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
             @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.width * p.height { return; }
    let x = i % p.width;
    let y = i / p.width;
    if !inside(x, y, 4u) || colour(x, y) == 1u { return; }
    let xi = i32(x);
    let yi = i32(y);
    let c0 = at(xi, yi);
    let n_grad = EPS + abs(at(xi, yi - 1) - at(xi, yi + 1)) + abs(c0 - at(xi, yi - 2)) + abs(at(xi, yi - 1) - at(xi, yi - 3)) + abs(at(xi, yi - 2) - at(xi, yi - 4));
    let s_grad = EPS + abs(at(xi, yi - 1) - at(xi, yi + 1)) + abs(c0 - at(xi, yi + 2)) + abs(at(xi, yi + 1) - at(xi, yi + 3)) + abs(at(xi, yi + 2) - at(xi, yi + 4));
    let w_grad = EPS + abs(at(xi - 1, yi) - at(xi + 1, yi)) + abs(c0 - at(xi - 2, yi)) + abs(at(xi - 1, yi) - at(xi - 3, yi)) + abs(at(xi - 2, yi) - at(xi - 4, yi));
    let e_grad = EPS + abs(at(xi - 1, yi) - at(xi + 1, yi)) + abs(c0 - at(xi + 2, yi)) + abs(at(xi + 1, yi) - at(xi + 3, yi)) + abs(at(xi + 2, yi) - at(xi + 4, yi));
    let l0 = lp(xi, yi);
    let n_est = at(xi, yi - 1) * (1.0 + (l0 - lp(xi, yi - 2)) / (EPS + l0 + lp(xi, yi - 2)));
    let s_est = at(xi, yi + 1) * (1.0 + (l0 - lp(xi, yi + 2)) / (EPS + l0 + lp(xi, yi + 2)));
    let w_est = at(xi - 1, yi) * (1.0 + (l0 - lp(xi - 2, yi)) / (EPS + l0 + lp(xi - 2, yi)));
    let e_est = at(xi + 1, yi) * (1.0 + (l0 - lp(xi + 2, yi)) / (EPS + l0 + lp(xi + 2, yi)));
    let v_est = (s_grad * n_est + n_grad * s_est) / (n_grad + s_grad);
    let h_est = (w_grad * e_est + e_grad * w_est) / (e_grad + w_grad);
    let d = refined(xi, yi);
    green[i] = d * h_est + (1.0 - d) * v_est;
}

fn hpf_p(x: i32, y: i32) -> f32 {
    let v = (at(x - 3, y - 3) - at(x - 1, y - 1) - at(x + 1, y + 1) + at(x + 3, y + 3)) - 3.0 * (at(x - 2, y - 2) + at(x + 2, y + 2)) + 6.0 * at(x, y);
    return v * v;
}

fn hpf_q(x: i32, y: i32) -> f32 {
    let v = (at(x + 3, y - 3) - at(x + 1, y - 1) - at(x - 1, y + 1) + at(x - 3, y + 3)) - 3.0 * (at(x + 2, y - 2) + at(x - 2, y + 2)) + 6.0 * at(x, y);
    return v * v;
}

/// Step 4.1: P/Q diagonal discrimination (into `lpf`, no longer needed).
@compute @workgroup_size(256)
fn rcd_pq(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
          @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.width * p.height { return; }
    let x = i % p.width;
    let y = i / p.width;
    if !inside(x, y, 4u) { lpf[i] = 0.5; return; }
    let xi = i32(x);
    let yi = i32(y);
    let ps = max(EPSSQ, hpf_p(xi - 1, yi - 1) + hpf_p(xi, yi) + hpf_p(xi + 1, yi + 1));
    let qs = max(EPSSQ, hpf_q(xi + 1, yi - 1) + hpf_q(xi, yi) + hpf_q(xi - 1, yi + 1));
    lpf[i] = ps / (ps + qs);
}

fn pq_refined(x: i32, y: i32) -> f32 {
    let c = lp(x, y);
    let nb = 0.25 * (lp(x - 1, y - 1) + lp(x + 1, y - 1) + lp(x - 1, y + 1) + lp(x + 1, y + 1));
    return select(c, nb, abs(0.5 - c) < abs(0.5 - nb));
}

fn px(c: u32, x: i32, y: i32) -> f32 {
    return plane(c, u32(y) * p.width + u32(x));
}

/// Step 4.2: red at blue photosites and blue at red ones.
@compute @workgroup_size(256)
fn rcd_rb(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
          @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.width * p.height { return; }
    let x = i % p.width;
    let y = i / p.width;
    let own = colour(x, y);
    if !inside(x, y, 4u) || own == 1u { return; }
    let c = 2u - own;
    let xi = i32(x);
    let yi = i32(y);
    let g0 = px(1u, xi, yi);
    let nw = EPS + abs(px(c, xi - 1, yi - 1) - px(c, xi + 1, yi + 1)) + abs(px(c, xi - 1, yi - 1) - px(c, xi - 3, yi - 3)) + abs(g0 - px(1u, xi - 2, yi - 2));
    let ne = EPS + abs(px(c, xi + 1, yi - 1) - px(c, xi - 1, yi + 1)) + abs(px(c, xi + 1, yi - 1) - px(c, xi + 3, yi - 3)) + abs(g0 - px(1u, xi + 2, yi - 2));
    let sw = EPS + abs(px(c, xi + 1, yi - 1) - px(c, xi - 1, yi + 1)) + abs(px(c, xi - 1, yi + 1) - px(c, xi - 3, yi + 3)) + abs(g0 - px(1u, xi - 2, yi + 2));
    let se = EPS + abs(px(c, xi - 1, yi - 1) - px(c, xi + 1, yi + 1)) + abs(px(c, xi + 1, yi + 1) - px(c, xi + 3, yi + 3)) + abs(g0 - px(1u, xi + 2, yi + 2));
    let nw_est = px(c, xi - 1, yi - 1) - px(1u, xi - 1, yi - 1);
    let ne_est = px(c, xi + 1, yi - 1) - px(1u, xi + 1, yi - 1);
    let sw_est = px(c, xi - 1, yi + 1) - px(1u, xi - 1, yi + 1);
    let se_est = px(c, xi + 1, yi + 1) - px(1u, xi + 1, yi + 1);
    let p_est = (nw * se_est + se * nw_est) / (nw + se);
    let q_est = (ne * sw_est + sw * ne_est) / (ne + sw);
    let d = pq_refined(xi, yi);
    set_plane(c, i, g0 + d * q_est + (1.0 - d) * p_est);
}

/// Step 4.3: red and blue at green photosites.
@compute @workgroup_size(256)
fn rcd_rb_green(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
                @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.width * p.height { return; }
    let x = i % p.width;
    let y = i / p.width;
    if !inside(x, y, 4u) || colour(x, y) != 1u { return; }
    let xi = i32(x);
    let yi = i32(y);
    let d = refined(xi, yi);
    let g0 = px(1u, xi, yi);
    let n1 = px(1u, xi, yi - 1);
    let s1 = px(1u, xi, yi + 1);
    let w1 = px(1u, xi - 1, yi);
    let e1 = px(1u, xi + 1, yi);
    for (var k = 0u; k < 2u; k++) {
        let c = k * 2u;
        let sn = abs(px(c, xi, yi - 1) - px(c, xi, yi + 1));
        let ew = abs(px(c, xi - 1, yi) - px(c, xi + 1, yi));
        let n_grad = EPS + abs(g0 - px(1u, xi, yi - 2)) + sn + abs(px(c, xi, yi - 1) - px(c, xi, yi - 3));
        let s_grad = EPS + abs(g0 - px(1u, xi, yi + 2)) + sn + abs(px(c, xi, yi + 1) - px(c, xi, yi + 3));
        let w_grad = EPS + abs(g0 - px(1u, xi - 2, yi)) + ew + abs(px(c, xi - 1, yi) - px(c, xi - 3, yi));
        let e_grad = EPS + abs(g0 - px(1u, xi + 2, yi)) + ew + abs(px(c, xi + 1, yi) - px(c, xi + 3, yi));
        let n_est = px(c, xi, yi - 1) - n1;
        let s_est = px(c, xi, yi + 1) - s1;
        let w_est = px(c, xi - 1, yi) - w1;
        let e_est = px(c, xi + 1, yi) - e1;
        let v_est = (n_grad * s_est + s_grad * n_est) / (n_grad + s_grad);
        let h_est = (e_grad * w_est + w_grad * e_est) / (e_grad + w_grad);
        set_plane(c, i, g0 + d * h_est + (1.0 - d) * v_est);
    }
}

fn pack(c: vec3<f32>) -> vec2<u32> {
    let v = max(c, vec3<f32>(0.0));
    return vec2<u32>(pack2x16float(v.xy), pack2x16float(vec2<f32>(v.z, 0.0)));
}

fn unpack(v: vec2<u32>) -> vec3<f32> {
    return vec3<f32>(unpack2x16float(v.x), unpack2x16float(v.y).x);
}

/// The visible area of the RGB planes into mip level 0 (f16).
@compute @workgroup_size(256)
fn rcd_pack(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
            @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.crop.z * p.crop.w { return; }
    let s = (p.crop.y + i / p.crop.z) * p.width + p.crop.x + i % p.crop.z;
    level[i] = pack(vec3<f32>(red[s], green[s], blue[s]));
}

/// Interleaved camera RGB (rawler-demosaiced) into mip level 0.
@compute @workgroup_size(256)
fn rgb_pack(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
            @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.width * p.height { return; }
    level[i] = pack(vec3<f32>(cfa[i * 3u], cfa[i * 3u + 1u], cfa[i * 3u + 2u]));
}

/// The next mip level: 2×2 box average (edge pixels repeat on odd sizes).
@compute @workgroup_size(256)
fn mip(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
       @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= p.size.z * p.size.w { return; }
    let x = (i % p.size.z) * 2u;
    let y = (i / p.size.z) * 2u;
    let x1 = min(x + 1u, p.size.x - 1u);
    let y1 = min(y + 1u, p.size.y - 1u);
    let s = unpack(level[y * p.size.x + x]) + unpack(level[y * p.size.x + x1])
        + unpack(level[y1 * p.size.x + x]) + unpack(level[y1 * p.size.x + x1]);
    next[i] = pack(0.25 * s);
}

// ------------------------------------------------------------------ AI denoise
// One tile of a RawNIND UtNet2 net (ai/tile.rs). Bayer (`s` = 2): `ai_pack`
// cuts it from the reconstructed mosaic in `out`, un-balanced and
// RGGB-packed; linear (`s` = 1): from the un-balanced Rec.2020 pixels in
// `out` (RGB interleaved). Mirror padding at the edges. `ai_gain` matches
// the net's mean to its input's; `ai_unpack` writes the tile's core into
// mip level 0 as balanced camera RGB.

struct AiParams {
    // First R photosite of the RGGB-aligned area (Bayer), and the size in tile pixels.
    ox: u32,
    oy: u32,
    pw: u32,
    ph: u32,
    // Position of the tile in tile pixels (may be negative), and its size.
    tx: i32,
    ty: i32,
    tw: u32,
    th: u32,
    // Full-resolution pixels per tile pixel (2 Bayer, 1 linear).
    s: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    // The tile's core in tile pixels: x0, y0, x1, y1 (exclusive).
    core: vec4<u32>,
    // What `ai_unpack` writes: the core in visible-area pixels, edges included.
    rect: vec4<u32>,
    // The net's output → balanced camera RGB (rows).
    to_cam: mat3x3<f32>,
}

@group(0) @binding(12) var<storage, read> ai: AiParams;
@group(0) @binding(13) var<storage, read_write> tensor: array<f32>;
@group(0) @binding(14) var<storage, read_write> net: array<f32>;
@group(0) @binding(15) var<storage, read_write> gain: array<f32>;

/// Mirror `v` into 0..n (no edge repeat), clamped for tiles larger than the photo.
fn mirror(v: i32, n: u32) -> u32 {
    let m = i32(n) - 1;
    let r = abs(v);
    return u32(clamp(select(r, 2 * m - r, r > m), 0, m));
}

/// Input channels: R, G (row 0), G (row 1), B for Bayer; R, G, B linear.
fn ai_channels() -> u32 {
    return select(3u, 4u, ai.s == 2u);
}

@compute @workgroup_size(256)
fn ai_pack(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
           @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    let tt = ai.tw * ai.th;
    if i >= ai_channels() * tt { return; }
    let c = i / tt;
    let px = mirror(ai.tx + i32(i % ai.tw), ai.pw);
    let py = mirror(ai.ty + i32((i % tt) / ai.tw), ai.ph);
    if ai.s == 1u {
        tensor[i] = out[(py * ai.pw + px) * 3u + c];
        return;
    }
    let x = ai.ox + 2u * px + select(0u, 1u, c == 1u || c == 3u);
    let y = ai.oy + 2u * py + select(0u, 1u, c >= 2u);
    tensor[i] = out[y * p.width + x] / p.clip[colour(x, y)];
}

var<workgroup> sums: array<vec3<f32>, 256>;

/// gain[0] = mean(input) / mean(output), or 1 when the output's mean is ~0.
/// gain[1] = 1 if the net ran: not when nothing but zeros came of an input that is not.
@compute @workgroup_size(256)
fn ai_gain(@builtin(local_invocation_index) lid: u32) {
    let tt = ai.tw * ai.th;
    let nin = ai_channels() * tt;
    let nout = 3u * tt * ai.s * ai.s;
    // Sums of the input, of the output and of its magnitudes.
    var s = vec3<f32>(0.0);
    // Bayer: each G plane at half weight, so both means are over R, G and B once.
    for (var i = lid; i < nin; i += 256u) {
        s.x += tensor[i] * select(1.0, 0.5, nin == 4u * tt && (i / tt == 1u || i / tt == 2u));
    }
    for (var i = lid; i < nout; i += 256u) { s += vec3<f32>(0.0, net[i], abs(net[i])); }
    sums[lid] = s;
    workgroupBarrier();
    for (var k = 128u; k > 0u; k >>= 1u) {
        if lid < k { sums[lid] += sums[lid + k]; }
        workgroupBarrier();
    }
    if lid == 0u {
        let m = sums[0].xy / vec2<f32>(f32(3u * tt), f32(nout));
        gain[0] = select(1.0, m.x / m.y, abs(m.y) > 1e-6 * abs(m.x));
        gain[1] = select(1.0, 0.0, sums[0].z == 0.0 && m.x != 0.0);
    }
}

@compute @workgroup_size(256)
fn ai_unpack(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
             @builtin(local_invocation_index) lid: u32) {
    let k = index(wg, n, lid);
    let rw = ai.rect.z - ai.rect.x;
    if k >= rw * (ai.rect.w - ai.rect.y) { return; }
    let vx = ai.rect.x + k % rw;
    let vy = ai.rect.y + k / rw;
    let i = vy * p.crop.z + vx;
    // Full-resolution position in the aligned area (Bayer: the odd edge row/column repeats).
    let qx = u32(clamp(i32(p.crop.x + vx) - i32(ai.ox), 0, i32(ai.s * ai.pw) - 1));
    let qy = u32(clamp(i32(p.crop.y + vy) - i32(ai.oy), 0, i32(ai.s * ai.ph) - 1));
    let tx = qx / ai.s;
    let ty = qy / ai.s;
    if tx < ai.core.x || tx >= ai.core.z || ty < ai.core.y || ty >= ai.core.w { return; }
    let e = ai.s * ai.tw;
    let plane = e * ai.s * ai.th;
    let s = i32(ai.s);
    let j = u32(i32(qy) - s * ai.ty) * e + u32(i32(qx) - s * ai.tx);
    let rgb = (vec3<f32>(net[j], net[plane + j], net[2u * plane + j]) * gain[0]) * ai.to_cam;
    // f16 tops out at 65504; min/max also drop a NaN.
    level[i] = pack(min(rgb, vec3<f32>(65504.0)));
}

// ------------------------------------------------------------------ develop
// A region of the camera-RGB mip chain → the profile's signal at output size,
// in two passes around the detail stages (detail.rs): `develop_linear`
// (orientation, bilinear sampling, WB gains, camera matrix to linear
// Rec.2020, exposure) into `lin`, then `develop_encode` (gamut, encode).
// Together they mirror `develop::develop_pixel`.

struct DevelopParams {
    out_w: u32,
    out_h: u32,
    // Sampled level and full-resolution (level 0) sizes, unoriented.
    lw: u32,
    lh: u32,
    fw: u32,
    fh: u32,
    orientation: u32,
    // 1: log profile (matrix then OETF table); 0: Standard (view transform).
    log: u32,
    // Region of the oriented full-resolution image (`view::Region`): centre,
    // source pixels per output pixel (x, y); then sine and cosine of its angle.
    region: vec4<f32>,
    rotation: vec4<f32>,
    gains: vec4<f32>,
    cam: mat3x3<f32>,
    to_out: mat3x3<f32>,
    k: f32,
    // Lens vignetting compensation, −1…1.
    lens: f32,
    // `lin` holds the output plus `margin` pixels all round (the detail
    // tools' reach), rows of `lin_w`.
    margin: u32,
    lin_w: u32,
    // Weight of the AI-denoised chain (in `next`) over the classic one.
    ai: f32,
    // How much of what each deblurring network added (`still`, `focused`) over that, and which saw `next` (bits).
    motion: f32,
    focus: f32,
    denoised: u32,
    // Lens correction (lens.rs `Correction`, as raw.rs packs it).
    lens_a: vec4<f32>,
    lens_b: vec4<f32>,
    lens_dist: vec4<f32>,
    lens_tca0: vec4<f32>,
    lens_tca1: vec4<f32>,
    lens_vig: vec4<f32>,
}

@group(0) @binding(12) var<storage, read> d: DevelopParams;
@group(0) @binding(13) var<storage, read_write> photo: array<vec4<f32>>;
@group(0) @binding(14) var<storage, read> oetf: array<f32>;
@group(0) @binding(15) var<storage, read_write> lin: array<vec4<f32>>;
// The chain as each network that deblurs restores it.
@group(0) @binding(16) var<storage, read_write> still: array<vec2<u32>>;
@group(0) @binding(17) var<storage, read_write> focused: array<vec2<u32>>;

/// Exposed scene value mapped to display white, and the view exposure (photo.rs).
const VIEW_EXPOSURE: f32 = 1.25;
const VIEW_WHITE: f32 = 6.0;
const OETF_LINEAR: u32 = 256u;
const OETF_N: u32 = 4096u;

/// What the deblurring network of `bit` saw at `i`.
fn seen(i: u32, bit: u32) -> vec3<f32> {
    if (d.denoised & bit) != 0u { return unpack(next[i]); }
    return unpack(level[i]);
}

fn texel(x: i32, y: i32) -> vec3<f32> {
    let xx = u32(clamp(x, 0, i32(d.lw) - 1));
    let yy = u32(clamp(y, 0, i32(d.lh) - 1));
    let i = yy * d.lw + xx;
    var c = unpack(level[i]);
    if d.ai > 0.0 { c = mix(c, unpack(next[i]), d.ai); }
    if d.motion > 0.0 { c += d.motion * (unpack(still[i]) - seen(i, 1u)); }
    if d.focus > 0.0 { c += d.focus * (unpack(focused[i]) - seen(i, 2u)); }
    return max(c, vec3<f32>(0.0));
}

/// Sensor (unoriented level-0) position of a point of the oriented image.
fn sensor(o: vec2<f32>) -> vec2<f32> {
    let w = f32(d.fw);
    let h = f32(d.fh);
    switch d.orientation {
        case 2u: { return vec2<f32>(w - o.x, o.y); }
        case 3u: { return vec2<f32>(w - o.x, h - o.y); }
        case 4u: { return vec2<f32>(o.x, h - o.y); }
        case 5u: { return vec2<f32>(o.y, o.x); }
        case 6u: { return vec2<f32>(o.y, h - o.x); }
        case 7u: { return vec2<f32>(w - o.y, h - o.x); }
        case 8u: { return vec2<f32>(w - o.y, o.x); }
        default: { return o; }
    }
}

/// Scene-linear code value through the profile's OETF table: linear steps
/// around zero, log2 steps above (see `raw::oetf_table`).
fn encode_log(v: f32) -> f32 {
    var t: f32;
    if v < 1.0 / 16.0 {
        t = clamp((v + 1.0 / 16.0) * 8.0, 0.0, 1.0) * f32(OETF_LINEAR - 1u);
    } else {
        t = f32(OETF_LINEAR) + clamp((log2(v) + 4.0) / 12.0, 0.0, 1.0) * f32(OETF_N - OETF_LINEAR - 1u);
    }
    let i = u32(floor(t));
    let j = min(i + 1u, OETF_N - 1u);
    return mix(oetf[i], oetf[j], t - f32(i));
}

fn srgb(v: f32) -> f32 {
    return select(1.055 * pow(v, 1.0 / 2.4) - 0.055, 12.92 * v, v <= 0.0031308);
}

fn view_transform(lin: vec3<f32>) -> vec3<f32> {
    let c = max(lin, vec3<f32>(0.0)) * VIEW_EXPOSURE;
    let m = max(c.x, max(c.y, c.z));
    var k = 0.0;
    if m > 0.0 { k = (1.0 + m / (VIEW_WHITE * VIEW_WHITE)) / (1.0 + m); }
    let v = min(c * k, vec3<f32>(1.0));
    return vec3<f32>(srgb(v.x), srgb(v.y), srgb(v.z));
}

fn gamut_compress(c: vec3<f32>) -> vec3<f32> {
    let lo = min(c.x, min(c.y, c.z));
    if lo >= 0.0 { return c; }
    let y = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    if y <= 0.0 { return vec3<f32>(0.0); }
    let t = y / (y - lo);
    return max(vec3<f32>(y) + t * (c - vec3<f32>(y)), vec3<f32>(0.0));
}

/// Bilinear camera RGB at sensor pixel-centre position `q` (level 0 coordinates).
fn sample_sensor(q: vec2<f32>) -> vec3<f32> {
    let u = (q + 0.5) * vec2<f32>(f32(d.lw) / f32(d.fw), f32(d.lh) / f32(d.fh)) - 0.5;
    let b = floor(u);
    let f = u - b;
    let x = i32(b.x);
    let y = i32(b.y);
    return mix(mix(texel(x, y), texel(x + 1, y), f.x), mix(texel(x, y + 1), texel(x + 1, y + 1), f.x), f.y);
}

/// lens.rs `Correction::warp`: manual distortion, then the profile's.
fn lens_warp(q: vec2<f32>) -> vec2<f32> {
    let m = q * (1.0 + d.lens_b.x * dot(q, q));
    let ru2 = dot(m, m);
    let k = d.lens_dist.xyz;
    var f = 1.0;
    let model = u32(d.lens_b.y);
    if model == 1u {
        f = 1.0 - k.x + k.x * ru2;
    } else if model == 2u {
        f = 1.0 + k.x * ru2 + k.y * ru2 * ru2;
    } else if model == 3u {
        let r = sqrt(ru2);
        f = k.x * ru2 * r + k.y * ru2 + k.z * r + 1.0 - k.x - k.y - k.z;
    }
    return m * f;
}

/// lens.rs `Correction::source`: the sensor pixel channel `ch` samples for corrected pixel `p`.
fn lens_source(p: vec2<f32>, ch: u32) -> vec2<f32> {
    let c = d.lens_a.yz;
    var q = lens_warp((p * d.lens_a.x - c) / d.lens_a.w);
    if ch != 1u {
        let b = select(0u, 1u, ch == 2u);
        let model = u32(d.lens_b.z);
        var f = 1.0;
        if model == 1u {
            f = d.lens_tca0[b];
        } else if model == 2u {
            let r2 = dot(q, q);
            f = d.lens_tca1[b] * r2 + d.lens_tca0[2u + b] * sqrt(r2) + d.lens_tca0[b];
        }
        q *= f * d.lens_tca1[2u + b];
    }
    return (q + c) / d.lens_a.x;
}

/// lens.rs `Correction::gain`: the profile's de-vignetting times the manual gain.
fn lens_gain(s: vec2<f32>) -> f32 {
    let v = (s * d.lens_a.x - d.lens_a.yz) * d.lens_b.w;
    let r2 = dot(v, v);
    let k = d.lens_vig.xyz;
    let profile = 1.0 / (1.0 + k.x * r2 + k.y * r2 * r2 + k.z * r2 * r2 * r2);
    // 1 + a·r²(1 + r²), r = 1 at the sensor's corners; negative amounts divide by the mirrored gain.
    let half = 0.5 * vec2<f32>(f32(d.fw), f32(d.fh));
    let m = dot(s + 0.5 - half, s + 0.5 - half) / dot(half, half) * d.lens_dist.w;
    let a = abs(d.lens) * m * (1.0 + m);
    return profile * select(1.0 / (1.0 + a), 1.0 + a, d.lens >= 0.0);
}

@compute @workgroup_size(256)
fn develop_linear(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
                  @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= d.lin_w * (d.out_h + 2u * d.margin) { return; }
    let o = vec2<f32>(f32(i % d.lin_w), f32(i / d.lin_w)) - f32(d.margin);
    let dd = (o + 0.5 - 0.5 * vec2<f32>(f32(d.out_w), f32(d.out_h))) * d.region.zw;
    let r = vec2<f32>(d.rotation.y * dd.x - d.rotation.x * dd.y, d.rotation.x * dd.x + d.rotation.y * dd.y);
    // lensfun works at pixel centres: sensor pixel i spans [i, i + 1) here.
    let p = sensor(d.region.xy + r) - 0.5;
    let g = lens_source(p, 1u);
    var cam = sample_sensor(g);
    // Lateral CA: red and blue from their own corrected positions.
    if d.lens_b.z != 0.0 || any(d.lens_tca1.zw != vec2<f32>(1.0)) {
        cam.x = sample_sensor(lens_source(p, 0u)).x;
        cam.z = sample_sensor(lens_source(p, 2u)).z;
    }
    lin[i] = vec4<f32>((cam * d.gains.xyz) * d.cam * (d.k * lens_gain(g)), 1.0);
}

@compute @workgroup_size(256)
fn develop_encode(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) n: vec3<u32>,
                  @builtin(local_invocation_index) lid: u32) {
    let i = index(wg, n, lid);
    if i >= d.out_w * d.out_h { return; }
    let wide = lin[(i / d.out_w + d.margin) * d.lin_w + i % d.out_w + d.margin].xyz;
    var out: vec3<f32>;
    var scene = 1.0;
    if d.log == 1u {
        let c = wide * d.to_out;
        out = vec3<f32>(encode_log(c.x), encode_log(c.y), encode_log(c.z));
    } else {
        let c = gamut_compress(wide * d.to_out);
        out = view_transform(c);
        // The exposed scene's max channel: what the HDR rendition starts from (grade.wgsl).
        let e = max(c, vec3<f32>(0.0)) * VIEW_EXPOSURE;
        scene = max(e.x, max(e.y, e.z));
    }
    photo[i] = vec4<f32>(out, scene);
}
