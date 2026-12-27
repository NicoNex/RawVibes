package com.niconex.rawvibes

import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.fromHtml
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.JsonElement

/**
 * What a network is up to (`AiStatus` in `MasksPage.swift`): one to download, its progress, what it looks for; nothing
 * when there is nothing to say. `command` starts and stops its download.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun AiStatus(ai: JsonElement?, command: String) {
    val text = ai["text"].string
    val fraction = ai["fraction"].double
    // It takes a while: its end is felt, done or not.
    val running = fraction != null || ai["busy"].bool
    val haptics = LocalHapticFeedback.current
    var ran by remember { mutableStateOf(false) }
    LaunchedEffect(running) {
        if (ran && !running) haptics.performHapticFeedback(if (text == null) HapticFeedbackType.Confirm else HapticFeedbackType.Reject)
        ran = running
    }
    if (text == null) return
    val downloading = ai["downloading"].bool
    Surface(shape = RoundedCornerShape(20.dp), color = MaterialTheme.colorScheme.surfaceContainerHighest, modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
        // Asleep, the phone stops what is long.
        Column((if (fraction != null) Modifier.keepScreenOn() else Modifier).padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                if (ai["busy"].bool) LoadingIndicator()
                Text(remember(text) { AnnotatedString.fromHtml(text) }, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f))
            }
            if (fraction != null) LinearWavyProgressIndicator({ fraction.toFloat() }, Modifier.fillMaxWidth())
            if (downloading) OutlinedButton(felt(HapticFeedbackType.Reject) { Engine.cmd(command, "get" to false) }, Modifier.fillMaxWidth()) { Text(tr("Cancel")) }
            if (ai["missing"].bool) Button(felt(HapticFeedbackType.Confirm) { Engine.cmd(command, "get" to true) }, Modifier.fillMaxWidth()) { Text(tr("Download")) }
        }
    }
}

/** The networks downloaded, each with its size, to delete (`AiModels` in `PreferencesView.swift`). */
@Composable
fun AiModels() {
    val context = LocalContext.current
    var deleting by remember { mutableStateOf<JsonElement?>(null) }
    fun size(m: JsonElement?) = Formatter.formatShortFileSize(context, m["bytes"].double?.toLong() ?: 0)
    LaunchedEffect(Unit) { Engine.cmd("models") }
    deleting?.let { m ->
        AlertDialog(
            { deleting = null },
            title = { Text(tr("Delete {}?", m["name"].string ?: "")) },
            text = { Text(size(m)) },
            confirmButton = { TextButton(felt(HapticFeedbackType.Reject) { Engine.cmd("removeModel", "i" to m["i"]); deleting = null }) { Text(tr("Delete")) } },
            dismissButton = { TextButton({ deleting = null }) { Text(tr("Cancel")) } },
        )
    }
    val models = Engine.s("models").array
    Text(tr("AI models"), style = MaterialTheme.typography.labelLarge)
    for (m in models) Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(m["name"].string ?: "", style = MaterialTheme.typography.bodyMedium)
            Text("${if (m["deblurs"].bool) tr("Deblur") else tr("Masks")} · ${size(m)}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        IconButton({ deleting = m }) { Icon(Icons.Outlined.Delete, tr("Delete {}?", m["name"].string ?: "")) }
    }
    if (models.isEmpty()) Hint(tr("No AI model downloaded."))
    Hint(tr("Downloaded the first time an AI mask or deblurring needs them. Deleted, they are downloaded again when needed."))
}
