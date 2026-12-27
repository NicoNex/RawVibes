package com.niconex.rawvibes

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarOutline
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * The photo's information (`MetaPage.swift`): what the camera recorded, the title, caption, keywords, rights and place it
 * carries into exports, and its stars and colour label. Each keystroke is sent, as on the desktop.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun InfoSheet(close: () -> Unit) {
    val haptics = LocalHapticFeedback.current
    val m = Engine.s("meta")
    val cam = Engine.s("camera").strings
    ModalBottomSheet(close) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 24.dp)) {
            Text(Engine.s("title").string ?: "", style = MaterialTheme.typography.headlineSmall)
            Spacer(Modifier.height(12.dp))
            Rating()
            Spacer(Modifier.height(16.dp))
            Surface(shape = RoundedCornerShape(20.dp), color = MaterialTheme.colorScheme.surfaceContainerHigh, modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Fact(tr("Shot"), cam.getOrElse(0) { "—" })
                    Row { Fact(tr("Exposure"), cam.getOrElse(1) { "—" }, Modifier.weight(1f)); Fact(tr("Focal length"), cam.getOrElse(2) { "—" }, Modifier.weight(1f)) }
                    Row { Fact(tr("Taken"), cam.getOrElse(3) { "—" }, Modifier.weight(1f)); Fact(tr("GPS location"), cam.getOrElse(4) { "—" }, Modifier.weight(1f)) }
                }
            }
            Spacer(Modifier.height(8.dp))
            // A field per photo: text typed for one never lands on the next.
            key(Engine.s("title").string) {
                for ((field, label) in listOf("title" to "Title", "caption" to "Caption", "creator" to "Creator", "copyright" to "Copyright", "city" to "City", "country" to "Country")) {
                    MetaField(field, tr(label), m[field].string ?: "", m["${field}Default"].string)
                }
                MetaField("keywords", tr("Keywords"), m["keywords"].strings.joinToString(", "), null)
            }
            Spacer(Modifier.height(16.dp))
            Text(tr("Metadata in exported photos"), style = MaterialTheme.typography.labelLarge)
            val policies = Engine.constants["policies"].array
            ChoiceRow(policies.map { it["name"].string ?: "" }, Engine.s("prefs")["policy"].int ?: 0, Modifier.padding(top = 4.dp)) {
                haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                Engine.cmd("metaPolicy", "tag" to policies[it]["tag"].key)
            }
            policies.getOrNull(Engine.s("prefs")["policy"].int ?: 0)?.get("hint")?.string?.let { Hint(it) }
        }
    }
}

@Composable
private fun Fact(label: String, value: String, modifier: Modifier = Modifier) {
    Column(modifier) {
        Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, style = MaterialTheme.typography.bodyMedium)
    }
}

/** One field, sent as it is typed; empty, the default the preferences give (the creator, the copyright). */
@Composable
private fun MetaField(field: String, label: String, value: String, default: String?) {
    var text by remember { mutableStateOf(value) }
    OutlinedTextField(
        text,
        {
            text = it
            Engine.cmd("meta", "field" to field, "text" to it)
        },
        label = { Text(label) },
        placeholder = default?.takeIf { it.isNotEmpty() }?.let { { Text(it) } },
        singleLine = field != "caption",
        modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
    )
}

/** The stars (a tap on the current one clears them) and the colour label (a tap on the current one removes it). */
@Composable
fun Rating() {
    val haptics = LocalHapticFeedback.current
    val rating = Engine.s("rating").int ?: 0
    val label = Engine.s("label").string
    Row(verticalAlignment = Alignment.CenterVertically) {
        for (n in 1..5) {
            IconButton({
                haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                Engine.cmd("rate", "n" to n, "toggle" to true)
            }, Modifier.semantics { contentDescription = tr("{} stars", n) }) {
                Icon(if (n <= rating) Icons.Rounded.Star else Icons.Rounded.StarOutline, null, tint = if (n <= rating) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
    // The colours on a row of their own: with the stars they did not fit a phone's width.
    Row(verticalAlignment = Alignment.CenterVertically) {
        for (l in Engine.constants["labels"].array.drop(1)) {
            val key = l["key"].string ?: continue
            val on = key == label
            Box(
                Modifier
                    .size(40.dp)
                    .clickable(role = Role.Button, onClickLabel = l["name"].string) {
                        haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                        Engine.cmd("mark", "label" to if (on) "None" else key)
                    }
                    .semantics { selected = on; contentDescription = l["name"].string ?: "" },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier
                        .size(if (on) 26.dp else 20.dp)
                        .border(if (on) 2.dp else 0.dp, MaterialTheme.colorScheme.onSurface, CircleShape)
                        .padding(if (on) 3.dp else 0.dp)
                        .background(hex(l["colour"].string), CircleShape),
                )
            }
        }
    }
}
