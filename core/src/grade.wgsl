// RawVibes grade pipeline. Input and output are display-encoded
// (sRGB / Rec.709) in 0..1 — the signal a camera "Standard" profile carries,
// so baking the grade on a lattice gives an exact .cube for that profile.

struct Params {
    temperature: f32, tint: f32, exposure: f32, contrast: f32,
    highlights: f32, shadows: f32, whites: f32, blacks: f32,
    saturation: f32, vibrance: f32, sat_shadows: f32, sat_highlights: f32,
    lift: array<f32, 4>, gamma: array<f32, 4>, gain: array<f32, 4>, offset: array<f32, 4>,
    hue_shift: array<f32, 8>, hue_sat: array<f32, 8>, hue_lum: array<f32, 8>,
    mixer: array<f32, 9>, mixer_mono: f32, mono_mix: array<f32, 3>, mixer_free: f32,
    film_sat: f32, film_density: f32,
    match_amount: f32, match_ab: array<f32, 6>, soft_light: f32, hue: f32,
    vignette: f32, vignette_mid: f32, vignette_round: f32, vignette_feather: f32,
    grain: f32, grain_size: f32, grain_roughness: f32, grain_color: f32, grain_shadows: f32, grain_highlights: f32,
    skin: f32, skin_even: f32, skin_hue: f32, skin_range: f32,
    input: u32, gamut: array<f32, 9>, split: f32, width: u32, height: u32, lut_size: u32, overlay: u32,
    vignette_view: array<f32, 4>, vignette_aspect: f32,
    hdr_stops: f32, scene: u32,
    image_map: array<f32, 6>, mask_show: u32, mask_tint: array<f32, 3>,
}

@group(0) @binding(0) var<storage, read> p: Params;
@group(0) @binding(1) var<storage, read> curves: array<f32>;
@group(0) @binding(2) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> dst_px: array<u32>;
@group(0) @binding(4) var<storage, read_write> dst_lut: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> ext_lut: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> dst_hdr: array<u32>;
// The film grain's tile (grain.rs): a layer a tone.
@group(0) @binding(10) var grain_film: texture_2d_array<f32>;
@group(0) @binding(11) var repeating: sampler;
// Compiled twice (gpu.rs): as is for photos with masks; without the parts between `//{` and `//}`, and
// with `p` for `q`, for all others and the LUTs.
//{
// The photo's masks, packed by masks.rs (`pack`), their brush rasters, a byte a pixel, and the photo
// developed with the detail of each mask that has some.
@group(0) @binding(7) var<storage, read> masks: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read> brushes: array<u32>;
@group(0) @binding(9) var<storage, read> alts: array<vec4<f32>>;

// masks.rs
const MAX_MASKS: u32 = 32u;
const HEAD: u32 = 25u;
// The controls at the pixel being graded: the grade's own plus what its masks add.
var<private> q: Params;
// How much of each mask applies there.
var<private> weight: array<f32, MAX_MASKS>;
// How much the mask to show (`mask_show`) covers it.
var<private> shown_mask: f32;
// The source there, with the masks' detail.
var<private> detailed: vec4<f32>;
//}

const CURVE_RES: u32 = 1024u;
// Curve channels (grade.rs): 0 master, 1-3 R G B, then these.
const HUE_HUE: u32 = 4u;
const HUE_SAT: u32 = 5u;
const LUM_SAT: u32 = 6u;
const MATCH_L: u32 = 7u;
const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);
const MID_GREY: f32 = 0.18;

// ---------------------------------------------------------------- transfer

fn srgb_to_lin(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

fn lin_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3(0.0031308));
}

// ---------------------------------------------------------- input profile
// Log input is scene-referred: decode the manufacturer curve (inverse of
// `Profile::encode` in profiles.rs), convert the camera gamut to Rec.709 and
// apply the same neutral view transform used for RAW (photo.rs), so the
// grade below always starts from a display-referred Rec.709 image.

const VIEW_EXPOSURE: f32 = 1.25;
const VIEW_WHITE: f32 = 6.0;

fn pow10(x: vec3<f32>) -> vec3<f32> { return exp2(x * 3.321928095); }

fn decode(id: u32, v: vec3<f32>) -> vec3<f32> {
    switch id {
        case 1u: { // Panasonic V-Log
            return select(pow10((v - 0.598206) / 0.241514) - 0.00873, (v - 0.125) / 5.6, v < vec3(0.181));
        }
        case 2u: { // Sony S-Log3
            let cv = v * 1023.0;
            return select((cv - 95.0) * 0.01125 / (171.2102946929 - 95.0), pow10((cv - 420.0) / 261.5) * 0.19 - 0.01, cv >= vec3(171.2102946929));
        }
        case 3u: { // Canon C-Log3 (legal-range IRE, reflection = 0.9 × linear)
            let c = (v * 1023.0 - 64.0) / 876.0;
            let lo = -(pow10((0.12783901 - c) / 0.36726845) - 1.0) / 14.98325;
            let mid = (c - 0.12512219) / 1.9754798;
            let hi = (pow10((c - 0.12240537) / 0.36726845) - 1.0) / 14.98325;
            return select(select(lo, mid, c >= vec3(0.097465473)), hi, c > vec3(0.15277891)) * 0.9;
        }
        case 4u: { // Fujifilm F-Log
            return select((v - 0.092864) / 8.735631, (pow10((v - 0.790453) / 0.344676) - 0.009468) / 0.555556, v >= vec3(0.100537775223865));
        }
        case 5u: { // Fujifilm F-Log2
            return select((v - 0.092864) / 8.799461, (pow10((v - 0.384316) / 0.245281) - 0.064829) / 5.555556, v >= vec3(0.100686685370811));
        }
        case 6u: { // Nikon N-Log
            let cv = v * 1023.0;
            let x = cv / 650.0;
            return select(x * x * x - 0.0075, exp((cv - 619.0) / 150.0), cv >= vec3(452.0));
        }
        case 7u: { // ARRI LogC3 EI 800
            return select((v - 0.092809) / 5.367655, (pow10((v - 0.385537) / 0.247190) - 0.052272) / 5.555556, v > vec3(0.149658));
        }
        case 8u: { // ARRI LogC4
            let a = (262144.0 - 16.0) / 117.45;
            let b = (1023.0 - 95.0) / 1023.0;
            let c = 95.0 / 1023.0;
            let s = (7.0 * 0.6931471806 * exp2(7.0 - 14.0 * c / b)) / (a * b);
            let t = (exp2(14.0 * (-c / b) + 6.0) - 64.0) / a;
            return select(v * s + t, (exp2(14.0 * (v - c) / b + 6.0) - 64.0) / a, v >= vec3(0.0));
        }
        case 9u: { // Blackmagic Film Gen 5
            return select((v - 0.09246575342) / 8.283605932, exp((v - 0.5300133392) / 0.08692876065) - 0.005494072432, v >= vec3(8.283605932 * 0.005 + 0.09246575342));
        }
        case 10u: { // DJI D-Log
            return select((v - 0.0929) / 6.025, (pow10(3.89616 * v - 2.27752) - 0.0108) / 0.9892, v > vec3(0.14));
        }
        case 11u: { // RED Log3G10
            return select(v / 15.1927, (pow10(v / 0.224282) - 1.0) / 155.975327, v >= vec3(0.0)) - 0.01;
        }
        case 12u: { // Apple Log
            let r0 = -0.05641088;
            let pt = 47.28711236 * (0.01 - r0) * (0.01 - r0);
            let curve = select(vec3(r0), sqrt(max(v, vec3(0.0)) / 47.28711236) + r0, v >= vec3(0.0));
            return select(curve, exp2((v - 0.69336945) / 0.08550479) - 0.00964052, v >= vec3(pt));
        }
        default: { return v; }
    }
}

// Hue-preserving extended Reinhard shoulder, then sRGB. Mirrors photo::view_transform.
fn view_transform(lin: vec3<f32>) -> vec3<f32> {
    let c = max(lin, vec3(0.0)) * VIEW_EXPOSURE;
    let m = max(c.r, max(c.g, c.b));
    let k = select(0.0, (1.0 + m / (VIEW_WHITE * VIEW_WHITE)) / (1.0 + m), m > 0.0);
    return lin_to_srgb(min(c * k, vec3(1.0)));
}

// ------------------------------------------------------------ HDR rendition
// The view transform's extended Reinhard shoulder (Reinhard et al. 2002) with
// its output white raised to the peak P = 2^hdr_stops over SDR white, the scene
// white kept: hdr(m) = m (1 + m P / W²) / (1 + m / P). P = 1 is the SDR curve
// exactly; both reach their white at m = W. The gain hdr / sdr of the exposed
// scene's max channel m is one factor per pixel, so it keeps hue, and it is
// applied over the graded SDR (the grade and LUTs stay SDR): what the gain map holds.

fn shoulder(m: f32, peak: f32) -> f32 {
    return min(m * (1.0 + m * peak / (VIEW_WHITE * VIEW_WHITE)) / (1.0 + m / peak), peak);
}

fn hdr_gain(m: f32) -> f32 {
    let sdr = shoulder(m, 1.0);
    if p.hdr_stops <= 0.0 || sdr <= 0.0 { return 1.0; }
    return shoulder(m, exp2(p.hdr_stops)) / sdr;
}

// The exposed scene's max channel behind input `c`: decoded from a log
// signal, or `w` where the source carries it (`scene`, a developed RAW); else 0.
fn scene_max(c: vec3<f32>, w: f32) -> f32 {
    if p.input != 0u {
        let s = max(gamut_709() * decode(p.input, c), vec3(0.0)) * VIEW_EXPOSURE;
        return max(s.r, max(s.g, s.b));
    }
    return select(0.0, w, p.scene == 1u);
}

fn gamut_709() -> mat3x3<f32> {
    let g = p.gamut; // row-major
    return mat3x3<f32>(vec3(g[0], g[3], g[6]), vec3(g[1], g[4], g[7]), vec3(g[2], g[5], g[8]));
}

fn to_display(c: vec3<f32>) -> vec3<f32> {
    if p.input == 0u { return c; }
    return view_transform(gamut_709() * decode(p.input, c));
}

// ---------------------------------------------------------- white balance
// CAT16 (CIECAM16) von Kries adaptation from a CIE daylight-locus white to D65.

const RGB_TO_LMS = mat3x3<f32>(  // M16 · sRGB→XYZ(D65), column-major
    vec3(0.302745, 0.153783, 0.027977),
    vec3(0.602344, 0.777333, 0.147874),
    vec3(0.070447, 0.085366, 0.909137));
const XYZ_TO_LMS = mat3x3<f32>(  // M16, column-major
    vec3(0.401288, -0.250268, -0.002079),
    vec3(0.650173, 1.204414, 0.048952),
    vec3(-0.051461, 0.045854, 0.953127));

fn inverse3(m: mat3x3<f32>) -> mat3x3<f32> {
    let a = cross(m[1], m[2]);
    let b = cross(m[2], m[0]);
    let c = cross(m[0], m[1]);
    return transpose(mat3x3(a, b, c)) * (1.0 / dot(m[0], a));
}

fn daylight_lms(cct: f32, dy: f32) -> vec3<f32> {
    let t = cct;
    var x: f32;
    if t <= 7000.0 {
        x = -4.6070e9 / (t * t * t) + 2.9678e6 / (t * t) + 0.09911e3 / t + 0.244063;
    } else {
        x = -2.0064e9 / (t * t * t) + 1.9018e6 / (t * t) + 0.24748e3 / t + 0.237040;
    }
    let y = -3.0 * x * x + 2.87 * x - 0.275 + dy;
    return XYZ_TO_LMS * vec3(x / y, 1.0, (1.0 - x - y) / y);
}

fn white_balance(c: vec3<f32>) -> vec3<f32> {
    if q.temperature == 0.0 && q.tint == 0.0 { return c; }
    // ±90 mired around D65; positive = warmer picture (source assumed bluer).
    // Positive tint = magenta picture: the source is assumed greener (higher y).
    let src_cct = 1.0e6 / (1.0e6 / 6504.0 - q.temperature * 0.9);
    let gain = daylight_lms(6504.0, 0.0) / daylight_lms(src_cct, q.tint * 0.0003);
    return inverse3(RGB_TO_LMS) * (gain * (RGB_TO_LMS * c));
}

// ------------------------------------------------------------------- tone
// Scene-style luminance edits in log2 stops around mid grey; applied as a
// ratio so hue and saturation are preserved.

fn tone(c: vec3<f32>) -> vec3<f32> {
    let y = max(dot(c, LUMA), 1e-6);
    var s = log2(y / MID_GREY);
    s *= max(0.0, 1.0 + q.contrast * 0.01);
    s += q.highlights * 0.012 * smoothstep(-0.5, 2.5, s);
    s += q.shadows * 0.015 * (1.0 - smoothstep(-5.0, 0.5, s));
    return c * (MID_GREY * exp2(s) / y);
}

// ----------------------------------------------------------- channel mixer
// Scene-linear, so it behaves like a filter in front of the sensor. The
// matrix applies as set (100% = the channel itself). Preserving luminance
// adds back the luminance the mix took away: additive, so it can never
// divide by a small number, and continuous in every coefficient.

fn mixer(c: vec3<f32>) -> vec3<f32> {
    let m = q.mixer;
    let keep = p.mixer_free < 0.5;
    if p.mixer_mono > 0.5 {
        // Black & white: luminance weights plus a colour filter. Keeping
        // brightness means weights that sum to 1 (floored, so a filter that
        // cancels out dims instead of exploding).
        let w = LUMA + vec3(p.mono_mix[0], p.mono_mix[1], p.mono_mix[2]) * 0.01;
        let total = select(1.0, max(w.x + w.y + w.z, 0.25), keep);
        return vec3(max(dot(w, c) / total, 0.0));
    }
    let out = vec3(
        dot(vec3(1.0 + m[0] * 0.01, m[1] * 0.01, m[2] * 0.01), c),
        dot(vec3(m[3] * 0.01, 1.0 + m[4] * 0.01, m[5] * 0.01), c),
        dot(vec3(m[6] * 0.01, m[7] * 0.01, 1.0 + m[8] * 0.01), c));
    return select(out, out + vec3(dot(c - out, LUMA)), keep);
}

// ------------------------------------------------------------------ OKLab

fn cbrt(v: vec3<f32>) -> vec3<f32> { return sign(v) * pow(abs(v), vec3(1.0 / 3.0)); }

fn lin_to_oklab(c: vec3<f32>) -> vec3<f32> {
    let lms = cbrt(vec3(
        dot(c, vec3(0.4122214708, 0.5363325363, 0.0514459929)),
        dot(c, vec3(0.2119034982, 0.6806995451, 0.1073969566)),
        dot(c, vec3(0.0883024619, 0.2817188376, 0.6299787005))));
    return vec3(
        dot(lms, vec3(0.2104542553, 0.7936177850, -0.0040720468)),
        dot(lms, vec3(1.9779984951, -2.4285922050, 0.4505937099)),
        dot(lms, vec3(0.0259040371, 0.7827717662, -0.8086757660)));
}

fn oklab_to_lin(c: vec3<f32>) -> vec3<f32> {
    let l = vec3(
        dot(c, vec3(1.0, 0.3963377774, 0.2158037573)),
        dot(c, vec3(1.0, -0.1055613458, -0.0638541728)),
        dot(c, vec3(1.0, -0.0894841775, -1.2914855480)));
    let lms = l * l * l;
    return vec3(
        dot(lms, vec3(4.0767416621, -3.3077115913, 0.2309699292)),
        dot(lms, vec3(-1.2684380046, 2.6097574011, -0.3413193965)),
        dot(lms, vec3(-0.0041960863, -0.7034186147, 1.7076147010)));
}

const TAU: f32 = 6.2831853;
// OKLCh hue centres (radians) of red, orange, yellow, green, aqua, blue, purple, magenta.
const HUES = array<f32, 8>(0.506, 0.960, 1.920, 2.478, 3.403, 4.608, 5.236, 5.725);

// Value of an 8-band hue control at hue `h`: smooth partition of unity
// between neighbouring centres, so bands blend without seams.
fn band(v: array<f32, 8>, h: f32) -> f32 {
    var hh = h;
    if hh < HUES[0] { hh += TAU; }
    for (var k = 0u; k < 8u; k++) {
        let k1 = (k + 1u) % 8u;
        var h0 = HUES[k];
        var h1 = HUES[k1];
        if k1 == 0u { h1 += TAU; }
        if hh >= h0 && hh < h1 {
            return mix(v[k], v[k1], smoothstep(0.0, 1.0, (hh - h0) / (h1 - h0)));
        }
    }
    return v[0];
}

fn color(c: vec3<f32>) -> vec3<f32> {
    let lab = lin_to_oklab(c);
    var chroma = length(lab.yz);
    if chroma < 1e-7 { return c; }
    var hue = atan2(lab.z, lab.y);
    if hue < 0.0 { hue += TAU; }
    let w = smoothstep(0.0, 0.06, chroma); // leave neutrals alone
    // Hue curves, read at the original hue: offsets around 0.5.
    let h01 = hue / TAU;
    let hh = (curve(HUE_HUE, h01) - 0.5) * 2.0;  // ±1 rad ≈ ±57°
    chroma *= max(0.0, 1.0 + (curve(HUE_SAT, h01) * 2.0 - 1.0) * w);
    chroma *= curve(LUM_SAT, clamp(lab.x, 0.0, 1.0)) * 2.0;
    //{
    for (var i = 0u; i < mask_count(); i++) {
        if !has_group(i, 32u) { continue; }
        let k = weight[i];
        chroma *= max(0.0, 1.0 + (mask_curve(i, HUE_SAT, h01) * 2.0 - 1.0) * w * k);
        chroma *= mix(1.0, mask_curve(i, LUM_SAT, clamp(lab.x, 0.0, 1.0)) * 2.0, k);
        hue += (mask_curve(i, HUE_HUE, h01) - 0.5) * 2.0 * w * k;
    }
    //}
    hue += hh * w;
    hue += radians(q.hue) * w;
    hue += band(q.hue_shift, hue) * 0.005 * w;   // ±0.5 rad ≈ ±29°
    var l = lab.x * (1.0 + band(q.hue_lum, hue) * 0.004 * w);
    chroma *= max(0.0, 1.0 + band(q.hue_sat, hue) * 0.01 * w);
    chroma *= max(0.0, 1.0 + q.saturation * 0.01);
    chroma *= max(0.0, 1.0 + q.vibrance * 0.01 * (1.0 - smoothstep(0.0, 0.2, chroma)));
    // Luma vs Sat: saturation by tonal range (OKLab L is perceptual lightness).
    let lv = lab.x;
    chroma *= max(0.0, 1.0 + 0.01 * (q.sat_shadows * (1.0 - smoothstep(0.15, 0.55, lv)) + q.sat_highlights * smoothstep(0.55, 0.95, lv)));
    return oklab_to_lin(vec3(l, chroma * cos(hue), chroma * sin(hue)));
}

// ------------------------------------------------------------ film colour
// Film makes colour by adding dye, and dye only removes light: a more
// saturated colour is also a denser, darker one. Saturation is therefore
// applied in optical density (−log2 of each channel) and anchored at the
// least dense channel, which keeps its value; the others gain or lose
// density. Neutrals have equal densities and are untouched.

fn film_saturation(c: vec3<f32>) -> vec3<f32> {
    let s = q.film_sat * 0.01;
    if s == 0.0 { return c; }
    let d = -log2(max(c, vec3(1e-6)));
    let d0 = min(d.r, min(d.g, d.b));
    // Fade out in deep shadows, where noise would be stretched into colour.
    let k = s * smoothstep(0.0005, 0.01, max(c.r, max(c.g, c.b)));
    return exp2(-(d0 + (d - d0) * (1.0 + k)));
}

// Density of saturated colours: lightness drops with chroma at constant hue
// and chroma, the "rich" colour of reversal film. Lightness is reduced in
// proportion so blacks stay black and highlights keep their order.
fn film_density(c: vec3<f32>) -> vec3<f32> {
    let k = q.film_density * 0.01;
    if k == 0.0 { return c; }
    let lab = lin_to_oklab(c);
    let chroma = length(lab.yz);
    let l = lab.x * (1.0 - 0.4 * k * smoothstep(0.0, 0.25, chroma));
    return oklab_to_lin(vec3(l, lab.yz));
}

// ---------------------------------------------------------- reference match
// Transfers a reference photo's colour: its lightness distribution through a
// monotone L→L curve and its a/b mean and covariance through an affine map
// (both computed in match.rs), blended by the match strength.

fn match_reference(c: vec3<f32>) -> vec3<f32> {
    let k = p.match_amount * 0.01;
    if k == 0.0 { return c; }
    let lab = lin_to_oklab(c);
    let m = p.match_ab;
    let ab = vec2(
        (1.0 + m[0]) * lab.y + m[1] * lab.z + m[4],
        m[2] * lab.y + (1.0 + m[3]) * lab.z + m[5]);
    let out = vec3(curve(MATCH_L, clamp(lab.x, 0.0, 1.0)), ab);
    return oklab_to_lin(mix(lab, out, k));
}

// ------------------------------------------------------- gamut / highlight
// Over-range highlights desaturate toward their luminance instead of
// clipping per channel (which skews hue, e.g. skies going cyan). The
// smoothstep weight is C1 at the gamut edge, so the result stays smooth
// enough to be sampled by a LUT lattice without visible error.

fn fit_gamut(c: vec3<f32>) -> vec3<f32> {
    let hi = max(c.r, max(c.g, c.b));
    let t = smoothstep(1.0, 3.0, hi);
    return clamp(mix(c, vec3(dot(c, LUMA)), t), vec3(0.0), vec3(1.0));
}

// ------------------------------------------------------- display-referred

fn wheel(w: array<f32, 4>) -> vec3<f32> {
    // Chroma-only RGB offset (zero luma) from the wheel position.
    let a = atan2(w[1], w[0]);
    let amt = length(vec2(w[0], w[1]));
    let rgb = clamp(abs(fract(a / TAU + vec3(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0, vec3(0.0), vec3(1.0));
    return (rgb - dot(rgb, LUMA)) * amt;
}

fn curve(i: u32, v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0) * f32(CURVE_RES - 1u);
    let k = min(u32(x), CURVE_RES - 2u);
    let base = i * CURVE_RES;
    return mix(curves[base + k], curves[base + k + 1u], x - f32(k));
}

// RawTherapee's soft light (rtengine/improcfun, "sl"): Pegtop's soft light of
// each sRGB-encoded channel with itself, 3v² − 2v³, blended in linear light;
// out-of-range values are left alone.
fn soft_light(d: vec3<f32>) -> vec3<f32> {
    let k = q.soft_light * 0.01;
    if k == 0.0 { return d; }
    let s = d * d * (3.0 - 2.0 * d);
    let inside = d >= vec3(0.0) & d <= vec3(1.0);
    let blended = lin_to_srgb(mix(srgb_to_lin(d), srgb_to_lin(s), k));
    return select(d, blended, inside);
}

// The grade before its final clamp, so the preview can see what clips.
fn grade_unclamped(input: vec3<f32>) -> vec3<f32> {
    var c = srgb_to_lin(to_display(input));
    c = match_reference(c);
    c = white_balance(c);
    c *= exp2(q.exposure);
    c = mixer(c);
    c = tone(c);
    c = color(c);
    c = film_density(film_saturation(c));
    var d = soft_light(lin_to_srgb(fit_gamut(c)));

    // Levels: whites/blacks move the end points.
    let bp = -q.blacks * 0.0008;
    let wp = 1.0 - q.whites * 0.0025;
    d = (d - bp) / (wp - bp);

    // Offset / lift / gamma / gain primaries (Resolve-style wheels).
    d += wheel(q.offset) * 0.2 + q.offset[2] * 0.002;
    let lift = wheel(q.lift) * 0.25 + q.lift[2] * 0.0025;
    let gain = 1.0 + wheel(q.gain) * 0.5 + q.gain[2] * 0.005;
    let gamma = max(1.0 + wheel(q.gamma) * 0.5 + q.gamma[2] * 0.005, vec3(0.05));
    d = d + lift * (1.0 - d);
    d *= gain;
    d = pow(max(d, vec3(0.0)), 1.0 / gamma);

    // Master curve, then per-channel curves (they clamp their input to 0..1,
    // so out-of-range values are carried over as the excess).
    let excess = d - clamp(d, vec3(0.0), vec3(1.0));
    d = vec3(curve(1u, curve(0u, d.r)), curve(2u, curve(0u, d.g)), curve(3u, curve(0u, d.b)));
    //{
    for (var i = 0u; i < mask_count(); i++) {
        if !has_group(i, 16u) { continue; }
        let x = vec3(mask_curve(i, 0u, d.r), mask_curve(i, 0u, d.g), mask_curve(i, 0u, d.b));
        d = mix(d, vec3(mask_curve(i, 1u, x.r), mask_curve(i, 2u, x.g), mask_curve(i, 3u, x.b)), weight[i]);
    }
    //}
    return d + excess;
}

// -------------------------------------------------------- skin protection
// Skin of any ethnicity lies on one wedge of hues, its saturation set by melanin and blood: a soft qualifier in
// OKLCh finds it by hue and by chroma over lightness, which exposure and tone do not move. Measured on people
// (Van Song et al. 2025: CIELAB hue 25–80°, chroma 9–30) that is 22–79° and 0.031–0.164 here. Where a mask
// protects the skin AI found, that is skin, whatever its colour: porcelain, flushed or under stage lights. There
// the result takes back the hue and saturation the photo had with only its corrections (warmth, exposure,
// tone), at the lightness the grade gave it. Per pixel, and after the look LUT: so in the exported LUTs too.

// OKLab hue in the middle of the Monk and Fitzpatrick scales' tones.
const SKIN_HUE: f32 = 0.995;  // 57°
// How much of skin the pixel is, by `protect_skin`.
var<private> skin_found: f32;
// How much of it AI found, in the masks that protect it (`local_controls`).
var<private> skin_known: f32;

fn rotate(v: vec2<f32>, a: f32) -> vec2<f32> {
    return vec2(v.x * cos(a) - v.y * sin(a), v.x * sin(a) + v.y * cos(a));
}

// How far the hue of `ab` is from the skin's, −π..π.
fn skin_offset(ab: vec2<f32>) -> f32 {
    let v = rotate(ab, -(SKIN_HUE + p.skin_hue * 0.0035));  // ±20°
    return select(atan2(v.y, v.x), 0.0, dot(v, v) < 1e-12);
}

// How much `lab`, `off` from the skin's hue, looks like skin.
fn skin_weight(lab: vec3<f32>, off: f32) -> f32 {
    let s = length(lab.yz) / max(lab.x, 1e-3);
    // In full to 35° towards red (flushed cheeks), 22° towards yellow; none from 50° and 40°.
    let reach = select(vec2(0.385, 0.7), vec2(0.61, 0.87), off < 0.0) * exp2(p.skin_range * 0.01);
    // The lighter the skin, the paler; as pale but darker is mostly a warm grey.
    let pale = mix(vec2(0.015, 0.045), vec2(0.01, 0.03), smoothstep(0.7, 0.9, lab.x));
    // Red things are more saturated than flushed skin.
    let vivid = mix(vec2(0.2, 0.32), vec2(0.15, 0.24), smoothstep(0.35, 0.61, -off));
    return (1.0 - smoothstep(reach.x, reach.y, abs(off)))
        * smoothstep(pale.x, pale.y, s) * (1.0 - smoothstep(vivid.x, vivid.y, s))
        * lit(lab.x);
}

// The noise of deep shadows has any hue.
fn lit(l: f32) -> f32 { return smoothstep(0.1, 0.22, l); }

// The graded `g` of input `c`, its skin protected.
fn protect_skin(c: vec3<f32>, g: vec3<f32>) -> vec3<f32> {
    skin_found = 0.0;
    let keep = clamp(q.skin * 0.01, 0.0, 1.0);
    let even = clamp(q.skin_even * 0.01, 0.0, 1.0);
    if keep == 0.0 && even == 0.0 && p.overlay != 2u { return g; }
    let photo = lin_to_oklab(fit_gamut(tone(white_balance(srgb_to_lin(to_display(c))) * exp2(q.exposure))));
    let off = skin_offset(photo.yz);
    let like = skin_weight(photo, off);
    skin_found = max(like, skin_known * lit(photo.x));
    // Black & white has no colour to give back.
    if skin_found * (keep + even) == 0.0 || p.mixer_mono > 0.5 { return g; }
    let lab = lin_to_oklab(srgb_to_lin(clamp(g, vec3(0.0), vec3(1.0))));
    let ab = mix(lab.yz, photo.yz * (lab.x / max(photo.x, 1e-3)), skin_found * keep);
    // All turned by what brings the photo's own hue to the skin's centre: blotches of red and yellow meet there.
    // Only what looks like skin: light of another colour is no blotch, and a grey's hue is noise.
    let turned = rotate(ab, -off * like * even);
    // Into the gamut at the same lightness and hue.
    let grey = vec3(lab.x * lab.x * lab.x);
    let away = oklab_to_lin(vec3(lab.x, turned)) - grey;
    let edge = select(grey, 1.0 - grey, away > vec3(0.0));
    let fits = edge / max(max(edge, abs(away)), vec3(1e-6));
    let k = max(min(fits.r, min(fits.g, fits.b)), 0.0);
    return lin_to_srgb(grey + away * k);
}

// What is not skin in dark grey.
fn show_skin(g: vec3<f32>) -> vec3<f32> {
    return mix(vec3(dot(g, LUMA) * 0.4), g, skin_found);
}

// ---------------------------------------------------------------- 3D LUT
// Tetrahedral interpolation: the industry standard for 3D LUTs (smoother,
// neutral-preserving vs trilinear).

fn lut_at(r: u32, g: u32, b: u32) -> vec3<f32> {
    let n = p.lut_size;
    return ext_lut[r + n * (g + n * b)].rgb;
}

fn tetrahedral(c: vec3<f32>) -> vec3<f32> {
    let n = p.lut_size;
    let x = clamp(c, vec3(0.0), vec3(1.0)) * f32(n - 1u);
    let i = min(vec3<u32>(x), vec3(n - 2u));
    let f = x - vec3<f32>(i);
    let c000 = lut_at(i.x, i.y, i.z);
    let c111 = lut_at(i.x + 1u, i.y + 1u, i.z + 1u);
    if f.x > f.y {
        if f.y > f.z {
            let c100 = lut_at(i.x + 1u, i.y, i.z);
            let c110 = lut_at(i.x + 1u, i.y + 1u, i.z);
            return c000 + f.x * (c100 - c000) + f.y * (c110 - c100) + f.z * (c111 - c110);
        } else if f.x > f.z {
            let c100 = lut_at(i.x + 1u, i.y, i.z);
            let c101 = lut_at(i.x + 1u, i.y, i.z + 1u);
            return c000 + f.x * (c100 - c000) + f.z * (c101 - c100) + f.y * (c111 - c101);
        } else {
            let c001 = lut_at(i.x, i.y, i.z + 1u);
            let c101 = lut_at(i.x + 1u, i.y, i.z + 1u);
            return c000 + f.z * (c001 - c000) + f.x * (c101 - c001) + f.y * (c111 - c101);
        }
    }
    if f.z > f.y {
        let c001 = lut_at(i.x, i.y, i.z + 1u);
        let c011 = lut_at(i.x, i.y + 1u, i.z + 1u);
        return c000 + f.z * (c001 - c000) + f.y * (c011 - c001) + f.x * (c111 - c011);
    } else if f.z > f.x {
        let c010 = lut_at(i.x, i.y + 1u, i.z);
        let c011 = lut_at(i.x, i.y + 1u, i.z + 1u);
        return c000 + f.y * (c010 - c000) + f.z * (c011 - c010) + f.x * (c111 - c011);
    }
    let c010 = lut_at(i.x, i.y + 1u, i.z);
    let c110 = lut_at(i.x + 1u, i.y + 1u, i.z);
    return c000 + f.y * (c010 - c000) + f.x * (c110 - c010) + f.z * (c111 - c110);
}

// ------------------------------------------------------------ entry points

fn pack(c: vec3<f32>) -> u32 { return pack4x8unorm(vec4(c, 1.0)); }

// Before/after split: 0 = the graded side, 1 = the divider, 2 = the untouched side.
fn split_side(idx: u32) -> u32 {
    if p.split <= 0.0 { return 0u; }
    let x = f32(idx % p.width) - p.split * f32(p.width);
    if abs(x) < 1.0 { return 1u; }
    return select(0u, 2u, x < 0.0);
}

// Left of the divider shows the untouched photo.
fn split_view(idx: u32, after: vec3<f32>, before: vec3<f32>) -> vec3<f32> {
    switch split_side(idx) {
        case 1u: { return vec3(1.0); }
        case 2u: { return before; }
        default: { return after; }
    }
}

fn finish(idx: u32, after: vec3<f32>, before: vec3<f32>) -> u32 {
    return pack(split_view(idx, after, before));
}

// Clipping overlay: diagonal stripes over the pixels the output loses.
// Red = highlights clipped, blue = blacks crushed, yellow = a channel
// pushed out of the display gamut (the colour shifts when it is clamped).
fn mark_clipping(idx: u32, raw: vec3<f32>) -> vec3<f32> {
    let g = clamp(raw, vec3(0.0), vec3(1.0));
    let x = idx % p.width;
    let y = idx / p.width;
    if ((x + y) / 4u) % 2u == 0u { return g; }
    if all(g >= vec3(0.996)) || (any(raw > vec3(1.002)) && min(g.r, min(g.g, g.b)) > 0.9) {
        return vec3(1.0, 0.16, 0.16);
    }
    if all(g <= vec3(0.004)) { return vec3(0.18, 0.42, 1.0); }
    if any(raw > vec3(1.002)) || any(raw < vec3(-0.002)) { return vec3(1.0, 0.86, 0.1); }
    return g;
}

// ------------------------------------------------------ creative vignette
// A finish on the displayed photo, after the looks; never baked (the bake
// entry point does not call it). Radius 1 at the crop's corners.

fn vignette(idx: u32, c: vec3<f32>) -> vec3<f32> {
    if p.vignette == 0.0 { return c; }
    var view = vec4(p.vignette_view[0], p.vignette_view[1], p.vignette_view[2], p.vignette_view[3]);
    if view.z <= view.x { view = vec4(0.0, 0.0, 1.0, 1.0); }
    let px = (vec2(f32(idx % p.width), f32(idx / p.width)) + 0.5) / vec2(f32(p.width), f32(p.height));
    let d = (mix(view.xy, view.zw, px) - 0.5) * 2.0;
    var aspect = p.vignette_aspect;
    if aspect <= 0.0 { aspect = f32(p.width) / f32(p.height); }
    let ellipse = length(d) / sqrt(2.0);
    let round = p.vignette_round * 0.01;
    var r: f32;
    if round >= 0.0 {
        let a = vec2(aspect, 1.0);
        r = mix(ellipse, length(d * a) / length(a), round);
    } else {
        r = mix(ellipse, max(abs(d.x), abs(d.y)), -round);
    }
    let mid = clamp(0.5 + p.vignette_mid * 0.005, 0.0, 1.0);
    let feather = clamp(0.5 + p.vignette_feather * 0.005, 0.02, 1.0);
    let t = smoothstep(mid, mid + feather, r);
    let k = p.vignette * 0.01;
    if k < 0.0 { return c * (1.0 + k * t); }
    return c + (1.0 - c) * (k * t);
}

// Where pixel `idx` is on the photo, in image units (masks.rs).
fn image_at(idx: u32) -> vec2<f32> {
    let px = vec2(f32(idx % p.width), f32(idx / p.width)) + 0.5;
    let m = p.image_map;
    if m[2] == 0.0 && m[3] == 0.0 { return px / f32(max(p.width, p.height)); }
    let uv = px / vec2(f32(p.width), f32(p.height));
    return vec2(m[0], m[1]) + uv.x * vec2(m[2], m[3]) + uv.y * vec2(m[4], m[5]);
}

// A pixel to the right on the photo, in image units.
fn image_step() -> vec2<f32> {
    let x = vec2(p.image_map[2], p.image_map[3]) / f32(p.width);
    return select(x, vec2(1.0 / f32(max(p.width, p.height)), 0.0), x.x == 0.0 && x.y == 0.0);
}

// -------------------------------------------------------------- film grain
// The last finish; never baked. Newson et al.'s Boolean model from its tile (grain.rs), anchored to the
// photo: zooming in shows the same grains larger, a reduced export averages them.

const GRAIN_TONES: f32 = 16.0;
const GRAIN_SIDE: f32 = 512.0;
// A mean grain's radii along the photo's long side, at size 0.
const GRAIN_SCALE: f32 = 8000.0;
// The model's own contrast is a small format's, seen at 1:1.
const GRAIN_CONTRAST: f32 = 0.3;

struct Film { uv: array<vec2<f32>, 3>, weight: vec3<f32>, lod: f32 }

// The three places of the tile blended at `at` (in tiles): by-example noise (Heitz & Neyret 2018), which
// neither repeats nor loses contrast.
fn film_at(at: vec2<f32>, lod: f32) -> Film {
    let s = vec2(at.x - at.y * 0.57735027, at.y * 1.1547005);
    let base = floor(s);
    let f = s - base;
    var corners = array<vec2<f32>, 3>(base, base + vec2(0.0, 1.0), base + vec2(1.0, 0.0));
    var w = vec3(1.0 - f.x - f.y, f.y, f.x);
    if w.x < 0.0 {
        corners[0] = base + 1.0;
        w = vec3(-w.x, 1.0 - f.x, 1.0 - f.y);
    }
    w = w * w;
    var out: Film;
    for (var i = 0u; i < 3u; i++) {
        let c = corners[i];
        out.uv[i] = at + fract(sin(vec2(dot(c, vec2(127.1, 311.7)), dot(c, vec2(269.5, 183.3)))) * 43758.5453);
    }
    out.weight = w / length(w);
    out.lod = lod;
    return out;
}

// How far the film of tone `u` is from it, `shift` away in the tile.
fn film(at: Film, shift: vec2<f32>, u: f32) -> f32 {
    let x = clamp(u, 0.0, 1.0) * GRAIN_TONES;
    let k = min(floor(x), GRAIN_TONES - 1.0);
    var sum = 0.0;
    for (var i = 0u; i < 3u; i++) {
        let uv = at.uv[i] + shift;
        let a = textureSampleLevel(grain_film, repeating, uv, i32(k), at.lod).r;
        let b = textureSampleLevel(grain_film, repeating, uv, i32(k) + 1, at.lod).r;
        sum += at.weight[i] * (mix(a, b, x - k) * 255.0 - 128.0) / 135.0;
    }
    return sum;
}

fn grain(idx: u32, g: vec3<f32>) -> vec3<f32> {
    let amount = clamp(q.grain, 0.0, 100.0) * 0.01 * GRAIN_CONTRAST;
    if amount == 0.0 { return g; }
    let c = clamp(g, vec3(0.0), vec3(1.0));
    let scale = GRAIN_SCALE * exp2(-0.015 * p.grain_size);
    let at = film_at(image_at(idx) * scale / GRAIN_SIDE, log2(max(length(image_step()) * scale, 1.0)));
    // One film for the three channels, or one each, as colour film's layers.
    let grey = vec3(film(at, vec2(0.0), c.r), film(at, vec2(0.0), c.g), film(at, vec2(0.0), c.b));
    let k = clamp(p.grain_color * 0.01, 0.0, 1.0);
    var d = grey;
    if k > 0.0 {
        let dyes = vec3(grey.r, film(at, vec2(0.37, 0.61), c.g), film(at, vec2(0.71, 0.23), c.b));
        // Mixed, two films vary less than either; red's are one.
        d = mix(grey, dyes, k) / vec3(1.0, vec2(sqrt(k * k + (1.0 - k) * (1.0 - k))));
    }
    let y = dot(c, LUMA);
    let tones = 1.0 + 0.01 * (p.grain_shadows * (1.0 - smoothstep(0.1, 0.55, y)) + p.grain_highlights * smoothstep(0.45, 0.9, y));
    // Not clipping: what was in range stays there.
    return clamp(g + d * amount * max(tones, 0.0), min(g, vec3(0.0)), max(g, vec3(1.0)));
}

//{
// ---------------------------------------------------------------- masks
// What a mask covers of a pixel is its parts combined in order; what it adds to the grade's controls
// is weighted by it. Ranges read the photo before the grade, so grading never moves them.

fn mask_count() -> u32 { return u32(masks[0].x); }

fn has_group(i: u32, bit: u32) -> bool {
    return weight[i] > 0.0 && (u32(masks[1u + HEAD * i].w) & bit) != 0u;
}

// Curve `ch` of mask `i`, 256 samples.
fn mask_curve(i: u32, ch: u32, v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0) * 255.0;
    let k = min(u32(x), 254u);
    let base = 4u * u32(masks[2u + HEAD * i].x) + ch * 256u + k;
    return mix(masks[base / 4u][base % 4u], masks[(base + 1u) / 4u][(base + 1u) % 4u], x - f32(k));
}

// Control `n` of mask `i`, by its place in Params.
fn control(i: u32, n: u32) -> f32 {
    return masks[3u + HEAD * i + n / 4u][n % 4u];
}

const BRUSH_RES: i32 = 2048; // masks.rs

fn brush_at(layer: u32, x: i32, y: i32) -> f32 {
    if x < 0 || y < 0 || x >= BRUSH_RES || y >= BRUSH_RES { return 0.0; }
    let i = layer * u32(BRUSH_RES * BRUSH_RES) + u32(y * BRUSH_RES + x);
    return f32((brushes[i / 4u] >> (8u * (i % 4u))) & 255u) / 255.0;
}

// A brush that follows edges, at pixel `idx`: joint bilateral upsampling (Kopf et al. 2007), so that its edges
// are the photo's own at any zoom, not the raster's.
fn brush_edges(layer: u32, at: vec2<f32>, idx: u32) -> f32 {
    // Raster pixels a pixel takes: one or more, and there is nothing to refine.
    let step = length(image_step()) * f32(BRUSH_RES);
    if step >= 1.0 { return brush(layer, at); }
    let x = at * f32(BRUSH_RES) - 0.5;
    let first = vec2<i32>(floor(x)) - 1;
    let here = vec2<i32>(vec2(idx % p.width, idx / p.width));
    let right = normalize(image_step());
    let c = src[idx].rgb;
    var sum = vec2(0.0);
    for (var j = 0; j < 16; j++) {
        let i = first + vec2(j % 4, j / 4);
        let d = vec2<f32>(i) - x;
        // The photo's pixel there.
        let o = here + vec2<i32>(round(vec2(dot(d, right), dot(d, vec2(-right.y, right.x))) / step));
        if o.x < 0 || o.y < 0 || o.x >= i32(p.width) || o.y >= i32(p.height) { continue; }
        let e = src[u32(o.y) * p.width + u32(o.x)].rgb - c;
        let w = exp(-0.5 * dot(d, d) - dot(e, e) / (2.0 * 0.05 * 0.05)) + 1e-6;
        sum += vec2(brush_at(layer, i.x, i.y), 1.0) * w;
    }
    return select(brush(layer, at), sum.x / sum.y, sum.y > 0.0);
}

fn brush(layer: u32, at: vec2<f32>) -> f32 {
    let x = at * f32(BRUSH_RES) - 0.5;
    let i = vec2<i32>(floor(x));
    let f = x - floor(x);
    return mix(mix(brush_at(layer, i.x, i.y), brush_at(layer, i.x + 1, i.y), f.x),
        mix(brush_at(layer, i.x, i.y + 1), brush_at(layer, i.x + 1, i.y + 1), f.x), f.y);
}

fn part_mask(k: u32, at: vec2<f32>, lab: vec3<f32>, idx: u32) -> f32 {
    let a = masks[k + 1u];
    let b = masks[k + 2u];
    switch u32(masks[k].x) {
        case 0u: { // linear
            let d = a.zw - a.xy;
            return 1.0 - smoothstep(0.0, 1.0, dot(at - a.xy, d) / dot(d, d));
        }
        case 1u: { // radial
            let d = at - a.xy;
            let r = length(vec2(b.x * d.x + b.y * d.y, b.x * d.y - b.y * d.x) / a.zw);
            return 1.0 - smoothstep(1.0 - max(b.z, 0.005), 1.0, r);
        }
        case 2u: {
            if a.y > 0.5 { return brush_edges(u32(a.x), at, idx); }
            return brush(u32(a.x), at);
        }
        case 3u: { // luminance
            let f = max(a.z, 0.005);
            return smoothstep(a.x - f, a.x, lab.x) * (1.0 - smoothstep(a.y, a.y + f, lab.x));
        }
        default: { // colour: distance in OKLab, where lightness counts less than hue and saturation
            let d = length((lab - a.xyz) * vec3(0.3, 1.0, 1.0));
            let r = 0.004 + 0.25 * a.w * a.w;
            return 1.0 - smoothstep(r * (1.0 - 0.95 * b.x), r * (1.0 + b.x) + 1e-4, d);
        }
    }
}

// Sets the controls at pixel `idx` (`q`); its colour `c` with the masks' detail.
fn local_controls(idx: u32, c: vec3<f32>) -> vec3<f32> {
    q = p;
    shown_mask = 0.0;
    skin_known = 0.0;
    detailed = src[idx];
    let at = image_at(idx);
    let lab = lin_to_oklab(srgb_to_lin(to_display(c)));
    for (var i = 0u; i < mask_count(); i++) {
        let f = masks[1u + HEAD * i];
        let show = p.mask_show == i + 1u;
        weight[i] = 0.0;
        if f.z == 0.0 && !show { continue; }
        var mask = 0.0;
        var skin = 0.0;  // how much of the mask is skin AI found
        for (var j = 0u; j < u32(f.y); j++) {
            let part = u32(f.x) + 3u * j;
            let head = masks[part];
            var v = part_mask(part, at, lab, idx);
            if head.z > 0.5 { v = 1.0 - v; }
            v *= head.w;
            let is_skin = masks[part + 2u].w > 0.5;
            switch u32(head.y) {
                case 0u: {
                    mask = 1.0 - (1.0 - mask) * (1.0 - v);
                    if is_skin { skin = 1.0 - (1.0 - skin) * (1.0 - v); }
                }
                case 1u: { mask *= 1.0 - v; skin *= 1.0 - v; }
                default: { skin = select(skin, mask, is_skin) * v; mask *= v; }
            }
        }
        if show { shown_mask = mask; }
        let w = mask * f.z;
        if w == 0.0 { continue; }
        weight[i] = w;
        let alt = masks[2u + HEAD * i].y;
        if alt >= 0.0 { detailed = mix(detailed, alts[u32(alt) * p.width * p.height + idx], w); }
        // The places of Params' fields (grade.rs), group by group.
        let groups = u32(f.w);
        if (groups & 1u) != 0u {
            q.temperature += w * control(i, 0u); q.tint += w * control(i, 1u);
            q.exposure += w * control(i, 2u); q.contrast += w * control(i, 3u);
            q.highlights += w * control(i, 4u); q.shadows += w * control(i, 5u);
            q.whites += w * control(i, 6u); q.blacks += w * control(i, 7u);
            q.saturation += w * control(i, 8u); q.vibrance += w * control(i, 9u);
            q.sat_shadows += w * control(i, 10u); q.sat_highlights += w * control(i, 11u);
            q.film_sat += w * control(i, 66u); q.film_density += w * control(i, 67u);
            q.soft_light += w * control(i, 75u); q.hue += w * control(i, 76u);
            q.grain += w * control(i, 81u);
            if control(i, 87u) > 0.0 { skin_known = max(skin_known, skin); }
            q.skin += w * control(i, 87u); q.skin_even += w * control(i, 88u);
        }
        if (groups & 2u) != 0u {
            for (var n = 0u; n < 4u; n++) {
                q.lift[n] += w * control(i, 12u + n); q.gamma[n] += w * control(i, 16u + n);
                q.gain[n] += w * control(i, 20u + n); q.offset[n] += w * control(i, 24u + n);
            }
        }
        if (groups & 4u) != 0u {
            for (var n = 0u; n < 8u; n++) {
                q.hue_shift[n] += w * control(i, 28u + n);
                q.hue_sat[n] += w * control(i, 36u + n);
                q.hue_lum[n] += w * control(i, 44u + n);
            }
        }
        if (groups & 8u) != 0u {
            for (var n = 0u; n < 9u; n++) { q.mixer[n] += w * control(i, 52u + n); }
        }
    }
    // Summed past the sliders' own reach, some would break: the white balance leaves the daylight locus,
    // the white and black points meet, the film tools turn inside out.
    q.temperature = clamp(q.temperature, -120.0, 120.0);
    q.whites = clamp(q.whites, -200.0, 200.0);
    q.blacks = clamp(q.blacks, -200.0, 200.0);
    q.film_sat = clamp(q.film_sat, -100.0, 100.0);
    q.film_density = clamp(q.film_density, 0.0, 100.0);
    q.soft_light = clamp(q.soft_light, 0.0, 100.0);
    return detailed.rgb;
}

// The shown mask over the graded photo.
fn show_mask(c: vec3<f32>) -> vec3<f32> {
    return mix(c, vec3(p.mask_tint[0], p.mask_tint[1], p.mask_tint[2]), 0.55 * shown_mask);
}
//}

// The grade, the optional look LUT after it (lut_size 0 = none), the
// creative vignette and the film grain: what the preview shows and the export writes.
fn look_graded(idx: u32, source: vec3<f32>) -> vec3<f32> {
    var c = source;
    //{
    c = local_controls(idx, c);
    //}
    var g = grade_unclamped(c);
    if p.lut_size > 0u { g = tetrahedral(clamp(g, vec3(0.0), vec3(1.0))); }
    return grain(idx, vignette(idx, protect_skin(c, g)));
}

// Workgroups are laid out on a 2-D grid (`raw::grid`): x alone tops out at 65535 × 256 ≈ 16.7 M pixels.
fn flat(id: vec3<u32>, wg: vec3<u32>) -> u32 {
    return id.y * wg.x * 256u + id.x;
}

@compute @workgroup_size(256)
fn preview(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) wg: vec3<u32>) {
    let idx = flat(id, wg);
    if idx >= p.width * p.height { return; }
    let c = src[idx].rgb;
    var g = look_graded(idx, c);
    if p.overlay == 1u { g = mark_clipping(idx, g); }
    g = clamp(g, vec3(0.0), vec3(1.0));
    if p.overlay == 2u { g = show_skin(g); }
    //{
    g = show_mask(g);
    //}
    dst_px[idx] = finish(idx, g, c);
}

// Linear Rec.709 → Rec.2020 (column-major).
const REC709_TO_2020 = mat3x3<f32>(
    vec3(0.627404, 0.069097, 0.016391),
    vec3(0.329283, 0.919540, 0.088013),
    vec3(0.043313, 0.011362, 0.895595));

// HDR preview: the SDR preview in `dst_px` (what the scopes read) and the HDR
// rendition in `dst_hdr` as GTK's rec2100-linear (linear Rec.2020, 1 = SDR white
// at 203 cd/m²), RGBA16F. Clipping stripes, the divider and the untouched side stay SDR.
@compute @workgroup_size(256)
fn preview_hdr(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) wg: vec3<u32>) {
    let idx = flat(id, wg);
    if idx >= p.width * p.height { return; }
    var s = src[idx];
    let graded = look_graded(idx, s.rgb);
    //{
    s = detailed;
    //}
    var g = clamp(graded, vec3(0.0), vec3(1.0));
    var gain = hdr_gain(scene_max(s.rgb, s.w));
    if p.overlay == 1u {
        let marked = mark_clipping(idx, graded);
        if any(marked != g) { gain = 1.0; }
        g = marked;
    }
    if p.overlay == 2u {
        gain = 1.0;
        g = show_skin(g);
    }
    //{
    gain = mix(gain, 1.0, shown_mask);
    g = show_mask(g);
    //}
    if split_side(idx) != 0u { gain = 1.0; }
    let sdr = split_view(idx, g, src[idx].rgb);
    dst_px[idx] = pack(sdr);
    let hdr = REC709_TO_2020 * (srgb_to_lin(sdr) * gain);
    dst_hdr[2u * idx] = pack2x16float(hdr.rg);
    dst_hdr[2u * idx + 1u] = pack2x16float(vec2(hdr.b, 1.0));
}

@compute @workgroup_size(256)
fn apply_lut(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) wg: vec3<u32>) {
    let idx = flat(id, wg);
    if idx >= p.width * p.height { return; }
    let c = src[idx].rgb;
    dst_px[idx] = finish(idx, protect_skin(c, tetrahedral(c)), c);
}

@compute @workgroup_size(256)
fn bake(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) wg: vec3<u32>) {
    let n = p.lut_size;
    let idx = flat(id, wg);
    if idx >= n * n * n { return; }
    let c = lattice(idx);
    dst_lut[idx] = vec4(baked(c, grade_unclamped(c)), 1.0);
}

// `ext_lut`, the grade and the looks after it on the same lattice, with the skin protected.
@compute @workgroup_size(256)
fn bake_skin(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) wg: vec3<u32>) {
    let n = p.lut_size;
    let idx = flat(id, wg);
    if idx >= n * n * n { return; }
    dst_lut[idx] = vec4(baked(lattice(idx), ext_lut[idx].rgb), 1.0);
}

fn lattice(idx: u32) -> vec3<f32> {
    let n = p.lut_size;
    return vec3<f32>(vec3(idx % n, (idx / n) % n, idx / (n * n))) / f32(n - 1u);
}

fn baked(c: vec3<f32>, g: vec3<f32>) -> vec3<f32> {
    return clamp(protect_skin(c, g), vec3(0.0), vec3(1.0));
}

// Photo export: preview without overlay or split, as RGBA16 (two u32 per pixel);
// alpha is log2 of the HDR gain over hdr_stops (0 without HDR).
@compute @workgroup_size(256)
fn export16(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) wg: vec3<u32>) {
    let idx = flat(id, wg);
    if idx >= p.width * p.height { return; }
    var s = src[idx];
    let g = clamp(look_graded(idx, s.rgb), vec3(0.0), vec3(1.0));
    //{
    s = detailed;
    //}
    let a = select(0.0, log2(hdr_gain(scene_max(s.rgb, s.w))) / p.hdr_stops, p.hdr_stops > 0.0);
    dst_px[2u * idx] = pack2x16unorm(g.rg);
    dst_px[2u * idx + 1u] = pack2x16unorm(vec2(g.b, a));
}
