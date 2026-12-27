package io.github.rawvibes

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

/** The scopes the editor renders with every frame (`core/src/scopes.rs`), as their frames' keys and names. */
private val scopes = listOf("hist" to "Histogram", "wave" to "Waveform", "vec" to "Vectorscope")

/**
 * The scope over the photo's corner, small: histogram, waveform or vectorscope of the graded photo, to see what clips at
 * a glance. A tap shows the next one. Its own scope: a frame redraws it alone.
 */
@Composable
fun ScopeOverlay(modifier: Modifier) {
    if (!Prefs.scopes) return
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val (key, name) = scopes[Prefs.scope.coerceIn(0, scopes.lastIndex)]
    val frame by Engine.frame(key)
    // The histogram and waveform are 256 × 120; the vectorscope is round.
    val (w, h) = if (key == "vec") 112.dp to 112.dp else 168.dp to 80.dp
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = Color.Black.copy(alpha = 0.62f),
        modifier = modifier
            .size(w, h)
            .clip(RoundedCornerShape(14.dp))
            .clickable(role = Role.Button, onClickLabel = tr("Next scope")) {
                haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                Prefs.setScope(context, (Prefs.scope + 1) % scopes.size)
            },
    ) {
        Box {
            frame?.let {
                Image(it, tr(name), Modifier.fillMaxSize(), contentScale = if (key == "vec") ContentScale.Fit else ContentScale.FillBounds)
            }
            Text(
                tr(name),
                style = MaterialTheme.typography.labelSmall,
                color = Color.White.copy(alpha = 0.75f),
                modifier = Modifier.align(Alignment.TopStart).padding(horizontal = 8.dp, vertical = 4.dp),
            )
        }
    }
}

/** What the clipping warning's colours mean, while it is on (`overlay`). */
@Composable
fun ClippingLegend(modifier: Modifier) {
    if (!Engine.s("overlay").bool) return
    Surface(shape = RoundedCornerShape(12.dp), color = Color.Black.copy(alpha = 0.62f), modifier = modifier) {
        Row(Modifier.padding(horizontal = 10.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            for ((colour, label) in listOf("#ff2929" to "Clipped highlights", "#2e6bff" to "Crushed blacks", "#ffdb1a" to "Out of gamut")) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(8.dp).background(hex(colour), CircleShape))
                    Spacer(Modifier.width(6.dp))
                    Text(tr(label), style = MaterialTheme.typography.labelSmall, color = Color.White)
                }
            }
        }
    }
}
