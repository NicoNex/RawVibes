package com.niconex.rawvibes

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AutoFixHigh
import androidx.compose.material.icons.outlined.Brush
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Colorize
import androidx.compose.material.icons.outlined.Contrast
import androidx.compose.material.icons.outlined.Flip
import androidx.compose.material.icons.outlined.Gradient
import androidx.compose.material.icons.outlined.RadioButtonChecked
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.InputChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.clickable
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** A change to the masks (`core/src/masks.rs`, `Edit`), as the editor reads it. */
fun maskEdit(e: Any) = Engine.cmd("mask", "edit" to e)

/** The core's mask icons (`Kind::icon`) as Material symbols. */
fun maskIcon(icon: String): ImageVector = when (icon) {
    "rawvibes-linear" -> Icons.Outlined.Gradient
    "rawvibes-radial" -> Icons.Outlined.RadioButtonChecked
    "rawvibes-brush" -> Icons.Outlined.Brush
    "rawvibes-tones" -> Icons.Outlined.Contrast
    "rawvibes-color" -> Icons.Outlined.Colorize
    else -> Icons.Outlined.AutoFixHigh
}

/** Whether the masks are being edited: their tab is the editor's, so the grade's sliders act on the selected mask. */
fun masking(): Boolean = Engine.s("tab").string == "masks"

/** The selected mask's own sliders: its amount, then those of the shape picked (brush, tones, colour, feather…). */
fun maskParams(): List<Param> {
    val f = { Engine.s("masks") }
    if (f()["selected"].isNull) return emptyList()
    val amount = Param(tr("Amount"), 0.0, 100.0, neutral = { 100.0 }, value = { f()["amount"].double }) { maskEdit(mapOf("Amount" to it)) }
    val brush = if (f()["kind"].string == "Brush") listOf(
        Param(tr("Size"), 5.0, 100.0, neutral = { Engine.constants["brushSize"].double }, value = { f()["brush"]["size"].double }) { maskEdit(mapOf("Brush" to listOf("Size", it))) },
        Param(tr("Feather"), 0.0, 100.0, neutral = { 60.0 }, value = { f()["brush"]["feather"].double }) { maskEdit(mapOf("Brush" to listOf("Feather", it))) },
        Param(tr("Flow"), 1.0, 100.0, neutral = { 100.0 }, value = { f()["brush"]["flow"].double }) { maskEdit(mapOf("Brush" to listOf("Flow", it))) },
    ) else emptyList()
    // The shape's fields that apply to it are those the editor sends.
    val fields = listOf(
        Triple("grow", "Expand or contract", -100.0 to 0.0), Triple("soft", "Feather", 0.0 to 0.0), Triple("low", "Darkest tone", 0.0 to 60.0),
        Triple("high", "Brightest tone", 0.0 to 100.0), Triple("range", "Range", 0.0 to 25.0), Triple("feather", "Feather", 0.0 to 50.0),
        Triple("opacity", "Opacity", 0.0 to 100.0),
    ).filter { f()[it.first].double != null }.map { (key, label, r) ->
        Param(tr(label), r.first, 100.0, neutral = { r.second }, value = { f()[key].double }) {
            maskEdit(mapOf("Field" to listOf(key.replaceFirstChar(Char::uppercase), it)))
        }
    }
    return listOf(amount) + brush + fields
}

/** The selected mask's detail and grain, which the grade's tools do not have. */
fun maskDetailParams(): List<Param> {
    val f = { Engine.s("masks") }
    if (f()["selected"].isNull) return emptyList()
    val detail = listOf(
        Triple("clarity", "Clarity", "Clarity"), Triple("sharpness", "Sharpness", "Sharpness"), Triple("dehaze", "Dehaze", "Dehaze"),
        Triple("noise", "Luminance noise", "Noise"), Triple("color_noise", "Colour noise", "ColorNoise"), Triple("defringe", "Defringe", "Defringe"),
    ).map { (key, label, field) ->
        Param(tr(label), if (key in listOf("clarity", "sharpness", "dehaze")) -100.0 else 0.0, 100.0, value = { f()["detail"][key].double }) {
            maskEdit(mapOf("Detail" to listOf(field, it)))
        }
    }.filter { Engine.s("raw").bool }
    val grain = Param(tr("Grain"), value = { f()["grain"].double }) { maskEdit(mapOf("Grain" to it)) }
    return detail + grain
}

/**
 * The masks (`MasksPage.swift`): the shapes to draw a new one with, the photo's masks, and the selected one's shapes.
 * `adjust` leaves this panel for the grade's tools, which then act on the selected mask.
 */
@Composable
fun MaskPanel(adjust: (() -> Unit)?) {
    val haptics = LocalHapticFeedback.current
    val f = Engine.s("masks")
    // The AI shapes are left out until the phone can run them.
    val kinds = Engine.constants["maskKinds"].array.filter { !it["ai"].bool }
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
        for (k in kinds) {
            val held = f["armedNew"].bool && f["armed"].string == k["key"].string
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = if (held) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHighest,
                modifier = Modifier.weight(1f).clip(RoundedCornerShape(14.dp)).clickable(role = Role.Button) {
                    haptics.performHapticFeedback(HapticFeedbackType.ContextClick)
                    maskEdit(mapOf("Arm" to listOf(k["key"], "New")))
                },
            ) {
                Column(Modifier.padding(vertical = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Icon(maskIcon(k["icon"].key), null, Modifier.size(22.dp))
                    Spacer(Modifier.height(2.dp))
                    Text(k["name"].string ?: "", style = MaterialTheme.typography.labelSmall, maxLines = 1, textAlign = TextAlign.Center)
                }
            }
        }
    }
    hint(f)?.let { Hint(it) }
    val list = f["list"].array
    if (list.isNotEmpty()) {
        LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 6.dp)) {
            items(list.size) { i ->
                val on = list[i]["on"].bool
                InputChip(
                    selected = f["selected"].int == i,
                    onClick = { haptics.performHapticFeedback(HapticFeedbackType.SegmentTick); maskEdit(mapOf("Select" to i)) },
                    label = { Text(list[i]["name"].string ?: "", maxLines = 1) },
                    leadingIcon = {
                        Icon(if (on) Icons.Outlined.Visibility else Icons.Outlined.VisibilityOff, if (on) tr("Switch off") else tr("Switch on"),
                            Modifier.size(18.dp).clickable { maskEdit(mapOf("On" to listOf(i, !on))) })
                    },
                    trailingIcon = {
                        Icon(Icons.Outlined.Close, tr("Delete"), Modifier.size(18.dp).clickable {
                            haptics.performHapticFeedback(HapticFeedbackType.Reject)
                            maskEdit(mapOf("Delete" to i))
                        })
                    },
                )
            }
        }
    }
    if (!f["selected"].isNull) {
        val part = f["part"].int ?: 0
        val shape = f["parts"][part]
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            TextButton({ maskEdit(mapOf("PartInvert" to listOf(part, !shape["invert"].bool))) }) { IconText(Icons.Outlined.Flip, tr("Invert")) }
            if (f["kind"].string == "Brush") {
                ChoiceRow(listOf(tr("Paint"), tr("Erase")), if (f["brush"]["erase"].bool) 1 else 0) { maskEdit(mapOf("Erase" to (it == 1))) }
            }
        }
        if (adjust != null) {
            FilledTonalButton(adjust, Modifier.fillMaxWidth()) { IconText(Icons.Outlined.Tune, tr("Adjust this mask")) }
        }
    }
}

private fun hint(f: kotlinx.serialization.json.JsonElement?): String? = when {
    f["armed"].string == "Linear" -> tr("Drag on the photo from where the mask acts to where it fades out.")
    f["armed"].string == "Radial" -> tr("Drag on the photo from the centre out.")
    f["armed"].string == "Color" -> tr("Tap the colour on the photo.")
    f["list"].array.isEmpty() -> tr("Edit only a part of the photo: pick a shape and draw it on the photo.")
    f["painting"].bool -> tr("Paint on the photo with one finger; two move and zoom it.")
    else -> null
}

/** On a phone, over the tool tray while the grade's tools act on a mask: which, and the way back to the whole photo. */
@Composable
fun MaskBanner(back: () -> Unit, done: () -> Unit) {
    val f = Engine.s("masks")
    Surface(color = MaterialTheme.colorScheme.secondaryContainer, shape = RoundedCornerShape(16.dp), modifier = Modifier.padding(horizontal = 12.dp)) {
        Row(Modifier.fillMaxWidth().padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(maskIcon(f["list"][f["selected"].int ?: 0]["icon"].key), null, Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
            Text(tr("Editing {}", f["name"].string ?: ""), style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f).clickable(onClick = back))
            TextButton(done) { Text(tr("Whole photo")) }
        }
    }
}
