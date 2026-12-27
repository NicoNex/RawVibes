package com.niconex.rawvibes

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AccountBox
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AddCircleOutline
import androidx.compose.material.icons.outlined.AutoFixHigh
import androidx.compose.material.icons.outlined.Brush
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Cloud
import androidx.compose.material.icons.outlined.Colorize
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Contrast
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.Flip
import androidx.compose.material.icons.outlined.Gradient
import androidx.compose.material.icons.outlined.JoinInner
import androidx.compose.material.icons.outlined.Landscape
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.People
import androidx.compose.material.icons.outlined.RadioButtonChecked
import androidx.compose.material.icons.outlined.RemoveCircleOutline
import androidx.compose.material.icons.outlined.RestartAlt
import androidx.compose.material.icons.outlined.Visibility
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.AssistChip
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalIconToggleButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.JsonElement

/** A change to the masks (`core/src/masks.rs`, `Edit`), as the editor reads it. */
fun maskEdit(e: Any) = Engine.cmd("mask", "edit" to e)

/** The core's mask icons (`Kind::icon`) as Material symbols. */
fun maskIcon(icon: String): ImageVector = when (icon) {
    "rawvibes-linear" -> Icons.Outlined.Gradient
    "rawvibes-radial" -> Icons.Outlined.RadioButtonChecked
    "rawvibes-brush" -> Icons.Outlined.Brush
    "rawvibes-tones" -> Icons.Outlined.Contrast
    "rawvibes-color" -> Icons.Outlined.Colorize
    "rawvibes-sky" -> Icons.Outlined.Cloud
    "rawvibes-background" -> Icons.Outlined.Landscape
    "rawvibes-people" -> Icons.Outlined.People
    "rawvibes-subject" -> Icons.Outlined.AccountBox
    "list-add" -> Icons.Outlined.AddCircleOutline
    "rawvibes-subtract" -> Icons.Outlined.RemoveCircleOutline
    "rawvibes-intersect" -> Icons.Outlined.JoinInner
    else -> Icons.Outlined.AutoFixHigh
}

/** The selected mask's own sliders: its amount, then those of the shape picked (brush, tones, colour, feather…). */
fun maskParams(): List<Param> {
    val f = { Engine.s("masks") }
    if (f()["selected"].isNull) return emptyList()
    val amount = Param(tr("Amount"), 0.0, 100.0, neutral = { 100.0 }, value = { f()["amount"].double }) { maskEdit(mapOf("Amount" to it)) }
    val brush = if (f()["kind"].string == "Brush") listOf(
        Param(tr("Size"), 5.0, 100.0, neutral = { Engine.constants["brushSize"].double }, value = { f()["brush"]["size"].double }) { maskEdit(mapOf("Brush" to listOf("Size", it))) },
        Param(tr("Feather"), 0.0, 100.0, neutral = { 60.0 }, key = "brush", value = { f()["brush"]["feather"].double }) { maskEdit(mapOf("Brush" to listOf("Feather", it))) },
        Param(tr("Flow"), 1.0, 100.0, neutral = { 100.0 }, value = { f()["brush"]["flow"].double }) { maskEdit(mapOf("Brush" to listOf("Flow", it))) },
    ) + (if (f()["brush"]["follow"].bool) listOf(
        Param(tr("Edge sensitivity"), 1.0, 100.0, neutral = { 50.0 }, value = { f()["brush"]["edges"].double }) { maskEdit(mapOf("Brush" to listOf("Edges", it))) },
    ) else emptyList()) else emptyList()
    // The shape's fields that apply to it are those the editor sends.
    val fields = listOf(
        Triple("grow", "Expand or contract", -100.0 to 0.0), Triple("soft", "Feather", 0.0 to 0.0), Triple("low", "Darkest tone", 0.0 to 60.0),
        Triple("high", "Brightest tone", 0.0 to 100.0), Triple("range", "Range", 0.0 to 25.0), Triple("feather", "Feather", 0.0 to 50.0),
        Triple("opacity", "Opacity", 0.0 to 100.0),
    ).filter { f()[it.first].double != null }.map { (key, label, r) ->
        Param(tr(label), r.first, 100.0, neutral = { r.second }, key = key, value = { f()[key].double }) {
            maskEdit(mapOf("Field" to listOf(key.replaceFirstChar(Char::uppercase), it)))
        }
    }
    return listOf(amount) + brush + fields
}

/** The selected mask's detail (of a RAW) and grain, which the grade's tools do not have. */
fun maskDetailParams(): List<Param> {
    val f = { Engine.s("masks") }
    if (f()["selected"].isNull) return emptyList()
    fun detail(key: String, label: String, field: String, from: Double) =
        Param(tr(label), from, 100.0, value = { f()["detail"][key].double }) { maskEdit(mapOf("Detail" to listOf(field, it))) }
    val raw = if (Engine.s("raw").bool) listOf(
        detail("clarity", "Clarity", "Clarity", -100.0), detail("sharpness", "Sharpness", "Sharpness", -100.0), detail("dehaze", "Dehaze", "Dehaze", -100.0),
        detail("deblur_motion", "Motion blur", "DeblurMotion", 0.0), detail("deblur_focus", "Out of focus", "DeblurFocus", 0.0),
        detail("noise", "Luminance noise", "Noise", 0.0), detail("color_noise", "Colour noise", "ColorNoise", 0.0), detail("defringe", "Defringe", "Defringe", 0.0),
    ) else emptyList()
    return raw + Param(tr("Grain"), value = { f()["grain"].double }) { maskEdit(mapOf("Grain" to it)) }
}

/**
 * The Masks tab on a phone (`MasksPage.swift`): the photo's masks and, for the one selected, either its shape or what it
 * changes (`tools`: the grade's, which act on it). With none, or on "+", the shapes to draw a new one with.
 */
@Composable
fun MasksTray(inset: Modifier, tools: @Composable () -> Unit) {
    val f = Engine.s("masks")
    // Another mask in the list, or another one selected: the new one is made.
    var adding by remember(f["list"].array.size, f["selected"].int) { mutableStateOf(false) }
    var adjust by rememberSaveable { mutableStateOf(false) }
    val picked = !f["selected"].isNull
    if (f["list"].array.isNotEmpty()) MaskList(inset, adding || !picked) {
        // Closed with a shape armed: put down, or the next touch would draw it.
        if (adding && f["armedNew"].bool) maskEdit(mapOf("Arm" to listOf(f["armed"], "New")))
        adding = !adding
    }
    Column(inset) { AiStatus(f["ai"], "maskModel") }
    if (adding || !picked) {
        Column(inset.padding(bottom = 12.dp)) {
            MaskKinds()
            MaskHint()
        }
    } else {
        Segments(listOf(tr("Shape"), tr("Adjustments")), if (adjust) 1 else 0, inset.padding(vertical = 4.dp)) { adjust = it == 1 }
        if (adjust) tools() else Column(inset.padding(bottom = 12.dp)) {
            MaskShape()
            var index by remember(f["selected"].int, f["part"].int) { mutableIntStateOf(0) }
            ParamPicker(rememberParams(::maskParams), index) { index = it }
            MaskHint()
        }
    }
}

/** The Masks tab on a tablet: the same, all in sight; the tools are cards under it. */
@Composable
fun MasksPanel() {
    val f = Engine.s("masks")
    Column {
        MaskKinds()
        AiStatus(f["ai"], "maskModel")
        MaskHint()
        if (f["list"].array.isNotEmpty()) MaskList(Modifier, false, null)
        if (!f["selected"].isNull) {
            MaskShape()
            rememberParams(::maskParams).forEach { ParamSlider(it) }
        }
    }
}

/** The shapes to draw a new mask with; the one held is armed. */
@Composable
private fun MaskKinds() {
    val haptics = LocalHapticFeedback.current
    val f = Engine.s("masks")
    val concepts = Engine.constants["maskAi"].array
    val main = Engine.constants["maskAiMain"].int ?: 0
    var more by remember { mutableStateOf(false) }
    fun arm(k: JsonElement) {
        haptics.performHapticFeedback(HapticFeedbackType.ContextClick)
        maskEdit(mapOf("Arm" to listOf(k["key"], "New")))
    }
    @Composable
    fun RowScope.Kind(k: JsonElement) = KindTile(k["name"].string ?: "", maskIcon(k["icon"].key), k["ai"].bool, f["armedNew"].bool && f["armed"] == k["key"], Modifier.weight(1f)) { arm(k) }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { Engine.constants["maskKinds"].array.forEach { Kind(it) } }
        // What AI finds, as wide: the last tile has the rest.
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            concepts.take(main).forEach { Kind(it) }
            Box(Modifier.weight(1f)) {
                KindTile(tr("More"), Icons.Outlined.AutoFixHigh, true, more, Modifier.fillMaxWidth()) { more = true }
                DropdownMenu(more, { more = false }) {
                    for (k in concepts.drop(main)) DropdownMenuItem({ Text(k["name"].string ?: "") }, { more = false; arm(k) })
                }
            }
        }
    }
}

/** A shape to make a mask with: its icon over its name, in the tertiary colour if AI finds it. */
@Composable
private fun KindTile(name: String, icon: ImageVector, ai: Boolean, held: Boolean, modifier: Modifier, pick: () -> Unit) {
    val colours = MaterialTheme.colorScheme
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = if (held) colours.primaryContainer else colours.surfaceContainerHighest,
        modifier = modifier.clip(RoundedCornerShape(14.dp)).selectable(held, role = Role.Button, onClick = pick),
    ) {
        Column(Modifier.padding(vertical = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(icon, null, Modifier.size(22.dp), tint = if (ai && !held) colours.tertiary else LocalContentColor.current)
            Spacer(Modifier.height(2.dp))
            Text(name, style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
        }
    }
}

/** The photo's masks as chips, "+" before them (`add`; `adding`: it is open), and after them what else the selected one can do. */
@Composable
private fun MaskList(modifier: Modifier, adding: Boolean, add: (() -> Unit)?) {
    val f = Engine.s("masks")
    val list = f["list"].array
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (add != null) FilledTonalIconToggleButton(adding, feltSwitch { add() }) { Icon(if (adding) Icons.Outlined.Close else Icons.Outlined.Add, tr("New mask")) }
        LazyRow(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(list.size) { i ->
                val on = list[i]["on"].bool
                RemovableChip(
                    list[i]["name"].string ?: "", f["selected"].int == i, tr("Delete"), { maskEdit(mapOf("Delete" to i)) },
                    leading = {
                        Icon(if (on) Icons.Outlined.Visibility else Icons.Outlined.VisibilityOff, if (on) tr("Switch off") else tr("Switch on"),
                            Modifier.size(18.dp).clickable(role = Role.Button, onClick = felt { maskEdit(mapOf("On" to listOf(i, !on))) }))
                    },
                ) { maskEdit(mapOf("Select" to i)) }
            }
        }
        MaskMenu(f)
    }
}

/** The selected mask's name and copy, and how the masks show on the photo. */
@Composable
private fun MaskMenu(f: JsonElement?) {
    var open by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    val selected = f["selected"].int
    if (renaming) NameDialog(tr("Rename"), tr("Mask name"), f["name"].string ?: "", { renaming = false }) {
        maskEdit(mapOf("Rename" to it))
        renaming = false
    }
    Box {
        IconButton({ open = true }) { Icon(Icons.Outlined.MoreVert, tr("More")) }
        DropdownMenu(open, { open = false }) {
            if (selected != null) {
                DropdownMenuItem({ Text(tr("Rename")) }, { open = false; renaming = true }, leadingIcon = { Icon(Icons.Outlined.Edit, null) })
                DropdownMenuItem({ Text(tr("Duplicate")) }, felt(HapticFeedbackType.Confirm) { open = false; maskEdit(mapOf("Duplicate" to selected)) }, leadingIcon = { Icon(Icons.Outlined.ContentCopy, null) })
                DropdownMenuItem({ Text(tr("Reset the adjustments")) }, felt(HapticFeedbackType.Reject) { open = false; maskEdit("ResetAdjust") }, leadingIcon = { Icon(Icons.Outlined.RestartAlt, null) })
                HorizontalDivider()
            }
            val show = f["show"].bool
            DropdownMenuItem({ Text(tr("Overlay on the photo")) }, felt { maskEdit(mapOf("Show" to !show)) },
                leadingIcon = { Icon(if (show) Icons.Outlined.Visibility else Icons.Outlined.VisibilityOff, null) },
                trailingIcon = { if (show) Icon(Icons.Outlined.Check, tr("On")) })
            Row(Modifier.padding(horizontal = 8.dp)) {
                val names = listOf("Red overlay", "Green overlay", "Blue overlay", "White overlay")
                Engine.constants["maskTints"].strings.forEachIndexed { i, colour ->
                    val on = f["tint"].int == i
                    Box(
                        Modifier.size(48.dp).selectable(on, role = Role.RadioButton, onClick = felt(HapticFeedbackType.SegmentTick) { maskEdit(mapOf("Tint" to i)) })
                            .semantics { contentDescription = tr(names.getOrElse(i) { "" }) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Box(Modifier.size(if (on) 30.dp else 22.dp).border(if (on) 2.dp else 0.dp, MaterialTheme.colorScheme.onSurface, CircleShape).padding(4.dp).background(hex(colour), CircleShape))
                    }
                }
            }
        }
    }
}

/** The selected mask's shapes: which one, how it combines with those before it, one more, and the brush's own. */
@Composable
private fun MaskShape() {
    val f = Engine.s("masks")
    val parts = f["parts"].array
    val part = f["part"].int ?: 0
    if (parts.size > 1) LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(parts.size) { i ->
            val e = parts[i]
            RemovableChip(
                e["name"].string ?: "", i == part, tr("Remove from the mask"), { maskEdit(mapOf("PartRemove" to i)) },
                leading = {
                    // The first shape starts the mask; each after it says how it combines: a tap changes it.
                    if (i == 0) Icon(maskIcon(e["icon"].key), null, Modifier.size(18.dp))
                    else Icon(maskIcon(e["modeIcon"].key), e["modeName"].string, Modifier.size(18.dp).clickable(role = Role.Button, onClick = felt(HapticFeedbackType.SegmentTick) { maskEdit(mapOf("PartMode" to listOf(i, e["modeNext"]))) }))
                },
            ) { maskEdit(mapOf("Part" to i)) }
        }
    }
    val brush = f["brush"]
    val painting = f["kind"].string == "Brush"
    if (painting) Segments(listOf(tr("Paint"), tr("Erase")), if (brush["erase"].bool) 1 else 0, Modifier.padding(vertical = 4.dp)) { maskEdit(mapOf("Erase" to (it == 1))) }
    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        item {
            val on = parts.getOrNull(part)["invert"].bool
            FilterChip(on, felt { maskEdit(mapOf("PartInvert" to listOf(part, !on))) }, { Text(tr("Invert")) }, leadingIcon = { Icon(Icons.Outlined.Flip, null, Modifier.size(18.dp)) })
        }
        if (painting) {
            item { FilterChip(brush["follow"].bool, felt { maskEdit(mapOf("Follow" to !brush["follow"].bool)) }, { Text(tr("Follow edges")) }) }
            item { AssistChip(felt(HapticFeedbackType.Reject) { maskEdit("ClearBrush") }, { Text(tr("Clear strokes")) }) }
        }
        if (f["kind"].string == "Color") item {
            FilterChip(f["armedPick"].bool, felt { maskEdit(mapOf("Arm" to listOf("Color", "Replace"))) }, { Text(tr("Pick another colour")) }, leadingIcon = { Icon(Icons.Outlined.Colorize, null, Modifier.size(18.dp)) })
        }
        items(Engine.constants["maskModes"].array) { Combine(it) }
    }
}

/** One more shape for the mask, combined by `mode` with those it has: a menu of the shapes. */
@Composable
private fun Combine(mode: JsonElement) {
    var open by remember { mutableStateOf(false) }
    Box {
        AssistChip({ open = true }, { Text(mode["name"].string ?: "") }, leadingIcon = { Icon(maskIcon(mode["icon"].key), null, Modifier.size(18.dp)) })
        DropdownMenu(open, { open = false }) {
            for (k in Engine.constants["maskKinds"].array + Engine.constants["maskAi"].array) {
                DropdownMenuItem({ Text(k["name"].string ?: "") }, felt {
                    open = false
                    maskEdit(mapOf("Arm" to listOf(k["key"], mapOf("Part" to mode["key"]))))
                }, leadingIcon = { Icon(maskIcon(k["icon"].key), null) })
            }
        }
    }
}

/** What to do on the photo now, if anything. */
@Composable
private fun MaskHint() {
    val f = Engine.s("masks")
    val text = when {
        f["armed"].string == "Linear" -> tr("Drag on the photo from where the mask acts to where it fades out.")
        f["armed"].string == "Radial" -> tr("Drag on the photo from the centre out.")
        f["armed"].string == "Color" -> tr("Tap the colour on the photo.")
        f["list"].array.isEmpty() -> tr("Edit only a part of the photo: pick a shape and draw it on the photo.")
        f["painting"].bool -> tr("Paint on the photo with one finger; two move and zoom it.")
        else -> return
    }
    Hint(text)
}
