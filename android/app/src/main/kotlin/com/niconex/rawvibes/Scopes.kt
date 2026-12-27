package com.niconex.rawvibes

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
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import kotlin.math.roundToInt

/** The scopes the editor renders with every frame (`core/src/scopes.rs`), as their frames' keys and names. */
private val scopes = listOf("hist" to "Histogram", "wave" to "Waveform", "vec" to "Vectorscope")

/**
 * The scope over the photo's corner, small: histogram, waveform or vectorscope of the graded photo, to see what clips at
 * a glance. A tap shows the next one, a drag moves it off what it covers. Its own scope: a frame redraws it alone.
 */
@Composable
fun ScopeOverlay(modifier: Modifier, area: IntSize) {
    if (!Prefs.scopes) return
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val density = LocalDensity.current
    val (key, name) = scopes[Prefs.scope.coerceIn(0, scopes.lastIndex)]
    val frame by Engine.frame(key)
    // The histogram and waveform are 256 × 120; the vectorscope is round.
    val (w, h) = if (key == "vec") 112.dp to 112.dp else 168.dp to 80.dp
    // Dragged anywhere over the photo, from its corner, to see what it covers; kept inside the area, and where it was left.
    val room = with(density) { Offset(area.width - (w + 32.dp).toPx(), area.height - (h + 32.dp).toPx()) }
    fun inside(o: Offset) = Offset(o.x.coerceIn(-room.x.coerceAtLeast(0f), 0f), o.y.coerceIn(0f, room.y.coerceAtLeast(0f)))
    var moved by remember { mutableStateOf(Prefs.scopeAt) }
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = Color.Black.copy(alpha = 0.62f),
        modifier = modifier
            .offset { inside(moved).let { IntOffset(it.x.roundToInt(), it.y.roundToInt()) } }
            .pointerInput(area, key) {
                detectDragGestures(
                    onDragStart = { haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate) },
                    onDragEnd = { Prefs.setScopeAt(context, inside(moved)) },
                ) { change, d ->
                    change.consume()
                    moved = inside(inside(moved) + d)
                }
            }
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
