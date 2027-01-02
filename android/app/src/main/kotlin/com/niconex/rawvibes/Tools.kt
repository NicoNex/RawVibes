package com.niconex.rawvibes

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BlurOn
import androidx.compose.material.icons.outlined.Camera
import androidx.compose.material.icons.outlined.Bookmarks
import androidx.compose.material.icons.outlined.ViewInAr
import androidx.compose.material.icons.outlined.Brightness6
import androidx.compose.material.icons.outlined.Colorize
import androidx.compose.material.icons.outlined.Contrast
import androidx.compose.material.icons.outlined.Crop
import androidx.compose.material.icons.outlined.Face
import androidx.compose.material.icons.outlined.FilterBAndW
import androidx.compose.material.icons.outlined.FilterVintage
import androidx.compose.material.icons.outlined.Grain
import androidx.compose.material.icons.outlined.Layers
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.ImageSearch
import androidx.compose.material.icons.outlined.Lens
import androidx.compose.material.icons.outlined.MotionPhotosOff
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.Science
import androidx.compose.material.icons.outlined.Thermostat
import androidx.compose.material.icons.outlined.Tonality
import androidx.compose.material.icons.outlined.Vignette
import androidx.compose.material.icons.outlined.WbSunny
import androidx.compose.material.icons.outlined.Exposure
import androidx.compose.material.icons.outlined.Details
import androidx.compose.material.icons.outlined.DonutLarge
import androidx.compose.material.icons.automirrored.outlined.ShowChart
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material.icons.outlined.Waves
import androidx.compose.ui.graphics.vector.ImageVector
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.pow
import kotlin.math.roundToLong

/** One slider: where its value is read in the state, how it is sent, its range and its resting value. */
class Param(
    /** What it moves, by its place in the state: two sliders may share a label. */
    val id: String,
    val label: String,
    val min: Double = -100.0,
    val max: Double = 100.0,
    val decimals: Int = 0,
    val unit: String = "",
    val neutral: () -> Double? = { null },
    /** Whether it answers now: what acts only on colour does not while the photo is grey. */
    val enabled: () -> Boolean = { true },
    val value: () -> Double?,
    val send: (Double) -> Unit,
) {
    /** The same slider, made again: what shows it need not start over at every tick. */
    override fun equals(other: Any?): Boolean = other is Param && other.id == id && other.label == label
    override fun hashCode(): Int = id.hashCode()

    /** Where a reset goes: the neutral given, else 0 for a range across it, else its start. */
    fun rest(): Double = neutral() ?: if (bipolar()) 0.0 else min
    fun current(): Double = value() ?: rest()
    fun bipolar(): Boolean = min < 0 && max > 0
    fun moved(): Boolean = abs(current() - rest()) > 1e-9

    /** `v` in whole steps of the slider (its last decimal). */
    fun steps(v: Double): Long = (v * 10.0.pow(decimals)).roundToLong()
}

/** A grade parameter (`set`, `params.<key>`). */
private fun p(label: String, key: String, min: Double = -100.0, max: Double = 100.0, decimals: Int = 0, unit: String = "", enabled: () -> Boolean = { true }) =
    Param("params.$key", tr(label), min, max, decimals, unit, enabled = enabled, value = { Engine.s("params")[key].double }) { Engine.cmd("set", "key" to key, "v" to it) }

/** A development detail (`detail`, `develop.detail.<key>`), resting at its default. */
private fun d(label: String, key: String, min: Double = -100.0, max: Double = 100.0, decimals: Int = 0) = Param(
    "detail.$key", tr(label), min, max, decimals,
    neutral = { Engine.constants["detailDefaults"][key].double },
    value = { Engine.s("develop")["detail"][key].double },
) { Engine.cmd("detail", "key" to key, "v" to it) }

private fun d0(label: String, key: String) = d(label, key, 0.0)

/** The editor's tabs (`ui.tab`), as on the desktop: the bar at the bottom of a phone, over the panel on a tablet. */
enum class Section(val key: String, val label: String, val icon: ImageVector) {
    Photo("photo", "Photo", Icons.Outlined.PhotoCamera), Grade("grade", "Grade", Icons.Outlined.Palette), Masks("masks", "Masks", Icons.Outlined.Layers),
    Meta("meta", "Metadata", Icons.Outlined.Info), Lab("lab", "LUT Lab", Icons.Outlined.Science);

    companion object {
        /** The one open. */
        fun current(): Section = Engine.s("tab").string.let { k -> entries.firstOrNull { it.key == k } } ?: Photo
    }
}

/**
 * The tray's groups, in the order a photo is usually worked on, each in its tab. As on the desktop, Grade holds all that
 * the exported LUT carries and nothing else: what a LUT cannot do (grain, vignette, anything by position) goes in Photo.
 */
enum class Phase(val label: String, val section: Section) {
    Light("Light and colour", Section.Photo), Geometry("Geometry", Section.Photo), Detail("Detail", Section.Photo),
    Effects("Effects", Section.Photo),
    Look("Look", Section.Grade), Balance("Balance", Section.Grade), Colour("Colour", Section.Grade),
    Mask("Detail", Section.Masks),
}

/** Whether the photo has colours to change: not while it is in black & white and that is not turned off by its eye. */
private val coloured = { !Engine.s("grey").bool }

/** A classic black & white filter: the weights of red, green and blue in percent, or null for each one's resting weight. */
class MonoFilter(val name: String, val swatch: Long, private val weights: List<Double>?) {
    fun weight(i: Int, p: Param): Double = weights?.get(i) ?: p.rest()
    fun isSet(mix: List<Param>): Boolean = mix.withIndex().all { (i, p) -> abs(p.current() - weight(i, p)) < 0.05 }
}

/** Each adds up to 100: none brightens a grey. */
val monoFilters = listOf(
    MonoFilter("No filter", 0xFF8A8A8A, null), MonoFilter("Yellow", 0xFFF4DC4E, listOf(34.0, 66.0, 0.0)),
    MonoFilter("Orange", 0xFFFF9F3B, listOf(50.0, 50.0, 0.0)), MonoFilter("Red", 0xFFE5534B, listOf(100.0, 0.0, 0.0)),
    MonoFilter("Green", 0xFF57C46A, listOf(0.0, 100.0, 0.0)), MonoFilter("Blue", 0xFF5B8DEF, listOf(0.0, 0.0, 100.0)),
)

/** The four colour wheels, in the grade's order. */
val wheelNames = listOf("Shadows", "Midtones", "Highlights", "Global")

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
    /** All its sliders at once on a phone too, not one picked by chips: they are read together (the mixer's row). */
    val stacked: Boolean = false,
    /** Whether it changes the photo by more than its sliders (a LUT, a reference, a curve). */
    val changes: () -> Boolean = { false },
    /** What it moves that `params` does not show now: the wheels' colours, the other bands, the mixer's other rows. */
    val hidden: () -> List<Param> = { emptyList() },
    /** Whether the edit has a use for it now: none for the colour tools while the photo is grey. */
    val works: () -> Boolean = { true },
    /** Whether it has its eye now: black & white shares the channel mixer's, and has it while on. */
    val eyed: () -> Boolean = { true },
    val params: () -> List<Param>,
) {
    /** Everything a reset puts back. */
    val all: () -> List<Param> = { params() + hidden() }
}

/** The Photo and Grade tabs' tools, and the one only a mask has; the other tabs are a panel of their own. */
fun tools(): List<Tool> {
    val dev = { Engine.s("develop") }
    val kelvins = Engine.constants["kelvinRange"].doubles
    val temperature = Param(
        "kelvin", tr("Temperature"), kelvins.firstOrNull() ?: 2000.0, kelvins.lastOrNull() ?: 12000.0, unit = " K",
        neutral = { dev()["asShot"][0].double }, value = { dev()["kelvin"].double },
    ) { Engine.cmd("kelvin", "v" to it) }
    val tint = Param("tint", tr("Tint"), neutral = { dev()["asShot"][1].double }, value = { dev()["tint"].double }) { Engine.cmd("tint", "v" to it) }
    val exposure = Param("exposure", tr("Exposure"), -3.0, 3.0, 2, " EV", value = { dev()["exposure"].double }) { Engine.cmd("rawExposure", "v" to it) }
    val straighten = Param("angle", tr("Straighten"), -45.0, 45.0, 1, "°", value = { Engine.s("crop")["angle"].double }) { Engine.cmd("cropAngle", "v" to it) }
    val band = { Engine.s("hue") }
    fun hue(label: String, k: Int) = Param("hue.$k", tr(label), value = { band()[k].double }) { Engine.cmd("hue", "k" to k, "v" to it) }
    // An output row's mix of red, green and blue, from 100 % of its own channel; black & white (row 3) from the luma weights.
    fun mixer(row: Int): List<Param> {
        val luma = Engine.constants["luma"].doubles
        return listOf("Red", "Green", "Blue").mapIndexed { i, name ->
            val coeff = row * 3 + i
            val base = if (row == 3) Math.round(luma.getOrElse(i) { 0.0 } * 1000) / 10.0 else if (row == i) 100.0 else 0.0
            Param("mixer.$coeff", tr(name), -200.0, 200.0, neutral = { base }, value = { base + (Engine.s("mixer")[coeff].double ?: 0.0) }) {
                Engine.cmd("mixer", "i" to coeff, "v" to it - base)
            }
        }
    }
    val mono = { Engine.s("mixerMono").bool }
    return listOf(
        Tool("profile", tr("Input profile"), Icons.Outlined.Camera, Phase.Light, "") {
            // How bright the highlights go in the HDR exports; the profile itself is picked above it.
            listOf(Param("headroom", tr("Headroom"), 1.0, 3.0, 1, neutral = { 2.0 }, value = { Engine.s("headroom").double }) { Engine.cmd("headroom", "v" to it) })
        },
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
                d("Midpoint", "lens_vignette_mid"),
                d("Red/cyan fringe", "lens_ca_red"),
                d("Blue/yellow fringe", "lens_ca_blue"),
                d0("Purple fringe", "defringe"),
                d0("Green fringe", "defringe_green"),
            )
        },
        Tool("noise", tr("Noise reduction"), Icons.Outlined.BlurOn, Phase.Detail, "d:Noise", raw = true) {
            val ai = dev()["nrAi"].bool
            (if (ai) listOf(d0("Strength", "nr_ai_strength")) else listOf(d0("Luminance", "nr_luma"), d0("Detail", "nr_detail"))) +
                d0("Chrominance", "nr_chroma")
        },
        Tool("deblur", tr("Deblur"), Icons.Outlined.MotionPhotosOff, Phase.Detail, "d:Deblur", raw = true) { listOf(d0("Motion blur", "deblur_motion"), d0("Out of focus", "deblur_focus")) },
        Tool("detail", tr("Detail"), Icons.Outlined.Details, Phase.Detail, "d:Detail", raw = true) {
            listOf(
                d0("Capture sharpening", "sharpen"), d("Capture radius", "sharpen_radius", 0.5, 2.0, 1), d0("Sharpening", "usm"),
                d("Sharpening radius", "usm_radius", 0.5, 3.0, 1), d0("Sharpening threshold", "usm_threshold"),
            )
        },
        Tool("vignette", tr("Vignette"), Icons.Outlined.Vignette, Phase.Effects, "g:Vignette") {
            listOf(p("Amount", "vignette"), p("Midpoint", "vignette_mid"), p("Roundness", "vignette_round"), p("Feather", "vignette_feather"))
        },
        Tool("grain", tr("Film grain"), Icons.Outlined.Grain, Phase.Effects, "g:Grain") {
            listOf(p("Amount", "grain", 0.0), p("Size", "grain_size"), p("Roughness", "grain_roughness"), p("Colour", "grain_color", 0.0),
                p("In the shadows", "grain_shadows"), p("In the highlights", "grain_highlights"))
        },
        Tool("looks", tr("LUTs"), Icons.Outlined.ViewInAr, Phase.Look, "looks", changes = { Engine.s("looks").array.isNotEmpty() }) {
            // The applied LUTs' intensities (a conversion has none).
            Engine.s("looks").array.withIndex().filter { it.value["kind"].string != "convert" }.map { (i, l) ->
                Param("looks.$i", l["title"].string ?: "LUT", 0.0, 100.0, unit = "%", neutral = { 100.0 }, value = { Engine.s("looks")[i]["intensity"].double }) {
                    Engine.cmd("layerIntensity", "which" to "look", "i" to i, "v" to it)
                }
            }
        },
        Tool("presets", tr("Presets"), Icons.Outlined.Bookmarks, Phase.Look, "") { emptyList() },
        Tool("match", tr("Reference"), Icons.Outlined.ImageSearch, Phase.Look, "g:Match", changes = { Engine.s("matching").string == "set" }) {
            if (Engine.s("matching").string != "set") emptyList()
            else listOf(Param("matchAmount", tr("Strength"), 0.0, 100.0, neutral = { 100.0 }, value = { Engine.s("matchAmount").double }) { Engine.cmd("matchAmount", "v" to it) })
        },
        Tool("warmth", tr("Warmth"), Icons.Outlined.WbSunny, Phase.Balance, "g:WhiteBalance") { listOf(p("Temperature", "temperature"), p("Tint", "tint")) },
        Tool("tone", tr("Tone"), Icons.Outlined.Brightness6, Phase.Balance, "g:Tone") {
            listOf(p("Exposure", "exposure", -3.0, 3.0, 2, " EV"), p("Contrast", "contrast"), p("Highlights", "highlights"), p("Shadows", "shadows"), p("Whites", "whites"), p("Blacks", "blacks"))
        },
        Tool("curves", tr("Curves"), Icons.AutoMirrored.Outlined.ShowChart, Phase.Balance, "g:Curves", changes = { curved(0..3) }) { emptyList() },
        Tool("wheels", tr("Primary colour wheels"), Icons.Outlined.DonutLarge, Phase.Balance, "g:Wheels", hidden = {
            // Only to be put back: how far each is from grey.
            wheelNames.mapIndexed { i, name ->
                Param("wheels.$i.colour", tr(name), 0.0, 1.0, value = { Engine.s("wheels")[i].let { hypot(it["x"].double ?: 0.0, it["y"].double ?: 0.0) } }) {
                    Engine.cmd("wheel", "i" to i, "x" to 0, "y" to 0)
                }
            }
        }) {
            // Each wheel's brightness; the chips pick the wheel shown.
            wheelNames.mapIndexed { i, name ->
                Param("wheels.$i", tr(name), value = { Engine.s("wheels")[i]["luma"].double }) { Engine.cmd("wheelLuma", "i" to i, "v" to it) }
            }
        },
        // Before the mixer, which it replaces while on.
        Tool("mono", tr("Black & white"), Icons.Outlined.FilterBAndW, Phase.Colour, "g:Mixer", stacked = true, changes = mono, eyed = mono) {
            if (mono()) mixer(3) else emptyList()
        },
        Tool("color", tr("Colour"), Icons.Outlined.Palette, Phase.Colour, "g:Color", works = coloured) {
            listOf(p("Saturation", "saturation"), p("Vibrance", "vibrance"), p("Hue", "hue", -180.0, 180.0), p("Shadow saturation", "sat_shadows"), p("Highlight saturation", "sat_highlights"))
        },
        Tool("selective", tr("Selective colour"), Icons.Outlined.Colorize, Phase.Colour, "g:Selective", works = coloured, hidden = {
            // The editor moves the band picked: each is picked for its turn, then the one shown again.
            val shown = Engine.s("band").int ?: 0
            (0..7).filter { it != shown }.flatMap { b ->
                listOf("hue_shift", "hue_sat", "hue_lum").mapIndexed { k, key ->
                    Param("hue.$b.$k", key, value = { Engine.s("params")[key][b].double }) {
                        Engine.cmd("band", "i" to b)
                        Engine.cmd("hue", "k" to k, "v" to it)
                        Engine.cmd("band", "i" to shown)
                    }
                }
            }
        }) {
            listOf(hue("Hue", 0), hue("Saturation", 1), hue("Luminance", 2))
        },
        Tool("huecurves", tr("Hue curves"), Icons.Outlined.Waves, Phase.Colour, "g:HueCurves", changes = { curved(4..6) }, works = coloured) { emptyList() },
        Tool("skin", tr("Skin protection"), Icons.Outlined.Face, Phase.Colour, "g:Skin", works = coloured) {
            listOf(p("Protection", "skin", 0.0), p("Evenness", "skin_even", 0.0), p("Skin hue", "skin_hue"), p("Hue range", "skin_range"))
        },
        Tool("film", tr("Film colour"), Icons.Outlined.FilterVintage, Phase.Colour, "g:Film") {
            listOf(p("Subtractive saturation", "film_sat", enabled = coloured), p("Colour density", "film_density", 0.0, enabled = coloured), p("Soft light", "soft_light", 0.0))
        },
        Tool("mixer", tr("Channel mixer"), Icons.Outlined.Tune, Phase.Colour, "g:Mixer", stacked = true,
            // A mask's mix still acts with black & white switched off by its eye.
            works = { if (Section.current() == Section.Masks) coloured() else !mono() }, hidden = { (0..2).filter { it != Picks.mixerRow }.flatMap(::mixer) }) {
            mixer(Picks.mixerRow)
        },
        // Its detail and grain, which the grade's tools do not have.
        Tool("maskdetail", tr("Presence and noise"), Icons.Outlined.Grain, Phase.Mask, "") { maskDetailParams() },
    )
}
