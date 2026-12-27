package com.niconex.rawvibes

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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CameraAlt
import androidx.compose.material.icons.outlined.Colorize
import androidx.compose.material.icons.outlined.RestartAlt
import androidx.compose.material.icons.outlined.ScreenRotationAlt
import androidx.compose.material.icons.outlined.Straighten
import androidx.compose.material3.ButtonDefaults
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
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.material3.Surface
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.util.Locale
import kotlin.math.pow
import kotlin.math.roundToLong

/** `v` as the slider shows it: its decimals and unit, a sign on a range across zero. */
fun Param.text(v: Double): String {
    val n = String.format(Locale.getDefault(), "%.${decimals}f", v)
    return (if (bipolar() && v > 0) "+$n" else n) + unit
}

/** `v` on the parameter's steps and inside its range. */
fun Param.snap(v: Double): Double {
    val step = 10.0.pow(-decimals)
    return ((v.coerceIn(min, max) / step).roundToLong() * step)
}

/**
 * A labelled slider for one parameter: its value (tap to reset when moved), and the track drawn from the resting value
 * outwards on a range across zero. Sends while dragging, once per step.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ParamSlider(param: Param, modifier: Modifier = Modifier, enabled: Boolean = true, header: Boolean = true) {
    // Derived: a tick of another slider in the same state slot does not redraw this one.
    val value by remember(param) { derivedStateOf { param.current() } }
    val moved by remember(param) { derivedStateOf { param.moved() } }
    var dragging by remember(param.label) { mutableStateOf<Double?>(null) }
    val shown = dragging ?: value
    val haptics = LocalHapticFeedback.current
    Column(modifier) {
        // Without its header where chips above name the slider and show its value.
        if (header) Row(verticalAlignment = Alignment.CenterVertically) {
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
                modifier = Modifier
                    .clickable(enabled = enabled && moved, onClickLabel = tr("Reset")) {
                        haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                        param.send(param.rest())
                    }
                    .padding(horizontal = 8.dp, vertical = 6.dp),
            )
        }
        val range = param.min.toFloat()..param.max.toFloat()
        val state = remember(param.label, range) { SliderState(shown.toFloat(), 0, range) }
        // The editor's value, but where the finger has it while dragging.
        if (dragging == null && state.value != shown.toFloat()) state.value = shown.toFloat()
        Slider(
            state = state,
            onValueChange = { f: Float ->
                state.value = f
                val v = param.snap(f.toDouble())
                if (v != dragging) {
                    if (param.crossesRest(dragging ?: value, v)) haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                    dragging = v
                    if (v != value) param.send(v)
                }
            },
            onValueChangeFinished = { dragging = null },
            enabled = enabled,
            track = { st -> if (param.bipolar()) SliderDefaults.CenteredTrack(st) else SliderDefaults.Track(st) },
            modifier = Modifier.semantics { contentDescription = param.label },
        )
    }
}

/** What a tool shows over its sliders: presets, modes and the buttons it acts with. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ToolExtras(tool: Tool, index: Int? = null, adjust: (() -> Unit)? = null) {
    val c = Engine.constants
    when (tool.id) {
        "wb" -> {
            val dev = Engine.s("develop")
            val picking = Engine.s("picker").bool
            Row(verticalAlignment = Alignment.CenterVertically) {
                ChoiceRow(c["wbPresets"].strings, dev["wbRow"].int ?: 0, Modifier.weight(1f)) { Engine.cmd("wbPreset", "i" to it) }
                IconToggleButton(picking, { Engine.cmd("pick", "on" to it) }) {
                    Icon(Icons.Outlined.Colorize, tr("Pick a neutral grey on the photo"))
                }
            }
            if (picking) Hint(tr("Tap something that should be neutral grey."))
        }
        "exposure" -> OutlinedButton({ Engine.cmd("cameraExposure") }) { IconText(Icons.Outlined.CameraAlt, tr("As in camera")) }
        "crop" -> {
            val crop = Engine.s("crop")
            Row(verticalAlignment = Alignment.CenterVertically) {
                ChoiceRow(c["ratios"].strings, crop["ratio"].int ?: 0, Modifier.weight(1f)) { Engine.cmd("cropRatio", "i" to it) }
                IconButton({ Engine.cmd("cropSwap") }, enabled = crop["swappable"].bool) {
                    Icon(Icons.Outlined.ScreenRotationAlt, tr("Swap orientation"))
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                ToggleButton(crop["levelling"].bool, { Engine.cmd("level", "on" to it) }) { IconText(Icons.Outlined.Straighten, tr("Level a line")) }
                OutlinedButton({ Engine.cmd("cropReset") }) { IconText(Icons.Outlined.RestartAlt, tr("Reset")) }
            }
            if (crop["levelling"].bool) Hint(tr("Drag along a horizon or an edge."))
        }
        "lens" -> {
            val dev = Engine.s("develop")
            Hint(dev["lensStatus"].string?.takeIf { it.isNotEmpty() }?.let { tr("Profile") + ": " + it } ?: tr("No lens profile"))
            SwitchRow(tr("Automatic chromatic aberration"), dev["caCorrect"].bool) { Engine.cmd("caCorrect", "on" to it) }
        }
        "noise" -> {
            val dev = Engine.s("develop")
            val ai = dev["nrAi"].bool
            ChoiceRow(listOf(tr("Classic"), tr("AI")), if (ai) 1 else 0) { Engine.cmd("nrAi", "on" to (it == 1)) }
            if (ai && dev["aiBusy"].bool) {
                androidx.compose.material3.LinearWavyProgressIndicator(
                    progress = { (dev["aiFraction"].double ?: 0.0).toFloat() },
                    modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                )
            }
            dev["aiMsg"].string?.let { Hint(it) }
        }
        "selective" -> Bands()
        "looks" -> Looks()
        "lab" -> LabPanel()
        "profile" -> {
            ChoiceRow(c["profileNames"].strings, Engine.s("profileIndex").int ?: 0) { Engine.cmd("profile", "profile" to c["profiles"][it]["key"]) }
            Engine.s("profileHint").string?.takeIf { it.isNotEmpty() }?.let { Hint(it) }
        }
        "masks" -> MaskPanel(adjust)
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
            val names = listOf(tr("Shadows"), tr("Midtones"), tr("Highlights"), tr("Global"))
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
        "mixer" -> {
            val mono = Engine.s("mixerMono").bool
            SwitchRow(tr("Black & white"), mono) { Engine.cmd("mixerMono", "on" to it) }
            SwitchRow(tr("Preserve luminance"), !Engine.s("mixerFree").bool) { Engine.cmd("mixerFree", "on" to !it) }
            if (!mono) ChoiceRow(listOf(tr("Red"), tr("Green"), tr("Blue")), Picks.mixerRow) { Picks.mixerRow = it }
        }
        "grain" -> ChoiceRow(c["films"].strings, Engine.s("film").int ?: 0) { Engine.cmd("film", "i" to it) }
    }
}

/** The eight hue bands as swatches; the one picked ringed, its name under them. */
@Composable
private fun Bands() {
    val band = Engine.s("band").int ?: 0
    val bands = Engine.constants["bands"]
    val haptics = LocalHapticFeedback.current
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
        for (i in 0 until 8) {
            val name = Engine.constants["bandNames"][i].string ?: ""
            Box(
                Modifier
                    .size(48.dp)
                    .clickable(onClickLabel = name) {
                        haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                        Engine.cmd("band", "i" to i)
                    }
                    .semantics { contentDescription = name; selected = i == band },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier
                        .size(if (i == band) 34.dp else 28.dp)
                        .border(if (i == band) 2.5.dp else 0.dp, MaterialTheme.colorScheme.onSurface, CircleShape)
                        .padding(4.dp)
                        .background(hex(bands[i]["swatch"].string), CircleShape),
                )
            }
        }
    }
}

/** Choices as a scrolling row of chips: few enough to see, too many for a segmented button. */
@Composable
fun ChoiceRow(names: List<String>, index: Int, modifier: Modifier = Modifier, pick: (Int) -> Unit) {
    val haptics = LocalHapticFeedback.current
    LazyRow(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        itemsIndexed(names) { i, n ->
            FilterChip(
                selected = i == index,
                onClick = { haptics.performHapticFeedback(HapticFeedbackType.SegmentTick); pick(i) },
                label = { Text(n, maxLines = 1) },
            )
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
fun SwitchRow(title: String, on: Boolean, set: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable { set(!on) }.padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
        Switch(on, set)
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
