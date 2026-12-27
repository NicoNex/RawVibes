package io.github.rawvibes

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BlurOn
import androidx.compose.material.icons.outlined.Brightness6
import androidx.compose.material.icons.outlined.Colorize
import androidx.compose.material.icons.outlined.Contrast
import androidx.compose.material.icons.outlined.Crop
import androidx.compose.material.icons.outlined.Face
import androidx.compose.material.icons.outlined.FilterVintage
import androidx.compose.material.icons.outlined.Grain
import androidx.compose.material.icons.outlined.Lens
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.Thermostat
import androidx.compose.material.icons.outlined.Tonality
import androidx.compose.material.icons.outlined.Vignette
import androidx.compose.material.icons.outlined.WbSunny
import androidx.compose.material.icons.outlined.Exposure
import androidx.compose.material.icons.outlined.Details
import androidx.compose.ui.graphics.vector.ImageVector
import kotlin.math.abs

/** One slider: where its value is read in the state, how it is sent, its range and its resting value. */
class Param(
    val label: String,
    val min: Double = -100.0,
    val max: Double = 100.0,
    val decimals: Int = 0,
    val unit: String = "",
    val neutral: () -> Double? = { null },
    val value: () -> Double?,
    val send: (Double) -> Unit,
) {
    /** Where a reset goes: the neutral given, else 0 for a range across it, else its start. */
    fun rest(): Double = neutral() ?: if (bipolar()) 0.0 else min
    fun current(): Double = value() ?: rest()
    fun bipolar(): Boolean = min < 0 && max > 0
    fun moved(): Boolean = abs(current() - rest()) > 1e-9

    /** A move from `was` to `v` crosses (or lands on) the resting value: a tick, so it is found again without looking. */
    fun crossesRest(was: Double, v: Double): Boolean = v != was && (was - rest()) * (v - rest()) <= 0
}

/** A grade parameter (`set`, `params.<key>`). */
private fun p(label: String, key: String, min: Double = -100.0, max: Double = 100.0, decimals: Int = 0, unit: String = "") =
    Param(tr(label), min, max, decimals, unit, value = { Engine.s("params")[key].double }) { Engine.cmd("set", "key" to key, "v" to it) }

/** A development detail (`detail`, `develop.detail.<key>`), resting at its default. */
private fun d(label: String, key: String, min: Double = -100.0, max: Double = 100.0, decimals: Int = 0) = Param(
    tr(label), min, max, decimals,
    neutral = { Engine.constants["detailDefaults"][key].double },
    value = { Engine.s("develop")["detail"][key].double },
) { Engine.cmd("detail", "key" to key, "v" to it) }

private fun d0(label: String, key: String) = d(label, key, 0.0)

/** The phase a tool belongs to: the tray's groups, in the order a photo is usually worked on. */
enum class Phase(val label: String) { Light("Light and colour"), Geometry("Geometry"), Detail("Detail"), Grade("Grade"), Effects("Effects") }

/**
 * A tool: its sliders, the section it switches off (`off`, its eye key) and whether it needs a RAW. `params` is a
 * function: the noise reduction's sliders depend on its mode.
 */
class Tool(
    val id: String,
    val name: String,
    val icon: ImageVector,
    val phase: Phase,
    val eye: String,
    val raw: Boolean = false,
    val params: () -> List<Param>,
)

/** The tools the Android interface offers: the Photo and Grade tabs' sections that work with one finger. */
// shortcut: no curves, colour wheels, masks, LUTs or LUT Lab yet; the tablet panel is where they would go first.
fun tools(): List<Tool> {
    val dev = { Engine.s("develop") }
    val kelvins = Engine.constants["kelvinRange"].doubles
    val temperature = Param(
        tr("Temperature"), kelvins.firstOrNull() ?: 2000.0, kelvins.lastOrNull() ?: 12000.0, unit = " K",
        neutral = { dev()["asShot"][0].double }, value = { dev()["kelvin"].double },
    ) { Engine.cmd("kelvin", "v" to it) }
    val tint = Param(tr("Tint"), neutral = { dev()["asShot"][1].double }, value = { dev()["tint"].double }) { Engine.cmd("tint", "v" to it) }
    val exposure = Param(tr("Exposure"), -3.0, 3.0, 2, " EV", value = { dev()["exposure"].double }) { Engine.cmd("rawExposure", "v" to it) }
    val straighten = Param(tr("Straighten"), -45.0, 45.0, 1, "°", value = { Engine.s("crop")["angle"].double }) { Engine.cmd("cropAngle", "v" to it) }
    val band = { Engine.s("hue") }
    fun hue(label: String, k: Int) = Param(tr(label), value = { band()[k].double }) { Engine.cmd("hue", "k" to k, "v" to it) }
    return listOf(
        Tool("wb", tr("White balance"), Icons.Outlined.Thermostat, Phase.Light, "d:WhiteBalance", raw = true) { listOf(temperature, tint) },
        Tool("exposure", tr("Exposure"), Icons.Outlined.Exposure, Phase.Light, "d:Exposure", raw = true) { listOf(exposure) },
        Tool("tones", tr("Shadows and highlights"), Icons.Outlined.Tonality, Phase.Light, "d:Tones", raw = true) {
            listOf(d("Highlights", "highlights"), d("Shadows", "shadows"))
        },
        Tool("presence", tr("Presence"), Icons.Outlined.Contrast, Phase.Light, "d:Presence", raw = true) {
            listOf(d("Dehaze", "dehaze"), d0("Local contrast", "local_contrast"))
        },
        Tool("crop", tr("Crop"), Icons.Outlined.Crop, Phase.Geometry, "crop") { listOf(straighten) },
        Tool("lens", tr("Lens"), Icons.Outlined.Lens, Phase.Geometry, "d:Lens", raw = true) {
            val profile = dev()["lensProfile"].bool
            (if (profile) listOf(d0("Distortion", "lens_dist_amount"), d0("Vignetting", "lens_vig_amount")) else emptyList()) + listOf(
                d("Manual distortion", "lens_distortion"),
                d("Manual vignetting", "lens_vignette"),
                d0("Purple fringe", "defringe"),
                d0("Green fringe", "defringe_green"),
            )
        },
        Tool("noise", tr("Noise reduction"), Icons.Outlined.BlurOn, Phase.Detail, "d:Noise", raw = true) {
            val ai = dev()["nrAi"].bool
            (if (ai) listOf(d0("Strength", "nr_ai_strength")) else listOf(d0("Luminance", "nr_luma"), d0("Detail", "nr_detail"))) +
                d0("Chrominance", "nr_chroma")
        },
        Tool("detail", tr("Detail"), Icons.Outlined.Details, Phase.Detail, "d:Detail", raw = true) {
            listOf(d0("Capture sharpening", "sharpen"), d0("Sharpening", "usm"), d("Sharpening radius", "usm_radius", 0.5, 3.0, 1), d0("Sharpening threshold", "usm_threshold"))
        },
        Tool("warmth", tr("Warmth"), Icons.Outlined.WbSunny, Phase.Grade, "g:WhiteBalance") { listOf(p("Temperature", "temperature"), p("Tint", "tint")) },
        Tool("tone", tr("Tone"), Icons.Outlined.Brightness6, Phase.Grade, "g:Tone") {
            listOf(p("Exposure", "exposure", -3.0, 3.0, 2, " EV"), p("Contrast", "contrast"), p("Highlights", "highlights"), p("Shadows", "shadows"), p("Whites", "whites"), p("Blacks", "blacks"))
        },
        Tool("color", tr("Colour"), Icons.Outlined.Palette, Phase.Grade, "g:Color") {
            listOf(p("Saturation", "saturation"), p("Vibrance", "vibrance"), p("Hue", "hue", -180.0, 180.0), p("Shadow saturation", "sat_shadows"), p("Highlight saturation", "sat_highlights"))
        },
        Tool("selective", tr("Selective colour"), Icons.Outlined.Colorize, Phase.Grade, "g:Selective") {
            listOf(hue("Hue", 0), hue("Saturation", 1), hue("Luminance", 2))
        },
        Tool("skin", tr("Skin protection"), Icons.Outlined.Face, Phase.Grade, "g:Skin") {
            listOf(p("Protection", "skin", 0.0), p("Evenness", "skin_even", 0.0), p("Skin hue", "skin_hue"), p("Hue range", "skin_range"))
        },
        Tool("film", tr("Film colour"), Icons.Outlined.FilterVintage, Phase.Grade, "g:Film") {
            listOf(p("Subtractive saturation", "film_sat"), p("Colour density", "film_density", 0.0), p("Soft light", "soft_light", 0.0))
        },
        Tool("vignette", tr("Vignette"), Icons.Outlined.Vignette, Phase.Effects, "g:Vignette") {
            listOf(p("Amount", "vignette"), p("Midpoint", "vignette_mid"), p("Roundness", "vignette_round"), p("Feather", "vignette_feather"))
        },
        Tool("grain", tr("Film grain"), Icons.Outlined.Grain, Phase.Effects, "g:Grain") {
            listOf(p("Amount", "grain", 0.0), p("Size", "grain_size"), p("Roughness", "grain_roughness"), p("Colour", "grain_color", 0.0))
        },
    )
}
