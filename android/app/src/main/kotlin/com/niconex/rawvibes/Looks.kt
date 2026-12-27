package com.niconex.rawvibes

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.CreateNewFolder
import androidx.compose.material.icons.outlined.FileOpen
import androidx.compose.material.icons.outlined.SaveAlt
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedIconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.TextButton
import kotlinx.serialization.json.JsonElement
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * The LUTs, as Snapseed's looks: the folder's LUTs in a strip of the photo graded with each; a tap previews one, a second
 * tap adds it. The ones added are chips over the strip (their intensities are the tool's sliders).
 */
@Composable
fun Looks() {
    val haptics = LocalHapticFeedback.current
    // The browser renders the cards' previews only while it is open.
    DisposableEffect(Unit) {
        Engine.cmd("browse", "on" to true)
        onDispose {
            Engine.cmd("browse", "on" to false)
            // The field goes with the tool: what it looked for too.
            Engine.cmd("search", "text" to "")
        }
    }
    val looks = Engine.s("looks").array
    if (looks.isNotEmpty()) {
        LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(looks.size) { i ->
                RemovableChip(looks[i]["title"].string ?: "", looks[i]["on"].bool, tr("Remove"), { Engine.cmd("layerRemove", "which" to "look", "i" to i) }) {
                    Engine.cmd("layerOn", "which" to "look", "i" to i, "on" to !looks[i]["on"].bool)
                }
            }
        }
        BlendPicker("lookBlend", looks.size)
    }
    var search by remember { mutableStateOf<String?>(null) }
    search?.let { text ->
        // Ready to type in: opening it is asking for the keyboard.
        val focus = remember { FocusRequester() }
        LaunchedEffect(Unit) { focus.requestFocus() }
        OutlinedTextField(
            text, { search = it; Engine.cmd("search", "text" to it) }, placeholder = { Text(tr("Search LUTs")) }, singleLine = true,
            trailingIcon = { IconButton({ search = null; Engine.cmd("search", "text" to "") }) { Icon(Icons.Outlined.Close, tr("Close")) } },
            modifier = Modifier.fillMaxWidth().padding(top = 4.dp).focusRequester(focus),
        )
    }
    // "All folders" and one more are one folder: nothing to pick.
    val groups = Engine.s("groups").strings
    if (groups.size > 2) ChoiceRow(groups, Engine.s("groupIndex").int ?: 0, Modifier.padding(top = 4.dp)) { Engine.cmd("group", "i" to it) }
    val cards = Engine.gallery
    val candidate = Engine.s("candidate").int
    if (cards.isEmpty()) {
        Hint(tr(if (search.isNullOrEmpty()) "Choose a folder with .cube files" else "No LUTs"))
    } else {
        LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(vertical = 6.dp)) {
            items(cards, key = { it.first }) { (i, card) ->
                LutCard(i, card["title"].string ?: "", card["badge"].string ?: "", candidate == i) {
                    if (candidate == i) {
                        haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                        Engine.cmd("commit", "i" to i)
                    } else {
                        haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                        Engine.cmd("hover", "i" to i)
                    }
                }
            }
        }
        if (candidate != null) Hint(tr("Tap it again to add it."))
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (search == null && cards.size > 6) OutlinedIconButton({ search = "" }) { Icon(Icons.Outlined.Search, tr("Search LUTs")) }
        OutlinedButton({ Engine.cmd("chooseFolder") }) { IconText(Icons.Outlined.CreateNewFolder, tr("LUT folder")) }
        OutlinedButton({ Engine.cmd("layerAdd", "which" to "look", "kind" to "file") }) { IconText(Icons.Outlined.FileOpen, tr("From a file")) }
    }
}

@Composable
private fun LutCard(i: Int, title: String, badge: String, previewed: Boolean, tap: () -> Unit) {
    val thumb by Engine.frame("thumb/$i")
    Column(Modifier.width(104.dp).clip(RoundedCornerShape(14.dp)).clickable(role = Role.Button, onClickLabel = title, onClick = tap)) {
        Surface(
            shape = RoundedCornerShape(14.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHighest,
            border = if (previewed) BorderStroke(2.5.dp, MaterialTheme.colorScheme.primary) else null,
            modifier = Modifier.fillMaxWidth().height(68.dp),
        ) {
            Box {
                thumb?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
                Text(
                    badge,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.align(Alignment.TopEnd).padding(4.dp),
                )
            }
        }
        Text(title, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(4.dp))
    }
}

/** The saved grades: a tap applies one; save the current grade, or import one. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Presets() {
    val haptics = LocalHapticFeedback.current
    val presets = Engine.s("presets").array
    // A preset's file goes for good: asked first.
    var deleting by remember { mutableStateOf<JsonElement?>(null) }
    deleting?.let { p ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text(tr("Remove “{}”?", p["name"].string ?: "")) },
            confirmButton = {
                TextButton({
                    haptics.performHapticFeedback(HapticFeedbackType.Reject)
                    Engine.cmd("presetDelete", "path" to p["path"].key)
                    deleting = null
                }) { Text(tr("Remove")) }
            },
            dismissButton = { TextButton({ deleting = null }) { Text(tr("Cancel")) } },
        )
    }
    if (presets.isEmpty()) Hint(tr("The grade is saved with all its settings and can be applied to any photo."))
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (p in presets) {
            RemovableChip(p["name"].string ?: "", false, tr("Remove"), { deleting = p }) { Engine.cmd("presetApply", "path" to p["path"].key) }
        }
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(top = 4.dp)) {
        AssistChip(felt { Engine.cmd("presetSave") }, { Text(tr("Save Current Grade…")) }, leadingIcon = { Icon(Icons.Outlined.SaveAlt, null) })
        AssistChip({ Engine.cmd("presetImport") }, { Text(tr("Import…")) }, leadingIcon = { Icon(Icons.Outlined.FileOpen, null) })
    }
}
