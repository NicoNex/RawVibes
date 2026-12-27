package com.niconex.rawvibes

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlin.math.hypot
import kotlin.math.roundToInt

private val curveColours = listOf(Color(0xFFEBEBEB), Color(0xFFF0544F), Color(0xFF5CD16B), Color(0xFF5C8FFA))

private typealias Points = List<List<Double>>

private fun neutral(ch: Int): Points = Engine.constants["curveNeutral"][ch].array.map { it.doubles }.ifEmpty { listOf(listOf(0.0, 0.0), listOf(1.0, 1.0)) }

private fun points(ch: Int): Points = Engine.s("curves")[ch].array.map { it.doubles }.ifEmpty { neutral(ch) }

/** Whether one of the channels `chs` is bent. */
fun curved(chs: IntRange): Boolean = chs.any { Engine.s("curves")[it].array.isNotEmpty() && points(it) != neutral(it) }

private fun sendCurve(ch: Int, p: Points) = Engine.cmd("curve", "ch" to ch, "points" to p)

/**
 * A curve of channel `ch` (`CurveEditor.swift`): a touch on the curve adds a point there, a drag moves it, a double tap
 * removes it. The ends only move up and down; on the periodic hue curves both ends move together. The channels `others`
 * show faintly behind.
 */
@Composable
fun CurveEditor(ch: Int, others: List<Int>, modifier: Modifier = Modifier) {
    val haptics = LocalHapticFeedback.current
    // The points while a finger moves one: drawn at once, sent with every move.
    var dragging by remember(ch) { mutableStateOf<Points?>(null) }
    val channel by rememberUpdatedState(ch)
    val periodic = Engine.constants["curvePeriodic"][ch].bool
    val rest = remember(ch, Engine.constants) { neutral(ch) }
    val strip = remember(Engine.constants) { Engine.constants["hueStrip"].strings.map(::hex) }
    Column(modifier) {
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(220.dp)
                .background(Color.Black.copy(alpha = 0.3f), RoundedCornerShape(16.dp))
                .semantics { contentDescription = tr("Curves") }
                .pointerInput(Unit) {
                    val pad = 12.dp.toPx()
                    val reach = 24.dp.toPx()
                    var lastTap = 0L
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        val c = channel
                        val (iw, ih) = size.width - 2 * pad to size.height - 2 * pad
                        fun sx(x: Double) = (pad + x * iw).toFloat()
                        fun sy(y: Double) = (pad + (1 - y) * ih).toFloat()
                        fun hit(p: Points, at: Offset, range: IntRange) =
                            range.filter { hypot(sx(p[it][0]) - at.x, sy(p[it][1]) - at.y) < reach }.minByOrNull { hypot(sx(p[it][0]) - at.x, sy(p[it][1]) - at.y) }
                        val start = down.position
                        var p = points(c).map { it.toList() }.toMutableList()
                        val now = System.currentTimeMillis()
                        // A double tap on a point between the ends removes it.
                        if (now - lastTap < 300) {
                            hit(p, start, 1 until p.lastIndex)?.let { i ->
                                p.removeAt(i)
                                sendCurve(c, p)
                                haptics.performHapticFeedback(HapticFeedbackType.Reject)
                            }
                            lastTap = 0
                            return@awaitEachGesture
                        }
                        lastTap = now
                        var i = hit(p, start, p.indices)
                        if (i == null) {
                            // The new point sits on the curve where it was touched, so the line does not jump to the finger.
                            val cx = ((start.x - pad) / iw).toDouble().coerceIn(0.0, 1.0)
                            val smp = Engine.s("samples")[c].doubles
                            val cy = if (smp.isEmpty()) (1 - (start.y - pad) / ih).toDouble().coerceIn(0.0, 1.0) else smp[(cx * smp.lastIndex).roundToInt()]
                            val at = maxOf(1, p.indexOfFirst { it[0] > cx }.takeIf { it >= 0 } ?: p.lastIndex)
                            // A minimum gap, so neighbours never collapse onto one x.
                            if (cx - p[at - 1][0] < 0.01 || p[at][0] - cx < 0.01) return@awaitEachGesture
                            p.add(at, listOf(cx, cy))
                            i = at
                            haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                        }
                        val origin = p[i]
                        do {
                            val ev = awaitPointerEvent()
                            val change = ev.changes.firstOrNull { it.id == down.id } ?: break
                            val d = change.position - start
                            var x = origin[0]
                            if (i != 0 && i != p.lastIndex) {
                                val lo = p[i - 1][0] + 0.01
                                val hi = p[i + 1][0] - 0.01
                                x = if (lo < hi) (origin[0] + d.x / iw).coerceIn(lo, hi) else (lo + hi) / 2
                            }
                            val y = (origin[1] - d.y / ih).coerceIn(0.0, 1.0)
                            // The top and the bottom stop it.
                            if (y != p[i][1] && (y == 0.0 || y == 1.0)) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
                            p[i] = listOf(x, y)
                            if (Engine.constants["curvePeriodic"][c].bool && (i == 0 || i == p.lastIndex)) {
                                p[0] = listOf(p[0][0], y)
                                p[p.lastIndex] = listOf(p.last()[0], y)
                            }
                            if (p != dragging) {
                                dragging = p.toList()
                                sendCurve(c, p)
                            }
                            change.consume()
                        } while (change.pressed)
                        dragging = null
                    }
                },
        ) {
            // Read while drawing: a move of the finger redraws the curve, it does not recompose the panel.
            val samples = Engine.s("samples")
            val pad = 12.dp.toPx()
            val (iw, ih) = size.width - 2 * pad to size.height - 2 * pad
            fun at(x: Double, y: Double) = Offset((pad + x * iw).toFloat(), (pad + (1 - y) * ih).toFloat())
            if (ch >= 4) {
                // The hue curves' axis, under them: the hues, or the brightness for Lum vs Sat.
                for (k in 0 until 72) {
                    val colour = if (ch == 6) Color((k + 0.5f) / 72, (k + 0.5f) / 72, (k + 0.5f) / 72) else strip.getOrElse(k) { Color.Gray }
                    drawRect(colour, Offset(pad + iw * k / 72, pad + ih - 8.dp.toPx()), Size(iw / 72 + 0.5f, 8.dp.toPx()))
                }
            }
            for (k in 1..3) {
                val t = k / 4.0
                drawLine(Color.White.copy(alpha = 0.1f), at(t, 0.0), at(t, 1.0), 1f)
                drawLine(Color.White.copy(alpha = 0.1f), at(0.0, t), at(1.0, t), 1f)
            }
            drawLine(Color.White.copy(alpha = 0.12f), at(0.0, rest[0][1]), at(1.0, rest.last()[1]), 1f)
            fun line(c: Int): Path = Path().apply {
                val d = dragging
                if (c == ch && d != null) {
                    d.forEachIndexed { k, q -> at(q[0], q[1]).let { if (k == 0) moveTo(it.x, it.y) else lineTo(it.x, it.y) } }
                } else {
                    val smp = samples[c].doubles
                    smp.forEachIndexed { k, y -> at(k / maxOf(1.0, smp.lastIndex.toDouble()), y).let { if (k == 0) moveTo(it.x, it.y) else lineTo(it.x, it.y) } }
                }
            }
            for (c in others) {
                if (c != ch && curved(c..c)) {
                    drawPath(line(c), curveColours.getOrElse(c) { curveColours[0] }.copy(alpha = 0.35f), style = Stroke(1.25.dp.toPx()))
                }
            }
            val colour = curveColours.getOrElse(ch) { curveColours[0] }
            drawPath(line(ch), colour, style = Stroke(2.dp.toPx()))
            for (q in dragging ?: points(ch)) {
                drawCircle(colour, 6.dp.toPx(), at(q[0], q[1]))
                drawCircle(Color.Black.copy(alpha = 0.6f), 6.dp.toPx(), at(q[0], q[1]), style = Stroke(1.5.dp.toPx()))
            }
        }
        TextButton(felt(HapticFeedbackType.Reject) { sendCurve(ch, rest) }, Modifier.align(Alignment.End)) { Text(tr("Reset curve")) }
        if (periodic) Hint(tr("The middle line is no change. Pull a hue up or down to shift it, saturate or desaturate it; Lum vs Sat works by brightness."))
    }
}

/** Hue and chroma disc (`ColorWheel.swift`): (x, y) in the unit disc, y up; drag towards a colour, double tap to reset. */
@Composable
fun ColorWheel(i: Int, name: String, modifier: Modifier = Modifier) {
    val haptics = LocalHapticFeedback.current
    var dragging by remember(i) { mutableStateOf<Offset?>(null) }
    // Counter-clockwise from +x, as the shader's `wheel()`.
    val hues = remember { (0..24).map { Color.hsv((360f - it * 15f) % 360f, 0.75f, 0.85f) } }
    Canvas(
        modifier
            .widthIn(max = 220.dp)
            .aspectRatio(1f)
            .semantics { contentDescription = name }
            .pointerInput(i) {
                var lastTap = 0L
                awaitEachGesture {
                    val down = awaitFirstDown()
                    val now = System.currentTimeMillis()
                    if (now - lastTap < 300) {
                        haptics.performHapticFeedback(HapticFeedbackType.Reject)
                        Engine.cmd("wheel", "i" to i, "x" to 0, "y" to 0)
                        lastTap = 0
                        return@awaitEachGesture
                    }
                    lastTap = now
                    val r = minOf(size.width, size.height) / 2f - 4.dp.toPx()
                    val c = Offset(size.width / 2f, size.height / 2f)
                    var change = down
                    do {
                        var u = Offset((change.position.x - c.x) / r, (c.y - change.position.y) / r)
                        if (u.getDistance() > 1) u /= u.getDistance()
                        val p = Offset((u.x * 1000).roundToInt() / 1000f, (u.y * 1000).roundToInt() / 1000f)
                        if (p != dragging) {
                            // The rim stops it.
                            if (p.getDistance() > 0.999f && (dragging?.getDistance() ?: 1f) <= 0.999f) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
                            dragging = p
                            Engine.cmd("wheel", "i" to i, "x" to p.x, "y" to p.y)
                        }
                        change.consume()
                        change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                    } while (change.pressed)
                    dragging = null
                }
            },
    ) {
        val at = dragging ?: Engine.s("wheels")[i].let { Offset((it["x"].double ?: 0.0).toFloat(), (it["y"].double ?: 0.0).toFloat()) }
        val r = size.minDimension / 2f - 4.dp.toPx()
        val c = center
        drawCircle(Brush.sweepGradient(hues, c), r, c)
        drawCircle(Brush.radialGradient(listOf(Color(0xFF808080), Color(0x00808080)), c, r), r, c)
        drawCircle(Color.Black.copy(alpha = 0.35f), r, c, style = Stroke(1.dp.toPx()))
        val knob = Offset(c.x + at.x * r, c.y - at.y * r)
        val kr = if (dragging != null) 10.dp.toPx() else 8.dp.toPx()
        drawCircle(Color.White, kr, knob)
        drawCircle(Color.Black.copy(alpha = 0.7f), kr, knob, style = Stroke(1.5.dp.toPx()))
    }
}

/** What a tool with several views shows: the curve's channel, the hue curve, the mixer's output row. Kept per session. */
object Picks {
    var curve by mutableStateOf(0)
    var hueCurve by mutableStateOf(0)
    var mixerRow by mutableStateOf(0)
}
