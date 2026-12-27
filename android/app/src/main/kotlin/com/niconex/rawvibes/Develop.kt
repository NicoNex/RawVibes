package com.niconex.rawvibes

import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import java.util.Locale

/**
 * The lens profile of the open RAW (`LensProfile` in `Inspector.swift`): found from its EXIF or chosen, with the focal
 * length and aperture to read it at when the photo does not say.
 */
@Composable
fun LensProfile() {
    var choosing by remember { mutableStateOf(false) }
    if (choosing) LensPicker { choosing = false }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            part("develop", "lensStatus").string?.takeIf { it.isNotEmpty() } ?: tr("No lens profile"),
            style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f),
        )
        TextButton({ choosing = true }) { Text(tr("Change…")) }
    }
    if (part("develop", "lensAsked").bool) {
        val focal = part("develop", "lensFocal").double ?: 0.0
        val aperture = part("develop", "lensAperture").double ?: 0.0
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            NumberField(tr("Focal length (mm)"), focal, Modifier.weight(1f)) { Engine.cmd("lensManual", "focal" to it, "aperture" to aperture) }
            NumberField(tr("Aperture (f/)"), aperture, Modifier.weight(1f)) { Engine.cmd("lensManual", "focal" to focal, "aperture" to it) }
        }
    }
}

/** A number typed, sent as soon as it reads as one; 0 is not known, and shows as empty. */
@Composable
private fun NumberField(label: String, value: Double, modifier: Modifier, send: (Double) -> Unit) {
    var text by remember { mutableStateOf(if (value > 0) String.format(Locale.getDefault(), "%.1f", value) else "") }
    OutlinedTextField(
        text,
        {
            text = it
            it.replace(',', '.').toDoubleOrNull()?.takeIf { v -> v in 0.0..2000.0 }?.let(send)
        },
        label = { Text(label) }, singleLine = true, keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal), modifier = modifier,
    )
}

/** Every lens of the database, searched by name; or the photo's own again, or none. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LensPicker(close: () -> Unit) {
    var search by remember { mutableStateOf("") }
    LaunchedEffect(search) { Engine.cmd("lensSearch", "text" to search) }
    // What it found goes with it, or it would come along with every change of the state.
    DisposableEffect(Unit) { onDispose { Engine.cmd("lensSearch", "text" to "") } }
    fun pick(name: String, vararg args: Pair<String, Any?>) {
        Engine.cmd(name, *args)
        close()
    }
    ModalBottomSheet(close) {
        OutlinedTextField(search, { search = it }, label = { Text(tr("Search lenses")) }, singleLine = true, modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp))
        LazyColumn(Modifier.padding(top = 8.dp)) {
            item { LensRow(tr("Automatic (from the photo)")) { pick("lensPick") } }
            item { LensRow(tr("No profile")) { pick("lensNone") } }
            items(Engine.s("develop")["lensResults"].array) { l ->
                LensRow("${l["maker"].string ?: ""} ${l["model"].string ?: ""}") { pick("lensPick", "maker" to l["maker"], "model" to l["model"]) }
            }
        }
    }
}

@Composable
private fun LensRow(name: String, pick: () -> Unit) {
    Text(name, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = felt(HapticFeedbackType.Confirm, pick)).padding(horizontal = 24.dp, vertical = 14.dp))
}

/** Reference match (`MatchPanel`): tones and colours of another photo, or of the camera's own JPEG, onto this one. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun MatchPanel() {
    when (Engine.s("matching").string) {
        "busy" -> LinearWavyProgressIndicator(Modifier.fillMaxWidth().padding(vertical = 16.dp))
        "set" -> {
            val name = Engine.s("matchName").string ?: ""
            // A preset's match has a name and no picture.
            if (Engine.s("matchFile").bool || name.isNotEmpty()) Engine.frame("match").value?.let {
                Image(it, tr("Reference photo"), Modifier.fillMaxWidth().height(110.dp).clip(RoundedCornerShape(14.dp)), contentScale = ContentScale.Crop)
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(name, style = MaterialTheme.typography.bodySmall, maxLines = 1, modifier = Modifier.weight(1f))
                TextButton({ Engine.cmd("matchChoose") }) { Text(tr("Change…")) }
                TextButton(felt(HapticFeedbackType.Reject) { Engine.cmd("matchClear") }) { Text(tr("Remove")) }
            }
        }
        else -> {
            Hint(tr("Make this photo look like a reference: a film still, a photo you love. Tones and colours are matched; refine the rest with the other tools."))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton({ Engine.cmd("matchChoose") }) { Text(tr("Choose Reference…")) }
                if (Engine.s("raw").bool) OutlinedButton(felt { Engine.cmd("matchCamera") }) { Text(tr("Camera JPEG")) }
            }
        }
    }
}
