package com.niconex.rawvibes

import android.os.Build
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CameraAlt
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Colorize
import androidx.compose.material.icons.outlined.RestartAlt
import androidx.compose.material.icons.outlined.ScreenRotationAlt
import androidx.compose.material.icons.outlined.Straighten
import androidx.compose.material3.AssistChip
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.InputChip
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.SliderState
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.ToggleButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.structuralEqualityPolicy
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.material3.Surface
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import java.util.Locale
import kotlin.math.pow

/** `v` as the slider shows it: its decimals and unit, a sign on a range across zero. */
fun Param.text(v: Double): String {
    val n = String.format(Locale.getDefault(), "%.${decimals}f", v)
    return (if (bipolar() && steps(v) > 0) "+$n" else n) + unit
}

/** `v` on the parameter's steps and inside its range. */
fun Param.snap(v: Double): Double = steps(v.coerceIn(min, max)) / 10.0.pow(decimals)

/**
 * A labelled slider for one parameter: its value, the track drawn from the resting value outwards on a range across zero,
 * and once moved a button that puts it back. Sends while dragging, once per step.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ParamSlider(param: Param, modifier: Modifier = Modifier, header: Boolean = true) {
    // Derived: a tick of another slider in the same state slot does not redraw this one.
    val value by remember(param) { derivedStateOf { param.current() } }
    val moved by remember(param) { derivedStateOf { param.moved() } }
    var dragging by remember(param) { mutableStateOf<Double?>(null) }
    val shown = dragging ?: value
    val haptics = LocalHapticFeedback.current
    val enabled = param.enabled()
    Column(modifier) {
        // Without its header where chips above name the slider and show its value.
        if (header) Row(Modifier.alpha(if (enabled) 1f else 0.38f), verticalAlignment = Alignment.CenterVertically) {
            Text(
                param.label,
                style = MaterialTheme.typography.labelLarge,
                color = if (dragging != null) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Text(
                param.text(shown),
                style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"),
                fontWeight = FontWeight.SemiBold,
                color = if (moved || dragging != null) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 8.dp, vertical = 6.dp),
            )
        }
        val range = param.min.toFloat()..param.max.toFloat()
        val state = remember(param) { SliderState(shown.toFloat(), 0, range) }
        // The editor's value, but where the finger has it while dragging.
        if (dragging == null && state.value != shown.toFloat()) state.value = shown.toFloat()
        Row(verticalAlignment = Alignment.CenterVertically) {
            Slider(
                state = state,
                onValueChange = { f: Float ->
                    state.value = f
                    val v = param.snap(f.toDouble())
                    if (v != dragging) {
                        haptics.slide(param, dragging ?: value, v)
                        dragging = v
                        if (v != value) param.send(v)
                    }
                },
                onValueChangeFinished = { dragging = null },
                enabled = enabled,
                track = { st -> if (param.bipolar()) SliderDefaults.CenteredTrack(st) else SliderDefaults.Track(st) },
                // At an end its handle is where a swipe goes back.
                modifier = Modifier.weight(1f).systemGestureExclusion().semantics { contentDescription = param.label },
            )
            // Its room is kept: the track must not change length under the finger.
            Box(Modifier.size(48.dp)) {
                androidx.compose.animation.AnimatedVisibility(enabled && moved, enter = fadeIn(), exit = fadeOut()) {
                    IconButton(felt(HapticFeedbackType.Confirm) { param.send(param.rest()) }) {
                        Icon(Icons.Outlined.RestartAlt, tr("Reset {}", param.label), tint = MaterialTheme.colorScheme.primary)
                    }
                }
            }
        }
    }
}

/** What a tool shows over its sliders: presets, modes and the buttons it acts with. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ToolExtras(tool: Tool, index: Int? = null) {
    val c = Engine.constants
    when (tool.id) {
        "wb" -> {
            val picking = Engine.s("picker").bool
            Row(verticalAlignment = Alignment.CenterVertically) {
                ChoiceRow(remember(c) { c["wbPresets"].strings }, part("develop", "wbRow").int ?: 0, Modifier.weight(1f)) { Engine.cmd("wbPreset", "i" to it) }
                IconToggleButton(picking, feltSwitch { Engine.cmd("pick", "on" to it) }) {
                    Icon(Icons.Outlined.Colorize, tr("Pick a neutral grey on the photo"))
                }
            }
            if (picking) Hint(tr("Tap something that should be neutral grey."))
        }
        "exposure" -> OutlinedButton(felt(HapticFeedbackType.Confirm) { Engine.cmd("cameraExposure") }) { IconText(Icons.Outlined.CameraAlt, tr("As in camera")) }
        "crop" -> {
            val crop = Engine.s("crop")
            Row(verticalAlignment = Alignment.CenterVertically) {
                ChoiceRow(c["ratios"].strings, crop["ratio"].int ?: 0, Modifier.weight(1f)) { Engine.cmd("cropRatio", "i" to it) }
                IconButton(felt { Engine.cmd("cropSwap") }, enabled = crop["swappable"].bool) {
                    Icon(Icons.Outlined.ScreenRotationAlt, tr("Swap orientation"))
                }
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ToggleButton(crop["levelling"].bool, feltSwitch { Engine.cmd("level", "on" to it) }) { IconText(Icons.Outlined.Straighten, tr("Level a line")) }
                OutlinedButton(felt(HapticFeedbackType.Reject) { Engine.cmd("cropReset") }) { IconText(Icons.Outlined.RestartAlt, tr("Reset")) }
            }
            if (crop["levelling"].bool) Hint(tr("Drag along a horizon or an edge."))
        }
        "lens" -> {
            LensProfile()
            if (part("develop", "lensProfile").bool) {
                SwitchRow(tr("The profile's lateral CA correction"), part("develop", "lensTca").bool) { Engine.cmd("lensTca", "on" to it) }
            }
            SwitchRow(tr("Automatic chromatic aberration"), part("develop", "caCorrect").bool) { Engine.cmd("caCorrect", "on" to it) }
        }
        "noise" -> {
            val ai = part("develop", "nrAi").bool
            ChoiceRow(listOf(tr("Classic"), tr("AI")), if (ai) 1 else 0) { Engine.cmd("nrAi", "on" to (it == 1)) }
            if (ai && part("develop", "aiBusy").bool) {
                androidx.compose.material3.LinearWavyProgressIndicator(
                    progress = { (Engine.s("develop")["aiFraction"].double ?: 0.0).toFloat() },
                    modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                )
            }
            part("develop", "aiMsg").string?.let { Hint(it) }
        }
        "deblur", "maskdetail" -> {
            AiStatus(part("develop", "deblur"), part("develop", "deblurReady").bool, "deblurModel")
            if (tool.id == "deblur") Hint(tr("For photos taken with a shaking camera, subjects that moved or focus that missed. To sharpen only a part, use the same sliders in a mask."))
        }
        "selective" -> Bands()
        "looks" -> Looks()
        "match" -> MatchPanel()
        "skin" -> {
            SwitchRow(tr("Show the skin found"), Engine.s("skinShow").bool) { Engine.cmd("skinShow", "on" to it) }
            Hint(tr("Wood and sand can share skin's hues: to leave them out, protect an AI mask of the skin instead. All it finds counts as skin, even under coloured light."))
            // On a phone it goes with its switch; the tablet's card is only scrolled past.
            if (index != null) DisposableEffect(Unit) { onDispose { if (Engine.s("skinShow").bool) Engine.cmd("skinShow", "on" to false) } }
        }
        "profile" -> {
            ChoiceRow(c["profileNames"].strings, Engine.s("profileIndex").int ?: 0) { Engine.cmd("profile", "profile" to c["profiles"][it]["key"]) }
            Engine.s("profileHint").string?.takeIf { it.isNotEmpty() }?.let { Hint(it) }
            HdrPreview()
        }
        "presets" -> Presets()
        "curves" -> {
            ChoiceRow(listOf("Luma", tr("Red"), tr("Green"), tr("Blue")), Picks.curve) { Picks.curve = it }
            CurveEditor(Picks.curve, (0..3).toList(), Modifier.padding(top = 8.dp))
        }
        "huecurves" -> {
            ChoiceRow(listOf(tr("Hue vs Hue"), tr("Hue vs Sat"), tr("Lum vs Sat")), Picks.hueCurve) { Picks.hueCurve = it }
            CurveEditor(4 + Picks.hueCurve, (4..6).toList(), Modifier.padding(top = 8.dp))
        }
        // A phone shows the wheel its chip picked; the tablet's card all four.
        "wheels" -> {
            val names = wheelNames.map { tr(it) }
            if (index != null) {
                Box(Modifier.fillMaxWidth().padding(vertical = 4.dp), contentAlignment = Alignment.Center) {
                    ColorWheel(index, names[index], Modifier.height(170.dp))
                }
            } else {
                for (row in listOf(0..1, 2..3)) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        for (i in row) {
                            Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                                Text(names[i], style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                ColorWheel(i, names[i], Modifier.fillMaxWidth().padding(8.dp))
                            }
                        }
                    }
                }
            }
            Hint(tr("Drag towards a colour to tint that range; double tap to reset."))
        }
        "mono" -> {
            SwitchRow(tr("Black & white"), Engine.s("mixerMono").bool) { Engine.cmd("mixerMono", "on" to it) }
            val mix = rememberParams(tool.params)
            if (mix.isNotEmpty()) MonoFilters(mix)
        }
        "mixer" -> {
            // The photo's: a mask has only its own mix.
            if (Section.current() != Section.Masks) PreserveLuminance()
            ChoiceRow(listOf(tr("Red"), tr("Green"), tr("Blue")), Picks.mixerRow) { Picks.mixerRow = it }
        }
        "grain" -> ChoiceRow(c["films"].strings, Engine.s("film").int ?: 0) { Engine.cmd("film", "i" to it) }
    }
}

/** What a tool shows under its sliders. */
@Composable
fun ToolNotes(tool: Tool) {
    if (tool.id == "mono" && Engine.s("mixerMono").bool) {
        PreserveLuminance()
        Hint(tr("Like a colour filter on black & white film: more red brightens skin and darkens skies."))
        Hint(tr("The tools that only change colours are off. To tone the photo, use the colour wheels or the red, green and blue curves."))
    }
}

/** One switch of the engine's, for the colour mix and for black & white. */
@Composable
private fun PreserveLuminance() =
    SwitchRow(tr("Preserve luminance"), !Engine.s("mixerFree").bool) { Engine.cmd("mixerFree", "on" to !it) }

/** The classic filters, the one whose weights `mix` has ringed: none once a slider has moved away from them. */
@Composable
private fun MonoFilters(mix: List<Param>) {
    val set by remember(mix) { derivedStateOf { monoFilters.firstOrNull { it.isSet(mix) } } }
    Row(Modifier.fillMaxWidth()) {
        for (f in monoFilters) {
            Swatch(Color(f.swatch), tr(f.name), f == set, Modifier.weight(1f)) { mix.forEachIndexed { i, p -> p.send(f.weight(i, p)) } }
        }
    }
}

/** The HDR preview's switch, and under it what the screen makes of it: why nothing gets brighter, when nothing does. */
@Composable
private fun HdrPreview() {
    val can = hdrScreen()
    val on = can && Engine.s("hdrPreview").bool
    val ratio = hdrRatio()
    // The screen takes a moment to brighten: not called out of room before then.
    var settled by remember { mutableStateOf(false) }
    LaunchedEffect(on) {
        settled = false
        delay(2000)
        settled = true
    }
    SwitchRow(tr("HDR preview"), on, enabled = can) { Engine.cmd("hdrPreview", "on" to it) }
    Hint(
        when {
            Build.VERSION.SDK_INT < 34 -> tr("Needs Android 14 or later. The HDR exports work all the same.")
            !can -> tr("This screen cannot show HDR in an app. The HDR exports work all the same.")
            !on || (ratio < 1.05f && !settled) -> tr("On an HDR screen, the brighter highlights the HDR exports carry")
            !Engine.s("raw").bool && (Engine.s("profileIndex").int ?: 0) == 0 -> tr("Only RAW and log photos have highlights brighter than white.")
            ratio < 1.05f -> tr("The screen has no room above white now: lower its brightness, or turn the battery saver off.")
            else -> tr("Highlights up to {}× brighter than white on this screen now.", String.format(Locale.getDefault(), "%.1f", minOf(ratio, Engine.hdrPeak())))
        },
    )
}

/** The eight hue bands as swatches. */
@Composable
private fun Bands() {
    val band = Engine.s("band").int ?: 0
    Row(Modifier.fillMaxWidth()) {
        Engine.constants["bands"].array.forEachIndexed { i, b ->
            Swatch(hex(b["swatch"].string), Engine.constants["bandNames"][i].string ?: "", i == band, Modifier.weight(1f)) { Engine.cmd("band", "i" to i) }
        }
    }
}

/** One colour among others to pick; the one picked is larger and ringed. `modifier` may narrow it: eight share a row. */
@Composable
fun Swatch(colour: Color, name: String, on: Boolean, modifier: Modifier = Modifier, pick: () -> Unit) {
    Box(
        modifier.size(48.dp).selectable(on, role = Role.RadioButton, onClick = felt(HapticFeedbackType.SegmentTick, pick)).semantics { contentDescription = name },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(if (on) 34.dp else 28.dp).border(if (on) 2.5.dp else 0.dp, MaterialTheme.colorScheme.onSurface, CircleShape).padding(4.dp).background(colour, CircleShape))
    }
}

/** An entry of a menu, which it closes (`close`); with `on` it is a switch: its tick, and the menu stays open. */
@Composable
fun MenuItem(
    label: String, icon: ImageVector, close: () -> Unit, enabled: Boolean = true, on: Boolean? = null,
    type: HapticFeedbackType = HapticFeedbackType.ContextClick, run: () -> Unit,
) = DropdownMenuItem(
    { Text(label) },
    felt(if (on == null) type else if (on) HapticFeedbackType.ToggleOff else HapticFeedbackType.ToggleOn) {
        if (on == null) close()
        run()
    },
    leadingIcon = { Icon(icon, null) },
    trailingIcon = { if (on == true) Icon(Icons.Outlined.Check, tr("On")) },
    enabled = enabled,
)

/** What a thumbnail is, in its corner: readable over one of any brightness; `accent` for what is to stand out. */
@Composable
fun ThumbBadge(text: String, modifier: Modifier, accent: Boolean = false) {
    val colors = MaterialTheme.colorScheme
    val back = if (accent) colors.primary else colors.surfaceContainerHighest.copy(alpha = 0.8f)
    Text(
        text,
        modifier.background(back, RoundedCornerShape(6.dp)).padding(horizontal = 5.dp),
        color = if (accent) colors.onPrimary else colors.onSurface,
        style = MaterialTheme.typography.labelSmall,
    )
}

/** Choices as a scrolling row of chips: few enough to see, too many for a segmented button. */
@Composable
fun ChoiceRow(names: List<String>, index: Int, modifier: Modifier = Modifier, pick: (Int) -> Unit) {
    LazyRow(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        itemsIndexed(names) { i, n ->
            FilterChip(
                selected = i == index,
                onClick = felt(HapticFeedbackType.SegmentTick) { pick(i) },
                label = { Text(n, maxLines = 1) },
            )
        }
    }
}

/** A few choices side by side, connected: what a phone has room to show at once. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Segments(names: List<String>, index: Int, modifier: Modifier = Modifier, pick: (Int) -> Unit) {
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween)) {
        names.forEachIndexed { i, name ->
            val tick = felt(HapticFeedbackType.SegmentTick) { pick(i) }
            ToggleButton(
                checked = i == index,
                onCheckedChange = { tick() },
                shapes = when (i) {
                    0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                    names.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                    else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                },
                modifier = Modifier.weight(1f),
            ) { Text(name, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
    }
}

/** The sliders `params` makes, made again only when what they depend on changes (the lens profile, the noise reduction's mode). */
@Composable
fun rememberParams(params: (() -> List<Param>)?): List<Param> {
    val made by remember(params) { derivedStateOf(structuralEqualityPolicy()) { params?.invoke().orEmpty() } }
    return made
}

/** Sliders on a phone: each a chip with its value, the one picked large under them. */
@Composable
fun ParamPicker(params: List<Param>, index: Int, select: (Int) -> Unit) {
    val at = index.coerceIn(0, maxOf(0, params.lastIndex))
    // Starts at the one picked: while the photo is grey, the film's is the last.
    if (params.size > 1) LazyRow(Modifier.padding(top = 4.dp), rememberLazyListState(at), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        itemsIndexed(params) { i, p ->
            FilterChip(
                selected = i == at,
                onClick = felt(HapticFeedbackType.SegmentTick) { select(i) },
                enabled = p.enabled(),
                // Derived: a tick of the slider redraws the one chip.
                label = {
                    val text by remember(p) { derivedStateOf { "${p.label}  ${p.text(p.current())}" } }
                    Text(text, maxLines = 1)
                },
            )
        }
    }
    params.getOrNull(at)?.let { ParamSlider(it, Modifier.padding(top = 4.dp), header = params.size == 1) }
}

/** A chip for something of the photo's (a LUT, a mask, a shape, a preset), with what takes it away. */
@Composable
fun RemovableChip(label: String, selected: Boolean, removes: String, remove: () -> Unit, leading: (@Composable () -> Unit)? = null, pick: () -> Unit) {
    InputChip(
        selected = selected,
        onClick = felt(HapticFeedbackType.SegmentTick, pick),
        label = { Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 140.dp)) },
        leadingIcon = leading,
        trailingIcon = { Icon(Icons.Outlined.Close, removes, Modifier.size(18.dp).clickable(role = Role.Button, onClick = felt(HapticFeedbackType.Reject, remove))) },
    )
}

/** What a LUT is exported as (`what`: the grade or LUT Lab's): the camera's formats and the editors'. */
@Composable
fun LutExports(what: String, before: () -> Unit = {}) {
    val luts = listOf(
        Triple(tr("33³ .cube · cameras and monitors"), "cube", 33), Triple(tr("65³ .cube · grading and editing"), "cube", 65),
        Triple(tr("Panasonic VLT · 17³ .vlt"), "vlt", 17), Triple(tr("HALD CLUT · 64³ .png"), "png", 64),
    )
    LazyRow(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        itemsIndexed(luts) { _, (name, format, size) ->
            AssistChip(felt(HapticFeedbackType.Confirm) {
                before()
                Engine.cmd("exportLut", "format" to format, "size" to size, "what" to what)
            }, { Text(name.substringBefore(" · ")) })
        }
    }
}

/** A button's icon and label, Material's spacing between them. */
@Composable
fun IconText(icon: ImageVector, text: String) {
    Icon(icon, null, Modifier.size(ButtonDefaults.IconSize))
    Spacer(Modifier.width(ButtonDefaults.IconSpacing))
    Text(text)
}

@Composable
fun SwitchRow(title: String, on: Boolean, enabled: Boolean = true, set: (Boolean) -> Unit) {
    val turn = feltSwitch(set)
    Row(
        Modifier.fillMaxWidth().clickable(enabled) { turn(!on) }.padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
        Switch(on, turn, enabled = enabled)
    }
}

@Composable
fun Hint(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(vertical = 4.dp))
}

/** A screen with one thing to do: an icon in an expressive shape, a title, what it is about, then its buttons. */
@Composable
fun Hero(shape: Shape, container: Color, content: Color, icon: ImageVector, title: String, body: String, actions: @Composable ColumnScope.() -> Unit) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(Modifier.widthIn(max = 420.dp).padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Surface(shape = shape, color = container, modifier = Modifier.size(128.dp)) {
                Box(contentAlignment = Alignment.Center) { Icon(icon, null, Modifier.size(54.dp), tint = content) }
            }
            Spacer(Modifier.height(28.dp))
            Text(title, style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
            Spacer(Modifier.height(12.dp))
            Text(body, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
            Spacer(Modifier.height(32.dp))
            Column(verticalArrangement = Arrangement.spacedBy(12.dp), content = actions)
        }
    }
}

/** `#rrggbb` as a colour; grey when missing. */
fun hex(s: String?): Color = runCatching { Color(android.graphics.Color.parseColor(s)) }.getOrDefault(Color.Gray)
