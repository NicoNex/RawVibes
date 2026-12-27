package com.niconex.rawvibes

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ArrowDownward
import androidx.compose.material.icons.outlined.ArrowUpward
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.FileOpen
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.SwapHoriz
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.JsonElement

/**
 * LUT Lab (`LutLab.swift`): LUTs, the current grade and profile conversions, chained or mixed into one LUT for another
 * camera or profile (a Fujifilm F-Log LUT for V-Log, say), then exported.
 */
@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun LabPanel() {
    val haptics = LocalHapticFeedback.current
    val layers = Engine.s("lab").array
    val profiles = Engine.constants["profiles"].array
    val names = Engine.constants["profileNames"].strings
    fun add(kind: String) {
        haptics.performHapticFeedback(HapticFeedbackType.ContextClick)
        Engine.cmd("layerAdd", "which" to "lab", "kind" to kind)
    }
    if (layers.isEmpty()) {
        Hint(tr("To convert a LUT from one profile to another: 1) add the LUT, 2) check which profile it was made for, 3) choose the signal you will use the result on, 4) export."))
    }
    // Three steps, top to bottom, as on the desktop: what goes in, what it is for, the file.
    Text(tr("1 · Layers"), style = MaterialTheme.typography.labelLarge)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(vertical = 4.dp)) {
        AssistChip(felt { add("file") }, { Text(tr("LUT from file…")) }, leadingIcon = { Icon(Icons.Outlined.FileOpen, null) })
        AssistChip(felt { add("grade") }, { Text(tr("Current grade")) }, leadingIcon = { Icon(Icons.Outlined.Palette, null) })
        AssistChip(felt { add("convert") }, { Text(tr("Profile conversion")) }, leadingIcon = { Icon(Icons.Outlined.SwapHoriz, null) })
    }
    layers.forEachIndexed { i, l -> key(i) { LayerCard(l, i, layers.size, names, profiles) } }
    if (layers.isNotEmpty()) {
        Spacer(Modifier.height(8.dp))
        Text(tr("2 · I will use the final LUT on"), style = MaterialTheme.typography.labelLarge)
        ChoiceRow(names, profiles.indexOfFirst { it["key"] == Engine.s("labInput") }.coerceAtLeast(0), Modifier.padding(top = 4.dp)) {
            Engine.cmd("labInput", "profile" to profiles[it]["key"])
        }
        BlendPicker("labBlend", layers.size)
        Engine.s("labSummary").string?.takeIf { it.isNotEmpty() }?.let { Hint(it) }
        Spacer(Modifier.height(8.dp))
        Text(tr("3 · Export"), style = MaterialTheme.typography.labelLarge)
        LutExports("lab")
    }
}

/** How `count` layers combine, chained or mixed (`which`: the command and the state's key), with what it means. */
@Composable
fun BlendPicker(which: String, count: Int) {
    val mix = Engine.s(which).string == "Mix"
    if (count < 2 && !mix) return
    Segments(listOf(tr("Chain"), tr("Mix")), if (mix) 1 else 0, Modifier.padding(top = 8.dp)) { Engine.cmd(which, "blend" to if (it == 1) "Mix" else "Chain") }
    Engine.constants["blendHint"][if (mix) 1 else 0].string?.let { Hint(it) }
}

/** One layer (`LayerRow.swift`): on or off, its intensity, the profile it was made for (or converts to), its place. */
@Composable
private fun LayerCard(l: JsonElement, i: Int, count: Int, names: List<String>, profiles: List<JsonElement>) {
    fun send(name: String, vararg args: Pair<String, Any?>) = Engine.cmd(name, "which" to "lab", "i" to i, *args)
    val kind = l["kind"].string
    val on = l["on"].bool
    Surface(shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.surfaceContainerHigh, modifier = Modifier.fillMaxWidth().padding(top = 8.dp)) {
        Column(Modifier.padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Switch(on, feltSwitch { send("layerOn", "on" to it) })
                Spacer(Modifier.width(10.dp))
                Text(l["badge"].string ?: "", style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary)
                Spacer(Modifier.width(6.dp))
                Text(l["title"].string ?: "", maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                IconButton(felt(HapticFeedbackType.SegmentTick) { send("layerMove", "up" to true) }, enabled = i > 0) { Icon(Icons.Outlined.ArrowUpward, tr("Move up")) }
                IconButton(felt(HapticFeedbackType.SegmentTick) { send("layerMove", "up" to false) }, enabled = i < count - 1) { Icon(Icons.Outlined.ArrowDownward, tr("Move down")) }
                IconButton(felt(HapticFeedbackType.Reject) { send("layerRemove") }) { Icon(Icons.Outlined.Delete, tr("Remove")) }
            }
            Column(Modifier.padding(end = 8.dp).alpha(if (on) 1f else 0.5f)) {
                if (kind != "convert") {
                    ParamSlider(Param(tr("Intensity"), 0.0, 100.0, unit = "%", neutral = { 100.0 }, value = { Engine.s("lab")[i]["intensity"].double }) {
                        send("layerIntensity", "v" to it)
                    })
                }
                if (kind == "grade") {
                    Hint(tr("Input: {}", Engine.s("sourceProfileName").string ?: ""))
                } else {
                    Text(if (kind == "convert") tr("Convert the signal to") else tr("This LUT was made for:"), style = MaterialTheme.typography.labelMedium)
                    ChoiceRow(names, l["inputIndex"].int ?: 0, Modifier.padding(top = 4.dp)) { send("layerProfile", "profile" to profiles[it]["key"]) }
                }
            }
        }
    }
}
